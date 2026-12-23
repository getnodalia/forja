//! Dynamic blocks made with the Block Editor's commands: BPARAMETER, BACTION, BVSTATE, BVHIDE,
//! BLOOKUPTABLE…, as JSON and typed, and what BSAVE, BSAVEAS, undo and the references make of them.

use forja_engine::Session;
use forja_engine::doc::dynblock::{self, ActionKind, ParameterKind};
use forja_engine::doc::{EntityKind, Handle};
use forja_engine::{Input, geom::Vec2};
use serde_json::{Value, json};

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// A drawing with block Bar, a line from its base point (5, 5) to (15, 5) and a circle at its far
/// end, inserted at (100, 0) and (200, 0); the Block Editor open on it. The line, the circle and
/// the references.
fn bar() -> (Session, Value, Value, [Handle; 2]) {
    let mut s = Session::new();
    let l = run(&mut s, "line", json!({ "points": [[5, 5], [15, 5]] }))["handles"][0].clone();
    let c = run(&mut s, "circle", json!({ "center": [15, 5], "radius": 1 }))["handle"].clone();
    run(&mut s, "block", json!({ "name": "Bar", "base": [5, 5], "handles": [l, c], "keep": "delete" }));
    let r = [100, 200].map(|x| {
        run(&mut s, "insert", json!({ "name": "Bar", "at": [x, 0] }));
        s.doc().unwrap().model.handles().last().copied().unwrap()
    });
    run(&mut s, "bedit", json!({ "name": "Bar" }));
    let hs = s.doc().unwrap().model.handles();
    let of = |line: bool| hs.iter().find(|h| matches!(s.doc().unwrap().entity(**h).unwrap().kind, EntityKind::Line(_)) == line).unwrap().hex();
    let (l, c) = (json!(of(true)), json!(of(false)));
    (s, l, c, r)
}

/// A distance along the bar, stretching its far end.
fn stretching(s: &mut Session, l: &Value, c: &Value) -> i64 {
    let node =
        run(s, "bparameter", json!({ "type": "linear", "base": [0, 0], "end": [10, 0], "labelAt": [5, -3], "grips": 1 }))["node"].as_i64().unwrap();
    run(s, "baction", json!({ "type": "stretch", "parameter": node, "point": "end", "frame": [[8, -5], [12, 5]], "handles": [l, c] }));
    node
}

