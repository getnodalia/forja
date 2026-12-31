// SPDX-License-Identifier: MIT OR Apache-2.0
//! Alignments and profiles: ALIGNPI, ALIGNPOLY, ALIGNSTATIONS, ALIGNLOCATE, PROFILESET,
//! PROFILEELEV, PROFILEGROUND and CROSSSECTION. An alignment is a polyline that carries its
//! definition as extended data of the application `FORJA_CIVIL`.

use forja_civil::corridor::{SuperEntry, SuperTable};
use forja_civil::profile::{cross_section, ground_profile};
use forja_civil::{Alignment, Element, PiPoint, PolyPoint, Profile, Pvi, VCurve};
use forja_doc::{EntityKind, HAlign, Handle, LwPolyline, RawTag, Text, VAlign};
use forja_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use super::{
    CommandSpec, MAX_INPUT, Result, Session, add_on, ask, bad, civil, format_station, layer_param, opt_f64, positive, scan, surface_param, vec2_json,
};
use crate::cmd::{f64_req, point_value, str_param};

/// The extended-data application that holds an alignment's definition.
pub const APP: &str = "FORJA_CIVIL";
/// Characters of the definition in one `1000` group (DXF allows 255).
const CHUNK: usize = 240;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("alignpi", "Alignment from PIs", run_alignpi)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::ALIGNPI))))
            .menu(&["Civil", "Alignment", "Create from Points of Intersection"])
            .params("{pis: [[x,y,radius?,spiral?]…] (radius 0: sharp corner; spiral: length of each transition), name?: \"Alignment\", station?: 0 (start station), layer?: C-ROAD-CNTR, tolerance?: 0.001 (drawing accuracy)} → {handle, length, endStation, elements}"),
        CommandSpec::new("alignpoly", "Alignment from Polyline", run_alignpoly)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::ALIGNPOLY))))
            .menu(&["Civil", "Alignment", "Create from Polyline"])
            .params("{handle? (else the selected polyline), name?, station?: 0} → {handle, length, endStation, elements}: lines and bulge arcs become the alignment"),
        CommandSpec::new("alignstations", "Station Labels", run_stations)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::ALIGNSTATIONS))))
            .menu(&["Civil", "Alignment", "Station Labels"])
            .params("{handle? (else the selected alignment), interval?: 20, textHeight?: 2.5, tick?: 1.5×text height, layer?: C-ROAD-TEXT} → {stations, handles}: a tick and a label like 1+250.00 at every interval and at both ends"),
        CommandSpec::new("alignlocate", "Alignment Station and Offset", run_locate)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::ALIGNLOCATE))))
            .menu(&["Civil", "Alignment", "Station and Offset"])
            .params("{handle?, station, offset?: 0} → {point, headingDegrees, curvature}  or  {handle?, point: [x,y]} → {station, offset, nearest}; offsets are positive to the right")
            .noundo(),
        CommandSpec::new("profileset", "Define Profile", run_profileset)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PROFILESET))))
            .menu(&["Civil", "Profile", "Define Vertical Alignment"])
            .params("{handle?, name?: \"Profile\", pvis: [[station, elevation, curve?: \"parabola\"|\"circular\", length or radius?]…]} → {name, stations: [first, last], curves}: stored on the alignment; a profile with the same name is replaced"),
        CommandSpec::new("profileelev", "Profile Elevation", run_profileelev)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PROFILEELEV))))
            .menu(&["Civil", "Profile", "Elevation at Station"])
            .params("{handle?, name?, station} or {handle?, name?, step: > 0} → {elevation, grade} or {samples: [{station, elevation, grade}]}; also lists the vertical curves and high and low points")
            .noundo(),
        CommandSpec::new("profileground", "Ground Profile", run_ground)
            .menu(&["Civil", "Profile", "Ground Profile"])
            .params("{handle?, surface?, step?: 10} → {samples: [{station, elevation|null}]}: the surface's elevation along the alignment")
            .noundo(),
        CommandSpec::new("crosssection", "Cross Section", run_section)
            .menu(&["Civil", "Profile", "Cross Section"])
            .params("{handle?, surface?, station, left?: 20, right?: 20, step?: 1} → {samples: [{offset, elevation|null}]} from left to right; offsets positive to the right")
            .noundo(),
    ]
}

