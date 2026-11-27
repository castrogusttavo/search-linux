//! Page translation, through a LibreTranslate-compatible server **you** choose.
//!
//! A browser can't translate a page without text leaving the page for
//! somewhere. This one doesn't pick that somewhere: until an address is set in
//! Settings nothing is sent, and what is sent is only the page's own text, to
//! that address, when translating is asked for.

use serde_json::{json, Value};

/// A server address worth trying: a web address, nothing else.
pub fn server_ok(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("http://") || u.starts_with("https://")) && u.len() < 300 && !u.contains(char::is_whitespace)
}

/// The language to translate into, from a locale like `pt_BR.UTF-8`.
pub fn language_of(locale: &str) -> String {
    let lang: String = locale.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase();
    if lang.len() == 2 || lang.len() == 3 { lang } else { "en".to_owned() }
}

/// The page's text, in groups that fit one request each.
pub fn batches(texts: &[String], max_chars: usize) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut size = 0;
    for (i, t) in texts.iter().enumerate() {
        let n = t.chars().count();
        if out.is_empty() || size + n > max_chars {
            out.push(Vec::new());
            size = 0;
        }
        out.last_mut().expect("a group was just made").push(i);
        size += n;
    }
    out
}

pub fn request(texts: &[&str], target: &str) -> Value {
    json!({ "q": texts, "source": "auto", "target": target, "format": "text" })
}

/// The translations, one per text sent, or nothing if the answer is not that.
pub fn answer(body: &Value, expected: usize) -> Option<Vec<String>> {
    let list = body.get("translatedText")?.as_array()?;
    if list.len() != expected {
        return None;
    }
    list.iter().map(|v| v.as_str().map(str::to_owned)).collect()
}

/// Translates `texts` through the server at `base`, in groups. Blocking: run it
/// off the interface's thread.
pub fn translate(base: &str, texts: &[String], target: &str) -> Result<Vec<String>, String> {
    let endpoint = format!("{}/translate", base.trim().trim_end_matches('/'));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(40)))
        .build()
        .into();
    let mut done = vec![String::new(); texts.len()];
    for group in batches(texts, 4000) {
        let sent: Vec<&str> = group.iter().map(|&i| texts[i].as_str()).collect();
        let mut response = agent
            .post(&endpoint)
            .send_json(request(&sent, target))
            .map_err(|e| format!("the translation server said: {e}"))?;
        let body: Value = response.body_mut().read_json().map_err(|_| "its answer was not readable".to_owned())?;
        let got = answer(&body, group.len()).ok_or_else(|| "its answer did not match what was sent".to_owned())?;
        for (&i, t) in group.iter().zip(got) {
            done[i] = t;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_servers() {
        assert!(server_ok("https://translate.example.org"));
        assert!(server_ok("http://localhost:5000"));
        assert!(!server_ok(""));
        assert!(!server_ok("file:///etc/passwd"));
        assert!(!server_ok("javascript:alert(1)"));
        assert!(!server_ok("https://a b.example"));
    }

    #[test]
    fn the_language_comes_from_the_locale() {
        assert_eq!(language_of("pt_BR.UTF-8"), "pt");
        assert_eq!(language_of("en_US"), "en");
        assert_eq!(language_of("C"), "en");
        assert_eq!(language_of(""), "en");
    }

    #[test]
    fn text_is_grouped_to_fit_a_request() {
        let texts: Vec<String> = ["aaaa", "bbbb", "cccc", "dd"].iter().map(|s| s.to_string()).collect();
        assert_eq!(batches(&texts, 8), vec![vec![0, 1], vec![2, 3]]);
        assert_eq!(batches(&texts, 100), vec![vec![0, 1, 2, 3]]);
        // One text bigger than a group still goes, alone.
        assert_eq!(batches(&["x".repeat(50)], 10), vec![vec![0]]);
        assert!(batches(&[], 10).is_empty());
    }

    #[test]
    fn the_request_names_text_and_target() {
        let r = request(&["Hello", "World"], "pt");
        assert_eq!(r["q"], json!(["Hello", "World"]));
        assert_eq!(r["target"], "pt");
        assert_eq!(r["source"], "auto");
    }

    #[test]
    fn an_answer_must_match_what_was_sent() {
        let ok = json!({"translatedText": ["Olá", "Mundo"]});
        assert_eq!(answer(&ok, 2), Some(vec!["Olá".to_owned(), "Mundo".to_owned()]));
        assert_eq!(answer(&ok, 3), None, "a different count is not an answer");
        assert_eq!(answer(&json!({"translatedText": "Olá"}), 1), None);
        assert_eq!(answer(&json!({"error": "no"}), 1), None);
        assert_eq!(answer(&json!({"translatedText": [1, 2]}), 2), None);
    }
}
