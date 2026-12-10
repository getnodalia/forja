// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `<PipeNetworks>` of a LandXML file, read into [`Network`]s and written back.
//!
//! Which way a pipe flows is not `refStart` to `refEnd`: Civil 3D exports many pipes drawn
//! against the flow. The direction is the `flowDir` of the `<Invert>` elements of the structures
//! (`out` at the upstream structure, `in` at the downstream one). A pipe none of whose ends has an
//! invert, or whose one known invert cannot be carried to the other end, is left out with a
//! warning, never given a guessed direction.

use std::collections::HashMap;
use std::fmt::Write as _;

use forja_geom::Vec2;

use crate::error::{Error, Result};
use crate::landxml::{LandXml, MAX_ITEMS, num};
use crate::pipes::{Catchment, Network, Pipe, Shape, Structure};
use crate::xml::{Node, escape};

/// Scales from the file's diameter and area units to the drawing's: diameters to the linear unit
/// and areas to hectares (metric) or acres (imperial).
#[derive(Clone, Copy)]
pub(crate) struct Scales {
    diameter: f64,
    area: f64,
}

fn metres(unit: &str) -> Option<f64> {
    Some(match unit.to_ascii_lowercase().as_str() {
        "millimeter" | "millimetre" => 0.001,
        "centimeter" | "centimetre" => 0.01,
        "meter" | "metre" => 1.0,
        "inch" => 0.0254,
        "foot" => 0.3048,
        "ussurveyfoot" => 1200.0 / 3937.0,
        _ => return None,
    })
}

fn square_metres(unit: &str) -> Option<f64> {
    Some(match unit.to_ascii_lowercase().as_str() {
        "squaremeter" | "squaremetre" => 1.0,
        "hectare" => 10_000.0,
        "squarefoot" | "squareussurveyfoot" => 0.092_903_04,
        "acre" => 4_046.856_422_4,
        _ => return None,
    })
}

/// Scales from the `<Units>` element, with a warning for a unit that is not known.
pub(crate) fn scales(units: Option<&Node>, metric: bool, linear: &str, warnings: &mut Vec<String>) -> Scales {
    let node = units.and_then(|u| u.children.first());
    let attr = |k: &str| node.and_then(|n| n.attr(k));
    let (d_default, a_default) = if metric { ("millimeter", "squareMeter") } else { ("inch", "squareFoot") };
    let mut take = |what: &str, v: Option<&str>, default: &'static str, f: fn(&str) -> Option<f64>| {
        let v = v.unwrap_or(default);
        f(v).unwrap_or_else(|| {
            warnings.push(format!("the {what} unit \"{v}\" is not known: \"{default}\" is assumed for the pipe networks"));
            f(default).unwrap_or(1.0)
        })
    };
    let d = take("diameter", attr("diameterUnit"), d_default, metres);
    let a = take("area", attr("areaUnit"), a_default, square_metres);
    let lin = metres(linear).unwrap_or(if metric { 1.0 } else { 0.3048 });
    // Design area unit: hectare (metric) or acre (imperial).
    let design_area = if metric { 10_000.0 } else { 4_046.856_422_4 };
    Scales { diameter: d / lin, area: a / design_area }
}

/// Manning's n for a pipe material, from the usual design tables; 0.013 when nothing matches.
pub fn manning_n(material: &str) -> f64 {
    let m = material.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if has(&["corrugated", "cmp", "csp"]) {
        0.024
    } else if has(&["pvc", "pe ", "pe/", "hdpe", "plastic", "polyethylene", "polypropylene", "abs", "frp", "grp"]) || m == "pe" {
        0.011
    } else if has(&["steel", "iron", "ductile"]) {
        0.012
    } else {
        0.013
    }
}