// ---------- the definition in extended data ----------

fn el_json(e: &Element) -> Value {
    match e {
        Element::Line { a, b } => json!(["L", a.x, a.y, b.x, b.y]),
        Element::Arc { start, end, center, ccw } => json!(["A", start.x, start.y, end.x, end.y, center.x, center.y, u8::from(*ccw)]),
        Element::Spiral { start, heading, k0, k1, length } => json!(["S", start.x, start.y, heading, k0, k1, length]),
    }
}

fn el_from_json(v: &Value) -> Option<Element> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
    let pt = |i: usize| Some(Vec2::new(n(i)?, n(i + 1)?));
    match a.first()?.as_str()? {
        "L" => Some(Element::Line { a: pt(1)?, b: pt(3)? }),
        "A" => Some(Element::Arc { start: pt(1)?, end: pt(3)?, center: pt(5)?, ccw: n(7)? != 0.0 }),
        "S" => Some(Element::Spiral { start: pt(1)?, heading: n(3)?, k0: n(4)?, k1: n(5)?, length: n(6)? }),
        _ => None,
    }
}

fn pvi_json(p: &Pvi) -> Value {
    match p.curve {
        VCurve::None => json!([p.station, p.elevation, 0, 0.0]),
        VCurve::Parabola { length } => json!([p.station, p.elevation, 1, length]),
        VCurve::Circular { radius } => json!([p.station, p.elevation, 2, radius]),
    }
}

fn pvi_from_json(v: &Value) -> Option<Pvi> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
    let curve = match n(2)? as i64 {
        0 => VCurve::None,
        1 => VCurve::Parabola { length: n(3)? },
        2 => VCurve::Circular { radius: n(3)? },
        _ => return None,
    };
    Some(Pvi { station: n(0)?, elevation: n(1)?, curve })
}

/// The definition as the extended data to store on the polyline.
pub(super) fn encode(a: &Alignment, profiles: &[Profile]) -> Vec<RawTag> {
    encode_with(a, profiles, None)
}

/// The definition with a superelevation table (lane slopes by station).
pub(super) fn encode_with(a: &Alignment, profiles: &[Profile], su: Option<&SuperTable>) -> Vec<RawTag> {
    let mut doc = json!({
        "v": 1,
        "name": a.name,
        "sta": a.start_station,
        "el": a.elements().iter().map(el_json).collect::<Vec<_>>(),
        "pr": profiles.iter().map(|p| json!({ "name": p.name, "pvi": p.pvis().iter().map(pvi_json).collect::<Vec<_>>() })).collect::<Vec<_>>(),
    });
    if let Some(t) = su.filter(|t| !t.entries().is_empty()) {
        doc["su"] = Value::Array(t.entries().iter().map(|e| json!([e.station, e.left, e.right])).collect());
    }
    let text = doc.to_string();
    let mut tags = vec![RawTag { code: 1001, value: APP.into() }];
    let chars: Vec<char> = text.chars().collect();
    tags.extend(chars.chunks(CHUNK).map(|c| RawTag { code: 1000, value: c.iter().collect() }));
    tags
}

fn app_range(xdata: &[RawTag]) -> Option<std::ops::Range<usize>> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let end = xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(xdata.len(), |k| start + 1 + k);
    Some(start..end)
}

/// `xdata` with this application's data replaced by `new` (other applications' data is kept).
pub(super) fn merge_xdata(xdata: &[RawTag], new: Vec<RawTag>) -> Vec<RawTag> {
    let mut out: Vec<RawTag> = xdata.to_vec();
    if let Some(r) = app_range(xdata) {
        out.drain(r);
    }
    out.extend(new);
    out
}

