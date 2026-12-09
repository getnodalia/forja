// SPDX-License-Identifier: MIT OR Apache-2.0
//! IFC4 (ISO 16739-1) files: building elements written as swept solids with their quantities,
//! materials, storeys and openings, and read back from any IFC file whose elements are vertical
//! extrusions.
//!
//! Written files are STEP physical files (ISO 10303-21). Every element is an `IfcExtrudedAreaSolid`
//! of its plan profile, in metres, in the `Body` representation of a model context.

use std::collections::BTreeMap;

use forja_geom::Vec2;

use crate::element::{Element, Form, Kind, OpeningKind, Profile};
use crate::error::{Error, Result};
use crate::quantity::{Quantities, quantities};
use crate::step::escape;

mod read;
pub use read::{Imported, read};

/// Most elements one file is written with.
pub const MAX_ELEMENTS: usize = 200_000;
/// The storey that holds elements with no level.
pub const UNASSIGNED_LEVEL: &str = "Unassigned";

/// Options for [`write`].
#[derive(Clone, Debug)]
pub struct WriteOptions {
    pub project: String,
    /// Metres per drawing unit: coordinates are written in metres.
    pub metres: f64,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions { project: "Forja project".into(), metres: 1.0 }
    }
}

/// An IFC GlobalId (22 characters, 128 bits) made from `seed`: the same seed always gives the same id.
pub fn guid(seed: &str) -> String {
    const CHARS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    // FNV-1a twice with different bases, then a SplitMix64 finish, for two independent halves.
    let fnv = |basis: u64| seed.bytes().fold(basis, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3));
    let mix = |mut z: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let n = (u128::from(mix(fnv(0xCBF2_9CE4_8422_2325))) << 64) | u128::from(mix(fnv(0x84222325_CBF29CE4)));
    let mut out = String::with_capacity(22);
    let at = |shift: u32| char::from(CHARS.get(((n >> shift) & 63) as usize).copied().unwrap_or(b'0'));
    out.push(char::from(CHARS.get((n >> 126) as usize & 3).copied().unwrap_or(b'0')));
    for i in 0..21 {
        out.push(at(120 - 6 * i));
    }
    out
}

/// A real number as STEP text: always with a point, never in exponent form, no negative zero.
fn real(v: f64) -> String {
    let v = if v.abs() < 1e-12 { 0.0 } else { v };
    let s = format!("{v:.9}");
    let s = s.trim_end_matches('0');
    if s.ends_with('.') { format!("{s}0") } else { s.to_string() }
}

struct Writer {
    lines: Vec<String>,
}

impl Writer {
    fn add(&mut self, body: String) -> usize {
        self.lines.push(body);
        self.lines.len()
    }

    fn point2(&mut self, p: Vec2, m: f64) -> usize {
        self.add(format!("IFCCARTESIANPOINT(({},{}))", real(p.x * m), real(p.y * m)))
    }

    fn point3(&mut self, x: f64, y: f64, z: f64) -> usize {
        self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(x), real(y), real(z)))
    }

    fn dir3(&mut self, x: f64, y: f64, z: f64) -> usize {
        self.add(format!("IFCDIRECTION(({},{},{}))", real(x), real(y), real(z)))
    }

    fn placement3(&mut self, at: [f64; 3], refdir: Option<Vec2>, relative_to: Option<usize>) -> usize {
        let o = self.point3(at[0], at[1], at[2]);
        let axes = match refdir {
            Some(d) => {
                let z = self.dir3(0.0, 0.0, 1.0);
                let x = self.dir3(d.x, d.y, 0.0);
                format!("#{z},#{x}")
            }
            None => "$,$".to_string(),
        };
        let a = self.add(format!("IFCAXIS2PLACEMENT3D(#{o},{axes})"));
        let rel = relative_to.map_or("$".to_string(), |r| format!("#{r}"));
        self.add(format!("IFCLOCALPLACEMENT({rel},#{a})"))
    }

    fn quantity(&mut self, kind: &str, name: &str, v: f64) -> usize {
        self.add(format!("IFCQUANTITY{kind}('{}',$,$,{},$)", escape(name), real(v)))
    }
}

