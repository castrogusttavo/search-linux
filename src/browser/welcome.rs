//! The first time: four short pages over the window. What this is, what to
//! bring over from another browser, how to hold the tabs, and whether links
//! from other programs should come here. Every page can be skipped, nothing is
//! asked twice, and nothing is sent anywhere.

use super::*;
use crate::whatsnew;

impl Browser {
    /// On a first run the welcome; after an update, a note of what changed.
    pub fn greet(self: &Rc<Self>) {
        let s = settings::get();
        let version = env!("CARGO_PKG_VERSION");
        if !s.onboarded {
            self.show_welcome();
        } else if s.last_version != version {
            settings::update(|s| s.last_version = version.to_owned());
            if whatsnew::changes_for(whatsnew::CHANGELOG, version).is_some() {
                let toast = adw::Toast::new(&format!("Search updated to {version}"));
                toast.set_button_label(Some("What's new"));
                toast.set_timeout(10);
                let this = Rc::downgrade(self);
                toast.connect_button_clicked(move |_| {
                    if let Some(b) = this.upgrade() {
                        b.show_settings("new");
                    }
                });
                self.toasts.add_toast(toast);
            }
        }
    }

    fn finish_welcome(&self) {
        settings::update(|s| {
            s.onboarded = true;
            s.last_version = env!("CARGO_PKG_VERSION").to_owned();
        });
        self.welcome.set_visible(false);
        while let Some(c) = self.welcome.first_child() {
            self.welcome.remove(&c);
        }
        self.focus_address();
    }

    pub(super) fn show_welcome(self: &Rc<Self>) {
        while let Some(c) = self.welcome.first_child() {
            self.welcome.remove(&c);
        }
        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::SlideLeftRight).build();
        let pages = [self.welcome_intro(), self.welcome_bring(), self.welcome_hold(), self.welcome_links()];
        let count = pages.len();
        for (i, p) in pages.iter().enumerate() {
            stack.add_named(p, Some(&format!("p{i}")));
        }

        let dots = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        dots.set_halign(gtk::Align::Center);
        let dot_widgets: Vec<gtk::Box> = (0..count)
            .map(|_| {
                let d = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                d.add_css_class("welcome-dot");
                d.set_valign(gtk::Align::Center);
                dots.append(&d);
                d
            })
            .collect();

