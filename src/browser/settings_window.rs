//! Settings: a window with a rail of sections down the left and the section's
//! rows on the right, in the look of the rest of the browser.

use super::*;
use crate::settings::{Engine, Look, SleepPace};
use crate::{wall, whatsnew};

/// The sections, in the rail's order: name, title, icon.
const PAGES: &[(&str, &str, &str)] = &[
    ("new", "What's New", "starred-symbolic"),
    ("general", "General", "preferences-system-symbolic"),
    ("appearance", "Appearance", "applications-graphics-symbolic"),
    ("themes", "Themes", "image-x-generic-symbolic"),
    ("tabs", "Tabs", "view-list-symbolic"),
    ("browsing", "Browsing", "web-browser-symbolic"),
    ("spaces", "Spaces & Pins", "view-grid-symbolic"),
    ("passwords", "Passwords", "dialog-password-symbolic"),
    ("privacy", "Privacy", "security-high-symbolic"),
    ("keyboard", "Keyboard", "input-keyboard-symbolic"),
    ("about", "About", "help-about-symbolic"),
];

/// What Settings keeps while it is open: its window, and the panel and toasts
/// that things opened from it use, so they appear over it.
pub struct SettingsUi {
    pub window: adw::Window,
    pub panel: Rc<Panel>,
    pub toasts: adw::ToastOverlay,
    rail: gtk::ListBox,
}

pub fn apply_look(look: Look) {
    adw::StyleManager::default().set_color_scheme(match look {
        Look::Light => adw::ColorScheme::ForceLight,
        Look::Dark => adw::ColorScheme::ForceDark,
        Look::System => adw::ColorScheme::Default,
    });
}

// ---- small pieces ------------------------------------------------------------

/// A line of the page: words on the left, what changes it on the right.
fn row(title: &str, subtitle: &str, control: Option<&gtk::Widget>) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let t = gtk::Label::builder().label(title).xalign(0.0).wrap(true).build();
    t.add_css_class("settings-title");
    words.append(&t);
    if !subtitle.is_empty() {
        let s = gtk::Label::builder().label(subtitle).xalign(0.0).wrap(true).build();
        s.add_css_class("settings-sub");
        words.append(&s);
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    line.add_css_class("settings-row");
    line.append(&words);
    if let Some(c) = control {
        c.set_valign(gtk::Align::Center);
        line.append(c);
    }
    line
}

/// Rows in one rounded group, a hairline between them.
fn group(rows: Vec<gtk::Box>) -> gtk::Box {
    let g = gtk::Box::new(gtk::Orientation::Vertical, 0);
    g.add_css_class("settings-group");
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            g.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        g.append(&r);
    }
    g
}

fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).build();
    l.add_css_class("settings-heading");
    l
}

fn note(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("settings-note");
    l
}

/// A row of buttons of which one is chosen.
fn segmented(options: &[&str], selected: usize, on: impl Fn(usize) + 'static) -> gtk::Widget {
    let on = Rc::new(on);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("segmented");
    let mut first: Option<gtk::ToggleButton> = None;
    for (i, label) in options.iter().enumerate() {
        let b = gtk::ToggleButton::with_label(label);
        b.add_css_class("seg");
        if let Some(f) = &first {
            b.set_group(Some(f));
        } else {
            first = Some(b.clone());
        }
        b.set_active(i == selected);
        let on = on.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                on(i);
            }
        });
        bar.append(&b);
    }
    bar.upcast()
}

fn switch(active: bool, on: impl Fn(bool) + 'static) -> gtk::Widget {
    let s = gtk::Switch::builder().active(active).build();
    s.connect_active_notify(move |s| on(s.is_active()));
    s.upcast()
}

fn button(label: &str, on: impl Fn() + 'static) -> gtk::Widget {
    let b = gtk::Button::with_label(label);
    b.add_css_class("settings-button");
    b.connect_clicked(move |_| on());
    b.upcast()
}

fn page(title: &str, content: Vec<gtk::Widget>) -> gtk::ScrolledWindow {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 14);
    col.add_css_class("settings-page");
    col.append(&heading(title));
    for c in content {
        col.append(&c);
    }
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&col)
        .build()
}

fn w(widget: impl IsA<gtk::Widget>) -> gtk::Widget {
    widget.upcast()
}

// ---- the pages ----------------------------------------------------------------

