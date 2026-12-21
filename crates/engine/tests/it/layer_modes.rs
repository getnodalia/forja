//! LAYERPMODE (layer change tracking for LAYERP) and reconciling new layers.

use forja_engine::Session;
use serde_json::{Value, json};

fn layer(s: &mut Session, name: &str) -> Value {
    let r = s.execute("layer", &json!({})).unwrap();
    r["layers"].as_array().unwrap().iter().find(|l| l["name"] == name).unwrap_or_else(|| panic!("no layer {name}")).clone()
}

fn unreconciled(s: &mut Session) -> Vec<String> {
    let r = s.execute("layer", &json!({})).unwrap();
    r["layers"].as_array().unwrap().iter().filter(|l| l["unreconciled"] == true).map(|l| l["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn layerp_steps_back_only_while_layerpmode_is_on() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "A" })).unwrap();
    s.execute("line", &json!({ "points": [[0, 0], [1, 0]] })).unwrap();
    let h = s.doc().unwrap().model.iter().next().unwrap().handle.hex();

    // Tracking is on in a new drawing.
    s.execute("layoff", &json!({ "handles": [h] })).unwrap();
    assert_eq!(layer(&mut s, "0")["on"], false);
    s.execute("layerp", &json!({})).unwrap();
    assert_eq!(layer(&mut s, "0")["on"], true);

    assert_eq!(s.execute("layerpmode", &json!({ "on": false })).unwrap()["on"], false);
    s.execute("layoff", &json!({ "handles": [h] })).unwrap();
    let e = s.execute("layerp", &json!({})).unwrap_err().to_string();
    assert!(e.contains("LAYERPMODE"), "{e}");
    assert_eq!(layer(&mut s, "0")["on"], false, "nothing was restored");

    // Back on: earlier changes were not tracked, so there is nothing to go back to yet.
    s.execute("layerpmode", &json!({ "on": true })).unwrap();
    assert!(s.execute("layerp", &json!({})).is_err());
    s.execute("layon", &json!({})).unwrap();
    s.execute("layerp", &json!({})).unwrap();
    assert_eq!(layer(&mut s, "0")["on"], false);
}

#[test]
fn layerpmode_typed_offers_the_present_setting() {
    let mut s = Session::new();
    s.cmdline("layerpmode").unwrap();
    assert!(s.prompt_text().contains("[ON/OFF] <ON>"), "{}", s.prompt_text());
    s.cmdline("off").unwrap();
    assert!(s.running.is_none());
    s.cmdline("layerpmode").unwrap();
    assert!(s.prompt_text().contains("<OFF>"), "{}", s.prompt_text());
    // Enter keeps it.
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert!(s.execute("layerp", &json!({})).is_err());
    assert!(s.execute("layerpmode", &json!({ "on": "maybe" })).is_err());
}

#[test]
fn layers_added_after_the_baseline_are_unreconciled_until_accepted() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "Walls" })).unwrap();
    // Without a baseline no layer is flagged.
    assert!(unreconciled(&mut s).is_empty());
    let r = s.execute("layer.reconcile", &json!({})).unwrap();
    assert_eq!(r["baseline"], true, "{r}");

    s.execute("layer.new", &json!({ "name": "Doors" })).unwrap();
    s.execute("layer.new", &json!({ "name": "Junk" })).unwrap();
    assert_eq!(unreconciled(&mut s), ["Doors", "Junk"]);

    let r = s.execute("layer.reconcile", &json!({ "names": ["doors"] })).unwrap();
    assert_eq!(r["reconciled"], json!(["Doors"]));
    assert_eq!(unreconciled(&mut s), ["Junk"]);
    assert!(s.execute("layer.reconcile", &json!({ "names": ["nothing"] })).is_err());

    // Renaming is not adding: a known layer stays reconciled and a new one stays new.
    s.execute("layer.set", &json!({ "name": "Walls", "newName": "A-WALL" })).unwrap();
    s.execute("layer.set", &json!({ "name": "Junk", "newName": "Junk2" })).unwrap();
    assert_eq!(unreconciled(&mut s), ["Junk2"]);

    let r = s.execute("layer.reconcile", &json!({})).unwrap();
    assert_eq!(r["reconciled"], json!(["Junk2"]));
    assert!(unreconciled(&mut s).is_empty());
    s.undo().unwrap();
    assert_eq!(unreconciled(&mut s), ["Junk2"]);
}

#[test]
fn a_deleted_layer_made_again_is_new() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({ "name": "A" })).unwrap();
    s.execute("layer.reconcile", &json!({})).unwrap();
    s.execute("layer.delete", &json!({ "name": "A" })).unwrap();
    s.execute("layer.new", &json!({ "name": "A" })).unwrap();
    assert_eq!(unreconciled(&mut s), ["A"]);
}

#[test]
fn dash_layer_reconcile_takes_names_and_wildcards() {
    let mut s = Session::new();
    s.execute("layer.reconcile", &json!({})).unwrap();
    for n in ["X-1", "X-2", "Y"] {
        s.execute("layer.new", &json!({ "name": n })).unwrap();
    }
    s.cmdline("-layer").unwrap();
    s.cmdline("e").unwrap();
    assert!(s.prompt_text().contains("reconcile"), "{}", s.prompt_text());
    s.cmdline("x-*").unwrap();
    s.cmdline("?").unwrap();
    s.cmdline("*").unwrap();
    assert!(s.log.iter().any(|l| l.starts_with('Y') && l.contains("unreconciled")), "{:?}", s.log);
    s.cmdline("").unwrap();
    assert_eq!(unreconciled(&mut s), ["Y"]);
}
