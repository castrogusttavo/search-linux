//! Pages kept on purpose. One small JSON file, readable by the user.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added: u64,
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Bookmarks {
    pub items: Vec<Bookmark>,
}

fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

impl Bookmarks {
    pub fn contains(&self, url: &str) -> bool {
        self.items.iter().any(|b| same(&b.url, url))
    }

    /// Adds the page, or takes it off if it is already kept. Returns whether
    /// it is bookmarked afterwards.
    pub fn toggle(&mut self, url: &str, title: &str, now: u64) -> bool {
        if self.contains(url) {
            self.items.retain(|b| !same(&b.url, url));
            false
        } else {
            self.items.push(Bookmark { url: url.to_owned(), title: title.to_owned(), added: now });
            true
        }
    }

    /// Bookmarks from elsewhere: the ones not already kept are added.
    /// Returns how many were.
    pub fn merge(&mut self, marks: &[(String, String, u64)]) -> usize {
        let mut added = 0;
        for (url, title, when) in marks {
            if self.contains(url) {
                continue;
            }
            self.items.push(Bookmark { url: url.clone(), title: title.clone(), added: *when });
            added += 1;
        }
        added
    }

    /// Newest first; every word typed must be in the address or the title.
    pub fn search(&self, query: &str) -> Vec<&Bookmark> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<&Bookmark> = self
            .items
            .iter()
            .filter(|b| {
                let url = b.url.to_lowercase();
                let title = b.title.to_lowercase();
                words.iter().all(|w| url.contains(w) || title.contains(w))
            })
            .collect();
        hits.sort_by_key(|b| std::cmp::Reverse(b.added));
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_adds_then_removes() {
        let mut b = Bookmarks::default();
        assert!(b.toggle("https://a.com/", "A", 1));
        assert!(b.contains("https://a.com"));
        assert!(!b.toggle("https://a.com", "A", 2));
        assert!(b.items.is_empty());
    }

    #[test]
    fn merging_skips_what_is_kept_and_counts_the_rest() {
        let mut b = Bookmarks::default();
        b.toggle("https://a.com/", "A", 1);
        let added = b.merge(&[
            ("https://a.com".into(), "A again".into(), 5),
            ("https://b.com/".into(), "B".into(), 6),
            ("https://b.com/".into(), "B twice".into(), 7),
        ]);
        assert_eq!(added, 1);
        assert_eq!(b.items.len(), 2);
    }

    #[test]
    fn search_is_newest_first_and_every_word_must_match() {
        let mut b = Bookmarks::default();
        b.toggle("https://a.com/", "Alpha site", 1);
        b.toggle("https://b.com/", "Beta site", 2);
        let hits = b.search("site");
        assert_eq!(hits[0].url, "https://b.com/");
        assert_eq!(b.search("alpha site").len(), 1);
        assert!(b.search("gamma").is_empty());
    }
}