/// Whether links from other programs come here.
pub(super) fn default_browser_line() -> (String, bool) {
    let ours = "app.searchlinux.Search.desktop";
    let installed = gio::AppInfo::all().iter().any(|a| a.id().is_some_and(|id| id == ours));
    if !installed {
        return ("Install Search first (./install.sh), so the desktop knows it.".to_owned(), false);
    }
    let current = gio::AppInfo::default_for_type("x-scheme-handler/https", false).and_then(|a| a.id());
    if current.is_some_and(|id| id == ours) {
        ("Search is your default browser.".to_owned(), false)
    } else {
        ("Links from other programs open another browser.".to_owned(), true)
    }
}

/// Makes this the browser for web links and pages. False if it couldn't.
pub(super) fn make_default() -> bool {
    let Some(app) = gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|id| id == "app.searchlinux.Search.desktop"))
    else {
        return false;
    };
    ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"].iter().all(|t| app.set_as_default_for_type(t).is_ok())
}

impl Browser {
    pub(super) fn show_settings(self: &Rc<Self>, start: &str) {
        // Already open: bring it forward, at the section asked for.
        if let Some(ui) = self.settings_ui.borrow().as_ref() {
            let at = PAGES.iter().position(|(n, ..)| *n == start).unwrap_or(1) as i32;
            if let Some(r) = ui.rail.row_at_index(at) {
                ui.rail.select_row(Some(&r));
            }
            ui.window.present();
            return;
        }
        let stack = gtk::Stack::new();
        stack.set_hexpand(true);
        stack.add_named(&self.page_new(), Some("new"));
        stack.add_named(&self.page_general(), Some("general"));
        stack.add_named(&self.page_appearance(), Some("appearance"));
        stack.add_named(&self.page_themes(), Some("themes"));
        stack.add_named(&self.page_tabs(), Some("tabs"));
        stack.add_named(&self.page_browsing(), Some("browsing"));
        stack.add_named(&self.page_spaces(), Some("spaces"));
        stack.add_named(&self.page_passwords(), Some("passwords"));
        stack.add_named(&self.page_privacy(), Some("privacy"));
        stack.add_named(&page_keyboard(), Some("keyboard"));
        stack.add_named(&self.page_about(), Some("about"));

        let rail = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).build();
        rail.add_css_class("settings-rail");
        for (name, title, icon) in PAGES {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let image = gtk::Image::from_icon_name(icon);
            image.set_pixel_size(14);
            line.append(&image);
            line.append(&gtk::Label::new(Some(title)));
            let r = gtk::ListBoxRow::new();
            r.set_child(Some(&line));
            r.set_widget_name(name);
            r.add_css_class("settings-rail-row");
            rail.append(&r);
        }
        let shown = stack.clone();
        rail.connect_row_selected(move |_, row| {
            if let Some(row) = row {
                shown.set_visible_child_name(&row.widget_name());
            }
        });
        let at = PAGES.iter().position(|(n, ..)| *n == start).unwrap_or(1) as i32;
        if let Some(r) = rail.row_at_index(at) {
            rail.select_row(Some(&r));
        }

