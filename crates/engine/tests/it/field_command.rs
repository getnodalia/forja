//! FIELD and UPDATEFIELD: text that holds a computed value and can recompute it.

use forja_engine::Session;
use forja_engine::doc::EntityKind;
use serde_json::{Value, json};

fn value_of(s: &Session, h: &str) -> String {
    let d = s.doc().unwrap();
    let hh = forja_engine::doc::Handle::parse_hex(h).unwrap();
    match &d.entity(hh).unwrap().kind {
        EntityKind::Text(t) => t.value.clone(),
        EntityKind::MText(t) => t.contents.clone(),
        other => panic!("not text: {}", other.type_name()),
    }
}

/// The handle a drawing command made, whichever way it reports it.
fn made(r: &Value) -> String {
    r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap().to_string()
}

fn handle(r: &Value) -> String {
    r["handle"].as_str().unwrap().to_string()
}

#[test]
fn a_date_field_shows_the_formatted_time_and_keeps_its_definition() {
    let mut s = Session::new();
    // 2026-12-19 15:04:05 UTC, a Saturday.
    let r = s.execute("field", &json!({ "kind": "date", "at": [0, 0], "time": 1_797_692_645i64, "format": "dddd d MMMM yyyy, hh:mm tt" })).unwrap();
    assert_eq!(r["value"], "Saturday 19 December 2026, 03:04 PM");
    assert_eq!(value_of(&s, &handle(&r)), "Saturday 19 December 2026, 03:04 PM");
    let r = s
        .execute("field", &json!({ "kind": "date", "at": [0, 1], "time": 1_797_692_645i64, "format": "yy-M-d H:m:s 'at' HH", "utcOffset": 120 }))
        .unwrap();
    assert_eq!(r["value"], "26-12-19 17:4:5 at 17");
}

#[test]
fn object_fields_read_the_object_and_updatefield_follows_changes() {
    let mut s = Session::new();
    let line = made(&s.execute("line", &json!({ "points": [[0, 0], [3, 4]] })).unwrap());
    let r = s
        .execute(
            "field",
            &json!({ "kind": "object", "handle": line, "property": "length", "at": [0, 10], "prefix": "L = ", "suffix": " m", "decimals": 2 }),
        )
        .unwrap();
    let t = handle(&r);
    assert_eq!(value_of(&s, &t), "L = 5.00 m");
    // Nothing changed: nothing to update.
    let u = s.execute("updatefield", &json!({})).unwrap();
    assert_eq!((u["fields"].as_u64(), u["updated"].as_u64()), (Some(1), Some(0)));
    // Stretch the line; the text is stale until the fields are updated.
    s.execute("move", &json!({ "handles": [line.clone()], "from": [0, 0], "to": [1, 0] })).unwrap();
    s.execute("layer.new", &json!({ "name": "Walls" })).unwrap();
    s.execute("laymch", &json!({ "handles": [line.clone()], "layer": "Walls" })).unwrap();
    let r2 = s.execute("field", &json!({ "kind": "object", "handle": line, "property": "layer", "at": [0, 11] })).unwrap();
    assert_eq!(value_of(&s, &handle(&r2)), "Walls");
    // Erase the object: the field shows ####.
    s.execute("erase", &json!({ "handles": [line] })).unwrap();
    let u = s.execute("updatefield", &json!({})).unwrap();
    assert_eq!(u["updated"], 2);
    assert_eq!(value_of(&s, &t), "L = #### m");
}

#[test]
fn a_circle_and_a_polyline_measure_as_the_drawing_does() {
    let mut s = Session::new();
    let c = made(&s.execute("circle", &json!({ "center": [0, 0], "radius": 2 })).unwrap());
    let rect = made(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 3] })).unwrap());
    let show = |s: &mut Session, h: &str, prop: &str| -> String {
        let r = s.execute("field", &json!({ "kind": "object", "handle": h, "property": prop, "at": [0, 0], "decimals": 3 })).unwrap();
        value_of(s, &handle(&r))
    };
    assert_eq!(show(&mut s, &c, "area"), "12.566");
    assert_eq!(show(&mut s, &c, "diameter"), "4.000");
    assert_eq!(show(&mut s, &c, "circumference"), "12.566");
    assert_eq!(show(&mut s, &rect, "area"), "12.000");
    assert_eq!(show(&mut s, &rect, "length"), "14.000");
    assert_eq!(show(&mut s, &rect, "type"), "Polyline");
}

