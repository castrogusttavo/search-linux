//! Dark pages, two parts:
//!
//! * Until a page has painted, the view shows the window's own ground (dark in a dark
//!   window), so a loading page doesn't flash white. It follows the theme live.
//! * "Force dark": a light page is inverted (pictures, video and frames are inverted back
//!   so they keep their colours). A small script decides per page, from its own colours,
//!   whether it needs it; a site can be exempted from the page menu. Off by default.

use std::cell::RefCell;
use std::rc::Weak;

use super::*;

/// The script's own world: it shares the page's DOM and styles, not its variables.
const WORLD: &str = "search-dark";
const JS: &str = include_str!("../js/forcedark.js");
const CSS: &str = "\
html[data-search-dark] { filter: invert(1) hue-rotate(180deg); background: #fff; }\n\
html[data-search-dark] :is(img, video, canvas, picture, iframe, embed, object, svg image),\n\
html[data-search-dark] [style*=\"background-image\"] { filter: invert(1) hue-rotate(180deg); }\n";
const OFF_JS: &str = "window.__searchDarkOff = true; document.documentElement && document.documentElement.removeAttribute('data-search-dark');";

type Pair = (webkit6::UserStyleSheet, webkit6::UserScript);

thread_local! {
    /// Every window, to bring a change of setting or theme to all of them.
    static WINDOWS: RefCell<Vec<Weak<Browser>>> = const { RefCell::new(Vec::new()) };
    /// The style and script now in use, shared by every page; none while it is off.
    static CURRENT: RefCell<Option<Pair>> = const { RefCell::new(None) };
}

/// Whether force-dark applies to a page at this address, given the settings.
pub(super) fn applies(on: bool, exempt: &[String], url: &str) -> bool {
    if !on || !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://")) {
        return false;
    }
    match curtain::site_of(url) {
        Some(site) => !exempt.iter().any(|e| *e == site),
        None => true, // a file: has no site to exempt
    }
}

fn build() -> Option<Pair> {
    let s = settings::get();
    if !s.force_dark {
        return None;
    }
    let block: Vec<String> = s.dark_exempt.iter().flat_map(|site| curtain::patterns(site)).collect();
    let block: Vec<&str> = block.iter().map(String::as_str).collect();
    let sheet = webkit6::UserStyleSheet::new(
        CSS,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserStyleLevel::User,
        &[],
        &block,
    );
    let script = webkit6::UserScript::for_world(
        JS,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        WORLD,
        &[],
        &block,
    );
    Some((sheet, script))
}

/// For a new page's content manager: the style and script, when force-dark is on.
pub(super) fn attach(content: &webkit6::UserContentManager) {
    let pair = CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = build();
        }
        c.clone()
    });
    if let Some((sheet, script)) = pair {
        content.add_style_sheet(&sheet);
        content.add_script(&script);
    }
}

/// The background of a page until it has painted its own, for the theme showing.
fn ground() -> gtk::gdk::RGBA {
    crate::palette::page_ground(adw::StyleManager::default().is_dark())
}

/// A window to bring changes to, and the one thing it needs from the theme.
pub(super) fn register(browser: &Rc<Browser>) {
    WINDOWS.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|b| b.strong_count() > 0);
        w.push(Rc::downgrade(browser));
    });
    let weak = Rc::downgrade(browser);
    adw::StyleManager::default().connect_dark_notify(move |_| {
        if let Some(b) = weak.upgrade() {
            b.paint_views();
        }
    });
}

fn windows() -> Vec<Rc<Browser>> {
    WINDOWS.with(|w| w.borrow().iter().filter_map(Weak::upgrade).collect())
}

/// Force-dark turned on or off, or the exempt list changed: every page in every
/// window follows now, loaded or not.
pub(super) fn refresh() {
    let old = CURRENT.with(|c| c.borrow_mut().take());
    let new = CURRENT.with(|c| {
        let built = build();
        *c.borrow_mut() = built.clone();
        built
    });
    let s = settings::get();
    for b in windows() {
        for tab in b.tabs.borrow().iter() {
            if let Some(content) = &tab.content {
                if let Some((sheet, script)) = &old {
                    content.remove_style_sheet(sheet);
                    content.remove_script(script);
                }
                if let Some((sheet, script)) = &new {
                    content.add_style_sheet(sheet);
                    content.add_script(script);
                }
            }
            // The page already showing: scripts only run on a load, so tell it directly.
            if let Some(view) = &tab.view {
                let run = if applies(s.force_dark, &s.dark_exempt, &tab.url) { JS } else { OFF_JS };
                view.evaluate_javascript(run, Some(WORLD), None, gio::Cancellable::NONE, |_| {});
            }
        }
    }
}

/// The switch in Settings.
pub(super) fn set_force_dark(on: bool) {
    settings::update(|s| s.force_dark = on);
    refresh();
}

impl Browser {
    /// Every page's background follows the theme (a page that paints its own covers it).
    pub(super) fn paint_views(&self) {
        let color = ground();
        for tab in self.tabs.borrow().iter() {
            if let Some(view) = &tab.view {
                view.set_background_color(&color);
            }
        }
    }

    /// A new page's background, before it has anything to show.
    pub(super) fn paint_view(&self, view: &WebView) {
        view.set_background_color(&ground());
    }

    /// Dark pages off for the site of a tab (it keeps its own colours), or on again.
    pub(super) fn toggle_dark_here(&self, id: u64) {
        let Some(site) = self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| curtain::site_of(&t.url)) else {
            return;
        };
        let mut exempt = false;
        settings::update(|s| exempt = settings::toggle(&mut s.dark_exempt, &site));
        refresh();
        self.toast(&if exempt { format!("{site} keeps its own colours") } else { format!("{site} is shown dark") });
    }
}
