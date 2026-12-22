//! ATTREDEF (a block redefined with its attributes; references follow), ATTIPEDIT (one attribute
//! picked in the drawing) and BATTORDER (the order of a block's attributes).

use forja_doc::{EntityKind, Handle};
use forja_engine::Session;
use serde_json::{Value, json};

fn attdef(s: &mut Session, tag: &str, default: &str, at: [f64; 2]) {
    s.execute("attdef", &json!({"tag": tag, "prompt": format!("{tag}?"), "default": default, "at": at, "height": 1.0})).unwrap();
}

fn in_model(s: &Session) -> Vec<String> {
    s.doc().unwrap().model.iter().filter(|e| !matches!(e.kind, EntityKind::Insert(_))).map(|e| e.handle.hex()).collect()
}

/// Block B: a line from 0,0 to 10,0 and attributes A (default a) at 0,0 and B (default b) at
/// 0,5; one reference at 100,0 with A = "one" and B = "two".
fn drawing() -> (Session, Handle) {
    let mut s = Session::new();
    attdef(&mut s, "A", "a", [0.0, 0.0]);
    attdef(&mut s, "B", "b", [0.0, 5.0]);
    s.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
    let hs = in_model(&s);
    s.execute("block", &json!({"name": "B", "base": [0, 0], "handles": hs, "keep": "delete", "description": "A door"})).unwrap();
    let r = insert(&mut s, 100.0, json!({"A": "one", "B": "two"}));
    (s, r)
}

fn insert(s: &mut Session, x: f64, attribs: Value) -> Handle {
    let r = s.execute("insert", &json!({"name": "B", "at": [x, 0], "attribs": attribs})).unwrap();
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

/// (tag, value) of a reference's attributes, in order.
fn attribs(s: &Session, h: Handle) -> Vec<(String, String)> {
    let EntityKind::Insert(i) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not an insert") };
    i.attribs.iter().map(|a| (a.tag.clone(), a.text.value.clone())).collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn def_tags(s: &Session) -> Vec<String> {
    s.doc()
        .unwrap()
        .block("B")
        .unwrap()
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::AttDef(a) => Some(a.tag.clone()),
            _ => None,
        })
        .collect()
}

fn message(s: &Session) -> String {
    s.current_prompt().map(|p| p.message).unwrap_or_default()
}

// ---------------- ATTREDEF ----------------

#[test]
fn attredef_keeps_old_values_gives_new_attributes_their_defaults_and_drops_missing_ones() {
    let (mut s, r) = drawing();
    // The new definition: B again (moved), C new, no A; a circle instead of the line.
    attdef(&mut s, "C", "cee", [20.0, 22.0]);
    attdef(&mut s, "B", "other", [20.0, 28.0]);
    s.execute("circle", &json!({"center": [20, 20], "radius": 3})).unwrap();
    let hs = in_model(&s);
    let out = s.execute("attredef", &json!({"name": "b", "base": [20, 20], "handles": hs})).unwrap();
    assert_eq!(out, json!({"block": "B", "references": 1, "added": ["C"], "removed": ["A"]}));
    assert_eq!(attribs(&s, r), pairs(&[("C", "cee"), ("B", "two")]));
    let d = s.doc().unwrap();
    let EntityKind::Insert(i) = &d.entity(r).unwrap().kind else { panic!() };
    // The attributes are where the new definition puts them, from the new base point.
    assert!((i.attribs[1].text.insert.x - 100.0).abs() < 1e-9 && (i.attribs[1].text.insert.y - 8.0).abs() < 1e-9);
    let b = d.block("B").unwrap();
    assert!(b.entities.iter().any(|e| matches!(e.kind, EntityKind::Circle(_))) && !b.entities.iter().any(|e| matches!(e.kind, EntityKind::Line(_))));
    assert_eq!(b.description, "A door", "the block keeps its description");
    assert_eq!(d.model.len(), 1, "the objects are erased; the reference stays");
    // One undo step brings everything back.
    s.undo().unwrap();
    assert_eq!(attribs(&s, r), pairs(&[("A", "one"), ("B", "two")]));
    assert_eq!(in_model(&s).len(), 3);
}

