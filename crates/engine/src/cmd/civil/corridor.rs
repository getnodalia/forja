// SPDX-License-Identifier: MIT OR Apache-2.0
//! Corridors: CORRIDOR (an assembly built along an alignment and profile, with daylighting and
//! earthwork), SUPERELEVATION, CORRIDORSECTIONS (section views) and DESIGNCHECK (design criteria).

use forja_civil::corridor::{
    Assembly, DaylightSpec, DaylightStatus, Options, Section, Sub, SuperEntry, SuperSettings, SuperTable, auto_super, build,
};
use forja_civil::{Alignment, Element, Profile, Tin};
use forja_doc::{EntityKind, HAlign, Handle, LwPolyline, Polyline3d, Text, VAlign};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Map, Value, json};

use super::align::{alignment_of, handle_param, profile_of, store_with, super_of};
use super::{
    CommandSpec, MAX_INPUT, Result, SURFACE_LAYER, Session, add_on, ask, bad, civil, format_station, layer_param, opt_f64, positive, tin_on_layer,
};
use crate::cmd::{bool_or, str_param};

/// Rows of the volume table a command returns.
const MAX_ROWS: usize = 500;
/// Section views one command draws.
const MAX_VIEWS: usize = 400;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("corridor", "Create Corridor", run_corridor)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::CORRIDOR))))
            .menu(&["Civil", "Corridor", "Create Corridor"])
            .params("{handle?, profile?, assembly: {left?: [part…], right?: [part…], subs?: [part…] (both sides)}, surface?: existing ground layer (default C-TOPO-TIN, needed by a daylight part), from?, to?, step?: 20, groundStep?: 0.5, superelevation?: true, draw?: [\"features\",\"surface\"], layer?: C-ROAD (feature lines go on <layer>-<code>), surfaceLayer?: C-ROAD-TIN} → {sections, stations, cut, fill, net, incomplete, incompleteStations, daylight, volumes, featureLines, faces}; a part is {type:\"lane\"|\"shoulder\"|\"slope\", code?, width, slope?: -0.02, follow?} (slope: rise over run going outward; follow: take the superelevation), {type:\"step\", code?, dx?: 0, dz} (a kerb) or {type:\"daylight\", code?, cut?: 3, fill?: 3, maxWidth?: 100} (last)"),
        CommandSpec::new("superelevation", "Superelevation", run_super)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::SUPERELEVATION))))
            .menu(&["Civil", "Corridor", "Superelevation"])
            .params("{handle?, normal?: 0.02, full: 0.06, runoff?: (default the spiral length), tangentFraction?: 0.7, flatRadius?: no limit} → {entries, curves}: lane slopes along the alignment for every circular curve, stored on the alignment; or {handle?, table: [[station, left, right]…]}; or {handle?, clear: true}"),
        CommandSpec::new("corridorsections", "Section Views", run_views)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::CORRIDORSECTIONS))))
            .menu(&["Civil", "Corridor", "Section Views"])
            .params("{same inputs as CORRIDOR, stations?: [station…] (else every section, at most 400), origin?: [x,y] (default below the alignment), columns?: 4, hScale?: 1, vScale?: 1, gap?: 8, textHeight?, layer?: C-ROAD-SECT} → {views, handles}: ground and finished-grade lines, the centre line and cut and fill areas, one frame per station"),
        CommandSpec::new("designcheck", "Check Design Criteria", run_check)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::DESIGNCHECK))))
            .menu(&["Civil", "Alignment", "Check Design Criteria"])
            .params("{handle?, profile?, minRadius?, minSpiral?, minTangent?, maxGrade? (0.08 is 8 %), minKCrest?, minKSag?, minCurveLength?} → {ok, issues: [{kind, station, value, limit, message}]}: only the limits you give are checked")
            .noundo(),
    ]
}

// ---------- reading the inputs ----------

