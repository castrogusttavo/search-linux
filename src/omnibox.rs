//! Turns what the user typed in the single field into a URL to load.
//!
//! An address goes there; anything else is a search. Nothing here touches the
//! network and nothing is sent anywhere until the caller loads the result.

use url::Url;

#[cfg(test)]
const SEARCH_URL: &str = "https://duckduckgo.com/?q=";

/// Resolve the text typed into the field. `None` for empty input.
#[cfg(test)]
pub fn resolve(input: &str) -> Option<String> {
    resolve_with(input, SEARCH_URL)
}

/// The same, with the search address to use for what isn't an address.
pub fn resolve_with(input: &str, search_base: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }

    if has_explicit_scheme(text) {
        if let Ok(url) = Url::parse(text) {
            return Some(url.to_string());
        }
    }

    if !text.contains(char::is_whitespace) && looks_like_host(text) {
        let scheme = if is_local(text) { "http" } else { "https" };
        if let Ok(url) = Url::parse(&format!("{scheme}://{text}")) {
            return Some(url.to_string());
        }
    }

    Some(search_in(search_base, text))
}

pub fn search_in(base: &str, query: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    format!("{base}{encoded}")
}

/// Short name for a tab before its page has given a title.
pub fn label_for(url: &str) -> String {
    match Url::parse(url) {
        Ok(u) => u
            .host_str()
            .map(|h| h.strip_prefix("www.").unwrap_or(h).to_owned())
            .unwrap_or_else(|| url.to_owned()),
        Err(_) => url.to_owned(),
    }
}

/// The letter a tab's mark shows until its page has an icon.
pub fn initial_for(url: &str) -> String {
    label_for(url)
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

fn has_explicit_scheme(text: &str) -> bool {
    ["http://", "https://", "file://", "about:", "data:", "view-source:"]
        .iter()
        .any(|s| text.starts_with(s))
}

fn host_of(text: &str) -> &str {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    let authority = &text[..end];
    // Drop a trailing :port, keep IPv6 brackets intact.
    match authority.rfind(':') {
        Some(i) if !authority.ends_with(']') && authority[i + 1..].chars().all(|c| c.is_ascii_digit()) => {
            &authority[..i]
        }
        _ => authority,
    }
}

fn is_local(text: &str) -> bool {
    let host = host_of(text);
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<std::net::Ipv4Addr>().is_ok()
        || host.starts_with('[')
}

fn looks_like_host(text: &str) -> bool {
    let host = host_of(text);
    if host.is_empty() {
        return false;
    }
    is_local(text) || (host.contains('.') && !host.starts_with('.') && !host.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_none() {
        assert_eq!(resolve("   "), None);
    }

    #[test]
    fn full_url_is_kept() {
        assert_eq!(resolve("https://example.com/a?b=1").unwrap(), "https://example.com/a?b=1");
    }

    #[test]
    fn bare_domain_gets_https() {
        assert_eq!(resolve("example.com").unwrap(), "https://example.com/");
        assert_eq!(resolve("example.com/path").unwrap(), "https://example.com/path");
    }

    #[test]
    fn localhost_and_ip_get_http() {
        assert_eq!(resolve("localhost:3000").unwrap(), "http://localhost:3000/");
        assert_eq!(resolve("192.168.0.1/admin").unwrap(), "http://192.168.0.1/admin");
    }

    #[test]
    fn words_become_a_search() {
        assert_eq!(resolve("rust gtk4").unwrap(), "https://duckduckgo.com/?q=rust+gtk4");
    }

    #[test]
    fn the_search_goes_where_it_is_told() {
        assert_eq!(
            resolve_with("rust gtk4", "https://www.google.com/search?q=").unwrap(),
            "https://www.google.com/search?q=rust+gtk4"
        );
        // An address is an address whatever the engine.
        assert_eq!(resolve_with("example.com", "https://www.google.com/search?q=").unwrap(), "https://example.com/");
    }

    #[test]
    fn single_word_is_a_search() {
        assert_eq!(resolve("rust").unwrap(), "https://duckduckgo.com/?q=rust");
    }

    #[test]
    fn domain_with_spaces_is_a_search() {
        assert!(resolve("example.com tutorial").unwrap().starts_with("https://duckduckgo.com/"));
    }

    #[test]
    fn label_drops_www() {
        assert_eq!(label_for("https://www.example.com/x"), "example.com");
    }
}