        // Dev: `SEARCH_WELCOME_PAGE=2` opens at that page.
        let start = std::env::var("SEARCH_WELCOME_PAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let page = Rc::new(Cell::new(start.min(count - 1)));
        let back = gtk::Button::with_label("Back");
        let skip = gtk::Button::with_label("Skip");
        let next = gtk::Button::with_label("Continue");
        for b in [&back, &skip] {
            b.add_css_class("welcome-quiet");
        }
        next.add_css_class("welcome-primary");

        let refresh = {
            let (stack, back, next, skip, page) = (stack.clone(), back.clone(), next.clone(), skip.clone(), page.clone());
            let dots = dot_widgets.clone();
            move || {
                let p = page.get();
                stack.set_visible_child_name(&format!("p{p}"));
                back.set_visible(p > 0);
                skip.set_visible(p + 1 < count);
                next.set_label(if p + 1 < count { "Continue" } else { "Start browsing" });
                for (i, d) in dots.iter().enumerate() {
                    if i == p {
                        d.add_css_class("on");
                    } else {
                        d.remove_css_class("on");
                    }
                }
            }
        };
        refresh();
        let refresh = Rc::new(refresh);

        let (r, p) = (refresh.clone(), page.clone());
        back.connect_clicked(move |_| {
            p.set(p.get().saturating_sub(1));
            r();
        });
        let this = Rc::downgrade(self);
        let (r, p) = (refresh.clone(), page.clone());
        next.connect_clicked(move |_| {
            if p.get() + 1 >= count {
                if let Some(b) = this.upgrade() {
                    b.finish_welcome();
                }
            } else {
                p.set(p.get() + 1);
                r();
            }
        });
        let this = Rc::downgrade(self);
        skip.connect_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.finish_welcome();
            }
        });

        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        foot.add_css_class("welcome-foot");
        foot.set_halign(gtk::Align::Center);
        foot.append(&back);
        foot.append(&dots);
        foot.append(&skip);
        foot.append(&next);

        stack.set_vexpand(true);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_vexpand(true);
        column.append(&stack);
        column.append(&foot);
        // The column is as wide as the text should be, and no wider.
        let clamp = adw::Clamp::builder().maximum_size(520).tightening_threshold(520).vexpand(true).child(&column).build();
        self.welcome.append(&clamp);
        self.welcome.set_visible(true);
    }

    fn welcome_page(title: &str, lead: &str, body: Vec<gtk::Widget>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 14);
        page.set_valign(gtk::Align::Center);
        let t = gtk::Label::builder().label(title).xalign(0.0).wrap(true).build();
        t.add_css_class("welcome-title");
        let l = gtk::Label::builder().label(lead).xalign(0.0).wrap(true).build();
        l.add_css_class("welcome-lead");
        page.append(&t);
        page.append(&l);
        for w in body {
            page.append(&w);
        }
        page
    }

    fn welcome_intro(self: &Rc<Self>) -> gtk::Box {
        let bullets = [
            ("One field.", "Type an address and you go there; type words and you search."),
            ("Tabs that stay out of the way.", "Down the left or across the top. Unused ones go to sleep and cost nothing."),
            ("Nothing in your way.", "Ads and trackers are stopped before the page loads. No account, no telemetry."),
        ];
        let list = gtk::Box::new(gtk::Orientation::Vertical, 10);
        for (head, text) in bullets {
            let line = gtk::Label::builder().label(&format!("{head}  {text}")).xalign(0.0).wrap(true).build();
            line.add_css_class("welcome-point");
            list.append(&line);
        }
        Self::welcome_page(
            "Search",
            "A browser with nothing in the way: the engine already on your system, and as little around the page as we could manage.",
            vec![list.upcast()],
        )
    }

    fn welcome_bring(self: &Rc<Self>) -> gtk::Box {
        let sources = Self::browsers_to_bring_from();
        let mut body: Vec<gtk::Widget> = Vec::new();
        if sources.is_empty() {
            body.push(Self::welcome_note("No other browser found here — nothing to bring.").upcast());
        }
        for src in sources {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.add_css_class("welcome-choice");
            let name = gtk::Label::builder().label(&format!("{}  ·  bookmarks and history", src.name)).xalign(0.0).hexpand(true).build();
            let go = gtk::Button::with_label("Bring over");
            go.add_css_class("settings-button");
            let this = Rc::downgrade(self);
            go.connect_clicked(move |b| {
                b.set_sensitive(false);
                b.set_label("Bringing…");
                if let Some(x) = this.upgrade() {
                    x.bring_over(src.clone());
                }
            });
            line.append(&name);
            line.append(&go);
            body.push(line.upcast());
        }
        body.push(Self::welcome_note("Passwords can't be brought over: other browsers lock them with your desktop's keyring.").upcast());
        Self::welcome_page("Bring your things.", "Your bookmarks and where you have been, from the browser you used before. Read once, here, and nothing leaves this computer.", body)
    }

    fn welcome_hold(self: &Rc<Self>) -> gtk::Box {
        let current = settings::get().layout;
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let buttons: Vec<(Layout, gtk::ToggleButton)> = [(Layout::Sidebar, "Sidebar"), (Layout::Top, "Tab strip")]
            .into_iter()
            .map(|(l, name)| {
                let b = gtk::ToggleButton::with_label(name);
                b.add_css_class("welcome-way");
                b.set_active(l == current);
                (l, b)
            })
            .collect();
        for (_, b) in &buttons {
            if buttons[0].1 != *b {
                b.set_group(Some(&buttons[0].1));
            }
            row.append(b);
        }
        for (layout, b) in buttons {
            let this = Rc::downgrade(self);
            b.connect_toggled(move |b| {
                if b.is_active() {
                    settings::update(|s| s.layout = layout);
                    if let Some(x) = this.upgrade() {
                        x.apply_layout(layout);
                    }
                }
            });
        }
        Self::welcome_page(
            "Two ways to hold it.",
            "Titles down the side, or across the top. It changes as you pick, and you can change your mind any time with Ctrl+Shift+S.",
            vec![row.upcast()],
        )
    }

    fn welcome_links(self: &Rc<Self>) -> gtk::Box {
        let (line, can) = settings_window::default_browser_line();
        let status = Self::welcome_note(&line);
        let make = gtk::Button::with_label("Make Search the default browser");
        make.add_css_class("welcome-primary");
        make.set_halign(gtk::Align::Start);
        make.set_sensitive(can);
        let shown = status.clone();
        make.connect_clicked(move |b| {
            if settings_window::make_default() {
                shown.set_label("Search is your default browser.");
                b.set_sensitive(false);
            } else {
                shown.set_label("The desktop didn't accept that. You can set it in its own settings.");
            }
        });
        let tips = gtk::Label::builder()
            .label("A few things worth knowing:  Ctrl+L is the address  ·  Ctrl+K finds an open tab  ·  Ctrl+Shift+H hides something on a site for good  ·  Ctrl+, opens Settings")
            .xalign(0.0)
            .wrap(true)
            .build();
        tips.add_css_class("welcome-note");
        Self::welcome_page(
            "Links from other programs.",
            "Should a link in a message or a document open here?",
            vec![status.upcast(), make.upcast(), tips.upcast()],
        )
    }

    fn welcome_note(text: &str) -> gtk::Label {
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
        l.add_css_class("welcome-note");
        l
    }
}