/// What reference `h` shows, in block coordinates: line ends and circle centres.
fn shows(s: &Session, h: Handle) -> Vec<Vec<f64>> {
    let d = s.doc().unwrap();
    let EntityKind::Insert(i) = &d.entity(h).unwrap().kind else { panic!("not a reference") };
    let mut out: Vec<Vec<f64>> = d
        .block(&i.block)
        .unwrap()
        .entities
        .iter()
        .filter(|e| e.common.visible)
        .map(|e| match &e.kind {
            EntityKind::Line(l) => vec![l.a.x, l.a.y, l.b.x, l.b.y],
            EntityKind::Circle(c) => vec![c.center.x, c.center.y],
            k => panic!("{}", k.type_name()),
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

fn set(s: &mut Session, h: Handle, name: &str, value: &str) {
    run(s, "blocks.reference.set", json!({ "handle": h.hex(), "name": name, "value": value }));
}

fn block(s: &Session, name: &str) -> dynblock::DynamicBlock {
    dynblock::dynamic_block(s.state().unwrap().drawing(), name).unwrap_or_else(|| panic!("{name} is not dynamic"))
}

fn echoed(s: &Session, text: &str) -> bool {
    s.log.iter().any(|l| l.contains(text))
}

#[test]
fn a_block_made_dynamic_changes_through_its_references() {
    let (mut s, l, c, [r, still]) = bar();
    stretching(&mut s, &l, &c);
    // Nothing reaches the drawing before BSAVE.
    assert!(dynblock::dynamic_block(s.state().unwrap().drawing(), "Bar").is_none());
    assert!(s.state().unwrap().block_unsaved());
    run(&mut s, "bclose", json!({}));
    let ParameterKind::Linear { base, end, label, .. } = &block(&s, "Bar").parameters[0].kind else { panic!() };
    // In the block's own coordinates.
    assert_eq!(([base.x, base.y], [end.x, end.y], label.as_str()), ([5.0, 5.0], [15.0, 5.0], "Distance1"));
    set(&mut s, r, "Distance1", "14");
    assert_eq!(shows(&s, r), [vec![5.0, 5.0, 19.0, 5.0], vec![19.0, 5.0]]);
    assert_eq!(shows(&s, still), [vec![5.0, 5.0, 15.0, 5.0], vec![15.0, 5.0]]);

    // The block changes: the reference shows it with the length it has, twice over.
    for y in [2.0, 3.0] {
        run(&mut s, "bedit", json!({ "name": "Bar" }));
        run(&mut s, "line", json!({ "points": [[0, y], [4, y]] }));
        run(&mut s, "bsave", json!({}));
        run(&mut s, "line", json!({ "points": [[0, y + 10.0], [4, y + 10.0]] }));
        run(&mut s, "bsave", json!({}));
        run(&mut s, "bclose", json!({}));
        let now = shows(&s, r);
        assert!(now.contains(&vec![5.0, 5.0, 19.0, 5.0]) && now.contains(&vec![5.0, y + 15.0, 9.0, y + 15.0]), "{now:?}");
    }
    assert_eq!(shows(&s, r).len(), 6);
    // One undo step for each save.
    s.undo().unwrap();
    assert_eq!(shows(&s, r).len(), 5);
    assert_eq!(shows(&s, r).iter().filter(|x| x.len() == 4 && x[2] == 19.0).count(), 1);
}

#[test]
fn authoring_is_undone_with_the_editor() {
    let (mut s, l, c, _) = bar();
    let node = stretching(&mut s, &l, &c);
    let list = |s: &mut Session| run(s, "block.elements", json!({}));
    assert_eq!(list(&mut s)["actions"].as_array().unwrap().len(), 1);
    // The editor's own coordinates.
    assert_eq!(list(&mut s)["parameters"][0]["kind"]["end"], json!({ "x": 10.0, "y": 0.0, "z": 0.0 }));
    s.undo().unwrap();
    assert_eq!(list(&mut s)["actions"].as_array().unwrap().len(), 0);
    s.undo().unwrap();
    assert_eq!(list(&mut s)["parameters"].as_array().unwrap().len(), 0);
    s.redo().unwrap();
    s.redo().unwrap();
    run(&mut s, "block.element.delete", json!({ "nodes": [node] }));
    assert_eq!(list(&mut s), json!({ "parameters": [], "actions": [], "grips": [], "state": null, "states": [] }));
    s.undo().unwrap();
    assert_eq!(list(&mut s)["grips"][0]["name"], "End Grip");
}

#[test]
fn a_copy_saved_as_another_block_has_its_own_parameters() {
    let (mut s, l, c, [r, _]) = bar();
    let node = stretching(&mut s, &l, &c);
    run(&mut s, "bsave", json!({}));
    run(&mut s, "block.element.set", json!({ "node": node, "label": "Length" }));
    run(&mut s, "bsaveas", json!({ "name": "Rod" }));
    // The source keeps what was saved, the copy has the change, also after an undo.
    s.undo().unwrap();
    run(&mut s, "bvstate", json!({ "action": "list" }));
    s.redo().unwrap();
    run(&mut s, "bclose", json!({ "save": true }));
    let label = |s: &Session, b: &str| block(s, b).parameters[0].kind.label().unwrap().to_string();
    assert_eq!((label(&s, "Bar"), label(&s, "Rod")), ("Distance1".into(), "Length".into()));
    set(&mut s, r, "Distance1", "20");
    run(&mut s, "insert", json!({ "name": "Rod", "at": [0, 50] }));
    let rod = *s.doc().unwrap().model.handles().last().unwrap();
    set(&mut s, rod, "Length", "7");
    assert_eq!(shows(&s, rod)[0], [5.0, 5.0, 12.0, 5.0]);
    assert_eq!(shows(&s, r)[0], [5.0, 5.0, 25.0, 5.0]);
    // Each works on its own objects.
    for b in ["Bar", "Rod"] {
        let has = &s.doc().unwrap().block(b).unwrap().entities;
        assert!(block(&s, b).actions.iter().flat_map(|a| &a.selection).all(|h| has.get(*h).is_some()));
    }
}

#[test]
fn visibility_states_show_and_hide_in_the_editor_and_out_of_it() {
    let (mut s, l, c, [r, _]) = bar();
    run(&mut s, "bparameter", json!({ "type": "visibility", "at": [0, 8] }));
    run(&mut s, "bvstate", json!({ "action": "rename", "name": "VisibilityState0", "to": "Both" }));
    // A new state is the current one, as in AutoCAD.
    let v = run(&mut s, "bvstate", json!({ "action": "new", "name": "Line" }));
    assert_eq!((&v["current"], &v["states"]), (&json!("Line"), &json!(["Both", "Line"])));
    run(&mut s, "bvhide", json!({ "handles": [c], "states": "current" }));
    let visible = |s: &Session, h: &Value| {
        let d = s.doc().unwrap();
        d.is_visible(d.entity(Handle::parse_hex(h.as_str().unwrap()).unwrap()).unwrap())
    };
    assert_eq!((visible(&s, &l), visible(&s, &c)), (true, false));
    // Drawn in Line: only there.
    let new = run(&mut s, "line", json!({ "points": [[0, 2], [3, 2]] }))["handles"][0].clone();
    run(&mut s, "bvstate", json!({ "action": "set", "name": "both" }));
    assert_eq!((visible(&s, &c), visible(&s, &new)), (true, false));
    // BVMODE 1 shows what is hidden too.
    run(&mut s, "setvar", json!({ "name": "BVMODE", "value": 1 }));
    assert!(visible(&s, &new));
    run(&mut s, "setvar", json!({ "name": "BVMODE", "value": 0 }));
    // The variable alone changes what is seen, and undoing a state's change goes back to it.
    assert!(!visible(&s, &new));
    run(&mut s, "bvstate", json!({ "action": "set", "name": "Line" }));
    assert!(visible(&s, &new));
    s.undo().unwrap();
    assert!(!visible(&s, &new));
    run(&mut s, "bvshow", json!({ "handles": [new], "states": ["Both"] }));
    assert!(visible(&s, &new));
    run(&mut s, "bvhide", json!({ "handles": [new], "states": ["Both"] }));
    run(&mut s, "bvstate", json!({ "action": "order", "order": ["Line", "Both"] }));
    run(&mut s, "bclose", json!({}));
    let d = s.doc().unwrap();
    assert!(d.hidden_objects.is_empty() && d.header.vars.keys().all(|k| !k.starts_with("FORJA_BV")));
    // The references show the first state now, and can be given the other.
    assert_eq!(shows(&s, r), [vec![5.0, 5.0, 15.0, 5.0], vec![5.0, 7.0, 8.0, 7.0]]);
    set(&mut s, r, "Visibility1", "Both");
    assert_eq!(shows(&s, r), [vec![5.0, 5.0, 15.0, 5.0], vec![15.0, 5.0]]);
    // The editor opens on the first state, and every object can be shown there again.
    run(&mut s, "bedit", json!({ "name": "Bar" }));
    assert!(!s.state().unwrap().block_unsaved());
    assert_eq!((visible(&s, &c), visible(&s, &new)), (false, true));
    run(&mut s, "bvstate", json!({ "action": "set", "name": "Both" }));
    assert_eq!((visible(&s, &c), visible(&s, &new)), (true, false));
    // A state is deleted; the reference that showed it shows the first.
    run(&mut s, "bvstate", json!({ "action": "delete", "name": "Both" }));
    run(&mut s, "bclose", json!({}));
    assert_eq!(shows(&s, r), [vec![5.0, 5.0, 15.0, 5.0], vec![5.0, 7.0, 8.0, 7.0]]);
}

#[test]
fn a_lookup_table_is_made_and_read() {
    let (mut s, l, c, [r, _]) = bar();
    let p = stretching(&mut s, &l, &c);
    let k = run(&mut s, "bparameter", json!({ "type": "lookup", "at": [0, -8], "label": "Size" }))["node"].clone();
    let t = run(&mut s, "blookuptable", json!({ "parameter": k, "columns": [{ "parameter": p }], "rows": [["10", "Short"], ["30", "Long"]] }));
    assert_eq!(t["rows"], json!([["10", "Short"], ["30", "Long"]]));
    assert_eq!(run(&mut s, "blookuptable", json!({ "parameter": "Size" })), t);
    run(&mut s, "bclose", json!({}));
    set(&mut s, r, "Size", "Long");
    assert_eq!(shows(&s, r)[0], [5.0, 5.0, 35.0, 5.0]);
}

#[test]
fn elements_change() {
    let (mut s, l, c, _) = bar();
    let p = stretching(&mut s, &l, &c);
    run(
        &mut s,
        "block.element.set",
        json!({ "node": "Distance1", "label": "Length", "description": "Along", "chain": true, "showProperties": false, "values": { "increment": 5, "min": 5, "max": 40 }, "end": [12, 0], "labelAt": [6, 4] }),
    );
    run(&mut s, "bgripset", json!({ "parameter": "Length", "grips": 2 }));
    let e = run(&mut s, "block.elements", json!({}));
    let k = &e["parameters"][0];
    assert_eq!(
        (&k["chain"], &k["showProperties"], &k["kind"]["description"], &k["kind"]["end"]["x"]),
        (&json!(true), &json!(false), &json!("Along"), &json!(12.0))
    );
    assert_eq!(k["labelAt"], json!({ "x": 6.0, "y": 4.0, "z": 0.0 }));
    assert_eq!(k["kind"]["values"], json!({ "flags": 7, "minimum": 5.0, "maximum": 40.0, "increment": 5.0, "list": [] }));
    let grips: Vec<i64> = e["grips"].as_array().unwrap().iter().map(|g| g["node"].as_i64().unwrap()).collect();
    assert_eq!(grips.len(), 2);
    let r = run(&mut s, "bcycleorder", json!({ "order": [grips[1], grips[0]] }));
    assert_eq!(r["grips"].as_array().unwrap().iter().map(|g| g["order"].as_i64()).collect::<Vec<_>>(), [Some(1), Some(0)]);
    let a = e["actions"][0]["node"].clone();
    run(&mut s, "block.element.set", json!({ "node": a, "multiplier": 2, "name": "Reach", "handles": [l] }));
    let e = run(&mut s, "block.elements", json!({}));
    assert_eq!(
        (&e["actions"][0]["name"], &e["actions"][0]["kind"]["multiplier"], &e["actions"][0]["selection"]),
        (&json!("Reach"), &json!(2.0), &json!([l]))
    );
    let _ = p;
}

#[test]
fn an_erased_object_leaves_the_actions() {
    let (mut s, l, c, _) = bar();
    stretching(&mut s, &l, &c);
    run(&mut s, "erase", json!({ "handles": [c] }));
    assert_eq!(run(&mut s, "block.elements", json!({}))["actions"][0]["selection"], json!([l]));
    s.undo().unwrap();
    assert_eq!(run(&mut s, "block.elements", json!({}))["actions"][0]["selection"], json!([l, c]));
}

#[test]
fn a_value_no_block_can_have_is_an_error() {
    let (mut s, l, _, _) = bar();
    let before = s.state().unwrap().doc.clone();
    for (cmd, p) in [
        ("bparameter", json!({})),
        ("bparameter", json!({ "type": "sideways", "at": [0, 0] })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0] })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0], "end": [0, 0] })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0], "end": [5, 0], "grips": 3 })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0], "end": [5, 0], "grips": -1 })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0], "end": [5, 0], "values": { "increment": -1 } })),
        ("bparameter", json!({ "type": "linear", "base": [0, 0], "end": [5, 0], "values": { "list": ["a"] } })),
        ("bparameter", json!({ "type": "alignment", "base": [0, 0], "end": [5, 0] })),
        ("baction", json!({ "type": "move", "parameter": 9, "handles": [l] })),
        ("baction", json!({ "type": "move" })),
        ("bgripset", json!({ "parameter": "Distance9", "grips": 1 })),
        ("bcycleorder", json!({ "order": [4] })),
        ("bvstate", json!({ "action": "new", "name": "A" })),
        ("bvhide", json!({ "handles": [l] })),
        ("blookuptable", json!({ "parameter": 1 })),
        ("block.element.set", json!({ "node": 7 })),
        ("block.element.delete", json!({ "nodes": [7] })),
        ("block.element.delete", json!({})),
    ] {
        let e = s.execute(cmd, &p);
        assert!(e.is_err(), "{cmd} {p}");
        assert!(!e.unwrap_err().to_string().contains("nternal"), "{cmd} {p}");
    }
    assert!(std::sync::Arc::ptr_eq(&before, &s.state().unwrap().doc));
    run(&mut s, "bclose", json!({}));
    let e = s.execute("bparameter", &json!({ "type": "point", "at": [0, 0] })).unwrap_err().to_string();
    assert!(e.contains("Block Editor"), "{e}");
}

