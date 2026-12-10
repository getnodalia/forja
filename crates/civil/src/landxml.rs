// SPDX-License-Identifier: MIT OR Apache-2.0
//! LandXML 1.2 (the exchange format of civil design software): survey points, TIN surfaces,
//! horizontal alignments (lines, curves, spirals), the vertical profiles of an alignment and
//! pipe networks (structures and pipes, see [`crate::pipes`]).
//!
//! LandXML writes coordinates northing first (`N E Z`); here x is easting and y is northing.
//! What the reader does not understand is listed in [`LandXml::warnings`], never dropped
//! silently and never guessed at.

use std::fmt::Write as _;

use forja_geom::{Vec2, Vec3};

use crate::alignment::{Alignment, Element};
use crate::error::{Error, Result};
use crate::landxml_pipes;
use crate::pipes::Network;
use crate::profile::{Profile, Pvi, VCurve};
use crate::tin::Tin;
use crate::xml::{self, Node, escape};

/// Most items of each kind one file may hold.
pub const MAX_ITEMS: usize = 1_000_000;

/// The units a file declares.
#[derive(Clone, Debug, PartialEq)]
pub struct Units {
    pub metric: bool,
    /// For example `meter`, `foot` or `USSurveyFoot`.
    pub linear: String,
}

impl Default for Units {
    fn default() -> Units {
        Units { metric: true, linear: "meter".into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CgPoint {
    pub name: String,
    pub description: String,
    pub p: Vec3,
}

#[derive(Clone, Debug)]
pub struct Surface {
    pub name: String,
    pub tin: Tin,
}

#[derive(Clone, Debug)]
pub struct AlignmentEntry {
    pub alignment: Alignment,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Debug, Default)]
pub struct LandXml {
    pub units: Units,
    pub points: Vec<CgPoint>,
    pub surfaces: Vec<Surface>,
    pub alignments: Vec<AlignmentEntry>,
    pub networks: Vec<Network>,
    /// Things in the file that were not read, and why.
    pub warnings: Vec<String>,
}

/// Read a LandXML document.
pub fn read(src: &str) -> Result<LandXml> {
    let root = xml::parse(src)?;
    if root.name != "LandXML" {
        return Err(Error::Format(format!("this is not LandXML: the root element is <{}>", root.name)));
    }
    let mut out = LandXml::default();
    if let Some(u) = root.child("Units") {
        out.units = units(u);
    }
    for n in &root.children {
        match n.name.as_str() {
            "Units" | "Project" | "Application" | "Metric" | "Imperial" | "Feature" => {}
            "CgPoints" => read_points(n, &mut out)?,
            "Surfaces" => read_surfaces(n, &mut out)?,
            "Alignments" => read_alignments(n, &mut out)?,
            "PipeNetworks" => {
                let sc = landxml_pipes::scales(root.child("Units"), out.units.metric, &out.units.linear, &mut out.warnings);
                landxml_pipes::read(n, sc, &mut out)?;
            }
            other => out.warnings.push(format!("<{other}> is not read")),
        }
    }
    Ok(out)
}

fn units(u: &Node) -> Units {
    match u.children.first() {
        Some(c) => Units {
            metric: c.name != "Imperial",
            linear: c.attr("linearUnit").unwrap_or(if c.name == "Imperial" { "foot" } else { "meter" }).to_string(),
        },
        None => Units::default(),
    }
}

fn numbers(text: &str, what: &str) -> Result<Vec<f64>> {
    text.split_whitespace()
        .map(|t| match t.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(v),
            _ => Err(Error::Format(format!("{what}: \"{t}\" is not a number"))),
        })
        .collect()
}

/// `N E` or `N E Z` as (x = E, y = N, z).
fn coords(text: &str, what: &str, with_z: bool) -> Result<Vec3> {
    let v = numbers(text, what)?;
    match (v.as_slice(), with_z) {
        ([n, e], false) => Ok(Vec3::new(*e, *n, 0.0)),
        ([n, e, z, ..], _) => Ok(Vec3::new(*e, *n, *z)),
        _ => Err(Error::Format(format!("{what}: expected {} numbers, found \"{text}\"", if with_z { "three" } else { "two" }))),
    }
}

fn read_points(n: &Node, out: &mut LandXml) -> Result<()> {
    for (i, c) in n.children_named("CgPoint").enumerate() {
        if i >= MAX_ITEMS {
            return Err(Error::TooLarge { what: "the number of survey points", got: i, limit: MAX_ITEMS });
        }
        let p = coords(&c.text, "a survey point", true)?;
        out.points.push(CgPoint {
            name: c.attr("name").unwrap_or_default().to_string(),
            description: c.attr("desc").unwrap_or_default().to_string(),
            p,
        });
    }
    Ok(())
}

fn read_surfaces(n: &Node, out: &mut LandXml) -> Result<()> {
    for s in n.children_named("Surface") {
        let name = s.attr("name").unwrap_or("Surface").to_string();
        let Some(def) = s.child("Definition") else {
            out.warnings.push(format!("surface \"{name}\" has no definition"));
            continue;
        };
        if def.attr("surfType").is_some_and(|t| t != "TIN") {
            out.warnings.push(format!("surface \"{name}\" is a grid, not a TIN, and is not read"));
            continue;
        }
        let (Some(pnts), Some(faces)) = (def.child("Pnts"), def.child("Faces")) else {
            out.warnings.push(format!("surface \"{name}\" has no points or no faces"));
            continue;
        };
        let mut ids: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
        let mut points = Vec::new();
        for (i, p) in pnts.children_named("P").enumerate() {
            if i >= MAX_ITEMS * 2 {
                return Err(Error::TooLarge { what: "the number of surface points", got: i, limit: MAX_ITEMS * 2 });
            }
            let id = p.attr("id").ok_or_else(|| Error::Format(format!("surface \"{name}\": a point has no id")))?;
            if ids.insert(id, points.len() as u32).is_some() {
                return Err(Error::Format(format!("surface \"{name}\": point id {id} is used twice")));
            }
            points.push(coords(&p.text, &format!("surface \"{name}\" point {id}"), true)?);
        }
        let mut triangles = Vec::new();
        for (i, f) in faces.children_named("F").enumerate() {
            if i >= MAX_ITEMS * 4 {
                return Err(Error::TooLarge { what: "the number of faces", got: i, limit: MAX_ITEMS * 4 });
            }
            let t: Vec<&str> = f.text.split_whitespace().collect();
            let [a, b, c] = t.as_slice() else {
                return Err(Error::Format(format!("surface \"{name}\": a face needs three point ids, found \"{}\"", f.text)));
            };
            let look = |id: &str| {
                ids.get(id).copied().ok_or_else(|| Error::Format(format!("surface \"{name}\": a face names point {id}, which is not defined")))
            };
            triangles.push([look(a)?, look(b)?, look(c)?]);
        }
        out.surfaces.push(Surface { name, tin: Tin::from_mesh(points, triangles)? });
    }
    Ok(())
}

fn read_alignments(n: &Node, out: &mut LandXml) -> Result<()> {
    for a in n.children_named("Alignment") {
        let name = a.attr("name").unwrap_or("Alignment").to_string();
        let sta = match a.attr("staStart") {
            Some(t) => t
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| Error::Format(format!("alignment \"{name}\": staStart \"{t}\" is not a number")))?,
            None => 0.0,
        };
        let Some(geom) = a.child("CoordGeom") else {
            out.warnings.push(format!("alignment \"{name}\" has no CoordGeom and is not read"));
            continue;
        };
        let mut elements = Vec::new();
        for g in &geom.children {
            match g.name.as_str() {
                "Line" => elements.push(Element::Line { a: point(g, "Start", &name)?, b: point(g, "End", &name)? }),
                "Curve" => elements.push(Element::Arc {
                    start: point(g, "Start", &name)?,
                    end: point(g, "End", &name)?,
                    center: point(g, "Center", &name)?,
                    ccw: match g.attr("rot") {
                        Some("ccw") => true,
                        Some("cw") => false,
                        _ => return Err(Error::Format(format!("alignment \"{name}\": a curve has no rot (cw or ccw)"))),
                    },
                }),
                "Spiral" => elements.push(spiral(g, &name)?),
                other => out.warnings.push(format!("alignment \"{name}\": <{other}> in CoordGeom is not read")),
            }
        }
        let alignment = Alignment::with_tolerance(&name, sta, elements, 0.05)?;
        let mut profiles = Vec::new();
        for pr in a.children_named("Profile") {
            for pa in pr.children_named("ProfAlign") {
                profiles.push(read_prof_align(pa, pr.attr("name").unwrap_or(&name), out)?);
            }
            if pr.child("ProfAlign").is_none() {
                out.warnings.push(format!("profile \"{}\" has no ProfAlign (surface profiles are not read)", pr.attr("name").unwrap_or("")));
            }
        }
        if out.alignments.len() >= MAX_ITEMS {
            return Err(Error::TooLarge { what: "the number of alignments", got: out.alignments.len(), limit: MAX_ITEMS });
        }
        out.alignments.push(AlignmentEntry { alignment, profiles });
    }
    Ok(())
}

