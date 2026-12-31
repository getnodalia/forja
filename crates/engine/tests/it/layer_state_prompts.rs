//! -LAYER stAte: saving, restoring, renaming, listing and deleting layer states at the command line.

use forja_engine::Session;
use serde_json::json;

/// A drawing with a layer "Walls", which is on.
fn drawing() -> Session {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Walls" })).unwrap();
    s
}

fn type_lines(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap();
    }
}

fn states(s: &Session) -> Vec<String> {
    s.doc().unwrap().layer_states.iter().map(|st| st.name.clone()).collect()
}

fn walls_on(s: &Session) -> bool {
    s.doc().unwrap().layer("Walls").unwrap().on
}

fn said(s: &Session, line: &str) -> bool {
    s.log.iter().any(|l| l == line)
}

#[test]
fn a_state_is_saved_changed_away_from_and_restored() {
    let mut s = drawing();
    type_lines(&mut s, &["-layer", "a"]);
    assert!(s.prompt_text().contains("[?/Save/Restore/Edit/Name/Delete/Import/EXport]"), "{}", s.prompt_text());
    type_lines(&mut s, &["s"]);
    assert!(s.prompt_text().contains("Enter new layer state name"), "{}", s.prompt_text());
    type_lines(&mut s, &["Built"]);
    assert_eq!(states(&s), ["Built"]);
    assert!(s.prompt_text().contains("[?/Save/Restore"), "{}", s.prompt_text());
    // Enter goes back to -LAYER's options.
    type_lines(&mut s, &["", "off", "Walls"]);
    assert!(!walls_on(&s));
    type_lines(&mut s, &["a", "r", "built"]);
    assert!(walls_on(&s), "{:?}", s.log);
    type_lines(&mut s, &["", ""]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
}

#[test]
fn saving_over_a_state_asks_first() {
    let mut s = drawing();
    type_lines(&mut s, &["-layer", "a", "s", "A1", "", "off", "Walls", "a", "s", "a1"]);
    assert!(s.prompt_text().contains("Overwrite? [Yes/No] <N>"), "{}", s.prompt_text());
    type_lines(&mut s, &[""]);
    assert!(s.doc().unwrap().layer_states[0].layers.iter().any(|l| l.name == "Walls" && l.on), "kept");
    type_lines(&mut s, &["s", "a1", "y"]);
    assert_eq!(states(&s).len(), 1);
    assert!(s.doc().unwrap().layer_states[0].layers.iter().any(|l| l.name == "Walls" && !l.on), "replaced");
}

#[test]
fn states_are_listed_renamed_and_deleted() {
    let mut s = drawing();
    type_lines(&mut s, &["-layer", "a", "?"]);
    assert!(said(&s, "No saved layer states."), "{:?}", s.log);
    type_lines(&mut s, &["s", "One", "s", "Two", "n", "one", "First", "d", "TWO", "?"]);
    assert_eq!(states(&s), ["First"]);
    assert!(said(&s, "First"), "{:?}", s.log);
    // A missing state is named, a duplicate or bad new name is refused; the prompt stays.
    type_lines(&mut s, &["r", "Nope"]);
    assert!(said(&s, "Cannot find layer state \"Nope\"."), "{:?}", s.log);
    type_lines(&mut s, &["s", "Other", "n", "Other", "first"]);
    assert!(s.log.iter().any(|l| l.contains("already exists")), "{:?}", s.log);
    type_lines(&mut s, &["n", "Other", "a*b"]);
    assert!(s.log.iter().any(|l| l.contains("invalid name")), "{:?}", s.log);
    type_lines(&mut s, &["s", "x?y"]);
    assert!(s.log.iter().any(|l| l.contains("invalid name")), "{:?}", s.log);
    assert_eq!(states(&s), ["First", "Other"]);
    // Files are not read or written yet.
    type_lines(&mut s, &["i"]);
    assert!(said(&s, "-LAYER stAte Import is not available yet."), "{:?}", s.log);
    assert!(s.prompt_text().contains("[?/Save/Restore"), "{}", s.prompt_text());
}

#[test]
fn state_names_match_in_any_case_from_json() {
    let mut s = drawing();
    s.execute("layerstate.save", &json!({ "name": "Plan" })).unwrap();
    s.execute("layerstate.save", &json!({ "name": "PLAN" })).unwrap();
    assert_eq!(states(&s), ["PLAN"]);
    s.execute("layerstate.restore", &json!({ "name": "plan" })).unwrap();
    assert!(s.execute("layerstate.save", &json!({ "name": "a*b" })).is_err());
    s.execute("layerstate.delete", &json!({ "name": "plan" })).unwrap();
    assert!(states(&s).is_empty());
}
