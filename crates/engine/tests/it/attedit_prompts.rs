//! ATTEDIT / -ATTEDIT typed at the command line, and attribute tags matched in any case.

use forja_doc::{Attrib, EntityKind, HAlign, Handle};
use forja_engine::Session;
use forja_engine::geom::Vec3;
use serde_json::{Value, json};

/// Block B: a line from 0,0 to 10,0 with attributes T (default "one") and U (default "u").
fn with_block() -> Session {
    let mut s = Session::new();
    s.execute("attdef", &json!({"tag": "T", "default": "one", "at": [0, 1]})).unwrap();
    s.execute("attdef", &json!({"tag": "U", "default": "u", "at": [0, 2]})).unwrap();
    s.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
    let hs: Vec<String> = s.doc().unwrap().model.iter().map(|e| e.handle.hex()).collect();
    s.execute("block", &json!({"name": "B", "base": [0, 0], "handles": hs, "keep": "delete"})).unwrap();
    s
}

fn insert(s: &mut Session, x: f64, attribs: Value) -> Value {
    s.execute("insert", &json!({"name": "B", "at": [x, 0], "attribs": attribs})).unwrap()
}

fn handle(r: &Value) -> Handle {
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

fn value(s: &Session, h: Handle, tag: &str) -> String {
    let EntityKind::Insert(i) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not an insert") };
    i.attribs.iter().find(|a| a.tag == tag).unwrap().text.value.clone()
}

fn type_lines(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap();
    }
}

