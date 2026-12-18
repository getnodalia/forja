//! PLAN: the view turned so a coordinate system's X axis runs across the screen.

use forja_engine::Session;
use forja_engine::geom::Vec2;
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new();
    s.viewport_px = (1200.0, 800.0);
    s.execute("line", &json!({ "points": [[0, 0], [100, 50]] })).unwrap();
    s.execute("view.set", &json!({ "center": [10, 10], "height": 20 })).unwrap();
    s
}

fn twist_deg(s: &Session) -> f64 {
    s.state().unwrap().view().twist.to_degrees()
}

/// Where the UCS X axis points on screen once the view is turned by its twist.
fn x_axis_on_screen_deg(s: &Session) -> f64 {
    let a = Vec2::from_angle(s.ucs().angle).rotate(s.state().unwrap().view().twist);
    let d = a.angle().to_degrees().rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

#[test]
fn the_current_ucs_ends_up_horizontal() {
    let mut s = session();
    s.execute("ucs", &json!({"option": "z", "angle": 30})).unwrap();
    let r = s.execute("plan", &json!({})).unwrap();
    assert!((twist_deg(&s) - 330.0).abs() < 1e-9, "twist {}", twist_deg(&s));
    assert!(x_axis_on_screen_deg(&s).abs() < 1e-9);
    assert_eq!(r["option"], "current");
    // Only the twist moved; centre and height stay.
    let v = s.state().unwrap().view();
    assert_eq!((v.center, v.height), (Vec2::new(10.0, 10.0), 20.0));
}

#[test]
fn world_turns_the_view_back() {
    let mut s = session();
    s.execute("ucs", &json!({"option": "z", "angle": 30})).unwrap();
    s.execute("plan", &json!({})).unwrap();
    s.execute("plan", &json!({"option": "world"})).unwrap();
    assert!(twist_deg(&s).abs() < 1e-9);
    // The current UCS is untouched by PLAN.
    assert!((s.ucs().angle.to_degrees() - 30.0).abs() < 1e-9);
}

#[test]
fn a_saved_ucs_by_name_without_making_it_current() {
    let mut s = session();
    s.execute("ucs", &json!({"option": "z", "angle": 60})).unwrap();
    s.execute("ucs", &json!({"option": "save", "name": "Roof"})).unwrap();
    s.execute("ucs", &json!({"option": "world"})).unwrap();
    s.execute("plan", &json!({"option": "ucs", "name": "roof"})).unwrap();
    assert!((twist_deg(&s) - 300.0).abs() < 1e-9, "{}", twist_deg(&s));
    assert!(s.ucs().is_world());
    assert!(s.execute("plan", &json!({"option": "ucs", "name": "nope"})).is_err());
    assert!(s.execute("plan", &json!({"option": "ucs"})).is_err());
    assert!(s.execute("plan", &json!({"option": "sideways"})).is_err());
}

#[test]
fn the_command_line_takes_the_current_ucs_on_enter() {
    let mut s = session();
    s.execute("ucs", &json!({"option": "z", "angle": 90})).unwrap();
    s.cmdline("plan").unwrap();
    assert!(s.current_prompt().unwrap().message.starts_with("Enter an option"), "{:?}", s.current_prompt().map(|p| p.message));
    s.cmdline("").unwrap();
    assert!(s.current_prompt().is_none());
    assert!((twist_deg(&s) - 270.0).abs() < 1e-9);
    s.cmdline("plan").unwrap();
    s.cmdline("w").unwrap();
    assert!(twist_deg(&s).abs() < 1e-9);
}

#[test]
fn a_layout_without_an_active_viewport_has_no_plan_view() {
    let mut s = session();
    let layout = s.doc().unwrap().layouts.first().map(|l| l.name.clone()).unwrap();
    s.execute("layout.set", &json!({ "name": layout })).unwrap();
    assert!(s.execute("plan", &json!({})).is_err());
}
