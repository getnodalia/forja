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
    assert_eq!(count_on(&s, "A-DOOR"), 3, "the footprint, the leaf and its swing");
    let after = f(&s.execute("qto", &json!({})).unwrap()["rows"][0], "volume");
    assert!(close(before - after, 0.9 * 2.1 * 0.25, 1e-9), "{before} {after}");
    // A window further along, then a void: three layers' worth of footprints.
    s.execute("opening", &json!({ "wall": w["handle"], "type": "window", "offset": 3.0, "width": 1.2, "height": 1.2, "sill": 0.9 })).unwrap();
    assert_eq!(count_on(&s, "A-GLAZ"), 2, "the footprint and the glass");
    // Overlapping the door is refused and changes nothing.
    let bad = s.execute("opening", &json!({ "wall": w["handle"], "type": "door", "offset": 1.5, "width": 0.9, "height": 2.1 }));
    assert!(bad.is_err());
    assert_eq!(count_on(&s, "A-DOOR"), 3, "the footprint, the leaf and its swing");
}

#[test]
fn a_ring_of_walls_is_one_wall_with_its_doors() {
    let mut s = metres();
    let pl = s.execute("pline", &json!({ "vertices": [[0, 0], [9, 0], [9, 7], [0, 7]], "closed": true })).unwrap();
    let w = s.execute("wall", &json!({ "handle": pl["handle"], "thickness": 0.3, "height": 2.7 })).unwrap();
    assert!(close(f(&w, "length"), 32.0, 1e-9) && close(f(&w, "volume"), 32.0 * 0.3 * 2.7, 1e-9), "{w}");
    // On the last side, which leads back to the start.
    let o = s.execute("opening", &json!({ "wall": w["handle"], "at": [0, 3.5], "layer": "DOORS", "hinge": "end", "swing": "right" })).unwrap();
    assert_eq!(o["symbol"].as_array().unwrap().len(), 2);
    assert_eq!((count_on(&s, "DOORS"), count_on(&s, "A-DOOR")), (3, 0));
    assert!(s.execute("opening", &json!({ "wall": w["handle"], "at": [5, 0], "swing": "up" })).unwrap_err().to_string().contains("left or right"));
    let plain = s.execute("opening", &json!({ "wall": w["handle"], "at": [5, 0], "symbol": false })).unwrap();
    assert_eq!(plain["symbol"], json!([]));
    // IFC has a profile for it: the outside with the room as a hole.
    let out = s.execute("ifcout", &json!({})).unwrap();
    let text = String::from_utf8(super::super::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    assert!(text.contains("IFCARBITRARYPROFILEDEFWITHVOIDS"));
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
fn an_ifc_import_brings_the_openings_back_with_their_wall() {
    let mut a = metres();
    let w = a.execute("wall", &json!({ "path": [[0, 0], [5, 0]], "thickness": 0.2, "height": 3.0 })).unwrap();
    a.execute("opening", &json!({ "wall": w["handle"], "type": "window", "offset": 1.0, "width": 1.0, "height": 1.0, "sill": 1.0 })).unwrap();
    let qa = a.execute("qto", &json!({})).unwrap();
    let out = a.execute("ifcout", &json!({})).unwrap();
    let mut b = metres();
    let r = b.execute("ifcin", &json!({ "data": out["data"] })).unwrap();
    assert_eq!(r["elements"], 1);
    let warnings = r["warnings"].to_string().to_lowercase();
    assert!(!warnings.contains("opening"), "an opening that was read is not reported as lost: {warnings}");
    // The window is cut out of the wall again: same net volume as the wall that was exported.
    let qb = b.execute("qto", &json!({})).unwrap();
    assert!(close(f(&qa["totals"], "volume"), f(&qb["totals"], "volume"), 1e-9), "{qa} {qb}");
    assert!(close(f(&qb["totals"], "volume"), 5.0 * 0.2 * 3.0 - 1.0 * 0.2 * 1.0, 1e-9));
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
    assert_eq!(count_on(&s, "A-DOOR"), 3, "the footprint, the leaf and its swing");
    // Pointing where there is no wall is an error and draws nothing.
    s.cmdline("opening").unwrap();
    // The session reports the error on the command line and the command goes on.
    s.cmdline("30,30").ok();
    s.cmdline("").ok();
    assert_eq!(count_on(&s, "A-DOOR"), 3, "the footprint, the leaf and its swing");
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

// ---------- mesh parts (what other programs write for anything that is not an extrusion) ----------

fn cube(class: &str, name: &str) -> forja_bim::Mesh {
    let vertices: Vec<[f64; 3]> =
        [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]].iter().map(|v| v.map(f64::from)).collect();
    let triangles =
        vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
    forja_bim::Mesh { class: class.into(), name: name.into(), level: "L1".into(), material: "Stone".into(), vertices, triangles }
}

fn ifc_with(meshes: &[forja_bim::Mesh]) -> String {
    let text = forja_bim::ifc::write_all(&[], meshes, &forja_bim::ifc::WriteOptions::default()).unwrap();
    forja_engine_base64(text.as_bytes())
}

fn forja_engine_base64(bytes: &[u8]) -> String {
    super::super::file::base64_encode(bytes)
}

fn polyfaces(s: &Session) -> Vec<forja_doc::Entity> {
    s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::PolyfaceMesh(_))).map(|e| (**e).clone()).collect()
}

