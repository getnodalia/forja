// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading IFC: walls, slabs, columns and beams whose body is a vertical extrusion of a plan
//! profile (what architects' tools write for straight walls, floors and posts). Anything else is
//! counted in the warnings, never silently dropped.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use forja_geom::Vec2;

use super::{MAX_ELEMENTS, UNASSIGNED_LEVEL};

mod mesh;
use crate::element::{Element, Form, Kind, Opening, OpeningKind};
use crate::error::{Error, Result};
use crate::geometry::signed_area;
use crate::mesh::Mesh;
use crate::step::{Entity, StepFile, Value, parse};

/// What a file held.
#[derive(Debug, Default)]
pub struct Imported {
    pub elements: Vec<Element>,
    /// Parts whose body is a triangle mesh, kept as they came.
    pub meshes: Vec<Mesh>,
    /// What was left out or approximated, one line each.
    pub warnings: Vec<String>,
    pub project: String,
    /// The `FILE_SCHEMA`, such as `IFC4`.
    pub schema: String,
}

/// A rigid transform: `p ↦ o + x·p₀ + y·p₁ + z·p₂`.
#[derive(Clone, Copy, Debug)]
struct Xf {
    o: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    z: [f64; 3],
}

const IDENTITY: Xf = Xf { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

impl Xf {
    fn rotate(&self, v: [f64; 3]) -> [f64; 3] {
        [
            self.x[0] * v[0] + self.y[0] * v[1] + self.z[0] * v[2],
            self.x[1] * v[0] + self.y[1] * v[1] + self.z[1] * v[2],
            self.x[2] * v[0] + self.y[2] * v[1] + self.z[2] * v[2],
        ]
    }

    fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let r = self.rotate(p);
        [self.o[0] + r[0], self.o[1] + r[1], self.o[2] + r[2]]
    }

    /// `self` first, then `parent`.
    fn then(&self, parent: &Xf) -> Xf {
        Xf { o: parent.apply(self.o), x: parent.rotate(self.x), y: parent.rotate(self.y), z: parent.rotate(self.z) }
    }
}

fn coords(file: &StepFile, v: &Value) -> Option<Vec<f64>> {
    let e = file.target(v)?;
    e.arg(0).as_list()?.iter().map(Value::as_f64).collect()
}

fn point3(file: &StepFile, v: &Value) -> Option<[f64; 3]> {
    let c = coords(file, v)?;
    Some([*c.first()?, *c.get(1)?, c.get(2).copied().unwrap_or(0.0)])
}

fn axis3(file: &StepFile, id: &Value) -> Option<Xf> {
    let e = file.target(id)?;
    let o = point3(file, e.arg(0))?;
    let z = match file.target(e.arg(1)) {
        Some(_) => unit(point3(file, e.arg(1))?)?,
        None => [0.0, 0.0, 1.0],
    };
    let r = match file.target(e.arg(2)) {
        Some(_) => point3(file, e.arg(2))?,
        None => [1.0, 0.0, 0.0],
    };
    let k = dot(r, z);
    let x = unit([r[0] - k * z[0], r[1] - k * z[1], r[2] - k * z[2]]).or_else(|| unit(cross([0.0, 1.0, 0.0], z)))?;
    let y = cross(z, x);
    Some(Xf { o, x, y, z })
}

fn axis2(file: &StepFile, id: &Value) -> Option<Xf> {
    let e = file.target(id)?;
    let c = coords(file, e.arg(0))?;
    let o = [*c.first()?, *c.get(1)?, 0.0];
    let r = match file.target(e.arg(1)) {
        Some(_) => coords(file, e.arg(1))?,
        None => vec![1.0, 0.0],
    };
    let x = unit([*r.first()?, *r.get(1)?, 0.0])?;
    Some(Xf { o, x, y: [-x[1], x[0], 0.0], z: [0.0, 0.0, 1.0] })
}

