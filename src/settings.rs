//! The few choices a person makes, kept as one small JSON file: how the frame
//! looks, how soon unused tabs sleep, whether the ad blocker is on. Read once
//! at launch and written when changed.

use std::cell::RefCell;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::store;
use crate::wall::Wall;

/// Light, dark, or whatever the system is doing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Light,
    Dark,
    #[default]
    System,
}

/// Where an address bar search goes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
    Brave,
    Startpage,
    Ecosia,
}

impl Engine {
    pub const ALL: [Engine; 6] =
        [Engine::DuckDuckGo, Engine::Google, Engine::Bing, Engine::Brave, Engine::Startpage, Engine::Ecosia];

    pub fn name(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Google => "Google",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave Search",
            Engine::Startpage => "Startpage",
            Engine::Ecosia => "Ecosia",
        }
    }

    /// The address a search is appended to.
    pub fn url(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Google => "https://www.google.com/search?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
            Engine::Startpage => "https://www.startpage.com/do/search?q=",
            Engine::Ecosia => "https://www.ecosia.org/search?q=",
        }
    }
}

/// Where the tabs are: down the left, or across the top.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Sidebar,
    Top,
}

impl Layout {
    pub fn other(self) -> Layout {
        match self {
            Layout::Sidebar => Layout::Top,
            Layout::Top => Layout::Sidebar,
        }
    }
}

/// How soon tabs sleep: what someone decides is how much a waking tab bothers
/// them, not how many minutes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SleepPace {
    Later,
    #[default]
    Normal,
    Sooner,
}

