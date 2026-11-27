mod browser;
mod bookmarks;
mod curtain;
mod history;
mod import;
mod omnibox;
mod permissions;
mod palette;
mod pressure;
mod settings;
mod session;
mod space;
mod shield;
mod store;
mod translate;
mod update;
mod vault;
mod web;
mod whatsnew;
mod wall;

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
        palette::install();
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
    browser.watch_for_updates();

    // Dev hooks: open pages, and render the window to a PNG and quit.
    let urls: Vec<String> = std::env::var("SEARCH_URLS")
        .map(|u| u.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    browser.start(&urls);
    // The first time, a welcome; after an update, what is new. Not while a
    // test is driving the window with pages of its own.
    if urls.is_empty() || std::env::var_os("SEARCH_WELCOME").is_some() {
        browser.greet();
    }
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

/// Tell WebKit how much a page's process may hold before it starts giving
/// caches back. Applies to processes started after this, so before any page.
///
/// A fixed small number made heavy pages (a design tool, a video call) sit above the limit
/// all the time, so WebKit trimmed in a loop and the page stalled. The limit follows the
/// machine instead: a quarter of the RAM, between 768 MB and 4 GB per web process. Idle tabs
/// are still put to sleep by `pressure`, so this only decides when a *busy* page is trimmed.
fn limit_web_memory() {
    let mut settings = webkit6::MemoryPressureSettings::new();
    settings.set_memory_limit(web_memory_limit_mb(total_ram_mb()));
    // Strict first: WebKit insists the conservative one stays below it.
    settings.set_strict_threshold(0.85); // trim hard at 85% of the limit
    settings.set_conservative_threshold(0.7); // start trimming at 70% of it
    // No kill threshold: a page is trimmed, never killed.
    webkit6::NetworkSession::set_memory_pressure_settings(&mut settings);
}

/// MB per web process for a machine with `ram_mb` of memory.
fn web_memory_limit_mb(ram_mb: u32) -> u32 {
    (ram_mb / 4).clamp(768, 4096)
}

fn total_ram_mb() -> u32 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()))
        .map(|kb| (kb / 1024) as u32)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::web_memory_limit_mb;

    #[test]
    fn the_web_limit_follows_the_machine() {
        assert_eq!(web_memory_limit_mb(0), 768, "unknown RAM keeps the old limit");
        assert_eq!(web_memory_limit_mb(2048), 768);
        assert_eq!(web_memory_limit_mb(15730), 3932);
        assert_eq!(web_memory_limit_mb(65536), 4096);
    }
}
