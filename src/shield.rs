//! The ad blocker. No settings, no counter, no shield icon going green: it is
//! prepared at launch and then it is simply true that the page is lighter.
//!
//! A content filter is enforced inside WebKit's networking, before a request
//! is made and before a stylesheet is applied, so it costs nothing at run time
//! the way a JavaScript blocker does. The rules are the original's, in the
//! same JSON format WebKit's content blockers take.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use serde_json::{json, Value};
use webkit6::prelude::*;
use webkit6::{
    UserContentFilter, UserContentFilterStore, UserContentInjectedFrames, UserContentManager, UserScript,
    UserScriptInjectionTime,
};

/// Third parties whose only job is to watch or to sell. First-party requests
/// are untouched: a site's own scripts are the site.
const UNWANTED: &[&str] = &[
    "doubleclick.net", "googlesyndication.com", "googleadservices.com",
    "googletagservices.com", "google-analytics.com", "googletagmanager.com",
    "adservice.google.com", "amazon-adsystem.com", "adnxs.com", "adsrvr.org",
    "criteo.com", "criteo.net", "taboola.com", "outbrain.com",
    "rubiconproject.com", "pubmatic.com", "openx.net", "casalemedia.com",
    "smartadserver.com", "sharethrough.com", "indexww.com", "bidswitch.net",
    "33across.com", "teads.tv", "moatads.com", "adroll.com",
    "scorecardresearch.com", "quantserve.com", "chartbeat.com",
    "hotjar.com", "mouseflow.com", "fullstory.com", "clarity.ms",
    "mixpanel.com", "amplitude.com", "segment.com", "segment.io",
    "branch.io", "appsflyer.com", "adjust.com", "analytics.tiktok.com",
    "connect.facebook.net", "ads-twitter.com", "analytics.twitter.com",
    // Playwire's ad stack and the scripts that come with it to bring ads back
    // past a blocker, or to see one: whole-domain blocks in EasyList.
    "intergient.com", "btloader.com", "ad-delivery.net", "mentorsticks.com",
    "dns-finder.com", "confiant-integrations.net", "cloudflareinsights.com",
];

/// The few slots that are reliably an advertisement and nothing else. Kept
/// deliberately short: a generous cosmetic list is how a blocker starts
/// eating the page it was meant to clean. The second half are the boxes a
/// site keeps open for the ad while it loads, which would stay as a banner's
/// height of nothing.
const SLOTS: &[&str] = &[
    ".adsbygoogle", "ins.adsbygoogle", "[id^=\"google_ads_\"]",
    "[id^=\"div-gpt-ad\"]", "[id^=\"taboola-\"]", "#taboola-below-article",
    "iframe[src*=\"doubleclick.net\"]", "iframe[src*=\"googlesyndication\"]",
    "iframe[src*=\"amazon-adsystem\"]",
    ".ad-slot", ".ad-slot-container", ".top-banner-ad-container",
    ".ad-leaderboard", ".ad-billboard", ".ad-giga", ".ad-mpu", ".ad-mrec",
    ".ad-unit", ".adunit", ".adslot", ".dfp-ad", ".gpt-ad", ".w_ad",
];

/// Slots with names too plain, or too much a site's own, to hide everywhere,
/// hidden only on the sites EasyList's own site rules hide them on.
const SLOTS_BY_SITE: &[(&[&str], &str)] = &[
    (&["*as.com", "*elpais.com"], ".ad"),
    (&["*theguardian.com"], ".top-fronts-banner-ad-container"),
    (&["*independent.co.uk", "*the-independent.com"], "#billboard-wrapper"),
    (&["*cnn.com"], ".ad-slot-header__wrapper"),
    (&["*albumoftheyear.org"], ".headerAd, .homePageAdSquare"),
];

/// Reddit's own promoted posts: custom elements the page puts straight in its
/// light DOM, so a plain hiding rule reaches them. Only reddit.com.
const REDDIT: &[&str] = &[
    "shreddit-ad-post", "shreddit-comments-page-ad", "shreddit-sidebar-ad",
    "shreddit-dynamic-ad-link", "comment-tree-ad", ".promotedlink",
];