#[test]
fn drawing_layout_and_variable_fields() {
    let mut s = Session::new();
    let r = s.execute("field", &json!({ "kind": "drawing", "property": "filenamenoext", "at": [0, 0] })).unwrap();
    assert_eq!(r["value"], "Drawing1");
    let r = s.execute("field", &json!({ "kind": "layout", "at": [0, 1] })).unwrap();
    assert_eq!(r["value"], "Model");
    let r = s.execute("field", &json!({ "kind": "variable", "name": "OSMODE", "at": [0, 2] })).unwrap();
    assert!(r["value"].as_str().unwrap().parse::<i64>().is_ok(), "{r}");
    s.execute("layout.set", &json!({ "name": "Layout1" })).unwrap();
    let r = s.execute("field", &json!({ "kind": "layout", "at": [0, 0], "mtext": true })).unwrap();
    assert_eq!(r["value"], "Layout1");
    assert_eq!(value_of(&s, &handle(&r)), "Layout1");
}

#[test]
fn an_existing_text_becomes_a_field_and_mtext_escapes_its_codes() {
    let mut s = Session::new();
    let t = made(&s.execute("text", &json!({ "at": [0, 0], "text": "old" })).unwrap());
    let r = s.execute("field", &json!({ "kind": "date", "textHandle": t, "time": 0, "format": "yyyy" })).unwrap();
    assert_eq!(r["value"], "1970");
    assert_eq!(value_of(&s, &t), "1970");
    let m = s.execute("field", &json!({ "kind": "date", "at": [0, 1], "mtext": true, "time": 0, "format": "yyyy", "prefix": "{a}\\b" })).unwrap();
    assert_eq!(value_of(&s, &handle(&m)), "\\{a\\}\\\\b1970");
}

#[test]
fn bad_fields_are_errors_and_change_nothing() {
    let mut s = Session::new();
    let line = made(&s.execute("line", &json!({ "points": [[0, 0], [1, 0]] })).unwrap());
    let before = s.doc().unwrap().model.iter().count();
    for p in [
        json!({}),
        json!({ "kind": "date" }),
        json!({ "kind": "nonsense", "at": [0, 0] }),
        json!({ "kind": "variable", "at": [0, 0] }),
        json!({ "kind": "variable", "name": "NOSUCHVAR", "at": [0, 0] }),
        json!({ "kind": "drawing", "property": "weight", "at": [0, 0] }),
        json!({ "kind": "object", "at": [0, 0], "property": "layer" }),
        json!({ "kind": "object", "handle": "FFFF", "at": [0, 0], "property": "layer" }),
        json!({ "kind": "object", "handle": line, "property": "area", "at": [0, 0] }),
        json!({ "kind": "date", "textHandle": line }),
        json!({ "kind": "date", "at": [0, 0], "time": 9_223_372_036_854_775_000i64 }),
    ] {
        assert!(s.execute("field", &p).is_err(), "{p}");
    }
    assert_eq!(s.doc().unwrap().model.iter().count(), before);
    assert_eq!(s.execute("updatefield", &json!({})).unwrap()["fields"], 0);
}

#[test]
fn field_typed_asks_for_the_kind_and_the_point() {
    let mut s = Session::new();
    s.script("FIELD\nDate\nyyyy\n").unwrap();
    assert!(s.running.is_some(), "asks for the point");
    s.script("0,0\n").unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.doc().unwrap().model.iter().count(), 1);
    let u = s.execute("updatefield", &json!({})).unwrap();
    assert_eq!(u["fields"], 1);
}
