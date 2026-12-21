//! COPYTOLAYER, XPLODE, BCOUNT and DBLIST.

use forja_doc::{EntityKind, Handle, Lineweight};
use forja_engine::Session;
use serde_json::{Value, json};

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> String {
    let r = s.execute("line", &json!({ "points": [a, b] })).unwrap();
    r["handles"][0].as_str().or_else(|| r["handle"].as_str()).unwrap().to_string()
}

fn layer_of(s: &Session, h: &str) -> String {
    s.doc().unwrap().entity(Handle::parse_hex(h).unwrap()).unwrap().common.layer.clone()
}

fn count(s: &Session) -> usize {
    s.doc().unwrap().model.len()
}

fn handles(r: &Value) -> Vec<String> {
    r["handles"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().to_string()).collect()
}

#[test]
fn copytolayer_leaves_the_originals_and_puts_copies_on_the_layer() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Demo" })).unwrap();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let r = s.execute("copytolayer", &json!({ "handles": [a], "layer": "demo" })).unwrap();
    let c = handles(&r);
    assert_eq!((c.len(), count(&s)), (1, 2));
    assert_eq!((layer_of(&s, &a).as_str(), layer_of(&s, &c[0]).as_str()), ("0", "Demo"));
    // Moved copies, in one undo step.
    let r = s.execute("copytolayer", &json!({ "handles": [a], "layer": "Demo", "delta": [0, 5] })).unwrap();
    let EntityKind::Line(l) = s.doc().unwrap().entity(Handle::parse_hex(&handles(&r)[0]).unwrap()).unwrap().kind.clone() else { panic!() };
    assert_eq!((l.a.y, l.b.x), (5.0, 10.0));
    s.undo().unwrap();
    assert_eq!(count(&s), 2);
}

#[test]
fn copytolayer_refuses_a_missing_layer_and_changes_nothing() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    assert!(s.execute("copytolayer", &json!({ "handles": [a], "layer": "Nope" })).unwrap_err().to_string().contains("Nope"));
    assert!(s.execute("copytolayer", &json!({ "handles": [a] })).is_err());
    assert!(s.execute("copytolayer", &json!({ "handles": [a], "layer": "0", "delta": "x" })).is_err());
    assert_eq!((count(&s), s.doc().unwrap().layers.iter().any(|l| l.name == "Nope")), (1, false));
}

#[test]
fn copytolayer_typed_takes_a_destination_object_and_a_displacement() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Demo", "current": true })).unwrap();
    let on_demo = line(&mut s, [0.0, 50.0], [10.0, 50.0]);
    s.execute("layer.current", &json!({ "name": "0" })).unwrap();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![]);
    s.cmdline("copytolayer").unwrap();
    s.input(forja_engine::Input::Pick(vec![Handle::parse_hex(&a).unwrap()])).unwrap();
    s.cmdline("").unwrap();
    assert!(s.prompt_text().contains("destination layer"), "{}", s.prompt_text());
    s.input(forja_engine::Input::Pick(vec![Handle::parse_hex(&on_demo).unwrap()])).unwrap();
    assert!(s.prompt_text().contains("base point"), "{}", s.prompt_text());
    s.cmdline("0,0").unwrap();
    s.cmdline("0,7").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let made: Vec<_> = s.doc().unwrap().model.iter().filter(|e| e.common.layer == "Demo").cloned().collect();
    assert_eq!(made.len(), 2);
    assert!(made.iter().any(|e| matches!(&e.kind, EntityKind::Line(l) if l.a.y == 7.0)));

    // Name, and Enter at the base point: copied in place.
    s.cmdline("copytolayer").unwrap();
    s.input(forja_engine::Input::Pick(vec![Handle::parse_hex(&a).unwrap()])).unwrap();
    for l in ["", "n", "Demo", ""] {
        s.cmdline(l).unwrap();
    }
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(s.doc().unwrap().model.iter().filter(|e| e.common.layer == "Demo").count(), 3);
}

#[test]
fn xplode_gives_the_pieces_the_chosen_properties() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Parts" })).unwrap();
    s.execute("linetype", &json!({ "load": "DASHED" })).unwrap();
    let r = s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap();
    let rect = r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap().to_string();
    let r = s.execute("xplode", &json!({ "handles": [rect], "color": 1, "layer": "Parts", "lineweight": 0.5, "linetype": "dashed" })).unwrap();
    assert_eq!(handles(&r).len(), 4);
    for e in s.doc().unwrap().model.iter() {
        assert!(matches!(e.kind, EntityKind::Line(_)));
        assert_eq!((e.common.layer.as_str(), e.common.color, e.common.lineweight), ("Parts", forja_color::Color::Index(1), Lineweight::Mm100(50)));
        assert!(e.common.linetype.eq_ignore_ascii_case("DASHED"), "{}", e.common.linetype);
    }
}