        let window = adw::Window::builder()
            .title("Settings")
            .default_width(720)
            .default_height(540)
            .transient_for(&self.window)
            .build();
        let close = gtk::Button::new();
        close.add_css_class("light");
        close.add_css_class("close");
        close.set_halign(gtk::Align::Start);
        close.set_margin_start(19);
        close.set_margin_top(20);
        close.set_margin_bottom(14);
        let w2 = window.clone();
        close.connect_clicked(move |_| w2.close());
        let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
        left.add_css_class("settings-left");
        left.set_size_request(196, -1);
        left.append(&close);
        left.append(&rail);
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        both.append(&left);
        both.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        both.append(&stack);
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&both));
        // Over the page of settings: what a section opens (the passwords, the
        // permissions), and its notes, so none of it lands behind this window.
        let panel = Panel::new();
        let over = gtk::Overlay::new();
        over.set_child(Some(&handle));
        over.add_overlay(&panel.root);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&over));
        window.set_content(Some(&toasts));
        *self.settings_ui.borrow_mut() = Some(SettingsUi { window: window.clone(), panel, toasts, rail: rail.clone() });
        let this = Rc::downgrade(self);
        window.connect_close_request(move |_| {
            if let Some(b) = this.upgrade() {
                // Out of the way before it goes, so nothing holds it.
                if let Some(ui) = b.settings_ui.borrow_mut().take() {
                    ui.panel.close();
                }
            }
            glib::Propagation::Proceed
        });
        window.present();
    }

    fn page_new(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let version = env!("CARGO_PKG_VERSION");
        let text = whatsnew::changes_for(whatsnew::CHANGELOG, version)
            .map(|t| whatsnew::plain(&t))
            .unwrap_or_else(|| "Nothing written down for this version.".to_owned());
        let label = gtk::Label::builder().label(&text).xalign(0.0).wrap(true).selectable(true).build();
        label.add_css_class("settings-prose");
        page(&format!("What's new in {version}"), vec![w(label)])
    }

    fn page_general(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let s = settings::get();
        let this = Rc::downgrade(self);
        let layout = segmented(
            &["Down the left", "Across the top"],
            if s.layout == Layout::Sidebar { 0 } else { 1 },
            move |i| {
                let next = if i == 0 { Layout::Sidebar } else { Layout::Top };
                settings::update(|s| s.layout = next);
                if let Some(b) = this.upgrade() {
                    b.apply_layout(next);
                }
            },
        );

        let (line, can) = default_browser_line();
        let make = button("Make default", || {
            if !make_default() {
                eprintln!("settings: couldn't set the default browser");
            }
        });
        make.set_sensitive(can);

        let mut bring = vec![];
        let sources = Self::browsers_to_bring_from();
        if sources.is_empty() {
            bring.push(row("No other browser found", "Chrome, Chromium, Brave, Edge, Vivaldi, Opera and Firefox are looked for.", None));
        }
        for src in sources {
            let this = Rc::downgrade(self);
            let name = src.name.clone();
            let go = button("Bring over", move || {
                if let Some(b) = this.upgrade() {
                    b.bring_over(src.clone());
                }
            });
            bring.push(row(&name, "Bookmarks and history", Some(&go)));
        }

        page(
            "General",
            vec![
                w(group(vec![row("Tabs", "Titles down the side, or across the top (Ctrl+Shift+S).", Some(&layout))])),
                w(group(vec![row("Default browser", &line, Some(&make))])),
                w(heading("Bring things over")),
                w(group(bring)),
                w(note("Passwords can't be brought over: other browsers lock them with your desktop's keyring.")),
            ],
        )
    }

    fn page_appearance(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let look = segmented(
            &["System", "Light", "Dark"],
            match settings::get().look {
                Look::System => 0,
                Look::Light => 1,
                Look::Dark => 2,
            },
            |i| {
                let look = [Look::System, Look::Light, Look::Dark][i.min(2)];
                settings::update(|s| s.look = look);
                apply_look(look);
            },
        );
        let force_dark = switch(settings::get().force_dark, dark::set_force_dark);
        page(
            "Appearance",
            vec![
                w(group(vec![row("Look", "Light, dark, or whatever the system is doing.", Some(&look))])),
                w(group(vec![row(
                    "Force dark on pages",
                    "Shows light pages dark, by inverting them. Pictures and video keep their colours, and a page that is already dark is left alone. A site can opt out from its tab's menu.",
                    Some(&force_dark),
                )])),
            ],
        )
    }

    fn page_themes(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let current = settings::get().wall;
        let kinds = [wall::Kind::None, wall::Kind::Color, wall::Kind::Gradient, wall::Kind::Picture];
        let shown = Rc::new(RefCell::new(Vec::<gtk::Widget>::new()));
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 10);

        // What to choose from for the kind picked.
        let fill = {
            let holder = holder.clone();
            move |kind: &wall::Kind| {
                while let Some(c) = holder.first_child() {
                    holder.remove(&c);
                }
                match kind {
                    wall::Kind::None => holder.append(&note("The blank tab stays plain.")),
                    wall::Kind::Color => {
                        let flow = swatch_flow();
                        for i in 0..wall::COLORS.len() {
                            let b = gtk::Button::new();
                            b.add_css_class("swatch");
                            b.add_css_class(&format!("sw-{i}"));
                            b.set_tooltip_text(Some(wall::COLORS[i].name));
                            b.connect_clicked(move |_| choose(|w| {
                                w.kind = wall::Kind::Color;
                                w.color = i;
                            }));
                            flow.append(&b);
                        }
                        holder.append(&flow);
                    }
                    wall::Kind::Gradient => {
                        let flow = swatch_flow();
                        for i in 0..wall::GRADIENTS.len() {
                            let b = gtk::Button::new();
                            b.add_css_class("swatch");
                            b.add_css_class(&format!("gr-{i}"));
                            b.set_tooltip_text(Some(wall::GRADIENTS[i].name));
                            b.connect_clicked(move |_| choose(|w| {
                                w.kind = wall::Kind::Gradient;
                                w.gradient = i;
                            }));
                            flow.append(&b);
                        }
                        holder.append(&flow);
                    }
                    wall::Kind::Picture => {
                        let current = settings::get().wall.picture;
                        let name = std::path::Path::new(&current)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(str::to_owned)
                            .unwrap_or_else(|| "none chosen".to_owned());
                        let choose_btn = button("Choose a picture…", || {
                            let dialog = gtk::FileDialog::builder().title("Choose a picture").build();
                            let filter = gtk::FileFilter::new();
                            filter.add_mime_type("image/*");
                            let filters = gio::ListStore::new::<gtk::FileFilter>();
                            filters.append(&filter);
                            dialog.set_filters(Some(&filters));
                            dialog.open(gtk::Window::NONE, gio::Cancellable::NONE, |file| {
                                if let Some(path) = file.ok().and_then(|f| f.path()) {
                                    let path = path.to_string_lossy().into_owned();
                                    choose(|w| {
                                        w.kind = wall::Kind::Picture;
                                        w.picture = path.clone();
                                    });
                                }
                            });
                        });
                        holder.append(&group(vec![row("Picture", &name, Some(&choose_btn))]));
                    }
                }
            }
        };
        fill(&current.kind);
        let fill = Rc::new(fill);
        let kind_bar = {
            let fill = fill.clone();
            segmented(
                &["None", "Colour", "Gradient", "Picture"],
                kinds.iter().position(|k| *k == current.kind).unwrap_or(0),
                move |i| {
                    let kind = kinds[i.min(3)].clone();
                    if kind == wall::Kind::None {
                        choose(|w| w.kind = wall::Kind::None);
                    }
                    fill(&kind);
                },
            )
        };
        let _ = (shown, fill);
        page(
            "Themes",
            vec![
                w(group(vec![row("Wall", "Behind the blank tab, in light and dark. Drawn once, so it costs nothing while you browse.", Some(&kind_bar))])),
                w(holder),
            ],
        )
    }

    fn page_tabs(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let s = settings::get();
        let pace = segmented(
            &["Later", "Normal", "Sooner"],
            match s.sleep {
                SleepPace::Later => 0,
                SleepPace::Normal => 1,
                SleepPace::Sooner => 2,
            },
            |i| settings::update(|s| s.sleep = [SleepPace::Later, SleepPace::Normal, SleepPace::Sooner][i.min(2)]),
        );
        let mut awake = vec![];
        for site in s.awake.clone() {
            let site2 = site.clone();
            let b = button("Let it sleep", move || settings::update(|s| s.awake.retain(|a| *a != site2)));
            awake.push(row(&site, "Its tabs never sleep", Some(&b)));
        }
        let mut out = vec![
            w(group(vec![row(
                "How soon tabs sleep",
                "A tab left alone gives its page back, and comes back where it was. Later is two hours, Normal half an hour, Sooner ten minutes; less when memory is short.",
                Some(&pace),
            )])),
            w(heading("Kept awake")),
        ];
        if awake.is_empty() {
            out.push(w(note("None. Right-click a tab to keep its site awake.")));
        } else {
            out.push(w(group(awake)));
        }
        page("Tabs", out)
    }

    fn page_browsing(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let s = settings::get();
        let names: Vec<&str> = Engine::ALL.iter().map(|e| e.name()).collect();
        let engine = gtk::DropDown::from_strings(&names);
        engine.set_selected(Engine::ALL.iter().position(|e| *e == s.engine).unwrap_or(0) as u32);
        engine.connect_selected_notify(|d| {
            let e = Engine::ALL[(d.selected() as usize).min(Engine::ALL.len() - 1)];
            settings::update(|s| s.engine = e);
        });
        let server = gtk::Entry::builder()
            .text(&s.translate_url)
            .placeholder_text("https://translate.example.org")
            .width_chars(26)
            .build();
        server.connect_changed(|e| settings::update(|s| s.translate_url = e.text().trim().to_owned()));
        let into = gtk::Entry::builder().text(&s.translate_to).placeholder_text("pt").width_chars(6).build();
        into.connect_changed(|e| settings::update(|s| s.translate_to = e.text().trim().to_lowercase()));
        page(
            "Browsing",
            vec![
                w(group(vec![
                    row("Search engine", "What a search from the field goes to.", Some(&w(engine))),
                    row(
                        "Swipe to go back and forward",
                        "A two-finger swipe left or right over a page. The page gets it first, so maps and carousels still scroll sideways.",
                        Some(&switch(settings::get().swipe_navigation, set_swipe_navigation)),
                    ),
                ])),
                w(heading("Translation")),
                w(group(vec![
                    row("Server", "A LibreTranslate-compatible server. Until one is set, nothing is ever sent.", Some(&w(server))),
                    row("Translate into", "A language code; empty means the desktop's language.", Some(&w(into))),
                ])),
                w(note("Ctrl+Shift+Y translates the page in front; again, it puts the original back. Only the page's text is sent, to that server.")),
            ],
        )
    }

    fn page_spaces(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let mut rows = vec![];
        for sp in self.spaces.borrow().clone() {
            let (rename_id, delete_id) = (sp.id, sp.id);
            let this = Rc::downgrade(self);
            let that = Rc::downgrade(self);
            let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            controls.append(&button("Rename", move || {
                if let Some(b) = this.upgrade() {
                    b.rename_space(rename_id);
                }
            }));
            if self.spaces.borrow().len() > 1 {
                controls.append(&button("Delete", move || {
                    if let Some(b) = that.upgrade() {
                        b.delete_space(delete_id);
                    }
                }));
            }
            rows.push(row(&sp.name, "", Some(&w(controls))));
        }
        let this = Rc::downgrade(self);
        let add = button("New space", move || {
            if let Some(b) = this.upgrade() {
                b.new_space();
            }
        });
        page(
            "Spaces & Pins",
            vec![
                w(group(rows)),
                w(group(vec![row("New space", "A room for a set of tabs, with a wash of colour. Alt+1–9 go to one.", Some(&add))])),
                w(note("Pin a tab (Ctrl+Shift+P) to keep it as a tile at the top; pinned tabs never sleep.")),
                w(note("Close this window and reopen it to see changes to the list.")),
            ],
        )
    }

    fn page_passwords(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let s = settings::get();
        let auto = switch(s.autofill, |on| settings::update(|s| s.autofill = on));
        let (a, b, c) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
        let open = button("Open", move || {
            if let Some(x) = a.upgrade() {
                x.open_passwords();
            }
        });
        let lock = button("Lock now", move || {
            if let Some(x) = b.upgrade() {
                x.lock_vault(true);
            }
        });
        let change = button("Change…", move || {
            if let Some(x) = c.upgrade() {
                x.change_master();
            }
        });
        page(
            "Passwords",
            vec![
                w(group(vec![
                    row("Fill sign-ins automatically", "When the passwords are unlocked and a site has one account saved. With more, you choose.", Some(&auto)),
                    row("Your passwords", "Ctrl+Alt+L. Enter copies one, Delete removes it.", Some(&open)),
                    row("Lock", "They also lock themselves after fifteen minutes unused.", Some(&lock)),
                    row("Master password", "The one that opens them. It can't be recovered if forgotten.", Some(&change)),
                ])),
                w(note("They are kept in one encrypted file, vault.bin, in this browser's data folder. Nothing leaves this computer.")),
            ],
        )
    }

    fn page_privacy(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let s = settings::get();
        let this = Rc::downgrade(self);
        let shield = switch(s.shield, move |on| {
            settings::update(|s| s.shield = on);
            if let Some(b) = this.upgrade() {
                b.apply_shield(on);
            }
        });
        let a = Rc::downgrade(self);
        let permissions = button("Open", move || {
            if let Some(x) = a.upgrade() {
                x.open_permissions();
            }
        });
        let b = Rc::downgrade(self);
        let clear = button("Clear…", move || {
            let Some(x) = b.upgrade() else { return };
            let dialog = adw::AlertDialog::new(Some("Clear history?"), Some("Every place you have been is forgotten. Bookmarks stay."));
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("clear", "Clear");
            dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
            dialog.set_close_response("cancel");
            let y = Rc::downgrade(&x);
            dialog.choose(Some(&x.dialog_parent()), gio::Cancellable::NONE, move |r| {
                if r == "clear" {
                    if let Some(y) = y.upgrade() {
                        y.history.borrow_mut().clear();
                        store::save("history", &*y.history.borrow());
                        y.toast("History cleared.");
                    }
                }
            });
        });
        let keep = switch(s.keep_sign_ins, |on| settings::update(|s| s.keep_sign_ins = on));
        let mut paused = vec![];
        for site in s.shield_paused.clone() {
            let s2 = site.clone();
            let this = Rc::downgrade(self);
            let resume = button("Block again", move || {
                settings::update(|s| s.shield_paused.retain(|p| *p != s2));
                if let Some(b) = this.upgrade() {
                    b.apply_shield(settings::get().shield);
                }
            });
            paused.push(row(&site, "Ads and trackers are not blocked here", Some(&resume)));
        }
        let mut out = vec![
            w(group(vec![
                row("Block ads and trackers", "Stopped before the page loads, so there is nothing to draw.", Some(&shield)),
                row("Keep sign-ins between sessions", "Sites you are signed in to stay so when the browser closes and opens again, as the tabs do. Sign-ins that would have ended when it closed are kept for two weeks.", Some(&keep)),
                row("Site permissions", "Camera, microphone, location and notifications that sites were allowed or blocked.", Some(&permissions)),
                row("History", "Places you have been, kept on this computer only.", Some(&clear)),
            ])),
        ];
        if !paused.is_empty() {
            out.push(w(heading("Ad blocker paused")));
            out.push(w(group(paused)));
        }
        out.push(w(note("No account, no telemetry, nothing sent anywhere except the pages you ask for.")));
        page("Privacy", out)
    }
}