fn ids(v: &[usize]) -> String {
    v.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

/// The base quantities IFC defines for each kind, in metres.
fn quantity_set(w: &mut Writer, e: &Element, q: &Quantities, m: f64) -> (String, Vec<usize>) {
    let (l, a, v) = (m, m * m, m * m * m);
    let mut qs: Vec<usize> = Vec::new();
    let name = match e.kind {
        Kind::Wall => {
            qs.push(w.quantity("LENGTH", "Length", q.length * l));
            qs.push(w.quantity("LENGTH", "Width", q.width * l));
            qs.push(w.quantity("LENGTH", "Height", q.height * l));
            qs.push(w.quantity("AREA", "GrossFootprintArea", q.footprint_area * a));
            qs.push(w.quantity("AREA", "GrossSideArea", q.gross_side_area * a));
            qs.push(w.quantity("AREA", "NetSideArea", q.net_side_area * a));
            qs.push(w.quantity("VOLUME", "GrossVolume", q.gross_volume * v));
            qs.push(w.quantity("VOLUME", "NetVolume", q.net_volume * v));
            "Qto_WallBaseQuantities"
        }
        Kind::Slab => {
            qs.push(w.quantity("LENGTH", "Width", q.height * l));
            qs.push(w.quantity("LENGTH", "Perimeter", q.perimeter * l));
            qs.push(w.quantity("AREA", "GrossArea", q.footprint_area * a));
            qs.push(w.quantity("AREA", "NetArea", q.footprint_area * a));
            qs.push(w.quantity("VOLUME", "GrossVolume", q.gross_volume * v));
            qs.push(w.quantity("VOLUME", "NetVolume", q.net_volume * v));
            "Qto_SlabBaseQuantities"
        }
        Kind::Column | Kind::Beam => {
            qs.push(w.quantity("LENGTH", "Length", q.length * l));
            qs.push(w.quantity("AREA", "CrossSectionArea", if e.kind == Kind::Beam { q.width * q.height * a } else { q.footprint_area * a }));
            qs.push(w.quantity("VOLUME", "GrossVolume", q.gross_volume * v));
            qs.push(w.quantity("VOLUME", "NetVolume", q.net_volume * v));
            if e.kind == Kind::Column { "Qto_ColumnBaseQuantities" } else { "Qto_BeamBaseQuantities" }
        }
    };
    (name.to_string(), qs)
}

/// The IFC class and predefined type of a kind.
fn class(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Wall => ("IFCWALL", ".STANDARD."),
        Kind::Slab => ("IFCSLAB", ".FLOOR."),
        Kind::Column => ("IFCCOLUMN", ".COLUMN."),
        Kind::Beam => ("IFCBEAM", ".BEAM."),
    }
}

fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Wall => "Wall",
        Kind::Slab => "Slab",
        Kind::Column => "Column",
        Kind::Beam => "Beam",
    }
}

