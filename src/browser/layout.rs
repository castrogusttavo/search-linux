//! Where the tabs are: down the left in a column, or across the top in a strip.
//!
//! Each tab has one body (its mark, title and close button) that lives in its
//! row in the column or in its pill in the strip; changing layout moves the
//! bodies, and the controls with them, rather than building anything twice.

use super::*;

/// Takes a widget out of whatever container holds it, so it can go elsewhere.
fn detach(widget: &impl IsA<gtk::Widget>) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    let Some(parent) = widget.parent() else { return };
    if let Some(b) = parent.downcast_ref::<gtk::Box>() {
        b.remove(widget);
    } else if let Some(h) = parent.downcast_ref::<gtk::WindowHandle>() {
        h.set_child(None::<&gtk::Widget>);
    } else if let Some(f) = parent.downcast_ref::<gtk::FlowBoxChild>() {
        f.set_child(None::<&gtk::Widget>);
    }
}

impl Browser {
    /// Put the tabs where the layout says. Safe to call at any time.
    pub(super) fn apply_layout(self: &Rc<Self>, layout: Layout) {
        self.layout.set(layout);
        let top = layout == Layout::Top;

        // The controls first: the three lights, the pins, the foot of the column.
        detach(&self.lights);
        detach(&self.pins);
        detach(&self.bottom);
        if top {
            self.top_lights.append(&self.lights);
            self.top_bar.insert_child_after(&self.pins, Some(&self.top_lights));
            self.top_bar.append(&self.bottom);
            self.pins.set_valign(gtk::Align::Center);
            self.pins.set_margin_bottom(0);
        } else {
            self.handle.set_child(Some(&self.lights));
            self.column.insert_child_after(&self.pins, Some(&self.handle));
            self.column.append(&self.bottom);
            self.pins.set_valign(gtk::Align::Fill);
            self.pins.set_margin_bottom(8);
        }
        // In the column the foot's dots sit at the far end; in the strip they
        // take only what they need, so the tabs get the room.
        self.space_bar.set_hexpand(!top);
        self.bottom.set_hexpand(false);
        self.column.set_visible(!top);
        self.top_bar.set_visible(top);
        self.window.remove_css_class("tabs-top");
        if top {
            self.window.add_css_class("tabs-top");
        }

        // Then each tab's body, into its row or its pill.
        for t in self.tabs.borrow().iter() {
            self.place_body(t);
        }
        self.sync_pills();
    }

    /// A tab's body goes to the row or the pill, whichever is showing.
    pub(super) fn place_body(&self, t: &Tab) {
        if self.layout.get() == Layout::Top {
            t.row.set_child(None::<&gtk::Widget>);
            t.pill.set_child(Some(&t.body));
        } else {
            t.pill.set_child(None::<&gtk::Widget>);
            t.row.set_child(Some(&t.body));
        }
    }

    /// Row and pill show for the tabs of the space in front, pinned ones
    /// excepted (they are tiles).
    pub(super) fn show_tab_widgets(&self, t: &Tab) {
        let shown = t.space == self.space.get() && !t.pinned;
        t.row.set_visible(shown);
        t.pill.set_visible(shown);
    }

    /// The live pill is marked, and the strip keeps the order of the tabs.
    pub(super) fn sync_pills(&self) {
        let tabs = self.tabs.borrow();
        let mut previous: Option<gtk::Button> = None;
        for t in tabs.iter() {
            self.strip.reorder_child_after(&t.pill, previous.as_ref());
            previous = Some(t.pill.clone());
            if Some(t.id) == self.current.get() {
                t.pill.add_css_class("live");
            } else {
                t.pill.remove_css_class("live");
            }
        }
    }

    pub(super) fn toggle_layout(self: &Rc<Self>) {
        let next = self.layout.get().other();
        settings::update(|s| s.layout = next);
        self.apply_layout(next);
    }

    /// Fold the tabs away, whichever way they are laid out.
    pub(super) fn fold_tabs(&self) {
        if self.layout.get() == Layout::Top {
            self.top_bar.set_visible(!self.top_bar.is_visible());
        } else {
            self.column.set_visible(!self.column.is_visible());
        }
    }

    /// Show the tabs again if they were folded (the field needs them).
    pub(super) fn unfold_tabs(&self) {
        if self.layout.get() == Layout::Top {
            self.top_bar.set_visible(true);
        } else {
            self.column.set_visible(true);
        }
    }
}
