// SPDX-License-Identifier: MIT OR Apache-2.0
use forja_doc::EntityKind;
use serde_json::{Value, json};

use crate::Session;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// A session whose drawing unit is the metre.
fn metres() -> Session {
    let mut s = Session::new();
    s.doc_mut().unwrap().header.set_i64("INSUNITS", 6);
    s
}

fn f(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or_else(|| panic!("`{key}` missing in {v}"))
}

fn count_on(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count()
}

fn l_shaped_wall(s: &mut Session) -> Value {
    s.execute(
        "wall",
        &json!({ "path": [[0, 0], [5, 0], [5, 4]], "thickness": 0.2, "height": 3.0, "material": "Concrete", "level": "L1", "name": "W1" }),
    )
    .unwrap()
}

#[test]
fn a_wall_is_drawn_as_a_closed_polyline_that_carries_its_definition() {
    let mut s = metres();
    let r = l_shaped_wall(&mut s);
    assert!(close(f(&r, "length"), 9.0, 1e-9));
    let h = forja_doc::Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    let e = s.doc().unwrap().entity(h).unwrap().clone();
    assert_eq!(e.common.layer, "A-WALL");
    assert!(matches!(&e.kind, EntityKind::LwPolyline(p) if p.closed && p.vertices.len() == 6));
    assert_eq!(e.common.xdata.first().map(|t| t.value.as_str()), Some("FORJA_BIM"));
    // Net volume = outline area x height; the mitred outline of a 9 m wall 0.2 m thick.
    let q = s.execute("qto", &json!({})).unwrap();
    let wall = &q["rows"][0];
    assert_eq!(wall["kind"], "wall");
    // A mitred corner adds as much outside as it takes inside: centre length x thickness x height.
    assert!(close(f(wall, "volume"), 9.0 * 0.2 * 3.0, 1e-9), "{wall}");
}

#[test]
fn a_wall_can_be_undone() {
    let mut s = metres();
    l_shaped_wall(&mut s);
    assert_eq!(count_on(&s, "A-WALL"), 1);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(count_on(&s, "A-WALL"), 0);
}

