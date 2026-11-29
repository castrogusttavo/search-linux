//! Updates, as the person sees them: a note when a newer version exists, one
//! button to install it, one to restart into it. The engine is `crate::update`.
//!
//! A check runs shortly after start and every few hours, in the background; each
//! version is announced once. Nothing is installed without a click. Installs the
//! program can't change by itself (a system package) get the command to run.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use super::*;
use crate::update::{self, Announcer, Env, InstallKind, Release, Schedule};

#[derive(Default)]
struct State {
    /// A newer release is known (so the Settings page can offer it again).
    release: Option<Release>,
    /// Installed on disk; only a restart is left.
    installed: Option<std::path::PathBuf>,
    busy: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static ANNOUNCER: RefCell<Announcer> = RefCell::new(Announcer::default());
    static ANNOUNCED: RefCell<Option<adw::Toast>> = const { RefCell::new(None) };
    static ENV: RefCell<Option<Env>> = const { RefCell::new(None) };
}

fn env() -> Env {
    ENV.with(|e| e.borrow_mut().get_or_insert_with(Env::detect).clone())
}

/// What the About page says about updates.
pub(super) fn status_line() -> String {
    let e = env();
    STATE.with(|s| {
        let s = s.borrow();
        if s.installed.is_some() {
            "Installed. Restart Search to use it.".to_owned()
        } else if let Some(r) = &s.release {
            format!("Version {} is available.", r.version)
        } else {
            format!("Up to date ({}, {}).", update::current_version(), e.kind.label())
        }
    })
}

impl Browser {
    /// Starts the background checks (not in a development build, unless a test asks).
    pub fn watch_for_updates(self: &Rc<Self>) {
        let e = env();
        if !e.auto_checks() {
            return;
        }
        let schedule = Rc::new(RefCell::new(Schedule::new(Instant::now(), update::STARTUP_DELAY)));
        // A light tick; the schedule decides whether a check is due. It never checks
        // while the setting is off, and a failed check backs off instead of repeating.
        glib::timeout_add_seconds_local(30, move || {
            // Any open window can announce; when none is left the process is ending.
            let Some(b) = super::active() else { return glib::ControlFlow::Break };
            let now = Instant::now();
            if settings::get().check_updates && schedule.borrow().due(now) && !STATE.with(|s| s.borrow().busy) {
                let sched = schedule.clone();
                b.check_for_updates(false, move |ok| {
                    let now = Instant::now();
                    if ok { sched.borrow_mut().on_success(now) } else { sched.borrow_mut().on_failure(now) }
                });
                // Don't start another while this one runs.
                schedule.borrow_mut().on_success(now);
            }
            glib::ControlFlow::Continue
        });
    }

