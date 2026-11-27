//! The session pages are loaded in: where their cookies, local storage and
//! cache are kept, so that signing in to a site lasts.
//!
//! WebKit's default session keeps cookies only for as long as the program runs
//! unless told where to put them. Left at that, every time the browser closed
//! every sign-in on every site was gone, tabs restored or not. So the session
//! is made here, with its own folders, and its cookies in a database in the
//! data folder.
//!
//! Private tabs never use this: each has a session of its own that keeps nothing.

use std::cell::OnceCell;

use gtk::{gio, glib};
use webkit6::{CookiePersistentStorage, NetworkSession};

use crate::store;

thread_local! {
    static SESSION: OnceCell<NetworkSession> = const { OnceCell::new() };
}

/// Where the web's own data goes: the same folder as the program's, as before,
/// or `SEARCH_DATA`'s (with its own cache) when a test says so.
fn folders() -> (std::path::PathBuf, std::path::PathBuf) {
    let data = store::dir();
    let cache = match std::env::var_os("SEARCH_DATA") {
        Some(_) => data.join("cache"),
        None => glib::user_cache_dir().join("search"),
    };
    let _ = std::fs::create_dir_all(&cache);
    (data, cache)
}

/// The one persistent session. Made the first time it is asked for, before any
/// page has loaded.
pub fn session() -> NetworkSession {
    SESSION.with(|cell| {
        cell.get_or_init(|| {
            let (data, cache) = folders();
            let session = NetworkSession::new(Some(&data.to_string_lossy()), Some(&cache.to_string_lossy()));
            if let Some(cookies) = session.cookie_manager() {
                let file = data.join("cookies.sqlite");
                cookies.set_persistent_storage(&file.to_string_lossy(), CookiePersistentStorage::Sqlite);
            }
            session
        })
        .clone()
    })
}

/// A site's sign-in is often a cookie with no end date, which a browser drops
/// when it closes. The tabs come back when this one opens, so what they were
/// signed in with should too (as Chrome's "continue where you left off" and
/// Firefox's restored session do): such cookies are given an end two weeks off,
/// and WebKit then keeps them with the rest.
pub fn keep_session_cookies() {
    let Some(cookies) = session().cookie_manager() else { return };
    let manager = cookies.clone();
    cookies.all_cookies(gio::Cancellable::NONE, move |found| {
        let Ok(found) = found else { return };
        let Some(until) = glib::DateTime::now_utc().ok().and_then(|now| now.add_days(14).ok()) else { return };
        for mut cookie in found {
            if cookie.expires().is_none() {
                cookie.set_expires(&until);
                manager.add_cookie(&cookie, gio::Cancellable::NONE, |_| {});
            }
        }
    });
}