fn placement(file: &StepFile, id: &Value, depth: usize) -> Option<Xf> {
    if depth > 64 {
        return None;
    }
    let Some(e) = file.target(id) else { return Some(IDENTITY) };
    if e.name != "IFCLOCALPLACEMENT" {
        return None;
    }
    let rel = if matches!(e.arg(1), Value::Null) { IDENTITY } else { axis3(file, e.arg(1))? };
    let parent = if matches!(e.arg(0), Value::Null) { IDENTITY } else { placement(file, e.arg(0), depth + 1)? };
    Some(rel.then(&parent))
}

/// Metres per length unit the file uses.
fn length_unit(file: &StepFile) -> f64 {
    let prefix = |v: &Value| match v.as_enum() {
        Some("MILLI") => 1e-3,
        Some("CENTI") => 1e-2,
        Some("DECI") => 1e-1,
        Some("KILO") => 1e3,
        Some("MICRO") => 1e-6,
        _ => 1.0,
    };
    for project in file.iter().filter(|e| e.name == "IFCPROJECT") {
        let Some(assign) = file.target(project.arg(8)) else { continue };
        for u in assign.arg(0).as_list().unwrap_or(&[]) {
            let Some(unit) = file.target(u) else { continue };
            if unit.arg(1).as_enum() != Some("LENGTHUNIT") {
                continue;
            }
            match unit.name.as_str() {
                "IFCSIUNIT" => return prefix(unit.arg(2)),
                "IFCCONVERSIONBASEDUNIT" => {
                    if let Some(mw) = file.target(unit.arg(3))
                        && let Some(value) = mw.arg(0).as_f64()
                    {
                        let base = file.target(mw.arg(1)).map_or(1.0, |b| prefix(b.arg(2)));
                        let f = value * base;
                        if f.is_finite() && f > 0.0 {
                            return f;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    1.0
}

/// A plan profile in its own coordinates, already moved by its own placement.
enum Section {
    Polygon(Vec<Vec2>),
    Rect { center: Vec2, width: f64, depth: f64, angle: f64 },
    Circle { center: Vec2, radius: f64 },
}

fn curve_points(file: &StepFile, curve: &Value, why: &mut Vec<String>) -> Option<Vec<Vec2>> {
    let c = file.target(curve)?;
    match c.name.as_str() {
        "IFCPOLYLINE" => c
            .arg(0)
            .as_list()?
            .iter()
            .map(|p| {
                let k = coords(file, p)?;
                Some(Vec2::new(*k.first()?, *k.get(1)?))
            })
            .collect(),
        "IFCINDEXEDPOLYCURVE" => {
            let list = file.target(c.arg(0))?;
            let pts: Vec<Vec2> = list
                .arg(0)
                .as_list()?
                .iter()
                .map(|row| {
                    let r = row.as_list()?;
                    Some(Vec2::new(r.first()?.as_f64()?, r.get(1)?.as_f64()?))
                })
                .collect::<Option<_>>()?;
            if matches!(c.arg(1), Value::Null) {
                return Some(pts);
            }
            let mut out: Vec<Vec2> = Vec::new();
            for seg in c.arg(1).as_list()? {
                let Value::Typed(name, args) = seg else { return None };
                if name != "IFCLINEINDEX" {
                    why.push("a profile has curved segments (IfcArcIndex), which are not read".into());
                    return None;
                }
                for i in args.first()?.as_list()? {
                    let k = match i {
                        Value::Int(k) if *k >= 1 => *k as usize - 1,
                        Value::Typed(_, v) => match v.first()? {
                            Value::Int(k) if *k >= 1 => *k as usize - 1,
                            _ => return None,
                        },
                        _ => return None,
                    };
                    let p = *pts.get(k)?;
                    if out.last().is_none_or(|l| !l.near(p, 1e-12)) {
                        out.push(p);
                    }
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn section(file: &StepFile, id: &Value, why: &mut Vec<String>) -> Option<Section> {
    let e = file.target(id)?;
    match e.name.as_str() {
        "IFCRECTANGLEPROFILEDEF" => {
            let xf = if matches!(e.arg(2), Value::Null) { IDENTITY } else { axis2(file, e.arg(2))? };
            Some(Section::Rect {
                center: Vec2::new(xf.o[0], xf.o[1]),
                width: e.arg(3).as_f64()?,
                depth: e.arg(4).as_f64()?,
                angle: xf.x[1].atan2(xf.x[0]),
            })
        }
        "IFCCIRCLEPROFILEDEF" => {
            let xf = if matches!(e.arg(2), Value::Null) { IDENTITY } else { axis2(file, e.arg(2))? };
            Some(Section::Circle { center: Vec2::new(xf.o[0], xf.o[1]), radius: e.arg(3).as_f64()? })
        }
        "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
            if e.name == "IFCARBITRARYPROFILEDEFWITHVOIDS" && e.arg(3).as_list().is_some_and(|l| !l.is_empty()) {
                why.push("a profile has holes, which are filled in".into());
            }
            Some(Section::Polygon(curve_points(file, e.arg(2), why)?))
        }
        other => {
            why.push(format!("profile type {other} is not read"));
            None
        }
    }
}

/// A closed ring without its repeated last point.
fn open_ring(mut p: Vec<Vec2>) -> Vec<Vec2> {
    while p.len() > 1 && p.first().zip(p.last()).is_some_and(|(a, b)| a.near(*b, 1e-9)) {
        p.pop();
    }
    p
}

/// The two end points and the width of `ring` when it is a rectangle: `(a, b, width)` along its long side.
fn as_rectangle(ring: &[Vec2]) -> Option<(Vec2, Vec2, f64)> {
    let [a, b, c, d] = <[Vec2; 4]>::try_from(ring.to_vec()).ok()?;
    let (e1, e2, e3, e4) = (b - a, c - b, d - c, a - d);
    let tol = e1.len().max(e2.len()) * 1e-6;
    if e1.dot(e2).abs() > tol * e1.len().max(e2.len()) || e2.dot(e3).abs() > tol * e2.len().max(e3.len()) {
        return None;
    }
    if (e1.len() - e3.len()).abs() > tol || (e2.len() - e4.len()).abs() > tol {
        return None;
    }
    // The long axis runs between the midpoints of the short sides.
    if e1.len() >= e2.len() { Some((a.mid(d), b.mid(c), e2.len())) } else { Some((b.mid(a), c.mid(d), e1.len())) }
}

fn kind_of(class: &str) -> Option<Kind> {
    match class {
        "IFCWALL" | "IFCWALLSTANDARDCASE" => Some(Kind::Wall),
        "IFCSLAB" | "IFCSLABSTANDARDCASE" | "IFCSLABELEMENTEDCASE" => Some(Kind::Slab),
        "IFCCOLUMN" | "IFCCOLUMNSTANDARDCASE" => Some(Kind::Column),
        "IFCBEAM" | "IFCBEAMSTANDARDCASE" => Some(Kind::Beam),
        _ => None,
    }
}

/// Product classes that are real building parts Forja does not model: counted in the warnings.
fn unmodelled(class: &str) -> bool {
    matches!(
        class,
        "IFCSTAIR"
            | "IFCSTAIRFLIGHT"
            | "IFCRAMP"
            | "IFCRAMPFLIGHT"
            | "IFCROOF"
            | "IFCCOVERING"
            | "IFCFOOTING"
            | "IFCPILE"
            | "IFCPLATE"
            | "IFCMEMBER"
            | "IFCRAILING"
            | "IFCCURTAINWALL"
            | "IFCFURNISHINGELEMENT"
            | "IFCSPACE"
            | "IFCBUILDINGELEMENTPROXY"
            | "IFCFLOWSEGMENT"
            | "IFCFLOWTERMINAL"
            | "IFCDISTRIBUTIONELEMENT"
    )
}

struct Solid<'a> {
    entity: &'a Entity,
    xf: Xf,
}

/// The extrusions in a product's Body representation, and how many other items there were.
fn solids<'a>(file: &'a StepFile, product: &Entity, placement_xf: Xf, other: &mut usize) -> Vec<Solid<'a>> {
    let mut out = Vec::new();
    let Some(shape) = file.target(product.arg(6)) else { return out };
    let reps: Vec<&Entity> = shape.arg(2).as_list().unwrap_or(&[]).iter().filter_map(|r| file.target(r)).collect();
    let is_body = |r: &&Entity| r.arg(1).as_str().is_some_and(|s| s.eq_ignore_ascii_case("Body"));
    let mut chosen: Vec<&Entity> = reps.iter().copied().filter(is_body).collect();
    if chosen.is_empty() {
        chosen = reps.iter().copied().filter(|r| r.arg(2).as_str().is_some_and(|s| s.eq_ignore_ascii_case("SweptSolid"))).collect();
    }
    for rep in chosen {
        for item in rep.arg(3).as_list().unwrap_or(&[]) {
            match file.target(item) {
                Some(s) if s.name == "IFCEXTRUDEDAREASOLID" => {
                    let local = if matches!(s.arg(1), Value::Null) { Some(IDENTITY) } else { axis3(file, s.arg(1)) };
                    if let Some(l) = local {
                        out.push(Solid { entity: s, xf: l.then(&placement_xf) });
                    } else {
                        *other += 1;
                    }
                }
                _ => *other += 1,
            }
        }
    }
    out
}

/// The plan points of a section, enough to bound it: a circle gives its bounding square.
fn section_points(sec: &Section) -> Vec<Vec2> {
    match sec {
        Section::Polygon(p) => p.clone(),
        Section::Rect { center, width, depth, angle } => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|(sx, sy)| *center + Vec2::new(sx * width / 2.0, sy * depth / 2.0).rotate(*angle))
            .collect(),
        Section::Circle { center, radius } => {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(sx, sy)| *center + Vec2::new(sx * radius, sy * radius)).collect()
        }
    }
}

/// The corners of every extrusion in an opening's body, in file units.
fn opening_corners(file: &StepFile, opening: &Entity) -> Option<Vec<[f64; 3]>> {
    let place = placement(file, opening.arg(5), 0)?;
    let mut other = 0usize;
    let found = solids(file, opening, place, &mut other);
    if other > 0 || found.is_empty() {
        return None;
    }
    let mut corners = Vec::new();
    for solid in found {
        let s = solid.entity;
        let depth = s.arg(3).as_f64().filter(|d| *d > 0.0)?;
        let dir = point3(file, s.arg(2)).and_then(unit_vec)?;
        let sec = section(file, s.arg(0), &mut Vec::new())?;
        let sweep = solid.xf.rotate(dir);
        for p in section_points(&sec) {
            let a = solid.xf.apply([p.x, p.y, 0.0]);
            corners.push(a);
            corners.push([a[0] + sweep[0] * depth, a[1] + sweep[1] * depth, a[2] + sweep[2] * depth]);
        }
    }
    Some(corners)
}

/// Where the openings of a wall are: the voids that cut it, with the door or window that fills each.
struct Voids<'a> {
    file: &'a StepFile,
    /// Wall id → the opening elements that cut it.
    cut: &'a HashMap<u64, Vec<u64>>,
    /// Opening id → the door or window that fills it.
    filled: &'a HashMap<u64, u64>,
}

impl Voids<'_> {
    /// The openings of the wall `host` (whose centre line is `path`, base at `z0`, all in drawing
    /// units, `f` of them per file unit), each with the id of the door or window it carries.
    fn read(&self, host: u64, path: &[Vec2], z0: f64, f: f64, dropped: &mut usize) -> Vec<(Opening, Option<u64>)> {
        let mut out = Vec::new();
        // Read walls are straight: one segment, whose direction the openings are measured along.
        let [a, b] = path else { return out };
        let len = a.dist(*b);
        if len <= 0.0 {
            return out;
        }
        let dir = (*b - *a) / len;
        for id in self.cut.get(&host).map(Vec::as_slice).unwrap_or(&[]) {
            let Some(hole) = self.file.get(*id) else { continue };
            let Some(corners) = opening_corners(self.file, hole) else {
                *dropped += 1;
                continue;
            };
            let (Some(zmin), Some(zmax)) =
                (corners.iter().map(|c| c[2] * f).min_by(f64::total_cmp), corners.iter().map(|c| c[2] * f).max_by(f64::total_cmp))
            else {
                *dropped += 1;
                continue;
            };
            // Along the wall, measured past its ends too, so an opening that overruns is seen.
            let along: Vec<f64> = corners.iter().map(|c| (Vec2::new(c[0] * f, c[1] * f) - *a).dot(dir)).collect();
            let tol = 1e-6;
            let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let (lo, hi) = (if lo < 0.0 && lo > -tol { 0.0 } else { lo }, if hi > len && hi < len + tol { len } else { hi });
            let filling = self.filled.get(id).and_then(|k| self.file.get(*k));
            let kind = match filling.map(|e| e.name.as_str()) {
                Some("IFCDOOR") => OpeningKind::Door,
                Some("IFCWINDOW") => OpeningKind::Window,
                _ => OpeningKind::Void,
            };
            let name = filling.and_then(|e| e.arg(2).as_str()).or_else(|| hole.arg(2).as_str()).unwrap_or("");
            let carried = filling.filter(|_| kind != OpeningKind::Void).map(|k| k.id);
            out.push((
                Opening {
                    kind,
                    name: name.chars().filter(|c| !c.is_control()).take(255).collect(),
                    offset: lo,
                    width: hi - lo,
                    height: zmax - zmin,
                    sill: if zmin < z0 && zmin > z0 - tol { 0.0 } else { zmin - z0 },
                },
                carried,
            ));
        }
        out
    }
}

fn add_count(counts: &mut BTreeMap<String, usize>, key: impl Into<String>) {
    *counts.entry(key.into()).or_insert(0) += 1;
}

/// What the relations of a file say about each product: its level, its material, what is cut
/// out of it and what fills each cut.
struct Relations {
    storey: HashMap<u64, String>,
    material: HashMap<u64, String>,
    cut: HashMap<u64, Vec<u64>>,
    filled: HashMap<u64, u64>,
}

fn relations(file: &StepFile) -> Relations {
    let mut r = Relations { storey: HashMap::new(), material: HashMap::new(), cut: HashMap::new(), filled: HashMap::new() };
    for rel in file.iter() {
        match rel.name.as_str() {
            "IFCRELVOIDSELEMENT" => {
                if let (Some(host), Some(hole)) = (rel.arg(4).as_ref(), rel.arg(5).as_ref()) {
                    r.cut.entry(host).or_default().push(hole);
                }
            }
            "IFCRELFILLSELEMENT" => {
                if let (Some(hole), Some(fill)) = (rel.arg(4).as_ref(), rel.arg(5).as_ref()) {
                    r.filled.insert(hole, fill);
                }
            }
            "IFCRELCONTAINEDINSPATIALSTRUCTURE" => {
                if let Some(s) = file.target(rel.arg(5)).filter(|s| s.name == "IFCBUILDINGSTOREY") {
                    let name = s.arg(2).as_str().unwrap_or("").to_string();
                    for id in rel.arg(4).as_list().unwrap_or(&[]).iter().filter_map(Value::as_ref) {
                        r.storey.insert(id, name.clone());
                    }
                }
            }
            "IFCRELASSOCIATESMATERIAL" => {
                if let Some(name) = material_name(file, rel.arg(5), 0) {
                    for id in rel.arg(4).as_list().unwrap_or(&[]).iter().filter_map(Value::as_ref) {
                        r.material.insert(id, name.clone());
                    }
                }
            }
            _ => {}
        }
    }
    r
}

/// Parse `text` as IFC: the file, its schema, and drawing units per file unit.
fn open(text: &str, metres: f64) -> Result<(StepFile, String, f64)> {
    if !(metres.is_finite() && metres > 0.0 && metres <= 1.0e6) {
        return Err(Error::Invalid("metres per drawing unit must be a number above 0".into()));
    }
    let file = parse(text)?;
    let schema = file.schemas.first().cloned().unwrap_or_default();
    if !schema.to_ascii_uppercase().starts_with("IFC") {
        return Err(Error::Format(format!(
            "this STEP file is not IFC (its schema is {})",
            if schema.is_empty() { "missing".to_string() } else { schema }
        )));
    }
    let f = length_unit(&file) / metres;
    if !(f.is_finite() && f > 0.0) {
        return Err(Error::Invalid("the file's length unit cannot be converted".into()));
    }
    Ok((file, schema, f))
}

/// Read `text` as an IFC file. Lengths are converted to drawing units of `metres` metres each.
pub fn read(text: &str, metres: f64) -> Result<Imported> {
    let (file, schema, f) = open(text, metres)?;
    let Relations { storey, material, cut, filled } = relations(&file);

    let mut out = Imported {
        project: file.iter().find(|e| e.name == "IFCPROJECT").and_then(|p| p.arg(2).as_str()).unwrap_or("").to_string(),
        schema,
        ..Imported::default()
    };
    let mut ignored: BTreeMap<String, usize> = BTreeMap::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut approximated = 0usize;
    let mut not_straight = 0usize;
    let mut notes: Vec<String> = Vec::new();
    let voids = Voids { file: &file, cut: &cut, filled: &filled };
    // Doors and windows are counted at the end, once the walls have claimed theirs.
    let mut loose: Vec<(&str, u64)> = Vec::new();
    let mut claimed: Vec<u64> = Vec::new();
    let mut dropped_openings = 0usize;
    let mut elsewhere = 0usize;

    let mut mesh_unread: BTreeSet<String> = BTreeSet::new();
    let mut take_mesh = |product: &Entity, out: &mut Imported| -> bool {
        let Some(place) = placement(&file, product.arg(5), 0) else { return false };
        let Some(soup) = mesh::read_body(&file, product, place) else { return false };
        mesh_unread.extend(soup.unread.iter().cloned());
        let clean = |t: &str| t.chars().filter(|c| !c.is_control()).take(255).collect::<String>();
        let level = storey.get(&product.id).filter(|l| *l != UNASSIGNED_LEVEL).cloned().unwrap_or_default();
        // A proxy written with the class it stands for in its object type is that class again.
        let object_type = product
            .arg(4)
            .as_str()
            .filter(|t| product.name == "IFCBUILDINGELEMENTPROXY" && t.starts_with("IFC") && t.chars().all(|c| c.is_ascii_uppercase()));
        let part = mesh::into_mesh(
            soup,
            f,
            object_type.unwrap_or(&product.name),
            clean(product.arg(2).as_str().unwrap_or("")),
            clean(&level),
            clean(material.get(&product.id).map_or("", String::as_str)),
        );
        match part.filter(|m| m.validate().is_ok()) {
            Some(m) if out.meshes.len() < MAX_ELEMENTS => {
                out.meshes.push(m);
                true
            }
            _ => false,
        }
    };

    for product in file.iter() {
        if matches!(product.name.as_str(), "IFCDOOR" | "IFCWINDOW") {
            loose.push((&product.name, product.id));
            continue;
        }
        if product.name == "IFCOPENINGELEMENT" {
            continue;
        }
        let kind = kind_of(&product.name);
        let shaped = file.target(product.arg(6)).is_some_and(|s| s.name == "IFCPRODUCTDEFINITIONSHAPE");
        let Some(kind) = kind else {
            if (unmodelled(&product.name) || shaped) && (product.name == "IFCSPACE" || !take_mesh(product, &mut out)) {
                add_count(&mut ignored, product.name.clone());
            }
            continue;
        };
        let Some(place) = placement(&file, product.arg(5), 0) else {
            add_count(&mut skipped, format!("{} with an unreadable placement", product.name));
            continue;
        };
        let mut other = 0usize;
        let found = solids(&file, product, place, &mut other);
        if found.is_empty() && take_mesh(product, &mut out) {
            continue;
        }
        if other > 0 || found.is_empty() {
            add_count(&mut skipped, format!("{} whose shape is not an extrusion", product.name));
            if found.is_empty() {
                continue;
            }
        }
        let count = found.len();
        for (n, solid) in found.into_iter().enumerate() {
            let s = solid.entity;
            let xf = solid.xf;
            // Only vertical extrusions upward are read.
            let dir = match file.target(s.arg(2)).and_then(|_| point3(&file, s.arg(2))).and_then(unit_vec) {
                Some(d) => d,
                None => {
                    add_count(&mut skipped, format!("{} with no extrusion direction", product.name));
                    continue;
                }
            };
            let world = xf.rotate(dir);
            if world[2] < 1.0 - 1e-6 {
                add_count(&mut skipped, format!("{} not extruded straight up", product.name));
                continue;
            }
            let Some(depth) = s.arg(3).as_f64().filter(|d| *d > 0.0) else {
                add_count(&mut skipped, format!("{} with no height", product.name));
                continue;
            };
            let mut why = Vec::new();
            let Some(sec) = section(&file, s.arg(0), &mut why) else {
                add_count(&mut skipped, format!("{} with a profile that is not read", product.name));
                notes.append(&mut why);
                continue;
            };
            notes.append(&mut why);
            let form = section_form(kind, sec, &xf, f, &mut approximated, &mut not_straight);
            let mut name = product.arg(2).as_str().unwrap_or("").to_string();
            if count > 1 {
                name = format!("{name} ({})", n + 1);
            }
            let level = storey.get(&product.id).filter(|l| *l != UNASSIGNED_LEVEL).cloned().unwrap_or_default();
            let element = Element {
                kind,
                name: name.chars().filter(|c| !c.is_control()).take(255).collect(),
                material: material.get(&product.id).map(|m| m.chars().filter(|c| !c.is_control()).take(255).collect()).unwrap_or_default(),
                level: level.chars().filter(|c| !c.is_control()).take(255).collect(),
                z0: xf.o[2] * f,
                height: depth * f,
                form,
                openings: Vec::new(),
            };
            let mut element = element;
            if let Form::Wall { path, .. } = &element.form {
                let openings = voids.read(product.id, path, element.z0, f, &mut dropped_openings);
                // One at a time, so a single impossible opening does not cost the wall the rest.
                for (o, filling) in openings {
                    element.openings.push(o);
                    if element.validate().is_err() {
                        element.openings.pop();
                        dropped_openings += 1;
                    } else if let Some(k) = filling {
                        claimed.push(k);
                    }
                }
            } else {
                elsewhere += cut.get(&product.id).map_or(0, Vec::len);
            }
            match element.validate() {
                Ok(()) => {
                    if out.elements.len() >= MAX_ELEMENTS {
                        return Err(Error::TooLarge { what: "element count", got: out.elements.len() + 1, limit: MAX_ELEMENTS });
                    }
                    out.elements.push(element);
                }
                Err(err) => add_count(&mut skipped, format!("{} that cannot be built ({err})", product.name)),
            }
        }
    }

    for (what, n) in skipped {
        out.warnings.push(format!("skipped {n} × {what}"));
    }
    for (class, id) in loose {
        if claimed.contains(&id) {
            continue;
        }
        let taken = file.get(id).is_some_and(|product| take_mesh(product, &mut out));
        if !taken {
            add_count(&mut ignored, class);
        }
    }
    if !out.meshes.is_empty() {
        out.warnings.push(format!(
            "{} parts are triangle meshes: they are kept as drawn and measured only when closed, but they are not parametric walls or slabs",
            out.meshes.len()
        ));
    }
    for what in &mesh_unread {
        out.warnings.push(format!("a body of kind {what} was not read"));
    }
    if dropped_openings > 0 {
        out.warnings
            .push(format!("{dropped_openings} openings were left out (not a plain box, or they do not fit inside one straight part of their wall)"));
    }
    if elsewhere > 0 {
        out.warnings.push(format!("{elsewhere} openings in walls that are not straight, or in slabs and other parts, were not read"));
    }
    for (class, n) in ignored {
        out.warnings.push(format!("not imported: {n} × {class} (parts Forja does not read yet)"));
    }
    if file.skipped > 0 {
        out.warnings.push(format!("{} complex entity instances were not read", file.skipped));
    }
    if approximated > 0 {
        out.warnings.push(format!("{approximated} round profiles were approximated by 48-sided polygons"));
    }
    if not_straight > 0 {
        out.warnings.push(format!("{not_straight} walls or beams are not a straight rectangle: they are solids, and their length is not measured"));
    }
    notes.sort();
    notes.dedup();
    out.warnings.extend(notes);
    out.warnings.truncate(100);
    Ok(out)
}

fn unit_vec(v: [f64; 3]) -> Option<[f64; 3]> {
    unit(v)
}

/// The form of a wall, beam or slab from its plan outline: a straight rectangle becomes a
/// parametric wall or beam, anything else a plain polygon.
/// The plan form a cross section gives an element of `kind`, placed by `xf` and scaled by `f`.
/// `approximated` counts round sections drawn as polygons; `not_straight` counts shapes that
/// could not be kept as a straight run.
fn section_form(kind: Kind, sec: Section, xf: &Xf, f: f64, approximated: &mut usize, not_straight: &mut usize) -> Form {
    let plan = |p: Vec2| {
        let w = xf.apply([p.x, p.y, 0.0]);
        Vec2::new(w[0] * f, w[1] * f)
    };
    let spin = xf.x[1].atan2(xf.x[0]);
    match sec {
        Section::Circle { center, radius } if kind == Kind::Column => Form::Round { center: plan(center), diameter: radius * 2.0 * f },
        Section::Circle { center, radius } => {
            *approximated += 1;
            Form::Polygon { outline: (0..48).map(|i| plan(center + Vec2::from_angle(i as f64 / 48.0 * std::f64::consts::TAU) * radius)).collect() }
        }
        Section::Rect { center, width, depth: d, angle } if kind == Kind::Column => {
            Form::Rect { center: plan(center), width: width * f, depth: d * f, rotation: angle + spin }
        }
        Section::Rect { center, width, depth: d, angle } => {
            let ring = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|(sx, sy)| plan(center + Vec2::new(sx * width / 2.0, sy * d / 2.0).rotate(angle)))
                .collect::<Vec<_>>();
            shape_for(kind, ring, not_straight)
        }
        Section::Polygon(p) => shape_for(kind, open_ring(p.into_iter().map(plan).collect()), not_straight),
    }
}

fn shape_for(kind: Kind, ring: Vec<Vec2>, not_straight: &mut usize) -> Form {
    if matches!(kind, Kind::Wall | Kind::Beam) {
        if let Some((a, b, width)) = as_rectangle(&ring) {
            return if kind == Kind::Wall { Form::Wall { path: vec![a, b], thickness: width } } else { Form::Beam { from: a, to: b, width } };
        }
        *not_straight += 1;
    }
    let ring = if signed_area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring };
    Form::Polygon { outline: ring }
}

fn material_name(file: &StepFile, v: &Value, depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    let e = file.target(v)?;
    let name = |s: &Value| s.as_str().filter(|n| !n.is_empty()).map(str::to_string);
    match e.name.as_str() {
        "IFCMATERIAL" => name(e.arg(0)),
        "IFCMATERIALLAYERSETUSAGE" => material_name(file, e.arg(0), depth + 1),
        "IFCMATERIALLAYERSET" => {
            let first = e.arg(0).as_list()?.first()?;
            material_name(file, first, depth + 1).or_else(|| name(e.arg(1)))
        }
        "IFCMATERIALLAYER" => material_name(file, e.arg(0), depth + 1),
        "IFCMATERIALLIST" => material_name(file, e.arg(0).as_list()?.first()?, depth + 1),
        "IFCMATERIALCONSTITUENTSET" => name(e.arg(0)),
        _ => None,
    }
}