fn decode(xdata: &[RawTag]) -> Option<Result<(Alignment, Vec<Profile>)>> {
    let r = app_range(xdata)?;
    let text: String = xdata.get(r.start + 1..r.end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    Some(decode_text(&text))
}

/// The superelevation table stored with an alignment, if any.
pub(super) fn super_of(xdata: &[RawTag]) -> Option<SuperTable> {
    let r = app_range(xdata)?;
    let text: String = xdata.get(r.start + 1..r.end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    let v: Value = serde_json::from_str(&text).ok()?;
    let rows = v.get("su")?.as_array()?;
    if rows.len() > MAX_INPUT {
        return None;
    }
    let entries = rows
        .iter()
        .map(|r| {
            let a = r.as_array()?;
            let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
            Some(SuperEntry { station: n(0)?, left: n(1)?, right: n(2)? })
        })
        .collect::<Option<Vec<_>>>()?;
    SuperTable::new(entries).ok()
}

fn decode_text(text: &str) -> Result<(Alignment, Vec<Profile>)> {
    let bad_def = || bad("alignment", "the alignment's stored definition is damaged; recreate it with ALIGNPI or ALIGNPOLY");
    let v: Value = serde_json::from_str(text).map_err(|_| bad_def())?;
    let els = v.get("el").and_then(Value::as_array).ok_or_else(bad_def)?;
    if els.len() > MAX_INPUT {
        return Err(bad_def());
    }
    let elements = els.iter().map(el_from_json).collect::<Option<Vec<_>>>().ok_or_else(bad_def)?;
    let name = v.get("name").and_then(Value::as_str).unwrap_or("Alignment");
    let sta = v.get("sta").and_then(Value::as_f64).filter(|f| f.is_finite()).ok_or_else(bad_def)?;
    let a = Alignment::with_tolerance(name, sta, elements, 0.05).map_err(|e| civil("alignment", e))?;
    let mut profiles = Vec::new();
    for pr in v.get("pr").and_then(Value::as_array).into_iter().flatten() {
        let pvis =
            pr.get("pvi").and_then(Value::as_array).ok_or_else(bad_def)?.iter().map(pvi_from_json).collect::<Option<Vec<_>>>().ok_or_else(bad_def)?;
        profiles.push(Profile::new(pr.get("name").and_then(Value::as_str).unwrap_or("Profile"), pvis).map_err(|e| civil("alignment", e))?);
    }
    Ok((a, profiles))
}

// ---------- reading an alignment from the drawing ----------

pub(super) fn handle_param(cmd: &str, s: &Session, p: &Value) -> Result<Handle> {
    let from = |v: &Value| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle));
    match p.get("handle").filter(|v| !v.is_null()) {
        Some(v) => from(v).ok_or_else(|| bad(cmd, format!("`handle`: {v} is not an object handle"))),
        None => s.selection().first().copied().ok_or_else(|| bad(cmd, "give `handle`, or select the alignment's polyline")),
    }
}

/// The alignment and its profiles stored on, or drawn by, the polyline `h`.
pub(super) fn alignment_of(cmd: &str, s: &Session, h: Handle) -> Result<(Alignment, Vec<Profile>)> {
    let e = s.doc()?.entity(h).ok_or_else(|| bad(cmd, "that object does not exist"))?.clone();
    if let Some(r) = decode(&e.common.xdata) {
        return r;
    }
    match &e.kind {
        EntityKind::LwPolyline(pl) => Ok((from_lwpoly(cmd, pl, "Alignment", 0.0)?, Vec::new())),
        _ => Err(bad(cmd, "that object is not an alignment: use ALIGNPI or ALIGNPOLY first")),
    }
}

fn from_lwpoly(cmd: &str, pl: &LwPolyline, name: &str, sta: f64) -> Result<Alignment> {
    let mut pts: Vec<PolyPoint> = pl.vertices.iter().map(|v| PolyPoint { p: v.p, bulge: v.bulge }).collect();
    if let Some(first) = pts.first().copied().filter(|_| pl.closed) {
        pts.push(PolyPoint { p: first.p, bulge: 0.0 });
    }
    Alignment::from_polyline(name, sta, &pts).map_err(|e| civil(cmd, e))
}

fn polyline_kind(a: &Alignment, tol: f64) -> EntityKind {
    let vertices = a.polyline(tol).into_iter().map(|q| PolyVertex::with_bulge(q.p, q.bulge)).collect();
    EntityKind::LwPolyline(LwPolyline { vertices, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false })
}

fn summary(h: Handle, a: &Alignment) -> Value {
    json!({ "handle": h.hex(), "name": a.name, "length": a.length(), "startStation": a.start_station, "endStation": a.end_station(), "elements": a.elements().len() })
}

