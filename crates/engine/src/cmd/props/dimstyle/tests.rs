use forja_doc::{EntityKind, Handle};
use serde_json::{Value, json};

use crate::{Input, Session};

fn last_dim(s: &Session) -> forja_doc::Dimension {
    let EntityKind::Dimension(d) = s.doc().unwrap().model.last().unwrap().kind.clone() else { panic!("no dimension") };
    d
}

fn dimlinear(s: &mut Session) -> Handle {
    s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 2] })).unwrap();
    s.doc().unwrap().model.last().unwrap().handle
}

fn typed(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap();
    }
}

fn logged(s: &Session, needle: &str) -> bool {
    s.log.iter().any(|l| l.contains(needle))
}

fn decimals(s: &Session, style: &str) -> u64 {
    s.doc().unwrap().dim_style(style).unwrap().decimals.into()
}

#[test]
fn override_changes_the_variables_not_the_style() {
    let mut s = Session::new();
    let before = decimals(&s, "Standard");
    s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": 1, "arrowSize": 0.5 })).unwrap();
    assert_eq!(decimals(&s, "Standard"), before, "the style itself is unchanged");
    assert_eq!(s.doc().unwrap().dim_overrides().get("decimals"), Some(&json!(1)));
    assert_eq!(s.doc().unwrap().dim_overrides().get("arrowSize"), Some(&json!(0.5)));
    dimlinear(&mut s);
    assert_eq!(last_dim(&s).overrides.get("decimals"), Some(&json!(1)), "new dimensions take the override");
    // One undo step takes the dimension, the next all the overrides.
    s.execute("undo", &Value::Null).unwrap();
    s.execute("undo", &Value::Null).unwrap();
    assert!(s.doc().unwrap().dim_overrides().is_empty());
}

#[test]
fn override_is_only_for_the_current_style_and_checks_values() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Other", "current": false })).unwrap();
    assert!(s.execute("dimstyle", &json!({ "name": "Other", "override": true, "DIMDEC": 1 })).is_err());
    assert!(s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": -4 })).is_err());
    assert!(s.doc().unwrap().dim_overrides().is_empty());
}

#[test]
fn compare_lists_the_variables_that_differ() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Coarse", "current": false, "DIMDEC": 1, "DIMTXT": 5 })).unwrap();
    let r = s.execute("dimstyle.compare", &json!({ "first": "Standard", "second": "Coarse" })).unwrap();
    let rows = r["differences"].as_array().unwrap();
    let row = |var: &str| rows.iter().find(|r| r["variable"] == var);
    assert_eq!(row("DIMDEC").unwrap()["second"], json!(1));
    assert_eq!(row("DIMTXT").unwrap()["second"], json!(5.0));
    assert_eq!(rows.len(), 2);
    let same = s.execute("dimstyle.compare", &json!({ "first": "Standard", "second": "standard" })).unwrap();
    assert_eq!(same["differences"], json!([]));
    assert!(s.execute("dimstyle.compare", &json!({ "first": "Standard", "second": "nope" })).is_err());
    assert!(s.execute("dimstyle.compare", &json!({ "first": "Standard" })).is_err());
}

#[test]
fn command_line_save_restore_and_variables() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": 1 })).unwrap();
    typed(&mut s, &["-dimstyle", "Save", "ONE"]);
    assert!(s.running.is_none());
    let d = s.doc().unwrap();
    assert_eq!(d.header.str("DIMSTYLE", ""), "ONE", "the saved style becomes current");
    assert_eq!(decimals(&s, "ONE"), 1, "Save keeps the overrides in the style");
    assert_ne!(decimals(&s, "Standard"), 1);
    assert!(s.doc().unwrap().dim_overrides().is_empty());

    typed(&mut s, &["-dimstyle", "Restore", "standard"]);
    assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", ""), "Standard");

    typed(&mut s, &["-dimstyle", "Variables", "ONE"]);
    assert!(logged(&s, "DIMDEC"), "Variables lists the style's variables");
    assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", ""), "Standard", "listing changes nothing");
}

#[test]
fn command_line_lists_compares_and_asks_before_redefining() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Coarse", "current": false, "DIMDEC": 1 })).unwrap();
    typed(&mut s, &["-dimstyle", "?"]);
    assert!(logged(&s, "Coarse"));
    // `~name` at the Restore prompt shows how it differs from the current style and restores nothing.
    typed(&mut s, &["-dimstyle", "Restore", "~Coarse"]);
    assert!(logged(&s, "DIMDEC"));
    assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", ""), "Standard");
    s.cancel();
    // Saving over an existing style needs a Yes.
    s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": 3 })).unwrap();
    typed(&mut s, &["-dimstyle", "Save", "Coarse", "No"]);
    assert_eq!(decimals(&s, "Coarse"), 1);
    s.cancel();
    typed(&mut s, &["-dimstyle", "Save", "Coarse", "Yes"]);
    assert_eq!(decimals(&s, "Coarse"), 3);
}

#[test]
fn command_line_apply_gives_dimensions_the_current_style() {
    let mut s = Session::new();
    let d = dimlinear(&mut s);
    s.execute("dimoverride", &json!({ "handles": [d.hex()], "DIMDEC": 0 })).unwrap();
    s.execute("dimstyle", &json!({ "name": "Metric", "DIMDEC": 3 })).unwrap();
    typed(&mut s, &["-dimstyle", "Apply"]);
    s.input(Input::Pick(vec![d])).unwrap();
    s.input(Input::Enter).unwrap();
    assert!(s.running.is_none());
    let EntityKind::Dimension(dm) = s.doc().unwrap().model.last().unwrap().kind.clone() else { panic!() };
    assert_eq!(dm.style, "Metric");
    assert!(dm.overrides.is_empty(), "Apply drops the dimension's own overrides");
    assert_eq!(forja_render::dimension_in(s.doc().unwrap(), &dm).value, "10.000");
}

#[test]
fn command_line_annotative_and_status() {
    let mut s = Session::new();
    typed(&mut s, &["-dimstyle", "ANnotative", "Yes", "NOTES"]);
    let st = s.doc().unwrap().dim_style("NOTES").unwrap().clone();
    assert!(st.annotative);
    assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", ""), "NOTES");
    typed(&mut s, &["-dimstyle", "STatus"]);
    assert!(logged(&s, "DIMSCALE"));
    assert!(s.running.is_none());
}

#[test]
fn modifying_a_style_redraws_the_dimensions_that_carry_a_stored_block() {
    let mut s = Session::new();
    let d = dimlinear(&mut s);
    // Dimensions read from a file keep their `*D` block; editing the style must drop it.
    s.doc_mut()
        .unwrap()
        .modify_entity(d, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.block = Some("*D1".into());
            }
        })
        .unwrap();
    s.execute("dimstyle", &json!({ "name": "Standard", "current": false })).unwrap();
    assert_eq!(last_dim(&s).block.as_deref(), Some("*D1"), "no change, no redraw");
    s.execute("dimstyle", &json!({ "name": "Standard", "DIMTXT": 3 })).unwrap();
    assert_eq!(last_dim(&s).block, None);
}

#[test]
fn typed_dimstyle_override_from_the_dialog_is_one_step() {
    let mut s = Session::new();
    s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": 1, "DIMTIH": false })).unwrap();
    s.execute("dimstyle", &json!({ "name": "Standard", "override": true, "DIMDEC": 4 })).unwrap();
    assert!(s.doc().unwrap().dim_overrides().get("decimals").is_none(), "back to the style's value: no override left");
    assert!(s.doc().unwrap().dim_overrides().contains_key("textInsideHorizontal"), "other overrides stay");
}