fn typed(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap_or_else(|e| panic!("{l:?}: {e}"));
    }
}

fn asks(s: &Session, text: &str) {
    let p = s.current_prompt().map(|p| p.display()).unwrap_or_default();
    assert!(p.contains(text), "{p}");
}

#[test]
fn typed_as_in_autocad() {
    let (mut s, l, c, [r, _]) = bar();
    let hex = |v: &Value| Handle::parse_hex(v.as_str().unwrap()).unwrap();
    typed(&mut s, &["BPARAMETER"]);
    asks(&s, "Enter parameter type [pOint/Linear/Polar/XY/Rotation/Flip/Visibility/looKup]");
    typed(&mut s, &["L"]);
    asks(&s, "Specify start point or [Name/Label/Chain/Description/Palette/Value set]");
    typed(&mut s, &["L", "Length", "V", "I", "2", "4", "40", "0,0", "10,0"]);
    asks(&s, "Specify label location");
    typed(&mut s, &["5,-3"]);
    asks(&s, "Enter number of grips [0/1/2] <2>");
    typed(&mut s, &["1"]);
    assert!(s.current_prompt().is_none());
    typed(&mut s, &["BACTION"]);
    asks(&s, "Select parameter");
    s.input(Input::Point(Vec2::new(6.0, 0.0))).unwrap();
    asks(&s, "Enter action type [Array/Move/Scale/sTretch]");
    typed(&mut s, &["T"]);
    asks(&s, "Specify parameter point to associate with action or [sTart point/Second point] <Second point>");
    typed(&mut s, &["", "8,-5", "12,5"]);
    asks(&s, "Select objects");
    s.input(Input::Pick(vec![hex(&l), hex(&c)])).unwrap();
    typed(&mut s, &[""]);
    assert!(s.current_prompt().is_none());
    typed(&mut s, &["BPARAMETER", "V", "0,8", ""]);
    typed(&mut s, &["-BVSTATE", "N", "Bare", ""]);
    typed(&mut s, &["BVHIDE"]);
    s.input(Input::Pick(vec![hex(&c)])).unwrap();
    typed(&mut s, &["", ""]);
    typed(&mut s, &["BGRIPSET", "Length", "2"]);
    run(&mut s, "bclose", json!({}));
    let m = block(&s, "Bar");
    assert!(matches!(&m.actions[0].kind, ActionKind::Stretch { frame, .. } if frame.len() == 2));
    assert_eq!(m.parameters[0].grips.len(), 2);
    set(&mut s, r, "Length", "15");
    set(&mut s, r, "Visibility1", "Bare");
    // 15 is not one of 4, 6, 8…: the nearest is.
    let x = shows(&s, r);
    assert!(x.len() == 1 && (x[0][2] - 5.0) % 2.0 == 0.0 && (x[0][2] - 20.0).abs() <= 1.0, "{x:?}");
}

