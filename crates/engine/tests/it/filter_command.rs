//! FILTER: selecting by conditions joined with AND, OR, XOR and NOT, applied to the drawing, to a
//! selection or to what is picked at "Select objects".

use forja_engine::doc::Handle;
use forja_engine::{Input, Session};
use serde_json::{Value, json};

/// Two lines (5 and 10 long), circles of radius 2 and 7, the last one red and on "Walls", and a
/// line on "Walls".
fn drawing() -> (Session, Vec<Handle>) {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Walls" })).unwrap();
    s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    s.execute("line", &json!({ "points": [[0, 0], [3, 4]] })).unwrap();
    s.execute("circle", &json!({ "center": [0, 0], "radius": 2 })).unwrap();
    s.execute("circle", &json!({ "center": [5, 5], "radius": 7 })).unwrap();
    s.execute("line", &json!({ "points": [[0, 9], [1, 9]] })).unwrap();
    let hs: Vec<Handle> = s.doc().unwrap().model.iter().map(|e| e.handle).collect();
    s.execute("properties.set", &json!({ "handles": [hs[3].hex(), hs[4].hex()], "layer": "Walls" })).unwrap();
    s.execute("properties.set", &json!({ "handles": [hs[3].hex()], "color": 1 })).unwrap();
    s.set_selection(Vec::new());
    (s, hs)
}

fn picked(s: &mut Session, hs: &[Handle], criteria: Value) -> Vec<usize> {
    s.execute("filter", &json!({ "criteria": criteria })).unwrap();
    let mut out: Vec<usize> = s.selection().iter().filter_map(|h| hs.iter().position(|x| x == h)).collect();
    out.sort_unstable();
    out
}

#[test]
fn conditions_combine_with_and_or_xor_and_not() {
    let (mut s, hs) = drawing();
    let line = json!({ "property": "type", "value": "Line" });
    let walls = json!({ "property": "layer", "value": "walls" });
    // A list is an AND, as in AutoCAD's dialog.
    assert_eq!(picked(&mut s, &hs, json!([line, walls])), [4]);
    assert_eq!(picked(&mut s, &hs, json!({ "any": [line, walls] })), [0, 1, 3, 4]);
    assert_eq!(picked(&mut s, &hs, json!({ "xor": [line, walls] })), [0, 1, 3]);
    assert_eq!(picked(&mut s, &hs, json!({ "not": { "any": [line, walls] } })), [2]);
    assert_eq!(picked(&mut s, &hs, json!([{ "not": walls }, { "all": [line, { "property": "length", "operator": ">", "value": 6 }] }])), [0]);
}

#[test]
fn relational_operators_include_the_limit() {
    let (mut s, hs) = drawing();
    let len = |op: &str, v: f64| json!([{ "property": "length", "operator": op, "value": v }]);
    assert_eq!(picked(&mut s, &hs, len(">=", 5.0)), [0, 1]);
    assert_eq!(picked(&mut s, &hs, len(">", 5.0)), [0]);
    assert_eq!(picked(&mut s, &hs, len("<=", 5.0)), [1, 4]);
    assert_eq!(picked(&mut s, &hs, len("<", 5.0)), [4]);
    // A coordinate, a wildcard and a colour by name.
    assert_eq!(picked(&mut s, &hs, json!([{ "property": "centerX", "operator": ">=", "value": 5 }])), [3]);
    assert_eq!(picked(&mut s, &hs, json!([{ "property": "layer", "operator": "*", "value": "W*" }])), [3, 4]);
    assert_eq!(picked(&mut s, &hs, json!([{ "property": "color", "value": "red" }])), [3]);
}

#[test]
fn applies_to_a_selection_and_skips_what_cannot_be_selected() {
    let (mut s, hs) = drawing();
    let line = json!([{ "property": "type", "value": "Line" }]);
    s.set_selection(vec![hs[0], hs[2], hs[4]]);
    let r = s.execute("filter", &json!({ "criteria": line, "applyTo": "selection" })).unwrap();
    assert_eq!((r["selected"].as_u64(), r["filteredOut"].as_u64()), (Some(2), Some(1)));
    assert_eq!(s.selection(), vec![hs[0], hs[4]]);
    let r = s.execute("filter", &json!({ "criteria": line, "handles": [hs[1].hex(), hs[3].hex()] })).unwrap();
    assert_eq!((r["selected"].as_u64(), r["filteredOut"].as_u64()), (Some(1), Some(1)));
    // Objects on a layer that is off are not in the drawing's candidates.
    s.execute("layer.set", &json!({ "name": "Walls", "on": false })).unwrap();
    s.execute("filter", &json!({ "criteria": line })).unwrap();
    assert_eq!(s.selection(), vec![hs[0], hs[1]]);
}

#[test]
fn typed_it_filters_what_is_picked() {
    let (mut s, hs) = drawing();
    s.execute("filter.set", &json!({ "criteria": [{ "property": "type", "value": "Circle" }] })).unwrap();
    s.start("filter.apply").unwrap();
    assert!(s.prompt_text().contains("Select objects"), "{}", s.prompt_text());
    s.input(Input::Pick(hs.clone())).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.selection(), vec![hs[2], hs[3]]);
    let log = s.log.join("\n");
    for line in ["Applying filter to selection.", "3 were filtered out.", "Exiting filtered selection."] {
        assert!(log.contains(line), "{line}: {log}");
    }
}

#[test]
fn an_object_gives_its_own_conditions() {
    let (mut s, hs) = drawing();
    let r = s.execute("filter.from", &json!({ "handles": [hs[3].hex()] })).unwrap();
    let c = r["criteria"].as_array().unwrap().clone();
    assert!(c.iter().any(|t| t["property"] == "radius" && t["value"] == 7.0), "{c:?}");
    assert!(!c.iter().any(|t| t["property"] == "handle"), "a handle would only ever match the object itself");
    assert_eq!(picked(&mut s, &hs, json!(c)), [3]);
}

#[test]
fn bad_conditions_are_refused_and_change_nothing() {
    let (mut s, hs) = drawing();
    s.set_selection(vec![hs[0]]);
    let mut deep = json!({ "property": "type", "value": "Line" });
    for _ in 0..200 {
        deep = json!({ "not": deep });
    }
    let one = json!({ "property": "type", "value": "Line" });
    for bad in [
        Value::Null,
        json!([]),
        json!("Line"),
        json!([{}]),
        json!([{ "property": "type" }]),
        json!([{ "property": "type", "operator": "~", "value": 1 }]),
        json!([{ "property": "", "value": 1 }]),
        json!([{ "property": "layer", "value": {} }]),
        json!({ "xor": [one] }),
        json!({ "xor": [one, one, one] }),
        json!({ "any": [] }),
        json!({ "any": [one], "all": [one] }),
        deep,
        json!(vec![one.clone(); 5000]),
    ] {
        assert!(s.execute("filter", &json!({ "criteria": bad })).is_err(), "{bad}");
    }
    assert!(s.execute("filter", &json!({ "criteria": [one], "applyTo": "moon" })).is_err());
    assert_eq!(s.selection(), vec![hs[0]]);
}