impl SleepPace {
    pub fn wait(self) -> Duration {
        Duration::from_secs(match self {
            SleepPace::Later => 2 * 60 * 60,
            SleepPace::Normal => 30 * 60,
            SleepPace::Sooner => 10 * 60,
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    pub layout: Layout,
    pub engine: Engine,
    /// The column of tabs is folded away: it comes out when the pointer reaches
    /// the left edge, and goes back when it leaves.
    pub folded: bool,
    /// Behind the blank tab.
    pub wall: Wall,
    pub sleep: SleepPace,
    /// On unless somebody said otherwise.
    pub shield: bool,
    /// Sites the ad blocker is off for: the ones it broke.
    pub shield_paused: Vec<String>,
    /// Sites whose tabs never sleep.
    pub awake: Vec<String>,
    /// Fill a login by itself when the vault is open and the site has one
    /// account saved. With several, they are offered, never guessed.
    pub autofill: bool,
    /// Sign-ins that would end when the browser closes are kept, since the tabs
    /// that come back are expected to be signed in.
    pub keep_sign_ins: bool,
    /// A LibreTranslate-compatible server for translating pages. Empty until
    /// one is chosen: until then nothing is ever sent anywhere.
    pub translate_url: String,
    /// The language to translate into; empty means the desktop's.
    pub translate_to: String,
    /// The server the person agreed to send page text to.
    pub translate_consent: String,
    /// A horizontal two-finger swipe over a page goes back or forward.
    pub swipe_navigation: bool,
    /// Pages are shown dark even when they have no dark style of their own
    /// (by inverting them, leaving pictures and video as they are).
    pub force_dark: bool,
    /// Sites that keep their own colours while `force_dark` is on.
    pub dark_exempt: Vec<String>,
    /// Look for a newer version now and then, and say so when there is one.
    pub check_updates: bool,
    /// The welcome has been seen (or skipped).
    pub onboarded: bool,
    /// The version last run, to say what is new after an update.
    pub last_version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::System,
            layout: Layout::Sidebar,
            engine: Engine::DuckDuckGo,
            folded: false,
            wall: Wall::default(),
            sleep: SleepPace::Normal,
            shield: true,
            shield_paused: Vec::new(),
            awake: Vec::new(),
            autofill: true,
            keep_sign_ins: true,
            translate_url: String::new(),
            translate_to: String::new(),
            translate_consent: String::new(),
            swipe_navigation: true,
            force_dark: false,
            dark_exempt: Vec::new(),
            check_updates: true,
            onboarded: false,
            last_version: String::new(),
        }
    }
}

/// Adds `site` to a list, or takes it off if it is there. Returns whether it
/// is on the list afterwards.
pub fn toggle(list: &mut Vec<String>, site: &str) -> bool {
    match list.iter().position(|s| s == site) {
        Some(i) => {
            list.remove(i);
            false
        }
        None => {
            list.push(site.to_owned());
            true
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Settings> = RefCell::new(store::load("settings"));
}

pub fn get() -> Settings {
    CURRENT.with(|s| s.borrow().clone())
}

pub fn update(change: impl FnOnce(&mut Settings)) {
    CURRENT.with(|s| {
        let mut s = s.borrow_mut();
        change(&mut s);
        store::save("settings", &*s);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_originals() {
        let s = Settings::default();
        assert_eq!(s.look, Look::System);
        assert_eq!(s.sleep, SleepPace::Normal);
        assert!(s.shield);
        assert!(s.swipe_navigation, "swiping navigates unless turned off");
        assert!(!s.force_dark && s.dark_exempt.is_empty(), "pages keep their colours unless asked");
    }

    #[test]
    fn an_old_file_without_the_new_choices_still_loads() {
        let s: Settings = serde_json::from_str(r#"{"shield":false}"#).unwrap();
        assert!(s.swipe_navigation && !s.force_dark);
    }

    #[test]
    fn paces_are_ten_thirty_and_a_hundred_twenty_minutes() {
        assert_eq!(SleepPace::Sooner.wait().as_secs(), 600);
        assert_eq!(SleepPace::Normal.wait().as_secs(), 1800);
        assert_eq!(SleepPace::Later.wait().as_secs(), 7200);
    }

    #[test]
    fn a_partial_or_unknown_file_fills_in_the_defaults() {
        let s: Settings = serde_json::from_str(r#"{"look":"dark"}"#).unwrap();
        assert_eq!(s.look, Look::Dark);
        assert!(s.shield);
        // A value from a newer version is not a crash: the caller falls back.
        let bad: Result<Settings, _> = serde_json::from_str(r#"{"look":"sepia"}"#);
        assert!(bad.is_err());
        assert_eq!(bad.unwrap_or_default(), Settings::default());
    }

    #[test]
    fn toggling_a_site_adds_and_removes_it() {
        let mut list = Vec::new();
        assert!(toggle(&mut list, "a.com"));
        assert!(toggle(&mut list, "b.com"));
        assert!(!toggle(&mut list, "a.com"));
        assert_eq!(list, ["b.com"]);
    }

    #[test]
    fn every_engine_has_a_name_and_a_search_address() {
        for e in Engine::ALL {
            assert!(!e.name().is_empty());
            assert!(e.url().starts_with("https://") && e.url().ends_with("q="), "{}", e.name());
        }
        assert_eq!(Settings::default().engine, Engine::DuckDuckGo);
    }

    #[test]
    fn a_new_install_is_not_onboarded_and_an_old_file_is_read_as_new() {
        assert!(!Settings::default().onboarded);
        assert!(Settings::default().last_version.is_empty());
    }

    #[test]
    fn the_layout_defaults_to_the_sidebar_and_flips() {
        assert_eq!(Settings::default().layout, Layout::Sidebar);
        assert_eq!(Layout::Sidebar.other(), Layout::Top);
        assert_eq!(Layout::Top.other(), Layout::Sidebar);
        let old: Settings = serde_json::from_str(r#"{"look":"dark"}"#).unwrap();
        assert_eq!(old.layout, Layout::Sidebar);
    }

    #[test]
    fn sign_ins_are_kept_unless_turned_off() {
        assert!(Settings::default().keep_sign_ins);
        let old: Settings = serde_json::from_str(r#"{"shield":true}"#).unwrap();
        assert!(old.keep_sign_ins, "a file from before the setting gets the default");
    }

    #[test]
    fn autofill_is_on_unless_turned_off() {
        assert!(Settings::default().autofill);
        let old: Settings = serde_json::from_str(r#"{"shield":true}"#).unwrap();
        assert!(old.autofill, "a file from before the setting gets the default");
    }

    #[test]
    fn an_old_file_without_the_lists_still_loads() {
        let s: Settings = serde_json::from_str(r#"{"shield":false}"#).unwrap();
        assert!(!s.shield && s.shield_paused.is_empty() && s.awake.is_empty());
    }

    #[test]
    fn round_trips() {
        let s = Settings {
            look: Look::Light,
            layout: Layout::Top,
            engine: Engine::Brave,
            folded: true,
            wall: Wall::default(),
            sleep: SleepPace::Sooner,
            shield: false,
            shield_paused: vec!["a.com".into()],
            awake: vec!["b.com".into()],
            autofill: false,
            keep_sign_ins: false,
            translate_url: "http://localhost:5000".into(),
            translate_to: "pt".into(),
            translate_consent: String::new(),
            onboarded: true,
            swipe_navigation: false,
            force_dark: true,
            dark_exempt: vec!["c.com".into()],
            check_updates: false,
            last_version: "0.0.5".into(),
        };
        let back: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }
}
