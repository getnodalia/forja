// SPDX-License-Identifier: MIT OR Apache-2.0
//! How a building element lives in a drawing: drawn as plain geometry (a closed polyline, or a
//! circle for a round column) that carries its definition as extended data of the application
//! `FORJA_BIM`, so it survives DXF and DWG and other programs still see the outline.

use forja_bim::geometry::MAX_POLYGON_VERTICES;
use forja_bim::{Element, Form, Kind, Opening, OpeningKind, Profile, Swing};
use forja_doc::{Arc, Circle, EntityKind, Handle, Line, LwPolyline, RawTag, Space};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::super::bad;
use super::super::civil::add_on;
use crate::{Result, Session};

/// The extended-data application name.
pub const APP: &str = "FORJA_BIM";
const CHUNK: usize = 240;
/// DXF allows 16 KB of extended data per object; stay inside it.
pub const MAX_DEFINITION: usize = 16_000;

/// Metres in one drawing unit, from `$INSUNITS` (unitless drawings are taken as metres).
pub fn metres_per_unit(s: &Session) -> Result<f64> {
    let code = s.doc()?.header.i64("INSUNITS", 0);
    Ok(match code {
        0 | 6 => 1.0,
        1 => 0.0254,
        2 => 0.3048,
        3 => 1609.344,
        4 => 0.001,
        5 => 0.01,
        7 => 1000.0,
        8 => 2.54e-8,
        9 => 2.54e-5,
        10 => 0.9144,
        13 => 1.0e-6,
        14 => 0.1,
        15 => 10.0,
        16 => 100.0,
        other => {
            return Err(bad(
                "bim",
                format!(
                    "the drawing units ($INSUNITS = {other}) are not lengths a building uses; set INSUNITS to millimetres, centimetres, metres, inches or feet"
                ),
            ));
        }
    })
}

/// The default layer of an element kind.
pub fn layer_for(kind: Kind) -> &'static str {
    match kind {
        Kind::Wall => "A-WALL",
        Kind::Slab => "A-FLOR",
        Kind::Column => "S-COLS",
        Kind::Beam => "S-BEAM",
    }
}

fn opening_layer(kind: OpeningKind) -> &'static str {
    match kind {
        OpeningKind::Door => "A-DOOR",
        OpeningKind::Window => "A-GLAZ",
        OpeningKind::Void => "A-OPEN",
    }
}

fn pt(v: Vec2) -> Value {
    json!([v.x, v.y])
}

fn form_json(f: &Form) -> Value {
    match f {
        Form::Wall { path, thickness } => json!({ "t": "wall", "p": path.iter().map(|p| pt(*p)).collect::<Vec<_>>(), "w": thickness }),
        Form::Polygon { outline } => json!({ "t": "poly", "p": outline.iter().map(|p| pt(*p)).collect::<Vec<_>>() }),
        Form::Rect { center, width, depth, rotation } => json!({ "t": "rect", "c": pt(*center), "w": width, "d": depth, "r": rotation }),
        Form::Round { center, diameter } => json!({ "t": "round", "c": pt(*center), "d": diameter }),
        Form::Beam { from, to, width } => json!({ "t": "beam", "a": pt(*from), "b": pt(*to), "w": width }),
    }
}

/// The definition as the extended data to store on the drawn object.
pub fn encode(cmd: &str, e: &Element) -> Result<Vec<RawTag>> {
    let doc = json!({
        "v": 1, "k": e.kind.name(), "n": e.name, "m": e.material, "l": e.level, "z": e.z0, "h": e.height,
        "f": form_json(&e.form),
        "o": e.openings.iter().map(|o| json!({ "t": o.kind.name(), "n": o.name, "o": o.offset, "w": o.width, "h": o.height, "s": o.sill })).collect::<Vec<_>>(),
    });
    let chars: Vec<char> = doc.to_string().chars().collect();
    if chars.len() > MAX_DEFINITION {
        return Err(bad(
            cmd,
            format!(
                "the definition needs {} characters of extended data and one object holds {MAX_DEFINITION}: split it into several elements",
                chars.len()
            ),
        ));
    }
    let mut tags = vec![RawTag { code: 1001, value: APP.into() }];
    tags.extend(chars.chunks(CHUNK).map(|c| RawTag { code: 1000, value: c.iter().collect() }));
    Ok(tags)
}

fn range(xdata: &[RawTag]) -> Option<std::ops::Range<usize>> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let end = xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(xdata.len(), |k| start + 1 + k);
    Some(start..end)
}