/// Draw an alignment as a polyline carrying its definition. Used by ALIGNPI and the LandXML import.
pub(super) fn draw_alignment(s: &mut Session, layer: &str, a: &Alignment, profiles: &[Profile], tol: f64) -> Result<Handle> {
    add_on(s, layer, polyline_kind(a, tol), encode(a, profiles))
}

fn store(s: &mut Session, h: Handle, a: &Alignment, profiles: &[Profile]) -> Result<()> {
    let su = s.doc()?.entity(h).and_then(|e| super_of(&e.common.xdata));
    store_with(s, h, a, profiles, su.as_ref())
}

/// Store the definition on `h`, with `su` as its superelevation (none removes any).
pub(super) fn store_with(s: &mut Session, h: Handle, a: &Alignment, profiles: &[Profile], su: Option<&SuperTable>) -> Result<()> {
    let tags = encode_with(a, profiles, su);
    s.doc_mut()?.modify_entity(h, |e| e.common.xdata = merge_xdata(&e.common.xdata, tags))?;
    Ok(())
}

fn pi_param(v: &Value) -> Option<PiPoint> {
    let n = |x: &Value| x.as_f64().filter(|f| f.is_finite());
    match v {
        Value::Array(a) if a.len() >= 2 && a.len() <= 4 => {
            Some(PiPoint { p: Vec2::new(n(&a[0])?, n(&a[1])?), radius: a.get(2).map_or(Some(0.0), n)?, spiral: a.get(3).map_or(Some(0.0), n)? })
        }
        Value::Object(o) => Some(PiPoint {
            p: point_value(o.get("p").or_else(|| o.get("at"))?)?,
            radius: o.get("radius").map_or(Some(0.0), n)?,
            spiral: o.get("spiral").map_or(Some(0.0), n)?,
        }),
        _ => None,
    }
}

pub(super) fn run_alignpi(s: &mut Session, p: &Value) -> Result<Value> {
    let list = p.get("pis").and_then(Value::as_array).ok_or_else(|| bad("alignpi", "`pis` ([[x, y, radius?, spiral?]…]) is required"))?;
    if list.len() > MAX_INPUT / 8 {
        return Err(bad("alignpi", "too many points"));
    }
    let pis = list
        .iter()
        .map(|v| pi_param(v).ok_or_else(|| bad("alignpi", format!("{v} is not a point [x, y, radius?, spiral?]"))))
        .collect::<Result<Vec<_>>>()?;
    let a = Alignment::from_pis(str_param(p, "name").unwrap_or("Alignment"), opt_f64(p, "station", 0.0), &pis).map_err(|e| civil("alignpi", e))?;
    let layer = layer_param("alignpi", p, "layer", "C-ROAD-CNTR")?;
    let tol = opt_f64(p, "tolerance", 0.001).clamp(1e-6, 1.0);
    let h = draw_alignment(s, &layer, &a, &[], tol)?;
    Ok(summary(h, &a))
}

pub(super) fn run_alignpoly(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("alignpoly", s, p)?;
    let e = s.doc()?.entity(h).ok_or_else(|| bad("alignpoly", "that object does not exist"))?.clone();
    let EntityKind::LwPolyline(pl) = &e.kind else { return Err(bad("alignpoly", "select a polyline")) };
    let profiles = decode(&e.common.xdata).and_then(|r| r.ok()).map(|(_, pr)| pr).unwrap_or_default();
    let a = from_lwpoly("alignpoly", pl, str_param(p, "name").unwrap_or("Alignment"), opt_f64(p, "station", 0.0))?;
    store(s, h, &a, &profiles)?;
    Ok(summary(h, &a))
}