#[test]
fn attredef_typed_asks_for_the_block_the_objects_and_the_base_point() {
    let (mut s, r) = drawing();
    attdef(&mut s, "Z", "zed", [50.0, 50.0]);
    s.cmdline("attredef").unwrap();
    assert_eq!(message(&s), "Enter name of the block you wish to redefine");
    // A block that isn't there is said and asked again.
    s.cmdline("nothere").unwrap();
    assert_eq!(message(&s), "Enter name of the block you wish to redefine");
    s.cmdline("b").unwrap();
    assert_eq!(message(&s), "Select objects");
    s.cmdline("L").unwrap();
    s.cmdline("").unwrap();
    assert_eq!(message(&s), "Specify insertion base point of new block");
    s.cmdline("50,50").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(attribs(&s, r), pairs(&[("Z", "zed")]));
}

#[test]
fn attredef_refuses_what_it_cannot_redefine_and_changes_nothing() {
    let (mut s, r) = drawing();
    let before = s.doc().unwrap().clone();
    let line = s.execute("line", &json!({"points": [[0, 0], [1, 1]]})).unwrap();
    let line = line["handles"][0].as_str().or(line["handle"].as_str()).unwrap().to_string();
    for (p, why) in [
        (json!({"base": [0, 0], "handles": [line]}), "`name` is required"),
        (json!({"name": "NOPE", "base": [0, 0], "handles": [line]}), "not found"),
        (json!({"name": "B", "handles": [line]}), "base"),
        (json!({"name": "B", "base": [0, 0], "handles": []}), "no objects"),
        (json!({"name": "B", "base": [0, 0], "handles": [r.hex()]}), "references itself"),
    ] {
        let e = s.execute("attredef", &p).unwrap_err().to_string();
        assert!(e.to_lowercase().contains(why), "{p}: {e}");
    }
    assert_eq!(attribs(&s, r), pairs(&[("A", "one"), ("B", "two")]));
    assert_eq!(s.doc().unwrap().block("B").unwrap().entities.len(), before.block("B").unwrap().entities.len());
}

// ---------------- ATTIPEDIT ----------------

#[test]
fn attipedit_changes_the_one_attribute_that_was_picked() {
    let (mut s, r) = drawing();
    s.cmdline("attipedit").unwrap();
    assert_eq!(message(&s), "Select an attribute to edit");
    // On attribute B's text, which starts at 100,5.
    s.cmdline("100.5,5.5").unwrap();
    assert!(s.prompt_text().contains("Enter new value for B <two>"), "{}", s.prompt_text());
    s.cmdline("new value").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(attribs(&s, r), pairs(&[("A", "one"), ("B", "new value")]));
    // Enter keeps the value.
    s.cmdline("attipedit").unwrap();
    s.cmdline("100.5,0.5").unwrap();
    assert!(s.prompt_text().contains("for A <one>"), "{}", s.prompt_text());
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert_eq!(attribs(&s, r), pairs(&[("A", "one"), ("B", "new value")]));
}

#[test]
fn attipedit_away_from_the_attribute_texts_asks_again() {
    let (mut s, _) = drawing();
    // On the block's line, far from both texts.
    s.cmdline("attipedit").unwrap();
    s.cmdline("109,0").unwrap();
    assert_eq!(message(&s), "Select an attribute to edit");
    // And on nothing at all.
    s.cmdline("500,500").unwrap();
    assert_eq!(message(&s), "Select an attribute to edit");
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
}

#[test]
fn attipedit_finds_no_attribute_the_drawing_does_not_show() {
    let (mut s, r) = drawing();
    let pick = |s: &mut Session| {
        s.cmdline("attipedit").unwrap();
        s.cmdline("100.5,5.5").unwrap();
        let found = message(s) != "Select an attribute to edit";
        s.cancel();
        found
    };
    assert!(pick(&mut s));
    s.execute("attdisp", &json!({"mode": "off"})).unwrap();
    assert!(!pick(&mut s), "ATTDISP Off hides every attribute");
    s.execute("attdisp", &json!({"mode": "normal"})).unwrap();
    let hide = |s: &mut Session, invisible: bool| {
        let edit = |e: &mut forja_doc::Entity| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.attribs[1].invisible = invisible;
            }
        };
        s.doc_mut().unwrap().modify_entity(r, edit).unwrap();
    };
    hide(&mut s, true);
    assert!(!pick(&mut s), "an invisible attribute");
    s.execute("attdisp", &json!({"mode": "on"})).unwrap();
    assert!(pick(&mut s), "ATTDISP On shows invisible attributes");
    s.execute("attdisp", &json!({"mode": "normal"})).unwrap();
    hide(&mut s, false);
    assert!(pick(&mut s));
    s.execute("layer.new", &json!({"name": "F"})).unwrap();
    s.execute("properties.set", &json!({"handles": [r.hex()], "layer": "F"})).unwrap();
    s.execute("layer.set", &json!({"name": "F", "frozen": true})).unwrap();
    assert!(!pick(&mut s), "the reference is on a frozen layer");
}