fn page_keyboard() -> gtk::ScrolledWindow {
    let keys: &[(&str, &str)] = &[
        ("Ctrl+L", "Address"),
        ("Ctrl+K", "Switch tab by name"),
        ("Ctrl+T / Ctrl+W", "New tab / close"),
        ("Ctrl+Shift+T", "Reopen a closed tab"),
        ("Ctrl+Tab", "Next tab"),
        ("Ctrl+1–9", "Jump to a tab"),
        ("Alt+1–9", "Go to a space"),
        ("Ctrl+Shift+S", "Tabs down the left or across the top"),
        ("Ctrl+S", "Fold the tabs away"),
        ("Ctrl+Alt+N", "Split view"),
        ("Ctrl+F", "Find in page"),
        ("Ctrl+Shift+R", "Reading mode"),
        ("Ctrl+Shift+O", "Outline of the page"),
        ("Ctrl+Shift+Y", "Translate the page"),
        ("Ctrl+Shift+H", "Hide something on this site"),
        ("Ctrl+Y", "History"),
        ("Ctrl+Shift+B", "Bookmark this page"),
        ("Ctrl+Alt+B", "Bookmarks"),
        ("Ctrl+Shift+J", "Downloads"),
        ("Ctrl+Alt+L", "Passwords"),
        ("Ctrl+Shift+N", "Private tab"),
        ("Ctrl+= / Ctrl+- / Ctrl+0", "Zoom"),
        ("Ctrl+,", "Settings"),
    ];
    let rows: Vec<gtk::Box> = keys
        .iter()
        .map(|(k, what)| {
            let key = gtk::Label::new(Some(k));
            key.add_css_class("settings-key");
            row(what, "", Some(&key.upcast()))
        })
        .collect();
    page("Keyboard", vec![w(group(rows))])
}

