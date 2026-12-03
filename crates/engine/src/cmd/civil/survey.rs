// SPDX-License-Identifier: MIT OR Apache-2.0
//! PTSIN and PTSOUT: survey point files (PNEZD and the other column orders) through the civil
//! engine. An imported point keeps its number and description as extended data, so exporting
//! writes them back.

use forja_civil::survey::{self, Layout, SurveyPoint};
use forja_doc::{EntityKind, HAlign, Point, RawTag, Text, VAlign};
use forja_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::{CommandSpec, Result, Session, add_on, bad, civil, layer_param};
use crate::cmd::exchange::write_file;
use crate::cmd::file::{base64_decode, base64_encode};
use crate::cmd::{bool_or, str_param};

/// The application name of the extended data a survey point carries.
pub const APP: &str = "FORJA_SURVEY";
const POINT_LAYER: &str = "C-TOPO-PNTS";
const TEXT_LAYER: &str = "C-TOPO-TEXT";
/// Most points that get labels (each is up to three text objects).
const MAX_LABELLED: usize = 100_000;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ptsin", "Import Survey Points...", run_in)
            .menu(&["Civil", "Import Survey Points..."])
            .alias(&["surveyin", "pointsin"])
            .params("{path | data: base64, format?: column order such as \"PNEZD\" (default: guessed; N northing, E easting, Z elevation, P number, D description, X and Y as E and N), delimiter?: \",\"|\";\"|\"tab\"|\"space\" (default: guessed), layer?: default C-TOPO-PNTS, layerByCode?: bool (put each description on its own layer, <layer>-<description>), labels?: bool (draw the number, the elevation and the description beside each point), textHeight?: default 1/120 of the points' extent} → {points, format, delimiter, warnings, handles}: POINT objects that keep their number and description"),
        CommandSpec::new("ptsout", "Export Survey Points...", run_out)
            .menu(&["Civil", "Export Survey Points..."])
            .alias(&["surveyout", "pointsout"])
            .params("{path? (else returns the text as base64 `data`), format?: \"PNEZD\", delimiter?: \",\"|\";\"|\"tab\"|\"space\" (default \",\"), decimals?: 0-12 (default 3), layer?: only the points on this layer} → {path | data, points}: every POINT object (the selected ones when there is a selection) in the current space; points without a number are numbered in order")
            .noundo(),
    ]
}

fn read_input(p: &Value) -> Result<String> {
    let bytes = if let Some(path) = str_param(p, "path") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::capped_read::read_capped(std::path::Path::new(path), crate::cmd::file::MAX_DRAWING_BYTES)
                .map_err(|e| bad("ptsin", format!("{path}: {e}")))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(bad("ptsin", "paths are not available on the web; pass `data`"));
        }
    } else {
        let data = str_param(p, "data").ok_or_else(|| bad("ptsin", "`path` or `data` (base64) is required"))?;
        base64_decode(data).ok_or_else(|| bad("ptsin", "invalid base64"))?
    };
    // Survey files from older instruments are often Latin-1: decode them rather than refuse.
    Ok(match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().into_iter().map(char::from).collect(),
    })
}

fn delimiter_param(cmd: &str, p: &Value) -> Result<Option<char>> {
    Ok(match str_param(p, "delimiter").map(|d| d.trim().to_ascii_lowercase()) {
        None => None,
        Some(d) => Some(match d.as_str() {
            "," | "comma" => ',',
            ";" | "semicolon" => ';',
            "tab" | "\t" => '\t',
            "space" | "whitespace" | "" => ' ',
            other => return Err(bad(cmd, format!("delimiter `{other}`: use \",\", \";\", \"tab\" or \"space\""))),
        }),
    })
}

fn layout_param(cmd: &str, p: &Value) -> Result<Option<Layout>> {
    str_param(p, "format").map(|f| Layout::parse(f).map_err(|e| civil(cmd, e))).transpose()
}

fn tags(number: &str, description: &str) -> Vec<RawTag> {
    let clip = |t: &str| t.chars().take(255).collect::<String>();
    vec![RawTag { code: 1001, value: APP.into() }, RawTag { code: 1000, value: clip(number) }, RawTag { code: 1000, value: clip(description) }]
}

/// The number and description a point carries, if it has this application's data.
fn decode(xdata: &[RawTag]) -> Option<(String, String)> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let mut strings = xdata.iter().skip(start + 1).take_while(|t| t.code != 1001).filter(|t| t.code == 1000);
    let number = strings.next()?.value.clone();
    Some((number, strings.next().map(|t| t.value.clone()).unwrap_or_default()))
}

/// A layer name made from a description code.
fn code_layer(base: &str, description: &str) -> String {
    let clean: String = description.chars().map(|c| if c.is_control() || "<>/\\\":;?*|=,`".contains(c) { '_' } else { c }).take(60).collect();
    let clean = clean.trim();
    if clean.is_empty() { base.to_string() } else { format!("{base}-{clean}") }
}

