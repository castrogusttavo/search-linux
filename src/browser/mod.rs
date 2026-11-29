//! The one window: tabs down the left, one field, and the page.
//!
//! A tab's web view is built lazily — a tab that has a URL but was never
//! selected costs no process until you switch to it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gio, glib};
use webkit6::prelude::*;
use webkit6::WebView;

use crate::pressure::{self, Pressure};


use crate::bookmarks::Bookmarks;
use crate::curtain::{self, Curtain};
use crate::history::History;
use crate::session::{Session, TabState};
use crate::permissions::{self, Permissions};
use crate::space::{self, Space};
use crate::vault::Vault;
use crate::settings::{self, Layout};
use crate::{omnibox, palette::metrics, shield, store};

mod dark;
mod downloads;
mod find;
mod import_ui;
mod items;
mod page_tools;
mod pairs;
mod layout;
mod passwords;
mod settings_window;
mod updates;
mod welcome;
pub use settings_window::apply_look;
use find::FindBar;
use items::{Item, ItemList, Panel};

const BLANK: &str = "blank";
/// The world the picker and the reader run in: the page can't see it.
const PICKER_WORLD: &str = "search-tools";
const PICK_JS: &str = include_str!("../js/pick.js");
const READER_JS: &str = include_str!("../js/reader.js");

struct Tab {
    id: u64,
    url: String,
    title: String,
    /// Its own cookie jar, no history, nothing kept when it closes.
    private: bool,
    /// Whether the ad blocker is on for the page it is showing.
    shielded: bool,
    /// The other tab of its split pair: both pages show side by side.
    partner: Option<u64>,
    /// The space it is in.
    space: u64,
    /// A page has been shown in it. A tab that only ever produced a download
    /// has nothing to keep.
    had_page: bool,
    /// Kept at the top as a tile with its letter; never sleeps.
    pinned: bool,
    tile: Option<gtk::Button>,
    /// Tabs that share a page's process (opened by it, with a way back to
    /// it) share a group; those never sleep, since ending the process would
    /// end the others'.
    group: u64,
    view: Option<WebView>,
    content: Option<webkit6::UserContentManager>,
    row: gtk::ListBoxRow,
    /// Its place in the strip across the top; the body lives here or in `row`.
    pill: gtk::Button,
    /// Mark, title and close button.
    body: gtk::Box,
    close: gtk::Button,
    label: gtk::Label,
    mark: gtk::Stack,
    icon: gtk::Image,
    letter: gtk::Label,
    /// When it was last looked at: the moment it was left, or came forward.
    last_seen: Instant,
    /// Where the page was scrolled when it went to sleep.
    scroll: (f64, f64),
}

/// A tab's widgets, cloned (they are references) so they can be used with no
/// borrow of the list of tabs held.
struct Parts {
    row: gtk::ListBoxRow,
    pill: gtk::Button,
    body: gtk::Box,
    close: gtk::Button,
}

/// Whether a click at a place in a widget lands on a tab's close button (or
/// something in it). The tab around it must leave that click to the button.
fn on_close_button(root: &gtk::Widget, x: f64, y: f64) -> bool {
    let mut at = root.pick(x, y, gtk::PickFlags::DEFAULT);
    while let Some(w) = at {
        if w.has_css_class("tab-close") {
            return true;
        }
        at = w.parent();
    }
    false
}

impl Tab {
    fn clone_parts(&self) -> Parts {
        Parts { row: self.row.clone(), pill: self.pill.clone(), body: self.body.clone(), close: self.close.clone() }
    }
}

thread_local! {
    /// What every window shares: one copy each, so two windows never overwrite each
    /// other's file with a stale one.
    static HISTORY: Rc<RefCell<History>> = Rc::new(RefCell::new(store::load("history")));
    static BOOKMARKS: Rc<RefCell<Bookmarks>> = Rc::new(RefCell::new(store::load("bookmarks")));
    static PERMISSIONS: Rc<RefCell<Permissions>> = Rc::new(RefCell::new(store::load("permissions")));
    static CURTAIN: Rc<RefCell<Curtain>> = Rc::new(RefCell::new(store::load("curtain")));
    /// The open windows, oldest first. The oldest is the one that writes the session.
    static WINDOWS: RefCell<Vec<std::rc::Weak<Browser>>> = const { RefCell::new(Vec::new()) };
}

/// Adds a window to the list of open ones.
pub fn register(browser: &Rc<Browser>) {
    WINDOWS.with(|w| w.borrow_mut().push(Rc::downgrade(browser)));
}

/// The open windows, oldest first.
pub fn windows() -> Vec<Rc<Browser>> {
    WINDOWS.with(|w| w.borrow().iter().filter_map(|b| b.upgrade()).filter(|b| !b.gone.get()).collect())
}

/// The window a link from outside goes to: the one in use, else the newest.
pub fn active() -> Option<Rc<Browser>> {
    let all = windows();
    all.iter().find(|b| b.window.is_active()).or(all.last()).cloned()
}

pub struct Browser {
    window: adw::ApplicationWindow,
    column: gtk::Box,
    field: gtk::Overlay,
    entry: gtk::Entry,
    list: gtk::ListBox,
    pins: gtk::FlowBox,
    stack: gtk::Stack,
    layout: Cell<Layout>,
    /// The column is folded away; `peek` brings it out over the page.
    folded: Cell<bool>,
    peek: gtk::Revealer,
    peek_zone: gtk::Box,
    /// Bumped whenever the pointer comes back, so a pending hide knows to stand down.
    peek_gen: Cell<u32>,
    /// The fade of the column coming out, and the slide of the page making room.
    peek_anim: RefCell<Option<adw::TimedAnimation>>,
    slide_anim: RefCell<Option<adw::TimedAnimation>>,
    /// A tab is being dragged: the column stays out so it can be dropped.
    dragging: Cell<bool>,
    /// The tab that was in front when the last press on a tab began.
    press_from: Cell<Option<u64>>,
    /// A tab being dragged, and the page that was in front before it was pressed.
    drag_state: Cell<Option<(u64, u64)>>,
    paned: gtk::Paned,
    /// Where the tabs and controls go in either layout.
    handle: gtk::WindowHandle,
    lights: gtk::Box,
    bottom: gtk::Box,
    top_bar: gtk::Box,
    top_lights: gtk::Box,
    strip: gtk::Box,
    tabs: RefCell<Vec<Tab>>,
    current: Cell<Option<u64>>,
    next_id: Cell<u64>,
    editing: Cell<bool>,
    asking: Cell<bool>,
    /// Tabs closed, newest last, for reopening.
    closed: RefCell<Vec<(String, String)>>,
    dirty: Cell<bool>,
    history: Rc<RefCell<History>>,
    history_dirty: Cell<bool>,
    bookmarks: Rc<RefCell<Bookmarks>>,
    toasts: adw::ToastOverlay,
    curtain: Rc<RefCell<Curtain>>,
    sheets: RefCell<HashMap<String, webkit6::UserStyleSheet>>,
    downloads: downloads::Rows,
    /// The tab the context menu was opened on, and the one menu it uses.
    menu_tab: Cell<u64>,
    menu: gtk::PopoverMenu,
    spaces: RefCell<Vec<Space>>,
    space: Cell<u64>,
    space_bar: gtk::Box,
    menu_space: Cell<u64>,
    /// The two-page areas of split tabs, by pair.
    panes: RefCell<HashMap<String, gtk::Paned>>,
    /// The tab on the left of each pair, by pair.
    pair_left: RefCell<HashMap<String, u64>>,
    /// The row (or pill) a pair shares in the column: both bodies, side by side.
    pair_boxes: RefCell<HashMap<String, gtk::Box>>,
    /// Over the page while a tab is dragged: two halves to drop it on.
    drop_layer: gtk::Box,
    /// Open only while in use: locks itself, and wipes its key.
    vault: RefCell<Option<Vault>>,
    vault_used: Cell<Instant>,
    vault_busy: Cell<bool>,
    permissions: Rc<RefCell<Permissions>>,
    /// The window has been closed: its timers stop, and it no longer counts.
    gone: Cell<bool>,
    /// The first-run welcome, over the whole window.
    welcome: gtk::Box,
    /// Tabs whose page is showing a translation.
    translated: RefCell<std::collections::HashSet<u64>>,
    fill_box: gtk::Box,
    fill_list: Rc<ItemList>,
    /// The tab last in front in each space, to come back to.
    last_in_space: RefCell<HashMap<u64, u64>>,
    offers: Rc<ItemList>,
    offers_box: gtk::Box,
    main_panel: Rc<Panel>,
    find: Rc<FindBar>,
    /// Settings, while it is open: its own panel and toasts, so what is opened
    /// from there appears over it, not behind it.
    settings_ui: RefCell<Option<settings_window::SettingsUi>>,
}

impl Browser {
    pub fn build(app: &adw::Application) -> Rc<Self> {
        // The one field: floats in the middle of the page, lifted a little
        // above centre (dead centre reads as low).
        let entry = gtk::Entry::builder()
            .placeholder_text("Search or enter address")
            .hexpand(true)
            .has_frame(false)
            .build();
        entry.add_css_class("field-entry");
        let field_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        field_box.add_css_class("field");
        field_box.append(&entry);

        // What it thinks you mean hangs below the field rather than stacking
        // with it, so a list that grows never lifts the field out from under
        // what is being typed.
        let offers = ItemList::new();
        let offers_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        offers_box.add_css_class("offers");
        offers_box.append(&offers.root);
        offers_box.set_valign(gtk::Align::Start);
        offers_box.set_margin_top(60);
        offers_box.set_visible(false);
        let field = gtk::Overlay::new();
        field.set_child(Some(&field_box));
        field.add_overlay(&offers_box);
        field.set_measure_overlay(&offers_box, false);
        field.set_halign(gtk::Align::Center);
        field.set_valign(gtk::Align::Center);
        field.set_margin_bottom(60);
        field.set_width_request(metrics::FIELD_WIDTH);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .activate_on_single_click(true)
            .build();
        list.add_css_class("tabs");

        let new_tab_row = {
            let plus = gtk::Image::from_icon_name("list-add-symbolic");
            plus.set_pixel_size(12);
            let mark = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            mark.set_size_request(15, 15);
            mark.set_halign(gtk::Align::Center);
            mark.append(&plus);
            let label = gtk::Label::builder().label("New tab").xalign(0.0).build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&mark);
            row.append(&label);
            let button = gtk::Button::builder().child(&row).build();
            button.add_css_class("tab-row");
            button.add_css_class("new-tab");
            button.set_action_name(Some("win.new-tab"));
            button
        };

