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
use webkit6::{UserContentFilter, UserContentFilterStore, UserContentManager};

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
    /// ready is remembered.
    pub fn protect(&self, manager: &UserContentManager) {
        if !crate::settings::get().shield {
            return;
        }
        match &*self.filter.borrow() {
            Some(filter) => manager.add_filter(filter),
            None => self.waiting.borrow_mut().push(manager.downgrade()),
        }
    }

    /// Switched on or off for pages that are already open.
    pub fn apply(&self, managers: &[UserContentManager], on: bool) {
        for manager in managers {
            manager.remove_all_filters();
            if on {
                self.protect(manager);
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
        assert_eq!(rules.len(), UNWANTED.len() + 1 + SLOTS_BY_SITE.len() + 1);
        for r in rules {
            assert!(r["trigger"]["url-filter"].is_string());
            assert!(r["action"]["type"].is_string());
        }
    }

    #[test]
    fn fingerprint_is_stable_and_sensitive() {
        assert_eq!(fingerprint(b"abc"), fingerprint(b"abc"));
        assert_ne!(fingerprint(b"abc"), fingerprint(b"abd"));
    }
}
