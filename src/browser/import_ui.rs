//! Bringing bookmarks and history over from another browser, on request.

use super::*;
use crate::import::{self, Source};

impl Browser {
    /// The browsers that have a profile here.
    pub(super) fn browsers_to_bring_from() -> Vec<Source> {
        let home = glib::home_dir();
        import::find(&glib::user_config_dir(), &home)
    }

    /// Reads one browser's files (off the interface's thread: a history can be
    /// large) and merges them with what is kept here.
    pub(super) fn bring_over(self: &Rc<Self>, source: Source) {
        self.toast(&format!("Bringing over from {}…", source.name));
        let this = self.clone();
        glib::spawn_future_local(async move {
            let name = source.name.clone();
            let brought = gio::spawn_blocking(move || import::bring(&source)).await;
            let Ok(brought) = brought else {
                return this.toast("Couldn't read that browser.");
            };
            let marks: Vec<(String, String, u64)> =
                brought.marks.into_iter().map(|m| (m.url, m.title, m.added)).collect();
            let pages: Vec<(String, String, u32, u64)> =
                brought.pages.into_iter().map(|p| (p.url, p.title, p.visits, p.last)).collect();
            let new_marks = this.bookmarks.borrow_mut().merge(&marks);
            let new_pages = this.history.borrow_mut().merge(&pages);
            store::save("bookmarks", &*this.bookmarks.borrow());
            store::save("history", &*this.history.borrow());
            this.history_dirty.set(false);
            this.toast(&match (new_marks, new_pages) {
                (0, 0) => format!("Nothing new in {name}."),
                (m, p) => format!("Brought {m} bookmarks and {p} places from {name}."),
            });
        });
    }
}