#[test]
fn an_opening_is_deducted_from_the_wall_and_drawn() {
    let mut s = metres();
    let w = s.execute("wall", &json!({ "path": [[0, 0], [10, 0]], "thickness": 0.25, "height": 3.0 })).unwrap();
    let before = f(&s.execute("qto", &json!({})).unwrap()["rows"][0], "volume");
    let o = s.execute("opening", &json!({ "wall": w["handle"], "type": "door", "offset": 1.0, "width": 0.9, "height": 2.1 })).unwrap();
    assert_eq!(o["openings"], 1);
    assert_eq!(count_on(&s, "A-DOOR"), 1);
    let after = f(&s.execute("qto", &json!({})).unwrap()["rows"][0], "volume");
    assert!(close(before - after, 0.9 * 2.1 * 0.25, 1e-9), "{before} {after}");
    // A window further along, then a void: three layers' worth of footprints.
    s.execute("opening", &json!({ "wall": w["handle"], "type": "window", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).unwrap();
    assert_eq!(count_on(&s, "A-GLAZ"), 1);
    // Overlapping the door is refused and changes nothing.
    let bad = s.execute("opening", &json!({ "wall": w["handle"], "type": "door", "offset": 1.5, "width": 0.9, "height": 2.1 }));
    assert!(bad.is_err());
    assert_eq!(count_on(&s, "A-DOOR"), 1);
}

#[test]
fn an_opening_can_be_placed_by_a_point_on_the_wall() {
    let mut s = metres();
    let w = s.execute("wall", &json!({ "path": [[0, 0], [10, 0]], "thickness": 0.25, "height": 3.0 })).unwrap();
    let o = s.execute("opening", &json!({ "wall": w["handle"], "type": "window", "at": [5.0, 0.4], "width": 1.0, "height": 1.0 })).unwrap();
    // Centred on the point projected onto the wall: starts 4.5 m along.
    assert!(close(f(&o, "offset"), 4.5, 1e-9), "{o}");
}

#[test]
fn units_follow_the_drawing_and_reports_are_in_metres() {
    let mut s = Session::new();
    s.doc_mut().unwrap().header.set_i64("INSUNITS", 4); // millimetres
    let r = s.execute("wall", &json!({ "path": [[0, 0], [5000, 0]] })).unwrap();
    // The defaults are 200 mm thick and 2.8 m high, in drawing units.
    assert!(close(f(&r, "length"), 5.0, 1e-9));
    let q = s.execute("qto", &json!({})).unwrap();
    assert!(close(f(&q["rows"][0], "volume"), 5.0 * 0.2 * 2.8, 1e-9), "{q}");
}

#[test]
fn slabs_columns_and_beams_have_quantities() {
    let mut s = metres();
    s.execute("slab", &json!({ "boundary": [[0, 0], [6, 0], [6, 4], [0, 4]], "thickness": 0.25, "material": "Concrete", "level": "L1" })).unwrap();
    s.execute("column", &json!({ "at": [0.0, 0.0], "width": 0.3, "depth": 0.4, "height": 3.0, "material": "Concrete", "level": "L1" })).unwrap();
    s.execute("column", &json!({ "at": [6.0, 0.0], "diameter": 0.4, "height": 3.0, "material": "Steel", "level": "L1" })).unwrap();
    s.execute("beam", &json!({ "from": [0, 0], "to": [6, 0], "width": 0.3, "depth": 0.5, "base": 3.0, "material": "Steel", "level": "L1" })).unwrap();
    let q = s.execute("qto", &json!({ "groupByMaterial": true })).unwrap();
    let rows = q["rows"].as_array().unwrap();
    let find = |k: &str, m: &str| rows.iter().find(|r| r["kind"] == k && r["material"] == m).unwrap_or_else(|| panic!("{k}/{m} in {q}"));
    assert!(close(f(find("slab", "Concrete"), "volume"), 6.0 * 4.0 * 0.25, 1e-9));
    assert!(close(f(find("column", "Concrete"), "volume"), 0.3 * 0.4 * 3.0, 1e-9));
    assert!(close(f(find("column", "Steel"), "volume"), std::f64::consts::PI * 0.2 * 0.2 * 3.0, 1e-9));
    assert!(close(f(find("beam", "Steel"), "volume"), 6.0 * 0.3 * 0.5, 1e-9));
    assert!(close(f(&q["totals"], "volume"), 6.0 + 0.36 + std::f64::consts::PI * 0.12 + 0.9, 1e-9));
    // The layers follow the usual drafting convention.
    assert_eq!(count_on(&s, "A-FLOR"), 1);
    assert_eq!(count_on(&s, "S-COLS"), 2);
    assert_eq!(count_on(&s, "S-BEAM"), 1);
}

#[test]
fn a_budget_prices_what_matches_and_lists_the_rest() {
    let mut s = metres();
    s.execute("slab", &json!({ "boundary": [[0, 0], [10, 0], [10, 10], [0, 10]], "thickness": 0.2, "material": "Concrete" })).unwrap();
    s.execute("column", &json!({ "at": [1.0, 1.0], "width": 0.3, "depth": 0.3, "height": 3.0, "material": "Concrete" })).unwrap();
    s.execute("column", &json!({ "at": [9.0, 9.0], "width": 0.3, "depth": 0.3, "height": 3.0, "material": "Timber" })).unwrap();
    s.execute("beam", &json!({ "from": [1, 1], "to": [9, 1], "base": 3.0 })).unwrap();
    let r = s
        .execute(
            "budget",
            &json!({
                "prices": [
                    { "code": "C1", "description": "Concrete", "material": "Concrete", "measure": "m3", "price": 100.0 },
                    { "code": "P1", "description": "Columns", "kind": "column", "measure": "unit", "price": 50.0 }
                ],
                "overhead": 13.0, "profit": 6.0, "tax": 21.0
            }),
        )
        .unwrap();
    // Concrete: slab 20 m3 + column 0.27 m3 at 100; two columns at 50.
    let subtotal = (20.0 + 0.27) * 100.0 + 2.0 * 50.0;
    assert!(close(f(&r, "subtotal"), subtotal, 1e-6), "{r}");
    let before_tax = subtotal * 1.19;
    assert!(close(f(&r, "total"), before_tax * 1.21, 1e-6));
    // Only the beam matches no rule (the timber column is still a column, priced by P1).
    assert_eq!(r["unpriced"], json!([4]));
    assert_eq!(r["unpricedHandles"].as_array().unwrap().len(), 1);
}

#[test]
fn ifc_export_then_import_reproduces_the_model() {
    let mut a = metres();
    a.execute("wall", &json!({ "path": [[0, 0], [5, 0], [5, 4]], "thickness": 0.2, "height": 3.0, "material": "Brick", "level": "L1" })).unwrap();
    a.execute("slab", &json!({ "boundary": [[0, 0], [5, 0], [5, 4], [0, 4]], "thickness": 0.3, "material": "Concrete", "level": "L1" })).unwrap();
    a.execute("column", &json!({ "at": [1.0, 1.0], "diameter": 0.4, "height": 3.0, "level": "L1" })).unwrap();
    let out = a.execute("ifcout", &json!({ "project": "House" })).unwrap();
    assert_eq!(out["elements"], 3);
    let mut b = metres();
    let r = b.execute("ifcin", &json!({ "data": out["data"] })).unwrap();
    assert_eq!(r["elements"], 3);
    assert_eq!(r["project"], "House");
    let qa = a.execute("qto", &json!({ "groupByMaterial": true, "groupByLevel": true })).unwrap();
    let qb = b.execute("qto", &json!({ "groupByMaterial": true, "groupByLevel": true })).unwrap();
    assert!(close(f(&qa["totals"], "volume"), f(&qb["totals"], "volume"), 1e-6), "{qa} {qb}");
    // Materials and levels survive.
    assert_eq!(qa["rows"].as_array().unwrap().len(), qb["rows"].as_array().unwrap().len());
    assert!(qb["rows"].as_array().unwrap().iter().any(|r| r["material"] == "Brick" && r["level"] == "L1"));
}

#[test]
fn an_ifc_import_says_what_it_left_out() {
    // Openings are written to IFC but not read back yet: the import must say so, not hide it.
    let mut a = metres();
    let w = a.execute("wall", &json!({ "path": [[0, 0], [5, 0]], "thickness": 0.2, "height": 3.0 })).unwrap();
    a.execute("opening", &json!({ "wall": w["handle"], "type": "window", "offset": 1.0, "width": 1.0, "height": 1.0, "sill": 1.0 })).unwrap();
    let out = a.execute("ifcout", &json!({})).unwrap();
    let mut b = metres();
    let r = b.execute("ifcin", &json!({ "data": out["data"] })).unwrap();
    assert_eq!(r["elements"], 1);
    let warnings = r["warnings"].to_string().to_lowercase();
    assert!(warnings.contains("opening") || warnings.contains("window"), "{warnings}");
}

#[test]
fn the_ifc_import_scales_to_the_drawing_unit() {
    let mut a = metres();
    a.execute("column", &json!({ "at": [2.0, 3.0], "width": 0.3, "depth": 0.3, "height": 3.0 })).unwrap();
    let out = a.execute("ifcout", &json!({})).unwrap();
    let mut b = Session::new();
    b.doc_mut().unwrap().header.set_i64("INSUNITS", 4);
    b.execute("ifcin", &json!({ "data": out["data"] })).unwrap();
    let q = b.execute("qto", &json!({})).unwrap();
    assert!(close(f(&q["totals"], "volume"), 0.27, 1e-9));
    // In millimetres the column sits at (2000, 3000).
    let found =
        b.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::LwPolyline(p) if p.vertices.iter().any(|v| close(v.p.x, 1850.0, 1e-6))));
    assert!(found);
}

