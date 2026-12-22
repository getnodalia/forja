//! LAYOUT Template: layouts, with their objects, from a template drawing.

use forja_doc::{Drawing, EntityKind, Handle};
use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, set_io};
use serde_json::{Value, json};

#[path = "support/temp_dir.rs"]
mod temp_dir;

use temp_dir::TempDir;

fn session() -> Session {
    set_io(IoHooks {
        read: |b, n| forja_io::read(b, n).map_err(|e| e.to_string()),
        write: |d, n| forja_io::write(d, n).map_err(|e| e.to_string()),
        plot: None,
    });
    Session::new()
}

fn handle(v: &Value) -> String {
    v["handle"].as_str().or_else(|| v["handles"][0].as_str()).unwrap().to_string()
}

/// A template with the layout `Title`: a block, a line on its own layer and a viewport clipped to
/// a circle in paper space.
fn template(dir: &TempDir, metric: bool) -> String {
    let mut s = session();
    if metric {
        s.execute("setvar", &json!({"name": "MEASUREMENT", "value": 1})).unwrap();
    }
    let dot = handle(&s.execute("circle", &json!({"center": [0, 0], "radius": 1})).unwrap());
    s.execute("block", &json!({"name": "MARK", "base": [0, 0], "handles": [dot], "keep": "delete"})).unwrap();
    s.execute("layout.new", &json!({"name": "Title", "viewport": false})).unwrap();
    s.execute("layout.set", &json!({"name": "Title"})).unwrap();
    s.execute("layer.new", &json!({"name": "FRAME", "color": 1, "current": true})).unwrap();
    s.execute("line", &json!({"points": [[1, 1], [5, 1]]})).unwrap();
    s.execute("insert", &json!({"name": "MARK", "at": [2, 2]})).unwrap();
    let ring = handle(&s.execute("circle", &json!({"center": [4, 4], "radius": 2})).unwrap());
    s.execute("mview", &json!({"option": "object", "object": ring})).unwrap();
    let bytes = forja_io::write(s.doc().unwrap(), "t.dxf").unwrap();
    dir.file("template.dxf", bytes)
}

fn layout_names(d: &Drawing) -> Vec<String> {
    let mut l: Vec<_> = d.layouts.iter().collect();
    l.sort_by_key(|l| l.tab_order);
    l.iter().map(|l| l.name.clone()).collect()
}

fn all_handles(d: &Drawing) -> Vec<Handle> {
    d.layouts.iter().flat_map(|l| l.entities.iter()).chain(d.model.iter()).map(|e| e.handle).collect()
}

fn viewport_ids(d: &Drawing) -> Vec<u32> {
    d.layouts
        .iter()
        .flat_map(|l| l.entities.iter())
        .filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some(v.id) } else { None })
        .filter(|id| *id > 1)
        .collect()
}

#[test]
fn a_template_layout_comes_with_its_objects_and_what_they_need() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, false);
    let mut s = session();
    s.execute("layout.new", &json!({"name": "Sheet"})).unwrap();
    let r = s.execute("layout.template", &json!({"path": path, "names": "Title"})).unwrap();
    assert_eq!(r["layouts"], json!(["Title"]));
    let d = s.doc().unwrap();
    assert!(layout_names(d).contains(&"Title".to_string()), "{:?}", layout_names(d));
    let l = d.layout("Title").unwrap();
    let kinds: Vec<&str> = l.entities.iter().map(|e| e.kind.dxf_name()).collect();
    for kind in ["LINE", "INSERT", "CIRCLE", "VIEWPORT"] {
        assert!(kinds.contains(&kind), "{kinds:?}");
    }
    assert!(d.layer("FRAME").is_some());
    assert!(d.block("MARK").is_some());
    let clip = l.entities.iter().find_map(|e| if let EntityKind::Viewport(v) = &e.kind { v.clip } else { None }).expect("a clipped viewport");
    assert!(l.entities.iter().any(|e| e.handle == clip && e.kind.dxf_name() == "CIRCLE"), "the clip is the imported circle");
    let handles = all_handles(d);
    let unique: std::collections::HashSet<_> = handles.iter().collect();
    assert_eq!(unique.len(), handles.len(), "handles are unique");
    let ids = viewport_ids(d);
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "viewport ids are unique: {ids:?}");
    s.execute("u", &json!({})).unwrap();
    assert!(s.doc().unwrap().layout("Title").is_none(), "one undo step");
}