fn parts(cmd: &str, v: &Value, what: &str) -> Result<Vec<Sub>> {
    let list = v.as_array().ok_or_else(|| bad(cmd, format!("`{what}` must be a list of parts")))?;
    list.iter().map(|x| part(cmd, x)).collect()
}

fn num(cmd: &str, o: &Map<String, Value>, key: &str, default: Option<f64>) -> Result<f64> {
    match o.get(key) {
        None | Some(Value::Null) => default.ok_or_else(|| bad(cmd, format!("a part needs `{key}`"))),
        Some(v) => v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}`: {v} is not a number"))),
    }
}

fn part(cmd: &str, v: &Value) -> Result<Sub> {
    let o = v.as_object().ok_or_else(|| bad(cmd, format!("{v} is not a part: use {{type, width, slope}}")))?;
    let kind = o.get("type").and_then(Value::as_str).unwrap_or("slope").to_ascii_lowercase();
    let code = |d: &str| o.get("code").and_then(Value::as_str).unwrap_or(d).to_string();
    match kind.as_str() {
        "lane" | "shoulder" | "slope" => {
            let (d, follow) = match kind.as_str() {
                "lane" => ("LANE", true),
                "shoulder" => ("SHLD", false),
                _ => ("SLOPE", false),
            };
            Ok(Sub::Slope {
                code: code(d),
                width: num(cmd, o, "width", None)?,
                slope: num(cmd, o, "slope", Some(-0.02))?,
                follow: o.get("follow").and_then(Value::as_bool).unwrap_or(follow),
            })
        }
        "step" | "kerb" | "curb" => Ok(Sub::Step { code: code("STEP"), dx: num(cmd, o, "dx", Some(0.0))?, dz: num(cmd, o, "dz", None)? }),
        "daylight" => Ok(Sub::Daylight(DaylightSpec {
            code: code("DAYLIGHT"),
            cut: num(cmd, o, "cut", Some(3.0))?,
            fill: num(cmd, o, "fill", Some(3.0))?,
            max_width: num(cmd, o, "maxWidth", Some(100.0))?,
        })),
        other => Err(bad(cmd, format!("`type` \"{other}\" is not lane, shoulder, slope, step or daylight"))),
    }
}

fn assembly_param(cmd: &str, p: &Value) -> Result<Assembly> {
    let a = p.get("assembly").ok_or_else(|| bad(cmd, "`assembly` ({left, right} or {subs}) is required"))?;
    let name = a.get("name").and_then(Value::as_str).unwrap_or("Assembly");
    let (left, right) = match (a.get("subs"), a.get("left"), a.get("right")) {
        (Some(both), _, _) => (parts(cmd, both, "subs")?, parts(cmd, both, "subs")?),
        (None, l, r) => {
            (l.map(|v| parts(cmd, v, "left")).transpose()?.unwrap_or_default(), r.map(|v| parts(cmd, v, "right")).transpose()?.unwrap_or_default())
        }
    };
    Assembly::new(name, left, right).map_err(|e| civil(cmd, e))
}

struct Inputs {
    handle: Handle,
    alignment: Alignment,
    profile: Profile,
    assembly: Assembly,
    sup: Option<SuperTable>,
    ground: Option<Tin>,
}

fn inputs(cmd: &str, s: &Session, p: &Value) -> Result<Inputs> {
    let handle = handle_param(cmd, s, p)?;
    let (alignment, _) = alignment_of(cmd, s, handle)?;
    let profile = named_profile(cmd, s, p, handle)?;
    let assembly = assembly_param(cmd, p)?;
    let sup = if bool_or(p, "superelevation", true) { s.doc()?.entity(handle).and_then(|e| super_of(&e.common.xdata)) } else { None };
    let ground = match str_param(p, "surface") {
        Some(_) => Some(tin_on_layer(cmd, s, &layer_param(cmd, p, "surface", SURFACE_LAYER)?)?),
        None => tin_on_layer(cmd, s, SURFACE_LAYER).ok(),
    };
    Ok(Inputs { handle, alignment, profile, assembly, sup, ground })
}

/// The profile named by `profile` (the first one when none is named).
fn named_profile(cmd: &str, s: &Session, p: &Value, h: Handle) -> Result<Profile> {
    let q = match str_param(p, "profile") {
        Some(n) => json!({ "name": n }),
        None => json!({}),
    };
    profile_of(cmd, s, &q, h)
}

fn options(cmd: &str, p: &Value) -> Result<Options> {
    let mut o = Options::default();
    if p.get("step").is_some() {
        o.step = positive(cmd, p, "step")?;
    }
    if p.get("groundStep").is_some() {
        o.ground_step = positive(cmd, p, "groundStep")?;
    }
    let station = |key: &str| -> Result<Option<f64>> {
        match p.get(key).filter(|v| !v.is_null()) {
            None => Ok(None),
            Some(v) => v.as_f64().filter(|f| f.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a station"))),
        }
    };
    o.from = station("from")?;
    o.to = station("to")?;
    Ok(o)
}

// ---------- CORRIDOR ----------

pub(super) fn run_corridor(s: &mut Session, p: &Value) -> Result<Value> {
    let i = inputs("corridor", s, p)?;
    let c = build(&i.alignment, &i.profile, &i.assembly, i.sup.as_ref(), i.ground.as_ref(), &options("corridor", p)?)
        .map_err(|e| civil("corridor", e))?;
    let draw: Vec<String> = match p.get("draw") {
        None | Some(Value::Null) => vec!["features".into(), "surface".into()],
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_ascii_lowercase)).collect(),
        Some(_) => return Err(bad("corridor", "`draw` must be a list: \"features\", \"surface\"")),
    };
    let prefix = layer_param("corridor", p, "layer", "C-ROAD")?;
    let surf_layer = layer_param("corridor", p, "surfaceLayer", "C-ROAD-TIN")?;
    let mut feature_lines = Vec::new();
    if draw.iter().any(|d| d == "features") {
        for fl in c.feature_lines(&i.alignment) {
            if fl.points.len() < 2 {
                continue;
            }
            let layer = format!("{prefix}-{}", fl.code);
            let h = add_on(s, &layer, EntityKind::Polyline3d(Polyline3d { points: fl.points, closed: false }), Vec::new())?;
            feature_lines.push(json!({ "code": fl.code, "layer": layer, "handle": h.hex() }));
        }
    }
    let mut faces = 0usize;
    if draw.iter().any(|d| d == "surface") {
        let (points, tris) = c.mesh(&i.alignment).map_err(|e| civil("corridor", e))?;
        for t in tris {
            let g = |k: u32| points.get(k as usize).copied();
            let (Some(a), Some(b), Some(cc)) = (g(t[0]), g(t[1]), g(t[2])) else { continue };
            add_on(s, &surf_layer, EntityKind::Face3d(forja_doc::Face3d { corners: [a, b, cc, cc], hidden_edges: 0 }), Vec::new())?;
            faces += 1;
        }
    }
    let count = |f: fn(&Section) -> DaylightStatus, st: DaylightStatus| c.sections.iter().filter(|x| f(x) == st).count();
    let daylight = |f: fn(&Section) -> DaylightStatus| json!({ "found": count(f, DaylightStatus::Found), "tooWide": count(f, DaylightStatus::TooWide), "outsideSurface": count(f, DaylightStatus::OutsideSurface) });
    let rows: Vec<Value> = c.volumes.iter().take(MAX_ROWS).map(|v| json!({ "from": v.from, "to": v.to, "cut": v.cut, "fill": v.fill })).collect();
    Ok(json!({
        "alignment": i.handle.hex(),
        "sections": c.sections.len(),
        "stations": [c.sections.first().map(|x| x.station), c.sections.last().map(|x| x.station)],
        "cut": c.cut, "fill": c.fill, "net": c.cut - c.fill,
        "incomplete": c.incomplete,
        "incompleteStations": c.sections.iter().filter(|x| !x.complete).take(MAX_ROWS).map(|x| x.station).collect::<Vec<_>>(),
        "superelevation": i.sup.is_some(),
        "daylight": { "left": daylight(|x| x.left), "right": daylight(|x| x.right) },
        "volumes": rows,
        "volumesTruncated": c.volumes.len() > MAX_ROWS,
        "featureLines": feature_lines,
        "faces": faces,
    }))
}

// ---------- SUPERELEVATION ----------

pub(super) fn run_super(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("superelevation", s, p)?;
    let (a, profiles) = alignment_of("superelevation", s, h)?;
    if bool_or(p, "clear", false) {
        store_with(s, h, &a, &profiles, None)?;
        return Ok(json!({ "entries": 0 }));
    }
    let table = if let Some(rows) = p.get("table") {
        let list = rows.as_array().ok_or_else(|| bad("superelevation", "`table` must be [[station, left, right]…]"))?;
        if list.len() > MAX_INPUT / 8 {
            return Err(bad("superelevation", "too many rows"));
        }
        let entries = list
            .iter()
            .map(|r| {
                let a = r.as_array().filter(|a| a.len() == 3)?;
                let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
                Some(SuperEntry { station: n(0)?, left: n(1)?, right: n(2)? })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| bad("superelevation", "each row must be [station, left, right] with numbers"))?;
        SuperTable::new(entries).map_err(|e| civil("superelevation", e))?
    } else {
        let full = positive("superelevation", p, "full")?;
        let set = SuperSettings {
            normal: opt_f64(p, "normal", 0.02),
            full,
            runoff: p.get("runoff").filter(|v| !v.is_null()).map(|_| positive("superelevation", p, "runoff")).transpose()?,
            tangent_fraction: opt_f64(p, "tangentFraction", 0.7),
            flat_radius: if p.get("flatRadius").is_some() { positive("superelevation", p, "flatRadius")? } else { f64::MAX },
        };
        auto_super(&a, &set).map_err(|e| civil("superelevation", e))?
    };
    let curves = a.elements().iter().filter(|e| matches!(e, Element::Arc { .. })).count();
    store_with(s, h, &a, &profiles, Some(&table))?;
    let rows: Vec<Value> = table.entries().iter().take(MAX_ROWS).map(|e| json!({ "station": e.station, "left": e.left, "right": e.right })).collect();
    Ok(json!({ "entries": table.entries().len(), "curves": curves, "table": rows }))
}

// ---------- CORRIDORSECTIONS ----------

pub(super) fn run_views(s: &mut Session, p: &Value) -> Result<Value> {
    let i = inputs("corridorsections", s, p)?;
    let c = build(&i.alignment, &i.profile, &i.assembly, i.sup.as_ref(), i.ground.as_ref(), &options("corridorsections", p)?)
        .map_err(|e| civil("corridorsections", e))?;
    let wanted: Option<Vec<f64>> = match p.get("stations").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(
            v.as_array()
                .ok_or_else(|| bad("corridorsections", "`stations` must be a list of numbers"))?
                .iter()
                .map(|x| x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| bad("corridorsections", format!("{x} is not a station"))))
                .collect::<Result<_>>()?,
        ),
    };
    let chosen: Vec<&Section> = match &wanted {
        Some(w) => w.iter().filter_map(|&st| c.sections.iter().min_by(|a, b| (a.station - st).abs().total_cmp(&(b.station - st).abs()))).collect(),
        None => c.sections.iter().collect(),
    };
    if chosen.len() > MAX_VIEWS {
        return Err(bad(
            "corridorsections",
            format!("{} section views is too many (the limit is {MAX_VIEWS}): name `stations` or widen `step`", chosen.len()),
        ));
    }
    if chosen.is_empty() {
        return Err(bad("corridorsections", "there are no sections to draw"));
    }
    let (mut omin, mut omax, mut zmin, mut zmax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for sec in &chosen {
        for (o, z) in sec.points.iter().map(|q| (q.offset, q.z)).chain(sec.ground.iter().copied()) {
            omin = omin.min(o);
            omax = omax.max(o);
            zmin = zmin.min(z);
            zmax = zmax.max(z);
        }
    }
    let (hs, vs) = (positive_or(p, "hScale", 1.0)?, positive_or(p, "vScale", 1.0)?);
    let gap = opt_f64(p, "gap", 8.0).max(0.0);
    let columns = (opt_f64(p, "columns", 4.0).clamp(1.0, 50.0)) as usize;
    let (w, h) = ((omax - omin).max(1e-6) * hs, (zmax - zmin).max(1e-6) * vs);
    let th = if p.get("textHeight").is_some() { positive("corridorsections", p, "textHeight")? } else { (w.max(h) / 25.0).max(1e-6) };
    let origin = match p.get("origin") {
        Some(v) => crate::cmd::point_value(v).ok_or_else(|| bad("corridorsections", "`origin` must be [x, y]"))?,
        None => {
            let pts = i.alignment.polyline(0.5);
            let lo = pts.iter().map(|q| q.p.y).fold(f64::MAX, f64::min);
            let x0 = pts.iter().map(|q| q.p.x).fold(f64::MAX, f64::min);
            Vec2::new(if x0.is_finite() { x0 } else { 0.0 }, if lo.is_finite() { lo - 3.0 * th - gap } else { 0.0 })
        }
    };
    let prefix = layer_param("corridorsections", p, "layer", "C-ROAD-SECT")?;
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let mut handles = Vec::new();
    for (k, sec) in chosen.iter().enumerate() {
        let (col, row) = (k % columns, k / columns);
        let x0 = origin.x + col as f64 * (w + gap);
        let y0 = origin.y - (row as f64 + 1.0) * (h + gap + 3.0 * th);
        let map = |o: f64, z: f64| Vec2::new(x0 + (o - omin) * hs, y0 + (z - zmin) * vs);
        let line = |pts: Vec<Vec2>, closed: bool| {
            EntityKind::LwPolyline(LwPolyline {
                vertices: pts.into_iter().map(|q| PolyVertex::with_bulge(q, 0.0)).collect(),
                closed,
                const_width: 0.0,
                elevation: 0.0,
                plinegen: false,
            })
        };
        let frame = vec![map(omin, zmin), map(omax, zmin), map(omax, zmax), map(omin, zmax)];
        handles.push(add_on(s, &format!("{prefix}-FRAME"), line(frame, true), Vec::new())?.hex());
        if sec.ground.len() >= 2 {
            let g = sec.ground.iter().map(|&(o, z)| map(o, z)).collect();
            handles.push(add_on(s, &format!("{prefix}-GND"), line(g, false), Vec::new())?.hex());
        }
        let d = sec.points.iter().map(|q| map(q.offset, q.z)).collect();
        handles.push(add_on(s, &format!("{prefix}-DSGN"), line(d, false), Vec::new())?.hex());
        let cl = vec![map(0.0, zmin), map(0.0, zmax)];
        handles.push(add_on(s, &format!("{prefix}-CL"), line(cl, false), Vec::new())?.hex());
        for (txt, dy) in [(format!("STA {}", format_station(sec.station)), 0.8), (format!("CUT {:.2}   FILL {:.2}", sec.cut, sec.fill), -0.8)] {
            let at = Vec3::new(x0, y0 + h + th * (1.0 + dy), 0.0);
            let kind = EntityKind::Text(Text {
                insert: at,
                align_pt: Some(at),
                height: th,
                value: txt,
                rotation: 0.0,
                width_factor: 1.0,
                oblique: 0.0,
                style: style.clone(),
                halign: HAlign::Left,
                valign: VAlign::Bottom,
            });
            handles.push(add_on(s, &format!("{prefix}-TEXT"), kind, Vec::new())?.hex());
        }
    }
    Ok(json!({ "views": chosen.len(), "handles": handles, "cut": c.cut, "fill": c.fill }))
}

fn positive_or(p: &Value, key: &str, default: f64) -> Result<f64> {
    if p.get(key).is_some() { positive("corridorsections", p, key) } else { Ok(default) }
}

// ---------- DESIGNCHECK ----------

fn limit(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(_) => positive(cmd, p, key).map(Some),
    }
}

pub(super) fn run_check(s: &mut Session, p: &Value) -> Result<Value> {
    let h = handle_param("designcheck", s, p)?;
    let (a, profiles) = alignment_of("designcheck", s, h)?;
    let (min_radius, min_spiral, min_tangent) =
        (limit("designcheck", p, "minRadius")?, limit("designcheck", p, "minSpiral")?, limit("designcheck", p, "minTangent")?);
    let (max_grade, min_k_crest, min_k_sag, min_curve) = (
        limit("designcheck", p, "maxGrade")?,
        limit("designcheck", p, "minKCrest")?,
        limit("designcheck", p, "minKSag")?,
        limit("designcheck", p, "minCurveLength")?,
    );
    let mut issues: Vec<Value> = Vec::new();
    let mut flag = |kind: &str, station: f64, value: f64, limit: f64, message: String| {
        issues.push(
            json!({ "kind": kind, "station": station, "stationText": format_station(station), "value": value, "limit": limit, "message": message }),
        );
    };
    let els = a.elements();
    let mut st = a.start_station;
    for (k, el) in els.iter().enumerate() {
        let len = el.length();
        match el {
            Element::Arc { start, center, .. } => {
                let r = start.dist(*center);
                if let Some(m) = min_radius.filter(|m| r < *m) {
                    flag("radius", st, r, m, format!("curve radius {r:.2} is below the minimum {m:.2}"));
                }
            }
            Element::Spiral { .. } => {
                if let Some(m) = min_spiral.filter(|m| len < *m) {
                    flag("spiral", st, len, m, format!("spiral length {len:.2} is below the minimum {m:.2}"));
                }
            }
            Element::Line { .. } if k > 0 && k + 1 < els.len() => {
                if let Some(m) = min_tangent.filter(|m| len < *m) {
                    flag("tangent", st, len, m, format!("tangent length {len:.2} between curves is below the minimum {m:.2}"));
                }
            }
            Element::Line { .. } => {}
        }
        st += len;
    }
    let profile = match str_param(p, "profile") {
        Some(_) => Some(named_profile("designcheck", s, p, h)?),
        None => profiles.into_iter().next(),
    };
    let have_profile = profile.is_some();
    if let Some(pr) = profile {
        let pv = pr.pvis();
        for w in pv.windows(2) {
            let g = (w[1].elevation - w[0].elevation) / (w[1].station - w[0].station);
            if let Some(m) = max_grade.filter(|m| g.abs() > *m + 1e-12) {
                flag("grade", w[0].station, g, m, format!("grade {:.2} % exceeds the maximum {:.2} %", g * 100.0, m * 100.0));
            }
        }
        for c in pr.curve_infos() {
            let crest = c.grade_in > c.grade_out;
            if let (Some(k), Some(m)) = (c.k, if crest { min_k_crest } else { min_k_sag })
                && k < m
            {
                flag("k", c.bvc_station, k, m, format!("{} curve K {k:.1} is below the minimum {m:.1}", if crest { "crest" } else { "sag" }));
            }
            let len = c.evc_station - c.bvc_station;
            if let Some(m) = min_curve.filter(|m| len < *m) {
                flag("curveLength", c.bvc_station, len, m, format!("vertical curve length {len:.2} is below the minimum {m:.2}"));
            }
        }
    } else if max_grade.is_some() || min_k_crest.is_some() || min_k_sag.is_some() || min_curve.is_some() {
        return Err(bad("designcheck", "the alignment has no profile to check: define one with PROFILESET"));
    }
    Ok(json!({ "ok": issues.is_empty(), "issues": issues, "profileChecked": have_profile }))
}

#[cfg(test)]
mod tests;