#[test]
fn the_selection_narrows_a_takeoff() {
    let mut s = metres();
    let w = l_shaped_wall(&mut s);
    s.execute("column", &json!({ "at": [1.0, 1.0], "width": 0.3, "depth": 0.3, "height": 3.0 })).unwrap();
    let h = forja_doc::Handle::parse_hex(w["handle"].as_str().unwrap()).unwrap();
    s.set_selection(vec![h]);
    let q = s.execute("qto", &json!({})).unwrap();
    assert_eq!(q["rows"].as_array().unwrap().len(), 1);
    assert_eq!(q["rows"][0]["kind"], "wall");
}

#[test]
fn bad_input_is_an_error_and_draws_nothing() {
    let mut s = metres();
    for (cmd, p) in [
        ("wall", json!({})),
        ("wall", json!({ "path": [[0, 0]] })),
        ("wall", json!({ "path": [[0, 0], [5, 0]], "thickness": 0 })),
        ("wall", json!({ "path": [[0, 0], [5, 0]], "thickness": -1 })),
        ("wall", json!({ "path": [[0, 0], [5, 0]], "height": "tall" })),
        ("wall", json!({ "path": [[0, 0], [5, 5], [5, 0], [0, 5]] })),
        ("wall", json!({ "path": [[0, 0], [1e30, 0]] })),
        ("slab", json!({ "boundary": [[0, 0], [1, 1]] })),
        ("slab", json!({ "boundary": [[0, 0], [4, 4], [4, 0], [0, 4]] })),
        ("column", json!({ "at": [0, 0] })),
        ("column", json!({ "at": [0, 0], "width": 0.3, "depth": 0.3, "diameter": 0.3 })),
        ("beam", json!({ "from": [0, 0], "to": [0, 0] })),
        ("opening", json!({ "type": "door", "offset": 0, "width": 1, "height": 2 })),
        ("opening", json!({ "wall": "FFFF", "type": "door", "offset": 0, "width": 1, "height": 2 })),
        ("qto", json!({})),
        ("budget", json!({ "prices": [] })),
        ("ifcin", json!({ "data": "bm90IGlmYw==" })),
        ("ifcin", json!({})),
        ("ifcout", json!({})),
    ] {
        assert!(s.execute(cmd, &p).is_err(), "{cmd} {p} should be refused");
    }
    assert_eq!(s.doc().unwrap().model.iter().count(), 0);
}

