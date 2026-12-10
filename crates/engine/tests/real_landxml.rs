//! A corridor on a real LandXML written by a commercial program (a Civil 3D tutorial drawing).
//!
//! The file is not in the repository: point `FORJA_REAL_LANDXML` at a LandXML with an alignment, a
//! finished-grade profile (`ProfAlign`) and an existing-ground profile (`ProfSurf`) and the test
//! checks what the other program computed against what Forja computes; without the variable it
//! skips. Civil 3D's own numbers are the reference: the alignment length it wrote, and the
//! parabolic curve geometry of its profile.

use forja_engine::Session;
use serde_json::{Value, json};

fn nums(text: &str) -> Vec<f64> {
    text.split_whitespace().filter_map(|t| t.parse().ok()).collect()
}

/// The text between `<tag ...>` (the first match at or after `from`) and `</tag>`, with its start.
fn element<'a>(xml: &'a str, tag: &str, from: usize) -> Option<(&'a str, usize)> {
    let open = xml.get(from..)?.find(&format!("<{tag}"))? + from;
    let body = xml.get(open..)?.find('>')? + open + 1;
    let close = xml.get(body..)?.find(&format!("</{tag}>"))? + body;
    Some((xml.get(body..close)?, close))
}

fn attr(xml: &str, tag: &str, name: &str) -> Option<f64> {
    let t = xml.get(xml.find(&format!("<{tag} "))?..)?;
    let t = t.get(..t.find('>')?)?;
    let v = t.get(t.find(&format!(" {name}=\""))? + name.len() + 3..)?;
    v.get(..v.find('"')?)?.parse().ok()
}

fn elev(s: &mut Session, h: &str, st: f64) -> f64 {
    s.execute("profileelev", &json!({ "handle": h, "station": st })).unwrap()["elevation"].as_f64().unwrap()
}

/// The PVIs Civil 3D wrote (station, elevation, curve length, 0 for none), checked against Forja's profile.
fn check_profile(s: &mut Session, h: &str, prof: &str) {
    let mut pvis: Vec<(f64, f64, f64)> = Vec::new(); // station, elevation, curve length (0 for none)
    let mut at = 0;
    while let Some(i) =
        prof.get(at..).and_then(|t| t.find("<PVI>").map(|k| (k, "PVI")).into_iter().chain(t.find("<ParaCurve").map(|k| (k, "ParaCurve"))).min())
    {
        let (tag, start) = (i.1, at + i.0);
        let (body, end) = element(prof, tag, start).unwrap();
        let v = nums(body);
        let len = if tag == "ParaCurve" { attr(prof.get(start..).unwrap(), "ParaCurve", "length").unwrap() } else { 0.0 };
        pvis.push((v[0], v[1], len));
        at = end;
    }
    assert!(pvis.len() >= 4, "{pvis:?}");
    assert!((elev(s, h, pvis[0].0) - pvis[0].1).abs() < 1e-9);
    let last = pvis.last().unwrap();
    assert!((elev(s, h, last.0) - last.1).abs() < 1e-9);
    let grade = |a: (f64, f64, f64), b: (f64, f64, f64)| (b.1 - a.1) / (b.0 - a.0);
    for k in 1..pvis.len() - 1 {
        if pvis[k].2 == 0.0 {
            continue;
        }
        let (g1, g2) = (grade(pvis[k - 1], pvis[k]), grade(pvis[k], pvis[k + 1]));
        let expect = pvis[k].1 + (g2 - g1) * pvis[k].2 / 8.0;
        let got = elev(s, h, pvis[k].0);
        assert!((got - expect).abs() < 1e-6, "PVI {k}: Forja {got}, parabola formula {expect}");
    }
}