#[test]
fn an_ifc_mesh_part_is_drawn_as_a_polyface_mesh_that_keeps_its_identity() {
    let mut s = metres();
    let r = s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCWALL", "Block")]) })).unwrap();
    assert_eq!(r["meshes"], 1, "{r}");
    let drawn = polyfaces(&s);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].common.layer, "IFC-WALL");
    assert!(drawn[0].common.xdata.iter().any(|t| t.code == 1001 && t.value == "FORJA_IFC"));
    let EntityKind::PolyfaceMesh(m) = &drawn[0].kind else { panic!("not a polyface") };
    assert_eq!(m.faces.len(), 12);
    assert_eq!(m.vertices.len(), 8);
}

#[test]
fn a_mesh_part_is_written_back_to_ifc_with_its_class_name_level_and_material() {
    let mut a = metres();
    a.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCSLAB", "Floor 1")]) })).unwrap();
    let out = a.execute("ifcout", &json!({})).unwrap();
    assert_eq!(out["meshes"], 1, "{out}");
    let text = String::from_utf8(super::super::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    let back = forja_bim::ifc::read(&text, 1.0).unwrap();
    assert_eq!(back.meshes.len(), 1);
    let m = &back.meshes[0];
    assert_eq!((m.class.as_str(), m.name.as_str(), m.level.as_str(), m.material.as_str()), ("IFCSLAB", "Floor 1", "L1", "Stone"));
    let measure = m.measure(1.0);
    assert!(measure.closed && close(measure.volume.unwrap(), 1.0, 1e-9), "{measure:?}");
}

#[test]
fn the_takeoff_measures_meshes_and_never_invents_the_volume_of_an_open_one() {
    let mut open = cube("IFCWALL", "Open");
    open.triangles.truncate(10);
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCSLAB", "Closed"), open]) })).unwrap();
    let q = s.execute("qto", &json!({})).unwrap();
    let meshes = q["meshes"].as_array().unwrap();
    assert_eq!(meshes.len(), 2, "{q}");
    let closed = meshes.iter().find(|m| m["name"] == "Closed").unwrap();
    assert!(close(f(closed, "area"), 6.0, 1e-9) && close(f(closed, "volume"), 1.0, 1e-9));
    assert_eq!(closed["closed"], true);
    let open = meshes.iter().find(|m| m["name"] == "Open").unwrap();
    assert_eq!(open["closed"], false);
    assert!(open["volume"].is_null(), "{open}");
    assert!(close(f(&q["totals"], "meshVolume"), 1.0, 1e-9), "{q}");
}

#[test]
fn a_mesh_follows_the_drawing_not_a_stored_copy() {
    // Moving the drawn polyface moves what is exported: the geometry is the truth.
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCWALL", "Block")]) })).unwrap();
    let h = polyfaces(&s)[0].handle;
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| {
            if let EntityKind::PolyfaceMesh(m) = &mut e.kind {
                m.vertices.iter_mut().for_each(|v| v.x += 10.0);
            }
        })
        .unwrap();
    let out = s.execute("ifcout", &json!({})).unwrap();
    let text = String::from_utf8(super::super::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    let back = forja_bim::ifc::read(&text, 1.0).unwrap();
    let xs: Vec<f64> = back.meshes[0].vertices.iter().map(|v| v[0]).collect();
    assert!(close(xs.iter().cloned().fold(f64::INFINITY, f64::min), 10.0, 1e-9), "{xs:?}");
}

#[test]
fn mesh_parts_survive_dxf_with_their_identity() {
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCBEAM", "Rafter")]) })).unwrap();
    let bytes = forja_io::write(s.doc().unwrap(), "p.dxf").unwrap();
    let mut t = metres();
    *t.doc_mut().unwrap() = forja_io::read(&bytes, "p.dxf").unwrap();
    let out = t.execute("ifcout", &json!({})).unwrap();
    assert_eq!(out["meshes"], 1, "{out}");
    let q = t.execute("qto", &json!({})).unwrap();
    assert_eq!(q["meshes"][0]["name"], "Rafter");
    assert!(close(f(&q["meshes"][0], "volume"), 1.0, 1e-9));
}

#[test]
fn a_mesh_too_big_for_one_polyface_is_split_and_put_back_together() {
    // 12 000 disjoint triangles = 36 000 vertices, more than a polyface record can number.
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for i in 0..12_000u32 {
        let x = f64::from(i);
        vertices.extend([[x, 0.0, 0.0], [x + 0.5, 0.0, 0.0], [x, 0.5, 0.0]]);
        triangles.push([3 * i, 3 * i + 1, 3 * i + 2]);
    }
    let big = forja_bim::Mesh { class: "IFCPLATE".into(), name: "Big".into(), level: String::new(), material: String::new(), vertices, triangles };
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[big]) })).unwrap();
    assert!(polyfaces(&s).len() > 1);
    let out = s.execute("ifcout", &json!({})).unwrap();
    assert_eq!(out["meshes"], 1, "the parts are one element again: {out}");
    let text = String::from_utf8(super::super::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(forja_bim::ifc::read(&text, 1.0).unwrap().meshes[0].triangles.len(), 12_000);
}

