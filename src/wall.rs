//! The wall behind the blank tab: nothing, a colour, a gradient, or a picture
//! of your own, drawn once as the page's background and costing nothing while
//! you browse. Off until you choose one.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    None,
    Color,
    Gradient,
    Picture,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Wall {
    pub kind: Kind,
    /// Which swatch, for `Color`.
    pub color: usize,
    /// Which gradient, for `Gradient`.
    pub gradient: usize,
    /// The picture's path, for `Picture`.
    pub picture: String,
}

impl Default for Wall {
    fn default() -> Self {
        Wall { kind: Kind::None, color: 0, gradient: 0, picture: String::new() }
    }
}

/// A colour for a light window and one for a dark.
pub struct Swatch {
    pub name: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
}

pub const COLORS: &[Swatch] = &[
    Swatch { name: "Paper", light: "#f4f1ea", dark: "#242220" },
    Swatch { name: "Rose", light: "#f7e3e3", dark: "#3a2527" },
    Swatch { name: "Peach", light: "#f9e6d7", dark: "#3a2c20" },
    Swatch { name: "Butter", light: "#f6efcf", dark: "#38341c" },
    Swatch { name: "Sage", light: "#e1efe1", dark: "#202e22" },
    Swatch { name: "Sky", light: "#dfeaf8", dark: "#1f2b3b" },
    Swatch { name: "Lilac", light: "#e9e2f5", dark: "#2c2539" },
    Swatch { name: "Stone", light: "#e6e6e6", dark: "#2a2a2a" },
];

/// Two stops and an angle, for a light window and for a dark.
pub struct Gradient {
    pub name: &'static str,
    pub light: (&'static str, &'static str),
    pub dark: (&'static str, &'static str),
}

pub const GRADIENTS: &[Gradient] = &[
    Gradient { name: "Dawn", light: ("#ffe5d6", "#ffd3ea"), dark: ("#3a2a2a", "#3a2540") },
    Gradient { name: "Mist", light: ("#e4eefc", "#efe6fb"), dark: ("#1f2a3b", "#2b2440") },
    Gradient { name: "Meadow", light: ("#e3f6e8", "#dff0fb"), dark: ("#1f3326", "#1f3040") },
    Gradient { name: "Dusk", light: ("#e8dff3", "#f6dfe0"), dark: ("#2b2540", "#4a2f4e") },
    Gradient { name: "Sand", light: ("#f7efdc", "#f3e0d0"), dark: ("#3a3322", "#3a2c24") },
    Gradient { name: "Deep", light: ("#d9e4ee", "#cfd8ea"), dark: ("#16202c", "#1d1f3a") },
];

/// A path made safe to put inside CSS `url("…")`.
fn css_path(path: &str) -> Option<String> {
    if path.is_empty() || path.contains(['"', '\\', '\n', '\r', '\0']) || !path.starts_with('/') {
        return None;
    }
    Some(format!("file://{}", path.replace(' ', "%20")))
}

/// The CSS for the blank page's background, or nothing for no wall.
pub fn css(wall: &Wall, dark: bool) -> String {
    match wall.kind {
        Kind::None => String::new(),
        Kind::Color => {
            let s = &COLORS[wall.color.min(COLORS.len() - 1)];
            format!(".wall {{ background-color: {}; }}", if dark { s.dark } else { s.light })
        }
        Kind::Gradient => {
            let g = &GRADIENTS[wall.gradient.min(GRADIENTS.len() - 1)];
            let (a, b) = if dark { g.dark } else { g.light };
            format!(".wall {{ background-image: linear-gradient(160deg, {a}, {b}); }}")
        }
        Kind::Picture => match css_path(&wall.picture) {
            Some(url) => format!(
                ".wall {{ background-image: url(\"{url}\"); background-size: cover; background-position: center; }}"
            ),
            None => String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_wall_is_no_css() {
        assert_eq!(css(&Wall::default(), false), "");
    }

    #[test]
    fn a_colour_has_a_light_and_a_dark() {
        let w = Wall { kind: Kind::Color, color: 5, ..Wall::default() };
        assert!(css(&w, false).contains("#dfeaf8"));
        assert!(css(&w, true).contains("#1f2b3b"));
    }

    #[test]
    fn a_gradient_goes_from_one_stop_to_the_other() {
        let w = Wall { kind: Kind::Gradient, gradient: 0, ..Wall::default() };
        let light = css(&w, false);
        assert!(light.contains("linear-gradient") && light.contains("#ffe5d6") && light.contains("#ffd3ea"));
        assert!(css(&w, true).contains("#3a2a2a"));
    }

    #[test]
    fn choices_past_the_end_are_clamped_not_a_crash() {
        let w = Wall { kind: Kind::Color, color: 999, ..Wall::default() };
        assert!(css(&w, false).contains(COLORS[COLORS.len() - 1].light));
        let g = Wall { kind: Kind::Gradient, gradient: 999, ..Wall::default() };
        assert!(css(&g, false).contains(GRADIENTS[GRADIENTS.len() - 1].light.0));
    }

    #[test]
    fn a_picture_path_cannot_break_out_of_its_url() {
        for bad in ["relative/path.png", "/a\"b.png", "/a\\b.png", "/a\nb.png", ""] {
            let w = Wall { kind: Kind::Picture, picture: bad.to_owned(), ..Wall::default() };
            assert_eq!(css(&w, false), "", "accepted {bad:?}");
        }
        let ok = Wall { kind: Kind::Picture, picture: "/home/a b/pic.png".into(), ..Wall::default() };
        let css = css(&ok, false);
        assert!(css.contains("file:///home/a%20b/pic.png") && css.contains("cover"));
    }

    #[test]
    fn an_old_file_loads_with_no_wall() {
        let w: Wall = serde_json::from_str("{}").unwrap();
        assert_eq!(w, Wall::default());
    }
}
