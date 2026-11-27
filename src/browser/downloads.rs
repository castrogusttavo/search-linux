//! Downloads: where a file goes, what it is called, and how far it is.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::glib;
use webkit6::NetworkSession;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Active(f64),
    Done,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub path: PathBuf,
    pub state: State,
}

pub type Rows = Rc<RefCell<Vec<Row>>>;

/// The folder files land in: the user's Downloads, or `SEARCH_DOWNLOADS`.
pub fn folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("SEARCH_DOWNLOADS") {
        return PathBuf::from(dir);
    }
    glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(glib::home_dir)
}

/// `name`, or `name (1)`, `name (2)`… before the extension, until one is free.
/// Nothing already there is ever overwritten.
pub fn unique_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    // A name from a server is a name, not a path.
    let name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .unwrap_or("download");
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    (1..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken(candidate))
        .expect("an unbounded range always finds a free name")
}

pub fn describe(state: &State) -> String {
    match state {
        State::Active(p) => format!("{}%", (p * 100.0).round() as u32),
        State::Done => "Done".to_owned(),
        State::Failed => "Failed".to_owned(),
    }
}

/// Watch a session for downloads. `say` is told what to show the person.
/// `done` is told which page a download came from once it has finished, one
/// way or the other: a page that only existed to start a download goes then,
/// not before (closing it would cancel the download).
pub fn watch(
    session: &NetworkSession,
    rows: Rows,
    say: Rc<dyn Fn(String)>,
    done: Rc<dyn Fn(Option<webkit6::WebView>)>,
) {
    session.connect_download_started(move |_, download| {
        let index = {
            let mut rows = rows.borrow_mut();
            rows.push(Row { name: String::new(), path: PathBuf::new(), state: State::Active(0.0) });
            rows.len() - 1
        };

        download.connect_decide_destination({
            let rows = rows.clone();
            let say = say.clone();
            move |d, suggested| {
                let dir = folder();
                let _ = std::fs::create_dir_all(&dir);
                let name = unique_name(suggested, |n| dir.join(n).exists());
                let path = dir.join(&name);
                d.set_destination(&path.to_string_lossy());
                if let Some(row) = rows.borrow_mut().get_mut(index) {
                    row.name = name.clone();
                    row.path = path;
                }
                say(format!("Downloading {name}"));
                true
            }
        });
        download.connect_estimated_progress_notify({
            let rows = rows.clone();
            move |d| {
                if let Some(row) = rows.borrow_mut().get_mut(index) {
                    if matches!(row.state, State::Active(_)) {
                        row.state = State::Active(d.estimated_progress());
                    }
                }
            }
        });
        download.connect_failed({
            let rows = rows.clone();
            let say = say.clone();
            move |_, _| {
                let name = rows.borrow().get(index).map(|r| r.name.clone()).unwrap_or_default();
                if let Some(row) = rows.borrow_mut().get_mut(index) {
                    row.state = State::Failed;
                }
                say(format!("Couldn't download {name}"));
            }
        });
        download.connect_finished({
            let rows = rows.clone();
            let say = say.clone();
            let done = done.clone();
            move |d| {
                {
                    let mut rows = rows.borrow_mut();
                    if let Some(row) = rows.get_mut(index) {
                        if row.state != State::Failed {
                            row.state = State::Done;
                            say(format!("Downloaded {}", row.name));
                        }
                    }
                }
                done(d.web_view());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_name_is_kept() {
        assert_eq!(unique_name("a.zip", |_| false), "a.zip");
    }

    #[test]
    fn taken_names_count_up_before_the_extension() {
        let taken = ["a.zip", "a (1).zip"];
        assert_eq!(unique_name("a.zip", |n| taken.contains(&n)), "a (2).zip");
    }

    #[test]
    fn no_extension_and_dotfiles() {
        assert_eq!(unique_name("README", |n| n == "README"), "README (1)");
        assert_eq!(unique_name(".env", |n| n == ".env"), ".env (1)");
    }

    #[test]
    fn a_server_cannot_pick_a_path() {
        assert_eq!(unique_name("../../etc/passwd", |_| false), "passwd");
        assert_eq!(unique_name("/abs/file.txt", |_| false), "file.txt");
        assert_eq!(unique_name("..", |_| false), "download");
        assert_eq!(unique_name("", |_| false), "download");
    }

    #[test]
    fn progress_reads_as_a_percent() {
        assert_eq!(describe(&State::Active(0.426)), "43%");
    }
}