/// `xdata` with this application's data replaced by `new`; other applications' data is kept.
pub fn merge(xdata: &[RawTag], new: Vec<RawTag>) -> Vec<RawTag> {
    let mut out = xdata.to_vec();
    if let Some(r) = range(xdata) {
        out.drain(r);
    }
    out.extend(new);
    out
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn point(v: &Value) -> Option<Vec2> {
    let a = v.as_array()?;
    if a.len() != 2 {
        return None;
    }
    Some(Vec2::new(num(a.first()?)?, num(a.get(1)?)?))
}

fn points(v: &Value) -> Option<Vec<Vec2>> {
    let a = v.as_array()?;
    if a.len() > MAX_POLYGON_VERTICES {
        return None;
    }
    a.iter().map(point).collect()
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn form_of(f: &Value) -> Option<Form> {
    let n = |k: &str| f.get(k).and_then(num);
    Some(match f.get("t")?.as_str()? {
        "wall" => Form::Wall { path: points(f.get("p")?)?, thickness: n("w")? },
        "poly" => Form::Polygon { outline: points(f.get("p")?)? },
        "rect" => Form::Rect { center: point(f.get("c")?)?, width: n("w")?, depth: n("d")?, rotation: n("r")? },
        "round" => Form::Round { center: point(f.get("c")?)?, diameter: n("d")? },
        "beam" => Form::Beam { from: point(f.get("a")?)?, to: point(f.get("b")?)?, width: n("w")? },
        _ => return None,
    })
}

/// The element stored in `xdata`, or `None` when there is none or it is damaged or invalid.
pub fn decode(xdata: &[RawTag]) -> Option<Element> {
    let r = range(xdata)?;
    let text_all: String = xdata.get(r.start + 1..r.end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    if text_all.len() > 4 * MAX_DEFINITION {
        return None;
    }
    let v: Value = serde_json::from_str(&text_all).ok()?;
    let mut e = Element::new(Kind::parse(v.get("k")?.as_str()?)?, form_of(v.get("f")?)?, num(v.get("z")?)?, num(v.get("h")?)?);
    e.name = text(&v, "n");
    e.material = text(&v, "m");
    e.level = text(&v, "l");
    for o in v.get("o")?.as_array()? {
        e.openings.push(Opening {
            kind: OpeningKind::parse(o.get("t")?.as_str()?)?,
            name: text(o, "n"),
            offset: num(o.get("o")?)?,
            width: num(o.get("w")?)?,
            height: num(o.get("h")?)?,
            sill: num(o.get("s")?)?,
        });
        if e.openings.len() > forja_bim::element::MAX_OPENINGS {
            return None;
        }
    }
    e.validate().ok()?;
    Some(e)
}

/// What is drawn for an element now.
enum Drawn {
    Poly { pts: Vec<Vec2>, z: f64 },
    Circle { c: Vec2, z: f64, r: f64 },
}

fn drawn_of(kind: &EntityKind) -> Option<Drawn> {
    match kind {
        EntityKind::LwPolyline(p) if p.vertices.iter().all(|v| v.bulge == 0.0) => {
            Some(Drawn::Poly { pts: p.vertices.iter().map(|v| v.p).collect(), z: p.elevation })
        }
        EntityKind::Circle(c) => Some(Drawn::Circle { c: Vec2::new(c.center.x, c.center.y), z: c.center.z, r: c.radius }),
        _ => None,
    }
}

/// The element moved to where its geometry is now, if the geometry is still its shape: moving
/// the object (MOVE, grips, ARRAY) follows; stretching, rotating or scaling it does not, because
/// the definition would no longer say what is drawn.
fn follow(mut e: Element, drawn: &Drawn) -> Option<Element> {
    let profile = e.profile().ok()?;
    let scale = |v: f64| 1.0f64.max(v.abs());
    let (d, dz, tol) = match (&profile, drawn) {
        (Profile::Polygon(exp), Drawn::Poly { pts, z }) => {
            if exp.len() != pts.len() || exp.is_empty() {
                return None;
            }
            let d = *pts.first()? - *exp.first()?;
            let big = exp.iter().fold(scale(d.x).max(scale(d.y)), |m, p| m.max(scale(p.x)).max(scale(p.y)));
            let tol = 1e-6 * big;
            if exp.iter().zip(pts).any(|(a, b)| (*b - *a - d).len() > tol) {
                return None;
            }
            (d, z - e.z0, tol)
        }
        (Profile::Circle { center, radius }, Drawn::Circle { c, z, r }) => {
            let d = *c - *center;
            let tol = 1e-6 * scale(center.x).max(scale(center.y)).max(scale(d.x)).max(scale(d.y)).max(scale(*radius));
            if (r - radius).abs() > tol {
                return None;
            }
            (d, z - e.z0, tol)
        }
        _ => return None,
    };
    if d.len() > tol || dz.abs() > tol {
        e.translate(d.x, d.y, dz);
    }
    Some(e)
}

/// An element found in the drawing.
pub struct Found {
    pub handle: Handle,
    pub element: Element,
}

/// The elements of the current space: those whose geometry still matches their definition, and
/// the handles of those that do not (edited by stretching, rotating or scaling).
pub fn scan(s: &Session, layer: Option<&str>, level: Option<&str>, selected: &[Handle]) -> Result<(Vec<Found>, Vec<Handle>)> {
    let d = s.doc()?;
    let space: Space = s.space();
    let (mut found, mut stale) = (Vec::new(), Vec::new());
    let Some(store) = d.space(&space) else { return Ok((found, stale)) };
    for e in store.iter() {
        if !selected.is_empty() && !selected.contains(&e.handle) {
            continue;
        }
        if layer.is_some_and(|l| !e.common.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        let Some(def) = decode(&e.common.xdata) else { continue };
        if level.is_some_and(|l| !def.level.eq_ignore_ascii_case(l)) {
            continue;
        }
        match drawn_of(&e.kind).and_then(|dr| follow(def, &dr)) {
            Some(element) => found.push(Found { handle: e.handle, element }),
            None => stale.push(e.handle),
        }
    }
    Ok((found, stale))
}

/// The element drawn as handle `h`.
pub fn load(cmd: &str, s: &Session, h: Handle) -> Result<Element> {
    let e = s.doc()?.entity(h).ok_or_else(|| bad(cmd, "that object does not exist"))?.clone();
    let def = decode(&e.common.xdata).ok_or_else(|| bad(cmd, "that object is not a BIM element (WALL, SLAB, COLUMN or BEAM)"))?;
    drawn_of(&e.kind).and_then(|dr| follow(def, &dr)).ok_or_else(|| {
        bad(cmd, "that element was stretched, rotated or scaled after it was made, so its definition no longer matches what is drawn: draw it again")
    })
}

fn profile_kind(e: &Element) -> Result<EntityKind> {
    Ok(match e.profile().map_err(|x| bad("bim", x.to_string()))? {
        Profile::Polygon(pts) => EntityKind::LwPolyline(LwPolyline {
            vertices: pts.into_iter().map(PolyVertex::new).collect(),
            closed: true,
            const_width: 0.0,
            elevation: e.z0,
            plinegen: false,
        }),
        Profile::Circle { center, radius } => EntityKind::Circle(Circle { center: Vec3::new(center.x, center.y, e.z0), radius }),
    })
}

/// Draw `e` on `layer` (the kind's usual layer by default), carrying its definition.
pub fn draw(s: &mut Session, cmd: &str, e: &Element, layer: Option<&str>) -> Result<Handle> {
    let tags = encode(cmd, e)?;
    add_on(s, layer.unwrap_or_else(|| layer_for(e.kind)), profile_kind(e)?, tags)
}

/// Draw the footprint of an opening of wall `e` as a plain closed polyline.
pub fn draw_opening(s: &mut Session, e: &Element, o: &Opening, layer: Option<&str>) -> Result<Handle> {
    let outline = e.opening_footprint(o).ok_or_else(|| bad("opening", "the opening has no place on the wall"))?;
    let kind = EntityKind::LwPolyline(LwPolyline {
        vertices: outline.into_iter().map(PolyVertex::new).collect(),
        closed: true,
        const_width: 0.0,
        elevation: e.z0 + o.sill,
        plinegen: false,
    });
    add_on(s, layer.unwrap_or_else(|| opening_layer(o.kind)), kind, Vec::new())
}

/// Draw what a plan shows in an opening: a door's leaf and the arc it sweeps, a window's glass.
pub fn draw_symbol(s: &mut Session, e: &Element, o: &Opening, swing: Swing, layer: Option<&str>) -> Result<Vec<Handle>> {
    let z = e.z0 + o.sill;
    let at = |p: Vec2| Vec3::new(p.x, p.y, z);
    let kinds = match o.kind {
        OpeningKind::Door => {
            let d = e.door_symbol(o, swing).ok_or_else(|| bad("opening", "the door has no place on the wall"))?;
            vec![
                EntityKind::Line(Line { a: at(d.hinge), b: at(d.leaf_end) }),
                EntityKind::Arc(Arc { center: at(d.hinge), radius: o.width, start: d.start, end: d.end }),
            ]
        }
        OpeningKind::Window => {
            let (a, b) = e.glass_line(o).ok_or_else(|| bad("opening", "the window has no place on the wall"))?;
            vec![EntityKind::Line(Line { a: at(a), b: at(b) })]
        }
        OpeningKind::Void => Vec::new(),
    };
    let layer = layer.unwrap_or_else(|| opening_layer(o.kind));
    kinds.into_iter().map(|k| add_on(s, layer, k, Vec::new())).collect()
}

/// Replace the definition stored on `h` (and move the object's own geometry to match).
pub fn store(s: &mut Session, cmd: &str, h: Handle, e: &Element) -> Result<()> {
    let tags = encode(cmd, e)?;
    let kind = profile_kind(e)?;
    s.doc_mut()?.modify_entity(h, |x| {
        x.common.xdata = merge(&x.common.xdata, tags);
        x.kind = kind;
    })?;
    Ok(())
}
