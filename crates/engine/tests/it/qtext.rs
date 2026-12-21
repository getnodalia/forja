//! QTEXT: text, attributes and dimension text drawn as their boxes.

use forja_doc::Space;
use forja_engine::Session;
use forja_render::{DisplayList, Options, build};
use serde_json::json;

fn list(s: &Session) -> DisplayList {
    build(s.doc().unwrap(), &Space::Model, &Options::default())
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn quick_text_is_one_box_the_size_of_the_text() {
    for (cmd, text) in [("text", "Ground floor plan"), ("mtext", "Ground floor\\Pplan and {\\C1;section}")] {
        let mut s = Session::new();
        s.execute(cmd, &json!({ "at": [10, 20], "text": text, "height": 2.5 })).unwrap();
        let full = list(&s);
        s.execute("qtext", &json!({ "on": true })).unwrap();
        let quick = list(&s);
        assert_eq!(quick.segment_count(), 4, "{cmd}: four sides");
        assert!(full.segment_count() + full.tris.len() > 40, "{cmd}: the text itself is much more");
        let (f, q) = (full.bounds, quick.bounds);
        for (a, b) in [(f.min.x, q.min.x), (f.min.y, q.min.y), (f.max.x, q.max.x), (f.max.y, q.max.y)] {
            assert!(near(a, b, 1e-6), "{cmd}: {f:?} against {q:?}");
        }
        s.execute("qtext", &json!({ "on": false })).unwrap();
        assert_eq!(list(&s).segment_count(), full.segment_count());
    }
}

/// The box turns with the text: a long text at 45 degrees gives a slanted box, not an upright one.
#[test]
fn the_box_follows_the_rotation() {
    let mut s = Session::new();
    s.execute("text", &json!({ "at": [0, 0], "text": "A long slanted label", "height": 1, "rotation": 45 })).unwrap();
    s.execute("qtext", &json!({ "on": true })).unwrap();
    let l = list(&s);
    let area = |p: &[forja_geom::Vec2]| forja_geom::shoelace(p).abs();
    let corners = l.verts.get(..4).unwrap();
    let b = l.bounds;
    assert!(area(corners) < 0.3 * b.width() * b.height(), "{corners:?} in {b:?}");
}

#[test]
fn attributes_and_dimension_text_are_boxes_too() {
    let mut s = Session::new();
    s.execute("attdef", &json!({ "tag": "ROOM", "default": "Kitchen", "at": [0, 0], "height": 1 })).unwrap();
    let h = s.doc().unwrap().model.iter().next().unwrap().handle.hex();
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [h], "keep": "delete" })).unwrap();
    s.execute("insert", &json!({ "name": "B", "at": [5, 5] })).unwrap();
    s.execute("qtext", &json!({ "on": true })).unwrap();
    assert_eq!(list(&s).segment_count(), 4);

    let mut s = Session::new();
    s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [100, 0], "at": [50, 20] })).unwrap();
    let full = list(&s).segment_count() + list(&s).tris.len();
    s.execute("qtext", &json!({ "on": true })).unwrap();
    let quick = list(&s).segment_count() + list(&s).tris.len();
    assert!(quick < full, "{quick} against {full}");
}

#[test]
fn qtext_typed_and_saved_in_the_drawing() {
    let mut s = Session::new();
    s.cmdline("qtext").unwrap();
    assert!(s.prompt_text().contains("[ON/OFF] <OFF>"), "{}", s.prompt_text());
    s.cmdline("on").unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.doc().unwrap().header.i64("QTEXTMODE", 0), 1);
    s.undo().unwrap();
    assert_eq!(s.doc().unwrap().header.i64("QTEXTMODE", 0), 0);
    assert!(s.execute("qtext", &json!({})).is_err());
}
