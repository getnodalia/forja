//! LAYTRANS, LAYWALK and LAYVPI.

use forja_engine::Session;
use forja_engine::doc::EntityKind;
use forja_engine::doc::color::Color;
use serde_json::json;

fn line_on(s: &mut Session, layer: &str, y: f64) -> String {
    s.execute("layer.current", &json!({ "name": layer })).unwrap();
    let h = s.execute("line", &json!({ "points": [[0, y], [10, y]] })).unwrap()["handles"][0].as_str().unwrap().to_string();
    s.execute("layer.current", &json!({ "name": "0" })).unwrap();
    h
}

fn drawing() -> Session {
    let mut s = Session::new();
    s.execute("linetype.load", &json!({ "name": "DASHED" })).ok();
    for n in ["WALLS_OLD", "Doors", "Text_old", "STD-WALL"] {
        s.execute("layer.new", &json!({ "name": n, "color": 3 })).unwrap();
    }
    line_on(&mut s, "WALLS_OLD", 0.0);
    line_on(&mut s, "WALLS_OLD", 1.0);
    line_on(&mut s, "Doors", 2.0);
    line_on(&mut s, "Text_old", 3.0);
    s
}

fn on_layer(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer.eq_ignore_ascii_case(layer)).count()
}

fn is_on(s: &Session, layer: &str) -> bool {
    s.doc().unwrap().layer(layer).unwrap().on
}

#[test]
fn laytrans_moves_objects_and_gives_the_standard_layer_its_properties() {
    let mut s = drawing();
    let r = s
        .execute(
            "laytrans",
            &json!({
                "map": { "WALLS_OLD": "STD-WALL", "Doors": "A-DOOR" },
                "standard": [
                    { "name": "STD-WALL", "color": 1 },
                    { "name": "A-DOOR", "color": 5, "lineweight": 0.35 }
                ]
            }),
        )
        .unwrap();
    assert_eq!(r["moved"], 3);
    assert_eq!(on_layer(&s, "STD-WALL"), 2);
    assert_eq!(on_layer(&s, "A-DOOR"), 1);
    let d = s.doc().unwrap();
    assert!(d.layer("WALLS_OLD").is_none() && d.layer("Doors").is_none());
    // An existing standard layer is restyled, a missing one is created with the standard's definition.
    assert_eq!(d.layer("STD-WALL").unwrap().color, Color::Index(1));
    assert_eq!(d.layer("A-DOOR").unwrap().color, Color::Index(5));
    assert_eq!(r["created"], json!(["A-DOOR"]));
}

#[test]
fn laytrans_without_a_definition_is_a_rename_and_is_undone_in_one_step() {
    let mut s = drawing();
    let undo = s.state().unwrap().undo.len();
    s.execute("laytrans", &json!({ "map": [{ "from": "Text_old", "to": "Notes" }] })).unwrap();
    assert_eq!(s.state().unwrap().undo.len(), undo + 1);
    let d = s.doc().unwrap();
    assert!(d.layer("Text_old").is_none());
    assert_eq!(d.layer("Notes").unwrap().color, Color::Index(3), "properties carried over");
    assert_eq!(on_layer(&s, "Notes"), 1);
    s.execute("undo", &json!({})).unwrap();
    assert!(s.doc().unwrap().layer("Text_old").is_some() && s.doc().unwrap().layer("Notes").is_none());
}

#[test]
fn laytrans_maps_a_layer_onto_itself_to_restyle_it_and_merges_layers_with_one_target() {
    let mut s = drawing();
    s.execute("laytrans", &json!({ "map": { "Doors": "Doors" }, "standard": [{ "name": "Doors", "color": 2 }] })).unwrap();
    assert_eq!(s.doc().unwrap().layer("Doors").unwrap().color, Color::Index(2));
    assert_eq!(on_layer(&s, "Doors"), 1);
    s.execute("laytrans", &json!({ "map": { "WALLS_OLD": "Merged", "Text_old": "merged" } })).unwrap();
    assert_eq!(on_layer(&s, "Merged"), 3);
    assert!(s.doc().unwrap().layer("Text_old").is_none());
}

#[test]
fn laytrans_refuses_bad_maps_and_changes_nothing() {
    let mut s = drawing();
    let before = s.doc().unwrap().layers.len();
    for p in [
        json!({}),
        json!({ "map": {} }),
        json!({ "map": { "Nope": "X" } }),
        json!({ "map": { "0": "X" } }),
        json!({ "map": { "Doors": "bad<name" } }),
        json!({ "map": { "Doors": "X|Y" } }),
        json!({ "map": { "Doors": "Z" }, "standard": [{ "name": "Z", "color": "nonsense" }] }),
        json!({ "map": { "Doors": "Z" }, "standard": [{ "name": "Z", "linetype": "NoSuchType" }] }),
        json!({ "map": { "Doors": "Text_old", "Text_old": "Q" } }),
        json!({ "map": [{ "from": "Doors", "to": "A" }, { "from": "doors", "to": "B" }] }),
        json!({ "map": { "Doors": 5 } }),
    ] {
        assert!(s.execute("laytrans", &p).is_err(), "{p}");
    }
    assert_eq!(s.doc().unwrap().layers.len(), before);
    assert_eq!(on_layer(&s, "Doors"), 1);
}

