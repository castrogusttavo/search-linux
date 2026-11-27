//! Pairs in the column, and dragging a tab onto the page to make one.
//!
//! A split pair shows in the column as one line with its two tabs side by
//! side, the way the page shows them. A tab dragged over the page offers two
//! halves; dropping on one puts it beside the page in front.

use super::*;

impl Browser {
    /// The tab whose line shows a tab: itself, or, in a pair, the left page.
    pub(super) fn display_id(&self, id: u64) -> u64 {
        match self.partner_of(id) {
            Some(p) => {
                let key = Self::pair_key(id, p);
                self.pair_left.borrow().get(&key).copied().unwrap_or(id.min(p))
            }
            None => id,
        }
    }

    pub(super) fn display_row(&self, id: u64) -> Option<gtk::ListBoxRow> {
        let shown = self.display_id(id);
        self.tabs.borrow().iter().find(|t| t.id == shown).map(|t| t.row.clone())
    }

    /// Whether a tab is the right-hand page of a pair (its line is the left one's).
    pub(super) fn is_right_of_pair(&self, t: &Tab) -> bool {
        t.partner.is_some() && self.display_id(t.id) != t.id
    }

    /// The pair's one line: both bodies, side by side, in the left tab's row or
    /// pill, whichever layout shows.
    pub(super) fn rebuild_pair_row(&self, left: u64) {
        let Some(partner) = self.partner_of(left) else { return };
        let key = Self::pair_key(left, partner);
        let (lt, rt) = {
            let tabs = self.tabs.borrow();
            let (Some(l), Some(r)) = (tabs.iter().find(|t| t.id == left), tabs.iter().find(|t| t.id == partner)) else {
                return;
            };
            (l.clone_parts(), r.clone_parts())
        };
        let line = self
            .pair_boxes
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let b = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                b.set_homogeneous(true);
                b.set_hexpand(true);
                b.add_css_class("pair-row");
                b
            })
            .clone();
        // Bodies out of wherever they were, rows and pills emptied.
        for body in [&lt.body, &rt.body] {
            layout::detach(body);
        }
        layout::detach(&line);
        for w in [&lt.row, &rt.row] {
            w.set_child(None::<&gtk::Widget>);
        }
        for w in [&lt.pill, &rt.pill] {
            w.set_child(None::<&gtk::Widget>);
        }
        line.append(&lt.body);
        line.append(&rt.body);
        // Hidden until the pointer is on a half, so each title has the room.
        lt.close.set_visible(false);
        rt.close.set_visible(false);
        for w in [lt.row.upcast_ref::<gtk::Widget>(), lt.pill.upcast_ref()] {
            w.add_css_class("paired");
        }
        if self.layout.get() == Layout::Top {
            lt.pill.set_child(Some(&line));
        } else {
            lt.row.set_child(Some(&line));
        }
    }

    // ---- dragging onto the page --------------------------------------------

    pub(super) fn wire_drop_zones(self: &Rc<Self>) {
        let mut zone = self.drop_layer.first_child();
        let mut right = false;
        while let Some(z) = zone {
            let drop = gtk::DropTarget::new(glib::Type::STRING, gtk::gdk::DragAction::MOVE);
            let this = Rc::downgrade(self);
            drop.connect_drop(move |_, value, _, _| {
                let (Some(b), Ok(text)) = (this.upgrade(), value.get::<String>()) else { return false };
                let Ok(dragged) = text.parse::<u64>() else { return false };
                b.offer_drop_halves(false);
                b.split_with(dragged, right);
                true
            });
            z.add_controller(drop);
            zone = z.next_sibling();
            right = true;
        }
    }

    /// The two halves are offered while a tab is dragged, when there is a page
    /// to put it beside: one in front, not already in a pair.
    pub(super) fn offer_drop_halves(&self, on: bool) {
        let can = self.current.get().is_some_and(|id| {
            self.tabs
                .borrow()
                .iter()
                .find(|t| t.id == id)
                .is_some_and(|t| t.partner.is_none() && !t.pinned && (t.view.is_some() || !t.url.is_empty()))
        });
        self.drop_layer.set_visible(on && can);
    }

    /// `dragged` goes beside the page in front: on the right half, to its right.
    pub(super) fn split_with(self: &Rc<Self>, dragged: u64, on_right: bool) {
        let Some(front) = self.current.get() else { return };
        if dragged == front {
            return;
        }
        let ok = {
            let tabs = self.tabs.borrow();
            let a = tabs.iter().find(|t| t.id == front);
            let b = tabs.iter().find(|t| t.id == dragged);
            matches!((a, b), (Some(a), Some(b)) if a.partner.is_none() && b.partner.is_none() && !a.pinned && !b.pinned)
        };
        if !ok {
            return self.toast("A pinned tab, or one already in a pair, can't be split");
        }
        // It comes along to the space in front.
        let space = self.space.get();
        if let Some(t) = self.tabs.borrow_mut().iter_mut().find(|t| t.id == dragged) {
            t.space = space;
        }
        let needs_page = self.tabs.borrow().iter().any(|t| t.id == dragged && t.view.is_none());
        if needs_page {
            self.create_view(dragged, None);
        }
        if on_right {
            self.link(front, dragged);
        } else {
            self.link(dragged, front);
        }
        self.apply_space();
        self.select(dragged);
    }
}

// ---- the mouse on a tab -------------------------------------------------------
//
// A press on a tab switches to it at once. But a drag starts with a press, and
// to split, the dragged tab is dropped on the page that was in front *before*
// that press. So when a drag begins, that page comes back to the front; and if
// the drop doesn't make a pair (it was a reorder, or dropped nowhere), the tab
// that was pressed is the one in front again, as the press made it.
impl Browser {
    pub(super) fn tab_pressed(self: &Rc<Self>, id: u64) {
        self.press_from.set(self.current.get().filter(|c| *c != id));
        self.select(id);
    }

    pub(super) fn drag_started(self: &Rc<Self>, id: u64) {
        if self.partner_of(id).is_none() && self.current.get() == Some(id) {
            let prev = self.press_from.get().filter(|p| self.tabs.borrow().iter().any(|t| t.id == *p));
            if let Some(prev) = prev {
                self.drag_state.set(Some((id, prev)));
                self.select(prev);
            }
        }
        self.offer_drop_halves(true);
    }

    pub(super) fn drag_ended(self: &Rc<Self>, id: u64) {
        self.offer_drop_halves(false);
        if let Some((dragged, _)) = self.drag_state.take() {
            if dragged == id && self.current.get() != Some(id) && self.tabs.borrow().iter().any(|t| t.id == id) {
                self.select(id);
            }
        }
    }
}