fn point(g: &Node, which: &str, alignment: &str) -> Result<Vec2> {
    let c = g.child(which).ok_or_else(|| Error::Format(format!("alignment \"{alignment}\": <{}> has no <{which}>", g.name)))?;
    Ok(coords(&c.text, &format!("alignment \"{alignment}\" {which}"), false)?.xy())
}

fn radius(g: &Node, key: &str) -> Result<f64> {
    match g.attr(key) {
        None => Ok(0.0),
        Some(t) if t.trim().eq_ignore_ascii_case("INF") => Ok(0.0),
        Some(t) => t
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| Error::Format(format!("a spiral has the radius \"{t}\", which is not valid"))),
    }
}

fn spiral(g: &Node, alignment: &str) -> Result<Element> {
    let start = point(g, "Start", alignment)?;
    let pi = point(g, "PI", alignment)?;
    let length: f64 = g
        .attr("length")
        .and_then(|t| t.trim().parse().ok())
        .filter(|v: &f64| v.is_finite() && *v > 0.0)
        .ok_or_else(|| Error::Format(format!("alignment \"{alignment}\": a spiral has no valid length")))?;
    let sign = match g.attr("rot") {
        Some("ccw") => 1.0,
        Some("cw") => -1.0,
        _ => return Err(Error::Format(format!("alignment \"{alignment}\": a spiral has no rot (cw or ccw)"))),
    };
    let k = |r: f64| if r > 0.0 { sign / r } else { 0.0 };
    Ok(Element::Spiral { start, heading: start.angle_to(pi), k0: k(radius(g, "radiusStart")?), k1: k(radius(g, "radiusEnd")?), length })
}

