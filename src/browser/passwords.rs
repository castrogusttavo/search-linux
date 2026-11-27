//! Passwords: the vault's part of the browser. Saving a sign-in once a form
//! has been sent, filling a login by itself when the site has exactly one
//! account saved (with several, offering them when a password field is used),
//! and a panel to see, copy and delete them.
//!
//! The vault itself, and all of its cryptography, is `crate::vault`. What is
//! here is only when it is opened, what is asked of the person, and what is
//! shown.

use std::time::Duration;

use serde::Deserialize;
use zeroize::Zeroizing;

use super::*;
use crate::vault::{self, Change, Error, Kdf, Vault};

const VAULT_FILE: &str = "vault.bin";
/// An unlocked vault locks itself after this long unused.
const AUTO_LOCK: Duration = Duration::from_secs(15 * 60);
/// The world the page script runs in: the page can't see it.
pub(super) const VAULT_WORLD: &str = "search-vault";
pub(super) const VAULT_JS: &str = include_str!("../js/vault.js");
const UNLOCK_KEY: &str = "\u{1}unlock";
/// Between a host and a name in a panel row's key: not a character in either.
const SPLIT: char = '\u{1f}';

#[derive(Deserialize)]
struct Message {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
}

type Then = Box<dyn FnOnce(&Rc<Browser>)>;

/// The cost of opening the vault. Debug builds can be told to make it cheap
/// (`SEARCH_VAULT_FAST`) so tests don't wait; a release build cannot.
fn kdf() -> Kdf {
    #[cfg(debug_assertions)]
    if std::env::var_os("SEARCH_VAULT_FAST").is_some() {
        return Kdf { m_kib: 64, t: 1, p: 1 };
    }
    Kdf::STRONG
}

/// Dev only, and only in a debug build: answer the master-password question
/// without a dialog. Compiled out of a release build entirely.
#[cfg(debug_assertions)]
fn dev_password() -> Option<Zeroizing<String>> {
    std::env::var("SEARCH_VAULT_PASSWORD").ok().map(Zeroizing::new)
}
#[cfg(not(debug_assertions))]
fn dev_password() -> Option<Zeroizing<String>> {
    None
}

impl Browser {
    // ---- what the page says ------------------------------------------------

    /// A message from the page script. The site is taken from the tab's own
    /// address, never from the message.
    pub(super) fn vault_message(self: &Rc<Self>, tab: u64, raw: &str) {
        if self.current.get() != Some(tab) {
            return; // a page in the background asks for nothing
        }
        let Ok(msg) = serde_json::from_str::<Message>(raw) else { return };
        let password = Zeroizing::new(msg.password);
        let (url, private) = match self.tabs.borrow().iter().find(|t| t.id == tab) {
            Some(t) => (t.url.clone(), t.private),
            None => return,
        };
        match msg.kind.as_str() {
            "submit" if !private => self.offer_to_save(&url, &msg.username, password),
            "form" => self.autofill(&url),
            "focus" => self.offer_fill(&url),
            "blur" => self.hide_fill(),
            _ => {}
        }
    }

    fn offer_to_save(self: &Rc<Self>, url: &str, username: &str, password: Zeroizing<String>) {
        if !vault::fillable(url) || password.is_empty() {
            return;
        }
        let Some(host) = vault::host_key(url) else { return };
        // What a page typed into a field is shown in a message: one plain line.
        let username: String = username.chars().filter(|c| !c.is_control()).take(60).collect();
        if self.vault.borrow().as_ref().is_some_and(|v| v.knows(&host, &username, &password)) {
            return;
        }
        let who = if username.is_empty() { host.clone() } else { format!("{username} on {host}") };
        let toast = adw::Toast::new(&format!("Save password for {who}?"));
        toast.set_button_label(Some("Save"));
        toast.set_timeout(12);
        let pending = Rc::new(RefCell::new(Some((host, username, password))));
        let this = Rc::downgrade(self);
        toast.connect_button_clicked(move |_| {
            let (Some(b), Some((host, username, password))) = (this.upgrade(), pending.borrow_mut().take()) else {
                return;
            };
            b.with_vault(Box::new(move |b| b.keep(&host, &username, &password)));
        });
        self.toasts.add_toast(toast);
    }

