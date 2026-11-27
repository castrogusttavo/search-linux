//! What sites have been allowed to do: use the camera, the microphone, the
//! location, show notifications. Asked once, remembered per site, and listed
//! so any of it can be taken back.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Permissions {
    sites: BTreeMap<String, BTreeMap<String, bool>>,
}

impl Permissions {
    /// What was decided for this site and kind of use, if anything.
    pub fn get(&self, site: &str, kind: &str) -> Option<bool> {
        self.sites.get(site)?.get(kind).copied()
    }

    pub fn set(&mut self, site: &str, kind: &str, allow: bool) {
        self.sites.entry(site.to_owned()).or_default().insert(kind.to_owned(), allow);
    }

    /// Taken back: the site will be asked about again.
    pub fn forget(&mut self, site: &str, kind: &str) {
        if let Some(kinds) = self.sites.get_mut(site) {
            kinds.remove(kind);
            if kinds.is_empty() {
                self.sites.remove(site);
            }
        }
    }

    /// Every decision, by site then kind.
    pub fn all(&self) -> Vec<(&str, &str, bool)> {
        self.sites
            .iter()
            .flat_map(|(site, kinds)| kinds.iter().map(move |(k, allow)| (site.as_str(), k.as_str(), *allow)))
            .collect()
    }
}

/// What a page asked for, in words, from the flags a media request carries.
pub fn media_kind(audio: bool, video: bool) -> &'static str {
    match (audio, video) {
        (true, true) => "the camera and microphone",
        (false, true) => "the camera",
        (true, false) => "the microphone",
        // Neither flag: sharing the screen.
        (false, false) => "the screen",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_are_per_site_and_per_kind() {
        let mut p = Permissions::default();
        assert_eq!(p.get("meet.example", "the camera"), None);
        p.set("meet.example", "the camera", true);
        p.set("meet.example", "the microphone", false);
        assert_eq!(p.get("meet.example", "the camera"), Some(true));
        assert_eq!(p.get("meet.example", "the microphone"), Some(false));
        assert_eq!(p.get("other.example", "the camera"), None, "another site is another question");
    }

    #[test]
    fn a_decision_can_be_changed_and_taken_back() {
        let mut p = Permissions::default();
        p.set("a.com", "location", true);
        p.set("a.com", "location", false);
        assert_eq!(p.get("a.com", "location"), Some(false));
        p.forget("a.com", "location");
        assert_eq!(p.get("a.com", "location"), None);
        assert!(p.all().is_empty());
    }

    #[test]
    fn listing_is_ordered() {
        let mut p = Permissions::default();
        p.set("b.com", "location", true);
        p.set("a.com", "notifications", false);
        p.set("a.com", "location", true);
        let all: Vec<_> = p.all().into_iter().map(|(s, k, _)| format!("{s}:{k}")).collect();
        assert_eq!(all, ["a.com:location", "a.com:notifications", "b.com:location"]);
    }

    #[test]
    fn media_words() {
        assert_eq!(media_kind(true, true), "the camera and microphone");
        assert_eq!(media_kind(false, false), "the screen");
    }

    #[test]
    fn round_trips() {
        let mut p = Permissions::default();
        p.set("a.com", "location", true);
        let back: Permissions = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(back.get("a.com", "location"), Some(true));
    }
}