fn read_prof_align(pa: &Node, owner: &str, out: &mut LandXml) -> Result<Profile> {
    let name = pa.attr("name").unwrap_or(owner).to_string();
    let mut pvis = Vec::new();
    for c in &pa.children {
        let curve = match c.name.as_str() {
            "PVI" => VCurve::None,
            "ParaCurve" => VCurve::Parabola { length: attr_f64(c, "length", &name)? },
            "CircCurve" => VCurve::Circular { radius: attr_f64(c, "radius", &name)? },
            "UnsymParaCurve" => {
                out.warnings.push(format!("profile \"{name}\": an unsymmetrical parabola is read as a symmetrical one of the same total length"));
                VCurve::Parabola { length: attr_f64(c, "lengthIn", &name)? + attr_f64(c, "lengthOut", &name)? }
            }
            other => {
                out.warnings.push(format!("profile \"{name}\": <{other}> is not read"));
                continue;
            }
        };
        let v = numbers(&c.text, &format!("profile \"{name}\""))?;
        let [station, elevation, ..] = v.as_slice() else {
            return Err(Error::Format(format!("profile \"{name}\": a PVI needs a station and an elevation, found \"{}\"", c.text)));
        };
        pvis.push(Pvi { station: *station, elevation: *elevation, curve });
    }
    Profile::new(name, pvis)
}

