//! MVSETUP: the layout prepared from one command (viewports made in rows and columns, scaled,
//! lined up and turned, a title block), and the model space sheet it draws.

use forja_engine::Session;
use forja_engine::doc::{EntityKind, Handle, Space, Viewport};
use forja_engine::geom::Vec2;
use serde_json::{Value, json};

fn run(s: &mut Session, p: Value) -> Value {
    s.execute("mvsetup", &p).unwrap_or_else(|e| panic!("mvsetup {p}: {e}"))
}

/// A drawing with a 100 by 50 rectangle, on its first layout, with no viewports.
fn sheet() -> Session {
    let mut s = Session::new();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [100, 50] })).unwrap();
    let name = s.doc().unwrap().layouts[0].name.clone();
    s.execute("layout.set", &json!({ "name": name })).unwrap();
    let old: Vec<String> = viewports(&s).iter().map(|v| v.0.hex()).collect();
    if !old.is_empty() {
        run(&mut s, json!({ "option": "delete", "handles": old }));
    }
    assert!(viewports(&s).is_empty());
    s
}

fn viewports(s: &Session) -> Vec<(Handle, Viewport)> {
    let d = s.doc().unwrap();
    let Some(st) = d.space(&s.layout_space()) else { return Vec::new() };
    st.iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Viewport(v) if v.id != 1 => Some((e.handle, v.clone())),
            _ => None,
        })
        .collect()
}

fn near(a: Vec2, b: Vec2) -> bool {
    (a - b).len() < 1e-9
}

/// Two 4 by 3 viewports, one unit apart, both at 1:20 with different views.
fn pair() -> (Session, [Handle; 2]) {
    let mut s = sheet();
    run(&mut s, json!({ "option": "create", "p1": [1, 1], "p2": [10, 4], "columns": 2, "gapX": 1 }));
    let v = viewports(&s);
    let hs = [v[0].0, v[1].0];
    for (h, c) in hs.iter().zip([[50, 20], [40, 30]]) {
        s.execute("viewport.set", &json!({ "handle": h.hex(), "scale": "1:20", "center": c })).unwrap();
    }
    (s, hs)
}

fn view(s: &Session, h: Handle) -> Viewport {
    viewports(s).into_iter().find(|v| v.0 == h).unwrap().1
}

#[test]
fn viewports_are_made_in_rows_and_columns() {
    let mut s = sheet();
    let r = run(&mut s, json!({ "option": "create", "p1": [1, 1], "p2": [9, 6], "columns": 3, "rows": 2, "gapX": 0.5, "gapY": 1 }));
    assert_eq!(r["viewports"].as_array().unwrap().len(), 6);
    let v = viewports(&s);
    assert_eq!(v.len(), 6);
    assert!(v.iter().all(|v| (v.1.width - 7.0 / 3.0).abs() < 1e-9 && (v.1.height - 2.0).abs() < 1e-9));
    // The first is at the upper left, and rows go down.
    assert!(near(v[0].1.center.xy(), Vec2::new(1.0 + 7.0 / 6.0, 5.0)));
    assert!(near(v[5].1.center.xy(), Vec2::new(9.0 - 7.0 / 6.0, 2.0)));
    s.undo().unwrap();
    assert!(viewports(&s).is_empty());
    // One viewport without a count.
    run(&mut s, json!({ "option": "create", "p1": [1, 1], "p2": [9, 6] }));
    assert_eq!(viewports(&s).len(), 1);
    for bad in [
        json!({ "option": "create", "p1": [1, 1], "p2": [9, 6], "columns": 0 }),
        json!({ "option": "create", "p1": [1, 1], "p2": [9, 6], "columns": 1e9 }),
        json!({ "option": "create", "p1": [1, 1], "p2": [9, 6], "columns": 2, "gapX": 8 }),
        json!({ "option": "create", "p1": [1, 1], "p2": [9, 6], "gapX": -1 }),
        json!({ "option": "create", "p1": [1, 1], "p2": [1, 6] }),
        json!({ "option": "sideways" }),
        json!({}),
    ] {
        assert!(s.execute("mvsetup", &bad).is_err(), "{bad}");
    }
    assert_eq!(viewports(&s).len(), 1);
}

