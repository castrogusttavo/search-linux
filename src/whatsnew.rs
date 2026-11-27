//! What an update changed, from the changelog that ships with the program.

pub const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// The section of the changelog for one version, without its heading.
pub fn changes_for(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("## {version}");
    let start = changelog.find(&heading)?;
    let body = &changelog[start + heading.len()..];
    let end = body.find("\n## ").unwrap_or(body.len());
    let text = body[..end].trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Plain text for a label: bold markers and code ticks dropped.
pub fn plain(markdown: &str) -> String {
    markdown.replace("**", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Changelog\n\n## 0.0.2\n\nTwo.\n\n- b\n\n## 0.0.1\n\nOne.\n";

    #[test]
    fn a_version_has_its_own_section() {
        assert_eq!(changes_for(SAMPLE, "0.0.2").as_deref(), Some("Two.\n\n- b"));
        assert_eq!(changes_for(SAMPLE, "0.0.1").as_deref(), Some("One."));
        assert_eq!(changes_for(SAMPLE, "9.9.9"), None);
    }

    #[test]
    fn markdown_is_plain_in_a_label() {
        assert_eq!(plain("**Added** `Ctrl+L`"), "Added Ctrl+L");
    }

    #[test]
    fn the_shipped_changelog_knows_this_version() {
        assert!(changes_for(CHANGELOG, env!("CARGO_PKG_VERSION")).is_some(), "no changelog entry for this version");
    }
}