    pub(super) fn keep(&self, host: &str, username: &str, password: &str) {
        let change = match self.vault.borrow_mut().as_mut() {
            Some(v) => v.upsert(host, username, password, Self::now()),
            None => return,
        };
        self.persist_vault();
        self.toast(match change {
            Change::Added => "Password saved",
            Change::Updated => "Password updated",
            Change::Unchanged => "Already saved",
        });
    }

    // ---- filling what is kept ------------------------------------------------

    /// A login form is on the page: if the vault is open and this site has
    /// exactly one account, fill it. Several accounts are never guessed
    /// between; they are offered when a field is used. Whatever a person has
    /// already typed stays.
    pub(super) fn autofill(self: &Rc<Self>, url: &str) {
        if !settings::get().autofill || !vault::fillable(url) {
            return;
        }
        let Some(host) = vault::host_key(url) else { return };
        let only = match self.vault.borrow().as_ref() {
            Some(v) => {
                let mine = v.for_host(&host);
                if mine.len() != 1 {
                    return;
                }
                mine[0].username.clone()
            }
            None => return,
        };
        self.fill_account(&host, &only, true);
    }

    /// The page in front, right after the vault was opened.
    fn autofill_current(self: &Rc<Self>) {
        let url = self.current_url();
        self.autofill(&url);
    }

    /// Writes an account into the page in front. `only_empty` leaves anything
    /// already there alone.
    fn fill_account(&self, host: &str, username: &str, only_empty: bool) {
        let password = self
            .vault
            .borrow()
            .as_ref()
            .and_then(|v| v.for_host(host).into_iter().find(|e| e.username == username).map(|e| Zeroizing::new(e.password.clone())));
        let (Some(password), Some(view)) = (password, self.current_view()) else { return };
        let (Ok(user), Ok(pass)) = (serde_json::to_string(username), serde_json::to_string(&*password)) else {
            return;
        };
        let script = Zeroizing::new(format!("window.__searchFill({user}, {pass}, {only_empty})"));
        view.evaluate_javascript(&script, Some(VAULT_WORLD), None, gio::Cancellable::NONE, |_| {});
        self.vault_used.set(Instant::now());
    }

    // ---- offering what is kept ----------------------------------------------

    /// Under a password field being used: the accounts for this site, to pick
    /// from. Nothing is filled until one is picked.
    fn offer_fill(self: &Rc<Self>, url: &str) {
        let Some(host) = vault::host_key(url).filter(|_| vault::fillable(url)) else {
            return self.hide_fill();
        };
        let items: Vec<Item> = match self.vault.borrow().as_ref() {
            Some(v) => v
                .for_host(&host)
                .into_iter()
                .map(|e| Item {
                    title: if e.username.is_empty() { "(no name)".to_owned() } else { e.username.clone() },
                    detail: host.clone(),
                    key: e.username.clone(),
                })
                .collect(),
            // Locked: say there is something to open, without saying what.
            None if store::exists(VAULT_FILE) => vec![Item {
                title: "Unlock passwords…".to_owned(),
                detail: String::new(),
                key: UNLOCK_KEY.to_owned(),
            }],
            None => Vec::new(),
        };
        self.fill_box.set_visible(!items.is_empty());
        self.fill_list.set(items);
        self.vault_used.set(Instant::now());
    }

    pub(super) fn hide_fill(&self) {
        self.fill_box.set_visible(false);
    }

    pub(super) fn wire_fill(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.fill_list.root.connect_row_activated(move |_, row| {
            let Some(b) = this.upgrade() else { return };
            if let Some(key) = b.fill_list.key_at(row.index()) {
                b.pick_account(&key);
            }
        });
    }

    pub(super) fn pick_account(self: &Rc<Self>, key: &str) {
        self.hide_fill();
        if key == UNLOCK_KEY {
            let url = self.current_url();
            self.with_vault(Box::new(move |b| {
                b.autofill(&url);
                b.offer_fill(&url);
            }));
            return;
        }
        let url = self.current_url();
        let Some(host) = vault::host_key(&url).filter(|_| vault::fillable(&url)) else { return };
        // A person picked it: it goes in, over whatever is there.
        self.fill_account(&host, key, false);
    }

    // ---- the panel ---------------------------------------------------------