        // No title bar: the strip above the tabs is the window's handle and
        // carries the three lights, as in the original.
        let lights = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        lights.add_css_class("lights");
        for (kind, action) in [
            ("close", "win.close-window"),
            ("minimize", "win.minimize"),
            ("zoom", "win.zoom"),
        ] {
            let b = gtk::Button::new();
            let glyph = gtk::Label::new(Some(match kind {
                "close" => "×",
                "minimize" => "−",
                _ => "+",
            }));
            glyph.add_css_class("light-glyph");
            b.set_child(Some(&glyph));
            b.add_css_class("light");
            b.add_css_class(kind);
            b.set_action_name(Some(action));
            b.set_focusable(false);
            lights.append(&b);
        }
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&lights));
        let top_lights = gtk::Box::new(gtk::Orientation::Horizontal, 0);

        let tabs = gtk::Box::new(gtk::Orientation::Vertical, 0);
        tabs.append(&list);
        tabs.append(&new_tab_row);

        // Pinned tabs sit at the top as small tiles, a letter each.
        let pins = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(7)
            .column_spacing(4)
            .row_spacing(4)
            .halign(gtk::Align::Start)
            .visible(false)
            .build();
        pins.add_css_class("pins");

        let gear = gtk::Button::from_icon_name("preferences-system-symbolic");
        gear.add_css_class("gear");
        gear.set_halign(gtk::Align::Start);
        gear.set_tooltip_text(Some("Settings"));
        gear.set_action_name(Some("win.settings"));

        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.add_css_class("column");
        column.set_size_request(metrics::SIDE_MIN, -1);
        column.append(&handle);
        column.append(&pins);
        column.append(
            &gtk::ScrolledWindow::builder()
                .vexpand(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&tabs)
                .build(),
        );
        let space_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        space_bar.add_css_class("space-bar");
        space_bar.set_hexpand(true);
        space_bar.set_halign(gtk::Align::End);
        space_bar.set_valign(gtk::Align::Center);
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bottom.append(&gear);
        bottom.append(&space_bar);
        column.append(&bottom);

        let stack = gtk::Stack::builder().hexpand(true).vexpand(true).build();
        // The blank tab's page: the wall, if one was chosen, is its background.
        let blank_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        blank_page.add_css_class("wall");
        stack.add_named(&blank_page, Some(BLANK));

        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&stack));
        // Dragging a tab over the page offers two halves to drop it on, to put
        // it beside the page in front. Only there while a tab is being dragged:
        // a web page would take the drop itself otherwise.
        let drop_layer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        drop_layer.set_homogeneous(true);
        drop_layer.set_visible(false);
        for side in ["drop-left", "drop-right"] {
            let zone = gtk::Box::new(gtk::Orientation::Vertical, 0);
            zone.add_css_class("drop-zone");
            zone.add_css_class(side);
            zone.set_hexpand(true);
            zone.set_vexpand(true);
            drop_layer.append(&zone);
        }
        overlay.add_overlay(&drop_layer);
        overlay.add_overlay(&field);
        let panel = Panel::new();
        overlay.add_overlay(&panel.root);
        // The accounts for a site, over the page, under a password field in use.
        let fill_list = ItemList::new();
        let fill_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        fill_box.add_css_class("offers");
        fill_box.append(&fill_list.root);
        fill_box.set_halign(gtk::Align::Center);
        fill_box.set_valign(gtk::Align::Start);
        fill_box.set_margin_top(14);
        fill_box.set_width_request(340);
        fill_box.set_visible(false);
        overlay.add_overlay(&fill_box);
        let find = FindBar::new();
        overlay.add_overlay(&find.root);

        // The folded column comes out over the page from a thin zone at the left
        // edge, as in Zen and Helium: nothing is resized, nothing is covered
        // until the pointer asks for it.
        let peek = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideRight)
            .transition_duration(240)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Fill)
            .margin_start(8)
            .margin_top(8)
            .margin_bottom(8)
            .visible(false)
            .build();
        let peek_zone = gtk::Box::new(gtk::Orientation::Vertical, 0);
        peek_zone.set_halign(gtk::Align::Start);
        peek_zone.set_valign(gtk::Align::Fill);
        peek_zone.set_width_request(8);
        peek_zone.set_visible(false);
        overlay.add_overlay(&peek_zone);
        overlay.add_overlay(&peek);

        // The strip across the top, for the other layout: pills for tabs, a
        // plus, and the controls that live at the foot of the column otherwise.
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        strip.add_css_class("strip");
        strip.set_halign(gtk::Align::Start);
        strip.set_hexpand(false);
        let strip_scroll = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .child(&strip)
            .build();
        let top_plus = gtk::Button::from_icon_name("list-add-symbolic");
        top_plus.add_css_class("top-plus");
        top_plus.set_tooltip_text(Some("New tab"));
        top_plus.set_action_name(Some("win.new-tab"));
        top_plus.set_valign(gtk::Align::Center);
        let top_bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        top_bar.add_css_class("topbar");
        top_bar.append(&top_lights);
        top_bar.append(&strip_scroll);
        top_bar.append(&top_plus);
        top_bar.set_visible(false);
        let top_handle = gtk::WindowHandle::new();
        top_handle.set_child(Some(&top_bar));

        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&column)
            .end_child(&overlay)
            .resize_start_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .position(metrics::SIDE)
            .build();

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&top_handle);
        paned.set_vexpand(true);
        root.append(&paned);
        // The welcome covers the whole window, tabs and all.
        let welcome = gtk::Box::new(gtk::Orientation::Vertical, 0);
        welcome.add_css_class("welcome");
        welcome.set_visible(false);
        let whole = gtk::Overlay::new();
        whole.set_child(Some(&root));
        whole.add_overlay(&welcome);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&whole));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Search")
            .default_width(1280)
            .default_height(800)
            .content(&toasts)
            .build();

        let browser = Rc::new(Browser {
            window,
            column,
            field,
            entry,
            list,
            pins,
            stack,
            layout: Cell::new(Layout::Sidebar),
            folded: Cell::new(false),
            peek,
            peek_zone,
            peek_gen: Cell::new(0),
            peek_anim: RefCell::new(None),
            slide_anim: RefCell::new(None),
            dragging: Cell::new(false),
            press_from: Cell::new(None),
            drag_state: Cell::new(None),
            paned,
            handle,
            lights,
            bottom,
            top_bar,
            top_lights,
            strip,
            tabs: RefCell::new(Vec::new()),
            current: Cell::new(None),
            next_id: Cell::new(1),
            editing: Cell::new(false),
            asking: Cell::new(false),
            closed: RefCell::new(Vec::new()),
            dirty: Cell::new(false),
            history: HISTORY.with(Rc::clone),
            history_dirty: Cell::new(false),
            bookmarks: BOOKMARKS.with(Rc::clone),
            toasts,
            curtain: CURTAIN.with(Rc::clone),
            sheets: RefCell::new(HashMap::new()),
            downloads: Rc::new(RefCell::new(Vec::new())),
            menu_tab: Cell::new(0),
            menu: gtk::PopoverMenu::from_model(None::<&gio::MenuModel>),
            spaces: RefCell::new(vec![space::home()]),
            space: Cell::new(space::home().id),
            space_bar,
            menu_space: Cell::new(0),
            panes: RefCell::new(HashMap::new()),
            pair_left: RefCell::new(HashMap::new()),
            pair_boxes: RefCell::new(HashMap::new()),
            drop_layer,
            vault: RefCell::new(None),
            vault_used: Cell::new(Instant::now()),
            vault_busy: Cell::new(false),
            permissions: PERMISSIONS.with(Rc::clone),
            gone: Cell::new(false),
            welcome,
            translated: RefCell::new(std::collections::HashSet::new()),
            fill_box,
            fill_list,
            last_in_space: RefCell::new(HashMap::new()),
            offers,
            offers_box,
            main_panel: panel,
            find,
            settings_ui: RefCell::new(None),
        });

        browser.wire_field();
        browser.wire_list();
        browser.install_actions(app);
        browser.apply_layout(settings::get().layout);
        browser.wire_peek();
        browser.wire_drop_zones();
        if settings::get().folded && browser.layout.get() == Layout::Sidebar {
            browser.fold_sidebar(false);
        }
        browser.refresh_space_bar();
        browser.apply_space();
        browser.wire_offers();
        browser.wire_fill();
        browser.wire_downloads();
        browser.wire_window();
        browser
    }

    pub fn present(&self) {
        self.window.present();
    }

    /// What the window opens with: the pages asked for (dev: `SEARCH_URLS`),
    /// else last session's tabs, else a blank one.
    pub fn start(self: &Rc<Self>, urls: &[String]) {
        if !urls.is_empty() {
            for url in urls {
                if let Some(url) = omnibox::resolve_with(url, settings::get().engine.url()) {
                    self.new_tab(&url);
                }
            }
        } else if !self.restore() {
            self.new_tab("");
        }
    }

    /// An extra window: one blank tab, nothing restored (the session belongs to the oldest window).
    pub fn start_blank(self: &Rc<Self>) {
        self.new_tab("");
    }

    /// This is the oldest open window: the one whose tabs are the saved session.
    fn is_owner(self: &Rc<Self>) -> bool {
        windows().first().is_some_and(|b| Rc::ptr_eq(b, self))
    }

    /// A link from outside (another program, the command line): a tab for it.
    pub fn open_url(self: &Rc<Self>, text: &str) {
        if let Some(url) = omnibox::resolve_with(text, settings::get().engine.url()) {
            self.new_tab(&url);
        }
    }

    /// Last session's tabs come back as rows only: none costs a process until
    /// it is clicked, except the one that was in front.
    fn restore(self: &Rc<Self>) -> bool {
        let session: Session = store::load("session");
        if session.tabs.is_empty() {
            return false;
        }
        let (spaces, current) = space::repaired(session.spaces.clone(), session.space);
        let first = spaces[0].id;
        *self.spaces.borrow_mut() = spaces;
        self.space.set(current);
        let ids: Vec<u64> = session
            .tabs
            .iter()
            .map(|t| {
                let id = self.add_tab(&t.url, &t.title, None, false);
                // A tab from before spaces, or from one since deleted, is in the first.
                let known = self.spaces.borrow().iter().any(|s| s.id == t.space);
                if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|x| x.id == id) {
                    tab.space = if known { t.space } else { first };
                }
                if t.pinned {
                    self.set_pinned(id, true);
                }
                id
            })
            .collect();
        // Pairs come back as pairs, with their pages built when one is shown.
        for (i, saved) in session.tabs.iter().enumerate() {
            let other = saved.partner;
            let partner = other.and_then(|j| ids.get(j).copied());
            if let (Some(a), Some(b)) = (ids.get(i).copied(), partner) {
                if a != b && self.partner_of(a).is_none() && self.partner_of(b).is_none() {
                    // Whichever was saved as the left page goes on the left; an
                    // older file, which didn't say, has the earlier tab there.
                    let other_left = other.and_then(|j| session.tabs.get(j)).is_some_and(|t| t.left);
                    if other_left && !saved.left {
                        self.link(b, a);
                    } else {
                        self.link(a, b);
                    }
                }
            }
        }
        self.refresh_space_bar();
        self.apply_space();
        let front = ids.get(session.current).or(ids.first()).copied();
        // The one that was in front, if it is in the space that was.
        let in_front_space = front.filter(|id| self.tabs.borrow().iter().any(|t| t.id == *id && t.space == current));
        let pick = in_front_space.or_else(|| {
            self.tabs.borrow().iter().find(|t| t.space == current).map(|t| t.id)
        });
        match pick {
            Some(id) => self.select(id),
            None => self.new_tab(""),
        }
        true
    }

    fn touch(&self) {
        self.dirty.set(true);
    }

    fn save_session(&self) {
        self.dirty.set(false);
        let (tabs, current) = {
            let tabs = self.tabs.borrow();
            let current = tabs.iter().position(|t| Some(t.id) == self.current.get());
            // A private tab leaves nothing behind, the session included.
            let kept: Vec<&Tab> = tabs.iter().filter(|t| !t.private).collect();
            let current = current
                .and_then(|i| tabs.get(i))
                .and_then(|front| kept.iter().position(|t| t.id == front.id));
            let position = |id: u64| kept.iter().position(|t| t.id == id);
            (
                kept.iter()
                    .map(|t| TabState {
                        url: t.url.clone(),
                        title: t.title.clone(),
                        pinned: t.pinned,
                        space: t.space,
                        partner: t.partner.and_then(position),
                        left: t
                            .partner
                            .is_some_and(|p| self.pair_left.borrow().get(&Self::pair_key(t.id, p)) == Some(&t.id)),
                    })
                    .collect::<Vec<_>>(),
                current,
            )
        };
        let mut session = Session::from_tabs(&tabs, current);
        session.spaces = self.spaces.borrow().clone();
        session.space = self.space.get();
        store::save("session", &session);
    }

    /// Saved a moment after anything changes, and when the window closes.
    fn wire_window(self: &Rc<Self>) {
        dark::register(self);
        let this = Rc::downgrade(self);
        glib::timeout_add_seconds_local(2, move || match this.upgrade() {
            Some(b) if !b.gone.get() => {
                if b.dirty.get() && b.is_owner() {
                    b.save_session();
                }
                b.vault_idle();
                if b.history_dirty.replace(false) {
                    store::save("history", &*b.history.borrow());
                }
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
        let this = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if settings::get().keep_sign_ins {
                crate::web::keep_session_cookies();
            }
            if let Some(b) = this.upgrade() {
                if b.is_owner() {
                    b.save_session();
                }
                store::save("history", &*b.history.borrow());
                b.gone.set(true);
                // The next oldest window takes over the session, and writes it now.
                if let Some(next) = windows().first() {
                    next.save_session();
                }
            }
            glib::Propagation::Proceed
        });
    }

    /// Sign-ins that would end when the browser closes are kept once a minute, so a
    /// crash or a kill costs at most a minute of them. Once for the process, not per window.
    pub fn keep_sign_ins_forever() {
        glib::timeout_add_seconds_local(60, || {
            if settings::get().keep_sign_ins {
                crate::web::keep_session_cookies();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Dev: run steps at set times, `SEARCH_DO="3:type:git;6:action:history"`.
    /// `type` types into the field as a person would; `action` runs a window
    /// action by name.
    pub fn dev_steps(self: &Rc<Self>, spec: &str) {
        for step in spec.split(';') {
            let mut parts = step.splitn(3, ':');
            let (Some(secs), Some(kind), Some(arg)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let (Ok(secs), kind, arg) = (secs.parse::<u32>(), kind.to_owned(), arg.to_owned()) else { continue };
            let this = self.clone();
            glib::timeout_add_seconds_local_once(secs, move || match kind.as_str() {
                "type" => {
                    this.focus_address();
                    this.editing.set(true);
                    this.entry.set_text(&arg);
                    this.entry.set_position(-1);
                }
                "update" => this.dev_update(),
                "report" => {
                    // Dev: what windows exist, for a test to read.
                    let all = windows();
                    let line = format!("windows={} owner_tabs={}\n", all.len(), all.first().map_or(0, |b| b.tabs.borrow().len()));
                    let _ = std::fs::write(&arg, line);
                }
                "newwin" => {
                    if let Some(app) = this.window.application().and_downcast::<adw::Application>() {
                        crate::open_window(&app).present();
                    }
                }
                "closewin" => this.window.close(),
                "find" => {
                    if let Some(v) = this.current_view() {
                        this.find.open(&v);
                        this.find.set_text(&arg);
                    }
                }
                "js" => {
                    if let Some(v) = this.current_view() {
                        v.evaluate_javascript(&arg, Some(PICKER_WORLD), None, gio::Cancellable::NONE, |_| {});
                    }
                }
                "move" => {
                    if let Some((a, b)) = arg.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))) {
                        this.move_tab(a, b);
                    }
                }
                "go" => this.navigate(&arg),
                // Dev: what the mouse does with a tab (by its position): press it, start
                // dragging it, drop it on the left or right half, and let go.
                "mouse-drag" => {
                    let (n, side) = arg.split_once(',').unwrap_or((arg.as_str(), "right"));
                    let id = n.parse::<usize>().ok().and_then(|n| this.tabs.borrow().get(n).map(|t| t.id));
                    if let Some(id) = id {
                        this.tab_pressed(id);
                        this.drag_started(id);
                        this.split_with(id, side == "right");
                        this.drag_ended(id);
                    }
                }
                "keep-sessions" => crate::web::keep_session_cookies(),
                // Dev: a tab (by its position) dropped on the page's left or right half.
                "drop" => {
                    let (n, side) = arg.split_once(',').unwrap_or((arg.as_str(), "right"));
                    let id = n.parse::<usize>().ok().and_then(|n| this.tabs.borrow().get(n).map(|t| t.id));
                    if let Some(id) = id {
                        this.split_with(id, side == "right");
                    }
                }
                // Dev: the pointer reaches the left edge / leaves the column.
                "peek" => this.peek_enter(),
                "unfold-now" => this.unfold_sidebar(false),
                "peek-leave" => this.peek_leave(),
                // Dev: open Settings at a section.
                "settings" => this.show_settings(&arg),
                "shield-here" => {
                    if let Some(id) = this.current.get() {
                        this.toggle_shield_here(id);
                    }
                }
                // Dev: keep a sign-in as if its toast's Save had been pressed
                // (`host|user|password`), and pick an account to fill.
                "vault-save" => {
                    let mut p = arg.splitn(3, '|').map(str::to_owned);
                    if let (Some(h), Some(u), Some(pw)) = (p.next(), p.next(), p.next()) {
                        this.with_vault(Box::new(move |b| b.keep(&h, &u, &pw)));
                    }
                }
                "fill" => this.pick_account(&arg),
                "passwords" => this.open_passwords(),
                "space" => this.add_space(&arg),
                "goto-space" => {
                    if let Ok(n) = arg.parse::<usize>() {
                        let id = this.spaces.borrow().get(n).map(|s| s.id);
                        if let Some(id) = id {
                            this.switch_space(id);
                        }
                    }
                }
                "action" => {
                    let _ = gtk::prelude::WidgetExt::activate_action(&this.window, &format!("win.{arg}"), None);
                }
                _ => {}
            });
        }
    }

    /// Bring the nth tab forward (dev: `SEARCH_WAKE=secs:n`).
    pub fn select_nth(self: &Rc<Self>, n: usize) {
        let id = self.tabs.borrow().get(n).map(|t| t.id);
        if let Some(id) = id {
            self.select(id);
        }
    }

    /// Render the window to a PNG without touching the screen (dev:
    /// `SEARCH_SHOT=path`), for comparing against the original.
    pub fn shoot(&self, path: &str) -> bool {
        use gtk::gdk::prelude::PaintableExt;
        // Dev: `SEARCH_SHOT_OF=Settings` renders that window instead.
        let target: gtk::Window = match std::env::var("SEARCH_SHOT_OF") {
            Ok(title) => gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|t| t.downcast::<gtk::Window>().ok())
                .find(|w| w.title().is_some_and(|t| t == title))
                .unwrap_or_else(|| self.window.clone().upcast()),
            Err(_) => self.window.clone().upcast(),
        };
        let (w, h) = (target.width(), target.height());
        let paintable = gtk::WidgetPaintable::new(Some(&target));
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, w as f64, h as f64);
        let rendered = snapshot.to_node().and_then(|node| {
            let renderer = target.native()?.renderer()?;
            Some(renderer.render_texture(&node, None))
        });
        match rendered {
            Some(texture) => match texture.save_to_png(path) {
                Ok(()) => {
                    eprintln!("shot: {path}");
                    true
                }
                Err(e) => {
                    eprintln!("shot failed: {e}");
                    false
                }
            },
            None => {
                eprintln!("shot failed: nothing rendered ({w}x{h})");
                false
            }
        }
    }

    // ---- wiring ---------------------------------------------------------

    fn wire_field(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.entry.connect_activate(move |e| {
            if let Some(b) = this.upgrade() {
                let picked = b.offers.selected_key().filter(|_| b.offers_box.is_visible());
                b.navigate(&picked.unwrap_or_else(|| e.text().to_string()));
            }
        });

        let focus = gtk::EventControllerFocus::new();
        let this = Rc::downgrade(self);
        focus.connect_enter(move |_| {
            if let Some(b) = this.upgrade() {
                b.editing.set(true);
            }
        });
        let this = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(b) = this.upgrade() {
                b.editing.set(false);
                // Asked for over a page (Ctrl+L): put away when left.
                if b.asking.replace(false) {
                    b.sync_field();
                }
            }
        });
        self.entry.add_controller(focus);
    }

    fn wire_list(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, row| {
            let (Some(b), Some(row)) = (this.upgrade(), row) else { return };
            if let Ok(id) = row.widget_name().parse::<u64>() {
                // The line a pair shares is the left page's: showing it for the
                // right page being in front isn't a choice of the left one.
                if b.current.get().is_some_and(|cur| b.display_id(cur) == id) {
                    return;
                }
                b.select(id);
            }
        });
    }

    fn install_actions(self: &Rc<Self>, app: &adw::Application) {
        // The actions hold the browser for the life of the window; the cycle
        // is broken when the process exits.
        let add = |name: &str, accels: &[&str], f: Rc<dyn Fn(&Rc<Browser>)>| {
            let action = gio::SimpleAction::new(name, None);
            let b = self.clone();
            action.connect_activate(move |_, _| f(&b));
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.{name}"), accels);
        };

        add("focus-address", &["<Ctrl>L"], Rc::new(|b| b.focus_address()));
        add("new-tab", &["<Ctrl>T"], Rc::new(|b| b.new_tab("")));
        add("new-window", &["<Ctrl>N"], Rc::new(|b| {
            if let Some(app) = b.window.application().and_downcast::<adw::Application>() {
                crate::open_window(&app).present();
            }
        }));
        add("close-tab", &["<Ctrl>W"], Rc::new(|b| {
            if let Some(id) = b.current.get() {
                b.close_tab(id);
            }
        }));
        add("reload", &["<Ctrl>R", "F5"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.reload();
            }
        }));
        add("reload-origin", &["<Ctrl><Alt>R", "<Shift>F5"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.reload_bypass_cache();
            }
        }));
        add("back", &["<Alt>Left", "<Ctrl>bracketleft"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.go_back();
            }
        }));
        add("forward", &["<Alt>Right", "<Ctrl>bracketright"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.go_forward();
            }
        }));
        add("next-tab", &["<Ctrl>Tab", "<Ctrl><Shift>bracketright", "<Ctrl><Shift>braceright"], Rc::new(|b| b.step_tab(1)));
        add("prev-tab", &["<Ctrl><Shift>Tab", "<Ctrl><Shift>bracketleft", "<Ctrl><Shift>braceleft"], Rc::new(|b| b.step_tab(-1)));
        add("toggle-sidebar", &["<Ctrl>S"], Rc::new(|b| {
            b.fold_tabs();
        }));
        add("escape", &["Escape"], Rc::new(|b| {
            if b.find.is_open() {
                b.find.close();
                if let Some(v) = b.current_view() {
                    v.grab_focus();
                }
                return;
            }
            if b.any_panel_open() {
                b.close_panels();
                b.sync_field();
                if let Some(v) = b.current_view() {
                    v.grab_focus();
                }
                return;
            }
            b.offers_box.set_visible(false);
            b.hide_fill();
            if b.asking.replace(false) {
                b.sync_field();
                if let Some(v) = b.current_view() {
                    v.grab_focus();
                }
            }
        }));
        add("reopen-tab", &["<Ctrl><Shift>T"], Rc::new(|b| {
            let last = b.closed.borrow_mut().pop();
            if let Some((url, title)) = last {
                let id = b.add_tab(&url, &title, None, false);
                b.select(id);
            }
        }));
        add("duplicate-tab", &["<Ctrl>D"], Rc::new(|b| {
            let url = b.current_url();
            if !url.is_empty() {
                b.new_tab(&url);
            }
        }));
        add("copy-address", &["<Ctrl><Shift>C"], Rc::new(|b| {
            let url = b.current_url();
            if !url.is_empty() {
                b.window.clipboard().set_text(&url);
            }
        }));
        add("paste-go", &["<Ctrl><Shift>V"], Rc::new(|b| {
            let this = b.clone();
            b.window.clipboard().read_text_async(gio::Cancellable::NONE, move |text| {
                if let Ok(Some(text)) = text {
                    this.navigate(&text);
                }
            });
        }));
        add("find", &["<Ctrl>F"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                b.find.open(&v);
            }
        }));
        add("layout", &["<Ctrl><Shift>S"], Rc::new(|b| b.toggle_layout()));
        add("pin-tab", &["<Ctrl><Shift>P"], Rc::new(|b| {
            if let Some(id) = b.current.get() {
                let pinned = b.tabs.borrow().iter().any(|t| t.id == id && t.pinned);
                b.set_pinned(id, !pinned);
            }
        }));
        add("settings", &["<Ctrl>comma"], Rc::new(|b| {
            b.show_settings("general");
        }));
        add("hide", &["<Ctrl><Shift>H"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.evaluate_javascript(PICK_JS, Some(PICKER_WORLD), None, gio::Cancellable::NONE, |_| {});
                v.grab_focus();
            }
        }));
        add("hidden-here", &["<Ctrl><Shift>U"], Rc::new(|b| b.open_hidden()));
        add("reader", &["<Ctrl><Shift>R"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                v.evaluate_javascript(READER_JS, Some(PICKER_WORLD), None, gio::Cancellable::NONE, |_| {});
            }
        }));
        add("private-tab", &["<Ctrl><Shift>N"], Rc::new(|b| {
            let id = b.add_tab("", "", None, true);
            b.select(id);
            b.focus_address();
        }));
        add("downloads", &["<Ctrl><Shift>J"], Rc::new(|b| b.open_downloads()));
        add("bookmark", &["<Ctrl><Shift>B"], Rc::new(|b| b.toggle_bookmark()));
        add("bookmarks", &["<Ctrl><Alt>B"], Rc::new(|b| b.open_bookmarks()));
        add("history", &["<Ctrl>Y"], Rc::new(|b| b.open_history()));
        add("tab-switcher", &["<Ctrl>K"], Rc::new(|b| b.open_tab_switcher()));
        add("new-space", &["<Ctrl><Alt>S"], Rc::new(|b| b.new_space()));
        add("space-rename", &[], Rc::new(|b| b.rename_space(b.menu_space.get())));
        add("space-delete", &[], Rc::new(|b| b.delete_space(b.menu_space.get())));
        add("outline", &["<Ctrl><Shift>O"], Rc::new(|b| b.open_outline()));
        add("translate", &["<Ctrl><Shift>Y"], Rc::new(|b| b.translate_page()));
        add("zoom-in", &["<Ctrl>plus", "<Ctrl>equal"], Rc::new(|b| b.zoom(Some(0.1))));
        add("zoom-out", &["<Ctrl>minus"], Rc::new(|b| b.zoom(Some(-0.1))));
        add("zoom-reset", &["<Ctrl>0"], Rc::new(|b| b.zoom(None)));
        add("print", &["<Ctrl>P"], Rc::new(|b| {
            if let Some(v) = b.current_view() {
                webkit6::PrintOperation::new(&v).run_dialog(Some(&b.window));
            }
        }));
        add("permissions", &[], Rc::new(|b| b.open_permissions()));
        add("passwords", &["<Ctrl><Alt>L"], Rc::new(|b| b.open_passwords()));
        add("vault-lock", &[], Rc::new(|b| b.lock_vault(true)));
        add("vault-change", &[], Rc::new(|b| b.change_master()));
        add("split", &["<Ctrl><Alt>N"], Rc::new(|b| b.split_current()));
        add("pane-other", &["<Ctrl><Alt>Left", "<Ctrl><Alt>Right"], Rc::new(|b| {
            let partner = b.current.get().and_then(|id| b.partner_of(id));
            if let Some(partner) = partner {
                b.select(partner);
            }
        }));
        add("menu-split", &[], Rc::new(|b| {
            let id = b.menu_tab.get();
            b.select(id);
            b.split_current();
        }));
        add("menu-unsplit", &[], Rc::new(|b| b.unlink(b.menu_tab.get())));
        add("menu-shield", &[], Rc::new(|b| b.toggle_shield_here(b.menu_tab.get())));
        add("menu-dark", &[], Rc::new(|b| b.toggle_dark_here(b.menu_tab.get())));
        add("menu-awake", &[], Rc::new(|b| b.toggle_awake_here(b.menu_tab.get())));
        add("menu-pin", &[], Rc::new(|b| {
            let id = b.menu_tab.get();
            let pinned = b.tabs.borrow().iter().any(|t| t.id == id && t.pinned);
            b.set_pinned(id, !pinned);
        }));
        add("menu-duplicate", &[], Rc::new(|b| {
            let id = b.menu_tab.get();
            let url = b.tabs.borrow().iter().find(|t| t.id == id).map(|t| t.url.clone());
            if let Some(url) = url.filter(|u| !u.is_empty()) {
                b.new_tab(&url);
            }
        }));
        add("menu-copy", &[], Rc::new(|b| {
            let id = b.menu_tab.get();
            let url = b.tabs.borrow().iter().find(|t| t.id == id).map(|t| t.url.clone());
            if let Some(url) = url.filter(|u| !u.is_empty()) {
                b.window.clipboard().set_text(&url);
            }
        }));
        add("menu-close", &[], Rc::new(|b| b.close_tab(b.menu_tab.get())));
        add("menu-close-others", &[], Rc::new(|b| {
            let keep = b.menu_tab.get();
            let others: Vec<u64> =
                b.tabs.borrow().iter().filter(|t| t.id != keep && !t.pinned).map(|t| t.id).collect();
            for id in others {
                b.close_tab(id);
            }
            b.select(keep);
        }));
        add("close-window", &[], Rc::new(|b| b.window.close()));
        add("minimize", &[], Rc::new(|b| b.window.minimize()));
        add("zoom", &["F11"], Rc::new(|b| {
            b.window.set_fullscreened(!b.window.is_fullscreen());
        }));

        for n in 1..=9usize {
            let action = gio::SimpleAction::new(&format!("tab-{n}"), None);
            let b = self.clone();
            action.connect_activate(move |_, _| b.jump_to(n));
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.tab-{n}"), &[&format!("<Ctrl>{n}")]);

            // Alt+1…9 go to a space, the way Control+1…9 do in the original.
            let action = gio::SimpleAction::new(&format!("space-{n}"), None);
            let b = self.clone();
            action.connect_activate(move |_, _| {
                let id = b.spaces.borrow().get(n - 1).map(|s| s.id);
                if let Some(id) = id {
                    b.switch_space(id);
                }
            });
            self.window.add_action(&action);
            app.set_accels_for_action(&format!("win.space-{n}"), &[&format!("<Alt>{n}")]);
        }
    }

    // ---- tabs -----------------------------------------------------------

    fn new_tab(self: &Rc<Self>, url: &str) {
        let id = self.add_tab(url, "", None, false);
        self.select(id);
        if url.is_empty() {
            self.focus_address();
        }
    }

    /// A row in the column, with no page behind it yet.
    fn add_tab(self: &Rc<Self>, url: &str, title: &str, group: Option<u64>, private: bool) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);

        // A blank tab carries the glass until it has a page's own mark.
        let icon = gtk::Image::new();
        icon.set_pixel_size(15);
        if private {
            icon.set_icon_name(Some("view-conceal-symbolic"));
            icon.set_pixel_size(13);
        } else if url.is_empty() {
            icon.set_icon_name(Some("system-search-symbolic"));
            icon.set_pixel_size(13);
        }
        let letter = gtk::Label::new(Some(&omnibox::initial_for(url)));
        letter.add_css_class("mark-letter");
        let mark = gtk::Stack::new();
        mark.add_css_class("mark");
        mark.add_named(&letter, Some("letter"));
        mark.add_named(&icon, Some("icon"));
        mark.set_valign(gtk::Align::Center);
        if url.is_empty() || private {
            mark.set_visible_child_name("icon");
        }

        let label = gtk::Label::builder()
            .label(if !title.is_empty() {
                title.to_owned()
            } else if url.is_empty() {
                "New tab".to_owned()
            } else {
                omnibox::label_for(url)
            })
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("tab-close");
        close.set_valign(gtk::Align::Center);
        let this = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.close_tab(id);
            }
        });

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.append(&mark);
        content.append(&label);
        content.append(&close);

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&content));
        row.set_widget_name(&id.to_string());
        row.add_css_class("tab-row");
        self.list.append(&row);
        self.wire_row(&row, id);

        // The same tab as a pill, for the strip across the top.
        let pill = gtk::Button::new();
        pill.set_hexpand(false);
        pill.set_halign(gtk::Align::Start);
        pill.add_css_class("tab-pill");
        pill.set_size_request(168, -1);
        let this = Rc::downgrade(self);
        pill.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.select(id);
            }
        });
        self.wire_row(&pill, id);
        self.strip.append(&pill);

        // On a line shared by a pair, each half is its own tab: a click selects
        // it, and a right-click is its menu. On its own line the row answers.
        content.add_css_class("pane-body");
        let half = content.clone().upcast::<gtk::Widget>();
        let pick = gtk::GestureClick::builder().button(1).build();
        let this = Rc::downgrade(self);
        let over = half.clone();
        pick.connect_pressed(move |g, _, x, y| {
            let Some(b) = this.upgrade() else { return };
            // The close button is the button's own: claiming this press would
            // cancel its click.
            if b.partner_of(id).is_some() && !on_close_button(&over, x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
                b.select(id);
            }
        });
        content.add_controller(pick);
        // On a shared line the close button shows only under the pointer, so the
        // title has the room.
        let hover = gtk::EventControllerMotion::new();
        let this = Rc::downgrade(self);
        let shown = close.clone();
        hover.connect_enter(move |_, _, _| {
            if this.upgrade().is_some_and(|b| b.partner_of(id).is_some()) {
                shown.set_visible(true);
            }
        });
        let this = Rc::downgrade(self);
        let hidden = close.clone();
        hover.connect_leave(move |_| {
            if this.upgrade().is_some_and(|b| b.partner_of(id).is_some()) {
                hidden.set_visible(false);
            }
        });
        content.add_controller(hover);
        let menu = gtk::GestureClick::builder().button(3).build();
        let this = Rc::downgrade(self);
        let half = half.clone();
        menu.connect_pressed(move |g, _, x, y| {
            let Some(b) = this.upgrade() else { return };
            if b.partner_of(id).is_some() {
                g.set_state(gtk::EventSequenceState::Claimed);
                b.popup_tab_menu(id, &half, x, y);
            }
        });
        content.add_controller(menu);

        self.tabs.borrow_mut().push(Tab {
            id,
            url: url.to_owned(),
            title: title.to_owned(),
            private,
            shielded: false,
            partner: None,
            space: self.space.get(),
            had_page: false,
            pinned: false,
            tile: None,
            group: group.unwrap_or(id),
            view: None,
            content: None,
            row,
            pill,
            body: content.clone(),
            close: close.clone(),
            label,
            mark,
            icon,
            letter,
            last_seen: Instant::now(),
            scroll: (0.0, 0.0),
        });
        {
            let tabs = self.tabs.borrow();
            if let Some(t) = tabs.last() {
                self.place_body(t);
            }
        }
        self.touch();
        id
    }

    /// The field is always there on a blank tab, and over a page only while
    /// it was asked for.
    fn sync_field(&self) {
        let blank = self
            .current
            .get()
            .and_then(|id| {
                self.tabs.borrow().iter().find(|t| t.id == id).map(|t| t.url.is_empty() && t.view.is_none())
            })
            .unwrap_or(true);
        let shown = (blank || self.asking.get()) && !self.any_panel_open();
        self.field.set_visible(shown);
        if !shown {
            self.offers_box.set_visible(false);
        }
    }

    fn select(self: &Rc<Self>, id: u64) {
        if self.current.get() == Some(id) {
            return;
        }
        let Some((row, url, has_view, space)) = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == id)
            .map(|t| (t.row.clone(), t.url.clone(), t.view.is_some(), t.space))
        else {
            return;
        };
        // A tab in another space brings that space with it.
        if space != self.space.get() {
            self.space.set(space);
            self.apply_space();
            self.refresh_space_bar();
        }
        self.last_in_space.borrow_mut().insert(space, id);

        self.find.close();
        self.stamp(self.current.get());
        self.stamp(Some(id));
        self.current.set(Some(id));
        // Re-enters through row-selected, which returns early now. A pinned
        // tab has a tile, not a row, to show it is in front; a tab in a pair
        // shows on the pair's shared line.
        if self.tabs.borrow().iter().any(|t| t.id == id && t.pinned) {
            self.list.unselect_all();
        } else {
            let shown = self.display_row(id).unwrap_or(row);
            self.list.select_row(Some(&shown));
        }
        self.sync_pins();
        self.sync_pills();

        self.asking.set(false);
        if url.is_empty() && !has_view {
            self.stack.set_visible_child_name(BLANK);
            self.entry.set_text("");
            self.sync_field();
            self.entry.grab_focus();
        } else {
            self.touch();
            if !has_view {
                self.create_view(id, None);
            }
            // Both pages of a split pair are there to be shown.
            if let Some(partner) = self.partner_of(id) {
                self.ensure_view(partner);
            }
            self.show(id);
            self.entry.set_text(&url);
            self.sync_field();
            // The page has the keyboard at once: scroll and type go to it, not
            // to the row that was just clicked.
            if let Some(v) = self.current_view() {
                v.grab_focus();
            }
        }
    }

    fn close_tab(self: &Rc<Self>, id: u64) {
        let Some(idx) = self.tabs.borrow().iter().position(|t| t.id == id) else { return };
        // Closing one page of a pair gives the other the whole area.
        if self.partner_of(id).is_some() {
            self.unlink(id);
        }
        let tab = self.tabs.borrow_mut().remove(idx);
        if !tab.url.is_empty() {
            let mut closed = self.closed.borrow_mut();
            closed.push((tab.url.clone(), tab.title.clone()));
            let over = closed.len().saturating_sub(25);
            closed.drain(..over);
        }
        self.touch();
        if let Some(tile) = &tab.tile {
            if let Some(child) = tile.parent() {
                self.pins.remove(&child);
            }
        }
        if self.menu.parent().is_some_and(|p| p == *tab.row.upcast_ref::<gtk::Widget>()) {
            self.menu.unparent();
        }
        self.list.remove(&tab.row);
        if tab.pill.parent().is_some() {
            self.strip.remove(&tab.pill);
        }
        if let Some(view) = &tab.view {
            self.stack.remove(view);
        }

        if self.current.get() == Some(id) {
            self.current.set(None);
            let next = {
                let tabs = self.tabs.borrow();
                tabs.get(idx.min(tabs.len().saturating_sub(1))).map(|t| t.id)
            };
            match next {
                Some(next) => self.select(next),
                None => self.new_tab(""),
            }
        }
    }

    fn step_tab(self: &Rc<Self>, delta: isize) {
        let target = {
            let space = self.space.get();
            let tabs = self.tabs.borrow();
            let here: Vec<&Tab> = tabs.iter().filter(|t| t.space == space).collect();
            let Some(cur) = here.iter().position(|t| Some(t.id) == self.current.get()) else { return };
            let len = here.len() as isize;
            here[(cur as isize + delta).rem_euclid(len) as usize].id
        };
        self.select(target);
    }

    /// Ctrl/Alt+1…8 jump to that tab; 9 is always the last one.
    fn jump_to(self: &Rc<Self>, n: usize) {
        let target = {
            let space = self.space.get();
            let tabs = self.tabs.borrow();
            let here: Vec<&Tab> = tabs.iter().filter(|t| t.space == space).collect();
            let idx = if n == 9 { here.len().checked_sub(1) } else { Some(n - 1) };
            idx.and_then(|i| here.get(i)).map(|t| t.id)
        };
        if let Some(id) = target {
            self.select(id);
        }
    }

    fn current_url(&self) -> String {
        let id = self.current.get();
        id.and_then(|id| self.tabs.borrow().iter().find(|t| t.id == id).map(|t| t.url.clone()))
            .unwrap_or_default()
    }

    fn current_view(&self) -> Option<WebView> {
        let id = self.current.get()?;
        self.tabs.borrow().iter().find(|t| t.id == id)?.view.clone()
    }

    fn focus_address(&self) {
        self.asking.set(true);
        self.field.set_visible(true);
        self.entry.grab_focus();
    }

    // ---- pages ----------------------------------------------------------

    fn navigate(self: &Rc<Self>, text: &str) {
        let (Some(url), Some(id)) = (omnibox::resolve_with(text, settings::get().engine.url()), self.current.get()) else { return };

        let has_view = {
            let mut tabs = self.tabs.borrow_mut();
            let Some(tab) = tabs.iter_mut().find(|t| t.id == id) else { return };
            tab.url = url.clone();
            tab.label.set_label(&omnibox::label_for(&url));
            tab.letter.set_label(&omnibox::initial_for(&url));
            tab.mark.set_visible_child_name("letter");
            tab.view.is_some()
        };

        if has_view {
            if let Some(v) = self.current_view() {
                v.load_uri(&url);
            }
        } else {
            self.create_view(id, None); // loads the tab's url
        }
        if let Some(partner) = self.partner_of(id) {
            self.ensure_view(partner);
        }
        self.show(id);
        self.entry.set_text(&url);
        self.asking.set(false);
        self.offers_box.set_visible(false);
        self.sync_field();
        if let Some(v) = self.current_view() {
            v.grab_focus();
        }
    }

    /// The page behind a tab. With `related`, it is the page a script opened
    /// (a link to a new window, `window.open`): WebKit wants it to share its
    /// opener's process, and loads the request in it itself.
    fn create_view(self: &Rc<Self>, id: u64, related: Option<&WebView>) -> WebView {
        let url = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.url.clone())
            .unwrap_or_default();

        // Its own content manager, so the ad list can be taken off for a site
        // that it breaks without touching the others.
        let content = webkit6::UserContentManager::new();
        let host = self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| curtain::site_of(&t.url));
        let shielded = !host.as_deref().is_some_and(|h| settings::get().shield_paused.iter().any(|p| p == h));
        if shielded {
            shield::shared().protect(&content);
        }
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.shielded = shielded && settings::get().shield;
        }
        self.hide_things_on(&content);
        dark::attach(&content);
        content.register_script_message_handler("vault", Some(passwords::VAULT_WORLD));
        content.connect_script_message_received(Some("vault"), {
            let weak = Rc::downgrade(self);
            move |_, value| {
                if let Some(b) = weak.upgrade() {
                    b.vault_message(id, &value.to_str());
                }
            }
        });
        content.add_script(&webkit6::UserScript::for_world(
            passwords::VAULT_JS,
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserScriptInjectionTime::End,
            passwords::VAULT_WORLD,
            &[],
            &[],
        ));
        content.register_script_message_handler("curtain", Some(PICKER_WORLD));
        content.connect_script_message_received(Some("curtain"), {
            let weak = Rc::downgrade(self);
            move |_, value| {
                if let Some(b) = weak.upgrade() {
                    b.hide_picked(id, &value.to_str());
                }
            }
        });
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.content = Some(content.clone());
        }
        let mut builder = WebView::builder()
            .user_content_manager(&content)
            .settings(&frugal_settings());
        if let Some(opener) = related {
            builder = builder.related_view(opener);
        } else if !self.tabs.borrow().iter().any(|t| t.id == id && t.private) {
            // An ordinary tab: the session that keeps its cookies and storage.
            builder = builder.network_session(&crate::web::session());
        } else {
            // Its own cookie jar; gone with the tab.
            let session = webkit6::NetworkSession::new_ephemeral();
            downloads::watch(&session, self.downloads.clone(), self.speaker(), self.download_done());
            builder = builder.network_session(&session);
        }
        let view = builder.build();
        view.set_hexpand(true);
        view.set_vexpand(true);
        // Until the page paints, the window's own ground: no white flash in a dark window.
        self.paint_view(&view);
        // The back and forward buttons of a mouse. Claimed here so the page doesn't act on
        // them too.
        let buttons = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        buttons.connect_pressed({
            let view = view.clone();
            move |gesture, _, _, _| match gesture.current_button() {
                8 => {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    view.go_back();
                }
                9 => {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    view.go_forward();
                }
                _ => {
                    gesture.set_state(gtk::EventSequenceState::Denied);
                }
            }
        });
        view.add_controller(buttons);
        self.mount(id, &view);

        let weak: Weak<Self> = Rc::downgrade(self);
        view.connect_title_notify({
            let weak = weak.clone();
            move |v| {
                if let Some(b) = weak.upgrade() {
                    b.on_title(id, v.title().map(|s| s.to_string()));
                }
            }
        });
        view.connect_uri_notify({
            let weak = weak.clone();
            move |v| {
                if let Some(b) = weak.upgrade() {
                    b.on_uri(id, v.uri().map(|s| s.to_string()));
                }
            }
        });
        // A page asking for a new window gets a tab; asking to close itself
        // closes its tab.
        view.connect_create({
            let weak = weak.clone();
            move |opener, _| {
                let browser = weak.upgrade()?;
                Some(browser.open_related(opener).upcast::<gtk::Widget>())
            }
        });
        view.connect_close({
            let weak = weak.clone();
            move |_| {
                if let Some(b) = weak.upgrade() {
                    b.close_tab(id);
                }
            }
        });
        // WebKit only refuses what it can't show; turning that into a file is
        // up to the browser: a type it can't display, or a server that says
        // the response is an attachment.
        view.connect_decide_policy({
            move |_, decision, kind| {
            if kind != webkit6::PolicyDecisionType::Response {
                return false;
            }
            let Some(response) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>() else {
                return false;
            };
            let attachment = response
                .response()
                .and_then(|r| r.http_headers())
                .and_then(|h| h.one("Content-Disposition"))
                .is_some_and(|d| d.trim_start().to_ascii_lowercase().starts_with("attachment"));
            if attachment || !response.is_mime_type_supported() {
                decision.download();
                return true;
            }
            false
            }
        });
        // A page asking to use something: asked once per site, and remembered.
        view.connect_permission_request({
            let weak = weak.clone();
            move |_, request| {
                let Some(b) = weak.upgrade() else { return false };
                b.on_permission(id, request)
            }
        });
        // Notifications the person allowed are shown by the desktop.
        view.connect_show_notification({
            let weak = weak.clone();
            move |_, notification| {
                let Some(b) = weak.upgrade() else { return false };
                b.show_notification(notification);
                true
            }
        });
        // A video going full screen takes the whole window, and gives it back.
        view.connect_enter_fullscreen({
            let weak = weak.clone();
            move |_| {
                if let Some(b) = weak.upgrade() {
                    b.set_page_fullscreen(true);
                }
                false
            }
        });
        view.connect_leave_fullscreen({
            let weak = weak.clone();
            move |_| {
                if let Some(b) = weak.upgrade() {
                    b.set_page_fullscreen(false);
                }
                false
            }
        });
        view.connect_load_changed({
            let weak = weak.clone();
            move |v, event| {
                if event == webkit6::LoadEvent::Started {
                    if let (Some(b), Some(uri)) = (weak.upgrade(), v.uri()) {
                        b.tune_shield(id, &uri);
                        b.translated.borrow_mut().remove(&id);
                    }
                }
                if event == webkit6::LoadEvent::Committed {
                    if let Some(b) = weak.upgrade() {
                        if let Some(t) = b.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
                            t.had_page = true;
                        }
                    }
                }
                if event == webkit6::LoadEvent::Finished {
                    if let Some(b) = weak.upgrade() {
                        b.record_visit(id, v.uri().as_deref(), v.title().as_deref());
                    }
                }
            }
        });
        view.connect_favicon_notify({
            let weak = weak.clone();
            move |v| {
                if let Some(b) = weak.upgrade() {
                    b.on_favicon(id, v.favicon());
                }
            }
        });

        let scroll = {
            let mut tabs = self.tabs.borrow_mut();
            let tab = tabs.iter_mut().find(|t| t.id == id);
            match tab {
                Some(tab) => {
                    tab.view = Some(view.clone());
                    std::mem::take(&mut tab.scroll)
                }
                None => (0.0, 0.0),
            }
        };
        if related.is_some() {
            return view;
        }
        if scroll != (0.0, 0.0) {
            // Back where it was, once the page is there to be scrolled.
            let done = Cell::new(false);
            view.connect_load_changed(move |v, event| {
                if event == webkit6::LoadEvent::Finished && !done.replace(true) {
                    v.evaluate_javascript(
                        &format!("window.scrollTo({}, {})", scroll.0, scroll.1),
                        None,
                        None,
                        gio::Cancellable::NONE,
                        |_| {},
                    );
                }
            });
        }
        // The first loads wait for the ad list, a second at most.
        let weak_view = view.downgrade();
        shield::shared().when_ready(move || {
            if let Some(view) = weak_view.upgrade() {
                view.load_uri(&url);
            }
        });
        view
    }

    /// A tab for a page another page opened.
    fn open_related(self: &Rc<Self>, opener: &WebView) -> WebView {
        let group = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.view.as_ref() == Some(opener))
            .map(|t| t.group);
        let private = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.view.as_ref() == Some(opener))
            .is_some_and(|t| t.private);
        let id = self.add_tab("", "", group, private);
        let view = self.create_view(id, Some(opener));
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.view = Some(view.clone());
        }
        self.select(id);
        view
    }

    // ---- history, offers and panels ---------------------------------------

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn record_visit(&self, id: u64, url: Option<&str>, title: Option<&str>) {
        let Some(url) = url else { return };
        if self.tabs.borrow().iter().any(|t| t.id == id && t.private) {
            return;
        }
        self.history.borrow_mut().record(url, title.unwrap_or(""), Self::now());
        self.history_dirty.set(true);
    }

    fn items_for_history(&self, query: &str, limit: usize) -> Vec<Item> {
        self.history
            .borrow()
            .search(query, limit, Self::now())
            .into_iter()
            .map(|v| Item {
                title: if v.title.is_empty() { v.url.clone() } else { v.title.clone() },
                detail: omnibox::label_for(&v.url),
                key: v.url.clone(),
            })
            .collect()
    }

    /// The places it thinks you mean, under the field, as you type.
    fn wire_offers(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.entry.connect_changed(move |e| {
            let Some(b) = this.upgrade() else { return };
            let query = e.text().to_string();
            // Only what is typed: the field filling itself with the page's
            // address must not open a list.
            let typing = b.editing.get() && !query.trim().is_empty();
            let items = if typing { b.items_for_history(&query, 6) } else { Vec::new() };
            b.offers_box.set_visible(!items.is_empty());
            b.offers.set(items);
        });

        let keys = gtk::EventControllerKey::new();
        let this = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(b) = this.upgrade() else { return glib::Propagation::Proceed };
            if !b.offers_box.is_visible() {
                return glib::Propagation::Proceed;
            }
            match key {
                gtk::gdk::Key::Down => b.offers.move_selection(1),
                gtk::gdk::Key::Up => b.offers.move_selection(-1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);

        let this = Rc::downgrade(self);
        self.offers.root.connect_row_activated(move |_, row| {
            if let Some(b) = this.upgrade() {
                if let Some(key) = b.offers.key_at(row.index()) {
                    b.navigate(&key);
                }
            }
        });
    }

    // ---- split view -------------------------------------------------------
    //
    // Two tabs shown side by side. Each keeps its row; the pair shares one
    // area, a Paned holding both pages. Closing one gives the other the
    // whole area back.

    fn partner_of(&self, id: u64) -> Option<u64> {
        self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| t.partner)
    }

    fn pair_key(a: u64, b: u64) -> String {
        format!("pair-{}-{}", a.min(b), a.max(b))
    }

    /// The area that shows a tab: its own page, or its pair's.
    fn show(&self, id: u64) {
        let name = match self.partner_of(id) {
            Some(p) => Self::pair_key(id, p),
            None => id.to_string(),
        };
        self.stack.set_visible_child_name(&name);
        // The page with the keyboard is outlined, when there are two.
        for t in self.tabs.borrow().iter() {
            if let Some(view) = &t.view {
                if t.id == id && t.partner.is_some() {
                    view.add_css_class("pane-live");
                } else {
                    view.remove_css_class("pane-live");
                }
            }
        }
    }

    fn ensure_view(self: &Rc<Self>, id: u64) {
        let needs = self.tabs.borrow().iter().any(|t| t.id == id && t.view.is_none() && !t.url.is_empty());
        if needs {
            self.create_view(id, None);
        }
    }

    /// Where a page goes: in its pair's area, or the stack on its own.
    fn mount(&self, id: u64, view: &WebView) {
        if let Some(p) = self.partner_of(id) {
            let key = Self::pair_key(id, p);
            let on_left = self.pair_left.borrow().get(&key).is_some_and(|l| *l == id);
            if let Some(paned) = self.panes.borrow().get(&key) {
                if on_left {
                    paned.set_start_child(Some(view));
                } else {
                    paned.set_end_child(Some(view));
                }
                return;
            }
        }
        self.stack.add_named(view, Some(&id.to_string()));
    }

    /// Two tabs become a pair; pages that exist move into the shared area.
    /// `a` becomes the page on the left, `b` the one on the right.
    fn link(self: &Rc<Self>, a: u64, b: u64) {
        if a == b || self.partner_of(a).is_some() || self.partner_of(b).is_some() {
            return;
        }
        let key = Self::pair_key(a, b);
        self.pair_left.borrow_mut().insert(key.clone(), a);
        let paned = gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .resize_start_child(true)
            .resize_end_child(true)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .hexpand(true)
            .vexpand(true)
            .build();
        paned.add_css_class("pair");
        // Half and half: once it has a width to halve, the first time it shows.
        let placed = Cell::new(false);
        paned.connect_map(move |paned| {
            if placed.replace(true) {
                return;
            }
            let paned = paned.clone();
            glib::idle_add_local_once(move || {
                if paned.width() > 0 {
                    paned.set_position(paned.width() / 2);
                }
            });
        });
        let views: Vec<(u64, Option<WebView>)> = {
            let mut tabs = self.tabs.borrow_mut();
            for t in tabs.iter_mut() {
                if t.id == a {
                    t.partner = Some(b);
                } else if t.id == b {
                    t.partner = Some(a);
                }
            }
            tabs.iter().filter(|t| t.id == a || t.id == b).map(|t| (t.id, t.view.clone())).collect()
        };
        self.panes.borrow_mut().insert(key.clone(), paned.clone());
        self.stack.add_named(&paned, Some(&key));
        for (id, view) in views {
            if let Some(view) = view {
                self.stack.remove(&view);
                self.mount(id, &view);
            }
        }
        // In the column the two share one line, side by side.
        self.rebuild_pair_row(a);
        for id in [a, b] {
            if let Some(t) = self.tabs.borrow().iter().find(|t| t.id == id) {
                self.show_tab_widgets(t);
            }
        }
        self.sync_pills();
        self.touch();
    }

    /// The pair is two tabs again, each with a page of its own.
    fn unlink(self: &Rc<Self>, id: u64) {
        let Some(partner) = self.partner_of(id) else { return };
        let key = Self::pair_key(id, partner);
        let Some(paned) = self.panes.borrow_mut().remove(&key) else { return };
        self.pair_left.borrow_mut().remove(&key);
        paned.set_start_child(None::<&gtk::Widget>);
        paned.set_end_child(None::<&gtk::Widget>);
        let views: Vec<(u64, Option<WebView>)> = {
            let mut tabs = self.tabs.borrow_mut();
            for t in tabs.iter_mut() {
                if t.id == id || t.id == partner {
                    t.partner = None;
                }
            }
            tabs.iter().filter(|t| t.id == id || t.id == partner).map(|t| (t.id, t.view.clone())).collect()
        };
        self.stack.remove(&paned);
        for (tab, view) in views {
            if let Some(view) = view {
                view.remove_css_class("pane-live");
                self.stack.add_named(&view, Some(&tab.to_string()));
            }
        }
        // Each tab takes its own line in the column again.
        if let Some(row) = self.pair_boxes.borrow_mut().remove(&key) {
            layout::detach(&row);
        }
        for tab in [id, partner] {
            if let Some(t) = self.tabs.borrow().iter().find(|t| t.id == tab) {
                t.body.remove_css_class("focus");
                t.close.set_visible(true);
                t.row.remove_css_class("paired");
                t.pill.remove_css_class("paired");
                self.place_body(t);
                self.show_tab_widgets(t);
            }
        }
        self.sync_pills();
        if let Some(front) = self.current.get() {
            self.show(front);
        }
        self.touch();
    }

    /// The page in front, and a new one beside it, ready for an address.
    fn split_current(self: &Rc<Self>) {
        let Some(id) = self.current.get() else { return };
        if self.partner_of(id).is_some() {
            return;
        }
        // A blank tab has nothing to split from.
        if self.tabs.borrow().iter().any(|t| t.id == id && t.url.is_empty() && t.view.is_none()) {
            return;
        }
        let space = self.space.get();
        let new = self.add_tab("", "", None, false);
        if let Some(t) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == new) {
            t.space = space;
        }
        // The new page exists at once, blank, so the pair has two pages to show.
        self.link(id, new);
        self.create_view(new, None);
        self.select(new);
        self.focus_address();
    }

    // ---- spaces -----------------------------------------------------------

    /// Only the tabs of the space in front are shown; the column takes its
    /// wash of colour.
    fn apply_space(&self) {
        let current = self.space.get();
        for t in self.tabs.borrow().iter() {
            let here = t.space == current;
            self.show_tab_widgets(t);
            if let Some(child) = t.tile.as_ref().and_then(|tile| tile.parent()) {
                child.set_visible(here);
            }
        }
        self.sync_pins();
        let wash = self.spaces.borrow().iter().find(|s| s.id == current).map(|s| s.wash).unwrap_or(0);
        for n in 0..space::WASHES {
            self.column.remove_css_class(&format!("wash-{n}"));
        }
        self.column.add_css_class(&format!("wash-{wash}"));
    }

    fn switch_space(self: &Rc<Self>, id: u64) {
        if id == self.space.get() || !self.spaces.borrow().iter().any(|s| s.id == id) {
            return;
        }
        // Back to the tab that was in front there, or the first, or a new one.
        let remembered = self.last_in_space.borrow().get(&id).copied();
        let target = remembered
            .filter(|t| self.tabs.borrow().iter().any(|x| x.id == *t && x.space == id))
            .or_else(|| self.tabs.borrow().iter().find(|t| t.space == id).map(|t| t.id));
        match target {
            Some(tab) => self.select(tab),
            None => {
                self.space.set(id);
                self.apply_space();
                self.refresh_space_bar();
                self.new_tab("");
            }
        }
        self.touch();
    }

    /// The row of dots at the foot of the column, one per space.
    fn refresh_space_bar(self: &Rc<Self>) {
        if self.menu.parent().is_some_and(|p| p.is_ancestor(&self.space_bar)) {
            self.menu.unparent();
        }
        while let Some(child) = self.space_bar.first_child() {
            self.space_bar.remove(&child);
        }
        let current = self.space.get();
        for sp in self.spaces.borrow().iter() {
            let dot = gtk::Button::new();
            dot.add_css_class("space-dot");
            dot.set_valign(gtk::Align::Center);
            dot.set_halign(gtk::Align::Center);
            dot.add_css_class(&format!("wash-{}", sp.wash));
            if sp.id == current {
                dot.add_css_class("current");
            }
            dot.set_tooltip_text(Some(&sp.name));
            let id = sp.id;
            let this = Rc::downgrade(self);
            dot.connect_clicked(move |_| {
                if let Some(b) = this.upgrade() {
                    b.switch_space(id);
                }
            });
            let click = gtk::GestureClick::builder().button(3).build();
            let this = Rc::downgrade(self);
            let target = dot.clone();
            click.connect_pressed(move |_, _, _, _| {
                let Some(b) = this.upgrade() else { return };
                b.menu_space.set(id);
                let model = gio::Menu::new();
                model.append(Some("Rename…"), Some("win.space-rename"));
                if b.spaces.borrow().len() > 1 {
                    model.append(Some("Delete space"), Some("win.space-delete"));
                }
                b.menu.set_menu_model(Some(&model));
                if b.menu.parent().is_some() {
                    b.menu.unparent();
                }
                b.menu.set_parent(&target);
                b.menu.set_pointing_to(None);
                b.menu.set_has_arrow(true);
                b.menu.popup();
            });
            dot.add_controller(click);
            self.space_bar.append(&dot);
        }
        let add = gtk::Button::from_icon_name("list-add-symbolic");
        add.add_css_class("space-add");
        add.set_valign(gtk::Align::Center);
        add.set_tooltip_text(Some("New space"));
        add.set_action_name(Some("win.new-space"));
        self.space_bar.append(&add);
    }

    /// Asks for a line of text, and hands it on if one was given.
    fn ask_name(&self, heading: &str, initial: &str, then: impl FnOnce(String) + 'static) {
        let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
        let dialog = adw::AlertDialog::new(Some(heading), None);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("ok", "OK");
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_extra_child(Some(&entry));
        let typed = entry.clone();
        dialog.choose(Some(&self.dialog_parent()), gio::Cancellable::NONE, move |response| {
            if response == "ok" {
                then(typed.text().to_string());
            }
        });
        entry.grab_focus();
    }

    fn new_space(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.ask_name("Name this space", "", move |raw| {
            if let Some(b) = this.upgrade() {
                b.add_space(&raw);
            }
        });
    }

    fn add_space(self: &Rc<Self>, raw: &str) {
        let Some(name) = space::clean_name(raw) else { return };
        let id = {
            let mut spaces = self.spaces.borrow_mut();
            let id = space::next_id(&spaces);
            let wash = space::next_wash(&spaces);
            spaces.push(Space { id, name, wash });
            id
        };
        self.switch_space(id);
        self.refresh_space_bar();
        self.touch();
    }

    fn rename_space(self: &Rc<Self>, id: u64) {
        let current = self.spaces.borrow().iter().find(|s| s.id == id).map(|s| s.name.clone());
        let Some(current) = current else { return };
        let this = Rc::downgrade(self);
        self.ask_name("Rename space", &current, move |raw| {
            let (Some(b), Some(name)) = (this.upgrade(), space::clean_name(&raw)) else { return };
            if let Some(s) = b.spaces.borrow_mut().iter_mut().find(|s| s.id == id) {
                s.name = name;
            }
            b.refresh_space_bar();
            b.touch();
        });
    }

    /// A space goes with its tabs. The last one can't go.
    fn delete_space(self: &Rc<Self>, id: u64) {
        let (count, name) = {
            let spaces = self.spaces.borrow();
            if spaces.len() < 2 {
                return;
            }
            let Some(sp) = spaces.iter().find(|s| s.id == id) else { return };
            (self.tabs.borrow().iter().filter(|t| t.space == id).count(), sp.name.clone())
        };
        let dialog = adw::AlertDialog::new(
            Some(&format!("Delete “{name}”?")),
            Some(&match count {
                0 => "It has no tabs.".to_owned(),
                1 => "Its one tab will be closed.".to_owned(),
                n => format!("Its {n} tabs will be closed."),
            }),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let this = Rc::downgrade(self);
        dialog.choose(Some(&self.dialog_parent()), gio::Cancellable::NONE, move |response| {
            let Some(b) = this.upgrade() else { return };
            if response != "delete" {
                return;
            }
            let mine: Vec<u64> = b.tabs.borrow().iter().filter(|t| t.space == id).map(|t| t.id).collect();
            // Out of it first, so closing its tabs never opens a blank one here.
            let elsewhere = b.spaces.borrow().iter().find(|s| s.id != id).map(|s| s.id);
            if let Some(other) = elsewhere {
                b.switch_space(other);
            }
            for tab in mine {
                b.close_tab(tab);
            }
            b.spaces.borrow_mut().retain(|s| s.id != id);
            b.last_in_space.borrow_mut().remove(&id);
            b.refresh_space_bar();
            b.touch();
        });
    }

    // ---- the row: context menu and dragging --------------------------------

    /// The menu for a tab, at a place in a widget (its row, its pill, or its
    /// half of a shared line).
    fn popup_tab_menu(self: &Rc<Self>, id: u64, target: &gtk::Widget, x: f64, y: f64) {
        self.menu_tab.set(id);
        let pinned = self.tabs.borrow().iter().any(|t| t.id == id && t.pinned);
        let model = gio::Menu::new();
        model.append(Some(if pinned { "Unpin tab" } else { "Pin tab" }), Some("win.menu-pin"));
        if self.partner_of(id).is_some() {
            model.append(Some("Separate split tabs"), Some("win.menu-unsplit"));
        } else {
            model.append(Some("Split view"), Some("win.menu-split"));
        }
        model.append(Some("Duplicate"), Some("win.menu-duplicate"));
        let site = self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| curtain::site_of(&t.url));
        if let Some(site) = site {
            let here = model_site_section(&site);
            model.append_section(None, &here);
        }
        model.append(Some("Copy address"), Some("win.menu-copy"));
        let close = gio::Menu::new();
        close.append(Some("Close other tabs"), Some("win.menu-close-others"));
        close.append(Some("Close tab"), Some("win.menu-close"));
        model.append_section(None, &close);
        self.menu.set_menu_model(Some(&model));
        if self.menu.parent().is_some() {
            self.menu.unparent();
        }
        self.menu.set_parent(target);
        self.menu.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.menu.set_has_arrow(false);
        self.menu.popup();
    }

    fn wire_row(self: &Rc<Self>, row: &impl IsA<gtk::Widget>, id: u64) {
        // Right-click: a short menu for that tab.
        let click = gtk::GestureClick::builder().button(3).build();
        let this = Rc::downgrade(self);
        let target = row.clone().upcast::<gtk::Widget>();
        click.connect_pressed(move |_, _, x, y| {
            if let Some(b) = this.upgrade() {
                b.popup_tab_menu(id, &target, x, y);
            }
        });
        row.add_controller(click);

        // A press switches to the tab at once, not on release: the page is
        // already coming forward while the button is still down, as in Zen and
        // Helium. (Not on the close button, and not on a pair's line, whose two
        // halves answer for themselves.)
        let press = gtk::GestureClick::builder().button(1).build();
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = Rc::downgrade(self);
        let over = row.clone().upcast::<gtk::Widget>();
        press.connect_pressed(move |_, _, x, y| {
            let Some(b) = this.upgrade() else { return };
            if b.partner_of(id).is_none() && !on_close_button(&over, x, y) {
                b.tab_pressed(id);
            }
        });
        row.add_controller(press);

        // Drag a tab to where it should be.
        let drag = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
        drag.connect_prepare(move |_, _, _| {
            Some(gtk::gdk::ContentProvider::for_value(&id.to_string().to_value()))
        });
        let this = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, _| {
            if let Some(b) = this.upgrade() {
                b.dragging.set(true);
                b.drag_started(id);
            }
        });
        let this = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(b) = this.upgrade() {
                b.dragging.set(false);
                b.drag_ended(id);
                b.peek_leave();
            }
        });
        row.add_controller(drag);
        let drop = gtk::DropTarget::new(glib::Type::STRING, gtk::gdk::DragAction::MOVE);
        let this = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let (Some(b), Ok(from)) = (this.upgrade(), value.get::<String>()) else { return false };
            match from.parse::<u64>() {
                Ok(from) if from != id => {
                    b.move_tab(from, id);
                    true
                }
                _ => false,
            }
        });
        row.add_controller(drop);
    }

    /// `from` takes the place of `onto`, the others making room.
    fn move_tab(&self, from: u64, onto: u64) {
        let (row, index) = {
            let mut tabs = self.tabs.borrow_mut();
            let (Some(a), Some(b)) = (
                tabs.iter().position(|t| t.id == from),
                tabs.iter().position(|t| t.id == onto),
            ) else {
                return;
            };
            let tab = tabs.remove(a);
            tabs.insert(b, tab);
            (tabs[b].row.clone(), b as i32)
        };
        self.list.remove(&row);
        self.list.insert(&row, index);
        self.sync_pills();
        if self.current.get() == Some(from) && row.is_visible() {
            self.list.select_row(Some(&row));
        }
        self.touch();
    }

    // ---- pins -------------------------------------------------------------

    fn set_pinned(self: &Rc<Self>, id: u64, pinned: bool) {
        let (_row, letter_of, was) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.id == id) else { return };
            (t.row.clone(), omnibox::initial_for(&t.url), t.pinned)
        };
        if was == pinned {
            return;
        }
        if pinned {
            let tile = gtk::Button::with_label(&letter_of);
            tile.add_css_class("pin");
            let this = Rc::downgrade(self);
            tile.connect_clicked(move |_| {
                if let Some(b) = this.upgrade() {
                    b.select(id);
                }
            });
            let press = gtk::GestureClick::builder().button(1).build();
            press.set_propagation_phase(gtk::PropagationPhase::Capture);
            let this = Rc::downgrade(self);
            press.connect_pressed(move |_, _, _, _| {
                if let Some(b) = this.upgrade() {
                    b.select(id);
                }
            });
            tile.add_controller(press);
            self.pins.append(&tile);
            if let Some(t) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
                t.pinned = true;
                t.tile = Some(tile);
            }
        } else {
            let tile = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id).and_then(|t| {
                t.pinned = false;
                t.tile.take()
            });
            if let Some(tile) = tile {
                if let Some(child) = tile.parent() {
                    self.pins.remove(&child);
                }
            }
        }
        if let Some(t) = self.tabs.borrow().iter().find(|t| t.id == id) {
            self.show_tab_widgets(t);
        }
        self.sync_pins();
        self.touch();
        // Keep the one in front in front, in whichever place it now is.
        if self.current.get() == Some(id) {
            self.current.set(None);
            self.select(id);
        }
    }

    /// The tile row shows when there is a tile; the live one is marked.
    fn sync_pins(&self) {
        let tabs = self.tabs.borrow();
        let space = self.space.get();
        self.pins.set_visible(tabs.iter().any(|t| t.pinned && t.space == space));
        for t in tabs.iter() {
            if let Some(tile) = &t.tile {
                if Some(t.id) == self.current.get() {
                    tile.add_css_class("live");
                } else {
                    tile.remove_css_class("live");
                }
            }
        }
    }

    /// The ad list on or off for every page already open, and for new ones.
    fn apply_shield(&self, on: bool) {
        for tab in self.tabs.borrow_mut().iter_mut() {
            let Some(content) = &tab.content else { continue };
            let want = on && !Self::paused_here(&tab.url);
            shield::shared().apply(std::slice::from_ref(content), want);
            tab.shielded = want;
        }
    }

    /// Whether the ad blocker is paused for the site this address is on.
    fn paused_here(url: &str) -> bool {
        curtain::site_of(url).is_some_and(|h| settings::get().shield_paused.contains(&h))
    }

    /// Before each page: the ad list goes on or off for the site the page is
    /// heading to. A rule list is enforced from the moment it is added, so
    /// doing this at the navigation makes "off for this site" true for the
    /// whole page.
    fn tune_shield(&self, id: u64, url: &str) {
        let want = settings::get().shield && !Self::paused_here(url);
        let mut tabs = self.tabs.borrow_mut();
        let Some(tab) = tabs.iter_mut().find(|t| t.id == id) else { return };
        if tab.shielded != want {
            if let Some(content) = &tab.content {
                shield::shared().apply(std::slice::from_ref(content), want);
            }
            tab.shielded = want;
        }
    }

    /// The ad blocker off, or on again, for the site of a tab; the tab
    /// reloads to show the difference.
    fn toggle_shield_here(&self, id: u64) {
        let Some(site) = self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| curtain::site_of(&t.url)) else {
            return;
        };
        let mut off = false;
        settings::update(|s| off = settings::toggle(&mut s.shield_paused, &site));
        let affected: Vec<(u64, String, Option<WebView>)> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| curtain::site_of(&t.url).as_deref() == Some(site.as_str()))
            .map(|t| (t.id, t.url.clone(), t.view.clone()))
            .collect();
        for (tab, url, view) in affected {
            self.tune_shield(tab, &url);
            if let Some(view) = view {
                view.reload();
            }
        }
        self.toast(&if off { format!("Ads on {site}: no longer blocked") } else { format!("Ads on {site}: blocked again") });
    }

    fn toggle_awake_here(&self, id: u64) {
        let Some(site) = self.tabs.borrow().iter().find(|t| t.id == id).and_then(|t| curtain::site_of(&t.url)) else {
            return;
        };
        let mut awake = false;
        settings::update(|s| awake = settings::toggle(&mut s.awake, &site));
        self.toast(&if awake { format!("{site} stays awake") } else { format!("{site} may sleep") });
    }

    // ---- what pages ask for -------------------------------------------------

    /// Camera, microphone, screen, location, notifications: ask the person,
    /// once for each site and kind. Anything else a page may ask for is
    /// refused.
    fn on_permission(self: &Rc<Self>, id: u64, request: &webkit6::PermissionRequest) -> bool {
        let kind: &'static str = if let Some(media) = request.downcast_ref::<webkit6::UserMediaPermissionRequest>() {
            permissions::media_kind(media.is_for_audio_device(), media.is_for_video_device())
        } else if request.is::<webkit6::GeolocationPermissionRequest>() {
            "your location"
        } else if request.is::<webkit6::NotificationPermissionRequest>() {
            "notifications"
        } else {
            request.deny();
            return true;
        };
        let url = self.tabs.borrow().iter().find(|t| t.id == id).map(|t| t.url.clone()).unwrap_or_default();
        let Some(site) = curtain::site_of(&url) else {
            request.deny();
            return true;
        };
        // Only a secure page, or this machine's own, may be given any of it.
        if !crate::vault::fillable(&url) {
            request.deny();
            return true;
        }
        match self.permissions.borrow().get(&site, kind) {
            Some(true) => {
                request.allow();
                return true;
            }
            Some(false) => {
                request.deny();
                return true;
            }
            None => {}
        }
        let dialog = adw::AlertDialog::new(
            Some(&format!("{site} wants to use {kind}")),
            Some("You can change this later in Site permissions."),
        );
        dialog.add_response("block", "Block");
        dialog.add_response("allow", "Allow");
        dialog.set_close_response("block");
        dialog.set_default_response(Some("block"));
        let request = request.clone();
        let this = Rc::downgrade(self);
        dialog.choose(Some(&self.dialog_parent()), gio::Cancellable::NONE, move |response| {
            let allow = response == "allow";
            if let Some(b) = this.upgrade() {
                b.permissions.borrow_mut().set(&site, kind, allow);
                store::save("permissions", &*b.permissions.borrow());
            }
            if allow {
                request.allow();
            } else {
                request.deny();
            }
        });
        true
    }

    fn show_notification(&self, notification: &webkit6::Notification) {
        let Some(app) = self.window.application() else { return };
        let note = gio::Notification::new(&notification.title().unwrap_or_default());
        note.set_body(notification.body().as_deref());
        app.send_notification(Some(&format!("page-{}", notification.id())), &note);
    }

    /// A page's video full screen: the whole window, nothing else showing.
    fn set_page_fullscreen(&self, on: bool) {
        self.window.set_fullscreened(on);
        if self.layout.get() == Layout::Top {
            self.top_bar.set_visible(!on);
        } else if self.folded.get() {
            self.peek_zone.set_visible(!on);
            if on {
                self.peek.set_reveal_child(false);
            }
        } else {
            self.column.set_visible(!on);
        }
    }

    /// What sites were allowed or blocked, to take any of it back.
    fn open_permissions(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let provider: items::Provider = Rc::new({
            let this = this.clone();
            move |q| {
                let Some(b) = this.upgrade() else { return Vec::new() };
                let q = q.to_lowercase();
                let permissions = b.permissions.borrow();
                permissions
                    .all()
                    .into_iter()
                    .filter(|(site, kind, _)| q.is_empty() || site.contains(&q) || kind.contains(&q))
                    .map(|(site, kind, allow)| Item {
                        title: site.to_owned(),
                        detail: format!("{} {kind}", if allow { "allowed" } else { "blocked" }),
                        key: format!("{site}\u{1f}{kind}"),
                    })
                    .collect()
            }
        });
        // Picking one flips it; Delete takes it back, to be asked again.
        let pick: items::Pick = Rc::new({
            let this = this.clone();
            move |key| {
                let (Some(b), Some((site, kind))) = (this.upgrade(), key.split_once('\u{1f}')) else { return };
                let now = b.permissions.borrow().get(site, kind);
                b.permissions.borrow_mut().set(site, kind, !now.unwrap_or(false));
                store::save("permissions", &*b.permissions.borrow());
                b.toast("Changed");
            }
        });
        let remove: items::Pick = Rc::new(move |key| {
            let (Some(b), Some((site, kind))) = (this.upgrade(), key.split_once('\u{1f}')) else { return };
            b.permissions.borrow_mut().forget(site, kind);
            store::save("permissions", &*b.permissions.borrow());
        });
        self.field.set_visible(false);
        self.panel().open_deletable("Site permissions — Enter flips, Delete forgets", provider, pick, remove);
    }

    /// Zoom the page in front; `None` puts it back to 100%.
    fn zoom(&self, by: Option<f64>) {
        if let Some(view) = self.current_view() {
            let level = match by {
                Some(step) => (view.zoom_level() + step).clamp(0.3, 5.0),
                None => 1.0,
            };
            view.set_zoom_level((level * 100.0).round() / 100.0);
        }
    }

    // ---- hiding things ---------------------------------------------------

    fn sheet_for(&self, site: &str) -> Option<webkit6::UserStyleSheet> {
        let css = self.curtain.borrow().css(site)?;
        let patterns = curtain::patterns(site);
        let allow: Vec<&str> = patterns.iter().map(String::as_str).collect();
        Some(webkit6::UserStyleSheet::new(
            &css,
            webkit6::UserContentInjectedFrames::AllFrames,
            webkit6::UserStyleLevel::User,
            &allow,
            &[],
        ))
    }

    /// Every site's hidden things, in a new page's content manager; each only
    /// applies on its own site.
    fn hide_things_on(&self, content: &webkit6::UserContentManager) {
        let sites: Vec<String> = self.curtain.borrow().sites().cloned().collect();
        for site in sites {
            // One sheet per site, built once and shared by every page. Read
            // first and drop the borrow before writing.
            let known = self.sheets.borrow().get(&site).cloned();
            let sheet = known.or_else(|| {
                let sheet = self.sheet_for(&site)?;
                self.sheets.borrow_mut().insert(site.clone(), sheet.clone());
                Some(sheet)
            });
            if let Some(sheet) = sheet {
                content.add_style_sheet(&sheet);
            }
        }
    }

    /// A site's rules changed: its sheet is replaced in every page.
    fn refresh_sheet(&self, site: &str) {
        let old = self.sheets.borrow_mut().remove(site);
        let new = self.sheet_for(site);
        if let Some(new) = &new {
            self.sheets.borrow_mut().insert(site.to_owned(), new.clone());
        }
        for tab in self.tabs.borrow().iter() {
            let Some(content) = &tab.content else { continue };
            if let Some(old) = &old {
                content.remove_style_sheet(old);
            }
            if let Some(new) = &new {
                content.add_style_sheet(new);
            }
        }
    }

    /// The picker sent back what was clicked: gone now, and gone next time.
    fn hide_picked(&self, id: u64, selector: &str) {
        let Some((url, view)) = self
            .tabs
            .borrow()
            .iter()
            .find(|t| t.id == id)
            .map(|t| (t.url.clone(), t.view.clone()))
        else {
            return;
        };
        let Some(site) = curtain::site_of(&url) else { return };
        if !self.curtain.borrow_mut().add(&site, selector) {
            return;
        }
        store::save("curtain", &*self.curtain.borrow());
        self.refresh_sheet(&site);
        // The stylesheet is for the pages to come; this one goes now.
        if let (Some(view), Some(css)) = (view, self.curtain.borrow().css(&site)) {
            let script = format!(
                "(()=>{{let s=document.getElementById('__search_hide')||document.head.appendChild(Object.assign(document.createElement('style'),{{id:'__search_hide'}}));s.textContent={};}})()",
                serde_json::Value::String(css)
            );
            view.evaluate_javascript(&script, Some(PICKER_WORLD), None, gio::Cancellable::NONE, |_| {});
        }
        self.toast("Hidden on this site");
    }

    /// What is hidden on the page in front, to bring any of it back.
    fn open_hidden(self: &Rc<Self>) {
        let url = self.current_url();
        let Some(site) = curtain::site_of(&url) else { return };
        let this = Rc::downgrade(self);
        let for_site = site.clone();
        let provider: Rc<dyn Fn(&str) -> Vec<Item>> = Rc::new(move |q| {
            let Some(b) = this.upgrade() else { return Vec::new() };
            let q = q.to_lowercase();
            let curtain = b.curtain.borrow();
            curtain
                .selectors(&for_site)
                .iter()
                .filter(|s| q.is_empty() || s.to_lowercase().contains(&q))
                .map(|s| Item { title: s.clone(), detail: for_site.clone(), key: s.clone() })
                .collect()
        });
        let this = Rc::downgrade(self);
        let pick: Rc<dyn Fn(&str)> = Rc::new(move |selector| {
            let Some(b) = this.upgrade() else { return };
            b.curtain.borrow_mut().remove(&site, selector);
            store::save("curtain", &*b.curtain.borrow());
            b.refresh_sheet(&site);
            if let Some(v) = b.current_view() {
                v.reload();
            }
            b.toast("Shown again");
        });
        self.field.set_visible(false);
        self.panel().open("What is hidden here", provider, pick);
    }

    /// A way to tell the person something, for code that outlives a borrow.
    fn speaker(self: &Rc<Self>) -> Rc<dyn Fn(String)> {
        let this = Rc::downgrade(self);
        Rc::new(move |text| {
            if let Some(b) = this.upgrade() {
                b.toast(&text);
            }
        })
    }

    fn wire_downloads(self: &Rc<Self>) {
        {
            let session = crate::web::session();
            downloads::watch(&session, self.downloads.clone(), self.speaker(), self.download_done());
        }
    }

    /// A tab that only ever produced a download has nothing left to show.
    fn download_done(self: &Rc<Self>) -> Rc<dyn Fn(Option<WebView>)> {
        let this = Rc::downgrade(self);
        Rc::new(move |view| {
            let (Some(b), Some(view)) = (this.upgrade(), view) else { return };
            let empty = b
                .tabs
                .borrow()
                .iter()
                .find(|t| t.view.as_ref() == Some(&view) && !t.had_page)
                .map(|t| t.id);
            if let Some(id) = empty {
                b.close_tab(id);
            }
        })
    }

    fn open_downloads(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let provider: Rc<dyn Fn(&str) -> Vec<Item>> = Rc::new(move |q| {
            let Some(b) = this.upgrade() else { return Vec::new() };
            let q = q.to_lowercase();
            let rows = b.downloads.borrow();
            rows.iter()
                .enumerate()
                .rev()
                .filter(|(_, r)| q.is_empty() || r.name.to_lowercase().contains(&q))
                .map(|(i, r)| Item {
                    title: if r.name.is_empty() { "Starting…".to_owned() } else { r.name.clone() },
                    detail: downloads::describe(&r.state),
                    key: i.to_string(),
                })
                .collect()
        });
        let this = Rc::downgrade(self);
        let pick: Rc<dyn Fn(&str)> = Rc::new(move |key| {
            let Some(b) = this.upgrade() else { return };
            let row = key.parse::<usize>().ok().and_then(|i| b.downloads.borrow().get(i).cloned());
            if let Some(row) = row.filter(|r| r.state == downloads::State::Done) {
                let uri = gio::File::for_path(&row.path).uri();
                let _ = gio::AppInfo::launch_default_for_uri(&uri, gio::AppLaunchContext::NONE);
            }
        });
        self.field.set_visible(false);
        self.panel().open("Downloads", provider, pick);
    }

    fn toast(&self, text: &str) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(2);
        self.toast_host().add_toast(toast);
    }

    // ---- which window is in use ---------------------------------------------
    //
    // Settings is a window of its own. A panel, a question or a note that
    // comes from there has to appear over it, not behind it in the main window:
    // each window has its own host for them, and the one in use is used.

    fn settings_in_use(&self) -> Option<(adw::Window, Rc<Panel>, adw::ToastOverlay)> {
        let ui = self.settings_ui.borrow();
        let ui = ui.as_ref()?;
        // In use unless the main window is the one with the keyboard.
        let in_use = ui.window.is_active() || !self.window.is_active();
        in_use.then(|| (ui.window.clone(), ui.panel.clone(), ui.toasts.clone()))
    }

    pub(super) fn panel(&self) -> Rc<Panel> {
        self.settings_in_use().map(|(_, p, _)| p).unwrap_or_else(|| self.main_panel.clone())
    }

    pub(super) fn toast_host(&self) -> adw::ToastOverlay {
        self.settings_in_use().map(|(_, _, t)| t).unwrap_or_else(|| self.toasts.clone())
    }

    /// The window a question is asked over.
    pub(super) fn dialog_parent(&self) -> gtk::Window {
        self.settings_in_use().map(|(w, _, _)| w.upcast()).unwrap_or_else(|| self.window.clone().upcast())
    }

    fn any_panel_open(&self) -> bool {
        self.main_panel.is_open() || self.settings_ui.borrow().as_ref().is_some_and(|u| u.panel.is_open())
    }

    fn close_panels(&self) {
        self.main_panel.close();
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            ui.panel.close();
        }
    }

    /// Bookmark this page, or take it off if it already is.
    fn toggle_bookmark(&self) {
        let id = self.current.get();
        let page = id.and_then(|id| {
            self.tabs.borrow().iter().find(|t| t.id == id).map(|t| (t.url.clone(), t.title.clone()))
        });
        let Some((url, title)) = page.filter(|(u, _)| !u.is_empty()) else { return };
        let kept = self.bookmarks.borrow_mut().toggle(&url, &title, Self::now());
        store::save("bookmarks", &*self.bookmarks.borrow());
        self.toast(if kept { "Bookmarked" } else { "Bookmark removed" });
    }

    fn open_bookmarks(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let provider: Rc<dyn Fn(&str) -> Vec<Item>> = Rc::new(move |q| {
            let Some(b) = this.upgrade() else { return Vec::new() };
            let marks = b.bookmarks.borrow();
            marks
                .search(q)
                .into_iter()
                .map(|m| Item {
                    title: if m.title.is_empty() { m.url.clone() } else { m.title.clone() },
                    detail: omnibox::label_for(&m.url),
                    key: m.url.clone(),
                })
                .collect()
        });
        let this = Rc::downgrade(self);
        let pick: Rc<dyn Fn(&str)> = Rc::new(move |url| {
            if let Some(b) = this.upgrade() {
                b.navigate(url);
            }
        });
        self.field.set_visible(false);
        self.panel().open("Search bookmarks", provider, pick);
    }

    fn open_history(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let provider: Rc<dyn Fn(&str) -> Vec<Item>> = Rc::new(move |q| {
            this.upgrade().map(|b| b.items_for_history(q, 60)).unwrap_or_default()
        });
        let this = Rc::downgrade(self);
        let pick: Rc<dyn Fn(&str)> = Rc::new(move |url| {
            if let Some(b) = this.upgrade() {
                b.navigate(url);
            }
        });
        self.field.set_visible(false);
        self.panel().open("Search history", provider, pick);
    }

    /// The open tabs by name, to go to one.
    fn open_tab_switcher(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let provider: Rc<dyn Fn(&str) -> Vec<Item>> = Rc::new(move |q| {
            let Some(b) = this.upgrade() else { return Vec::new() };
            let q = q.to_lowercase();
            b.tabs
                .borrow()
                .iter()
                .filter(|t| {
                    q.is_empty() || t.title.to_lowercase().contains(&q) || t.url.to_lowercase().contains(&q)
                })
                .map(|t| Item {
                    title: if !t.title.is_empty() {
                        t.title.clone()
                    } else if t.url.is_empty() {
                        "New tab".to_owned()
                    } else {
                        omnibox::label_for(&t.url)
                    },
                    detail: omnibox::label_for(&t.url),
                    key: t.id.to_string(),
                })
                .collect()
        });
        let this = Rc::downgrade(self);
        let pick: Rc<dyn Fn(&str)> = Rc::new(move |key| {
            if let (Some(b), Ok(id)) = (this.upgrade(), key.parse::<u64>()) {
                b.select(id);
            }
        });
        self.field.set_visible(false);
        self.panel().open("Go to tab", provider, pick);
    }

    // ---- sleep ----------------------------------------------------------

    fn stamp(&self, id: Option<u64>) {
        let Some(id) = id else { return };
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.last_seen = Instant::now();
        }
    }

    /// How long a tab may go unseen before it gives its page back: half an
    /// hour, five minutes when memory is short and nothing when it is
    /// critical. `SEARCH_SLEEP_AFTER` (seconds) replaces the half hour, for
    /// measurements.
    fn sleep_wait() -> Duration {
        let base = std::env::var("SEARCH_SLEEP_AFTER")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .map(Duration::from_secs)
            .unwrap_or_else(|| settings::get().sleep.wait());
        match pressure::read() {
            Pressure::Normal => base,
            Pressure::Warning => base.min(Duration::from_secs(5 * 60)),
            Pressure::Critical => Duration::ZERO,
        }
    }

    /// Started once, at launch.
    pub fn watch_for_sleep(self: &Rc<Self>) {
        let base = Self::sleep_wait().as_secs().max(1);
        let every = (base / 4).clamp(5, 60) as u32;
        let weak = Rc::downgrade(self);
        glib::timeout_add_seconds_local(every, move || match weak.upgrade() {
            Some(b) if !b.gone.get() => {
                b.sleep_idle();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
    }

    /// Every tab left alone long enough lets its page go. Never the one on
    /// screen, one playing sound, or one still loading: waking those couldn't
    /// give back what they were doing.
    fn sleep_idle(self: &Rc<Self>) {
        let wait = Self::sleep_wait();
        let now = Instant::now();
        let current = self.current.get();
        if std::env::var_os("SEARCH_DEBUG_SLEEP").is_some() {
            for t in self.tabs.borrow().iter() {
                eprintln!(
                    "sleep: tab {} current={} idle={}s wait={}s view={} audio={:?} loading={:?}",
                    t.id,
                    Some(t.id) == current,
                    now.duration_since(t.last_seen).as_secs(),
                    wait.as_secs(),
                    t.view.is_some(),
                    t.view.as_ref().map(|v| v.is_playing_audio()),
                    t.view.as_ref().map(|v| v.is_loading()),
                );
            }
        }
        let mut idle: Vec<(u64, Instant, WebView)> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !curtain::site_of(&t.url).is_some_and(|h| settings::get().awake.contains(&h)))
            .filter(|t| Some(t.id) != current && !t.private && !t.pinned && t.partner.is_none() && now.duration_since(t.last_seen) >= wait)
            .filter(|t| !self.tabs.borrow().iter().any(|o| o.id != t.id && o.group == t.group))
            .filter_map(|t| t.view.clone().map(|v| (t.id, t.last_seen, v)))
            .filter(|(_, _, v)| !v.is_playing_audio() && !v.is_loading())
            .collect();
        idle.sort_by_key(|(_, seen, _)| *seen); // the one left longest first
        for (id, _, view) in idle {
            self.put_to_sleep(id, view);
        }
    }

    fn put_to_sleep(self: &Rc<Self>, id: u64, view: WebView) {
        let weak = Rc::downgrade(self);
        let held = view.clone();
        view.evaluate_javascript(
            "window.scrollX + ',' + window.scrollY",
            None,
            None,
            gio::Cancellable::NONE,
            move |result| {
                let Some(b) = weak.upgrade() else { return };
                let scroll = result
                    .ok()
                    .map(|v| v.to_str().to_string())
                    .and_then(|s| {
                        let (x, y) = s.split_once(',')?;
                        Some((x.parse().ok()?, y.parse().ok()?))
                    })
                    .unwrap_or((0.0, 0.0));
                b.finish_sleep(id, &held, scroll);
            },
        );
    }

    fn finish_sleep(self: &Rc<Self>, id: u64, view: &WebView, scroll: (f64, f64)) {
        if self.current.get() == Some(id) {
            return; // came forward while the scroll was being read
        }
        let mut tabs = self.tabs.borrow_mut();
        let Some(tab) = tabs.iter_mut().find(|t| t.id == id) else { return };
        if tab.view.as_ref() != Some(view) {
            return;
        }
        tab.view = None;
        tab.scroll = scroll;
        drop(tabs);
        // WebKit keeps a closed page's process cached for reuse, which is
        // exactly the memory this is meant to give back: end it now.
        view.terminate_web_process();
        self.stack.remove(view);
    }

    fn on_title(&self, id: u64, title: Option<String>) {
        let Some(title) = title.filter(|t| !t.is_empty()) else { return };
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.label.set_label(&title);
            tab.row.set_tooltip_text(Some(&title));
            tab.title = title.clone();
        }
        self.touch();
        if self.current.get() == Some(id) {
            self.window.set_title(Some(&title));
        }
    }

    fn on_uri(&self, id: u64, uri: Option<String>) {
        let Some(uri) = uri.filter(|u| !u.is_empty()) else { return };
        if let Some(tab) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == id) {
            tab.url = uri.clone();
        }
        self.touch();
        // Never rewrite the field while the user is typing in it.
        if self.current.get() == Some(id) && !self.editing.get() {
            self.entry.set_text(&uri);
        }
    }

    fn on_favicon(&self, id: u64, icon: Option<gtk::gdk::Texture>) {
        if let Some(tab) = self.tabs.borrow().iter().filter(|t| !t.private).find(|t| t.id == id) {
            match icon {
                Some(texture) => {
                    tab.icon.set_paintable(Some(&texture));
                    tab.mark.set_visible_child_name("icon");
                }
                None => tab.mark.set_visible_child_name("letter"),
            }
        }
    }
}