#[test]
fn viewports_take_a_scale_around_what_they_show() {
    let (mut s, [a, b]) = pair();
    run(&mut s, json!({ "option": "scale", "handles": [a.hex(), b.hex()], "paper": 1, "model": 50 }));
    for (h, c) in [(a, Vec2::new(50.0, 20.0)), (b, Vec2::new(40.0, 30.0))] {
        let v = view(&s, h);
        assert!((v.scale() - 0.02).abs() < 1e-12 && near(v.view_center, c));
    }
    s.execute("viewport.set", &json!({ "handle": a.hex(), "locked": true })).unwrap();
    assert!(s.execute("mvsetup", &json!({ "option": "scale", "handles": [a.hex()], "paper": 1, "model": 10 })).is_err(), "locked");
    assert!(s.execute("mvsetup", &json!({ "option": "scale", "handles": [b.hex()], "paper": 0, "model": 10 })).is_err());
}

#[test]
fn views_line_up_with_a_point_of_another_viewport() {
    let (mut s, [a, b]) = pair();
    // Model point 60,25 is at different heights in both.
    let m = Vec2::new(60.0, 25.0);
    let at = |s: &Session, h: Handle| view(s, h).model_to_paper(m);
    let (base, point) = (at(&s, a), at(&s, b));
    assert!((base.y - point.y).abs() > 0.1);
    run(&mut s, json!({ "option": "align", "mode": "horizontal", "base": [base.x, base.y], "point": [point.x, point.y] }));
    assert!((at(&s, b).y - base.y).abs() < 1e-9 && (at(&s, b).x - point.x).abs() < 1e-9);
    assert!(near(at(&s, a), base), "the other viewport stays");
    let point = at(&s, b);
    run(&mut s, json!({ "option": "align", "mode": "vertical", "base": [base.x, base.y], "point": [point.x, point.y], "viewport": b.hex() }));
    assert!((at(&s, b).x - base.x).abs() < 1e-9);
    // At an angle: 5 units away from the base point, at 30 degrees.
    let point = Vec2::new(8.0, 2.0);
    let seen = view(&s, b).paper_to_model(point);
    run(&mut s, json!({ "option": "align", "mode": "angled", "base": [2, 2], "point": [8, 2], "distance": 5, "angle": 30 }));
    let to = Vec2::new(2.0 + 5.0 * 30f64.to_radians().cos(), 4.5);
    assert!(near(view(&s, b).model_to_paper(seen), to));
    // Outside every viewport there is nothing to pan.
    assert!(s.execute("mvsetup", &json!({ "option": "align", "mode": "vertical", "base": [2, 2], "point": [100, 100] })).is_err());
    s.execute("viewport.set", &json!({ "handle": b.hex(), "locked": true })).unwrap();
    assert!(s.execute("mvsetup", &json!({ "option": "align", "mode": "vertical", "base": [2, 2], "point": [8, 2] })).is_err());
}

#[test]
fn a_view_turns_about_the_point_given() {
    let (mut s, [a, _]) = pair();
    let base = Vec2::new(2.0, 2.0);
    let (seen, twist) = (view(&s, a).paper_to_model(base), view(&s, a).twist);
    run(&mut s, json!({ "option": "rotate", "base": [2, 2], "angle": 40 }));
    let v = view(&s, a);
    assert!((v.twist - twist - 40f64.to_radians()).abs() < 1e-9);
    assert!(near(v.model_to_paper(seen), base));
    assert!((v.scale() - 0.05).abs() < 1e-12);
}

#[test]
fn a_title_block_has_the_size_asked_for_and_its_texts() {
    let mut s = sheet();
    let r = run(&mut s, json!({ "option": "title", "size": "A3", "attribs": { "TITLE": "Bracket", "SCALE": "1:20" } }));
    let d = s.doc().unwrap();
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    let e = d.entity(h).unwrap();
    let EntityKind::Insert(i) = &e.kind else { panic!("a block reference") };
    let value = |tag: &str| i.attribs.iter().find(|a| a.tag == tag).unwrap().text.value.clone();
    assert_eq!((value("TITLE").as_str(), value("SCALE").as_str(), value("SIZE").as_str()), ("Bracket", "1:20", "A3"));
    let b = forja_engine::doc::extent_bounds(d, e);
    // As large as the sheet, in the layout's own units.
    let sheet_mm = |mm: f64| mm / forja_engine::render::sheet(d, &d.layouts[0].name).unwrap().unit_mm;
    assert!((b.width() - sheet_mm(420.0)).abs() < 1e-6 && (b.height() - sheet_mm(297.0)).abs() < 1e-6, "{b:?}");
    // On the sheet's corner, which isn't the layout's origin (the printable area's corner).
    let corner = forja_engine::render::sheet(d, &d.layouts[0].name).unwrap().origin;
    assert!(corner.len() > 1e-3 && (b.min - corner).len() < 1e-6, "{b:?} {corner:?}");
    // The same size again is the same block.
    let blocks = d.blocks.len();
    run(&mut s, json!({ "option": "title", "size": "a3" }));
    assert_eq!(s.doc().unwrap().blocks.len(), blocks);
    for size in ["A4", "A2", "A1", "A0", "ANSI A", "ANSI B", "ANSI C", "ANSI D", "ANSI E"] {
        run(&mut s, json!({ "option": "title", "size": size }));
    }
    assert!(s.execute("mvsetup", &json!({ "option": "title", "size": "B7" })).is_err());
}

