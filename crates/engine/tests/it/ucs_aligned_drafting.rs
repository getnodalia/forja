//! The drafting aids read the current UCS: the snap grid, ortho, polar tracking and the isometric
//! lattice follow its axes, with SNAPBASE and SNAPANG measured in it. World UCS is unchanged.

use forja_engine::Session;
use forja_engine::geom::Vec2;
use forja_engine::snap::tracking::CursorQuery;
use serde_json::json;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn setvar(s: &mut Session, name: &str, value: serde_json::Value) {
    s.execute("setvar", &json!({ "name": name, "value": value })).unwrap();
}

/// A drawing with no object snaps and a UCS at `origin`, turned `angle` degrees.
fn session(origin: (f64, f64), angle: f64) -> Session {
    let mut s = Session::new();
    setvar(&mut s, "OSMODE", json!(0));
    s.execute("ucs", &json!({"option": "origin", "at": [origin.0, origin.1]})).unwrap();
    s.execute("ucs", &json!({"option": "z", "angle": angle})).unwrap();
    s
}

fn hover(s: &mut Session, cursor: Vec2, base: Option<Vec2>) -> Vec2 {
    let q = CursorQuery { base, deferred: false, corner: false, aperture: 0.05, tol: 0.1, now: 100.0, shift: false };
    s.snap_cursor(cursor, &q).point
}

#[test]
fn grid_snap_lands_on_the_ucs_grid() {
    let mut s = session((10.0, 5.0), 30.0);
    s.execute("snap", &json!({"on": true})).unwrap();
    let ucs = s.ucs();
    let at = hover(&mut s, ucs.to_world(v(3.2, 4.9)), None);
    assert!(ucs.from_world(at).near(v(3.0, 5.0), 1e-9), "snapped to {:?}", ucs.from_world(at));
}

#[test]
fn snapbase_and_snapang_are_read_in_the_ucs() {
    let mut s = session((10.0, 5.0), 30.0);
    s.execute("snap", &json!({"on": true})).unwrap();
    setvar(&mut s, "SNAPBASE", json!([0.5, 0.0]));
    setvar(&mut s, "SNAPANG", json!(15));
    let ucs = s.ucs();
    let (u, w) = (Vec2::from_angle(15f64.to_radians()), Vec2::from_angle(15f64.to_radians()).perp());
    let want = v(0.5, 0.0) + u * 2.0 + w * 1.0;
    let at = hover(&mut s, ucs.to_world(want + v(0.1, -0.12)), None);
    assert!(ucs.from_world(at).near(want, 1e-9), "{:?} vs {want:?}", ucs.from_world(at));
}

#[test]
fn ortho_runs_along_the_ucs_axes() {
    let mut s = session((0.0, 0.0), 30.0);
    s.execute("ortho", &json!({"on": true})).unwrap();
    let ucs = s.ucs();
    let base = v(2.0, 1.0);
    // Nearer the UCS X axis: the cursor lands on it, and on the UCS Y axis for the other case.
    let c = hover(&mut s, base + Vec2::from_angle(32f64.to_radians()) * 6.0, Some(base));
    let d = ucs.from_world(c) - ucs.from_world(base);
    assert!(d.y.abs() < 1e-9 && d.x > 5.0, "{d:?}");
    let c = hover(&mut s, base + Vec2::from_angle(118f64.to_radians()) * 6.0, Some(base));
    let d = ucs.from_world(c) - ucs.from_world(base);
    assert!(d.x.abs() < 1e-9 && d.y > 5.0, "{d:?}");
}

#[test]
fn polar_tracking_measures_from_the_ucs_x_axis() {
    let mut s = session((0.0, 0.0), 45.0);
    s.execute("polar", &json!({"on": true})).unwrap();
    setvar(&mut s, "POLARANG", json!(90));
    // Along the UCS X axis (world 45°), slightly off it.
    let along = Vec2::from_angle(45f64.to_radians());
    let raw = along * 10.0 + along.perp() * 0.05;
    let q = CursorQuery { base: Some(Vec2::ZERO), deferred: false, corner: false, aperture: 0.05, tol: 0.1, now: 100.0, shift: false };
    let r = s.snap_cursor(raw, &q);
    assert!(r.track.is_some(), "the UCS X axis is a polar path");
    assert!(r.point.near(along * 10.0, 1e-6), "{:?}", r.point);
}

#[test]
fn the_world_ucs_keeps_world_aligned_aids() {
    let mut s = Session::new();
    setvar(&mut s, "OSMODE", json!(0));
    s.execute("snap", &json!({"on": true})).unwrap();
    assert_eq!(hover(&mut s, v(3.2, 4.9), None), v(3.0, 5.0));
    s.execute("ortho", &json!({"on": true})).unwrap();
    assert_eq!(hover(&mut s, v(6.0, 1.0), Some(v(0.0, 0.0))), v(6.0, 0.0));
}

#[test]
fn isometric_lattice_turns_with_the_ucs() {
    let mut s = session((0.0, 0.0), 20.0);
    s.execute("snap", &json!({"on": true})).unwrap();
    setvar(&mut s, "SNAPSTYL", json!(1));
    let ucs = s.ucs();
    // The lattice point at the UCS origin is a point of the lattice for any turn.
    let at = hover(&mut s, ucs.to_world(v(0.02, -0.01)), None);
    assert!(ucs.from_world(at).near(Vec2::ZERO, 1e-9), "{:?}", ucs.from_world(at));
    let d = s.drafting_settings().snapunit.y;
    let one = ucs.to_world(v(d * 3f64.sqrt() / 2.0, d / 2.0));
    let at = hover(&mut s, one + v(0.01, 0.01), None);
    assert!(at.near(one, 1e-9), "{at:?} vs {one:?}");
}
