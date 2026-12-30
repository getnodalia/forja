//! The fields of the Modify, New and Override pages, tab by tab. Each one edits a [`DimStyle`]
//! field by name, through [`DimStyle::apply_fields`], which refuses values out of range.

use forja_color::Color;
use forja_doc::DimStyle;
use serde_json::{Map, Value, json};

use crate::ndl_widgets::NdlUi as _;
use crate::parametric::expr_field;

/// A tab of the style editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Lines,
    Symbols,
    Text,
    Fit,
    Primary,
    Alternate,
    Tolerances,
}

impl Tab {
    pub const ALL: [Tab; 7] = [Tab::Lines, Tab::Symbols, Tab::Text, Tab::Fit, Tab::Primary, Tab::Alternate, Tab::Tolerances];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Lines => "Lines",
            Tab::Symbols => "Symbols and Arrows",
            Tab::Text => "Text",
            Tab::Fit => "Fit",
            Tab::Primary => "Primary Units",
            Tab::Alternate => "Alternate Units",
            Tab::Tolerances => "Tolerances",
        }
    }
}

/// How a field is edited.
#[derive(Clone, Copy)]
pub enum Kind {
    Section,
    /// A number; the style refuses what it can't take.
    Number,
    Bool,
    /// A whole number with named values.
    Choice(&'static [(i64, &'static str)]),
    /// Decimal places, 0 to 8.
    Precision,
    /// One bit of a bit code.
    Bit(u8),
    Text,
    Color,
    /// An arrowhead; "" means the label given.
    Arrow(&'static str),
    TextStyle,
    Linetype,
    Lineweight,
}

pub type Row = (&'static str, &'static str, Kind);

const fn section(title: &'static str) -> Row {
    ("", title, Kind::Section)
}

const ARC_SYMBOL: &[(i64, &str)] = &[(0, "Before dimension text"), (1, "Above dimension text"), (2, "None")];
const TEXT_FILL: &[(i64, &str)] = &[(0, "None"), (1, "Drawing background"), (2, "Color")];
const TEXT_ABOVE: &[(i64, &str)] = &[(0, "Centered"), (1, "Above"), (2, "Outside"), (3, "JIS"), (4, "Below")];
const TEXT_JUST: &[(i64, &str)] =
    &[(0, "Centered"), (1, "At extension line 1"), (2, "At extension line 2"), (3, "Over extension line 1"), (4, "Over extension line 2")];
const FIT: &[(i64, &str)] = &[(0, "Both text and arrows"), (1, "Arrows first"), (2, "Text first"), (3, "Best fit")];
const TEXT_MOVE: &[(i64, &str)] = &[(0, "Move the dimension line"), (1, "Add a leader"), (2, "Move freely, no leader")];
const LINEAR_UNIT: &[(i64, &str)] =
    &[(1, "Scientific"), (2, "Decimal"), (3, "Engineering"), (4, "Architectural"), (5, "Fractional"), (6, "Windows desktop")];
const ALT_UNIT: &[(i64, &str)] = &[
    (1, "Scientific"),
    (2, "Decimal"),
    (3, "Engineering"),
    (4, "Architectural stacked"),
    (5, "Fractional stacked"),
    (6, "Architectural"),
    (7, "Fractional"),
    (8, "Windows desktop"),
];
const FRACTION: &[(i64, &str)] = &[(0, "Horizontal"), (1, "Diagonal"), (2, "Not stacked")];
const ANGULAR_UNIT: &[(i64, &str)] = &[(0, "Decimal degrees"), (1, "Degrees/minutes/seconds"), (2, "Grads"), (3, "Radians")];
const TOL_JUST: &[(i64, &str)] = &[(0, "Bottom"), (1, "Middle"), (2, "Top")];

/// The arrowhead names a style can hold (AutoCAD's block names without `_`).
const ARROWS: &[(&str, &str)] = &[
    ("ClosedBlank", "Closed blank"),
    ("Closed", "Closed"),
    ("Dot", "Dot"),
    ("ArchTick", "Architectural tick"),
    ("Oblique", "Oblique"),
    ("Open", "Open"),
    ("Origin", "Origin indicator"),
    ("Origin2", "Origin indicator 2"),
    ("Open90", "Right angle"),
    ("Open30", "Open 30"),
    ("DotSmall", "Dot small"),
    ("DotBlank", "Dot blank"),
    ("Small", "Dot small blank"),
    ("BoxBlank", "Box"),
    ("BoxFilled", "Box filled"),
    ("DatumBlank", "Datum triangle"),
    ("DatumFilled", "Datum triangle filled"),
    ("Integral", "Integral"),
    ("None", "None"),
];

