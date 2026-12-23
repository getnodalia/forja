//! REVIEW: what a careful drafter would send back.
//!
//! AUDIT finds errors in the drawing's database; this looks at the drafting itself: objects drawn
//! twice, outlines that do not close, texts over one another or too small to read, dimensions
//! whose typed text is not what they measure, linetypes whose dashes cannot be seen, and work
//! left on layer 0. It reads model space and changes nothing.

use std::collections::{BTreeMap, HashMap};

use forja_doc::{Drawing, Entity, EntityKind, Handle, Space};
use forja_geom::Bounds2;
use serde::Serialize;

/// One thing to look at.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// A stable identifier: `errors`, `duplicate`, `openOutline`, `textOverlap`, `smallText`,
    /// `dimensionText`, `linetypeScale` or `layerZero`.
    pub kind: &'static str,
    pub message: String,
    /// The objects concerned, as hex handles (at most [`MAX_NAMED`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub handles: Vec<String>,
}

/// Most objects looked at; the largest drawings are checked in part, and it is said.
const MAX_OBJECTS: usize = 50_000;
/// Most texts compared with one another.
const MAX_TEXTS: usize = 4_000;
/// Most handles a finding names.
const MAX_NAMED: usize = 12;
/// A text under this part of the drawing's larger side cannot be read on any sheet of it: 1.2 mm on
/// an A1.
const SMALLEST_TEXT: f64 = 1.2 / 800.0;
/// How much of the smaller of two texts must be covered to call it an overlap.
const COVERED: f64 = 0.12;
/// A gap under this part of an outline's size is meant to be closed.
const NEARLY: f64 = 0.02;
/// Objects on layer 0 before it is worth saying.
const ON_ZERO: usize = 10;

/// What a check found, and how much of the drawing it saw.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub findings: Vec<Finding>,
    /// Objects looked at.
    pub checked: usize,
    /// Whether the drawing holds more than were looked at.
    pub partial: bool,
}