// ---- YouTube -----------------------------------------------------------
//
// YouTube doesn't fetch its ads from someone else's server: it announces them
// in the player's own data and plays them from the same servers as the video.
// A rule list can't stop that, so on YouTube's own hosts a small script takes
// the ad schedule out of that data before the player reads it, and a second
// one, out of the page's reach, mutes and speeds up an ad that plays anyway.
// Ported from the original (YouTubeAds.swift).

const YT_HOSTS: &[&str] = &[
    "youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com",
    "youtube-nocookie.com", "www.youtube-nocookie.com",
];

/// Where YouTube's player reports ads and fetches them, never the video.
const YT_PATHS: &[&str] = &[
    "/api/stats/ads", "/pagead/", "/ptracking", "/get_midroll_info",
    "/youtubei/v1/player/ad_break", "/pcs/activeview",
];

/// The requests the page script answers itself, so YouTube's blocker test sees
/// no failure: Google's ad id and the ad reports.
const YT_STAND_IN: &str = r#"/^https?:\/\/(?:googleads\.g\.doubleclick\.net\/pagead\/id|(?:[^\/]+\.)?youtube\.com(?:\/api\/stats\/ads|\/pagead\/|\/ptracking|\/api\/stats\/qoe\?.*adformat=))/"#;

const YT_PAGE_JS: &str = include_str!("js/youtube_page.js");
const YT_SKIPPER_JS: &str = include_str!("js/youtube_skipper.js");
/// The world the skipper runs in: the page can't see it.
const YT_WORLD: &str = "search-youtube";

/// The hosts the scripts work on. Tests can add a local stand-in
/// (`SEARCH_TEST_YT_HOSTS=localhost`), so a fixture page can be checked
/// without YouTube.
fn yt_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = YT_HOSTS.iter().map(|h| (*h).to_owned()).collect();
    if let Ok(extra) = std::env::var("SEARCH_TEST_YT_HOSTS") {
        hosts.extend(extra.split(',').map(str::to_owned));
    }
    hosts
}

fn yt_filter(path: &str) -> String {
    format!("^https?://([^/]+\\.)?youtube\\.com{}", path.replace('.', "\\."))
}

fn youtube_rules() -> Vec<Value> {
    let mut rules: Vec<Value> = YT_PATHS
        .iter()
        .map(|p| json!({ "trigger": { "url-filter": yt_filter(p) }, "action": { "type": "block" } }))
        .collect();
    // The player's quality reports for an ad, never the video's own.
    rules.push(json!({
        "trigger": { "url-filter": "^https?://([^/]+\\.)?youtube\\.com/api/stats/qoe\\?.*adformat=" },
        "action": { "type": "block" },
    }));
    // Google's own ad paths and the video ads SDK, only from YouTube's pages:
    // other sites' players may need the SDK to play at all.
    let youtube = ["*youtube.com", "*youtube-nocookie.com"];
    for filter in ["^https?://([^/]+\\.)?google\\.com/pagead/", "^https?://imasdk\\.googleapis\\.com/"] {
        rules.push(json!({
            "trigger": { "url-filter": filter, "if-domain": youtube },
            "action": { "type": "block" },
        }));
    }
    // YouTube's own blocker test, a one-line script that sets google_ad_status:
    // let through on YouTube's pages only.
    rules.push(json!({
        "trigger": { "url-filter": "^https?://static\\.doubleclick\\.net/instream/ad_status\\.js", "if-domain": youtube },
        "action": { "type": "ignore-previous-rules" },
    }));
    rules
}

/// The two scripts for a page's content manager.
pub fn youtube_scripts() -> Vec<UserScript> {
    let hosts = serde_json::to_string(&yt_hosts()).unwrap_or_else(|_| "[]".to_owned());
    let page = YT_PAGE_JS.replace("__HOSTS__", &hosts).replace("__STAND_IN__", YT_STAND_IN);
    let skipper = YT_SKIPPER_JS.replace("__HOSTS__", &hosts);
    let allow = ["*://*.youtube.com/*", "*://youtube.com/*", "*://*.youtube-nocookie.com/*"];
    // A test stand-in host has to be let in too.
    let extra: Vec<String> = yt_hosts().iter().skip(YT_HOSTS.len()).map(|h| format!("*://{h}/*")).collect();
    let mut allow: Vec<&str> = allow.to_vec();
    allow.extend(extra.iter().map(String::as_str));
    vec![
        UserScript::new(&page, UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &allow, &[]),
        UserScript::for_world(
            &skipper,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            YT_WORLD,
            &allow,
            &[],
        ),
    ]
}

