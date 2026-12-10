// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::{Value, json};

use super::*;
use crate::Session;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Flat ground at z = 0 over x -60..160, y -60..60, a straight alignment of 100 m along x with a
/// level profile at `z`.
fn road(z: f64) -> (Session, String) {
    let mut s = Session::new();
    let mut pts = Vec::new();
    for i in 0..=11 {
        for j in 0..=6 {
            pts.push(json!([-60.0 + 20.0 * f64::from(i), -60.0 + 20.0 * f64::from(j), 0.0]));
        }
    }
    s.execute("surfcreate", &json!({ "points": pts })).unwrap();
    s.execute("alignpi", &json!({ "pis": [[0, 0], [100, 0]], "name": "Main" })).unwrap();
    let h = first_alignment(&s);
    s.execute("profileset", &json!({ "pvis": [[0, z], [100, z]], "handle": h })).unwrap();
    (s, h)
}

fn first_alignment(s: &Session) -> String {
    crate::cmd::civil::scan(s, |h, _, k| matches!(k, EntityKind::LwPolyline(_)).then_some(h)).unwrap()[0].hex()
}

fn lane_road() -> Value {
    json!({ "subs": [{ "type": "lane", "width": 3.5, "slope": -0.02 }, { "type": "daylight", "cut": 2, "fill": 2 }] })
}

fn count(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count()
}

#[test]
fn a_corridor_is_built_measured_and_drawn() {
    let (mut s, h) = road(1.0);
    let r = s.execute("corridor", &json!({ "handle": h, "assembly": lane_road(), "step": 25.0, "superelevation": false })).unwrap();
    assert_eq!(r["sections"], 5);
    let edge = 1.0 - 0.07;
    let side = 3.5 * (1.0 + edge) / 2.0 + edge * edge;
    assert!(close(r["fill"].as_f64().unwrap(), 2.0 * side * 100.0, 1e-4), "{r}");
    assert_eq!(r["cut"].as_f64().unwrap(), 0.0);
    assert!(close(r["net"].as_f64().unwrap(), -r["fill"].as_f64().unwrap(), 1e-9));
    assert_eq!(r["daylight"]["left"]["found"], 5);
    assert_eq!(r["incomplete"], 0);
    assert_eq!(r["volumes"].as_array().unwrap().len(), 4);
    // Five feature lines of five points; the surface is two triangles per quad.
    assert_eq!(r["featureLines"].as_array().unwrap().len(), 5);
    assert_eq!(count(&s, "C-ROAD-CL"), 1);
    assert_eq!(count(&s, "C-ROAD-LANE"), 2);
    assert_eq!(r["faces"], 2 * 4 * 4);
    assert_eq!(count(&s, "C-ROAD-TIN"), 32);
    let line = s.doc().unwrap().model.iter().find(|e| e.common.layer == "C-ROAD-CL").unwrap();
    let EntityKind::Polyline3d(pl) = &line.kind else { panic!("a feature line is a 3D polyline") };
    assert_eq!(pl.points.len(), 5);
    assert!(pl.points.iter().all(|q| close(q.z, 1.0, 1e-9) && close(q.y, 0.0, 1e-9)));
}

#[test]
fn computing_only_draws_nothing_and_undo_takes_back_what_was_drawn() {
    let (mut s, h) = road(1.0);
    let before = s.doc().unwrap().model.iter().count();
    let r = s.execute("corridor", &json!({ "handle": h, "assembly": lane_road(), "draw": [], "superelevation": false })).unwrap();
    assert_eq!(r["faces"], 0);
    assert_eq!(s.doc().unwrap().model.iter().count(), before);
    s.execute("corridor", &json!({ "handle": h, "assembly": lane_road(), "superelevation": false })).unwrap();
    assert!(s.doc().unwrap().model.iter().count() > before);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(s.doc().unwrap().model.iter().count(), before);
}