impl Review {
    /// The findings, one per line, for the command line.
    pub fn message(&self) -> String {
        if self.findings.is_empty() {
            return format!("{} object(s) checked: nothing to correct.", self.checked);
        }
        self.findings.iter().map(|f| f.message.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// Look `d` over.
pub fn check(d: &Drawing) -> Review {
    let mut out = Vec::new();
    let errors = crate::audit::check(d).errors();
    if errors > 0 {
        out.push(finding("errors", format!("the drawing has {errors} error(s) in its database: run `audit` with fix to repair them"), &[]));
    }
    let Some(store) = d.space(&Space::Model) else { return Review::default() };
    let total = store.len();
    let objects: Vec<&Entity> = store.iter().take(MAX_OBJECTS).map(|e| &**e).filter(|e| seen(d, e)).collect();
    let extents = d.extents(&Space::Model);
    let side = if extents.is_empty() { 0.0 } else { extents.width().max(extents.height()) };
    duplicates(&objects, &mut out);
    open_outlines(&objects, &mut out);
    texts(d, &objects, side, &mut out);
    dimension_texts(d, &objects, side, &mut out);
    linetypes(d, &objects, side, &mut out);
    layer_zero(&objects, &mut out);
    Review { findings: out, checked: total.min(MAX_OBJECTS), partial: total > MAX_OBJECTS }
}

fn finding(kind: &'static str, message: String, handles: &[Handle]) -> Finding {
    Finding { kind, message, handles: handles.iter().take(MAX_NAMED).map(|h| h.hex()).collect() }
}

/// The handles a message names: the first few, and how many more there are.
fn named(h: &[Handle]) -> String {
    let first: Vec<String> = h.iter().take(MAX_NAMED).map(|h| h.hex()).collect();
    let more = h.len().saturating_sub(MAX_NAMED);
    if more > 0 { format!("{} and {more} more", first.join(", ")) } else { first.join(", ") }
}

/// Whether `e` is on a layer that shows.
fn seen(d: &Drawing, e: &Entity) -> bool {
    e.common.visible && d.layer(&e.common.layer).is_none_or(|l| l.on && !l.frozen)
}

fn duplicates(objects: &[&Entity], out: &mut Vec<Finding>) {
    let mut first: HashMap<String, Handle> = HashMap::new();
    let mut again = Vec::new();
    for e in objects {
        let Ok(shape) = serde_json::to_string(&e.kind) else { continue };
        let key = format!("{}|{shape}", e.common.layer);
        if first.insert(key, e.handle).is_some() {
            again.push(e.handle);
        }
    }
    if !again.is_empty() {
        out.push(finding(
            "duplicate",
            format!("{} object(s) lie exactly on another of the same layer: erase {}", again.len(), named(&again)),
            &again,
        ));
    }
}

fn open_outlines(objects: &[&Entity], out: &mut Vec<Finding>) {
    let mut open = Vec::new();
    for e in objects {
        let EntityKind::LwPolyline(p) = &e.kind else { continue };
        if p.closed || p.vertices.len() < 4 {
            continue;
        }
        let (Some(a), Some(b)) = (p.vertices.first(), p.vertices.last()) else { continue };
        let size = Bounds2::from_points(p.vertices.iter().map(|v| v.p));
        let gap = (a.p - b.p).len();
        if gap <= size.width().max(size.height()) * NEARLY {
            open.push(e.handle);
        }
    }
    if !open.is_empty() {
        let text = format!("{} outline(s) end where they start without being closed: close them with `pedit` ({})", open.len(), named(&open));
        out.push(finding("openOutline", text, &open));
    }
}

/// The box a text covers, its height, and the text itself.
fn text_of(d: &Drawing, e: &Entity) -> Option<(Bounds2, f64)> {
    let (words, height) = match &e.kind {
        EntityKind::Text(t) => (&t.value, t.height),
        EntityKind::MText(t) => (&t.contents, t.height),
        _ => return None,
    };
    if words.trim().is_empty() || !(height.is_finite() && height > 0.0) {
        return None;
    }
    let b = match &e.kind {
        EntityKind::Text(t) => forja_render::place_text_entity(d, t, &t.value).1,
        EntityKind::MText(t) => forja_render::layout_mtext_entity(d, t).bounds,
        _ => return None,
    };
    (!b.is_empty()).then_some((b, height))
}

fn texts(d: &Drawing, objects: &[&Entity], side: f64, out: &mut Vec<Finding>) {
    let all: Vec<(Handle, Bounds2, f64)> = objects.iter().filter_map(|e| text_of(d, e).map(|(b, h)| (e.handle, b, h))).take(MAX_TEXTS).collect();
    let small: Vec<Handle> = all.iter().filter(|(_, _, h)| *h < side * SMALLEST_TEXT).map(|(h, _, _)| *h).collect();
    if !small.is_empty() {
        let text = format!("{} text(s) are too small to read on a sheet of the whole drawing: raise their height ({})", small.len(), named(&small));
        out.push(finding("smallText", text, &small));
    }
    let mut sorted = all;
    sorted.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
    let mut over: Vec<(Handle, Handle)> = Vec::new();
    for (i, (ha, a, _)) in sorted.iter().enumerate() {
        for (hb, b, _) in sorted.iter().skip(i + 1).take_while(|(_, b, _)| b.min.x < a.max.x) {
            let w = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
            let h = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
            let least = (a.width() * a.height()).min(b.width() * b.height());
            if w > 0.0 && h > 0.0 && w * h > least * COVERED {
                over.push((*ha, *hb));
            }
        }
        if over.len() >= 1000 {
            break;
        }
    }
    if !over.is_empty() {
        let pairs: Vec<String> = over.iter().take(MAX_NAMED).map(|(a, b)| format!("{} and {}", a.hex(), b.hex())).collect();
        let handles: Vec<Handle> = over.iter().map(|(a, _)| *a).collect();
        out.push(finding("textOverlap", format!("{} pair(s) of texts lie over one another: move one of {}", over.len(), pairs.join("; ")), &handles));
    }
}

/// The number a typed dimension text starts with, when it is only a number (and a unit).
fn typed_number(text: &str) -> Option<f64> {
    let t = text.trim().trim_start_matches(['Ø', 'ø', '⌀', 'R']).trim_start_matches("%%c").trim();
    let end = t.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(t.len());
    let (number, rest) = t.split_at(end);
    let unit = rest.trim();
    let plain = unit.is_empty() || ["mm", "cm", "m", "\"", "'", "°"].contains(&unit);
    plain.then(|| number.replace(',', ".").parse::<f64>().ok()).flatten()
}

fn dimension_texts(d: &Drawing, objects: &[&Entity], side: f64, out: &mut Vec<Finding>) {
    let mut wrong = Vec::new();
    let mut small = Vec::new();
    for e in objects {
        let EntityKind::Dimension(m) = &e.kind else { continue };
        let style = d.dim_style(&m.style).cloned().unwrap_or_default();
        if style.text_height * style.scale.max(0.0) < side * SMALLEST_TEXT && style.scale > 0.0 {
            small.push(e.handle);
        }
        if let (Some(typed), Some(measured)) = (typed_number(&m.text), measure(m)) {
            let shown = measured * style.linear_factor;
            if (typed - shown).abs() > (shown.abs() * 0.005).max(0.51 * 10f64.powi(-i32::from(style.decimals))) {
                wrong.push((e.handle, typed, shown));
            }
        }
    }
    if !wrong.is_empty() {
        let list: Vec<String> = wrong.iter().take(MAX_NAMED).map(|(h, t, m)| format!("{} says {t} and measures {m:.3}", h.hex())).collect();
        let handles: Vec<Handle> = wrong.iter().map(|w| w.0).collect();
        out.push(finding(
            "dimensionText",
            format!("{} dimension(s) have a typed text that is not their measure: {}", wrong.len(), list.join("; ")),
            &handles,
        ));
    }
    if !small.is_empty() {
        let text = format!(
            "{} dimension(s) are too small to read on a sheet of the whole drawing: raise the scale of their style ({})",
            small.len(),
            named(&small)
        );
        out.push(finding("smallText", text, &small));
    }
}

fn measure(m: &forja_doc::Dimension) -> Option<f64> {
    Some(m.measurement).filter(|v| v.is_finite() && *v > 0.0)
}

/// Linetypes whose repeat is longer than most of what they draw, or too fine to see.
fn linetypes(d: &Drawing, objects: &[&Entity], side: f64, out: &mut Vec<Finding>) {
    if side <= 0.0 {
        return;
    }
    let scale = d.header.f64("LTSCALE", 1.0);
    let mut used: BTreeMap<String, Vec<Handle>> = BTreeMap::new();
    for e in objects {
        let own = e.common.linetype.as_str();
        let name = if own.eq_ignore_ascii_case("ByLayer") { d.layer(&e.common.layer).map_or("Continuous", |l| l.linetype.as_str()) } else { own };
        let Some(lt) = d.linetype(name).filter(|l| l.pattern.len() > 1) else { continue };
        let repeat = lt.pattern_length() * scale * e.common.ltscale;
        let size = forja_doc::entity_bounds(d, e, 0);
        let long = size.width().max(size.height());
        if repeat > long * 1.5 && long > side * 0.05 || repeat < side / 1500.0 {
            used.entry(lt.name.clone()).or_default().push(e.handle);
        }
    }
    for (name, handles) in used {
        let text = format!(
            "the dashes of {name} do not show at this linetype scale ({scale}) on {} object(s): change `ltscale` ({})",
            handles.len(),
            named(&handles)
        );
        out.push(finding("linetypeScale", text, &handles));
    }
}

fn layer_zero(objects: &[&Entity], out: &mut Vec<Finding>) {
    let zero: Vec<Handle> = objects.iter().filter(|e| e.common.layer == "0").map(|e| e.handle).collect();
    if zero.len() > ON_ZERO && zero.len() * 2 > objects.len() {
        out.push(finding("layerZero", format!("{} of {} objects are on layer 0: give them layers of their own", zero.len(), objects.len()), &zero));
    }
}