impl Browser {
    fn page_about(self: &Rc<Self>) -> gtk::ScrolledWindow {
        let this = Rc::downgrade(self);
        let check = button("Check now", move || {
            if let Some(b) = this.upgrade() {
                b.updates_button_clicked();
            }
        });
        let auto = switch(settings::get().check_updates, |on| settings::update(|s| s.check_updates = on));
        page(
            "About",
            vec![
                w(group(vec![
                    row("Search for Linux", &format!("Version {}", env!("CARGO_PKG_VERSION")), None),
                    row("Updates", &updates::status_line(), Some(&check)),
                    row("Check for updates by itself", "A few seconds after start and every few hours. Nothing is installed until you say so.", Some(&auto)),
                    row("Made after Search for the Mac", "By Office Commun. Their design and block list, under the MIT license.", None),
                    row("Built with", "Rust, GTK 4, libadwaita and WebKitGTK.", None),
                ])),
                w(note("github.com/castrogusttavo/search-linux")),
            ],
        )
    }
}

fn swatch_flow() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(8)
        .column_spacing(8)
        .row_spacing(8)
        .halign(gtk::Align::Start)
        .build()
}

/// A change to the wall: saved, and drawn now.
fn choose(change: impl FnOnce(&mut wall::Wall)) {
    settings::update(|s| change(&mut s.wall));
    crate::palette::reload();
}