#[test]
fn a_split_closed_mesh_is_still_closed_after_it_is_put_back_together() {
    // A closed shell cut into parts must weld along the cuts or its volume would be lost.
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCWALL", "Block")]) })).unwrap();
    let q = s.execute("qto", &json!({})).unwrap();
    assert_eq!(q["meshes"][0]["closed"], true);
}

#[test]
fn damaged_mesh_data_is_ignored_not_trusted() {
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCWALL", "Block")]) })).unwrap();
    let h = polyfaces(&s)[0].handle;
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| {
            if let EntityKind::PolyfaceMesh(m) = &mut e.kind {
                m.faces.push([99, 100, 101, 0]);
                m.faces.push([-1, -2, -3, 0]);
                m.faces.push([0, 0, 0, 0]);
            }
            for t in &mut e.common.xdata {
                if t.code == 1000 {
                    t.value = "{broken".into();
                }
            }
        })
        .unwrap();
    // The identity is damaged, so the polyface is no longer a building part and nothing is exported.
    assert!(s.execute("ifcout", &json!({})).is_err());
}

// ---------- BC3 price databases and budgets ----------

const BC3_BANK: &str = "~V||FIEBDC-3/2020|Test|Base\\EUR|ANSI||1||||\r\n\
~K|-2\\-2\\-2\\-3\\-2\\-2\\-2\\-2\\EUR\\|0\\0\\0\\0\\21|-3\\-2\\\\-3\\-3\\\\-2\\-2\\-2\\-2\\-2\\-2\\-2\\-2\\EUR\\||\r\n\
~C|M2TAB|m2|Tabique de ladrillo|0\\||EU|\r\n\
~D|M2TAB|MO1\\1\\0.5\\MAT1\\1\\2\\%AUX\\1\\0.02\\|\r\n\
~C|MO1|h|Oficial 1a|20\\||1|\r\n\
~C|MAT1|u|Ladrillo|0.5\\||3|\r\n\
~C|%AUX|%|Medios auxiliares|1\\||0|\r\n\
~C|M3HOR|m3|Hormigon HA-25|95.5\\||3|\r\n";

fn bank() -> String {
    forja_engine_base64(BC3_BANK.as_bytes())
}

#[test]
fn a_bc3_bank_gives_prices_from_its_decompositions_and_only_the_assigned_ones_become_rules() {
    let mut s = metres();
    let r = s.execute("bc3in", &json!({ "data": bank(), "assign": [{ "code": "M2TAB", "kind": "wall", "material": "Brick" }] })).unwrap();
    assert_eq!(r["info"]["type"], 1);
    let items = r["items"].as_array().unwrap();
    let tab = items.iter().find(|i| i["code"] == "M2TAB").unwrap();
    assert!(close(f(tab, "price"), 11.22, 1e-9), "{tab}");
    assert_eq!(tab["measure"], "area");
    // Hours are not something a building element is measured in: listed, not offered as a rule.
    assert!(items.iter().any(|i| i["code"] == "MO1" && i["measure"].is_null()), "{items:?}");
    let rules = r["prices"].as_array().unwrap();
    assert_eq!(rules.len(), 1, "only what was assigned: {r}");
    assert_eq!(
        rules[0],
        json!({ "code": "M2TAB", "description": "Tabique de ladrillo", "kind": "wall", "material": "Brick", "measure": "area", "price": 11.22 })
    );
}