pub(super) fn run_stations(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("alignstations", s, p)?;
    let (a, _) = alignment_of("alignstations", s, h)?;
    let interval = if p.get("interval").is_some() { positive("alignstations", p, "interval")? } else { 20.0 };
    let height = if p.get("textHeight").is_some() { positive("alignstations", p, "textHeight")? } else { 2.5 };
    let tick = opt_f64(p, "tick", height * 1.5).abs();
    let layer = layer_param("alignstations", p, "layer", "C-ROAD-TEXT")?;
    let marks = a.station_marks(interval).map_err(|e| civil("alignstations", e))?;
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let mut handles = Vec::with_capacity(marks.len() * 2);
    for &m in &marks {
        let Some(f) = a.frame(m) else { continue };
        let n = Vec2::new(-f.heading.sin(), f.heading.cos());
        let (p0, p1) = (f.point - n * tick, f.point + n * tick);
        handles.push(add_on(s, &layer, crate::cmd::helpers::line(p0, p1), Vec::new())?.hex());
        let at = p1 + n * (height * 0.5);
        let rot = normalize_text_angle(f.heading - std::f64::consts::FRAC_PI_2);
        let kind = EntityKind::Text(Text {
            insert: crate::cmd::helpers::v3(at),
            align_pt: Some(crate::cmd::helpers::v3(at)),
            height,
            value: format_station(m),
            rotation: rot,
            width_factor: 1.0,
            oblique: 0.0,
            style: style.clone(),
            halign: HAlign::Center,
            valign: VAlign::Bottom,
        });
        handles.push(add_on(s, &layer, kind, Vec::new())?.hex());
    }
    Ok(json!({ "stations": marks.iter().map(|&m| format_station(m)).collect::<Vec<_>>(), "handles": handles }))
}

/// Text reads left to right: a label turned more than a quarter turn is flipped.
fn normalize_text_angle(a: f64) -> f64 {
    let a = a.rem_euclid(std::f64::consts::TAU);
    if a > std::f64::consts::FRAC_PI_2 && a <= 3.0 * std::f64::consts::FRAC_PI_2 {
        (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
    } else {
        a
    }
}

pub(super) fn run_locate(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("alignlocate", s, p)?;
    let (a, _) = alignment_of("alignlocate", s, h)?;
    if let Some(v) = p.get("point") {
        let q = point_value(v).ok_or_else(|| bad("alignlocate", "`point` must be [x, y]"))?;
        let so = a.station_offset(q).ok_or_else(|| bad("alignlocate", "that point cannot be placed on the alignment"))?;
        return Ok(json!({ "station": so.station, "stationText": format_station(so.station), "offset": so.offset, "nearest": vec2_json(so.point) }));
    }
    let station = f64_req("alignlocate", p, "station")?;
    let offset = opt_f64(p, "offset", 0.0);
    let f = a.frame(station).ok_or_else(|| {
        bad(
            "alignlocate",
            format!(
                "station {} is outside the alignment ({} to {})",
                format_station(station),
                format_station(a.start_station),
                format_station(a.end_station())
            ),
        )
    })?;
    let at = a.offset_point(station, offset).ok_or_else(|| bad("alignlocate", "that offset is not valid"))?;
    Ok(json!({ "point": vec2_json(at), "headingDegrees": f.heading.to_degrees().rem_euclid(360.0), "curvature": f.curvature }))
}

// ---------- profiles ----------

fn pvis_param(p: &Value) -> Result<Vec<Pvi>> {
    let list = p
        .get("pvis")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("profileset", "`pvis` ([[station, elevation, curve?, length or radius?]…]) is required"))?;
    if list.len() > MAX_INPUT / 8 {
        return Err(bad("profileset", "too many points"));
    }
    list.iter()
        .map(|v| {
            one_pvi(v).ok_or_else(|| bad("profileset", format!("{v} is not [station, elevation, \"parabola\"|\"circular\"?, length or radius?]")))
        })
        .collect()
}

fn one_pvi(v: &Value) -> Option<Pvi> {
    let a = v.as_array().filter(|a| a.len() >= 2 && a.len() <= 4)?;
    let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
    let curve = match a.get(2) {
        None | Some(Value::Null) => VCurve::None,
        Some(Value::String(k)) if k.eq_ignore_ascii_case("parabola") => VCurve::Parabola { length: n(3)? },
        Some(Value::String(k)) if k.eq_ignore_ascii_case("circular") => VCurve::Circular { radius: n(3)? },
        _ => return None,
    };
    Some(Pvi { station: n(0)?, elevation: n(1)?, curve })
}

pub(super) fn run_profileset(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("profileset", s, p)?;
    let (a, mut profiles) = alignment_of("profileset", s, h)?;
    let name = str_param(p, "name").unwrap_or("Profile");
    let profile = Profile::new(name, pvis_param(p)?).map_err(|e| civil("profileset", e))?;
    let summary =
        json!({ "name": profile.name, "stations": [profile.start_station(), profile.end_station()], "curves": profile.curve_infos().len() });
    match profiles.iter_mut().find(|q| q.name == name) {
        Some(slot) => *slot = profile,
        None => profiles.push(profile),
    }
    store(s, h, &a, &profiles)?;
    Ok(summary)
}

