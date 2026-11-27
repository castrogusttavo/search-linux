//! Settings: how it looks, how soon tabs sleep, whether the ad blocker is on.

use adw::prelude::*;

use crate::settings::{self, Look, SleepPace};

pub fn apply_look(look: Look) {
    adw::StyleManager::default().set_color_scheme(match look {
        Look::Light => adw::ColorScheme::ForceLight,
        Look::Dark => adw::ColorScheme::ForceDark,
        Look::System => adw::ColorScheme::Default,
    });
}

pub fn show(parent: &adw::ApplicationWindow, on_shield: impl Fn(bool) + 'static) {
    let current = settings::get();

    let look = adw::ComboRow::builder()
        .title("Look")
        .subtitle("Light, dark, or whatever the system is doing")
        .model(&gtk::StringList::new(&["System", "Light", "Dark"]))
        .selected(match current.look {
            Look::System => 0,
            Look::Light => 1,
            Look::Dark => 2,
        })
        .build();
    look.connect_selected_notify(|row| {
        let look = [Look::System, Look::Light, Look::Dark][row.selected().min(2) as usize];
        settings::update(|s| s.look = look);
        apply_look(look);
    });

    let sleep = adw::ComboRow::builder()
        .title("How soon tabs sleep")
        .subtitle("A tab left alone gives its page back, and comes back where it was")
        .model(&gtk::StringList::new(&["Later (two hours)", "Normal (half an hour)", "Sooner (ten minutes)"]))
        .selected(match current.sleep {
            SleepPace::Later => 0,
            SleepPace::Normal => 1,
            SleepPace::Sooner => 2,
        })
        .build();
    sleep.connect_selected_notify(|row| {
        let pace = [SleepPace::Later, SleepPace::Normal, SleepPace::Sooner][row.selected().min(2) as usize];
        settings::update(|s| s.sleep = pace);
    });

    let shield = adw::SwitchRow::builder()
        .title("Block ads and trackers")
        .subtitle("Stopped before the page loads, so there is nothing to draw")
        .active(current.shield)
        .build();
    shield.connect_active_notify(move |row| {
        settings::update(|s| s.shield = row.is_active());
        on_shield(row.is_active());
    });

    // Passwords: the vault is asked for when it is first needed; these two
    // are the only things to do with it from here.
    let lock = adw::ActionRow::builder()
        .title("Lock passwords now")
        .subtitle("They also lock themselves after fifteen minutes unused")
        .activatable(true)
        .build();
    let window = parent.clone();
    lock.connect_activated(move |_| {
        let _ = gtk::prelude::WidgetExt::activate_action(&window, "win.vault-lock", None);
    });
    let change = adw::ActionRow::builder()
        .title("Change master password…")
        .activatable(true)
        .build();
    let window = parent.clone();
    change.connect_activated(move |_| {
        let _ = gtk::prelude::WidgetExt::activate_action(&window, "win.vault-change", None);
    });
    let autofill = adw::SwitchRow::builder()
        .title("Fill sign-ins automatically")
        .subtitle("When the passwords are unlocked and a site has one account saved. With more, you choose.")
        .active(current.autofill)
        .build();
    autofill.connect_active_notify(|row| settings::update(|s| s.autofill = row.is_active()));
    let passwords = adw::PreferencesGroup::builder().title("Passwords").build();
    passwords.add(&autofill);
    passwords.add(&lock);
    passwords.add(&change);

    let sites = adw::ActionRow::builder()
        .title("Site permissions…")
        .subtitle("Camera, microphone, location and notifications that sites were allowed or blocked")
        .activatable(true)
        .build();
    let window = parent.clone();
    sites.connect_activated(move |_| {
        let _ = gtk::prelude::WidgetExt::activate_action(&window, "win.permissions", None);
    });

    let appearance = adw::PreferencesGroup::builder().title("Appearance").build();
    appearance.add(&look);
    let tabs = adw::PreferencesGroup::builder().title("Tabs").build();
    tabs.add(&sleep);
    let privacy = adw::PreferencesGroup::builder().title("Privacy").build();
    privacy.add(&shield);
    privacy.add(&sites);

    let page = adw::PreferencesPage::new();
    page.add(&appearance);
    page.add(&tabs);
    page.add(&privacy);
    page.add(&passwords);

    let window = adw::PreferencesWindow::builder()
        .title("Settings")
        .modal(true)
        .transient_for(parent)
        .default_width(520)
        .default_height(460)
        .build();
    window.add(&page);
    window.present();
}
