//! Where the tabs are: down the left in a column, or across the top in a strip.
//!
//! Each tab has one body (its mark, title and close button) that lives in its
//! row in the column or in its pill in the strip; changing layout moves the
//! bodies, and the controls with them, rather than building anything twice.

use super::*;

/// Takes a widget out of whatever container holds it, so it can go elsewhere.
pub(super) fn detach(widget: &impl IsA<gtk::Widget>) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    let Some(parent) = widget.parent() else { return };
    if let Some(b) = parent.downcast_ref::<gtk::Box>() {
        b.remove(widget);
    } else if let Some(h) = parent.downcast_ref::<gtk::WindowHandle>() {
        h.set_child(None::<&gtk::Widget>);
    } else if let Some(f) = parent.downcast_ref::<gtk::FlowBoxChild>() {
        f.set_child(None::<&gtk::Widget>);
    } else if let Some(r) = parent.downcast_ref::<gtk::ListBoxRow>() {
        r.set_child(None::<&gtk::Widget>);
    } else if let Some(b) = parent.downcast_ref::<gtk::Button>() {
        b.set_child(None::<&gtk::Widget>);
    }
}

impl Browser {
    /// Put the tabs where the layout says. Safe to call at any time.
    pub(super) fn apply_layout(self: &Rc<Self>, layout: Layout) {
        // The column goes back beside the page before it moves anywhere.
        self.unfold_sidebar();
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
        // A pair's two bodies share one line, built for both at once.
        if t.partner.is_some() {
            let left = self.display_id(t.id);
            self.rebuild_pair_row(left);
            return;
        }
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
        // The right page of a pair has no line of its own: the left one's shows both.
        let shown = t.space == self.space.get() && !t.pinned && !self.is_right_of_pair(t);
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
            // In a pair the shared pill is live whichever page is in front, and the
            // page in front is the one marked inside it.
            let front = self.current.get();
            let live = front.is_some_and(|f| self.display_id(f) == t.id);
            if live {
                t.pill.add_css_class("live");
            } else {
                t.pill.remove_css_class("live");
            }
            if t.partner.is_some() && front == Some(t.id) {
                t.body.add_css_class("focus");
            } else {
                t.body.remove_css_class("focus");
            }
        }
    }

    pub(super) fn toggle_layout(self: &Rc<Self>) {
        let next = self.layout.get().other();
        settings::update(|s| s.layout = next);
        self.apply_layout(next);
    }

    /// Fold the tabs away, whichever way they are laid out.
    pub(super) fn fold_tabs(self: &Rc<Self>) {
        if self.layout.get() == Layout::Top {
            self.top_bar.set_visible(!self.top_bar.is_visible());
        } else if self.folded.get() {
            self.unfold_sidebar();
        } else {
            self.fold_sidebar();
        }
    }

    /// The column leaves its place beside the page and waits at the left edge:
    /// the page takes the whole width, and the pointer brings the column back
    /// over it.
    pub(super) fn fold_sidebar(&self) {
        if self.folded.get() {
            return;
        }
        self.folded.set(true);
        self.paned.set_start_child(None::<&gtk::Widget>);
        self.column.set_visible(true);
        self.column.set_width_request(metrics::SIDE);
        self.column.add_css_class("floating");
        self.peek.set_child(Some(&self.column));
        self.peek.set_reveal_child(false);
        self.peek.set_visible(true);
        self.peek_zone.set_visible(true);
        self.lights_to_corner();
        settings::update(|s| s.folded = true);
    }

    pub(super) fn unfold_sidebar(&self) {
        if !self.folded.get() {
            return;
        }
        self.folded.set(false);
        self.peek.set_reveal_child(false);
        self.peek.set_child(None::<&gtk::Widget>);
        self.peek.set_visible(false);
        self.peek_zone.set_visible(false);
        self.column.remove_css_class("floating");
        self.column.set_size_request(metrics::SIDE_MIN, -1);
        self.lights_to_column();
        self.paned.set_start_child(Some(&self.column));
        self.paned.set_position(metrics::SIDE);
        settings::update(|s| s.folded = false);
    }

    // ---- the lights ------------------------------------------------------------
    //
    // The three lights are the window's own buttons. They live at the head of
    // the column; with the column folded away they wait in the page's corner,
    // and go back to the column while it is out.

    fn lights_to_corner(&self) {
        detach(&self.lights);
        self.fold_lights.append(&self.lights);
        self.fold_lights.set_visible(true);
    }

    fn lights_to_column(&self) {
        detach(&self.lights);
        self.handle.set_child(Some(&self.lights));
        self.fold_lights.set_visible(false);
    }

    // ---- the column coming out over the page ---------------------------------

    pub(super) fn wire_peek(self: &Rc<Self>) {
        // Reaching the edge brings it out.
        let enter = gtk::EventControllerMotion::new();
        let this = Rc::downgrade(self);
        enter.connect_enter(move |_, _, _| {
            if let Some(b) = this.upgrade() {
                b.peek_enter();
            }
        });
        self.peek_zone.add_controller(enter);

        // Staying over it keeps it; leaving it (after a moment) puts it away.
        let over = gtk::EventControllerMotion::new();
        let this = Rc::downgrade(self);
        over.connect_enter(move |_, _, _| {
            if let Some(b) = this.upgrade() {
                b.peek_gen.set(b.peek_gen.get().wrapping_add(1));
            }
        });
        let this = Rc::downgrade(self);
        over.connect_leave(move |_| {
            if let Some(b) = this.upgrade() {
                b.peek_leave();
            }
        });
        self.peek.add_controller(over);
    }

    pub(super) fn peek_enter(&self) {
        if !self.folded.get() {
            return;
        }
        self.peek_gen.set(self.peek_gen.get().wrapping_add(1));
        self.lights_to_column();
        self.peek.set_reveal_child(true);
    }

    /// A moment after the pointer leaves, the column goes back, unless it came
    /// back, a menu is open on a tab, or a tab is being dragged.
    pub(super) fn peek_leave(self: &Rc<Self>) {
        if !self.folded.get() {
            return;
        }
        let generation = self.peek_gen.get().wrapping_add(1);
        self.peek_gen.set(generation);
        let this = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(450), move || {
            let Some(b) = this.upgrade() else { return };
            if b.peek_gen.get() != generation {
                return; // the pointer came back
            }
            if b.dragging.get() || b.menu.is_visible() {
                return b.peek_leave(); // check again in a moment
            }
            b.peek.set_reveal_child(false);
            // Once it has slid away, the lights go back to the corner.
            let again = Rc::downgrade(&b);
            glib::timeout_add_local_once(Duration::from_millis(220), move || {
                if let Some(b) = again.upgrade() {
                    if b.folded.get() && !b.peek.reveals_child() {
                        b.lights_to_corner();
                    }
                }
            });
        });
    }
}
