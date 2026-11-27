//! Hiding things for good, per site: a cookie banner, a newsletter overlay, a
//! rail of "related" nonsense. A list of selectors for each site, kept as
//! JSON and applied as a stylesheet before the page has drawn a frame.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Curtain {
    sites: BTreeMap<String, Vec<String>>,
}

/// The site a page belongs to: its host, without a leading `www.`.
pub fn site_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?; // userinfo
    let host = host.split(':').next()?; // port
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// The address patterns a site's rules apply to: the site and its subdomains.
pub fn patterns(site: &str) -> [String; 2] {
    [format!("*://{site}/*"), format!("*://*.{site}/*")]
}

/// A selector the picker sends back is text from a page: never trust it to
/// close its own braces. Anything that could end the rule is refused.
pub fn acceptable(selector: &str) -> bool {
    let s = selector.trim();
    !s.is_empty()
        && s.len() <= 500
        && !s.contains(['{', '}', ';', '@', '\n', '\r'])
        && escapes_are_css_ident_escapes(s)
}

/// `CSS.escape` writes `\` before characters like `:` or `.` in an id; that is
/// the one backslash a selector may carry, and it never escapes a brace.
fn escapes_are_css_ident_escapes(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(n) if !matches!(n, '{' | '}' | ';' | '\n' | '\r') => {}
                _ => return false,
            }
        }
    }
    true
}

impl Curtain {
    pub fn add(&mut self, site: &str, selector: &str) -> bool {
        if !acceptable(selector) {
            return false;
        }
        let list = self.sites.entry(site.to_owned()).or_default();
        if list.iter().any(|s| s == selector) {
            return false;
        }
        list.push(selector.trim().to_owned());
        true
    }

    pub fn remove(&mut self, site: &str, selector: &str) {
        if let Some(list) = self.sites.get_mut(site) {
            list.retain(|s| s != selector);
            if list.is_empty() {
                self.sites.remove(site);
            }
        }
    }

    pub fn selectors(&self, site: &str) -> &[String] {
        self.sites.get(site).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn sites(&self) -> impl Iterator<Item = &String> {
        self.sites.keys()
    }

    /// The stylesheet for a site: every selector, gone.
    pub fn css(&self, site: &str) -> Option<String> {
        let list = self.sites.get(site).filter(|l| !l.is_empty())?;
        Some(format!("{} {{ display: none !important; }}", list.join(",\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_is_the_host_without_www_port_or_userinfo() {
        assert_eq!(site_of("https://www.Example.com/a?b#c").as_deref(), Some("example.com"));
        assert_eq!(site_of("http://localhost:8765/x").as_deref(), Some("localhost"));
        assert_eq!(site_of("https://user:pw@a.org:8080/").as_deref(), Some("a.org"));
        assert_eq!(site_of("about:blank"), None);
    }

    #[test]
    fn rules_are_added_once_and_removed() {
        let mut c = Curtain::default();
        assert!(c.add("a.com", "#banner"));
        assert!(!c.add("a.com", "#banner"));
        assert_eq!(c.selectors("a.com"), ["#banner"]);
        c.remove("a.com", "#banner");
        assert!(c.selectors("a.com").is_empty());
        assert!(c.css("a.com").is_none());
        assert_eq!(c.sites().count(), 0);
    }

    #[test]
    fn css_hides_every_selector() {
        let mut c = Curtain::default();
        c.add("a.com", "#one");
        c.add("a.com", "div.two > p:nth-of-type(2)");
        let css = c.css("a.com").unwrap();
        assert!(css.starts_with("#one,\ndiv.two"));
        assert!(css.ends_with("{ display: none !important; }"));
    }

    #[test]
    fn a_selector_cannot_break_out_of_its_rule() {
        let mut c = Curtain::default();
        for bad in ["a { background: url(x) }", "a; b", "} body {", "@import 'x'", "", "  ", "a\nb"] {
            assert!(!c.add("a.com", bad), "accepted {bad:?}");
        }
        assert!(c.selectors("a.com").is_empty());
        assert!(!c.add("a.com", &"x".repeat(501)));
    }

    #[test]
    fn css_escape_output_is_accepted_but_not_a_brace_escape() {
        let mut c = Curtain::default();
        assert!(c.add("a.com", "#a\\:b > .c\\.d"));
        assert!(!c.add("a.com", "#a\\{b"));
    }

    #[test]
    fn patterns_cover_subdomains() {
        assert_eq!(patterns("a.com"), ["*://a.com/*".to_owned(), "*://*.a.com/*".to_owned()]);
    }
}