fn attr_f64(n: &Node, key: &str, ctx: &str) -> Result<f64> {
    n.attr(key)
        .and_then(|t| t.trim().parse().ok())
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| Error::Format(format!("profile \"{ctx}\": <{}> has no valid {key}", n.name)))
}

/// Write `doc` as LandXML 1.2. `date` is `YYYY-MM-DD` and `time` is `HH:MM:SS`; the caller
/// supplies them so the writer is a pure function of its input.
pub fn write(doc: &LandXml, date: &str, time: &str) -> String {
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        s,
        "<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\" date=\"{}\" time=\"{}\" language=\"English\" readOnly=\"false\">",
        escape(date),
        escape(time)
    );
    write_units(&mut s, &doc.units);
    if !doc.points.is_empty() {
        s.push_str("  <CgPoints>\n");
        for p in &doc.points {
            let _ = writeln!(
                s,
                "    <CgPoint name=\"{}\" desc=\"{}\">{} {} {}</CgPoint>",
                escape(&p.name),
                escape(&p.description),
                num(p.p.y),
                num(p.p.x),
                num(p.p.z)
            );
        }
        s.push_str("  </CgPoints>\n");
    }
    if !doc.surfaces.is_empty() {
        s.push_str("  <Surfaces>\n");
        for surf in &doc.surfaces {
            let _ = writeln!(s, "    <Surface name=\"{}\">\n      <Definition surfType=\"TIN\">\n        <Pnts>", escape(&surf.name));
            for (i, p) in surf.tin.points.iter().enumerate() {
                let _ = writeln!(s, "          <P id=\"{}\">{} {} {}</P>", i + 1, num(p.y), num(p.x), num(p.z));
            }
            s.push_str("        </Pnts>\n        <Faces>\n");
            for t in &surf.tin.triangles {
                let _ = writeln!(s, "          <F>{} {} {}</F>", t[0] + 1, t[1] + 1, t[2] + 1);
            }
            s.push_str("        </Faces>\n      </Definition>\n    </Surface>\n");
        }
        s.push_str("  </Surfaces>\n");
    }
    if !doc.alignments.is_empty() {
        s.push_str("  <Alignments>\n");
        for a in &doc.alignments {
            write_alignment(&mut s, a);
        }
        s.push_str("  </Alignments>\n");
    }
    if !doc.networks.is_empty() {
        landxml_pipes::write(&mut s, doc);
    }
    s.push_str("</LandXML>\n");
    s
}

fn write_units(s: &mut String, u: &Units) {
    if u.metric {
        let _ = writeln!(
            s,
            "  <Units>\n    <Metric areaUnit=\"squareMeter\" linearUnit=\"{}\" diameterUnit=\"millimeter\" volumeUnit=\"cubicMeter\" temperatureUnit=\"celsius\" pressureUnit=\"HPA\" angularUnit=\"decimal degrees\" directionUnit=\"decimal degrees\"/>\n  </Units>",
            escape(&u.linear)
        );
    } else {
        let _ = writeln!(
            s,
            "  <Units>\n    <Imperial areaUnit=\"squareFoot\" linearUnit=\"{}\" diameterUnit=\"inch\" volumeUnit=\"cubicFeet\" temperatureUnit=\"fahrenheit\" pressureUnit=\"inHG\" angularUnit=\"decimal degrees\" directionUnit=\"decimal degrees\"/>\n  </Units>",
            escape(&u.linear)
        );
    }
}

