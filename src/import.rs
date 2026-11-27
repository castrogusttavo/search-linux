//! Bringing things over from another browser: its bookmarks and its history.
//!
//! Read only when a person asks, from the files the other browser keeps in the
//! user's own folders; nothing is sent anywhere. Passwords are not brought:
//! Chromium-based browsers lock them with the desktop's keyring, and Firefox
//! with its own key store, neither of which this reads.
//!
//! A browser's database may be open (and locked) while it runs, so it is
//! copied first, with its write-ahead log, and the copy is read.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Family {
    Chromium,
    Firefox,
}

/// A browser profile found on this machine.
#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub family: Family,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub title: String,
    pub url: String,
    pub added: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub visits: u32,
    pub last: u64,
}

#[derive(Default, Debug)]
pub struct Brought {
    pub marks: Vec<Mark>,
    pub pages: Vec<Page>,
}

/// How much history is brought: the latest, not a lifetime.
const HISTORY_LIMIT: usize = 5000;

// ---- finding browsers --------------------------------------------------------

const CHROMIUM_FOLDERS: &[(&str, &str)] = &[
    ("Google Chrome", "google-chrome"),
    ("Google Chrome Beta", "google-chrome-beta"),
    ("Chromium", "chromium"),
    ("Brave", "BraveSoftware/Brave-Browser"),
    ("Microsoft Edge", "microsoft-edge"),
    ("Vivaldi", "vivaldi"),
    ("Opera", "opera"),
    ("Helium", "net.imput.helium"),
];

/// The browsers with a profile under `config` (`~/.config`) or, for Firefox,
/// under `home` (`~/.mozilla`).
pub fn find(config: &Path, home: &Path) -> Vec<Source> {
    let mut found = Vec::new();
    for (name, folder) in CHROMIUM_FOLDERS {
        let base = config.join(folder);
        let Ok(entries) = fs::read_dir(&base) else { continue };
        let mut profiles: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                (n == "Default" || n.starts_with("Profile ")) && p.join("Bookmarks").is_file()
            })
            .collect();
        profiles.sort();
        let several = profiles.len() > 1;
        for p in profiles {
            let tag = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let label = if several { format!("{name} ({tag})") } else { (*name).to_owned() };
            found.push(Source { name: label, family: Family::Chromium, dir: p });
        }
    }
    if let Ok(entries) = fs::read_dir(home.join(".mozilla/firefox")) {
        let mut profiles: Vec<PathBuf> =
            entries.flatten().map(|e| e.path()).filter(|p| p.join("places.sqlite").is_file()).collect();
        profiles.sort();
        let several = profiles.len() > 1;
        for p in profiles {
            let tag = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let label = if several { format!("Firefox ({tag})") } else { "Firefox".to_owned() };
            found.push(Source { name: label, family: Family::Firefox, dir: p });
        }
    }
    found
}

// ---- reading ---------------------------------------------------------------

/// Chromium counts microseconds from 1601; this is seconds from 1970.
pub fn chromium_time(micros: i64) -> u64 {
    const EPOCH_GAP: i64 = 11_644_473_600;
    (micros / 1_000_000 - EPOCH_GAP).max(0) as u64
}

fn web_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && url.len() < 2048
}

/// Every bookmark in a Chromium `Bookmarks` file, folders flattened.
pub fn chromium_bookmarks(json: &str) -> Vec<Mark> {
    fn walk(node: &Value, out: &mut Vec<Mark>) {
        match node.get("type").and_then(Value::as_str) {
            Some("url") => {
                let url = node.get("url").and_then(Value::as_str).unwrap_or("");
                if web_url(url) {
                    let added = node
                        .get("date_added")
                        .and_then(Value::as_str)
                        .and_then(|s| s.parse::<i64>().ok())
                        .map(chromium_time)
                        .unwrap_or(0);
                    out.push(Mark {
                        title: node.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                        url: url.to_owned(),
                        added,
                    });
                }
            }
            _ => {
                if let Some(children) = node.get("children").and_then(Value::as_array) {
                    for c in children {
                        walk(c, out);
                    }
                }
            }
        }
    }
    let Ok(root) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(roots) = root.get("roots").and_then(Value::as_object) {
        for node in roots.values() {
            walk(node, &mut out);
        }
    }
    out
}