/// Lineweights in 1/100 mm, after ByLayer, ByBlock and Default.
const LINEWEIGHTS: [i16; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// A compared value as the editor names it: arrowheads by their names, "" by what it stands for,
/// and the two colour keywords capitalised.
pub fn display(variable: &str, value: &str) -> String {
    let name = match (variable, value) {
        ("DIMBLK" | "DIMLDRBLK", "") => "Closed filled",
        ("DIMBLK1" | "DIMBLK2", "") => "As arrowheads",
        ("DIMBLK" | "DIMBLK1" | "DIMBLK2" | "DIMLDRBLK", block) => match ARROWS.iter().find(|(name, _)| name.eq_ignore_ascii_case(block)) {
            Some((_, label)) => label,
            None => return value.to_string(),
        },
        (_, "byBlock") => "ByBlock",
        (_, "byLayer") => "ByLayer",
        _ => return value.to_string(),
    };
    crate::i18n::t(name).to_string()
}

pub fn rows(tab: Tab) -> Vec<Row> {
    use Kind::{Arrow, Bit, Bool, Choice, Color as Col, Linetype, Lineweight, Number, Precision, Text, TextStyle};
    match tab {
        Tab::Lines => vec![
            section("Dimension lines"),
            ("dimLineColor", "Color", Col),
            ("dimLinetype", "Linetype", Linetype),
            ("dimLineweight", "Lineweight", Lineweight),
            ("dimLineExtend", "Extend beyond ticks", Number),
            ("baselineSpacing", "Baseline spacing", Number),
            ("suppressDim1", "Suppress dimension line 1", Bool),
            ("suppressDim2", "Suppress dimension line 2", Bool),
            section("Extension lines"),
            ("extLineColor", "Color", Col),
            ("extLinetype1", "Linetype of line 1", Linetype),
            ("extLinetype2", "Linetype of line 2", Linetype),
            ("extLineweight", "Lineweight", Lineweight),
            ("extExtend", "Extend beyond dimension lines", Number),
            ("extOffset", "Offset from origin", Number),
            ("suppressExt1", "Suppress extension line 1", Bool),
            ("suppressExt2", "Suppress extension line 2", Bool),
            ("fixedExt", "Fixed length extension lines", Bool),
            ("fixedExtLength", "Length", Number),
        ],
        Tab::Symbols => vec![
            section("Arrowheads"),
            ("arrowBlock", "Arrowheads", Arrow("Closed filled")),
            ("arrowBlock1", "First", Arrow("As arrowheads")),
            ("arrowBlock2", "Second", Arrow("As arrowheads")),
            ("leaderArrowBlock", "Leader", Arrow("Closed filled")),
            ("arrowSize", "Arrow size", Number),
            ("tickSize", "Tick size (replaces arrows)", Number),
            section("Center marks and symbols"),
            ("centerMark", "Center mark size", Number),
            ("arcSymbol", "Arc length symbol", Choice(ARC_SYMBOL)),
            ("jogAngle", "Jog angle", Number),
        ],
        Tab::Text => vec![
            section("Text appearance"),
            ("textStyle", "Text style", TextStyle),
            ("textColor", "Text color", Col),
            ("textFill", "Text background", Choice(TEXT_FILL)),
            ("textFillColor", "Background color", Col),
            ("textHeight", "Text height", Number),
            section("Text placement"),
            ("textAbove", "Vertical", Choice(TEXT_ABOVE)),
            ("textJust", "Horizontal", Choice(TEXT_JUST)),
            ("textGap", "Offset from dimension line", Number),
            ("textVerticalPos", "Vertical position", Number),
            ("textInsideHorizontal", "Inside text horizontal", Bool),
            ("textOutsideHorizontal", "Outside text horizontal", Bool),
        ],
        Tab::Fit => vec![
            section("Fit"),
            ("fit", "Fit options", Choice(FIT)),
            ("textInside", "Always keep text between extension lines", Bool),
            ("suppressOutsideArrows", "Suppress arrows that don't fit", Bool),
            ("textMove", "Moved text", Choice(TEXT_MOVE)),
            ("forceLineInside", "Draw dimension line between extension lines", Bool),
            section("Scale"),
            ("scale", "Overall scale", Number),
            ("annotative", "Annotative", Bool),
        ],
        Tab::Primary => vec![
            section("Linear dimensions"),
            ("linearUnit", "Unit format", Choice(LINEAR_UNIT)),
            ("decimals", "Precision", Precision),
            ("fractionFormat", "Fraction format", Choice(FRACTION)),
            ("decimalSeparator", "Decimal separator", Text),
            ("round", "Round off", Number),
            ("post", "Prefix and suffix (<> is the value)", Text),
            ("linearFactor", "Measurement scale factor", Number),
            ("zeroSuppression", "Suppress leading zeros", Bit(4)),
            ("zeroSuppression", "Suppress trailing zeros", Bit(8)),
            section("Angular dimensions"),
            ("angularUnit", "Unit format", Choice(ANGULAR_UNIT)),
            ("angularDecimals", "Precision", Precision),
            ("angularZeroSuppression", "Suppress leading zeros", Bit(1)),
            ("angularZeroSuppression", "Suppress trailing zeros", Bit(2)),
        ],
        Tab::Alternate => vec![
            section("Alternate units"),
            ("alt", "Display alternate units", Bool),
            ("altUnit", "Unit format", Choice(ALT_UNIT)),
            ("altDecimals", "Precision", Precision),
            ("altFactor", "Multiplier", Number),
            ("altRound", "Round off", Number),
            ("altPost", "Prefix and suffix ([] is the value)", Text),
            ("altZeroSuppression", "Suppress leading zeros", Bit(4)),
            ("altZeroSuppression", "Suppress trailing zeros", Bit(8)),
        ],
        Tab::Tolerances => vec![
            section("Tolerance format"),
            ("tolerance", "Tolerances", Bool),
            ("limits", "Limits", Bool),
            ("tolPlus", "Upper value", Number),
            ("tolMinus", "Lower value", Number),
            ("tolDecimals", "Precision", Precision),
            ("tolScale", "Height scale", Number),
            ("tolJust", "Vertical position", Choice(TOL_JUST)),
            ("tolZeroSuppression", "Suppress leading zeros", Bit(4)),
            ("tolZeroSuppression", "Suppress trailing zeros", Bit(8)),
        ],
    }
}

/// Names the drawing offers to the combo boxes.
pub struct Choices {
    pub text_styles: Vec<String>,
    pub linetypes: Vec<String>,
}

fn lineweight_name(v: i64) -> String {
    match v {
        -1 => crate::tl!("ByLayer").to_string(),
        -2 => crate::tl!("ByBlock").to_string(),
        -3 => crate::tl!("Default").to_string(),
        n => format!("{:.2} mm", n as f64 / 100.0),
    }
}

fn combo(ui: &mut egui::Ui, id: egui::Id, label: egui::Id, selected: String, add: impl FnOnce(&mut egui::Ui)) {
    let r = crate::ndl_widgets::combo(id).width(190.0).selected_text(selected).show_ui(ui, add);
    r.response.labelled_by(label);
}

/// One `label: editor` row of a grid; returns the new value when the user changes it.
fn row(ui: &mut egui::Ui, salt: egui::Id, field: &str, label: &str, kind: Kind, old: &Value, choices: &Choices) -> Option<Value> {
    if matches!(kind, Kind::Bool | Kind::Bit(_)) {
        ui.label("");
        let mut on = match kind {
            Kind::Bit(bit) => old.as_u64().is_some_and(|v| v & u64::from(bit) != 0),
            _ => old.as_bool().unwrap_or(false),
        };
        if !ui.check(&mut on, crate::i18n::t(label)).changed() {
            return None;
        }
        return Some(match kind {
            Kind::Bit(bit) => {
                let v = old.as_u64().unwrap_or(0);
                json!(if on { v | u64::from(bit) } else { v & !u64::from(bit) })
            }
            _ => json!(on),
        });
    }
    let l = ui.label(crate::i18n::t(label)).id;
    let id = salt.with((field, label));
    let mut new = None;
    let text = old.as_str().unwrap_or_default().to_string();
    let number = old.as_i64().unwrap_or(0);
    match kind {
        Kind::Section | Kind::Bool | Kind::Bit(_) => {}
        Kind::Number => {
            let shown = old.as_f64().map(super::super::fmt_num).unwrap_or_default();
            if let Some(t) = expr_field(ui, id, &shown, Some(l))
                && let Some(v) = t.trim().parse::<f64>().ok().filter(|v| v.is_finite())
            {
                new = Some(json!(v));
            }
        }
        Kind::Text => {
            if let Some(t) = expr_field(ui, id, &text, Some(l)) {
                new = Some(json!(t));
            }
        }
        Kind::Choice(list) => {
            let name = list.iter().find(|(v, _)| *v == number).map_or_else(|| number.to_string(), |(_, n)| crate::i18n::t(n).to_string());
            combo(ui, id, l, name, |ui| {
                for (v, n) in list {
                    if ui.selectable_label(*v == number, crate::i18n::t(n)).clicked() {
                        new = Some(json!(v));
                    }
                }
            });
        }
        Kind::Precision => {
            let shown = |n: i64| if n <= 0 { "0".to_string() } else { format!("0.{}", "0".repeat(n.min(8) as usize)) };
            combo(ui, id, l, shown(number), |ui| {
                for n in 0..=8 {
                    if ui.selectable_label(n == number, shown(n)).clicked() {
                        new = Some(json!(n));
                    }
                }
            });
        }
        Kind::Color => {
            let current = serde_json::from_value::<Color>(old.clone()).unwrap_or(Color::ByBlock);
            if let Some(c) = crate::layers::color_button(ui, id, current, true, 190.0) {
                new = serde_json::to_value(c).ok();
            }
        }
        Kind::Arrow(empty) => {
            let name = if text.is_empty() {
                crate::i18n::t(empty).to_string()
            } else {
                let key = text.trim_start_matches('_');
                ARROWS.iter().find(|(v, _)| v.eq_ignore_ascii_case(key)).map_or_else(|| text.clone(), |(_, n)| crate::i18n::t(n).to_string())
            };
            combo(ui, id, l, name, |ui| {
                if ui.selectable_label(text.is_empty(), crate::i18n::t(empty)).clicked() {
                    new = Some(json!(""));
                }
                for (v, n) in ARROWS {
                    if ui.selectable_label(v.eq_ignore_ascii_case(text.trim_start_matches('_')), crate::i18n::t(n)).clicked() {
                        new = Some(json!(v));
                    }
                }
            });
        }
        Kind::TextStyle => {
            combo(ui, id, l, crate::i18n::keyword(&text).to_string(), |ui| {
                for n in &choices.text_styles {
                    if ui.selectable_label(n.eq_ignore_ascii_case(&text), crate::i18n::keyword(n)).clicked() {
                        new = Some(json!(n));
                    }
                }
            });
        }
        Kind::Linetype => {
            let by_block = text.is_empty() || text.eq_ignore_ascii_case("ByBlock");
            let name = if by_block { crate::tl!("ByBlock").to_string() } else { crate::i18n::keyword(&text).to_string() };
            combo(ui, id, l, name, |ui| {
                if ui.selectable_label(by_block, crate::tl!("ByBlock")).clicked() {
                    new = Some(json!(""));
                }
                for n in &choices.linetypes {
                    if ui.selectable_label(n.eq_ignore_ascii_case(&text), crate::i18n::keyword(n)).clicked() {
                        new = Some(json!(n));
                    }
                }
            });
        }
        Kind::Lineweight => {
            combo(ui, id, l, lineweight_name(number), |ui| {
                for v in [-1, -2, -3].into_iter().chain(LINEWEIGHTS) {
                    if ui.selectable_label(i64::from(v) == number, lineweight_name(i64::from(v))).clicked() {
                        new = Some(json!(v));
                    }
                }
            });
        }
    }
    new.filter(|v| v != old)
}

/// The rows of `tab`, editing `draft` in place.
pub fn show(ui: &mut egui::Ui, salt: egui::Id, tab: Tab, draft: &mut DimStyle, choices: &Choices, override_mode: bool) {
    let Ok(Value::Object(values)) = serde_json::to_value(&*draft) else { return };
    let mut changes = Map::new();
    egui::Grid::new(salt.with(tab.label())).num_columns(2).spacing(egui::vec2(10.0, 6.0)).show(ui, |ui| {
        for (field, label, kind) in rows(tab) {
            if matches!(kind, Kind::Section) {
                ui.label(egui::RichText::new(crate::i18n::t(label)).strong());
                ui.end_row();
                continue;
            }
            let old = values.get(field).unwrap_or(&Value::Null);
            // Annotative isn't a dimension variable, so an override can't change it.
            let enabled = !(override_mode && field == "annotative");
            if !enabled {
                continue;
            }
            if let Some(v) = row(ui, salt, field, label, kind, old, choices) {
                changes.insert(field.to_string(), v);
            }
            ui.end_row();
        }
    });
    if !changes.is_empty() {
        // Out-of-range values are refused and the old ones stay.
        draft.apply_fields(&changes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_edits_a_field_the_style_has() {
        let Value::Object(values) = serde_json::to_value(DimStyle::default()).unwrap() else { panic!() };
        for tab in Tab::ALL {
            for (field, label, kind) in rows(tab) {
                if !matches!(kind, Kind::Section) {
                    assert!(values.contains_key(field), "{label}: no field {field}");
                }
            }
        }
    }

    #[test]
    fn compared_values_read_like_the_editor() {
        assert_eq!(display("DIMBLK", ""), "Closed filled");
        assert_eq!(display("DIMBLK1", ""), "As arrowheads");
        assert_eq!(display("DIMLDRBLK", "ArchTick"), "Architectural tick");
        assert_eq!(display("DIMCLRD", "byBlock"), "ByBlock");
        assert_eq!(display("DIMCLRE", "byLayer"), "ByLayer");
        assert_eq!(display("DIMPOST", "mm"), "mm");
    }

    #[test]
    fn every_arrowhead_offered_is_one_forja_draws() {
        for (name, _) in ARROWS {
            let drawn = forja_render::Arrowhead::parse(name);
            assert!(drawn != forja_render::Arrowhead::ClosedFilled, "{name}");
        }
    }
}