fn number(n: &Node, key: &str) -> Option<f64> {
    n.attr(key).and_then(|t| t.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
}

/// One pipe's ends as the structures declare them.
#[derive(Default, Clone)]
struct Ends {
    out: Option<(String, f64)>,
    inn: Option<(String, f64)>,
}

/// Read every `<PipeNetwork>` under a `<PipeNetworks>` element.
pub(crate) fn read(node: &Node, scales: Scales, out: &mut LandXml) -> Result<()> {
    for net in node.children_named("PipeNetwork") {
        if out.networks.len() >= MAX_ITEMS {
            return Err(Error::TooLarge { what: "the number of pipe networks", got: out.networks.len(), limit: MAX_ITEMS });
        }
        let name = net.attr("name").unwrap_or("Network").to_string();
        let mut warnings = Vec::new();
        let network = read_network(net, &name, scales, &mut warnings)?;
        out.warnings.extend(warnings);
        out.networks.push(network);
    }
    Ok(())
}

fn read_network(net: &Node, name: &str, scales: Scales, warnings: &mut Vec<String>) -> Result<Network> {
    let mut structs: Vec<Structure> = Vec::new();
    let mut inverts: Vec<Vec<(String, String, f64)>> = Vec::new();
    if let Some(list) = net.child("Structs") {
        for (i, s) in list.children_named("Struct").enumerate() {
            if i >= crate::pipes::MAX_ITEMS {
                return Err(Error::TooLarge { what: "the structures of a pipe network", got: i, limit: crate::pipes::MAX_ITEMS });
            }
            let sname = s.attr("name").unwrap_or_default().to_string();
            let c = s.child("Center").map(|c| c.text.split_whitespace().map(str::parse::<f64>).collect::<std::result::Result<Vec<_>, _>>());
            let p = match c {
                Some(Ok(v)) if v.len() >= 2 && v.iter().all(|x| x.is_finite()) => Vec2::new(v[1], v[0]),
                _ => return Err(Error::Format(format!("structure \"{sname}\" of network \"{name}\" has no valid <Center>"))),
            };
            let mut st = Structure::new(sname.clone(), p);
            st.kind = s.attr("desc").unwrap_or_default().to_string();
            st.rim = number(s, "elevRim");
            st.sump = number(s, "elevSump");
            if let Some(c) = s.child("CircStruct") {
                st.diameter = number(c, "diameter").map_or(0.0, |d| (d * scales.diameter).max(0.0));
            }
            let mine: Vec<(String, String, f64)> = s
                .children_named("Invert")
                .filter_map(|v| Some((v.attr("flowDir")?.to_ascii_lowercase(), v.attr("refPipe")?.to_string(), number(v, "elev")?)))
                .collect();
            // A rim below one of its own inverts is a placeholder (Civil 3D writes 0 for the dummy
            // end structures), not a ground level.
            if st.rim.is_some_and(|r| mine.iter().any(|m| m.2 > r)) {
                st.rim = None;
            }
            structs.push(st);
            inverts.push(mine);
        }
    }
    let index: HashMap<String, usize> = structs.iter().enumerate().map(|(i, s)| (s.name.clone(), i)).collect();
    let mut ends: HashMap<String, Ends> = HashMap::new();
    for (s, list) in structs.iter().zip(&inverts) {
        for (dir, pipe, elev) in list {
            let e = ends.entry(pipe.clone()).or_default();
            match dir.as_str() {
                "out" => e.out = Some((s.name.clone(), *elev)),
                "in" => e.inn = Some((s.name.clone(), *elev)),
                _ => {}
            }
        }
    }
    let mut pipes = Vec::new();
    if let Some(list) = net.child("Pipes") {
        for (i, p) in list.children_named("Pipe").enumerate() {
            if i >= crate::pipes::MAX_ITEMS {
                return Err(Error::TooLarge { what: "the pipes of a pipe network", got: i, limit: crate::pipes::MAX_ITEMS });
            }
            let pname = p.attr("name").unwrap_or_default().to_string();
            match read_pipe(p, &pname, &ends, &structs, &index, scales) {
                Ok((pipe, catchment)) => {
                    if let (Some(c), Some(&si)) = (catchment, index.get(&pipe.from)) {
                        structs[si].catchments.push(c);
                    }
                    pipes.push(pipe);
                }
                Err(why) => warnings.push(format!("network \"{name}\": pipe \"{pname}\" is not read: {why}")),
            }
        }
    }
    Network::new(name, structs, pipes).map_err(|e| Error::Format(format!("network \"{name}\": {e}")))
}

fn read_pipe(
    p: &Node,
    name: &str,
    ends: &HashMap<String, Ends>,
    structs: &[Structure],
    index: &HashMap<String, usize>,
    scales: Scales,
) -> std::result::Result<(Pipe, Option<Catchment>), String> {
    let (start, end) = (p.attr("refStart").unwrap_or_default(), p.attr("refEnd").unwrap_or_default());
    for r in [start, end] {
        if !index.contains_key(r) {
            return Err(format!("it joins \"{r}\", which is not a structure of the network"));
        }
    }
    let e = ends.get(name).cloned().unwrap_or_default();
    let pos = |n: &str| index.get(n).and_then(|&i| structs.get(i)).map(|s| s.p);
    let run = match (pos(start), pos(end)) {
        (Some(a), Some(b)) => (a - b).len(),
        _ => 0.0,
    };
    // Civil 3D's slope is the fall over the plan run in the direction of flow.
    let fall = number(p, "slope").map(|s| s * run);
    let (from, to, inv_up, inv_down) = match (e.out, e.inn) {
        (Some((a, ia)), Some((b, ib))) => (a, b, ia, ib),
        (Some((a, ia)), None) => {
            let b = if a == start { end } else { start };
            let f = fall.ok_or("its downstream invert is not given and it has no slope")?;
            (a, b.to_string(), ia, ia - f)
        }
        (None, Some((b, ib))) => {
            let a = if b == end { start } else { end };
            let f = fall.ok_or("its upstream invert is not given and it has no slope")?;
            (a.to_string(), b, ib + f, ib)
        }
        (None, None) => return Err("no structure gives an invert for it, so its flow direction is unknown".into()),
    };
    let (shape, material) = if let Some(c) = p.child("CircPipe") {
        let d = number(c, "diameter").ok_or("its diameter is missing")? * scales.diameter;
        (Shape::Circular { diameter: d }, c.attr("material").unwrap_or_default())
    } else if let Some(r) = p.child("RectPipe") {
        let (w, h) = (number(r, "width").ok_or("its width is missing")?, number(r, "height").ok_or("its height is missing")?);
        (Shape::Rectangular { width: w * scales.diameter, height: h * scales.diameter }, r.attr("material").unwrap_or_default())
    } else {
        return Err("it has no <CircPipe> or <RectPipe> section".into());
    };
    let mut pipe = Pipe::new(name, from, to, shape, inv_up, inv_down);
    pipe.material = material.to_string();
    pipe.n = p
        .children_named("Feature")
        .flat_map(|f| f.children_named("Property"))
        .find(|pr| pr.attr("label") == Some("manningN"))
        .and_then(|pr| number(pr, "value"))
        .filter(|n| *n > 0.0 && *n < 1.0)
        .unwrap_or_else(|| manning_n(material));
    let catchment = p.child("PipeFlow").and_then(|f| {
        let area = number(f, "areaCatchment")? * scales.area;
        (area > 0.0).then(|| Catchment {
            area,
            c: number(f, "runoffCoeff").unwrap_or(0.0).clamp(0.0, 1.0),
            tc: number(f, "timeInlet").unwrap_or(0.0).max(0.0),
        })
    });
    Ok((pipe, catchment))
}

/// Write the networks as `<PipeNetworks>`; diameters go out in millimetres (metric) or inches.
pub(crate) fn write(s: &mut String, doc: &LandXml) {
    let metric = doc.units.metric;
    let (d_out, a_out) = if metric { (1000.0, 10_000.0) } else { (12.0, 43_560.0) };
    s.push_str("  <PipeNetworks>\n");
    for net in &doc.networks {
        let _ = writeln!(s, "    <PipeNetwork name=\"{}\" pipeNetType=\"storm\" alignmentRef=\"\" desc=\"\">\n      <Structs>", escape(&net.name));
        for (si, st) in net.structures().iter().enumerate() {
            let mut attrs = format!("name=\"{}\" desc=\"{}\"", escape(&st.name), escape(&st.kind));
            if let Some(r) = st.rim {
                let _ = write!(attrs, " elevRim=\"{}\"", num(r));
            }
            if let Some(r) = st.sump {
                let _ = write!(attrs, " elevSump=\"{}\"", num(r));
            }
            let _ = writeln!(s, "        <Struct {attrs}>\n          <Center>{} {}</Center>", num(st.p.y), num(st.p.x));
            if st.diameter > 0.0 {
                let _ = writeln!(s, "          <CircStruct diameter=\"{}\"></CircStruct>", num(st.diameter * d_out));
            }
            for &i in net.outgoing(si) {
                if let Some(p) = net.pipes().get(i) {
                    let _ = writeln!(s, "          <Invert elev=\"{}\" flowDir=\"out\" refPipe=\"{}\"></Invert>", num(p.inv_up), escape(&p.name));
                }
            }
            for &i in net.incoming(si) {
                if let Some(p) = net.pipes().get(i) {
                    let _ = writeln!(s, "          <Invert elev=\"{}\" flowDir=\"in\" refPipe=\"{}\"></Invert>", num(p.inv_down), escape(&p.name));
                }
            }
            s.push_str("        </Struct>\n");
        }
        s.push_str("      </Structs>\n      <Pipes>\n");
        for (i, p) in net.pipes().iter().enumerate() {
            let (a, b) = net.ends(i).unwrap_or((0, 0));
            let names = (
                net.structures().get(a).map(|s| s.name.as_str()).unwrap_or_default(),
                net.structures().get(b).map(|s| s.name.as_str()).unwrap_or_default(),
            );
            let g = net.geometry(i);
            let mut attrs = format!("name=\"{}\" refStart=\"{}\" refEnd=\"{}\" desc=\"\"", escape(&p.name), escape(names.0), escape(names.1));
            if let Some(g) = g.filter(|g| g.slope.is_finite()) {
                let _ = write!(attrs, " length=\"{}\" slope=\"{}\"", num(g.length), num(g.slope));
            }
            let _ = writeln!(s, "        <Pipe {attrs}>");
            let material = format!(" material=\"{}\"", escape(&p.material));
            match p.shape {
                Shape::Circular { diameter } => {
                    let _ = writeln!(s, "          <CircPipe diameter=\"{}\"{material}></CircPipe>", num(diameter * d_out));
                }
                Shape::Rectangular { width, height } => {
                    let _ =
                        writeln!(s, "          <RectPipe height=\"{}\" width=\"{}\"{material}></RectPipe>", num(height * d_out), num(width * d_out));
                }
            }
            // The catchments of the upstream structure ride on its first outgoing pipe, summed.
            if net.outgoing(a).first() == Some(&i) {
                let cs = net.structures().get(a).map(|s| s.catchments.as_slice()).unwrap_or_default();
                let area: f64 = cs.iter().map(|c| c.area).sum();
                if area > 0.0 {
                    let ca: f64 = cs.iter().map(|c| c.area * c.c).sum();
                    let tc = cs.iter().map(|c| c.tc).fold(0.0, f64::max);
                    let _ = writeln!(
                        s,
                        "          <PipeFlow flowIn=\"0\" areaCatchment=\"{}\" hglDown=\"0\" hglUp=\"0\" runoffCoeff=\"{}\" timeInlet=\"{}\"></PipeFlow>",
                        num(area * a_out),
                        num(ca / area),
                        num(tc)
                    );
                }
            }
            let _ = writeln!(s, "          <Feature code=\"Forja\"><Property label=\"manningN\" value=\"{}\"/></Feature>\n        </Pipe>", num(p.n));
        }
        s.push_str("      </Pipes>\n    </PipeNetwork>\n");
    }
    s.push_str("  </PipeNetworks>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landxml;

    fn file(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\"><Units><Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" diameterUnit=\"millimeter\"/></Units><PipeNetworks><PipeNetwork name=\"N\">{body}</PipeNetwork></PipeNetworks></LandXML>"
        )
    }

    // Three structures in a row, 50 m apart; the pipes are listed against the flow.
    const BODY: &str = r#"
<Structs>
 <Struct name="S1" desc="Manhole" elevRim="101.5" elevSump="97"><Center>1000 2000</Center><CircStruct diameter="1200"/><Invert elev="99" flowDir="out" refPipe="P1"/></Struct>
 <Struct name="S2" elevRim="101"><Center>1000 2050</Center><Invert elev="98.5" flowDir="in" refPipe="P1"/><Invert elev="98.5" flowDir="out" refPipe="P2"/></Struct>
 <Struct name="End" desc="Dummy" elevRim="0."><Center>1000 2100</Center><Invert elev="98" flowDir="in" refPipe="P2"/></Struct>
</Structs>
<Pipes>
 <Pipe name="P1" refStart="S2" refEnd="S1" length="50.002" slope="0.01"><CircPipe diameter="300" material="Concrete"/><PipeFlow flowIn="0" areaCatchment="20000" runoffCoeff="0.6" timeInlet="7"/></Pipe>
 <Pipe name="P2" refStart="S2" refEnd="End" slope="0.01"><RectPipe height="400" width="600" material="PVC"/></Pipe>
</Pipes>"#;

    #[test]
    fn direction_comes_from_the_inverts_not_from_the_references() {
        let doc = landxml::read(&file(BODY)).unwrap();
        assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
        let net = &doc.networks[0];
        let p1 = &net.pipes()[0];
        assert_eq!((p1.from.as_str(), p1.to.as_str()), ("S1", "S2"));
        assert_eq!((p1.inv_up, p1.inv_down), (99.0, 98.5));
        // Northing first: x is the easting.
        assert_eq!(net.structures()[0].p, Vec2::new(2000.0, 1000.0));
        // Declared length and slope agree with the geometry of the network.
        let g = net.geometry(0).unwrap();
        assert!((g.length - 50.002).abs() < 1e-3 && (g.slope - 0.01).abs() < 1e-9, "{g:?}");
    }

    #[test]
    fn units_materials_and_placeholders() {
        let doc = landxml::read(&file(BODY)).unwrap();
        let net = &doc.networks[0];
        assert_eq!(net.pipes()[0].shape, Shape::Circular { diameter: 0.3 });
        assert_eq!(net.pipes()[1].shape, Shape::Rectangular { width: 0.6, height: 0.4 });
        assert_eq!(net.pipes()[0].n, 0.013);
        assert_eq!(net.pipes()[1].n, 0.011);
        assert_eq!(net.structures()[0].diameter, 1.2);
        // A rim of 0 below the invert is a placeholder.
        assert_eq!(net.structures()[2].rim, None);
        assert_eq!(net.structures()[1].rim, Some(101.0));
        // The catchment of the pipe's upstream structure: 20 000 m² is 2 ha.
        let c = &net.structures()[0].catchments;
        assert_eq!(c.len(), 1);
        assert!((c[0].area - 2.0).abs() < 1e-12 && c[0].c == 0.6 && c[0].tc == 7.0);
    }

    #[test]
    fn a_pipe_with_no_invert_is_left_out_with_a_warning() {
        let body = r#"<Structs><Struct name="A"><Center>0 0</Center></Struct><Struct name="B"><Center>0 10</Center></Struct></Structs>
<Pipes><Pipe name="X" refStart="A" refEnd="B" slope="0.01"><CircPipe diameter="200"/></Pipe><Pipe name="Y" refStart="A" refEnd="Z"><CircPipe diameter="200"/></Pipe></Pipes>"#;
        let doc = landxml::read(&file(body)).unwrap();
        assert!(doc.networks[0].pipes().is_empty());
        assert_eq!(doc.warnings.len(), 2);
        assert!(doc.warnings[0].contains("flow direction") && doc.warnings[1].contains("not a structure"), "{:?}", doc.warnings);
    }

    #[test]
    fn one_known_invert_is_carried_along_the_declared_slope() {
        let body = r#"<Structs><Struct name="A"><Center>0 0</Center><Invert elev="10" flowDir="out" refPipe="X"/></Struct><Struct name="B"><Center>0 100</Center></Struct></Structs>
<Pipes><Pipe name="X" refStart="B" refEnd="A" slope="0.02"><CircPipe diameter="200"/></Pipe></Pipes>"#;
        let doc = landxml::read(&file(body)).unwrap();
        let p = &doc.networks[0].pipes()[0];
        assert_eq!((p.from.as_str(), p.to.as_str()), ("A", "B"));
        assert!((p.inv_down - 8.0).abs() < 1e-12);
    }

    #[test]
    fn written_networks_read_back_the_same() {
        let doc = landxml::read(&file(BODY)).unwrap();
        let text = landxml::write(&doc, "2026-12-10", "12:00:00");
        let back = landxml::read(&text).unwrap();
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        let (a, b) = (&doc.networks[0], &back.networks[0]);
        assert_eq!(a.name, b.name);
        assert_eq!(a.pipes().len(), b.pipes().len());
        for (x, y) in a.pipes().iter().zip(b.pipes()) {
            assert_eq!((&x.name, &x.from, &x.to), (&y.name, &y.from, &y.to));
            assert!((x.inv_up - y.inv_up).abs() < 1e-6 && (x.inv_down - y.inv_down).abs() < 1e-6);
            assert_eq!(x.n, y.n);
            assert_eq!(x.material, y.material);
            match (x.shape, y.shape) {
                (Shape::Circular { diameter: p }, Shape::Circular { diameter: q }) => assert!((p - q).abs() < 1e-9),
                (Shape::Rectangular { width: w1, height: h1 }, Shape::Rectangular { width: w2, height: h2 }) => {
                    assert!((w1 - w2).abs() < 1e-9 && (h1 - h2).abs() < 1e-9)
                }
                other => panic!("shape changed: {other:?}"),
            }
        }
        for (x, y) in a.structures().iter().zip(b.structures()) {
            assert_eq!((&x.name, x.rim, x.sump), (&y.name, y.rim, y.sump));
            assert!((x.p - y.p).len() < 1e-6);
            assert_eq!(x.catchments.len(), y.catchments.len());
        }
    }

    #[test]
    fn imperial_files_scale_inches_and_acres() {
        let src = "<LandXML version=\"1.2\"><Units><Imperial areaUnit=\"squareFoot\" linearUnit=\"foot\" diameterUnit=\"inch\"/></Units><PipeNetworks><PipeNetwork name=\"I\"><Structs><Struct name=\"A\"><Center>0 0</Center><Invert elev=\"10\" flowDir=\"out\" refPipe=\"X\"/></Struct><Struct name=\"B\"><Center>0 100</Center><Invert elev=\"9\" flowDir=\"in\" refPipe=\"X\"/></Struct></Structs><Pipes><Pipe name=\"X\" refStart=\"A\" refEnd=\"B\"><CircPipe diameter=\"18\"/><PipeFlow areaCatchment=\"43560\" runoffCoeff=\"0.5\" timeInlet=\"5\"/></Pipe></Pipes></PipeNetwork></PipeNetworks></LandXML>";
        let doc = landxml::read(src).unwrap();
        let net = &doc.networks[0];
        assert_eq!(net.pipes()[0].shape, Shape::Circular { diameter: 1.5 });
        assert!((net.structures()[0].catchments[0].area - 1.0).abs() < 1e-9);
    }

    #[test]
    fn broken_networks_are_errors_not_panics() {
        for body in [
            r#"<Structs><Struct name="A"/></Structs>"#,
            r#"<Structs><Struct name="A"><Center>x y</Center></Struct></Structs>"#,
            r#"<Structs><Struct name="A"><Center>0 0</Center></Struct><Struct name="A"><Center>1 1</Center></Struct></Structs>"#,
        ] {
            assert!(landxml::read(&file(body)).is_err(), "{body}");
        }
        // A loop given by the inverts.
        let body = r#"<Structs><Struct name="A"><Center>0 0</Center><Invert elev="2" flowDir="out" refPipe="X"/><Invert elev="1" flowDir="in" refPipe="Y"/></Struct><Struct name="B"><Center>0 9</Center><Invert elev="1" flowDir="in" refPipe="X"/><Invert elev="2" flowDir="out" refPipe="Y"/></Struct></Structs>
<Pipes><Pipe name="X" refStart="A" refEnd="B"><CircPipe diameter="100"/></Pipe><Pipe name="Y" refStart="B" refEnd="A"><CircPipe diameter="100"/></Pipe></Pipes>"#;
        let e = landxml::read(&file(body)).unwrap_err();
        assert!(e.to_string().contains("loop"), "{e}");
        // Unknown units are warned about, not trusted.
        let src = "<LandXML version=\"1.2\"><Units><Metric areaUnit=\"furlong\" linearUnit=\"meter\" diameterUnit=\"parsec\"/></Units><PipeNetworks/></LandXML>";
        assert_eq!(landxml::read(src).unwrap().warnings.len(), 2);
    }
}