/// A copy of a database (and its write-ahead log) that can be read while the
/// other browser has the original open.
fn snapshot(db: &Path) -> Option<tempfile_guard::Copy> {
    tempfile_guard::Copy::of(db)
}

mod tempfile_guard {
    use super::*;

    /// A copy in a private temporary folder, removed when it is dropped.
    pub struct Copy {
        dir: PathBuf,
        pub db: PathBuf,
    }

    impl Copy {
        pub fn of(db: &Path) -> Option<Copy> {
            let unique = format!(
                "search-import-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()
            );
            let dir = std::env::temp_dir().join(unique);
            fs::create_dir(&dir).ok()?;
            let name = db.file_name()?;
            let target = dir.join(name);
            fs::copy(db, &target).ok()?;
            for suffix in ["-wal", "-shm"] {
                let mut side = db.as_os_str().to_owned();
                side.push(suffix);
                let side = PathBuf::from(side);
                if side.is_file() {
                    let mut to = target.as_os_str().to_owned();
                    to.push(suffix);
                    let _ = fs::copy(&side, PathBuf::from(to));
                }
            }
            Some(Copy { dir, db: target })
        }
    }

    impl Drop for Copy {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn open(copy: &tempfile_guard::Copy) -> Option<Connection> {
    Connection::open_with_flags(&copy.db, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()
}

pub fn chromium_history(db: &Path) -> Vec<Page> {
    let Some(copy) = snapshot(db) else { return Vec::new() };
    let Some(conn) = open(&copy) else { return Vec::new() };
    pages(
        &conn,
        "SELECT url, title, visit_count, last_visit_time FROM urls
         WHERE visit_count > 0 ORDER BY last_visit_time DESC LIMIT ?1",
        |t| chromium_time(t),
    )
}

pub fn firefox_history(db: &Path) -> Vec<Page> {
    let Some(copy) = snapshot(db) else { return Vec::new() };
    let Some(conn) = open(&copy) else { return Vec::new() };
    pages(
        &conn,
        "SELECT url, title, visit_count, last_visit_date FROM moz_places
         WHERE visit_count > 0 AND last_visit_date IS NOT NULL ORDER BY last_visit_date DESC LIMIT ?1",
        |t| (t / 1_000_000).max(0) as u64,
    )
}

pub fn firefox_bookmarks(db: &Path) -> Vec<Mark> {
    let Some(copy) = snapshot(db) else { return Vec::new() };
    let Some(conn) = open(&copy) else { return Vec::new() };
    let Ok(mut stmt) = conn.prepare(
        "SELECT b.title, p.url, b.dateAdded FROM moz_bookmarks b
         JOIN moz_places p ON b.fk = p.id WHERE b.type = 1",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?))
    });
    let Ok(rows) = rows else { return Vec::new() };
    rows.flatten()
        .filter(|(_, url, _)| web_url(url))
        .map(|(title, url, added)| Mark {
            title: title.unwrap_or_default(),
            url,
            added: (added.unwrap_or(0) / 1_000_000).max(0) as u64,
        })
        .collect()
}

fn pages(conn: &Connection, sql: &str, time: impl Fn(i64) -> u64) -> Vec<Page> {
    let Ok(mut stmt) = conn.prepare(sql) else { return Vec::new() };
    let rows = stmt.query_map([HISTORY_LIMIT as i64], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    });
    let Ok(rows) = rows else { return Vec::new() };
    rows.flatten()
        .filter(|(url, ..)| web_url(url))
        .map(|(url, title, visits, last)| Page {
            title: title.unwrap_or_default(),
            url,
            visits: visits.clamp(1, 100_000) as u32,
            last: time(last),
        })
        .collect()
}

/// Everything one source can give.
pub fn bring(source: &Source) -> Brought {
    match source.family {
        Family::Chromium => Brought {
            marks: fs::read_to_string(source.dir.join("Bookmarks"))
                .map(|j| chromium_bookmarks(&j))
                .unwrap_or_default(),
            pages: chromium_history(&source.dir.join("History")),
        },
        Family::Firefox => {
            let db = source.dir.join("places.sqlite");
            Brought { marks: firefox_bookmarks(&db), pages: firefox_history(&db) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("search-import-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn chromium_time_is_unix_seconds() {
        // 2020-01-01T00:00:00Z in Chromium's microseconds since 1601.
        assert_eq!(chromium_time(13_222_310_400_000_000), 1_577_836_800);
        assert_eq!(chromium_time(0), 0, "before 1970 is zero, not a wrap-around");
    }

    #[test]
    fn bookmarks_are_found_in_every_folder_and_only_web_ones() {
        let json = r#"{"roots":{
            "bookmark_bar":{"type":"folder","children":[
                {"type":"url","name":"Rust","url":"https://rust-lang.org/","date_added":"13222310400000000"},
                {"type":"folder","children":[{"type":"url","name":"Deep","url":"http://deep.example/"}]}]},
            "other":{"type":"folder","children":[
                {"type":"url","name":"Mail","url":"javascript:alert(1)"},
                {"type":"url","name":"File","url":"file:///etc/passwd"}]}}}"#;
        let marks = chromium_bookmarks(json);
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0], Mark { title: "Rust".into(), url: "https://rust-lang.org/".into(), added: 1_577_836_800 });
        assert_eq!(marks[1].url, "http://deep.example/");
    }