/// Matches a host and its subdomains, with the port or slash that ends a
/// canonical URL's host.
fn network_filter(domain: &str) -> String {
    format!("^https?://([^/]+\\.)?{}[:/]", domain.replace('.', "\\."))
}

fn rules() -> Value {
    let mut rules: Vec<Value> = UNWANTED
        .iter()
        .map(|d| {
            json!({
                "trigger": { "url-filter": network_filter(d), "load-type": ["third-party"] },
                "action": { "type": "block" },
            })
        })
        .collect();
    rules.extend(youtube_rules());
    rules.push(json!({
        "trigger": { "url-filter": ".*" },
        "action": { "type": "css-display-none", "selector": SLOTS.join(", ") },
    }));
    for (sites, selector) in SLOTS_BY_SITE {
        rules.push(json!({
            "trigger": { "url-filter": ".*", "if-domain": sites },
            "action": { "type": "css-display-none", "selector": selector },
        }));
    }
    rules.push(json!({
        "trigger": { "url-filter": ".*", "if-domain": ["*reddit.com"] },
        "action": { "type": "css-display-none", "selector": REDDIT.join(", ") },
    }));
    Value::Array(rules)
}

/// FNV-1a: the compiled list is named for its rules, so changing them gives a
/// new name and a fresh compile, and unchanged rules are found already built.
fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

pub struct Shield {
    store: UserContentFilterStore,
    filter: RefCell<Option<UserContentFilter>>,
    preparing: Cell<bool>,
    settled: Cell<bool>,
    waiting: RefCell<Vec<glib::WeakRef<UserContentManager>>>,
    held: RefCell<Vec<Box<dyn FnOnce()>>>,
    /// Set the one time compiling the list didn't work: the one thing worth
    /// telling a person about, rather than failing the quiet way a missing ad
    /// is quiet.
    pub trouble: RefCell<Option<String>>,
    /// YouTube's scripts, made once and shared by every page, so exactly
    /// these can be taken out again without touching anyone else's.
    scripts: Vec<UserScript>,
}

thread_local! {
    static SHIELD: Rc<Shield> = Rc::new(Shield::new());
}

pub fn shared() -> Rc<Shield> {
    SHIELD.with(Rc::clone)
}

impl Shield {
    fn new() -> Self {
        let dir = glib::user_data_dir().join("search").join("shield");
        let _ = std::fs::create_dir_all(&dir);
        Shield {
            store: UserContentFilterStore::new(&dir.to_string_lossy()),
            filter: RefCell::new(None),
            preparing: Cell::new(false),
            settled: Cell::new(false),
            waiting: RefCell::new(Vec::new()),
            held: RefCell::new(Vec::new()),
            trouble: RefCell::new(None),
            scripts: youtube_scripts(),
        }
    }

    /// Prepared in the background at launch: looked up already built, or
    /// compiled once and kept.
    pub fn compile(self: &Rc<Self>) {
        if self.filter.borrow().is_some() || self.preparing.get() {
            return;
        }
        let Ok(bytes) = serde_json::to_vec(&rules()) else {
            *self.trouble.borrow_mut() = Some("Couldn't build the block list".into());
            return;
        };
        let id = format!("search-shield-{:016x}", fingerprint(&bytes));
        self.preparing.set(true);

        let this = self.clone();
        let store = self.store.clone();
        let save_id = id.clone();
        self.store.load(&id, gtk::gio::Cancellable::NONE, move |found| match found {
            Ok(filter) => this.ready(filter),
            Err(_) => {
                let again = this.clone();
                store.save(
                    &save_id,
                    &glib::Bytes::from_owned(bytes),
                    gtk::gio::Cancellable::NONE,
                    move |compiled| match compiled {
                        Ok(filter) => again.ready(filter),
                        Err(e) => {
                            again.preparing.set(false);
                            *again.trouble.borrow_mut() = Some(e.to_string());
                            eprintln!("shield: {e}");
                            again.release();
                        }
                    },
                );
            }
        });
    }

    fn ready(&self, filter: UserContentFilter) {
        self.preparing.set(false);
        // Tabs that opened while this was still preparing get it now.
        for weak in self.waiting.take() {
            if let Some(manager) = weak.upgrade() {
                manager.add_filter(&filter);
            }
        }
        *self.filter.borrow_mut() = Some(filter);
        self.release();
    }