#[test]
fn a_civil_3d_alignment_profile_and_ground_give_a_consistent_corridor() {
    let Ok(path) = std::env::var("FORJA_REAL_LANDXML") else {
        eprintln!("skipped: set FORJA_REAL_LANDXML to a Civil 3D LandXML to run this");
        return;
    };
    let xml = std::fs::read_to_string(&path).unwrap();
    let declared = attr(&xml, "Alignment", "length").expect("the file declares the alignment length");

    let mut s = Session::new();
    let r = s.execute("landxmlin", &json!({ "path": path })).unwrap();
    assert_eq!(r["alignments"].as_array().unwrap().len(), 1, "{r}");
    assert!(r["warnings"].as_array().unwrap().is_empty(), "{r}");
    let h = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, forja_doc::EntityKind::LwPolyline(_))).map(|e| e.handle.hex()).unwrap();

    // The length Civil 3D computed, to a thousandth of a foot.
    assert!(s.execute("alignlocate", &json!({ "handle": h, "station": declared - 0.001 })).is_ok());
    assert!(s.execute("alignlocate", &json!({ "handle": h, "station": declared + 0.001 })).is_err());

    // The profile: the ends are tangent points, and a parabola's elevation at its PVI is
    // z + (g2 - g1) L / 8 (independent of how Forja builds the curve).
    let (prof, _) = element(&xml, "ProfAlign", 0).unwrap();
    check_profile(&mut s, &h, prof);

    // The existing ground is a profile too: extrude it across the alignment into a surface.
    let (ground, _) = element(&xml, "PntList2D", 0).unwrap();
    let g = nums(ground);
    let mut pts = Vec::new();
    let pairs: Vec<&[f64]> = g.as_chunks::<2>().0.iter().map(|p| p.as_slice()).collect();
    let last = pairs.len() - 1;
    for pair in pairs.iter().enumerate().filter(|(i, _)| i % 4 == 0 || *i == last).map(|(_, p)| *p) {
        for off in [-300.0, -200.0, -100.0, 0.0, 100.0, 200.0, 300.0] {
            let p = s.execute("alignlocate", &json!({ "handle": h, "station": pair[0].min(declared), "offset": off })).unwrap();
            pts.push(json!([p["point"][0], p["point"][1], pair[1]]));
        }
    }
    // Real ground reaches past the end of the road: continue the last section 30 ft along the
    // final tangent, so the end section is not on the very edge of the surface.
    let mut end = |off: f64, st: f64| s.execute("alignlocate", &json!({ "handle": h, "station": st, "offset": off })).unwrap()["point"].clone();
    let z_end = pairs[last][1];
    for off in [-300.0, -200.0, -100.0, 0.0, 100.0, 200.0, 300.0] {
        let (a, b) = (end(off, declared - 1.0), end(off, declared));
        let (dx, dy) = (b[0].as_f64().unwrap() - a[0].as_f64().unwrap(), b[1].as_f64().unwrap() - a[1].as_f64().unwrap());
        pts.push(json!([b[0].as_f64().unwrap() + dx * 30.0, b[1].as_f64().unwrap() + dy * 30.0, z_end]));
    }
    s.execute("surfcreate", &json!({ "points": pts, "layer": "EG" })).unwrap();
    let asm = json!({ "subs": [{ "type": "lane", "width": 12, "slope": -0.02 }, { "type": "shoulder", "width": 6, "slope": -0.04 }, { "type": "daylight", "cut": 3, "fill": 3, "maxWidth": 120 }] });
    let c = s.execute("corridor", &json!({ "handle": h, "assembly": asm, "surface": "EG", "step": 25, "draw": ["features"] })).unwrap();
    assert!(c["sections"].as_u64().unwrap() > 90, "{c}");
    assert_eq!(c["incomplete"], 0, "{c}");
    for side in ["left", "right"] {
        assert_eq!(c["daylight"][side]["tooWide"], 0, "{c}");
        assert_eq!(c["daylight"][side]["outsideSurface"], 0, "{c}");
    }
    assert!(c["cut"].as_f64().unwrap() > 0.0 && c["fill"].as_f64().unwrap() > 0.0, "{c}");

    // Every point of the daylight lines lies on the ground surface.
    let mut checked = 0;
    for e in s.doc().unwrap().model.iter().filter(|e| e.common.layer == "C-ROAD-DAYLIGHT").map(|e| e.kind.clone()).collect::<Vec<_>>() {
        let forja_doc::EntityKind::Polyline3d(pl) = e else { continue };
        for q in &pl.points {
            let z: Value = s.execute("surfelev", &json!({ "surface": "EG", "at": [q.x, q.y] })).unwrap();
            let ground = z["elevation"].as_f64().expect("a daylight point is on the surface");
            assert!((ground - q.z).abs() < 1e-5, "daylight at ({}, {}) is {} but the ground is {ground}", q.x, q.y, q.z);
            checked += 1;
        }
    }
    assert!(checked > 180, "{checked}");

    // Where the road is well above (below) the ground at both ends of an interval, that interval is
    // fill (cut).
    let rows = c["volumes"].as_array().unwrap();
    let delta = |s: &mut Session, st: f64| {
        let p = s.execute("alignlocate", &json!({ "handle": h, "station": st })).unwrap();
        let ground = s.execute("surfelev", &json!({ "surface": "EG", "at": p["point"] })).unwrap()["elevation"].as_f64().unwrap();
        elev(s, &h, st) - ground
    };
    let (mut fills, mut cuts) = (0, 0);
    for row in rows {
        let (a, b) = (delta(&mut s, row["from"].as_f64().unwrap()), delta(&mut s, row["to"].as_f64().unwrap()));
        if a > 0.2 && b > 0.2 {
            assert!(row["fill"].as_f64().unwrap() > row["cut"].as_f64().unwrap(), "{row}");
            fills += 1;
        }
        if a < -0.2 && b < -0.2 {
            assert!(row["cut"].as_f64().unwrap() > row["fill"].as_f64().unwrap(), "{row}");
            cuts += 1;
        }
    }
    assert!(fills + cuts >= 8, "only {fills} fill and {cuts} cut intervals were checked");
    eprintln!("real LandXML: {} sections, {fills} fill and {cuts} cut intervals checked, {checked} daylight points on the ground", c["sections"]);
}