#[test]
fn superelevation_is_stored_on_the_alignment_and_used_by_following_lanes() {
    let mut s = Session::new();
    s.execute("alignpi", &json!({ "pis": [[0, 0], [300, 0, 200, 60], [500, -200]], "name": "Curvy" })).unwrap();
    let h = first_alignment(&s);
    s.execute("profileset", &json!({ "handle": h, "pvis": [[0, 10], [600, 10]] })).unwrap();
    let r = s.execute("superelevation", &json!({ "handle": h, "full": 0.06 })).unwrap();
    assert_eq!(r["curves"], 1);
    assert!(r["entries"].as_u64().unwrap() >= 8);
    // Redefining the profile keeps the table.
    s.execute("profileset", &json!({ "handle": h, "pvis": [[0, 10], [600, 10]] })).unwrap();
    let c = s
        .execute("corridor", &json!({ "handle": h, "draw": [], "assembly": { "subs": [{ "type": "lane", "width": 3.5, "slope": -0.02 }] } }))
        .unwrap();
    assert_eq!(c["superelevation"], true);
    let off = s
        .execute("corridor", &json!({ "handle": h, "draw": [], "superelevation": false, "assembly": { "subs": [{ "type": "lane", "width": 3.5 }] } }))
        .unwrap();
    assert_eq!(off["superelevation"], false);
    // It survives a DXF round trip.
    let bytes = forja_io::write(s.doc().unwrap(), "s.dxf").unwrap();
    let mut t = Session::new();
    *t.doc_mut().unwrap() = forja_io::read(&bytes, "s.dxf").unwrap();
    let h2 = first_alignment(&t);
    let again = t.execute("corridor", &json!({ "handle": h2, "draw": [], "assembly": { "subs": [{ "type": "lane", "width": 3.5 }] } })).unwrap();
    assert_eq!(again["superelevation"], true);
    // Clearing removes it; a manual table is accepted.
    s.execute("superelevation", &json!({ "handle": h, "clear": true })).unwrap();
    let c = s.execute("corridor", &json!({ "handle": h, "draw": [], "assembly": { "subs": [{ "type": "lane", "width": 3.5 }] } })).unwrap();
    assert_eq!(c["superelevation"], false);
    let r = s.execute("superelevation", &json!({ "handle": h, "table": [[0, -0.02, -0.02], [600, 0.04, -0.04]] })).unwrap();
    assert_eq!(r["entries"], 2);
}

#[test]
fn bad_corridor_input_is_an_error() {
    let (mut s, h) = road(1.0);
    let err = |s: &mut Session, p: Value| s.execute("corridor", &p).is_err();
    assert!(err(&mut s, json!({})), "no assembly");
    assert!(err(&mut s, json!({ "assembly": 5 })) || err(&mut s, json!({ "assembly": { "left": 5 } })));
    assert!(err(&mut s, json!({ "assembly": { "subs": [{ "type": "road" }] } })), "unknown type");
    assert!(err(&mut s, json!({ "assembly": { "subs": [{ "type": "lane" }] } })), "no width");
    assert!(err(&mut s, json!({ "assembly": { "subs": [{ "type": "lane", "width": -1 }] } })));
    assert!(err(&mut s, json!({ "assembly": { "subs": [{ "type": "lane", "width": "wide" }] } })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "step": 0 })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "step": 1e-9 })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "from": "start" })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "draw": 7 })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "surface": "NO-SUCH-LAYER" })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "profile": "ghost" })));
    assert!(err(&mut s, json!({ "handle": h, "assembly": lane_road(), "layer": "bad<layer" })));
    // A daylight with no surface to meet.
    let mut bare = Session::new();
    bare.execute("alignpi", &json!({ "pis": [[0, 0], [100, 0]] })).unwrap();
    let hb = first_alignment(&bare);
    bare.execute("profileset", &json!({ "handle": hb, "pvis": [[0, 1], [100, 1]] })).unwrap();
    assert!(bare.execute("corridor", &json!({ "handle": hb, "assembly": lane_road() })).is_err(), "daylight with no surface");
    let flat = json!({ "handle": hb, "assembly": { "subs": [{ "type": "lane", "width": 3.0 }] } });
    assert!(bare.execute("corridor", &flat).is_ok(), "no daylight needs no surface");
    bare.execute("profileset", &json!({ "handle": hb, "name": "Other", "pvis": [[0, 1], [100, 2]] })).unwrap();
    assert!(bare.execute("corridor", &json!({ "handle": hb, "profile": "ghost", "assembly": lane_road() })).is_err());
    // Not an alignment.
    let mut s2 = Session::new();
    let line = s2.execute("line", &json!({ "points": [[0, 0], [1, 1]] })).unwrap();
    let _ = line;
    let lh = s2.doc().unwrap().model.iter().next().unwrap().handle.hex();
    assert!(s2.execute("corridor", &json!({ "handle": lh, "assembly": lane_road() })).is_err());
}