fn run_in(s: &mut Session, p: &Value) -> Result<Value> {
    let layer = layer_param("ptsin", p, "layer", POINT_LAYER)?;
    let by_code = bool_or(p, "layerByCode", false);
    let labels = bool_or(p, "labels", false);
    let given_height = match p.get("textHeight") {
        None => None,
        Some(v) => Some(
            v.as_f64().filter(|h| h.is_finite() && *h > 0.0 && *h < 1.0e6).ok_or_else(|| bad("ptsin", "`textHeight` must be a positive number"))?,
        ),
    };
    let file = survey::read(&read_input(p)?, layout_param("ptsin", p)?.as_ref(), delimiter_param("ptsin", p)?).map_err(|e| civil("ptsin", e))?;
    let height = given_height.unwrap_or_else(|| auto_text_height(&file.points));
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let label = file.points.len() <= MAX_LABELLED;
    if labels && !label {
        return Err(bad("ptsin", format!("labels are limited to {MAX_LABELLED} points; import without `labels`")));
    }
    let mut handles = Vec::with_capacity(file.points.len());
    for pt in &file.points {
        let on = if by_code { code_layer(&layer, &pt.description) } else { layer.clone() };
        handles.push(add_on(s, &on, EntityKind::Point(Point { p: pt.p, angle: 0.0 }), tags(&pt.number, &pt.description))?.hex());
        if labels {
            let at = Vec2::new(pt.p.x + height * 0.6, pt.p.y);
            for (row, text) in label_lines(pt).into_iter().enumerate() {
                let y = at.y + height * (0.6 - 1.3 * row as f64);
                let ins = Vec3::new(at.x, y, 0.0);
                let kind = EntityKind::Text(Text {
                    insert: ins,
                    align_pt: Some(ins),
                    height,
                    value: text,
                    rotation: 0.0,
                    width_factor: 1.0,
                    oblique: 0.0,
                    style: style.clone(),
                    halign: HAlign::Left,
                    valign: VAlign::Middle,
                });
                add_on(s, TEXT_LAYER, kind, Vec::new())?;
            }
        }
    }
    Ok(json!({
        "points": file.points.len(),
        "format": file.layout.name(),
        "delimiter": delimiter_name(file.delimiter),
        "warnings": file.warnings,
        "handles": handles,
    }))
}

/// A label height that reads on the plan whatever its units: 1/120 of the points' extent, so
/// labels of neighbouring points in an evenly spaced survey do not run into each other.
pub(super) fn auto_text_height(points: &[SurveyPoint]) -> f64 {
    let (mut lo, mut hi) = (Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN));
    for p in points {
        lo = Vec2::new(lo.x.min(p.p.x), lo.y.min(p.p.y));
        hi = Vec2::new(hi.x.max(p.p.x), hi.y.max(p.p.y));
    }
    let diag = (hi.x - lo.x).hypot(hi.y - lo.y);
    if diag.is_finite() && diag > 0.0 { (diag / 120.0).clamp(1.0e-6, 1.0e5) } else { 2.5 }
}

/// Number, elevation and description, the rows a survey label shows (only those that exist).
fn label_lines(pt: &SurveyPoint) -> Vec<String> {
    let mut rows = Vec::new();
    if !pt.number.is_empty() {
        rows.push(pt.number.clone());
    }
    rows.push(format!("{:.2}", pt.p.z));
    if !pt.description.is_empty() {
        rows.push(pt.description.clone());
    }
    rows
}

fn delimiter_name(d: char) -> &'static str {
    match d {
        ',' => "comma",
        ';' => "semicolon",
        '\t' => "tab",
        _ => "space",
    }
}

fn run_out(s: &mut Session, p: &Value) -> Result<Value> {
    let layout = layout_param("ptsout", p)?.map_or_else(|| Layout::parse("PNEZD").map_err(|e| civil("ptsout", e)), Ok)?;
    let delimiter = delimiter_param("ptsout", p)?.unwrap_or(',');
    let decimals = match p.get("decimals") {
        None => 3,
        Some(v) => v.as_u64().filter(|d| *d <= 12).ok_or_else(|| bad("ptsout", "`decimals` must be a whole number from 0 to 12"))? as usize,
    };
    let only_layer = str_param(p, "layer").map(str::to_string);
    let selected = s.selection();
    let d = s.doc()?;
    let space = s.space();
    let Some(store) = d.space(&space) else { return Err(bad("ptsout", "there are no points in this space")) };
    let mut points = Vec::new();
    for e in store.iter() {
        let EntityKind::Point(pt) = &e.kind else { continue };
        if !selected.is_empty() && !selected.contains(&e.handle) {
            continue;
        }
        if only_layer.as_deref().is_some_and(|l| !e.common.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        let (number, description) = decode(&e.common.xdata).unwrap_or_default();
        points.push(SurveyPoint { number, p: pt.p, description });
    }
    if points.is_empty() {
        return Err(bad("ptsout", "there are no POINT objects to export"));
    }
    for (i, pt) in points.iter_mut().enumerate() {
        if pt.number.is_empty() {
            pt.number = (i + 1).to_string();
        }
    }
    let text = survey::write(&points, &layout, delimiter, decimals);
    match str_param(p, "path") {
        Some(path) => {
            write_file("ptsout", path, text.as_bytes())?;
            Ok(json!({ "path": path, "points": points.len(), "bytes": text.len() }))
        }
        None => Ok(json!({ "data": base64_encode(text.as_bytes()), "points": points.len(), "bytes": text.len() })),
    }
}