    pub(super) fn open_passwords(self: &Rc<Self>) {
        self.with_vault(Box::new(|b| {
            let this = Rc::downgrade(&b.clone());
            let provider: items::Provider = Rc::new({
                let this = this.clone();
                move |q| {
                    let Some(b) = this.upgrade() else { return Vec::new() };
                    let q = q.to_lowercase();
                    let vault = b.vault.borrow();
                    let Some(v) = vault.as_ref() else { return Vec::new() };
                    let mut rows: Vec<Item> = v
                        .entries()
                        .iter()
                        .filter(|e| q.is_empty() || e.host.contains(&q) || e.username.to_lowercase().contains(&q))
                        .map(|e| Item {
                            title: e.host.clone(),
                            detail: e.username.clone(),
                            key: format!("{}{SPLIT}{}", e.host, e.username),
                        })
                        .collect();
                    rows.sort_by(|a, b| a.title.cmp(&b.title).then(a.detail.cmp(&b.detail)));
                    rows
                }
            });
            let pick: items::Pick = Rc::new({
                let this = this.clone();
                move |key| {
                    if let Some(b) = this.upgrade() {
                        b.copy_password(key);
                    }
                }
            });
            let remove: items::Pick = Rc::new(move |key| {
                if let Some(b) = this.upgrade() {
                    b.forget(key);
                }
            });
            b.field.set_visible(false);
            b.panel().open_deletable("Passwords — Enter copies, Delete removes", provider, pick, remove);
        }));
    }

    fn copy_password(&self, key: &str) {
        let Some((host, username)) = key.split_once(SPLIT) else { return };
        let password = self
            .vault
            .borrow()
            .as_ref()
            .and_then(|v| v.for_host(host).into_iter().find(|e| e.username == username).map(|e| Zeroizing::new(e.password.clone())));
        let Some(password) = password else { return };
        let clipboard = self.window.clipboard();
        clipboard.set_text(&password);
        self.toast("Password copied. It leaves the clipboard in 30 seconds.");
        // Cleared, but only if it is still what was put there.
        let wipe = password.clone();
        glib::timeout_add_seconds_local_once(30, move || {
            let clipboard = gtk::gdk::Display::default().map(|d| d.clipboard());
            if let Some(clipboard) = clipboard {
                let again = clipboard.clone();
                clipboard.read_text_async(gio::Cancellable::NONE, move |text| {
                    if matches!(text, Ok(Some(t)) if t.as_str() == wipe.as_str()) {
                        again.set_text("");
                    }
                });
            }
        });
        self.vault_used.set(Instant::now());
    }

    fn forget(&self, key: &str) {
        let Some((host, username)) = key.split_once(SPLIT) else { return };
        if let Some(v) = self.vault.borrow_mut().as_mut() {
            v.remove(host, username);
        }
        self.persist_vault();
        self.toast("Removed");
    }

    // ---- opening the vault ---------------------------------------------------

    /// Runs `then` once the vault is open: at once if it is, else after the
    /// master password has been asked for (or made).
    pub(super) fn with_vault(self: &Rc<Self>, then: Then) {
        if self.vault.borrow().is_some() {
            self.vault_used.set(Instant::now());
            return then(self);
        }
        if self.vault_busy.get() {
            self.toast("One moment…");
            return;
        }
        let this = self.clone();
        if store::exists(VAULT_FILE) {
            self.ask_password(
                "Unlock passwords",
                "Enter your master password.",
                false,
                Box::new(move |pw, _| this.unlock_with(pw, then)),
            );
        } else {
            self.ask_password(
                "Create a master password",
                "It protects the passwords you save. There is no way to recover it if it is forgotten.",
                true,
                Box::new(move |pw, again| {
                    if let Err(why) = vault::check_new_password(&pw, &again) {
                        this.toast(why);
                        return this.with_vault(then);
                    }
                    this.create_with(pw, then);
                }),
            );
        }
    }

    fn unlock_with(self: &Rc<Self>, password: Zeroizing<String>, then: Then) {
        let Some(file) = store::read_bytes(VAULT_FILE) else {
            self.toast("The password file is missing.");
            return;
        };
        self.vault_busy.set(true);
        let this = self.clone();
        glib::spawn_future_local(async move {
            // The key stretching is meant to be slow: off the interface's thread.
            let opened = gio::spawn_blocking(move || Vault::unlock(&file, &password)).await;
            this.vault_busy.set(false);
            match opened {
                Ok(Ok(v)) => {
                    *this.vault.borrow_mut() = Some(v);
                    this.vault_used.set(Instant::now());
                    // The page in front may be waiting for exactly this.
                    this.autofill_current();
                    then(&this);
                }
                Ok(Err(Error::WrongPasswordOrTampered)) => {
                    this.toast("Wrong password.");
                    this.with_vault(then);
                }
                _ => this.toast("The password file can't be read."),
            }
        });
    }

