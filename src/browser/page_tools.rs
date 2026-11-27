//! Things done to the page in front: its outline, and its translation.

use serde::Deserialize;

use super::*;
use crate::translate;

const OUTLINE_JS: &str = include_str!("../js/outline.js");
const TRANSLATE_JS: &str = include_str!("../js/translate.js");

#[derive(Deserialize)]
struct Heading {
    i: usize,
    l: usize,
    t: String,
}

impl Browser {
    // ---- outline -----------------------------------------------------------

    /// The page's headings, to jump to one.
    pub(super) fn open_outline(self: &Rc<Self>) {
        let Some(view) = self.current_view() else { return };
        let this = Rc::downgrade(self);
        view.evaluate_javascript(OUTLINE_JS, Some(PICKER_WORLD), None, gio::Cancellable::NONE, move |result| {
            let Some(b) = this.upgrade() else { return };
            let headings: Vec<Heading> = result
                .ok()
                .and_then(|v| serde_json::from_str(&v.to_str()).ok())
                .unwrap_or_default();
            if headings.is_empty() {
                return b.toast("No headings on this page");
            }
            let items = Rc::new(headings);
            let provider: items::Provider = Rc::new({
                let items = items.clone();
                move |q| {
                    let q = q.to_lowercase();
                    items
                        .iter()
                        .filter(|h| q.is_empty() || h.t.to_lowercase().contains(&q))
                        .map(|h| Item {
                            // A level deeper, a little further in.
                            title: format!("{}{}", "\u{2003}".repeat(h.l.saturating_sub(1).min(5)), h.t),
                            detail: format!("h{}", h.l),
                            key: h.i.to_string(),
                        })
                        .collect()
                }
            });
            let this = Rc::downgrade(&b);
            let pick: items::Pick = Rc::new(move |key| {
                let (Some(b), Ok(i)) = (this.upgrade(), key.parse::<usize>()) else { return };
                if let Some(view) = b.current_view() {
                    let js = format!(
                        "(()=>{{const h=[...document.querySelectorAll('h1,h2,h3,h4,h5,h6')].filter(e=>e.getClientRects().length>0)[{i}];\
                         if(h)h.scrollIntoView({{block:'start',behavior:'smooth'}});}})()"
                    );
                    view.evaluate_javascript(&js, Some(PICKER_WORLD), None, gio::Cancellable::NONE, |_| {});
                    view.grab_focus();
                }
            });
            b.field.set_visible(false);
            b.panel().open("Outline of this page", provider, pick);
        });
    }

    // ---- translation -------------------------------------------------------

    /// Translate the page in front, or put its own words back.
    pub(super) fn translate_page(self: &Rc<Self>) {
        let (Some(id), Some(view)) = (self.current.get(), self.current_view()) else { return };
        if self.translated.borrow_mut().remove(&id) {
            view.evaluate_javascript(
                "window.__searchRestore && window.__searchRestore()",
                Some(PICKER_WORLD),
                None,
                gio::Cancellable::NONE,
                |_| {},
            );
            return self.toast("Original shown");
        }
        let s = settings::get();
        let server = s.translate_url.trim().to_owned();
        if !translate::server_ok(&server) {
            let dialog = adw::AlertDialog::new(
                Some("Translation needs a server"),
                Some(
                    "To translate, the text of a page has to be sent to a translation server. \
                     This browser doesn't choose one for you: set the address of a LibreTranslate \
                     server (your own, or one you trust) in Settings › Browsing. Until then, nothing is sent.",
                ),
            );
            dialog.add_response("ok", "OK");
            dialog.present(Some(&self.dialog_parent()));
            return;
        }
        // The first time for a server: say what is about to be sent, and where.
        if s.translate_consent != server {
            let dialog = adw::AlertDialog::new(
                Some("Send this page's text to the translation server?"),
                Some(&format!(
                    "The text of pages you translate is sent to {server}. Nothing else is: no address, no cookies."
                )),
            );
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("ok", "Translate");
            dialog.set_close_response("cancel");
            let this = Rc::downgrade(self);
            dialog.choose(Some(&self.dialog_parent()), gio::Cancellable::NONE, move |response| {
                if response != "ok" {
                    return;
                }
                settings::update(|s| s.translate_consent = server.clone());
                if let Some(b) = this.upgrade() {
                    b.translate_page();
                }
            });
            return;
        }
        let target = if s.translate_to.trim().is_empty() {
            translate::language_of(glib::language_names().first().map(|l| l.as_str()).unwrap_or("en"))
        } else {
            s.translate_to.trim().to_lowercase()
        };
        self.toast("Translating…");
        let this = Rc::downgrade(self);
        view.evaluate_javascript(TRANSLATE_JS, Some(PICKER_WORLD), None, gio::Cancellable::NONE, move |result| {
            let Some(b) = this.upgrade() else { return };
            let texts: Vec<String> =
                result.ok().and_then(|v| serde_json::from_str(&v.to_str()).ok()).unwrap_or_default();
            if texts.is_empty() {
                return b.toast("Nothing to translate on this page");
            }
            glib::spawn_future_local(async move {
                let done = gio::spawn_blocking(move || translate::translate(&server, &texts, &target)).await;
                match done {
                    Ok(Ok(list)) => {
                        let Ok(json) = serde_json::to_string(&list) else { return };
                        if let Some(view) = b.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| t.view.clone()) {
                            view.evaluate_javascript(
                                &format!("window.__searchApply({json})"),
                                Some(PICKER_WORLD),
                                None,
                                gio::Cancellable::NONE,
                                |_| {},
                            );
                            b.translated.borrow_mut().insert(id);
                            b.toast("Translated. The same keys put the original back.");
                        }
                    }
                    Ok(Err(why)) => b.toast(&format!("Couldn't translate: {why}")),
                    Err(_) => b.toast("Couldn't translate."),
                }
            });
        });
    }
}
