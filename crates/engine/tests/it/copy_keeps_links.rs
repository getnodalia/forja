//! Copying objects together with what is tied to them keeps the ties between the copies: a hatch
//! with its boundary, a dimension with its object, the members of a group.

use forja_doc::{EntityKind, Handle};
use forja_engine::Session;
use serde_json::{Value, json};

fn handle(v: &Value) -> Handle {
    Handle::parse_hex(v.as_str().unwrap()).unwrap()
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> Handle {
    handle(&s.execute("line", &json!({"points": [a, b]})).unwrap()["handles"][0])
}

fn circle(s: &mut Session, x: f64) -> Handle {
    handle(&s.execute("circle", &json!({"center": [x, 0], "radius": 2})).unwrap()["handle"])
}

/// COPY `hs` by 0,20 and return the copies, in the same order.
fn copy(s: &mut Session, hs: &[Handle]) -> Vec<Handle> {
    let hex: Vec<String> = hs.iter().map(|h| h.hex()).collect();
    let r = s.execute("copy", &json!({"handles": hex, "delta": [0, 20]})).unwrap();
    r["handles"].as_array().unwrap().iter().map(handle).collect()
}

#[test]
fn a_hatch_copied_with_its_boundary_follows_the_copy() {
    let mut s = Session::new();
    let c = circle(&mut s, 0.0);
    let h = handle(&s.execute("hatch", &json!({"handles": [c.hex()]})).unwrap()["handle"]);
    let made = copy(&mut s, &[c, h]);
    let sources = |s: &Session, h: Handle| {
        let EntityKind::Hatch(x) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not a hatch") };
        (x.associative, x.loops[0].sources.clone())
    };
    assert_eq!(sources(&s, made[1]), (true, vec![made[0]]));
    assert_eq!(sources(&s, h), (true, vec![c]));
    // Moving the copied boundary takes its hatch along, not the original one.
    s.execute("move", &json!({"handles": [made[0].hex()], "delta": [30, 0]})).unwrap();
    let left = |s: &Session, h: Handle| {
        let EntityKind::Hatch(x) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not a hatch") };
        x.loops[0].vertices.iter().map(|v| v.p.x).fold(f64::INFINITY, f64::min)
    };
    assert!((left(&s, made[1]) - 28.0).abs() < 0.1, "{}", left(&s, made[1]));
    assert!((left(&s, h) + 2.0).abs() < 0.1, "{}", left(&s, h));
}

#[test]
fn a_dimension_copied_with_its_object_follows_the_copy() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let d = handle(&s.execute("dimlinear", &json!({"p1": [0, 0], "p2": [10, 0], "at": [5, 3]})).unwrap()["handle"]);
    let made = copy(&mut s, &[l, d]);
    let dim = |s: &Session, h: Handle| {
        let EntityKind::Dimension(x) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not a dimension") };
        x.clone()
    };
    let tied: Vec<Handle> = dim(&s, made[1]).assoc.iter().map(|a| a.handle).collect();
    assert_eq!(tied, [made[0], made[0]]);
    s.execute("scale", &json!({"handles": [made[0].hex()], "base": [0, 20], "factor": 2})).unwrap();
    assert!((dim(&s, made[1]).measurement - 20.0).abs() < 1e-9, "{}", dim(&s, made[1]).measurement);
    assert!((dim(&s, d).measurement - 10.0).abs() < 1e-9);
}

#[test]
fn copying_a_whole_group_makes_a_new_group() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 1.0], [10.0, 1.0]);
    s.execute("group", &json!({"name": "Pair", "handles": [a.hex(), b.hex()]})).unwrap();
    s.execute("setvar", &json!({"name": "PICKSTYLE", "value": 0})).unwrap();
    let made = copy(&mut s, &[a, b]);
    let groups = |s: &Session| s.doc().unwrap().groups.iter().map(|g| (g.name.clone(), g.members.clone())).collect::<Vec<_>>();
    assert_eq!(groups(&s), [("Pair".to_string(), vec![a, b]), ("*A1".to_string(), made.clone())]);
    // One member on its own makes none; MIRROR keeping the source copies the group too.
    copy(&mut s, &[a]);
    assert_eq!(groups(&s).len(), 2);
    s.execute("mirror", &json!({"handles": [a.hex(), b.hex()], "p1": [20, 0], "p2": [20, 1]})).unwrap();
    assert_eq!(groups(&s).len(), 3);
    assert_eq!(groups(&s)[2].0, "*A2");
    // The copies and their group go in one undo step.
    s.undo().unwrap();
    assert_eq!(groups(&s).len(), 2);
}

/// What `entity` queries and LIST report follows too, not just what is drawn.
#[test]
fn an_associative_dimension_remeasures_when_its_object_changes() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let d = handle(&s.execute("dimaligned", &json!({"p1": [0, 0], "p2": [10, 0], "at": [5, 3]})).unwrap()["handle"]);
    s.execute("scale", &json!({"handles": [l.hex()], "base": [0, 0], "factor": 3})).unwrap();
    let EntityKind::Dimension(x) = &s.doc().unwrap().entity(d).unwrap().kind else { panic!("not a dimension") };
    assert!((x.measurement - 30.0).abs() < 1e-9, "{}", x.measurement);
}

/// Selecting the dimension along with its object, or on its own, is the usual way to SCALE.
#[test]
fn a_scaled_dimension_is_remeasured_too() {
    let mut s = Session::new();
    let l = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let d = handle(&s.execute("dimaligned", &json!({"p1": [0, 0], "p2": [10, 0], "at": [5, 3]})).unwrap()["handle"]);
    let measured = |s: &Session| {
        let EntityKind::Dimension(x) = &s.doc().unwrap().entity(d).unwrap().kind else { panic!("not a dimension") };
        x.measurement
    };
    s.execute("scale", &json!({"handles": [l.hex(), d.hex()], "base": [0, 0], "factor": 3})).unwrap();
    assert!((measured(&s) - 30.0).abs() < 1e-9, "{}", measured(&s));
    s.execute("scale", &json!({"handles": [d.hex()], "base": [0, 0], "factor": 2})).unwrap();
    assert!((measured(&s) - 60.0).abs() < 1e-9, "{}", measured(&s));
}
