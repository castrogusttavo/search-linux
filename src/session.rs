//! What comes back at launch: the open tabs, in order, and which was in front.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub current: usize,
}

impl Session {
    /// Tabs that hold nothing (a blank one) aren't kept; `current` is moved
    /// to follow the one that was in front.
    pub fn from_tabs(tabs: &[(String, String, bool)], current: Option<usize>) -> Session {
        let mut kept = Vec::new();
        let mut front = 0;
        for (i, (url, title, pinned)) in tabs.iter().enumerate() {
            if url.is_empty() {
                continue;
            }
            if Some(i) == current {
                front = kept.len();
            }
            kept.push(SavedTab { url: url.clone(), title: title.clone(), pinned: *pinned });
        }
        Session { tabs: kept, current: front }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(url: &str) -> (String, String, bool) {
        (url.to_owned(), format!("title of {url}"), false)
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
    fn round_trips_through_json() {
        let s = Session::from_tabs(&[t("a"), t("b")], Some(1));
        let back: Session = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn pins_are_kept_and_an_old_file_without_them_still_loads() {
        let s = Session::from_tabs(&[("a".into(), "A".into(), true)], Some(0));
        assert!(s.tabs[0].pinned);
        let old: Session = serde_json::from_str(r#"{"tabs":[{"url":"a","title":"A"}],"current":0}"#).unwrap();
        assert!(!old.tabs[0].pinned);
    }

    #[test]
    fn an_old_or_empty_file_is_an_empty_session() {
        let s: Session = serde_json::from_str("{}").unwrap_or_default();
        assert!(s.tabs.is_empty());
    }
}