    /// One check. `manual`: say so when there is nothing new, or it failed.
    pub fn check_for_updates(self: &Rc<Self>, manual: bool, done: impl Fn(bool) + 'static) {
        if STATE.with(|s| s.borrow().busy) {
            return;
        }
        STATE.with(|s| s.borrow_mut().busy = true);
        if manual {
            self.toast("Looking for updates…");
        }
        let this = self.clone();
        let e = env();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || update::check(&e)).await;
            STATE.with(|s| s.borrow_mut().busy = false);
            match result {
                Ok(Ok(Some(release))) => {
                    STATE.with(|s| s.borrow_mut().release = Some(release.clone()));
                    let first = ANNOUNCER.with(|a| a.borrow_mut().should_announce(&release.version));
                    if manual || first {
                        this.announce(&release);
                    }
                    done(true);
                }
                Ok(Ok(None)) => {
                    done(true);
                    STATE.with(|s| s.borrow_mut().release = None);
                    if manual {
                        this.toast("Search is up to date");
                    }
                }
                Ok(Err(why)) => {
                    done(false);
                    if manual {
                        this.toast(&format!("Couldn't check for updates: {why}"));
                    }
                }
                Err(_) => done(false),
            }
        });
    }

    /// The note: what is available, and the one thing to do about it.
    fn announce(self: &Rc<Self>, release: &Release) {
        let toast = adw::Toast::new(&format!("Search {} is available", release.version));
        toast.set_timeout(0); // stays until it's dealt with
        let this = Rc::downgrade(self);
        let r = release.clone();
        if release.asset.is_some() {
            toast.set_button_label(Some("Update"));
            toast.connect_button_clicked(move |_| {
                if let Some(b) = this.upgrade() {
                    b.install_update(r.clone());
                }
            });
        } else if let Some(cmd) = release.command.clone() {
            toast.set_button_label(Some("Copy command"));
            toast.connect_button_clicked(move |_| {
                if let Some(b) = this.upgrade() {
                    if let Some(d) = gtk::gdk::Display::default() {
                        d.clipboard().set_text(&cmd);
                    }
                    b.toast("Copied. Run it in a terminal.");
                }
            });
        } else {
            toast.set_button_label(Some("Open release"));
            toast.connect_button_clicked(move |_| {
                if let Some(b) = this.upgrade() {
                    b.open_url(&r.page);
                }
            });
        }
        ANNOUNCED.with(|a| *a.borrow_mut() = Some(toast.clone()));
        self.toast_host().add_toast(toast);
    }

    /// Downloads, checks the signature, installs; then offers the restart.
    pub fn install_update(self: &Rc<Self>, release: Release) {
        if STATE.with(|s| s.borrow().busy) {
            return;
        }
        STATE.with(|s| s.borrow_mut().busy = true);
        if let Some(t) = ANNOUNCED.with(|a| a.borrow_mut().take()) {
            t.dismiss();
        }
        let working = adw::Toast::new(&format!("Downloading Search {}…", release.version));
        working.set_timeout(0);
        self.toast_host().add_toast(working.clone());
        let this = self.clone();
        let e = env();
        let progress = Arc::new(AtomicU64::new(0));
        glib::spawn_future_local(async move {
            let p = progress.clone();
            let result = gio::spawn_blocking(move || update::update(&e, &release, Some(&p))).await;
            working.dismiss();
            STATE.with(|s| s.borrow_mut().busy = false);
            match result {
                Ok(Ok(exe)) => {
                    STATE.with(|s| s.borrow_mut().installed = Some(exe));
                    this.offer_restart();
                }
                Ok(Err(why)) => this.toast(&format!("Update failed: {why}")),
                Err(_) => this.toast("Update failed."),
            }
        });
    }

    fn offer_restart(self: &Rc<Self>) {
        let toast = adw::Toast::new("Updated. Restart to use the new version");
        toast.set_timeout(0);
        toast.set_button_label(Some("Restart"));
        let this = Rc::downgrade(self);
        toast.connect_button_clicked(move |_| {
            if let Some(b) = this.upgrade() {
                b.restart();
            }
        });
        self.toast_host().add_toast(toast);
    }

    /// Starts the installed program again and quits this one. Tabs come back from the session.
    pub fn restart(self: &Rc<Self>) {
        let Some(exe) = STATE.with(|s| s.borrow().installed.clone()) else { return };
        let appimage = matches!(env().kind, InstallKind::AppImage(_));
        self.save_session();
        update::spawn_detached(&exe, appimage);
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }

    /// Development hook: check, and install what is found, without a click.
    pub(super) fn dev_update(self: &Rc<Self>) {
        let this = self.clone();
        self.check_for_updates(true, move |_| {
            if let Some(r) = STATE.with(|s| s.borrow().release.clone()) {
                this.install_update(r);
            }
        });
    }

    /// The About page's button.
    pub(super) fn updates_button_clicked(self: &Rc<Self>) {
        let (installed, release) = STATE.with(|s| {
            let s = s.borrow();
            (s.installed.is_some(), s.release.clone())
        });
        if installed {
            self.restart();
        } else if let Some(r) = release {
            self.announce(&r);
        } else {
            self.check_for_updates(true, |_| {});
        }
    }
}