#[test]
fn a_taken_name_is_numbered_and_every_layout_comes_by_default() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, false);
    let mut s = session();
    s.execute("layout.new", &json!({"name": "Title"})).unwrap();
    let r = s.execute("layout.template", &json!({"path": path})).unwrap();
    let names = layout_names(s.doc().unwrap());
    assert!(names.contains(&"Title (2)".to_string()), "{names:?}");
    assert!(r["layouts"].as_array().unwrap().contains(&json!("Title (2)")), "{r}");
}

#[test]
fn a_metric_template_in_an_inch_drawing_keeps_millimetre_paper() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, true);
    let mut s = session();
    s.execute("layout.template", &json!({"path": path, "names": "Title"})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(forja_render::paper::page_unit_mm(d, &d.layout("Title").unwrap().page), 1.0);
}

#[test]
fn an_inch_template_in_a_metric_drawing_is_the_same_size_on_paper() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, false);
    let mut s = session();
    s.execute("setvar", &json!({"name": "MEASUREMENT", "value": 1})).unwrap();
    s.execute("layout.template", &json!({"path": path, "names": "Title"})).unwrap();
    let d = s.doc().unwrap();
    let line =
        d.layout("Title").unwrap().entities.iter().find_map(|e| if let EntityKind::Line(l) = &e.kind { Some(l.clone()) } else { None }).unwrap();
    assert!((line.b.x - line.a.x - 4.0 * 25.4).abs() < 1e-9, "{line:?}");
}

#[test]
fn a_missing_file_or_name_changes_nothing() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, false);
    let mut s = session();
    let before = layout_names(s.doc().unwrap());
    let err = s.execute("layout.template", &json!({"path": dir.path_str("no-such.dxf")})).unwrap_err().to_string();
    assert!(err.contains("no-such"), "{err}");
    let err = s.execute("layout.template", &json!({"path": path, "names": "Nope"})).unwrap_err().to_string();
    assert!(err.contains("Title"), "it says what the file has: {err}");
    assert_eq!(layout_names(s.doc().unwrap()), before);
}

#[test]
fn layout_template_is_an_option_at_the_command_line() {
    let dir = TempDir::new("layout-template");
    let path = template(&dir, false);
    let mut s = session();
    s.cmdline("-layout").unwrap();
    s.cmdline("Template").unwrap();
    assert!(s.current_prompt().unwrap().display().starts_with("Enter template file name"));
    s.cmdline(&path).unwrap();
    assert!(s.current_prompt().unwrap().display().starts_with("Enter layout name(s) to insert <*>"), "{}", s.current_prompt().unwrap().display());
    s.cmdline("Title").unwrap();
    assert!(s.current_prompt().is_none());
    assert!(s.doc().unwrap().layout("Title").is_some());
}

#[test]
fn a_name_without_extension_finds_the_dwt_that_layout_saveas_wrote() {
    let dir = TempDir::new("layout-template-dwt");
    let dxf = template(&dir, false);
    let mut s = session();
    s.execute("layout.template", &json!({"path": dxf, "names": "Title"})).unwrap();
    let saved = dir.path_str("sheet.dwt");
    s.execute("layout.saveas", &json!({"name": "Title", "path": saved})).unwrap();
    let mut other = session();
    let r = other.execute("layout.template", &json!({"path": dir.path_str("sheet"), "names": "Title"})).unwrap();
    assert_eq!(r["layouts"], json!(["Title"]));
}