#[test]
fn xplode_refuses_bad_properties_before_it_explodes() {
    let mut s = Session::new();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap();
    let h = s.doc().unwrap().model.iter().next().unwrap().handle.hex();
    for bad in [json!({ "color": "no colour" }), json!({ "linetype": "NOT-LOADED" }), json!({ "layer": "Nope" }), json!({ "lineweight": "thick" })] {
        let mut p = bad.clone();
        p["handles"] = json!([h]);
        assert!(s.execute("xplode", &p).is_err(), "{bad}");
        assert_eq!(count(&s), 1, "{bad}");
    }
}

/// Inherit: pieces drawn ByBlock on layer 0 take the block reference's own colour, linetype and
/// lineweight; pieces with their own values keep them.
#[test]
fn xplode_inherits_from_the_parent_block() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Own" })).unwrap();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    s.execute("properties.set", &json!({ "handles": [a], "color": "ByBlock", "lineweight": "ByBlock", "linetype": "ByBlock" })).unwrap();
    s.execute("properties.set", &json!({ "handles": [b], "layer": "Own", "color": 3, "lineweight": 0.25 })).unwrap();
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [a, b], "keep": "delete" })).unwrap();
    let r = s.execute("insert", &json!({ "name": "B", "at": [0, 0] })).unwrap();
    let h = r["handle"].as_str().unwrap().to_string();
    s.execute("properties.set", &json!({ "handles": [h], "color": 5, "lineweight": 0.7 })).unwrap();
    s.execute("xplode", &json!({ "handles": [h], "inherit": true })).unwrap();
    let d = s.doc().unwrap();
    let on = |l: &str| d.model.iter().find(|e| e.common.layer == l).unwrap().common.clone();
    assert_eq!((on("0").color, on("0").lineweight, on("0").linetype.as_str()), (forja_color::Color::Index(5), Lineweight::Mm100(70), "ByLayer"));
    assert_eq!((on("Own").color, on("Own").lineweight), (forja_color::Color::Index(3), Lineweight::Mm100(25)));
}

#[test]
fn xplode_typed() {
    let mut s = Session::new();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap();
    let h = s.doc().unwrap().model.iter().next().unwrap().handle;
    s.set_selection(vec![]);
    s.cmdline("xplode").unwrap();
    s.input(forja_engine::Input::Pick(vec![h])).unwrap();
    s.cmdline("").unwrap();
    assert!(s.prompt_text().contains("Inherit") && s.prompt_text().contains("<Explode>"), "{}", s.prompt_text());
    s.cmdline("c").unwrap();
    s.cmdline("red").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(count(&s), 4);
    assert!(s.doc().unwrap().model.iter().all(|e| e.common.color == forja_color::Color::Index(1)));
    s.undo().unwrap();
    assert_eq!(count(&s), 1, "one undo step");
}

#[test]
fn bcount_counts_references_in_the_selection_or_the_space() {
    let mut s = Session::new();
    let mut refs = Vec::new();
    for (name, n) in [("Chair", 3), ("Table", 1)] {
        let a = line(&mut s, [0.0, 0.0], [1.0, 0.0]);
        s.execute("block", &json!({ "name": name, "base": [0, 0], "handles": [a], "keep": "delete" })).unwrap();
        for i in 0..n {
            let r = s.execute("insert", &json!({ "name": name, "at": [i * 5, 0] })).unwrap();
            refs.push(r["handle"].as_str().unwrap().to_string());
        }
    }
    let r = s.execute("bcount", &json!({})).unwrap();
    assert_eq!((&r["blocks"], &r["total"]), (&json!({ "Chair": 3, "Table": 1 }), &json!(4)), "{r}");
    let r = s.execute("bcount", &json!({ "handles": [refs[0], refs[3]] })).unwrap();
    assert_eq!(r["blocks"], json!({ "Chair": 1, "Table": 1 }));

    // Enter without a selection counts everything.
    s.set_selection(vec![]);
    s.cmdline("bcount").unwrap();
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert!(s.log.iter().any(|l| l.contains("Chair") && l.contains('3')), "{:?}", s.log);
}

#[test]
fn dblist_lists_every_object_up_to_the_limit() {
    let mut s = Session::new();
    for i in 0..5 {
        line(&mut s, [0.0, f64::from(i)], [1.0, f64::from(i)]);
    }
    let r = s.execute("dblist", &json!({})).unwrap();
    assert_eq!((&r["listed"], &r["total"]), (&json!(5), &json!(5)));
    assert_eq!(r["message"].as_str().unwrap().matches("Handle = ").count(), 5);
    let r = s.execute("dblist", &json!({ "limit": 2 })).unwrap();
    assert_eq!((&r["listed"], &r["total"]), (&json!(2), &json!(5)));
    assert!(r["message"].as_str().unwrap().contains("3 more"), "{r}");
}
