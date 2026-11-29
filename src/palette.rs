//! Colours and metrics lifted from the original's `Design.swift`.
//!
//! Every colour is a light/dark pair. The CSS is generated for the current
//! scheme and reloaded when the system changes, so nothing else in the code
//! knows which mode it is in.

/// Metrics, in logical pixels (the original's `Metrics`).
pub mod metrics {
    pub const SIDE: i32 = 232;
    pub const SIDE_MIN: i32 = 176;
    pub const FIELD_WIDTH: i32 = 560;
}

/// A neutral grey for a light window and one for a dark.
fn grey(light: f32, dark: f32, dim: bool) -> String {
    let v = (if dim { dark } else { light } * 255.0).round() as u8;
    format!("rgb({v},{v},{v})")
}

/// Black in a light window, white in a dark one, at a strength.
fn shade(light: f32, dark: f32, dim: bool) -> String {
    if dim {
        format!("rgba(255,255,255,{dark})")
    } else {
        format!("rgba(0,0,0,{light})")
    }
}

/// The eight washes behind a space's column.
const TINTS: [(u8, u8, u8); 8] = [
    (255, 80, 70),
    (255, 150, 50),
    (240, 200, 40),
    (60, 190, 100),
    (40, 190, 190),
    (70, 130, 255),
    (150, 100, 240),
    (245, 100, 170),
];

