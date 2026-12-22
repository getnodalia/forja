//! VPMAX and VPMIN: a layout viewport shown over the whole drawing area, edited there, and put
//! back with the view it had.

use forja_doc::{EntityKind, Handle, Space, Viewport};
use forja_engine::{Input, Session, View};
use forja_geom::Vec2;
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A drawing with a line in model space and a layout "L" with `n` viewports, its tab current.
fn sheet(n: usize) -> (Session, Vec<Handle>) {
    let mut s = Session::new();
    run(&mut s, "line", json!({"points": [[0, 0], [100, 50]]}));
    run(&mut s, "layout.new", json!({"name": "L", "viewport": false}));
    run(&mut s, "layout.set", json!({"name": "L"}));
    for i in 0..n {
        let x = 1.0 + 4.0 * i as f64;
        run(&mut s, "mview", json!({"p1": [x, 1.0], "p2": [x + 3.0, 3.0]}));
    }
    let hs = viewports(&s).into_iter().map(|(h, _)| h).collect();
    (s, hs)
}

fn viewports(s: &Session) -> Vec<(Handle, Viewport)> {
    let store = s.doc().unwrap().space(&Space::Paper("L".into())).unwrap();
    store
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Viewport(v) if v.id != 1 => Some((e.handle, v.clone())),
            _ => None,
        })
        .collect()
}

fn state(s: &mut Session) -> i64 {
    run(s, "getvar", json!({"name": "VPMAXIMIZEDSTATE"}))["value"].as_i64().unwrap()
}

#[test]
fn a_maximized_viewport_fills_the_screen_and_keeps_its_own_view() {
    let (mut s, hs) = sheet(1);
    let before = viewports(&s);
    let vp = before[0].1.clone();
    let sheet_view = s.state().unwrap().paper_view();
    let doc = s.state().unwrap().doc.clone();
    assert_eq!(state(&mut s), 0);
    let r = run(&mut s, "vpmax", json!({}));
    assert_eq!(r["viewport"], hs[0].hex());
    assert_eq!(state(&mut s), 1);
    // Model space is edited, and the screen shows at least what the viewport showed.
    assert_eq!(s.space(), Space::Model);
    let v = s.state().unwrap().view();
    assert!((v.center - vp.view_center).len() < 1e-9);
    assert!(v.height >= vp.view_height - 1e-9);
    // Panning and zooming move the screen, not the viewport on the sheet.
    assert!(s.state_mut().unwrap().set_view(View { center: Vec2::new(20.0, 10.0), height: 7.0, twist: 0.0 }));
    let v = s.state().unwrap().view();
    assert!((v.center - Vec2::new(20.0, 10.0)).len() < 1e-9 && (v.height - 7.0).abs() < 1e-9, "{v:?}");
    assert_eq!(viewports(&s), before);
    assert!(std::sync::Arc::ptr_eq(&doc, &s.state().unwrap().doc), "looking around changed the drawing");
    // Objects drawn meanwhile are in model space and stay.
    s.cmdline("circle 20,10 1").unwrap();
    run(&mut s, "vpmin", json!({}));
    assert_eq!(state(&mut s), 0);
    assert_eq!(s.space(), Space::Paper("L".into()));
    assert_eq!(s.state().unwrap().paper_view(), sheet_view);
    assert_eq!(viewports(&s), before);
    assert_eq!(s.doc().unwrap().model.len(), 2);
}

#[test]
fn zoom_works_on_the_screen_even_in_a_locked_viewport() {
    let (mut s, hs) = sheet(1);
    s.viewport_px = (1000.0, 500.0);
    run(&mut s, "mview", json!({"option": "lock", "handles": [hs[0].hex()], "locked": true}));
    let before = viewports(&s);
    run(&mut s, "vpmax", json!({}));
    run(&mut s, "zoom", json!({"mode": "window", "p1": [0, 0], "p2": [40, 10]}));
    let v = s.state().unwrap().view();
    assert!((v.center - Vec2::new(20.0, 5.0)).len() < 1e-9, "{v:?}");
    assert!((v.height - 20.0).abs() < 1e-6, "40 wide on a screen twice as wide as high: {v:?}");
    assert_eq!(viewports(&s), before);
}

