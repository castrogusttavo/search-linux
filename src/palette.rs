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
    let pin_live = shade(0.10, 0.112, dim);
    let glow = if dim { "rgba(0,0,0,0.35)" } else { "rgba(0,0,0,0.06)" };
    let glow_list = if dim { "rgba(0,0,0,0.35)" } else { "rgba(0,0,0,0.07)" };

    // One explicit rule per wash: GTK's CSS has no attribute selectors.
    let mut washes = String::new();
    for (n, (r, g, b)) in TINTS.iter().enumerate() {
        let n = n + 1;
        washes.push_str(&format!(
            ".space-dot.wash-{n} {{ background-color: rgb({r},{g},{b}); }}\n\
             .column.wash-{n} {{ background-color: color-mix(in srgb, {ground} 91%, rgb({r},{g},{b})); }}\n"
        ));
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
  border-radius: 6px;
  border: none;
  box-shadow: none;
  background-image: none;
}}
.light.close {{ background-color: #ff5f57; }}
.light.minimize {{ background-color: #febc2e; }}
.light.zoom {{ background-color: #28c840; }}
window:backdrop .light {{ background-color: {resting}; }}

list.tabs, list.tabs > row {{
  background: none;
}}

.tab-row {{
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

/* ---- spaces ----------------------------------------------------------- */

.space-bar {{ margin: 4px 6px 10px 0; }}
.space-dot {{
  min-width: 12px;
  min-height: 12px;
  padding: 0;
  border-radius: 6px;
  border: none;
  box-shadow: none;
  background-image: none;
  background-color: {faint};
}}
.space-dot.current {{ box-shadow: 0 0 0 2px {ground}, 0 0 0 3px {muted}; }}
.space-add {{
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

/* ---- pins and the gear ---------------------------------------------- */

.pins {{ margin: 0 0 8px 0; }}
.pin {{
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