/// Write `elements` as an IFC4 file.
pub fn write(elements: &[Element], opts: &WriteOptions) -> Result<String> {
    if elements.len() > MAX_ELEMENTS {
        return Err(Error::TooLarge { what: "element count", got: elements.len(), limit: MAX_ELEMENTS });
    }
    let m = opts.metres;
    if !(m.is_finite() && m > 0.0 && m <= 1.0e6) {
        return Err(Error::Invalid("metres per drawing unit must be a number above 0".into()));
    }
    if opts.project.chars().count() > 255 || opts.project.chars().any(char::is_control) {
        return Err(Error::Invalid("the project name must be at most 255 characters with no control characters".into()));
    }
    let mut qs = Vec::with_capacity(elements.len());
    for (i, e) in elements.iter().enumerate() {
        qs.push(quantities(e).map_err(|err| Error::Invalid(format!("element {}: {err}", i + 1)))?);
    }

    let mut w = Writer { lines: Vec::new() };
    let origin = w.point3(0.0, 0.0, 0.0);
    let zdir = w.dir3(0.0, 0.0, 1.0);
    let xdir = w.dir3(1.0, 0.0, 0.0);
    let wcs = w.add(format!("IFCAXIS2PLACEMENT3D(#{origin},#{zdir},#{xdir})"));
    let ctx = w.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{wcs},$)"));
    let body = w.add(format!("IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"));
    let units = [
        w.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)".into()),
        w.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)".into()),
        w.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)".into()),
        w.add("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)".into()),
    ];
    let unit_assignment = w.add(format!("IFCUNITASSIGNMENT(({}))", ids(&units)));
    let project = w.add(format!(
        "IFCPROJECT('{}',$,'{}',$,$,$,$,(#{ctx}),#{unit_assignment})",
        guid(&format!("project|{}", opts.project)),
        escape(&opts.project)
    ));
    let site_place = w.placement3([0.0; 3], None, None);
    let site = w.add(format!("IFCSITE('{}',$,'Site',$,$,#{site_place},$,$,.ELEMENT.,$,$,$,$,$)", guid("site")));
    let building_place = w.placement3([0.0; 3], None, Some(site_place));
    let building = w.add(format!("IFCBUILDING('{}',$,'Building',$,$,#{building_place},$,$,.ELEMENT.,$,$,$)", guid("building")));

    // Storeys, ordered by elevation, each at the lowest base of its elements.
    let mut levels: BTreeMap<String, f64> = BTreeMap::new();
    for e in elements {
        let name = if e.level.is_empty() { UNASSIGNED_LEVEL.to_string() } else { e.level.clone() };
        let z = levels.entry(name).or_insert(e.z0);
        *z = z.min(e.z0);
    }
    let mut storeys: BTreeMap<String, (usize, usize, f64)> = BTreeMap::new();
    for (name, z) in &levels {
        let place = w.placement3([0.0, 0.0, z * m], None, Some(building_place));
        let id = w.add(format!(
            "IFCBUILDINGSTOREY('{}',$,'{}',$,$,#{place},$,$,.ELEMENT.,{})",
            guid(&format!("storey|{name}")),
            escape(name),
            real(z * m)
        ));
        storeys.insert(name.clone(), (id, place, *z));
    }

    let mut by_storey: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut by_material: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut counts: BTreeMap<Kind, usize> = BTreeMap::new();
    for (index, (e, q)) in elements.iter().zip(&qs).enumerate() {
        let n = counts.entry(e.kind).or_insert(0);
        *n += 1;
        let name = if e.name.is_empty() { format!("{} {}", label(e.kind), n) } else { e.name.clone() };
        let level = if e.level.is_empty() { UNASSIGNED_LEVEL.to_string() } else { e.level.clone() };
        let (_, storey_place, storey_z) = storeys.get(&level).copied().unwrap_or((0, 0, 0.0));
        let place = w.placement3([0.0, 0.0, (e.z0 - storey_z) * m], None, Some(storey_place));

        let profile = e.profile()?;
        let profile_id = match &profile {
            Profile::Polygon(pts) => {
                let mut ring: Vec<usize> = pts.iter().map(|p| w.point2(*p, m)).collect();
                if let Some(first) = ring.first().copied() {
                    ring.push(first);
                }
                let poly = w.add(format!("IFCPOLYLINE(({}))", ids(&ring)));
                w.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{poly})"))
            }
            Profile::Circle { center, radius } => {
                let c = w.point2(*center, m);
                let pos = w.add(format!("IFCAXIS2PLACEMENT2D(#{c},$)"));
                w.add(format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{pos},{})", real(radius * m)))
            }
        };
        let solid_origin = w.point3(0.0, 0.0, 0.0);
        let solid_pos = w.add(format!("IFCAXIS2PLACEMENT3D(#{solid_origin},$,$)"));
        let up = w.dir3(0.0, 0.0, 1.0);
        let solid = w.add(format!("IFCEXTRUDEDAREASOLID(#{profile_id},#{solid_pos},#{up},{})", real(e.height * m)));
        let rep = w.add(format!("IFCSHAPEREPRESENTATION(#{body},'Body','SweptSolid',(#{solid}))"));
        let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let (ifc_class, predefined) = class(e.kind);
        let id = w.add(format!(
            "{ifc_class}('{}',$,'{}',$,$,#{place},#{shape},$,{predefined})",
            guid(&format!("element|{}|{index}|{}", opts.project, e.name)),
            escape(&name)
        ));

        let (set_name, quantity_ids) = quantity_set(&mut w, e, q, m);
        let set = w.add(format!("IFCELEMENTQUANTITY('{}',$,'{set_name}',$,$,({}))", guid(&format!("qto|{index}")), ids(&quantity_ids)));
        w.add(format!("IFCRELDEFINESBYPROPERTIES('{}',$,$,$,(#{id}),#{set})", guid(&format!("qrel|{index}"))));

        by_storey.entry(level).or_default().push(id);
        if !e.material.is_empty() {
            by_material.entry(e.material.clone()).or_default().push(id);
        }

        if let Form::Wall { thickness, .. } = &e.form {
            for (k, o) in e.openings.iter().enumerate() {
                let Some((center, dir)) = e.opening_position(o) else { continue };
                let op_place = w.placement3([center.x * m, center.y * m, (e.z0 - storey_z) * m + o.sill * m], Some(dir), Some(storey_place));
                let rect_pos_pt = w.add("IFCCARTESIANPOINT((0.,0.))".into());
                let rect_pos = w.add(format!("IFCAXIS2PLACEMENT2D(#{rect_pos_pt},$)"));
                let rect = w.add(format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{rect_pos},{},{})", real(o.width * m), real(thickness * m)));
                let o_origin = w.point3(0.0, 0.0, 0.0);
                let o_pos = w.add(format!("IFCAXIS2PLACEMENT3D(#{o_origin},$,$)"));
                let o_up = w.dir3(0.0, 0.0, 1.0);
                let o_solid = w.add(format!("IFCEXTRUDEDAREASOLID(#{rect},#{o_pos},#{o_up},{})", real(o.height * m)));
                let o_rep = w.add(format!("IFCSHAPEREPRESENTATION(#{body},'Body','SweptSolid',(#{o_solid}))"));
                let o_shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{o_rep}))"));
                let o_name = if o.name.is_empty() { format!("{} {}", o.kind.name(), k + 1) } else { o.name.clone() };
                let hole = w.add(format!(
                    "IFCOPENINGELEMENT('{}',$,'{}',$,$,#{op_place},#{o_shape},$,.OPENING.)",
                    guid(&format!("opening|{index}|{k}")),
                    escape(&format!("Opening for {o_name}"))
                ));
                w.add(format!("IFCRELVOIDSELEMENT('{}',$,$,$,#{id},#{hole})", guid(&format!("void|{index}|{k}"))));
                let filling = match o.kind {
                    OpeningKind::Door => Some(format!(
                        "IFCDOOR('{}',$,'{}',$,$,#{op_place},$,$,{},{},.DOOR.,.NOTDEFINED.,$)",
                        guid(&format!("door|{index}|{k}")),
                        escape(&o_name),
                        real(o.height * m),
                        real(o.width * m)
                    )),
                    OpeningKind::Window => Some(format!(
                        "IFCWINDOW('{}',$,'{}',$,$,#{op_place},$,$,{},{},.WINDOW.,.NOTDEFINED.,$,$)",
                        guid(&format!("window|{index}|{k}")),
                        escape(&o_name),
                        real(o.height * m),
                        real(o.width * m)
                    )),
                    OpeningKind::Void => None,
                };
                if let Some(text) = filling {
                    let f = w.add(text);
                    w.add(format!("IFCRELFILLSELEMENT('{}',$,$,$,#{hole},#{f})", guid(&format!("fill|{index}|{k}"))));
                    by_storey.entry(level_of(e)).or_default().push(f);
                }
            }
        }
    }

    for (name, members) in &by_storey {
        if let Some((storey, _, _)) = storeys.get(name) {
            w.add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{}',$,$,$,({}),#{storey})", guid(&format!("contain|{name}")), ids(members)));
        }
    }
    for (name, members) in &by_material {
        let mat = w.add(format!("IFCMATERIAL('{}',$,$)", escape(name)));
        w.add(format!("IFCRELASSOCIATESMATERIAL('{}',$,$,$,({}),#{mat})", guid(&format!("material|{name}")), ids(members)));
    }
    let storey_ids: Vec<usize> = storeys.values().map(|(id, _, _)| *id).collect();
    w.add(format!("IFCRELAGGREGATES('{}',$,$,$,#{project},(#{site}))", guid("agg|project")));
    w.add(format!("IFCRELAGGREGATES('{}',$,$,$,#{site},(#{building}))", guid("agg|site")));
    if !storey_ids.is_empty() {
        w.add(format!("IFCRELAGGREGATES('{}',$,$,$,#{building},({}))", guid("agg|building"), ids(&storey_ids)));
    }

    let mut out = String::with_capacity(w.lines.len() * 64 + 512);
    out.push_str("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Building elements written by Forja'),'2;1');\n");
    out.push_str(&format!("FILE_NAME('{}.ifc','',(''),(''),'Forja','Forja','');\n", escape(&opts.project)));
    out.push_str("FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    for (i, line) in w.lines.iter().enumerate() {
        out.push_str(&format!("#{}={line};\n", i + 1));
    }
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(out)
}