pub(super) fn profile_of(cmd: &str, s: &Session, p: &Value, h: Handle) -> Result<Profile> {
    let (_, profiles) = alignment_of(cmd, s, h)?;
    match str_param(p, "name") {
        Some(n) => profiles.into_iter().find(|q| q.name == n).ok_or_else(|| bad(cmd, format!("the alignment has no profile named \"{n}\""))),
        None => profiles.into_iter().next().ok_or_else(|| bad(cmd, "the alignment has no profile: define one with PROFILESET")),
    }
}

pub(super) fn run_profileelev(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("profileelev", s, p)?;
    let pr = profile_of("profileelev", s, p, h)?;
    let curves: Vec<Value> = pr
        .curve_infos()
        .iter()
        .map(|c| json!({ "bvc": c.bvc_station, "evc": c.evc_station, "k": c.k, "gradeIn": c.grade_in, "gradeOut": c.grade_out }))
        .collect();
    let extremes: Vec<Value> = pr
        .extremes()
        .iter()
        .map(|e| json!({ "station": e.station, "elevation": e.elevation, "kind": if e.high { "high" } else { "low" } }))
        .collect();
    if p.get("step").is_some() {
        let step = positive("profileelev", p, "step")?;
        let n = ((pr.end_station() - pr.start_station()) / step).ceil();
        if n > 100_000.0 {
            return Err(bad("profileelev", "that step makes more than 100000 samples"));
        }
        let mut samples = Vec::new();
        for i in 0..=(n as usize) {
            let st = (pr.start_station() + step * i as f64).min(pr.end_station());
            samples.push(json!({ "station": st, "elevation": pr.elevation(st), "grade": pr.grade(st) }));
        }
        return Ok(json!({ "samples": samples, "curves": curves, "extremes": extremes }));
    }
    let st = f64_req("profileelev", p, "station")?;
    let z = pr.elevation(st).ok_or_else(|| {
        bad(
            "profileelev",
            format!(
                "station {} is outside the profile ({} to {})",
                format_station(st),
                format_station(pr.start_station()),
                format_station(pr.end_station())
            ),
        )
    })?;
    Ok(json!({ "elevation": z, "grade": pr.grade(st), "curves": curves, "extremes": extremes }))
}

fn run_ground(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("profileground", s, p)?;
    let (a, _) = alignment_of("profileground", s, h)?;
    let tin = surface_param("profileground", s, p, "surface")?;
    let step = if p.get("step").is_some() { positive("profileground", p, "step")? } else { 10.0 };
    let g = ground_profile(&tin, &a, step).map_err(|e| civil("profileground", e))?;
    Ok(json!({ "samples": g.iter().map(|q| json!({ "station": q.station, "elevation": q.elevation })).collect::<Vec<_>>() }))
}

fn run_section(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("crosssection", s, p)?;
    let (a, _) = alignment_of("crosssection", s, h)?;
    let tin = surface_param("crosssection", s, p, "surface")?;
    let step = if p.get("step").is_some() { positive("crosssection", p, "step")? } else { 1.0 };
    let sec = cross_section(&tin, &a, f64_req("crosssection", p, "station")?, opt_f64(p, "left", 20.0), opt_f64(p, "right", 20.0), step)
        .map_err(|e| civil("crosssection", e))?;
    Ok(json!({ "samples": sec.iter().map(|q| json!({ "offset": q.offset, "elevation": q.elevation })).collect::<Vec<_>>() }))
}

/// Every alignment drawn in the current space: its polyline's handle, layer and definition.
pub(super) fn all_alignments(s: &Session) -> Result<Vec<(Handle, Alignment, Vec<Profile>)>> {
    let found = scan(s, |h, _, k| matches!(k, EntityKind::LwPolyline(_)).then_some(h))?;
    let d = s.doc()?;
    Ok(found
        .into_iter()
        .filter_map(|h| {
            let e = d.entity(h)?;
            decode(&e.common.xdata)?.ok().map(|(a, p)| (h, a, p))
        })
        .collect())
}