    #[test]
    fn a_broken_bookmarks_file_gives_nothing_not_a_crash() {
        assert!(chromium_bookmarks("not json").is_empty());
        assert!(chromium_bookmarks("{}").is_empty());
        assert!(chromium_bookmarks(r#"{"roots":{"x":5}}"#).is_empty());
    }

    #[test]
    fn chromium_history_is_read_from_a_copy() {
        let dir = scratch("chromium");
        let db = dir.join("History");
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER);
             INSERT INTO urls (url, title, visit_count, last_visit_time) VALUES
               ('https://a.example/', 'A', 3, 13222310400000000),
               ('https://b.example/', NULL, 1, 13222310500000000),
               ('chrome://settings', 'S', 9, 13222310500000000),
               ('https://never.example/', 'N', 0, 13222310500000000);",
        )
        .unwrap();
        drop(c);
        let got = chromium_history(&db);
        assert_eq!(got.len(), 2, "web pages that were visited, no chrome:// and no zero-visit rows");
        assert_eq!(got[0].url, "https://b.example/", "newest first");
        assert_eq!(got[1], Page { title: "A".into(), url: "https://a.example/".into(), visits: 3, last: 1_577_836_800 });
        assert!(db.exists(), "the original is left alone");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn firefox_bookmarks_and_history() {
        let dir = scratch("firefox");
        let db = dir.join("places.sqlite");
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, title TEXT, dateAdded INTEGER);
             INSERT INTO moz_places VALUES (1, 'https://a.example/', 'A', 4, 1577836800000000);
             INSERT INTO moz_places VALUES (2, 'place:folder=TOOLBAR', 'T', 0, NULL);
             INSERT INTO moz_bookmarks VALUES (1, 1, 1, 'Kept A', 1577836800000000);
             INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 'A folder', 1577836800000000);
             INSERT INTO moz_bookmarks VALUES (3, 1, 2, 'Not web', 1577836800000000);",
        )
        .unwrap();
        drop(c);
        let marks = firefox_bookmarks(&db);
        assert_eq!(marks, vec![Mark { title: "Kept A".into(), url: "https://a.example/".into(), added: 1_577_836_800 }]);
        let pages = firefox_history(&db);
        assert_eq!(pages.len(), 1);
        assert_eq!((pages[0].visits, pages[0].last), (4, 1_577_836_800));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_foreign_database_gives_nothing() {
        let dir = scratch("none");
        assert!(chromium_history(&dir.join("History")).is_empty());
        let junk = dir.join("History");
        fs::write(&junk, b"not a database at all").unwrap();
        assert!(chromium_history(&junk).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn browsers_are_found_by_their_folders() {
        let root = scratch("find");
        let config = root.join(".config");
        fs::create_dir_all(config.join("google-chrome/Default")).unwrap();
        fs::write(config.join("google-chrome/Default/Bookmarks"), "{}").unwrap();
        fs::create_dir_all(config.join("chromium/Default")).unwrap();
        fs::create_dir_all(config.join("chromium/Profile 2")).unwrap();
        fs::write(config.join("chromium/Profile 2/Bookmarks"), "{}").unwrap();
        fs::create_dir_all(root.join(".mozilla/firefox/abc.default")).unwrap();
        fs::write(root.join(".mozilla/firefox/abc.default/places.sqlite"), "").unwrap();
        let found = find(&config, &root);
        let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Google Chrome", "Chromium", "Firefox"], "a folder without bookmarks is not a profile");
        let _ = fs::remove_dir_all(&root);
    }
}