    fn create_with(self: &Rc<Self>, password: Zeroizing<String>, then: Then) {
        self.vault_busy.set(true);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let made = gio::spawn_blocking(move || Vault::create(&password, kdf())).await;
            this.vault_busy.set(false);
            match made {
                Ok(Ok(v)) => {
                    *this.vault.borrow_mut() = Some(v);
                    this.vault_used.set(Instant::now());
                    this.persist_vault();
                    this.toast("Passwords are ready.");
                    then(&this);
                }
                _ => this.toast("Couldn't make the password file."),
            }
        });
    }

    fn persist_vault(&self) {
        let sealed = self.vault.borrow().as_ref().map(Vault::seal);
        match sealed {
            Some(Ok(bytes)) => {
                if let Err(e) = store::write_private(VAULT_FILE, &bytes) {
                    eprintln!("vault: couldn't write: {e}");
                    self.toast("Couldn't save the password file.");
                }
            }
            Some(Err(_)) => self.toast("Couldn't seal the password file."),
            None => {}
        }
    }

    // ---- locking ---------------------------------------------------------------

    pub(super) fn lock_vault(&self, say: bool) {
        // Dropped, which wipes the key.
        if self.vault.borrow_mut().take().is_some() && say {
            self.toast("Passwords locked.");
        }
        self.hide_fill();
    }

    /// Called on the timer: a vault left alone locks itself.
    pub(super) fn vault_idle(&self) {
        if self.vault.borrow().is_some() && self.vault_used.get().elapsed() >= AUTO_LOCK {
            self.lock_vault(false);
            self.toast("Passwords locked after 15 minutes.");
        }
    }

    pub(super) fn change_master(self: &Rc<Self>) {
        self.with_vault(Box::new(|b| {
            let this = b.clone();
            b.ask_password(
                "New master password",
                "Your saved passwords are kept; only the password that opens them changes.",
                true,
                Box::new(move |pw, again| {
                    if let Err(why) = vault::check_new_password(&pw, &again) {
                        return this.toast(why);
                    }
                    // Taken out of the browser while it works, and put back.
                    let Some(mut v) = this.vault.borrow_mut().take() else { return };
                    this.vault_busy.set(true);
                    let this = this.clone();
                    glib::spawn_future_local(async move {
                        let done = gio::spawn_blocking(move || {
                            let r = v.change_password(&pw);
                            (v, r)
                        })
                        .await;
                        this.vault_busy.set(false);
                        match done {
                            Ok((v, result)) => {
                                *this.vault.borrow_mut() = Some(v);
                                if result.is_ok() {
                                    this.persist_vault();
                                    this.toast("Master password changed.");
                                } else {
                                    this.toast("Couldn't change the master password.");
                                }
                            }
                            Err(_) => this.toast("Couldn't change the master password."),
                        }
                    });
                }),
            );
        }));
    }

    // ---- the question ------------------------------------------------------------

    /// Asks for the master password (and, when making one, again to be sure).
    fn ask_password(
        &self,
        heading: &str,
        body: &str,
        twice: bool,
        then: Box<dyn FnOnce(Zeroizing<String>, Zeroizing<String>)>,
    ) {
        if let Some(pw) = dev_password() {
            return then(pw.clone(), pw);
        }
        let first = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text("Master password").build();
        let second = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text("Again").build();
        first.set_activates_default(true);
        second.set_activates_default(true);
        let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
        form.append(&first);
        if twice {
            form.append(&second);
        }
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("ok", "OK");
        dialog.set_default_response(Some("ok"));
        dialog.set_close_response("cancel");
        dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
        dialog.set_extra_child(Some(&form));
        let (a, b) = (first.clone(), second.clone());
        dialog.choose(Some(&self.dialog_parent()), gio::Cancellable::NONE, move |response| {
            if response == "ok" {
                then(Zeroizing::new(a.text().to_string()), Zeroizing::new(b.text().to_string()));
            }
        });
        first.grab_focus();
    }
}