#[test]
fn attedit_asks_for_a_block_then_each_value() {
    let mut s = with_block();
    let h = handle(&insert(&mut s, 100.0, json!({})));
    s.cmdline("attedit").unwrap();
    assert!(s.prompt_text().contains("Select block reference"), "{}", s.prompt_text());
    s.cmdline("105,0").unwrap();
    assert!(s.prompt_text().contains("Enter value for T <one>"), "{}", s.prompt_text());
    // A value with spaces; Enter keeps U as it was.
    type_lines(&mut s, &["new value", ""]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(value(&s, h, "T"), "new value");
    assert_eq!(value(&s, h, "U"), "u");
    // One undo step.
    s.undo().unwrap();
    assert_eq!(value(&s, h, "T"), "one");

    // EATTEDIT is the same command; a pick on nothing editable re-prompts.
    s.execute("line", &json!({"points": [[0, 50], [10, 50]]})).unwrap();
    type_lines(&mut s, &["eattedit", "5,50"]);
    assert!(s.log.iter().any(|l| l.contains("Select a block reference.")), "{:?}", s.log);
    type_lines(&mut s, &["105,0", "x", "y"]);
    assert!(s.running.is_none());
    assert_eq!((value(&s, h, "T"), value(&s, h, "U")), ("x".into(), "y".into()));
}

#[test]
fn dash_attedit_global_replaces_a_string_in_matching_attributes() {
    let mut s = with_block();
    let a = handle(&insert(&mut s, 100.0, json!({"T": "A-1", "U": "A-9"})));
    let b = handle(&insert(&mut s, 200.0, json!({"T": "A-2"})));
    // Not one at a time, not only visible ones: every reference of B, tag T, any value.
    s.script("-attedit\nn\nn\nb\nt\n\nA-\nX-\n").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!((value(&s, a, "T"), value(&s, b, "T")), ("X-1".into(), "X-2".into()));
    assert_eq!(value(&s, a, "U"), "A-9", "tag specification filters");
    assert!(s.log.iter().any(|l| l == "2 attributes changed."), "{:?}", s.log);

    // The JSON form does the same.
    let r = s.execute("-attedit", &json!({"tag": "u", "find": "9", "replace": "8"})).unwrap();
    assert_eq!(r["changed"], 1);
    assert_eq!(value(&s, a, "U"), "A-8");
}

#[test]
fn dash_attedit_one_at_a_time_edits_the_selected_attributes() {
    let mut s = with_block();
    let h = handle(&insert(&mut s, 100.0, json!({"T": "abc"})));
    type_lines(&mut s, &["-attedit", "y", "", "T", "", "105,0", ""]);
    assert!(s.prompt_text().contains("[Value/Position/Height/Angle/Style/Layer/Color/Next] <N>"), "{}", s.prompt_text());
    type_lines(&mut s, &["v", "c", "b", "B", "v", "r", "replaced value", "n"]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
    assert_eq!(value(&s, h, "T"), "replaced value");
    assert_eq!(value(&s, h, "U"), "u");
}

fn attrib(s: &Session, h: Handle, tag: &str) -> Attrib {
    let EntityKind::Insert(i) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not an insert") };
    i.attribs.iter().find(|a| a.tag == tag).unwrap().clone()
}

/// -ATTEDIT one at a time on attribute T of the reference at (100,0), stopped at the option prompt.
fn editing_t(s: &mut Session) {
    type_lines(s, &["-attedit", "y", "", "T", "", "105,0", ""]);
    assert!(s.prompt_text().contains("Enter an option"), "{}", s.prompt_text());
}

#[test]
fn dash_attedit_moves_turns_resizes_and_restyles_an_attribute() {
    let mut s = with_block();
    s.execute("style", &json!({"name": "Notes"})).unwrap();
    let h = handle(&insert(&mut s, 100.0, json!({})));
    editing_t(&mut s);

    s.cmdline("p").unwrap();
    assert!(s.prompt_text().contains("Specify new text insertion point <no change>"), "{}", s.prompt_text());
    type_lines(&mut s, &["120,5", "h"]);
    assert!(s.prompt_text().contains("Specify new height"), "{}", s.prompt_text());
    type_lines(&mut s, &["3", "a", "90", "s", "notes"]);
    assert!(s.prompt_text().contains("Enter an option"), "{}", s.prompt_text());
    let a = attrib(&s, h, "T");
    assert_eq!((a.text.insert.x, a.text.insert.y), (120.0, 5.0));
    assert_eq!(a.text.height, 3.0);
    assert!((a.text.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12, "{}", a.text.rotation);
    assert_eq!(a.text.style, "Notes");
    // The other attribute stays where it was.
    assert_eq!(attrib(&s, h, "U").text.insert.y, 2.0);

    // A height and an angle can be shown with a point; Enter keeps what there is.
    type_lines(&mut s, &["h", "120,9", "a", "110,5", "h", "", "p", "", "s", "", "n"]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let a = attrib(&s, h, "T");
    assert_eq!(a.text.height, 4.0);
    assert!((a.text.rotation - std::f64::consts::PI).abs() < 1e-12, "{}", a.text.rotation);
    assert_eq!((a.text.insert.x, a.text.insert.y), (120.0, 5.0));
    // One undo step for the whole command.
    s.undo().unwrap();
    assert_eq!(attrib(&s, h, "T").text.insert.x, 100.0);
}

#[test]
fn dash_attedit_refuses_bad_heights_angles_and_styles() {
    let mut s = with_block();
    let h = handle(&insert(&mut s, 100.0, json!({})));
    editing_t(&mut s);
    let before = attrib(&s, h, "T");
    for (option, bad) in [("h", "-2"), ("h", "tall"), ("a", "north-ish")] {
        s.cmdline(option).unwrap();
        assert!(s.cmdline(bad).is_err() || s.prompt_text().contains("Specify"), "{option} {bad}");
        s.cmdline("").unwrap();
        assert!(s.prompt_text().contains("Enter an option"), "{}", s.prompt_text());
    }
    type_lines(&mut s, &["s", "nowhere"]);
    assert!(s.log.iter().any(|l| l == "Style \"nowhere\" not defined - use STYLE command."), "{:?}", s.log);
    assert!(s.prompt_text().contains("Enter new text style"), "{}", s.prompt_text());
    type_lines(&mut s, &["", "n"]);
    assert_eq!(attrib(&s, h, "T"), before);
}

#[test]
fn dash_attedit_says_when_alignment_or_the_style_sets_height_and_angle() {
    let mut s = with_block();
    s.execute("style", &json!({"name": "Fixed", "height": 5})).unwrap();
    let h = handle(&insert(&mut s, 100.0, json!({})));
    editing_t(&mut s);
    type_lines(&mut s, &["s", "Fixed", "h"]);
    assert!(s.log.iter().any(|l| l == "The height of this text is set by its style or alignment."), "{:?}", s.log);
    assert!(s.prompt_text().contains("Enter an option"), "{}", s.prompt_text());

    // Aligned text takes its height and angle from its two points.
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.attribs[0].text.halign = HAlign::Aligned;
                i.attribs[0].text.align_pt = Some(i.attribs[0].text.insert + Vec3::new(10.0, 0.0, 0.0));
            }
        })
        .unwrap();
    s.cmdline("a").unwrap();
    assert!(s.log.iter().any(|l| l == "The angle of this text is set by its alignment points."), "{:?}", s.log);
    // Position moves both of them.
    type_lines(&mut s, &["p", "100,20", "n"]);
    let a = attrib(&s, h, "T");
    assert_eq!((a.text.insert.y, a.text.align_pt.map(|p| p.y)), (20.0, Some(20.0)));
}

#[test]
fn attribute_tags_match_in_any_case_and_unknown_tags_are_reported() {
    let mut s = with_block();
    let r = insert(&mut s, 100.0, json!({"t": "two", "nope": "x"}));
    let h = handle(&r);
    assert_eq!(value(&s, h, "T"), "two");
    assert_eq!(r["unknownTags"], json!(["nope"]));

    let r = s.execute("attedit", &json!({"handle": h.hex(), "values": {"t": "three", "u": 4, "W": "w"}})).unwrap();
    assert_eq!(r["changed"], 2);
    assert_eq!(r["unknownTags"], json!(["W"]));
    assert_eq!((value(&s, h, "T"), value(&s, h, "U")), ("three".into(), "4".into()));

    let r = s.execute("attedit", &json!({"handle": h.hex(), "values": {"T": "four"}})).unwrap();
    assert_eq!(r, json!({"changed": 1}));
}