#[test]
fn a_parameter_is_erased_by_its_name() {
    let (mut s, l, c, _) = bar();
    stretching(&mut s, &l, &c);
    typed(&mut s, &["BLOCK.ELEMENT.DELETE", "Distance1", ""]);
    assert_eq!(run(&mut s, "block.elements", json!({}))["parameters"], json!([]));
    assert!(!echoed(&s, "can't be edited in Forja yet"));
}

#[test]
fn every_type_and_action_typed() {
    let (mut s, l, c, [r, _]) = bar();
    let hex = |v: &Value| Handle::parse_hex(v.as_str().unwrap()).unwrap();
    // A rotation, measured from a base angle.
    typed(&mut s, &["BPARAMETER", "R", "L", "Turn", "V", "L", "0,45,90", "0,0", "10", "B", "0", "45", "0,12", ""]);
    typed(&mut s, &["BACTION", "Turn"]);
    asks(&s, "Select objects");
    s.input(Input::Pick(vec![hex(&l)])).unwrap();
    typed(&mut s, &[""]);
    // A flip.
    typed(&mut s, &["BPARAMETER", "F", "N", "Side", "C", "0,-1", "0,1", "", ""]);
    assert!(s.current_prompt().is_none(), "{:?}", s.log);
    typed(&mut s, &["BACTION", "Side"]);
    s.input(Input::Pick(vec![hex(&c)])).unwrap();
    typed(&mut s, &[""]);
    // Two distances and an array along them.
    typed(&mut s, &["BPARAMETER", "XY", "0,0"]);
    typed(&mut s, &["5,0"]);
    asks(&s, "Specify endpoint");
    typed(&mut s, &["5,5", "3,-2", "4"]);
    typed(&mut s, &["BACTION", "XY", "A"]);
    s.input(Input::Pick(vec![hex(&c)])).unwrap();
    typed(&mut s, &["", "5"]);
    asks(&s, "Enter the distance between columns (|||)");
    typed(&mut s, &["0"]);
    asks(&s, "Enter the distance between columns (|||)");
    typed(&mut s, &["6"]);
    // A position moved with a polygon frame stretch.
    typed(&mut s, &["BPARAMETER", "O", "P", "N", "10,0", "12,3", ""]);
    typed(&mut s, &["BACTION", "Position1", "T"]);
    asks(&s, "Specify first corner of stretch frame or [CPolygon]");
    typed(&mut s, &["CP", "8,-3", "13,-3", "13,3", "8,3", ""]);
    s.input(Input::Pick(vec![hex(&l)])).unwrap();
    typed(&mut s, &[""]);
    typed(&mut s, &["BPARAMETER", "K", "0,-9", "0"]);
    typed(&mut s, &["BACTION", "Lookup1"]);
    assert!(s.current_prompt().is_none());

    let e = run(&mut s, "block.elements", json!({}));
    let kinds = |k: &str| e[k].as_array().unwrap().iter().map(|p| p["kind"]["type"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(kinds("parameters"), ["rotation", "flip", "xy", "point", "lookup"]);
    assert_eq!(kinds("actions"), ["rotate", "flip", "array", "stretch", "lookup"]);
    let turn = &e["parameters"][0]["kind"];
    let list: Vec<f64> = turn["values"]["list"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap().round()).collect();
    assert_eq!((turn["label"].as_str(), list), (Some("Turn"), vec![0.0, 45.0, 90.0]));
    assert!((turn["end"]["y"].as_f64().unwrap() - 50f64.sqrt()).abs() < 1e-9);
    assert_eq!(e["parameters"][1]["element"], "Side");
    assert_eq!(e["parameters"][3]["showProperties"], false);
    assert_eq!(e["actions"][2]["kind"], json!({ "type": "array", "rowOffset": 5.0, "columnOffset": 6.0 }));
    assert_eq!(e["actions"][3]["kind"]["frame"].as_array().unwrap().len(), 4);
    run(&mut s, "bclose", json!({}));
    set(&mut s, r, "Turn", "90");
    let up = shows(&s, r).into_iter().find(|x| x.len() == 4).unwrap();
    assert!((up[2] - up[0]).hypot(up[3] - up[1]) > 9.99, "{up:?}");
}

#[test]
fn hidden_objects_are_picked_to_show_them() {
    let (mut s, _, c, _) = bar();
    let h = Handle::parse_hex(c.as_str().unwrap()).unwrap();
    let hidden = |s: &Session| s.doc().unwrap().hidden_objects.contains(&h);
    typed(&mut s, &["BVHIDE"]);
    assert!(s.current_prompt().is_none());
    run(&mut s, "bparameter", json!({ "type": "visibility", "at": [0, 8] }));
    run(&mut s, "bvhide", json!({ "handles": [c] }));
    let doc = s.state().unwrap().doc.clone();
    typed(&mut s, &["BVSHOW"]);
    assert!(!hidden(&s));
    s.cancel();
    assert!(hidden(&s) && std::sync::Arc::ptr_eq(&doc, &s.state().unwrap().doc));
    typed(&mut s, &["BVSHOW"]);
    s.input(Input::Pick(vec![h])).unwrap();
    typed(&mut s, &["", "A"]);
    assert!(!hidden(&s));
    s.undo().unwrap();
    assert!(hidden(&s));
}

#[test]
fn the_drawing_itself_is_made_dynamic() {
    let mut s = Session::new();
    let l = run(&mut s, "line", json!({ "points": [[0, 0], [10, 0]] }))["handles"][0].clone();
    let c = run(&mut s, "circle", json!({ "center": [10, 0], "radius": 1 }))["handle"].clone();
    run(&mut s, "bedit", json!({ "name": "<Current Drawing>" }));
    stretching(&mut s, &l, &c);
    run(&mut s, "bparameter", json!({ "type": "visibility", "at": [0, 8] }));
    run(&mut s, "bvstate", json!({ "action": "new", "name": "Bare" }));
    run(&mut s, "bvhide", json!({ "handles": [c] }));
    run(&mut s, "bclose", json!({}));
    let m = block(&s, "*Model_Space");
    assert_eq!((m.parameters.len(), m.actions.len()), (2, 1));
    // The drawing shows its first state, with nothing left hidden by the editor.
    let d = s.doc().unwrap();
    assert!(d.hidden_objects.is_empty() && d.model.iter().all(|e| e.common.visible));
}

#[test]
fn a_type_chosen_in_the_menu_is_not_asked() {
    let (mut s, l, c, _) = bar();
    // An action needs a parameter it can follow.
    assert!(s.cmdline("BACTION.STRETCH").is_err() || s.running.is_none());
    typed(&mut s, &["BPARAMETER.LINEAR", "0,0", "10,0", "5,-3", "1"]);
    let list = run(&mut s, "block.elements", json!({}));
    assert_eq!((&list["parameters"][0]["kind"]["type"], &list["parameters"][0]["labelAt"]["y"]), (&json!("linear"), &json!(-3.0)));
    s.cmdline("BACTION.STRETCH").unwrap();
    assert!(s.prompt_text().contains("Select parameter"), "{}", s.prompt_text());
    s.cmdline("Distance1").unwrap();
    assert!(s.prompt_text().contains("point to associate"), "{}", s.prompt_text());
    s.cancel();
    let node = list["parameters"][0]["node"].clone();
    run(&mut s, "baction.move", json!({ "parameter": node, "type": "scale", "handles": [l, c] }));
    assert_eq!(run(&mut s, "block.elements", json!({}))["actions"][0]["kind"]["type"], "move");
    // A distance can't be flipped.
    let e = s.execute("baction.flip", &json!({ "parameter": node, "handles": [c] })).unwrap_err().to_string();
    assert!(!e.is_empty());
    run(&mut s, "bparameter.visibility", json!({ "at": [0, 5] }));
    let refused = s.cmdline("BPARAMETER.VISIBILITY").is_err() || echoed(&s, "only one");
    assert!(refused && s.running.is_none());
}

#[test]
fn opening_a_dynamic_block_says_where_its_parameters_are() {
    let (mut s, l, c, _) = bar();
    assert!(!echoed(&s, "BAUTHORPALETTE"));
    stretching(&mut s, &l, &c);
    run(&mut s, "bclose", json!({}));
    run(&mut s, "bedit", json!({ "name": "Bar" }));
    assert!(echoed(&s, "BAUTHORPALETTE"));
}

#[test]
fn zoom_extents_in_the_editor_takes_the_parameters_in() {
    let (mut s, ..) = bar();
    run(&mut s, "bparameter.linear", json!({ "base": [0, 0], "end": [10, 0], "labelAt": [5, -300] }));
    run(&mut s, "bparameter.point", json!({ "at": [400, 0], "labelAt": [400, 0] }));
    run(&mut s, "zoom.extents", json!({}));
    let v = s.state().unwrap().view();
    assert!(v.height > 300.0 && v.center.y - v.height / 2.0 <= -300.0, "{v:?}");
    assert!(v.center.x > 150.0, "{v:?}");
}
