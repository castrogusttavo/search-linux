//! What comes back at launch: the open tabs, in order, and which was in front.

use serde::{Deserialize, Serialize};

use crate::space::Space;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    /// The space it belongs to; 0 in an older file, which means the first.
    #[serde(default)]
    pub space: u64,
    /// The other tab of its split pair: a position in `Session::tabs`.
    #[serde(default)]
    pub partner: Option<usize>,
    /// In a pair, whether this is the page on the left.
    #[serde(default)]
    pub left: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub current: usize,
    #[serde(default)]
    pub spaces: Vec<Space>,
    /// The space in front.
    #[serde(default)]
    pub space: u64,
}

/// What `from_tabs` needs to know of an open tab.
pub struct TabState {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub space: u64,
    /// The other tab of its split pair, as a position in the same list.
    pub partner: Option<usize>,
    pub left: bool,
}

impl Session {
    /// Tabs that hold nothing (a blank one) aren't kept; `current` and the
    /// partners are moved to follow the tabs they pointed at.
    pub fn from_tabs(tabs: &[TabState], current: Option<usize>) -> Session {
        let mut at: Vec<Option<usize>> = Vec::with_capacity(tabs.len());
        let mut kept = 0;
        for t in tabs {
            at.push(if t.url.is_empty() { None } else { kept += 1; Some(kept - 1) });
        }
        let front = current.and_then(|c| at.get(c).copied().flatten()).unwrap_or(0);
        let saved = tabs
            .iter()
            .filter(|t| !t.url.is_empty())
            .map(|t| SavedTab {
                url: t.url.clone(),
                title: t.title.clone(),
                pinned: t.pinned,
                space: t.space,
                partner: t.partner.and_then(|p| at.get(p).copied().flatten()),
                left: t.left,
            })
            .collect();
        Session { tabs: saved, current: front, spaces: Vec::new(), space: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(url: &str) -> TabState {
        TabState { url: url.to_owned(), title: format!("title of {url}"), pinned: false, space: 1, partner: None, left: false }
    }

    #[test]
    fn blank_tabs_are_dropped_and_current_follows() {
        let s = Session::from_tabs(&[t("a"), t(""), t("b"), t("c")], Some(3));
        assert_eq!(s.tabs.len(), 3);
        assert_eq!(s.current, 2);
        assert_eq!(s.tabs[2].url, "c");
    }

    #[test]
    fn a_blank_current_falls_back_to_the_first() {
        let s = Session::from_tabs(&[t("a"), t("")], Some(1));
        assert_eq!(s.current, 0);
    }

    #[test]
    fn partners_follow_their_tabs_past_dropped_ones() {
        let mut tabs = vec![t("a"), t(""), t("b"), t("c")];
        tabs[2].partner = Some(3);
        tabs[3].partner = Some(2);
        let s = Session::from_tabs(&tabs, None);
        assert_eq!(s.tabs[1].partner, Some(2));
        assert_eq!(s.tabs[2].partner, Some(1));
    }

    #[test]
    fn which_page_is_on_the_left_is_kept() {
        let mut tabs = vec![t("a"), t("b")];
        tabs[0].partner = Some(1);
        tabs[1].partner = Some(0);
        tabs[1].left = true;
        let s = Session::from_tabs(&tabs, None);
        assert!(!s.tabs[0].left && s.tabs[1].left);
        let back: Session = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(back.tabs[1].left);
    }

    #[test]
    fn a_partner_that_was_dropped_is_no_partner() {
        let mut tabs = vec![t("a"), t("")];
        tabs[0].partner = Some(1);
        assert_eq!(Session::from_tabs(&tabs, None).tabs[0].partner, None);
    }

    #[test]
    fn round_trips_through_json() {
        let s = Session::from_tabs(&[t("a"), t("b")], Some(1));
        let back: Session = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn pins_are_kept_and_an_old_file_without_them_still_loads() {
        let mut one = t("a");
        one.pinned = true;
        let s = Session::from_tabs(&[one], Some(0));
        assert!(s.tabs[0].pinned);
        let old: Session = serde_json::from_str(r#"{"tabs":[{"url":"a","title":"A"}],"current":0}"#).unwrap();
        assert!(!old.tabs[0].pinned);
        assert_eq!(old.tabs[0].space, 0, "an old file has no spaces: the first one");
        assert_eq!(old.tabs[0].partner, None);
        assert!(!old.tabs[0].left);
        assert!(old.spaces.is_empty());
    }

    #[test]
    fn an_old_or_empty_file_is_an_empty_session() {
        let s: Session = serde_json::from_str("{}").unwrap_or_default();
        assert!(s.tabs.is_empty());
    }
}