#[test]
fn in_model_space_it_draws_the_sheet_at_scale() {
    let mut s = Session::new();
    assert!(s.execute("mvsetup", &json!({ "option": "create" })).is_err(), "no layout");
    let r = run(&mut s, json!({ "option": "model", "units": "decimal", "scale": 20, "width": 11, "height": 8.5 }));
    let d = s.doc().unwrap();
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    let b = forja_engine::doc::extent_bounds(d, d.entity(h).unwrap());
    assert!(near(b.min, Vec2::ZERO) && near(b.max, Vec2::new(220.0, 170.0)));
    assert!(near(d.header.point("LIMMAX").unwrap().xy(), b.max));
    assert_eq!(d.header.f64("LUNITS", 0.0), 2.0);
    for bad in [
        json!({ "scale": 0, "width": 1, "height": 1 }),
        json!({ "scale": 1e300, "width": 1e300, "height": 1 }),
        json!({ "units": "parsecs", "scale": 1, "width": 1, "height": 1 }),
    ] {
        let mut p = bad.clone();
        p["option"] = json!("model");
        assert!(s.execute("mvsetup", &p).is_err(), "{p}");
    }
}

fn typed(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap_or_else(|e| panic!("{l:?}: {e}"));
    }
}

#[test]
fn it_is_typed_as_in_autocad() {
    let mut s = sheet();
    typed(&mut s, &["mvsetup", "c", "", "3", "1,1", "10,4", "2", "1", "1", "0"]);
    assert_eq!(viewports(&s).len(), 2);
    assert!(s.prompt_text().contains("Align"), "{}", s.prompt_text());
    // The scale of both, then a new line-up.
    typed(&mut s, &["s", "3,2", "8,2", "", "1", "50"]);
    assert!(viewports(&s).iter().all(|v| (v.1.scale() - 0.02).abs() < 1e-12));
    let before = viewports(&s);
    typed(&mut s, &["a", "h", "3,2", "8,3"]);
    assert_ne!(viewports(&s)[1].1.view_center, before[1].1.view_center);
    // Undo takes back one thing at a time, inside the command.
    typed(&mut s, &["u"]);
    assert_eq!(viewports(&s)[1].1.view_center, before[1].1.view_center);
    typed(&mut s, &["a", "r", "3,2", "90"]);
    assert!((viewports(&s)[0].1.twist - 90f64.to_radians()).abs() < 1e-9);
    typed(&mut s, &["t", "", "A4", ""]);
    assert!(s.running.is_none());
    let d = s.doc().unwrap();
    assert!(d.space(&s.layout_space()).unwrap().iter().any(|e| matches!(&e.kind, EntityKind::Insert(_))));
    // All of it is one step out of the command.
    s.undo().unwrap();
    assert!(viewports(&s).is_empty());
}

#[test]
fn typed_in_the_model_tab_it_asks_for_paper_space() {
    let mut s = Session::new();
    typed(&mut s, &["mvsetup", "n", "m", "20", "11", "8.5"]);
    assert!(s.running.is_none());
    assert_eq!(s.doc().unwrap().model.iter().count(), 1);
    // Yes goes to the layout.
    typed(&mut s, &["mvsetup", ""]);
    assert_ne!(s.layout_space(), Space::Model);
    assert!(s.prompt_text().contains("Align"));
    typed(&mut s, &[""]);
    assert!(s.running.is_none());
}

#[test]
fn a_standard_engineering_layout_says_why_it_is_missing() {
    let mut s = sheet();
    typed(&mut s, &["mvsetup", "c", ""]);
    let _ = s.cmdline("2");
    assert!(s.log.iter().any(|l| l.contains("from the top")), "{:?}", s.log);
    assert!(s.prompt_text().contains("layout number"), "{}", s.prompt_text());
    assert!(viewports(&s).is_empty());
}
