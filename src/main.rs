mod browser;
mod bookmarks;
mod curtain;
mod history;
mod omnibox;
mod permissions;
mod palette;
mod pressure;
mod settings;
mod session;
mod space;
mod shield;
mod store;
mod vault;

use std::rc::Rc;

use adw::prelude::*;

const APP_ID: &str = "app.searchlinux.Search";

thread_local! {
    /// The one browser. A second `search`, or a link from another app, reaches
    /// this process (the application is single-instance) and finds it here.
    static BROWSER: std::cell::RefCell<Option<Rc<browser::Browser>>> = const { std::cell::RefCell::new(None) };
}

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        // Links and files opened with this app, from a shell or another program.
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| {
        limit_web_memory();
        shield::shared().compile();
        install_style();
    });
    app.connect_activate(|app| {
        launch(app).present();
    });
    app.connect_open(|app, files, _| {
        let browser = launch(app);
        for file in files {
            browser.open_url(&file.uri());
        }
        browser.present();
    });

    app.run()
}

/// The browser, made the first time it is asked for.
fn launch(app: &adw::Application) -> Rc<browser::Browser> {
    if let Some(existing) = BROWSER.with(|b| b.borrow().clone()) {
        return existing;
    }
    let browser = browser::Browser::build(app);
    BROWSER.with(|b| *b.borrow_mut() = Some(browser.clone()));
    browser.present();
    browser.watch_for_sleep();

    // Dev hooks: open pages, and render the window to a PNG and quit.
    let urls: Vec<String> = std::env::var("SEARCH_URLS")
        .map(|u| u.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    browser.start(&urls);
    if let Ok(spec) = std::env::var("SEARCH_DO") {
        browser.dev_steps(&spec);
    }
    if let Ok(spec) = std::env::var("SEARCH_WAKE") {
        if let Some((secs, n)) = spec.split_once(':').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))) {
            let browser = browser.clone();
            gtk::glib::timeout_add_seconds_local_once(secs, move || browser.select_nth(n));
        }
    }
    if let Ok(path) = std::env::var("SEARCH_SHOT") {
        let app = app.clone();
        let shooter = browser.clone();
        // Retries: a window nobody is looking at may not have drawn yet.
        let tries = std::cell::Cell::new(0);
        let first = std::env::var("SEARCH_SHOT_DELAY").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
        gtk::glib::timeout_add_seconds_local(first, move || {
            tries.set(tries.get() + 1);
            if shooter.shoot(&path) || tries.get() >= 4 {
                app.quit();
                return gtk::glib::ControlFlow::Break;
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    browser
}

/// The frame's colours follow the system, and change with it.
fn install_style() {
    let provider = Rc::new(gtk::CssProvider::new());
    let manager = adw::StyleManager::default();
    // Light, dark, or the system's own (dev: `SEARCH_LOOK=light|dark`).
    match std::env::var("SEARCH_LOOK").as_deref() {
        Ok("light") => manager.set_color_scheme(adw::ColorScheme::ForceLight),
        Ok("dark") => manager.set_color_scheme(adw::ColorScheme::ForceDark),
        _ => browser::apply_look(settings::get().look),
    }

    let apply = {
        let provider = provider.clone();
        move |m: &adw::StyleManager| provider.load_from_string(&palette::css(m.is_dark()))
    };
    apply(&manager);
    manager.connect_dark_notify(apply);

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &*provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
    }
}

/// Tell WebKit how much a page's process may hold before it starts giving
/// caches back. Applies to processes started after this, so before any page.
fn limit_web_memory() {
    let mut settings = webkit6::MemoryPressureSettings::new();
    settings.set_memory_limit(768); // MB per web process
    // Strict first: WebKit insists the conservative one stays below it.
    settings.set_strict_threshold(0.75); // trim hard at three quarters
    settings.set_conservative_threshold(0.5); // start trimming at half of it
    // No kill threshold: a page is trimmed, never killed.
    webkit6::NetworkSession::set_memory_pressure_settings(&mut settings);
}