#[test]
fn attipedit_by_tag_and_its_refusals() {
    let (mut s, r) = drawing();
    let out = s.execute("attipedit", &json!({"handle": r.hex(), "tag": "a", "value": "uno"})).unwrap();
    assert_eq!(out, json!({"tag": "A", "value": "uno", "changed": true}));
    assert_eq!(attribs(&s, r)[0].1, "uno");
    assert!(s.execute("attipedit", &json!({"handle": r.hex(), "tag": "nope", "value": "x"})).is_err());
    assert!(s.execute("attipedit", &json!({"handle": r.hex(), "tag": "A"})).is_err());
    // On a locked layer nothing is edited, typed or not.
    s.execute("layer.new", &json!({"name": "L"})).unwrap();
    s.execute("properties.set", &json!({"handles": [r.hex()], "layer": "L"})).unwrap();
    s.execute("layer.set", &json!({"name": "L", "locked": true})).unwrap();
    assert!(s.execute("attipedit", &json!({"handle": r.hex(), "tag": "A", "value": "x"})).is_err());
    s.cmdline("attipedit").unwrap();
    s.cmdline("100.5,5.5").unwrap();
    assert_eq!(message(&s), "Select an attribute to edit");
    assert_eq!(attribs(&s, r)[0].1, "uno");
}

// ---------------- BATTORDER ----------------

#[test]
fn battorder_puts_the_attributes_in_the_given_order_on_references_too() {
    let (mut s, r) = drawing();
    let out = s.execute("battorder", &json!({"name": "B", "order": ["b", "a"]})).unwrap();
    assert_eq!(out, json!({"block": "B", "order": ["B", "A"], "references": 1}));
    assert_eq!(def_tags(&s), ["B", "A"]);
    assert_eq!(attribs(&s, r), pairs(&[("B", "two"), ("A", "one")]));
    assert!(s.execute("battorder", &json!({"name": "B", "order": ["B"]})).is_err(), "every tag has to be there");
    assert!(s.execute("battorder", &json!({"order": ["B", "A"]})).is_err(), "no block is named and the Block Editor is closed");
}

#[test]
fn battorder_in_the_block_editor_orders_the_block_being_edited() {
    let (mut s, r) = drawing();
    s.execute("bedit", &json!({"name": "B"})).unwrap();
    let out = s.execute("battorder", &json!({"order": ["B", "A"]})).unwrap();
    assert_eq!(out, json!({"block": "B", "order": ["B", "A"]}));
    // As any change there, it reaches the block when it is saved.
    s.execute("bclose", &json!({"save": true})).unwrap();
    assert_eq!(def_tags(&s), ["B", "A"]);
    assert_eq!(attribs(&s, r), pairs(&[("A", "one"), ("B", "two")]), "references follow with ATTSYNC");
}

#[test]
fn battorder_typed_moves_a_tag_to_a_place() {
    let (mut s, r) = drawing();
    s.cmdline("battorder").unwrap();
    assert_eq!(message(&s), "Enter name of block");
    s.cmdline("B").unwrap();
    assert!(s.log.iter().any(|l| l.contains("1. A")), "{:?}", s.log);
    assert_eq!(message(&s), "Enter tag of attribute to move");
    s.cmdline("a").unwrap();
    assert_eq!(message(&s), "Enter new position (1-2)");
    s.cmdline("3").unwrap();
    assert_eq!(message(&s), "Enter new position (1-2)", "a place that isn't there is asked again");
    s.cmdline("2").unwrap();
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert_eq!(def_tags(&s), ["B", "A"]);
    assert_eq!(attribs(&s, r), pairs(&[("B", "two"), ("A", "one")]));
}

/// A damaged file can put an attribute's text nowhere; the picks around it still work.
#[test]
fn attipedit_survives_an_attribute_without_a_finite_place() {
    let (mut s, r) = drawing();
    s.doc_mut()
        .unwrap()
        .modify_entity(r, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.attribs[0].text.insert.x = f64::NAN;
                i.attribs[0].text.height = f64::NAN;
            }
        })
        .unwrap();
    s.cmdline("attipedit").unwrap();
    s.cmdline("100.5,5.5").unwrap();
    assert!(s.prompt_text().contains("for B <two>"), "{}", s.prompt_text());
}
