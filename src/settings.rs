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
    /// A LibreTranslate-compatible server for translating pages. Empty until
    /// one is chosen: until then nothing is ever sent anywhere.
    pub translate_url: String,
    /// The language to translate into; empty means the desktop's.
    pub translate_to: String,
    /// The server the person agreed to send page text to.
    pub translate_consent: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::System,
            layout: Layout::Sidebar,
            wall: Wall::default(),
            sleep: SleepPace::Normal,
            shield: true,
            shield_paused: Vec::new(),
            awake: Vec::new(),
            autofill: true,
            translate_url: String::new(),
            translate_to: String::new(),
            translate_consent: String::new(),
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
    fn the_layout_defaults_to_the_sidebar_and_flips() {
        assert_eq!(Settings::default().layout, Layout::Sidebar);
        assert_eq!(Layout::Sidebar.other(), Layout::Top);
        assert_eq!(Layout::Top.other(), Layout::Sidebar);
        let old: Settings = serde_json::from_str(r#"{"look":"dark"}"#).unwrap();
        assert_eq!(old.layout, Layout::Sidebar);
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
            wall: Wall::default(),
            sleep: SleepPace::Sooner,
            shield: false,
            shield_paused: vec!["a.com".into()],
            awake: vec!["b.com".into()],
            autofill: false,
            translate_url: "http://localhost:5000".into(),
            translate_to: "pt".into(),
            translate_consent: String::new(),
        };
        let back: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }
}