/// One set of WebKit settings for every page, tuned to hold less: no page
/// cache for back/forward (it keeps whole pages in memory), and no media that
/// starts playing on its own.
fn frugal_settings() -> webkit6::Settings {
    thread_local! {
        static SETTINGS: webkit6::Settings = {
            let s = webkit6::Settings::new();
            s.set_enable_page_cache(false);
            s.set_media_playback_requires_user_gesture(true);
            // Protected video (Netflix and the like). Only the switch: the decryption module
            // (Widevine) must come from the system, and this build doesn't ship one.
            s.set_enable_encrypted_media(true);
            // A horizontal swipe over a page goes back or forward; the page gets the
            // gesture first and WebKit only takes what it didn't use.
            s.set_enable_back_forward_navigation_gestures(settings::get().swipe_navigation);
            // Tests only: a page may open windows without a click.
            if std::env::var_os("SEARCH_ALLOW_POPUPS").is_some() {
                s.set_javascript_can_open_windows_automatically(true);
            }
            s
        };
    }
    SETTINGS.with(|s| s.clone())
}

/// The swipe switch in Settings: every page follows at once (they share one set of settings).
pub(super) fn set_swipe_navigation(on: bool) {
    settings::update(|s| s.swipe_navigation = on);
    frugal_settings().set_enable_back_forward_navigation_gestures(on);
}

/// The menu entries about the site a tab is on: its ad blocker, and whether
/// its tabs sleep.
fn model_site_section(site: &str) -> gio::Menu {
    let s = settings::get();
    let section = gio::Menu::new();
    if s.shield {
        let paused = s.shield_paused.iter().any(|p| p == site);
        section.append(
            Some(if paused { "Block ads on this site again" } else { "Don't block ads on this site" }),
            Some("win.menu-shield"),
        );
    }
    if s.force_dark {
        let exempt = s.dark_exempt.iter().any(|d| d == site);
        section.append(
            Some(if exempt { "Show this site dark" } else { "Keep this site's own colours" }),
            Some("win.menu-dark"),
        );
    }
    let awake = s.awake.iter().any(|a| a == site);
    section.append(
        Some(if awake { "Let this site sleep" } else { "Keep this site awake" }),
        Some("win.menu-awake"),
    );
    section
}