#[test]
fn laywalk_shows_only_the_matching_layers_and_restore_brings_the_rest_back() {
    let mut s = drawing();
    s.execute("layer.set", &json!({ "name": "Text_old", "on": false })).unwrap();
    let r = s.execute("laywalk", &json!({ "pattern": "WALLS*, Text_*" })).unwrap();
    assert!(is_on(&s, "WALLS_OLD") && is_on(&s, "Text_old"), "matching layers are shown, even if they were off");
    assert!(!is_on(&s, "Doors") && !is_on(&s, "0"));
    assert_eq!(r["shown"], json!(["WALLS_OLD", "Text_old"]));
    // A second step still returns to the state before the first.
    s.execute("laywalk", &json!({ "names": ["Doors"] })).unwrap();
    assert!(is_on(&s, "Doors") && !is_on(&s, "WALLS_OLD"));
    s.execute("laywalk", &json!({ "restore": true })).unwrap();
    assert!(is_on(&s, "WALLS_OLD") && is_on(&s, "Doors") && is_on(&s, "0") && !is_on(&s, "Text_old"));
    assert!(s.execute("laywalk", &json!({ "restore": true })).is_err(), "nothing left to restore");
}

#[test]
fn laywalk_reports_frozen_layers_and_refuses_empty_requests() {
    let mut s = drawing();
    s.execute("layer.set", &json!({ "name": "Doors", "frozen": true })).unwrap();
    let r = s.execute("laywalk", &json!({ "names": ["Doors"] })).unwrap();
    assert_eq!(r["frozen"], json!(["Doors"]));
    assert!(s.execute("laywalk", &json!({})).is_err());
    assert!(s.execute("laywalk", &json!({ "names": ["Nothing*"] })).is_err());
}

#[test]
fn laywalk_typed_walks_until_enter_and_restores() {
    let mut s = drawing();
    s.script("LAYWALK\nDoors\n").unwrap();
    assert!(s.running.is_some(), "still asking");
    assert!(is_on(&s, "Doors") && !is_on(&s, "WALLS_OLD"));
    s.script("Restore\n").unwrap();
    assert!(s.running.is_none());
    assert!(is_on(&s, "WALLS_OLD"));
}

fn frozen_in_viewport(s: &Session) -> Vec<String> {
    let d = s.doc().unwrap();
    d.layouts
        .iter()
        .flat_map(|l| l.entities.iter())
        .find_map(|e| match &e.kind {
            EntityKind::Viewport(v) if v.id != 1 => Some(v.frozen_layers.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn layvpi_freezes_every_other_layer_in_the_active_viewport_only() {
    let mut s = drawing();
    let door = line_on(&mut s, "Doors", 5.0);
    s.execute("layout.set", &json!({ "name": "Layout1" })).unwrap();
    let vp = s.execute("mview", &json!({ "layout": "Layout1" })).unwrap()["viewports"][0].as_str().unwrap().to_string();
    // Without an active viewport there is nothing to isolate in.
    assert!(s.execute("layvpi", &json!({ "layers": ["Doors"] })).is_err());
    s.execute("mspace", &json!({ "handle": vp })).unwrap();
    let r = s.execute("layvpi", &json!({ "handles": [door] })).unwrap();
    assert_eq!(r["isolated"], json!(["Doors"]));
    let frozen = frozen_in_viewport(&s);
    assert!(frozen.contains(&"WALLS_OLD".to_string()) && frozen.contains(&"Text_old".to_string()), "{frozen:?}");
    assert!(!frozen.contains(&"Doors".to_string()));
    // The layers themselves stay frozen nowhere and on.
    assert!(is_on(&s, "WALLS_OLD") && !s.doc().unwrap().layer("WALLS_OLD").unwrap().frozen);
}

#[test]
fn layvpi_needs_something_to_isolate_and_known_layers() {
    let mut s = drawing();
    s.execute("layout.set", &json!({ "name": "Layout1" })).unwrap();
    let vp = s.execute("mview", &json!({ "layout": "Layout1" })).unwrap()["viewports"][0].as_str().unwrap().to_string();
    assert!(s.execute("layvpi", &json!({ "viewport": vp, "layers": [] })).is_err());
    assert!(s.execute("layvpi", &json!({ "viewport": vp, "layers": ["Nope"] })).is_err());
    assert!(s.execute("layvpi", &json!({ "viewport": vp, "layers": ["Doors"] })).is_ok());
}