pub(crate) fn num(v: f64) -> String {
    let t = format!("{v:.6}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" { "0".into() } else { t.to_string() }
}

fn en(p: Vec2) -> String {
    format!("{} {}", num(p.y), num(p.x))
}

/// Azimuth in degrees, clockwise from north.
fn azimuth(heading: f64) -> f64 {
    (90.0 - heading.to_degrees()).rem_euclid(360.0)
}

fn write_alignment(s: &mut String, a: &AlignmentEntry) {
    let al = &a.alignment;
    let _ = writeln!(
        s,
        "    <Alignment name=\"{}\" length=\"{}\" staStart=\"{}\">\n      <CoordGeom>",
        escape(&al.name),
        num(al.length()),
        num(al.start_station)
    );
    for e in al.elements() {
        match e {
            Element::Line { a, b } => {
                let _ = writeln!(
                    s,
                    "        <Line dir=\"{}\" length=\"{}\"><Start>{}</Start><End>{}</End></Line>",
                    num(azimuth(a.angle_to(*b))),
                    num(a.dist(*b)),
                    en(*a),
                    en(*b)
                );
            }
            Element::Arc { start, end, center, ccw } => {
                let r = start.dist(*center);
                let _ = writeln!(
                    s,
                    "        <Curve rot=\"{}\" radius=\"{}\" length=\"{}\" dirStart=\"{}\" dirEnd=\"{}\"><Start>{}</Start><Center>{}</Center><End>{}</End></Curve>",
                    if *ccw { "ccw" } else { "cw" },
                    num(r),
                    num(e.length()),
                    num(azimuth(e.frame_at(0.0).heading)),
                    num(azimuth(e.frame_at(e.length()).heading)),
                    en(*start),
                    en(*center),
                    en(*end)
                );
            }
            Element::Spiral { start, k0, k1, length, .. } => {
                let (f0, f1) = (e.frame_at(0.0), e.frame_at(*length));
                let pi = tangent_intersection(f0.point, f0.heading, f1.point, f1.heading).unwrap_or(*start);
                let rot = if *k0 + *k1 >= 0.0 { "ccw" } else { "cw" };
                let r = |k: f64| if k.abs() < 1e-12 { "INF".to_string() } else { num(1.0 / k.abs()) };
                let _ = writeln!(
                    s,
                    "        <Spiral length=\"{}\" radiusStart=\"{}\" radiusEnd=\"{}\" rot=\"{}\" spiType=\"clothoid\" dirStart=\"{}\" dirEnd=\"{}\"><Start>{}</Start><PI>{}</PI><End>{}</End></Spiral>",
                    num(*length),
                    r(*k0),
                    r(*k1),
                    rot,
                    num(azimuth(f0.heading)),
                    num(azimuth(f1.heading)),
                    en(f0.point),
                    en(pi),
                    en(f1.point)
                );
            }
        }
    }
    s.push_str("      </CoordGeom>\n");
    for p in &a.profiles {
        let _ = writeln!(s, "      <Profile name=\"{}\">\n        <ProfAlign name=\"{}\">", escape(&p.name), escape(&p.name));
        for v in p.pvis() {
            let pos = format!("{} {}", num(v.station), num(v.elevation));
            let _ = match v.curve {
                VCurve::None => writeln!(s, "          <PVI>{pos}</PVI>"),
                VCurve::Parabola { length } => writeln!(s, "          <ParaCurve length=\"{}\">{pos}</ParaCurve>", num(length)),
                VCurve::Circular { radius } => writeln!(s, "          <CircCurve radius=\"{}\">{pos}</CircCurve>", num(radius)),
            };
        }
        s.push_str("        </ProfAlign>\n      </Profile>\n");
    }
    s.push_str("    </Alignment>\n");
}

fn tangent_intersection(p0: Vec2, h0: f64, p1: Vec2, h1: f64) -> Option<Vec2> {
    let (d0, d1) = (Vec2::new(h0.cos(), h0.sin()), Vec2::new(h1.cos(), h1.sin()));
    let den = d0.cross(d1);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (p1 - p0).cross(d1) / den;
    Some(p0 + d0 * t)
}

#[cfg(test)]
mod tests;