#[test]
fn the_rules_from_a_bc3_bank_price_a_budget() {
    let mut s = metres();
    l_shaped_wall(&mut s);
    let r = s.execute("bc3in", &json!({ "data": bank(), "assign": [{ "code": "M2TAB", "kind": "wall" }] })).unwrap();
    let b = s.execute("budget", &json!({ "prices": r["prices"] })).unwrap();
    let line = &b["lines"][0];
    assert_eq!(line["code"], "M2TAB");
    assert!(close(f(line, "amount"), f(line, "quantity") * 11.22, 1e-6), "{b}");
}

#[test]
fn an_assignment_to_a_code_the_bank_does_not_have_is_an_error() {
    let mut s = metres();
    assert!(s.execute("bc3in", &json!({ "data": bank(), "assign": [{ "code": "NOPE", "kind": "wall" }] })).is_err());
    assert!(
        s.execute("bc3in", &json!({ "data": bank(), "assign": [{ "code": "MO1", "kind": "wall" }] })).is_err(),
        "a price in hours is not a measure"
    );
    assert!(s.execute("bc3in", &json!({ "data": bank(), "assign": [{ "code": "M2TAB", "kind": "roof" }] })).is_err());
    assert!(s.execute("bc3in", &json!({ "data": forja_engine_base64(b"not a bc3") })).is_err());
}

#[test]
fn a_budget_is_written_as_bc3_that_reads_back_to_the_same_total() {
    let mut s = metres();
    l_shaped_wall(&mut s);
    s.execute("slab", &json!({ "boundary": [[0, 0], [5, 0], [5, 4], [0, 4]], "thickness": 0.3, "material": "Concrete" })).unwrap();
    let prices = json!([
        { "code": "WALL", "description": "Muro de ladrillo", "kind": "wall", "measure": "area", "price": 41.2 },
        { "code": "SLAB", "description": "Forjado", "kind": "slab", "measure": "volume", "price": 310.0 }
    ]);
    let b = s.execute("budget", &json!({ "prices": prices, "overhead": 13, "profit": 6, "tax": 21 })).unwrap();
    let out = s.execute("bc3out", &json!({ "prices": prices, "overhead": 13, "profit": 6, "tax": 21, "title": "Casa" })).unwrap();
    assert_eq!(out["items"], 2, "{out}");
    let bytes = super::super::file::base64_decode(out["data"].as_str().unwrap()).unwrap();
    let back = forja_bim::bc3::Bc3::read(&bytes).unwrap();
    let sum = back.summary(0).unwrap();
    assert!(close(sum.total, f(&b, "total"), 1e-4), "{sum:?} vs {b}");
    assert!(close(sum.pem, f(&b, "subtotal"), 1e-4));
}

#[test]
fn bc3out_has_nothing_to_write_without_priced_elements() {
    let mut s = metres();
    s.execute("column", &json!({ "at": [1.0, 1.0], "width": 0.3, "depth": 0.3, "height": 3.0 })).unwrap();
    let prices = json!([{ "code": "WALL", "kind": "wall", "measure": "area", "price": 41.2 }]);
    assert!(s.execute("bc3out", &json!({ "prices": prices })).is_err());
}

fn visible_edges(p: &forja_doc::PolyfaceMesh) -> usize {
    p.faces3d().iter().map(|f| f.visible_edges().len()).sum()
}

#[test]
fn the_diagonals_a_mesh_was_triangulated_along_are_not_drawn_but_real_edges_are() {
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[cube("IFCWALL", "Block")]) })).unwrap();
    let EntityKind::PolyfaceMesh(m) = &polyfaces(&s)[0].kind else { panic!("not a polyface") };
    // 12 triangles have 36 sides; the six flat faces hide their six diagonals, each seen twice.
    assert_eq!(m.faces.len(), 12);
    assert_eq!(visible_edges(m), 24, "a cube shows its 12 edges, each from both sides");
    // Two triangles folded along their shared edge: that edge is a crease and stays visible.
    let fold = forja_bim::Mesh {
        class: "IFCSLAB".into(),
        name: "Fold".into(),
        level: String::new(),
        material: String::new(),
        vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 1.0]],
        triangles: vec![[0, 1, 2], [1, 0, 3]],
    };
    let mut s = metres();
    s.execute("ifcin", &json!({ "data": ifc_with(&[fold]) })).unwrap();
    let EntityKind::PolyfaceMesh(m) = &polyfaces(&s)[0].kind else { panic!("not a polyface") };
    assert_eq!(visible_edges(m), 6, "a crease between two planes is an edge");
    // Hiding an edge does not change what the part measures or what comes back out.
    let r = s.execute("qto", &json!({})).unwrap();
    assert_eq!(r["meshes"][0]["triangles"], 2);
}