#[test]
fn the_viewports_frozen_layers_stay_hidden() {
    let (mut s, hs) = sheet(1);
    run(&mut s, "layer.new", json!({"name": "Notes"}));
    run(&mut s, "viewport.set", json!({"handle": hs[0].hex(), "freeze": ["Notes"]}));
    run(&mut s, "vpmax", json!({}));
    assert_eq!(s.state().unwrap().viewport_frozen(), ["Notes".to_string()]);
}

#[test]
fn back_to_model_space_in_the_viewport_when_it_was_active() {
    let (mut s, hs) = sheet(2);
    run(&mut s, "mspace", json!({"handle": hs[1].hex()}));
    let r = run(&mut s, "vpmax", json!({}));
    assert_eq!(r["viewport"], hs[1].hex(), "the active viewport is the one maximized");
    run(&mut s, "vpmin", json!({}));
    assert_eq!(s.state().unwrap().active_viewport().map(|(h, _)| h), Some(hs[1]));
    assert_eq!(s.space(), Space::Model);
}

#[test]
fn the_state_ends_with_the_viewport() {
    let (mut s, hs) = sheet(1);
    // Another tab.
    run(&mut s, "vpmax", json!({}));
    run(&mut s, "layout.set", json!({"name": "Model"}));
    assert_eq!(state(&mut s), 0);
    run(&mut s, "layout.set", json!({"name": "L"}));
    assert_eq!(state(&mut s), 0);
    // Back into the viewport the usual way: it is not maximized again.
    run(&mut s, "mspace", json!({}));
    assert_eq!(state(&mut s), 0);
    // Paper space.
    run(&mut s, "vpmax", json!({}));
    run(&mut s, "pspace", json!({}));
    assert_eq!(state(&mut s), 0);
    // The viewport is gone.
    run(&mut s, "vpmax", json!({}));
    run(&mut s, "erase", json!({"handle": hs[0].hex()}));
    assert_eq!(state(&mut s), 0);
    assert_eq!(s.space(), Space::Paper("L".into()));
}

#[test]
fn several_viewports_ask_which_one() {
    let (mut s, hs) = sheet(2);
    let e = s.execute("vpmax", &json!({})).unwrap_err().to_string();
    assert!(e.contains("handle"), "{e}");
    run(&mut s, "vpmax", json!({"handle": hs[0].hex()}));
    run(&mut s, "vpmin", json!({}));
    // Typed: pick inside the second one; a miss asks again.
    s.start("vpmax").unwrap();
    s.input(Input::Point(Vec2::new(-50.0, -50.0))).unwrap();
    assert!(s.running.is_some());
    s.input(Input::Point(Vec2::new(6.0, 2.0))).unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.state().unwrap().active_viewport().map(|(h, _)| h), Some(hs[1]));
    assert_eq!(state(&mut s), 1);
    s.cmdline("vpmin").unwrap();
    assert_eq!(state(&mut s), 0);
}

#[test]
fn a_typed_vpmax_takes_the_only_viewport() {
    let (mut s, hs) = sheet(1);
    s.cmdline("vpmax").unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.state().unwrap().active_viewport().map(|(h, _)| h), Some(hs[0]));
}

#[test]
fn misuse_is_refused() {
    let (mut s, _) = sheet(0);
    assert!(s.execute("vpmax", &json!({})).is_err(), "no viewport to maximize");
    assert!(s.execute("vpmin", &json!({})).is_err(), "nothing is maximized");
    assert!(s.execute("vpmax", &json!({"handle": "FFFF"})).is_err());
    run(&mut s, "layout.set", json!({"name": "Model"}));
    let e = s.execute("vpmax", &json!({})).unwrap_err().to_string();
    assert!(e.contains("Model Tab"), "{e}");
    let (mut s, _) = sheet(1);
    run(&mut s, "vpmax", json!({}));
    let e = s.execute("vpmax", &json!({})).unwrap_err().to_string();
    assert!(e.contains("already"), "{e}");
}

#[test]
fn a_twist_turns_the_maximized_view_only() {
    let (mut s, _) = sheet(1);
    let before = viewports(&s);
    run(&mut s, "vpmax", json!({}));
    run(&mut s, "view.set", json!({"center": [1, 2], "height": 9, "twist": 30}));
    let v = s.state().unwrap().view();
    assert!(v.twist.abs() > 0.1 && (v.height - 9.0).abs() < 1e-9, "{v:?}");
    assert_eq!(viewports(&s), before);
}