#[test]
fn an_opening_outside_its_wall_is_refused() {
    let mut s = metres();
    let w = s.execute("wall", &json!({ "path": [[0, 0], [3, 0], [3, 3]], "thickness": 0.2, "height": 3.0 })).unwrap();
    // Straddling the corner between two segments.
    assert!(s.execute("opening", &json!({ "wall": w["handle"], "type": "door", "offset": 2.8, "width": 0.9, "height": 2.1 })).is_err());
    // Taller than the wall.
    assert!(s.execute("opening", &json!({ "wall": w["handle"], "type": "door", "offset": 0.5, "width": 0.9, "height": 3.5 })).is_err());
}

fn edit_polyline(s: &mut Session, h: &str, f: impl FnOnce(&mut forja_doc::LwPolyline)) {
    let h = forja_doc::Handle::parse_hex(h).unwrap();
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| {
            if let EntityKind::LwPolyline(p) = &mut e.kind {
                f(p);
            }
        })
        .unwrap();
}

#[test]
fn a_moved_element_keeps_its_definition_and_a_stretched_one_is_left_out() {
    let mut s = metres();
    let w = s.execute("wall", &json!({ "path": [[0, 0], [10, 0]], "thickness": 0.25, "height": 3.0 })).unwrap();
    let h = w["handle"].as_str().unwrap().to_string();
    let before = f(&s.execute("qto", &json!({})).unwrap()["rows"][0], "volume");
    // MOVE: every vertex shifts and the elevation rises; the definition follows.
    edit_polyline(&mut s, &h, |p| {
        for v in &mut p.vertices {
            v.p.x += 100.0;
            v.p.y -= 20.0;
        }
        p.elevation += 3.0;
    });
    let moved = s.execute("qto", &json!({})).unwrap();
    assert!(close(f(&moved["rows"][0], "volume"), before, 1e-9));
    // An opening placed afterwards uses the wall where it is now.
    let o = s.execute("opening", &json!({ "wall": h, "type": "door", "offset": 1.0 })).unwrap();
    assert_eq!(o["openings"], 1);
    let door = s.doc().unwrap().model.iter().find(|e| e.common.layer == "A-DOOR").unwrap().clone();
    assert!(matches!(&door.kind, EntityKind::LwPolyline(p) if close(p.elevation, 3.0, 1e-9) && p.vertices.iter().all(|v| v.p.x > 99.0)));
    // STRETCH: one vertex dragged away; the definition no longer says what is drawn.
    edit_polyline(&mut s, &h, |p| {
        if let Some(v) = p.vertices.first_mut() {
            v.p.x -= 7.0;
        }
    });
    assert!(s.execute("qto", &json!({})).is_err(), "the only element is stale");
    s.execute("column", &json!({ "at": [0.0, 0.0], "width": 0.3, "depth": 0.3 })).unwrap();
    let q = s.execute("qto", &json!({})).unwrap();
    assert_eq!(q["rows"].as_array().unwrap().len(), 1);
    assert_eq!(q["stale"], json!([h]));
    assert!(s.execute("opening", &json!({ "wall": h, "offset": 4.0 })).is_err());
}

