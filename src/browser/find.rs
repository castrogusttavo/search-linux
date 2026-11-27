//! Find in the page: a small bar at the top right of the page, over it.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use webkit6::prelude::*;
use webkit6::{FindController, FindOptions, WebView};

pub struct FindBar {
    pub root: gtk::Box,
    entry: gtk::Entry,
    count: gtk::Label,
    view: RefCell<Option<WebView>>,
    hooks: RefCell<Vec<(FindController, glib::SignalHandlerId)>>,
}

const OPTIONS: fn() -> u32 = || (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits();
const MAX: u32 = 1000;

impl FindBar {
    pub fn new() -> Rc<Self> {
        let entry = gtk::Entry::builder()
            .placeholder_text("Find in page")
            .width_chars(22)
            .has_frame(false)
            .build();
        entry.add_css_class("field-entry");
        let count = gtk::Label::new(None);
        count.add_css_class("item-detail");
        count.set_width_chars(6);

        let button = |icon: &str| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("find-button");
            b
        };
        let up = button("go-up-symbolic");
        let down = button("go-down-symbolic");
        let close = button("window-close-symbolic");

        let root = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        root.add_css_class("find");
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        root.set_margin_top(12);
        root.set_margin_end(16);
        for w in [entry.upcast_ref::<gtk::Widget>(), count.upcast_ref(), up.upcast_ref(), down.upcast_ref(), close.upcast_ref()] {
            root.append(w);
        }
        root.set_visible(false);

        let bar = Rc::new(FindBar {
            root,
            entry,
            count,
            view: RefCell::new(None),
            hooks: RefCell::new(Vec::new()),
        });

        let this = Rc::downgrade(&bar);
        bar.entry.connect_changed(move |_| {
            if let Some(b) = this.upgrade() {
                b.search();
            }
        });
        let this = Rc::downgrade(&bar);
        bar.entry.connect_activate(move |_| {
            if let Some(b) = this.upgrade() {
                b.step(1);
            }
        });
        let this = Rc::downgrade(&bar);
        down.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.step(1);
            }
        });
        let this = Rc::downgrade(&bar);
        up.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.step(-1);
            }
        });
        let this = Rc::downgrade(&bar);
        close.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.close();
            }
        });
        bar
    }

    pub fn set_text(&self, text: &str) {
        self.entry.set_text(text);
    }

    pub fn is_open(&self) -> bool {
        self.root.is_visible()
    }

    /// Opens over `view`; the text already typed is kept and selected, so a
    /// second Ctrl+F is a way to type over it.
    pub fn open(self: &Rc<Self>, view: &WebView) {
        self.unhook();
        *self.view.borrow_mut() = Some(view.clone());
        let controller = view.find_controller().expect("a page has a find controller");

        let this = Rc::downgrade(self);
        let counted = controller.connect_counted_matches(move |_, n| {
            if let Some(b) = this.upgrade() {
                b.show_count(n);
            }
        });
        let this = Rc::downgrade(self);
        let failed = controller.connect_failed_to_find_text(move |_| {
            if let Some(b) = this.upgrade() {
                b.show_count(0);
            }
        });
        self.hooks.borrow_mut().extend([(controller.clone(), counted), (controller, failed)]);

        self.root.set_visible(true);
        self.entry.grab_focus();
        self.search();
    }

    pub fn close(&self) {
        if let Some(view) = self.view.borrow_mut().take() {
            if let Some(c) = view.find_controller() {
                c.search_finish();
            }
        }
        self.unhook();
        self.root.set_visible(false);
        self.count.set_label("");
    }

    fn unhook(&self) {
        for (controller, id) in self.hooks.borrow_mut().drain(..) {
            controller.disconnect(id);
        }
    }

    fn controller(&self) -> Option<FindController> {
        self.view.borrow().as_ref().and_then(|v| v.find_controller())
    }

    fn search(&self) {
        let Some(c) = self.controller() else { return };
        let text = self.entry.text();
        if text.is_empty() {
            c.search_finish();
            self.count.set_label("");
        } else {
            c.search(&text, OPTIONS(), MAX);
            c.count_matches(&text, OPTIONS(), MAX);
        }
    }

    fn step(&self, delta: i32) {
        let Some(c) = self.controller() else { return };
        if self.entry.text().is_empty() {
            return;
        }
        if delta > 0 { c.search_next() } else { c.search_previous() }
    }

    fn show_count(&self, n: u32) {
        let label = match n {
            0 if !self.entry.text().is_empty() => "none".to_owned(),
            0 => String::new(),
            n if n >= MAX => format!("{MAX}+"),
            n => n.to_string(),
        };
        self.count.set_label(&label);
    }
}
