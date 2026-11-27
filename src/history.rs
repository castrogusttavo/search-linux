//! Places you have been, for finishing an address and for the history panel.
//!
//! Kept as one small JSON file. Nothing here ever leaves the machine; private
//! tabs never get here at all.

use serde::{Deserialize, Serialize};

const CAP: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    /// Seconds since the epoch, of the last visit.
    pub last: u64,
    pub count: u32,
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct History {
    pub visits: Vec<Visit>,
}

/// A place worth remembering: a page, not a blank tab or an internal address.
fn remembers(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && url.len() < 2048
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

impl History {
    pub fn record(&mut self, url: &str, title: &str, now: u64) {
        if !remembers(url) {
            return;
        }
        let url = without_fragment(url);
        match self.visits.iter_mut().find(|v| v.url == url) {
            Some(v) => {
                v.count = v.count.saturating_add(1);
                v.last = now;
                if !title.is_empty() {
                    v.title = title.to_owned();
                }
            }
            None => self.visits.push(Visit {
                url: url.to_owned(),
                title: title.to_owned(),
                last: now,
                count: 1,
            }),
        }
        if self.visits.len() > CAP {
            self.visits.sort_by_key(|v| std::cmp::Reverse(v.last));
            self.visits.truncate(CAP);
        }
    }

    /// Pages from elsewhere (another browser's history): added where new,
    /// and where already known their visits are added and the later time kept.
    /// Returns how many were new.
    pub fn merge(&mut self, pages: &[(String, String, u32, u64)]) -> usize {
        let mut added = 0;
        for (url, title, visits, last) in pages {
            if !remembers(url) {
                continue;
            }
            let url = without_fragment(url);
            match self.visits.iter_mut().find(|v| v.url == url) {
                Some(v) => {
                    v.count = v.count.saturating_add(*visits);
                    v.last = v.last.max(*last);
                    if v.title.is_empty() {
                        v.title = title.clone();
                    }
                }
                None => {
                    self.visits.push(Visit { url: url.to_owned(), title: title.clone(), last: *last, count: *visits });
                    added += 1;
                }
            }
        }
        if self.visits.len() > CAP {
            self.visits.sort_by_key(|v| std::cmp::Reverse(v.last));
            self.visits.truncate(CAP);
        }
        added
    }

    pub fn clear(&mut self) {
        self.visits.clear();
    }

    /// Every word typed must be in the address or the title. Places you go
    /// often and lately come first; with nothing typed, the latest.
    pub fn search(&self, query: &str, limit: usize, now: u64) -> Vec<&Visit> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<(f64, &Visit)> = self
            .visits
            .iter()
            .filter_map(|v| {
                let url = v.url.to_lowercase();
                let title = v.title.to_lowercase();
                if !words.iter().all(|w| url.contains(w) || title.contains(w)) {
                    return None;
                }
                Some((score(v, &url, &words, now), v))
            })
            .collect();
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        hits.into_iter().take(limit).map(|(_, v)| v).collect()
    }
}

fn score(v: &Visit, url: &str, words: &[String], now: u64) -> f64 {
    let age_days = now.saturating_sub(v.last) as f64 / 86_400.0;
    let recency = 1.0 / (1.0 + age_days);
    let frequency = (v.count as f64).ln_1p();
    // An address that *starts* with what was typed is the one meant.
    let host = url.split("://").nth(1).unwrap_or(url);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let prefix = if words.first().is_some_and(|w| host.starts_with(w.as_str())) { 3.0 } else { 0.0 };
    // With nothing typed there is only recency to go on.
    if words.is_empty() { recency } else { prefix + frequency + recency }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn filled() -> History {
        let mut h = History::default();
        h.record("https://github.com/rust-lang/rust", "rust-lang/rust", 100 * DAY);
        h.record("https://github.com/rust-lang/rust", "", 101 * DAY);
        h.record("https://www.rust-lang.org/", "Rust Programming Language", 90 * DAY);
        h.record("https://example.com/", "Example Domain", 101 * DAY);
        h
    }

    #[test]
    fn repeat_visits_count_and_keep_the_title() {
        let h = filled();
        let v = h.visits.iter().find(|v| v.url.contains("github")).unwrap();
        assert_eq!(v.count, 2);
        assert_eq!(v.title, "rust-lang/rust");
        assert_eq!(v.last, 101 * DAY);
    }

    #[test]
    fn merging_adds_new_pages_and_combines_known_ones() {
        let mut h = filled();
        let before = h.visits.len();
        let added = h.merge(&[
            ("https://example.com/".into(), "Example Domain".into(), 5, 50 * DAY),
            ("https://brand-new.example/".into(), "New".into(), 2, 60 * DAY),
            ("about:blank".into(), "x".into(), 1, 1),
        ]);
        assert_eq!(added, 1);
        assert_eq!(h.visits.len(), before + 1);
        let known = h.visits.iter().find(|v| v.url == "https://example.com/").unwrap();
        assert_eq!(known.count, 6, "visits add up");
        assert_eq!(known.last, 101 * DAY, "the later visit is kept");
    }

    #[test]
    fn only_pages_are_remembered() {
        let mut h = History::default();
        for u in ["about:blank", "file:///etc/passwd", "data:text/html,hi", ""] {
            h.record(u, "x", 1);
        }
        assert!(h.visits.is_empty());
    }

    #[test]
    fn fragments_are_one_page() {
        let mut h = History::default();
        h.record("https://a.com/p#one", "A", 1);
        h.record("https://a.com/p#two", "A", 2);
        assert_eq!(h.visits.len(), 1);
        assert_eq!(h.visits[0].count, 2);
    }

    #[test]
    fn every_word_must_match_address_or_title() {
        let h = filled();
        assert_eq!(h.search("rust github", 10, 102 * DAY).len(), 1);
        assert_eq!(h.search("programming", 10, 102 * DAY)[0].url, "https://www.rust-lang.org/");
        assert!(h.search("nothing", 10, 102 * DAY).is_empty());
    }

    #[test]
    fn a_host_starting_with_the_query_wins() {
        let h = filled();
        let hits = h.search("rust", 10, 102 * DAY);
        assert_eq!(hits[0].url, "https://www.rust-lang.org/");
    }

    #[test]
    fn empty_query_is_latest_first() {
        let h = filled();
        let hits = h.search("", 10, 102 * DAY);
        assert_eq!(hits.last().unwrap().url, "https://www.rust-lang.org/");
    }

    #[test]
    fn the_oldest_go_past_the_cap() {
        let mut h = History::default();
        for i in 0..(CAP as u64 + 10) {
            h.record(&format!("https://site{i}.com/"), "t", i);
        }
        assert_eq!(h.visits.len(), CAP);
        assert!(!h.visits.iter().any(|v| v.url == "https://site0.com/"));
    }

}