#[test]
fn a_damaged_definition_is_ignored_not_trusted() {
    let mut s = metres();
    let w = s.execute("wall", &json!({ "path": [[0, 0], [4, 0]] })).unwrap();
    let h = forja_doc::Handle::parse_hex(w["handle"].as_str().unwrap()).unwrap();
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| {
            for t in e.common.xdata.iter_mut().filter(|t| t.code == 1000) {
                t.value = t.value.replace("\"t\":\"wall\"", "\"t\":\"nonsense\"");
            }
        })
        .unwrap();
    assert!(s.execute("qto", &json!({})).is_err());
}

#[test]
fn clicking_draws_the_same_elements_the_commands_do() {
    let mut s = metres();
    s.cmdline("wall").unwrap();
    assert!(s.running.is_some());
    // The option letter asks a number, then the points follow.
    s.cmdline("t").unwrap();
    s.cmdline("0.3").unwrap();
    for pt in ["0,0", "6,0", "6,4"] {
        s.cmdline(pt).unwrap();
    }
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert_eq!(count_on(&s, "A-WALL"), 1);
    let q = s.execute("qto", &json!({})).unwrap();
    assert!(close(f(&q["rows"][0], "volume"), 10.0 * 0.3 * 2.8, 1e-9), "{q}");
    // Two columns in one command, then a door by pointing at the wall.
    s.cmdline("column").unwrap();
    s.cmdline("1,2").unwrap();
    s.cmdline("2,2").unwrap();
    s.cmdline("").unwrap();
    assert_eq!(count_on(&s, "S-COLS"), 2);
    s.cmdline("opening").unwrap();
    s.cmdline("3,0.1").unwrap();
    s.cmdline("").unwrap();
    assert_eq!(count_on(&s, "A-DOOR"), 1);
    // Pointing where there is no wall is an error and draws nothing.
    s.cmdline("opening").unwrap();
    // The session reports the error on the command line and the command goes on.
    s.cmdline("30,30").ok();
    s.cmdline("").ok();
    assert_eq!(count_on(&s, "A-DOOR"), 1);
}

#[test]
fn a_slab_and_a_beam_are_drawn_by_clicking() {
    let mut s = metres();
    s.cmdline("slab").unwrap();
    for pt in ["0,0", "6,0", "6,4", "0,4"] {
        s.cmdline(pt).unwrap();
    }
    s.cmdline("").unwrap();
    assert_eq!(count_on(&s, "A-FLOR"), 1);
    s.cmdline("beam").unwrap();
    s.cmdline("0,0").unwrap();
    s.cmdline("6,0").unwrap();
    s.cmdline("").unwrap();
    assert_eq!(count_on(&s, "S-BEAM"), 1);
    // Enter with too few points ends the command and draws nothing.
    s.cmdline("wall").unwrap();
    s.cmdline("0,0").unwrap();
    s.cmdline("").unwrap();
    assert!(s.running.is_none());
    assert_eq!(count_on(&s, "A-WALL"), 0);
}