fn level_of(e: &Element) -> String {
    if e.level.is_empty() { UNASSIGNED_LEVEL.to_string() } else { e.level.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{Opening, OpeningKind};

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn sample() -> Vec<Element> {
        let mut wall = Element::new(Kind::Wall, Form::Wall { path: vec![v(0.0, 0.0), v(8.0, 0.0)], thickness: 0.25 }, 0.0, 2.8);
        wall.name = "Façade ñ".into();
        wall.material = "Brick".into();
        wall.level = "Ground".into();
        wall.openings = vec![
            Opening { kind: OpeningKind::Door, name: "D1".into(), offset: 1.0, width: 0.9, height: 2.1, sill: 0.0 },
            Opening { kind: OpeningKind::Window, name: "W1".into(), offset: 4.0, width: 1.2, height: 1.2, sill: 0.9 },
        ];
        let l_wall = Element::new(Kind::Wall, Form::Wall { path: vec![v(0.0, 0.0), v(0.0, 5.0), v(4.0, 5.0)], thickness: 0.2 }, 0.0, 2.8);
        let mut slab = Element::new(Kind::Slab, Form::Polygon { outline: vec![v(0.0, 0.0), v(8.0, 0.0), v(8.0, 5.0), v(0.0, 5.0)] }, 2.8, 0.25);
        slab.material = "Concrete".into();
        slab.level = "First".into();
        let mut col = Element::new(Kind::Column, Form::Rect { center: v(2.0, 2.0), width: 0.4, depth: 0.3, rotation: 0.4 }, 0.0, 2.8);
        col.material = "Concrete".into();
        col.level = "Ground".into();
        let round = Element::new(Kind::Column, Form::Round { center: v(6.0, 2.0), diameter: 0.5 }, 0.0, 2.8);
        let beam = Element::new(Kind::Beam, Form::Beam { from: v(0.0, 0.0), to: v(8.0, 0.0), width: 0.3 }, 2.3, 0.5);
        vec![wall, l_wall, slab, col, round, beam]
    }

    #[test]
    fn guid_is_22_chars_stable_and_distinct() {
        let a = guid("a");
        assert_eq!(a.len(), 22);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$'));
        assert!(matches!(a.chars().next(), Some('0'..='3')));
        assert_eq!(a, guid("a"));
        assert_ne!(a, guid("b"));
    }

    #[test]
    fn numbers_are_step_reals() {
        assert_eq!(real(1.0), "1.0");
        assert_eq!(real(-0.25), "-0.25");
        assert_eq!(real(-0.0), "0.0");
        assert_eq!(real(1.0e-15), "0.0");
        assert_eq!(real(123456.5), "123456.5");
    }

    #[test]
    fn written_file_parses_and_is_well_formed() {
        let text = write(&sample(), &WriteOptions { project: "Casa ñ".into(), metres: 1.0 }).unwrap();
        let f = crate::step::parse(&text).unwrap();
        assert_eq!(f.schemas, vec!["IFC4"]);
        let count = |name: &str| f.iter().filter(|e| e.name == name).count();
        assert_eq!(count("IFCWALL"), 2);
        assert_eq!(count("IFCSLAB"), 1);
        assert_eq!(count("IFCCOLUMN"), 2);
        assert_eq!(count("IFCBEAM"), 1);
        assert_eq!(count("IFCOPENINGELEMENT"), 2);
        assert_eq!(count("IFCDOOR"), 1);
        assert_eq!(count("IFCWINDOW"), 1);
        assert_eq!(count("IFCBUILDINGSTOREY"), 3);
        assert_eq!(count("IFCPROJECT"), 1);
        // Every reference points at an entity that exists.
        fn refs(v: &crate::step::Value, out: &mut Vec<u64>) {
            match v {
                crate::step::Value::Ref(r) => out.push(*r),
                crate::step::Value::List(l) | crate::step::Value::Typed(_, l) => l.iter().for_each(|x| refs(x, out)),
                _ => {}
            }
        }
        for e in f.iter() {
            let mut r = Vec::new();
            e.args.iter().for_each(|a| refs(a, &mut r));
            for id in r {
                assert!(f.get(id).is_some(), "#{} ({}) refers to missing #{id}", e.id, e.name);
            }
        }
        // Global ids are unique.
        let mut ids: Vec<&str> = f.iter().filter(|e| e.name.starts_with("IFC")).filter_map(|e| e.arg(0).as_str()).filter(|s| s.len() == 22).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "global ids repeat");
    }

    #[test]
    fn write_then_read_keeps_what_ifc_can_carry() {
        let els = sample();
        let text = write(&els, &WriteOptions::default()).unwrap();
        let back = read(&text, 1.0).unwrap();
        assert_eq!(back.schema, "IFC4");
        assert_eq!(back.elements.len(), els.len(), "{:?}", back.warnings);
        let q = |e: &Element| quantities(e).unwrap();
        // Compare by kind, sorted by volume, because storeys reorder the file.
        for kind in Kind::ALL {
            let mut a: Vec<f64> = els.iter().filter(|e| e.kind == kind).map(|e| q(e).gross_volume).collect();
            let mut b: Vec<f64> = back.elements.iter().filter(|e| e.kind == kind).map(|e| q(e).gross_volume).collect();
            a.sort_by(f64::total_cmp);
            b.sort_by(f64::total_cmp);
            assert_eq!(a.len(), b.len(), "{kind:?}");
            for (x, y) in a.iter().zip(&b) {
                assert!((x - y).abs() < 1e-6, "{kind:?} volume {x} vs {y}");
            }
        }
        // The straight wall comes back parametric, with its material, storey and name.
        let wall = back.elements.iter().find(|e| e.name == "Façade ñ").expect("named wall");
        assert!(matches!(wall.form, Form::Wall { thickness, .. } if (thickness - 0.25).abs() < 1e-9));
        assert!((wall.length() - 8.0).abs() < 1e-9);
        assert_eq!((wall.material.as_str(), wall.level.as_str()), ("Brick", "Ground"));
        // The L-shaped wall is a plain solid and says so.
        assert!(back.warnings.iter().any(|w| w.contains("not a straight rectangle")), "{:?}", back.warnings);
        // Doors and windows are not read back yet, and the warning names them.
        assert!(back.warnings.iter().any(|w| w.contains("IFCDOOR")) && back.warnings.iter().any(|w| w.contains("IFCWINDOW")), "{:?}", back.warnings);
        // Elements without a level come back without one.
        assert!(back.elements.iter().any(|e| e.kind == Kind::Beam && e.level.is_empty()));
    }

    /// Writes the sample to `$FORJA_IFC_ORACLE_OUT` so an independent IFC implementation can check
    /// it: `FORJA_IFC_ORACLE_OUT=/tmp/sample.ifc cargo test -p forja-bim oracle_sample -- --ignored`.
    #[test]
    #[ignore = "writes a file for an external IFC reader"]
    fn oracle_sample() {
        let Ok(path) = std::env::var("FORJA_IFC_ORACLE_OUT") else { return };
        std::fs::write(path, write(&sample(), &WriteOptions { project: "Oracle sample".into(), metres: 1.0 }).unwrap()).unwrap();
    }

    #[test]
    fn units_convert_both_ways() {
        let els = sample();
        // Drawn in millimetres: scale the sample up by 1000 and write with 0.001 m per unit.
        let mm: Vec<Element> = els
            .iter()
            .filter(|e| e.kind == Kind::Slab)
            .map(|e| {
                let mut e = e.clone();
                e.form = Form::Polygon { outline: vec![v(0.0, 0.0), v(8000.0, 0.0), v(8000.0, 5000.0), v(0.0, 5000.0)] };
                e.z0 = 2800.0;
                e.height = 250.0;
                e
            })
            .collect();
        let text = write(&mm, &WriteOptions { project: "p".into(), metres: 0.001 }).unwrap();
        let metres = read(&text, 1.0).unwrap();
        assert!((quantities(&metres.elements[0]).unwrap().footprint_area - 40.0).abs() < 1e-9);
        assert!((metres.elements[0].z0 - 2.8).abs() < 1e-9);
        let again = read(&text, 0.001).unwrap();
        assert!((quantities(&again.elements[0]).unwrap().footprint_area - 4.0e7).abs() < 1e-3);
    }

    #[test]
    fn foreign_file_with_millimetres_and_a_rotated_placement_is_read() {
        // A hand-written file: millimetres, a storey at 3 m, a column placed with a quarter turn.
        let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n#2=IFCUNITASSIGNMENT((#1));\n#3=IFCPROJECT('p',$,'P',$,$,$,$,$,#2);\n\
#4=IFCCARTESIANPOINT((0.,0.,3000.));\n#5=IFCAXIS2PLACEMENT3D(#4,$,$);\n#6=IFCLOCALPLACEMENT($,#5);\n#7=IFCBUILDINGSTOREY('s',$,'Level 2',$,$,#6,$,$,.ELEMENT.,3000.);\n\
#8=IFCCARTESIANPOINT((1000.,2000.,0.));\n#9=IFCDIRECTION((0.,1.,0.));\n#10=IFCAXIS2PLACEMENT3D(#8,$,#9);\n#11=IFCLOCALPLACEMENT(#6,#10);\n\
#12=IFCCARTESIANPOINT((0.,0.));\n#13=IFCAXIS2PLACEMENT2D(#12,$);\n#14=IFCRECTANGLEPROFILEDEF(.AREA.,$,#13,400.,200.);\n\
#15=IFCCARTESIANPOINT((0.,0.,0.));\n#16=IFCAXIS2PLACEMENT3D(#15,$,$);\n#17=IFCDIRECTION((0.,0.,1.));\n#18=IFCEXTRUDEDAREASOLID(#14,#16,#17,2500.);\n\
#19=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#18));\n#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#19));\n\
#21=IFCCOLUMN('c',$,'C1',$,$,#11,#20,$,.COLUMN.);\n\
#22=IFCRELCONTAINEDINSPATIALSTRUCTURE('r',$,$,$,(#21),#7);\n#23=IFCMATERIAL('Steel',$,$);\n#24=IFCRELASSOCIATESMATERIAL('m',$,$,$,(#21),#23);\n\
ENDSEC;\nEND-ISO-10303-21;\n";
        let r = read(text, 1.0).unwrap();
        assert_eq!(r.elements.len(), 1, "{:?}", r.warnings);
        let c = &r.elements[0];
        assert_eq!((c.level.as_str(), c.material.as_str(), c.name.as_str()), ("Level 2", "Steel", "C1"));
        assert!((c.z0 - 3.0).abs() < 1e-9 && (c.height - 2.5).abs() < 1e-9);
        let Form::Rect { center, width, depth, rotation } = c.form else { panic!("{:?}", c.form) };
        assert!(center.near(v(1.0, 2.0), 1e-9));
        assert!((width - 0.4).abs() < 1e-9 && (depth - 0.2).abs() < 1e-9);
        // The placement turns the local x axis onto world +y.
        assert!((rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{rotation}");
    }

    #[test]
    fn unsupported_shapes_are_reported_not_dropped_silently() {
        let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
#1=IFCWALL('w',$,'Tilted',$,$,$,$,$,.STANDARD.);\n#2=IFCSTAIR('s',$,'Stair',$,$,$,$,$,.NOTDEFINED.);\nENDSEC;\nEND-ISO-10303-21;\n";
        let r = read(text, 1.0).unwrap();
        assert!(r.elements.is_empty());
        assert!(r.warnings.iter().any(|w| w.contains("IFCWALL")) && r.warnings.iter().any(|w| w.contains("IFCSTAIR")), "{:?}", r.warnings);
    }

    #[test]
    fn other_step_files_and_hostile_input_are_errors() {
        assert!(read("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));\nENDSEC;\nDATA;\nENDSEC;\n", 1.0).is_err());
        assert!(read("", 1.0).is_err());
        assert!(read(&write(&sample(), &WriteOptions::default()).unwrap(), 0.0).is_err());
        let mut hostile = sample();
        hostile[0].height = f64::NAN;
        assert!(write(&hostile, &WriteOptions::default()).is_err());
        assert!(write(&sample(), &WriteOptions { project: "bad\nname".into(), metres: 1.0 }).is_err());
        assert!(write(&sample(), &WriteOptions { project: "p".into(), metres: f64::INFINITY }).is_err());
    }

    #[test]
    fn truncated_and_mutated_files_never_panic() {
        let text = write(&sample(), &WriteOptions::default()).unwrap();
        for cut in (0..text.len()).step_by(37) {
            if text.is_char_boundary(cut) {
                let _ = read(&text[..cut], 1.0);
            }
        }
        let bytes = text.as_bytes();
        for i in (0..bytes.len()).step_by(53) {
            let mut b = bytes.to_vec();
            b[i] = b[i].wrapping_add(1 + (i % 7) as u8);
            let _ = read(&String::from_utf8_lossy(&b), 1.0);
        }
    }
}