pub fn css(dim: bool) -> String {
    let wall = crate::wall::css(&crate::settings::get().wall, dim);
    let ground = grey(1.0, 0.11, dim);
    let ink = grey(0.09, 0.93, dim);
    let hairline = grey(0.91, 0.20, dim);
    let resting = grey(0.80, 0.30, dim);
    // Greys.white: the column's rows, pins and buttons on the plain ground.
    let wash = shade(0.063, 0.073, dim);
    let hover = shade(0.035, 0.045, dim);
    let muted = shade(0.45, 0.5281, dim);
    let faint = shade(0.17, 0.236, dim);
    let ink_soft = shade(0.35, 0.35, dim);
    let tile = shade(0.0347, 0.0402, dim);
    let card = if dim { "rgba(255,255,255,0.15)".to_owned() } else { ground.clone() };
    let pin_live = shade(0.10, 0.112, dim);
    let glow = if dim { "rgba(0,0,0,0.35)" } else { "rgba(0,0,0,0.06)" };
    let glow_list = if dim { "rgba(0,0,0,0.35)" } else { "rgba(0,0,0,0.07)" };

    // One explicit rule per wash: GTK's CSS has no attribute selectors.
    let mut washes = String::new();
    // The column's wash: the ground with a little of the colour in it, mixed here
    // (GTK before 4.16, on Ubuntu 24.04 for one, can't read `color-mix()`).
    let base: f32 = if dim { 28.0 } else { 255.0 };
    let wash_of = |c: u8| (base * 0.91 + c as f32 * 0.09).round() as u8;
    for (n, (r, g, b)) in TINTS.iter().enumerate() {
        let n = n + 1;
        let (mr, mg, mb) = (wash_of(*r), wash_of(*g), wash_of(*b));
        washes.push_str(&format!(
            ".space-dot.wash-{n} {{ background-color: rgb({r},{g},{b}); }}\n\
             .column.wash-{n} {{ background-color: rgb({mr},{mg},{mb}); }}\n"
        ));
    }

    // The swatches in Themes: one rule for each colour and gradient, in the
    // scheme that is showing.
    for (i, c) in crate::wall::COLORS.iter().enumerate() {
        washes.push_str(&format!(".sw-{i} {{ background-color: {}; }}\n", if dim { c.dark } else { c.light }));
    }
    for (i, g) in crate::wall::GRADIENTS.iter().enumerate() {
        let (a, b) = if dim { g.dark } else { g.light };
        washes.push_str(&format!(".gr-{i} {{ background-image: linear-gradient(160deg, {a}, {b}); }}\n"));
    }

    format!(
        r#"
* {{
  font-family: "Inter", "SF Pro Text", system-ui, sans-serif;
}}

window, window.background {{
  background-color: {ground};
  color: {ink};
}}

/* ---- the column ---------------------------------------------------- */

.column {{
  background-color: {ground};
  padding: 0 10px;
}}

paned > separator {{
  min-width: 1px;
  background-color: {hairline};
  background-image: none;
  border: none;
  box-shadow: none;
  outline: none;
}}

.lights {{
  margin-left: 9px; /* column padding 10 + 9 = the original's 19 */
  margin-top: 20px;
  margin-bottom: 20px;
}}
.light {{
  min-width: 12px;
  min-height: 12px;
  padding: 0;
  margin-right: 8px;
  border-radius: 9999px;
  border: 1px solid rgba(0,0,0,0.14);
  box-shadow: none;
  background-image: none;
  transition: background-color 180ms ease;
}}
.light.close {{ background-color: #ff5f57; }}
.light.minimize {{ background-color: #febc2e; }}
.light.zoom {{ background-color: #28c840; }}
/* A window nobody is using has grey lights, until the pointer is on them. */
window:backdrop .light {{ background-color: {resting}; }}
window:backdrop .lights:hover .light.close {{ background-color: #ff5f57; }}
window:backdrop .lights:hover .light.minimize {{ background-color: #febc2e; }}
window:backdrop .lights:hover .light.zoom {{ background-color: #28c840; }}
/* What each does, shown when the pointer is over the three. */
.light-glyph {{
  font-size: 9px;
  font-weight: 800;
  color: rgba(0,0,0,0.55);
  opacity: 0;
  transition: opacity 140ms ease;
}}
.lights:hover .light-glyph {{ opacity: 1; }}

list.tabs, list.tabs > row {{
  background: none;
}}

.tab-row {{
  transition: background-color 150ms ease, color 150ms ease;
  min-height: 28px;
  padding: 0 7px 0 11px;
  margin-bottom: 2px;
  border-radius: 9px;
  border: none;
  box-shadow: none;
  background: none;
  color: {muted};
  font-size: 12.5px;
}}
.tab-row:hover {{ background-color: {hover}; }}
.tab-row:selected {{ background-color: {wash}; color: {ink}; }}

.mark {{
  min-width: 15px;
  min-height: 15px;
}}
.mark-letter {{
  min-width: 15px;
  min-height: 15px;
  border-radius: 4px;
  background-color: {wash};
  color: {muted};
  font-size: 9px;
  font-weight: 500;
}}
.mark image {{ border-radius: 3px; }}

.tab-close {{
  transition: opacity 150ms ease, background-color 150ms ease;
  opacity: 0;
  min-width: 15px;
  min-height: 15px;
  padding: 0;
  border-radius: 5px;
  background: none;
  box-shadow: none;
  border: none;
  color: {muted};
}}
.tab-row:hover .tab-close {{ opacity: 1; }}
.tab-close:hover {{ background-color: {wash}; }}

.new-tab {{ color: {faint}; }}
.new-tab:hover {{ color: {muted}; }}

/* ---- the field ------------------------------------------------------ */

.field {{
  background-color: {ground};
  border: 1px solid {hairline};
  border-radius: 14px;
  padding: 14px 22px;
  box-shadow: 0 8px 24px {glow};
}}
.field.refused {{ border-color: rgba(255,59,48,0.35); }}
entry.field-entry,
entry.field-entry:focus-within {{
  min-height: 22px;
  padding: 0;
  background: none;
  border: none;
  outline: none;
  box-shadow: none;
  color: {ink};
  font-size: 13px;
}}
entry.field-entry > text {{ min-height: 22px; }}

/* ---- split view ------------------------------------------------------- */

.pair > separator {{ min-width: 1px; background-color: {hairline}; background-image: none; }}
.pane-live {{ outline: 1px solid {ink_soft}; outline-offset: -1px; }}

/* ---- the welcome ---------------------------------------------------------- */

.welcome {{ background-color: {ground}; padding: 40px 24px 28px 24px; }}
.welcome-title {{ font-size: 30px; font-weight: 600; color: {ink}; }}
.welcome-lead {{ font-size: 15px; color: {muted}; }}
.welcome-point {{ font-size: 14px; color: {ink}; }}
.welcome-note {{ font-size: 13px; color: {muted}; }}
.welcome-choice {{
  border: 1px solid {hairline};
  border-radius: 12px;
  padding: 12px 14px;
  font-size: 13px;
  color: {ink};
}}
.welcome-way {{
  transition: background-color 150ms ease, color 150ms ease;
  min-width: 150px;
  min-height: 64px;
  border-radius: 12px;
  border: 1px solid {hairline};
  box-shadow: none;
  background-image: none;
  background: none;
  color: {muted};
  font-size: 14px;
}}
.welcome-way:checked {{ background-color: {wash}; color: {ink}; border-color: {muted}; }}
.welcome-foot {{ padding-top: 18px; }}
.welcome-dot {{ min-width: 6px; min-height: 6px; border-radius: 9999px; background-color: {faint}; }}
.welcome-dot.on {{ background-color: {ink}; }}
.welcome-primary {{
  min-height: 34px;
  padding: 0 18px;
  border-radius: 17px;
  border: none;
  box-shadow: none;
  background-image: none;
  background-color: {ink};
  color: {ground};
  font-weight: 500;
}}
.welcome-quiet {{
  min-height: 34px;
  padding: 0 12px;
  border: none;
  box-shadow: none;
  background: none;
  color: {muted};
}}

/* ---- settings ----------------------------------------------------------- */

.settings-left {{ background-color: {ground}; padding-bottom: 12px; }}
list.settings-rail, list.settings-rail > row {{ background: none; }}
.settings-rail-row {{
  transition: background-color 150ms ease, color 150ms ease;
  min-height: 30px;
  border-radius: 9px;
  margin: 1px 10px;
  padding: 0 10px;
  color: {muted};
  font-size: 13px;
}}
.settings-rail-row:hover {{ background-color: {hover}; }}
.settings-rail-row:selected {{ background-color: {wash}; color: {ink}; }}
.settings-page {{ padding: 22px 28px 28px 28px; }}
.settings-heading {{ font-size: 20px; font-weight: 600; color: {ink}; margin-bottom: 4px; }}
.settings-group {{ border: 1px solid {hairline}; border-radius: 12px; }}
.settings-row {{ padding: 12px 14px; }}
.settings-title {{ font-size: 13px; color: {ink}; }}
.settings-sub, .settings-note {{ font-size: 12px; color: {muted}; }}
.settings-prose {{ font-size: 13px; color: {ink}; }}
.settings-key {{
  font-size: 11px;
  font-weight: 500;
  color: {muted};
  border: 1px solid {hairline};
  border-radius: 5px;
  padding: 1px 7px;
}}
.segmented {{ border: 1px solid {hairline}; border-radius: 9px; padding: 2px; }}
.seg {{
  transition: background-color 150ms ease, color 150ms ease;
  min-height: 24px;
  padding: 0 12px;
  border-radius: 7px;
  border: none;
  box-shadow: none;
  background-image: none;
  background: none;
  color: {muted};
  font-size: 12px;
}}
.seg:hover {{ background-color: {hover}; }}
.seg:checked {{ background-color: {wash}; color: {ink}; }}
.settings-button {{
  transition: background-color 150ms ease, color 150ms ease;
  min-height: 26px;
  padding: 0 12px;
  border-radius: 8px;
  border: 1px solid {hairline};
  box-shadow: none;
  background-image: none;
  background: none;
  color: {ink};
  font-size: 12px;
}}
.settings-button:hover {{ background-color: {hover}; }}
.swatch {{
  min-width: 40px;
  min-height: 40px;
  padding: 0;
  border-radius: 10px;
  border: 1px solid {hairline};
  box-shadow: none;
}}

/* ---- a pair in the column, and dragging a tab to make one ------------------ */

.tab-row.paired, .tab-pill.paired {{ padding: 0 2px; background: none; }}
.tab-row.paired:hover, .tab-row.paired:selected,
.tab-pill.paired:hover, .tab-pill.paired.live {{ background: none; }}
/* One line, two tabs: a segmented control, the page with the keyboard its card. */
.pair-row {{
  background-color: {wash};
  border-radius: 10px;
  padding: 2px;
}}
.pair-row .pane-body {{
  padding: 0 8px;
  border-radius: 8px;
  min-height: 24px;
  color: {muted};
  transition: background-color 160ms ease, box-shadow 160ms ease, color 160ms ease;
}}
.pair-row .pane-body:hover {{ background-color: {hover}; }}
.pair-row .pane-body.focus {{
  background-color: {card};
  color: {ink};
  box-shadow: 0 1px 3px rgba(0,0,0,0.14);
}}
.drop-zone {{ margin: 12px; border-radius: 16px; border: 2px dashed transparent; }}
.drop-zone:drop(active) {{
  background-color: rgba(70,130,255,0.13);
  border-color: rgba(70,130,255,0.6);
}}

/* ---- the folded column, out over the page ------------------------------- */

.column.floating {{
  border: 1px solid {hairline};
  border-radius: 14px;
  box-shadow: 0 10px 34px {glow};
}}

/* ---- tabs across the top ------------------------------------------------ */

.topbar {{
  background-color: {ground};
  border-bottom: 1px solid {hairline};
  min-height: 40px;
  padding: 0 8px 0 10px;
}}
.topbar .lights {{ margin: 14px 6px 14px 0; }}
.topbar .pins {{ margin: 0 4px 0 6px; }}
.topbar .gear {{
  transition: background-color 150ms ease, color 150ms ease; margin: 0 2px; }}
.topbar .space-bar {{ margin: 0 4px 0 0; }}
.strip {{ padding: 5px 0; }}
.tab-pill {{
  transition: background-color 150ms ease, color 150ms ease;
  min-height: 28px;
  padding: 0 7px 0 11px;
  border-radius: 9px;
  border: none;
  box-shadow: none;
  background-image: none;
  background: none;
  color: {muted};
  font-size: 12.5px;
}}
.tab-pill:hover {{ background-color: {hover}; }}
.tab-pill.live {{ background-color: {wash}; color: {ink}; }}
.tab-pill:hover .tab-close, .tab-pill.live .tab-close {{ opacity: 1; }}
.top-plus {{
  transition: background-color 150ms ease, color 150ms ease;
  min-width: 26px;
  min-height: 26px;
  padding: 0;
  margin-left: 4px;
  border-radius: 8px;
  border: none;
  box-shadow: none;
  background: none;
  color: {faint};
}}
.top-plus:hover {{ color: {muted}; background-color: {hover}; }}

/* ---- spaces ----------------------------------------------------------- */

.space-bar {{ margin: 4px 6px 10px 0; }}
.space-dot {{
  min-width: 12px;
  min-height: 12px;
  padding: 0;
  border-radius: 9999px;
  border: none;
  box-shadow: none;
  background-image: none;
  background-color: {faint};
}}
.space-dot.current {{ box-shadow: 0 0 0 2px {ground}, 0 0 0 3px {muted}; }}
.space-add {{
  transition: background-color 150ms ease, color 150ms ease;
  min-width: 18px;
  min-height: 18px;
  padding: 0;
  border: none;
  box-shadow: none;
  background: none;
  color: {faint};
}}
.space-add:hover {{ color: {muted}; }}
{washes}

{wall}

/* ---- pins and the gear ---------------------------------------------- */

.pins {{ margin: 0 0 8px 0; }}
.pin {{
  transition: background-color 150ms ease, color 150ms ease;
  min-width: 30px;
  min-height: 30px;
  padding: 0;
  border-radius: 9px;
  border: none;
  box-shadow: none;
  background-image: none;
  background-color: {tile};
  color: {muted};
  font-size: 12px;
  font-weight: 500;
}}
.pin:hover {{ background-color: {hover}; }}
.pin.live {{ background-color: {pin_live}; color: {ink}; }}
.gear {{
  min-width: 26px;
  min-height: 26px;
  padding: 0;
  margin: 4px 0 10px 6px;
  border-radius: 8px;
  border: none;
  box-shadow: none;
  background: none;
  color: {faint};
}}
.gear:hover {{ color: {muted}; background-color: {hover}; }}

/* ---- find in page ------------------------------------------------- */

.find {{
  background-color: {ground};
  border: 1px solid {hairline};
  border-radius: 12px;
  padding: 5px 6px 5px 14px;
  box-shadow: 0 6px 20px {glow_list};
}}
.find-button {{
  transition: background-color 150ms ease, color 150ms ease;
  min-width: 24px;
  min-height: 24px;
  padding: 0;
  border-radius: 7px;
  border: none;
  background: none;
  box-shadow: none;
  color: {muted};
}}
.find-button:hover {{ background-color: {hover}; }}

/* ---- offers under the field, and the panels -------------------------- */

.offers, .panel {{
  background-color: {ground};
  border: 1px solid {hairline};
  border-radius: 14px;
  padding: 6px;
  box-shadow: 0 6px 20px {glow_list};
}}
.panel {{ padding: 0; box-shadow: 0 8px 24px {glow}; }}
.panel-head {{ padding: 14px 22px; border-bottom: 1px solid {hairline}; }}
.panel scrolledwindow {{ padding: 6px; }}
list.items, list.items > row {{ background: none; }}
row.item {{
  transition: background-color 150ms ease, color 150ms ease;
  border-radius: 9px;
  padding: 7px 12px;
  min-height: 20px;
}}
row.item:hover {{ background-color: {hover}; }}
row.item:selected {{ background-color: {wash}; }}
.item-title {{ font-size: 13px; color: {ink}; }}
.item-detail {{ font-size: 12px; color: {muted}; }}
entry.field-entry > text > placeholder {{ color: {faint}; }}
"#
    )
}

use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static PROVIDER: RefCell<Option<Rc<gtk::CssProvider>>> = const { RefCell::new(None) };
}

/// The frame's colours follow the system, and change with it.
pub fn install() {
    let provider = Rc::new(gtk::CssProvider::new());
    PROVIDER.with(|p| *p.borrow_mut() = Some(provider.clone()));
    let manager = adw::StyleManager::default();
    // Light, dark, or the system's own (dev: `SEARCH_LOOK=light|dark`).
    match std::env::var("SEARCH_LOOK").as_deref() {
        Ok("light") => manager.set_color_scheme(adw::ColorScheme::ForceLight),
        Ok("dark") => manager.set_color_scheme(adw::ColorScheme::ForceDark),
        _ => crate::browser::apply_look(crate::settings::get().look),
    }
    reload();
    manager.connect_dark_notify(|_| reload());

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &*provider, gtk::STYLE_PROVIDER_PRIORITY_USER);
    }
}

/// The style again from the current settings: after a wall or a look changes.
pub fn reload() {
    PROVIDER.with(|p| {
        if let Some(provider) = p.borrow().as_ref() {
            provider.load_from_string(&css(adw::StyleManager::default().is_dark()));
        }
    });
}

/// The colour behind a page until it has painted its own: the window's ground, so
/// a page that is still loading in a dark window doesn't flash white.
pub fn page_ground(dark: bool) -> gtk::gdk::RGBA {
    // The same ground the CSS uses: white, or a grey of 0.11.
    let v = if dark { 0.11 } else { 1.0 };
    gtk::gdk::RGBA::new(v, v, v, 1.0)
}
