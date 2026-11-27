//! Small JSON files in the user's data folder, the way the original keeps its
//! history, bookmarks and open tabs: readable by the user, nowhere else.
//!
//! A file that is missing or unreadable is an empty one, never an error: the
//! browser must start. Writes go to a temporary name and are renamed into
//! place, so a crash never leaves half a file.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use gtk::glib;
use serde::{de::DeserializeOwned, Serialize};

pub fn dir() -> PathBuf {
    // `SEARCH_DATA` moves everything elsewhere, so tests and measurements
    // never touch the real tabs, history or bookmarks.
    let dir = match std::env::var_os("SEARCH_DATA") {
        Some(d) => PathBuf::from(d),
        None => glib::user_data_dir().join("search"),
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

fn path(name: &str) -> PathBuf {
    dir().join(format!("{name}.json"))
}

pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    fs::read(path(name))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save<T: Serialize>(name: &str, value: &T) {
    let Ok(bytes) = serde_json::to_vec_pretty(value) else { return };
    let target = path(name);
    let temp = target.with_extension("json.tmp");
    let written = fs::File::create(&temp)
        .and_then(|mut f| f.write_all(&bytes).and_then(|_| f.sync_all()))
        .and_then(|_| fs::rename(&temp, &target));
    if let Err(e) = written {
        eprintln!("store: couldn't write {name}: {e}");
        let _ = fs::remove_file(&temp);
    }
}