    /// Every page's content manager asks for it; whoever asks before it is
    /// ready is remembered. Honours the setting: with the blocker off, nothing.
    pub fn protect(&self, manager: &UserContentManager) {
        if !crate::settings::get().shield {
            return;
        }
        self.attach(manager);
    }

    /// The list and the scripts onto a page's content manager.
    fn attach(&self, manager: &UserContentManager) {
        for script in &self.scripts {
            manager.add_script(script);
        }
        match &*self.filter.borrow() {
            Some(filter) => manager.add_filter(filter),
            None => self.waiting.borrow_mut().push(manager.downgrade()),
        }
    }

    /// Takes exactly what `attach` put there: not the page's other scripts
    /// (the password vault's, for one).
    pub fn detach(&self, manager: &UserContentManager) {
        for script in &self.scripts {
            manager.remove_script(script);
        }
        if let Some(filter) = &*self.filter.borrow() {
            manager.remove_filter(filter);
        }
    }

    /// Switched on or off for pages that are already open.
    pub fn apply(&self, managers: &[UserContentManager], on: bool) {
        for manager in managers {
            self.detach(manager);
            if on {
                self.attach(manager);
            }
        }
    }

    /// Runs `load` now, or, while the list is being prepared, once it is
    /// ready, compiling failed, or a second has passed: a page that starts
    /// before the list makes its first requests without it. Once per launch;
    /// after that nothing waits.
    pub fn when_ready(self: &Rc<Self>, load: impl FnOnce() + 'static) {
        if self.settled.get() || !self.preparing.get() {
            return load();
        }
        if self.held.borrow().is_empty() {
            let this = self.clone();
            glib::timeout_add_local_once(Duration::from_secs(1), move || this.release());
        }
        self.held.borrow_mut().push(Box::new(load));
    }

    fn release(&self) {
        self.settled.set(true);
        for load in self.held.take() {
            load();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_filter_escapes_dots_and_matches_subdomains() {
        let re = regex::Regex::new(&network_filter("doubleclick.net")).unwrap();
        assert!(re.is_match("https://doubleclick.net/x"));
        assert!(re.is_match("https://ad.g.doubleclick.net:443/x"));
        assert!(!re.is_match("https://notdoubleclick.net/x"));
        assert!(!re.is_match("https://doubleclickXnet/x"));
    }

    #[test]
    fn every_network_pattern_compiles() {
        for d in UNWANTED {
            regex::Regex::new(&network_filter(d)).unwrap_or_else(|e| panic!("{d}: {e}"));
        }
    }

    #[test]
    fn rules_have_trigger_and_action_and_the_expected_count() {
        let rules = rules();
        let rules = rules.as_array().unwrap();
        assert_eq!(rules.len(), UNWANTED.len() + youtube_rules().len() + 1 + SLOTS_BY_SITE.len() + 1);
        for r in rules {
            assert!(r["trigger"]["url-filter"].is_string());
            assert!(r["action"]["type"].is_string());
        }
    }

    #[test]
    fn youtube_patterns_compile_and_stay_on_youtube() {
        for p in YT_PATHS {
            regex::Regex::new(&yt_filter(p)).unwrap();
        }
        let re = regex::Regex::new(&yt_filter("/api/stats/ads")).unwrap();
        assert!(re.is_match("https://www.youtube.com/api/stats/ads?x=1"));
        assert!(!re.is_match("https://notyoutube.com/api/stats/ads"));
        assert!(!re.is_match("https://example.com/youtube.com/api/stats/ads"));
    }

    #[test]
    fn youtube_scripts_have_their_placeholders_and_no_stray_ones() {
        assert!(YT_PAGE_JS.contains("__HOSTS__") && YT_PAGE_JS.contains("__STAND_IN__"));
        assert!(YT_SKIPPER_JS.contains("__HOSTS__"));
        let page = YT_PAGE_JS.replace("__HOSTS__", "[]").replace("__STAND_IN__", YT_STAND_IN);
        assert!(!page.contains("__"), "an unfilled placeholder is left");
    }

    #[test]
    fn fingerprint_is_stable_and_sensitive() {
        assert_eq!(fingerprint(b"abc"), fingerprint(b"abc"));
        assert_ne!(fingerprint(b"abc"), fingerprint(b"abd"));
    }
}