#[test]
fn section_views_draw_the_ground_and_the_design_for_each_station() {
    let (mut s, h) = road(1.0);
    let r =
        s.execute("corridorsections", &json!({ "handle": h, "assembly": lane_road(), "superelevation": false, "step": 50.0, "columns": 3 })).unwrap();
    assert_eq!(r["views"], 3);
    assert_eq!(count(&s, "C-ROAD-SECT-FRAME"), 3);
    assert_eq!(count(&s, "C-ROAD-SECT-DSGN"), 3);
    assert_eq!(count(&s, "C-ROAD-SECT-GND"), 3);
    assert_eq!(count(&s, "C-ROAD-SECT-TEXT"), 6);
    let titles: Vec<String> = s
        .doc()
        .unwrap()
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Text(t) if t.value.starts_with("STA") => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["STA 0+000.00", "STA 0+050.00", "STA 0+100.00"]);
    // Named stations pick the nearest section; too many views are refused.
    let r = s.execute("corridorsections", &json!({ "handle": h, "assembly": lane_road(), "superelevation": false, "stations": [49.0] })).unwrap();
    assert_eq!(r["views"], 1);
    assert!(s.execute("corridorsections", &json!({ "handle": h, "assembly": lane_road(), "stations": "all" })).is_err());
    assert!(s.execute("corridorsections", &json!({ "handle": h, "assembly": lane_road(), "step": 0.2 })).is_err());
    assert!(s.execute("corridorsections", &json!({ "handle": h, "assembly": lane_road(), "hScale": 0 })).is_err());
}

#[test]
fn design_criteria_are_checked_only_where_a_limit_is_given() {
    let mut s = Session::new();
    s.execute("alignpi", &json!({ "pis": [[0, 0], [300, 0, 60, 20], [500, 150, 150, 0], [900, 150]], "name": "A" })).unwrap();
    let h = first_alignment(&s);
    s.execute("profileset", &json!({ "handle": h, "pvis": [[0, 100], [200, 112, "parabola", 80], [400, 100], [600, 100]] })).unwrap();
    let r = s.execute("designcheck", &json!({ "handle": h })).unwrap();
    assert_eq!(r["ok"], true);
    let r = s.execute("designcheck", &json!({ "handle": h, "minRadius": 100, "minSpiral": 30, "maxGrade": 0.05, "minKCrest": 40 })).unwrap();
    assert_eq!(r["ok"], false);
    let kinds: Vec<&str> = r["issues"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"radius") && kinds.contains(&"spiral") && kinds.contains(&"grade") && kinds.contains(&"k"), "{kinds:?}");
    // 12 m over 200 m is 6 %: a 7 % limit passes; the crest 6 % to -6 % over 80 m has K 80/12 = 6.67.
    let r = s.execute("designcheck", &json!({ "handle": h, "maxGrade": 0.07 })).unwrap();
    assert_eq!(r["ok"], true);
    let r = s.execute("designcheck", &json!({ "handle": h, "minKCrest": 6.0 })).unwrap();
    assert_eq!(r["ok"], true);
    let r = s.execute("designcheck", &json!({ "handle": h, "minKCrest": 7.0 })).unwrap();
    assert_eq!(r["issues"][0]["kind"], "k");
    assert!(close(r["issues"][0]["value"].as_f64().unwrap(), 80.0 / 12.0, 1e-9));
    assert!(s.execute("designcheck", &json!({ "handle": h, "minRadius": -5 })).is_err());
    // Grade limits need a profile.
    let mut bare = Session::new();
    bare.execute("alignpi", &json!({ "pis": [[0, 0], [100, 0]] })).unwrap();
    let hb = first_alignment(&bare);
    assert!(bare.execute("designcheck", &json!({ "handle": hb, "maxGrade": 0.05 })).is_err());
    assert_eq!(bare.execute("designcheck", &json!({ "handle": hb, "minRadius": 10 })).unwrap()["profileChecked"], false);
}
