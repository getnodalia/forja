//! UCS: typed points are read in the current user coordinate system, stored geometry stays world.

use forja_engine::Session;
use forja_engine::doc::EntityKind;
use forja_engine::geom::Vec2;
use serde_json::json;

fn ucs(s: &mut Session, params: serde_json::Value) -> serde_json::Value {
    s.execute("ucs", &params).unwrap_or_else(|e| panic!("ucs {params}: {e}"))
}

/// Draws a LINE at the command line with the typed points and returns its world ends.
fn typed_line(s: &mut Session, a: &str, b: &str) -> (Vec2, Vec2) {
    for t in ["line", a, b, ""] {
        s.cmdline(t).unwrap();
    }
    match &s.doc().unwrap().model.last().unwrap().kind {
        EntityKind::Line(l) => (l.a.xy(), l.b.xy()),
        k => panic!("expected a line, got {k:?}"),
    }
}

fn near(a: Vec2, b: Vec2) -> bool {
    a.near(b, 1e-9)
}

#[test]
fn a_moved_origin_shifts_typed_points() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "origin", "at": [10, 20]}));
    let (a, b) = typed_line(&mut s, "0,0", "5,0");
    assert!(near(a, Vec2::new(10.0, 20.0)) && near(b, Vec2::new(15.0, 20.0)), "{a:?} {b:?}");
}

#[test]
fn a_rotated_ucs_turns_typed_points_and_polar_angles() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "z", "angle": 90}));
    let (a, b) = typed_line(&mut s, "0,0", "@5<0");
    assert!(near(a, Vec2::ZERO) && near(b, Vec2::new(0.0, 5.0)), "UCS X now points along world Y: {b:?}");
    let (_, c) = typed_line(&mut s, "0,0", "*3,0");
    assert!(near(c, Vec2::new(3.0, 0.0)), "the star form is world: {c:?}");
}

#[test]
fn three_points_define_origin_and_direction() {
    let mut s = Session::new();
    let r = ucs(&mut s, json!({"option": "3point", "origin": [1, 1], "x": [2, 2], "y": [0, 2]}));
    assert!((r["angle"].as_f64().unwrap() - 45.0).abs() < 1e-9, "{r}");
    let (_, b) = typed_line(&mut s, "0,0", "2,0");
    assert!(near(b, Vec2::new(1.0 + 2f64.sqrt(), 1.0 + 2f64.sqrt())), "{b:?}");
}

#[test]
fn world_previous_and_the_default_return() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "origin", "at": [5, 5]}));
    ucs(&mut s, json!({"option": "z", "angle": 30}));
    ucs(&mut s, json!({"option": "previous"}));
    assert!((s.ucs().angle).abs() < 1e-12 && near(s.ucs().origin, Vec2::new(5.0, 5.0)), "previous undoes only the rotation");
    let r = ucs(&mut s, json!({}));
    assert_eq!(r["name"], "World", "no option is World, as in AutoCAD");
    assert!(s.ucs().is_world());
}

#[test]
fn saved_systems_are_restored_listed_and_deleted() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "origin", "at": [3, 4]}));
    ucs(&mut s, json!({"option": "z", "angle": 90}));
    ucs(&mut s, json!({"option": "save", "name": "Plate"}));
    ucs(&mut s, json!({"option": "world"}));
    assert_eq!(ucs(&mut s, json!({"option": "list"}))["saved"], json!(["Plate"]));
    let r = ucs(&mut s, json!({"option": "restore", "name": "plate"}));
    assert_eq!(r["name"], "Plate", "names match without regard to case");
    assert!(near(s.ucs().origin, Vec2::new(3.0, 4.0)) && (s.ucs().angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    ucs(&mut s, json!({"option": "delete", "name": "Plate"}));
    assert_eq!(ucs(&mut s, json!({"option": "list"}))["saved"], json!([]));
    assert!(s.execute("ucs", &json!({"option": "restore", "name": "Plate"})).is_err());
}

#[test]
fn object_aligns_the_x_axis_with_a_line() {
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[2, 2], [2, 8]]})).unwrap();
    let h = s.doc().unwrap().model.last().unwrap().handle;
    ucs(&mut s, json!({"option": "object", "handle": h.0}));
    assert!(near(s.ucs().origin, Vec2::new(2.0, 2.0)));
    assert!((s.ucs().angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "origin", "at": [1, 1]}));
    for p in [
        json!({"option": "z"}),
        json!({"option": "z", "angle": "x"}),
        json!({"option": "origin"}),
        json!({"option": "3point", "origin": [0, 0], "x": [0, 0], "y": [0, 1]}),
        json!({"option": "3point", "origin": [0, 0], "x": [1, 0], "y": [0, -1]}),
        json!({"option": "save"}),
        json!({"option": "restore", "name": "nope"}),
        json!({"option": "object", "handle": 999999}),
        json!({"option": "zaxis"}),
        json!({"option": "face"}),
        json!({"option": 7}),
    ] {
        assert!(s.execute("ucs", &p).is_err(), "{p} must be refused");
        assert!(near(s.ucs().origin, Vec2::new(1.0, 1.0)) && s.ucs().angle == 0.0, "{p} changed the UCS");
    }
}

#[test]
fn the_command_line_asks_for_an_origin_then_an_x_direction() {
    let mut s = Session::new();
    for t in ["ucs", "10,10", "10,20", ""] {
        s.cmdline(t).unwrap();
    }
    assert!(near(s.ucs().origin, Vec2::new(10.0, 10.0)));
    assert!((s.ucs().angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12, "X axis points at 10,20: {}", s.ucs().angle);
    for t in ["ucs", "w"] {
        s.cmdline(t).unwrap();
    }
    assert!(s.ucs().is_world());
    s.cmdline("ucs").unwrap();
    s.cmdline("z").unwrap();
    s.cmdline("45").unwrap();
    assert!((s.ucs().angle - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
}

#[test]
fn the_ucs_is_kept_per_drawing_and_survives_a_save() {
    let mut s = Session::new();
    ucs(&mut s, json!({"option": "origin", "at": [7, 8]}));
    ucs(&mut s, json!({"option": "z", "angle": 90}));
    let bytes = forja_io::write(s.doc().unwrap(), "ucs.dxf").unwrap();
    let reopened = forja_io::read(&bytes, "ucs.dxf").unwrap();
    // A second drawing starts in World: the UCS belongs to the drawing, not to the session.
    s.open_drawing(forja_engine::doc::Drawing::new_imperial(), "second", None);
    assert!(s.ucs().is_world(), "another drawing starts in World");
    s.open_drawing(reopened, "ucs.dxf", None);
    let back = s.ucs();
    assert!(near(back.origin, Vec2::new(7.0, 8.0)) && (back.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{back:?}");
}
