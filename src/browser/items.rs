//! A list of places or things, used three ways: the suggestions that hang
//! under the field, and the panels (history, bookmarks, open tabs) that float
//! over the page. One widget, so they look and behave the same.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

pub struct Item {
    pub title: String,
    pub detail: String,
    /// What the owner needs to act on it: an address, a tab's id.
    pub key: String,
}

pub struct ItemList {
    pub root: gtk::ListBox,
    items: RefCell<Vec<Item>>,
}

impl ItemList {
    pub fn new() -> Rc<Self> {
        let root = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .activate_on_single_click(true)
            .build();
        root.add_css_class("items");
        Rc::new(ItemList { root, items: RefCell::new(Vec::new()) })
    }

    pub fn set(&self, items: Vec<Item>) {
        while let Some(row) = self.root.first_child() {
            self.root.remove(&row);
        }
        for item in &items {
            self.root.append(&Self::row(item));
        }
        *self.items.borrow_mut() = items;
    }

    fn row(item: &Item) -> gtk::ListBoxRow {
        let title = gtk::Label::builder()
            .label(&item.title)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        title.add_css_class("item-title");
        let detail = gtk::Label::builder()
            .label(&item.detail)
            .xalign(1.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(28)
            .build();
        detail.add_css_class("item-detail");
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        content.append(&title);
        content.append(&detail);
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&content));
        row.add_css_class("item");
        row
    }

    pub fn move_selection(&self, delta: i32) {
        let len = self.items.borrow().len() as i32;
        if len == 0 {
            return;
        }
        let at = self.root.selected_row().map(|r| r.index());
        let next = match at {
            Some(i) => (i + delta).clamp(0, len - 1),
            None => if delta > 0 { 0 } else { len - 1 },
        };
        if let Some(row) = self.root.row_at_index(next) {
            self.root.select_row(Some(&row));
        }
    }

    pub fn selected_key(&self) -> Option<String> {
        let i = self.root.selected_row()?.index() as usize;
        self.items.borrow().get(i).map(|item| item.key.clone())
    }

    pub fn key_at(&self, index: i32) -> Option<String> {
        self.items.borrow().get(index as usize).map(|item| item.key.clone())
    }
}

/// A search field over an `ItemList`, floating over the page: open it with a
/// way to produce the items for what is typed and what to do with the one
/// picked.
/// Produces the items for what is typed; and what to do with the one picked.
pub type Provider = Rc<dyn Fn(&str) -> Vec<Item>>;
pub type Pick = Rc<dyn Fn(&str)>;

pub struct Panel {
    pub root: gtk::Box,
    entry: gtk::Entry,
    list: Rc<ItemList>,
    provider: RefCell<Option<Provider>>,
    pick: RefCell<Option<Pick>>,
    /// What the Delete key does to the row it is on, if anything.
    remove: RefCell<Option<Pick>>,
}

impl Panel {
    pub fn new() -> Rc<Self> {
        let entry = gtk::Entry::builder().hexpand(true).has_frame(false).build();
        entry.add_css_class("field-entry");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        head.add_css_class("panel-head");
        head.append(&entry);

        let list = ItemList::new();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(420)
            .child(&list.root)
            .build();

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("panel");
        root.set_halign(gtk::Align::Center);
        root.set_valign(gtk::Align::Start);
        root.set_margin_top(80);
        root.set_width_request(crate::palette::metrics::FIELD_WIDTH);
        root.append(&head);
        root.append(&scroll);
        root.set_visible(false);

        let panel = Rc::new(Panel {
            root,
            entry,
            list,
            provider: RefCell::new(None),
            pick: RefCell::new(None),
            remove: RefCell::new(None),
        });

        let this = Rc::downgrade(&panel);
        panel.entry.connect_changed(move |_| {
            if let Some(p) = this.upgrade() {
                p.refresh();
            }
        });
        let this = Rc::downgrade(&panel);
        panel.entry.connect_activate(move |_| {
            if let Some(p) = this.upgrade() {
                let key = p.list.selected_key().or_else(|| p.list.key_at(0));
                if let Some(key) = key {
                    p.take(&key);
                }
            }
        });
        let this = Rc::downgrade(&panel);
        panel.list.root.connect_row_activated(move |_, row| {
            if let Some(p) = this.upgrade() {
                if let Some(key) = p.list.key_at(row.index()) {
                    p.take(&key);
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        let this = Rc::downgrade(&panel);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(p) = this.upgrade() else { return glib::Propagation::Proceed };
            match key {
                gtk::gdk::Key::Escape => p.close(),
                gtk::gdk::Key::Down => p.list.move_selection(1),
                gtk::gdk::Key::Up => p.list.move_selection(-1),
                gtk::gdk::Key::Delete => {
                    let remove = p.remove.borrow().clone();
                    let (Some(remove), Some(key)) = (remove, p.list.selected_key()) else {
                        return glib::Propagation::Proceed;
                    };
                    remove(&key);
                    p.refresh();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        panel.entry.add_controller(keys);
        panel
    }

    pub fn is_open(&self) -> bool {
        self.root.is_visible()
    }

    pub fn open(
        &self,
        placeholder: &str,
        provider: Provider,
        pick: Pick,
    ) {
        *self.provider.borrow_mut() = Some(provider);
        *self.pick.borrow_mut() = Some(pick);
        self.entry.set_placeholder_text(Some(placeholder));
        self.entry.set_text("");
        self.root.set_visible(true);
        self.refresh();
        self.entry.grab_focus();
    }

    /// Like `open`, with Delete on a row taking it away.
    pub fn open_deletable(&self, placeholder: &str, provider: Provider, pick: Pick, remove: Pick) {
        *self.remove.borrow_mut() = Some(remove);
        self.open(placeholder, provider, pick);
    }

    pub fn close(&self) {
        self.root.set_visible(false);
        self.provider.borrow_mut().take();
        self.pick.borrow_mut().take();
        self.remove.borrow_mut().take();
    }

    fn refresh(&self) {
        let provider = self.provider.borrow().clone();
        if let Some(provider) = provider {
            self.list.set(provider(&self.entry.text()));
        }
    }

    fn take(&self, key: &str) {
        let pick = self.pick.borrow().clone();
        self.close();
        if let Some(pick) = pick {
            pick(key);
        }
    }
}

use gtk::glib;
