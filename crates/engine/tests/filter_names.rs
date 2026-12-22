//! Named filters (FILTER's Save As) are kept in the settings folder between runs. One test in a
//! file of its own: the settings folder is global to the process.

use forja_engine::{Input, Session};
use serde_json::json;

#[test]
fn named_filters_are_kept_used_by_name_and_deleted() {
    let dir = std::env::temp_dir().join(format!("forja-filters-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    forja_engine::settings_dir::set(Some(dir.clone()));
    let mut s = Session::new();
    s.execute("line", &json!({ "points": [[0, 0], [10, 0]] })).unwrap();
    s.execute("circle", &json!({ "center": [0, 0], "radius": 2 })).unwrap();
    let hs: Vec<_> = s.doc().unwrap().model.iter().map(|e| e.handle).collect();
    s.set_selection(Vec::new());

    let circles = json!([{ "property": "type", "value": "Circle" }]);
    s.execute("filter.save", &json!({ "name": "Holes", "criteria": circles })).unwrap();
    assert!(s.execute("filter.save", &json!({ "name": " ", "criteria": circles })).is_err());
    assert!(s.execute("filter.save", &json!({ "name": "a\nb", "criteria": circles })).is_err());
    assert!(s.execute("filter.save", &json!({ "name": "Bad", "criteria": [{}] })).is_err());

    // Another session, as after a restart, finds it whatever the case.
    let mut again = Session::new();
    assert_eq!(again.execute("filter.list", &json!({})).unwrap()["filters"][0]["name"], "Holes");
    s.execute("filter", &json!({ "name": "holes" })).unwrap();
    assert_eq!(s.selection(), vec![hs[1]]);
    assert!(s.execute("filter", &json!({ "name": "nothing" })).is_err());

    // Typed: `?` lists the names, then a name, then the objects.
    s.set_selection(Vec::new());
    s.start("filter").unwrap();
    s.cmdline("?").unwrap();
    assert!(s.log.iter().any(|l| l.contains("Holes")));
    assert!(s.running.is_some());
    assert!(s.cmdline("nothing").is_err() || s.running.is_some(), "an unknown name asks again");
    s.cmdline("holes").unwrap();
    s.input(Input::Pick(hs.clone())).unwrap();
    s.input(Input::Enter).unwrap();
    assert_eq!(s.selection(), vec![hs[1]]);

    // Saving under the same name replaces it; deleting removes it.
    s.execute("filter.save", &json!({ "name": "HOLES", "criteria": [{ "property": "type", "value": "Line" }] })).unwrap();
    assert_eq!(s.execute("filter.list", &json!({})).unwrap()["filters"].as_array().unwrap().len(), 1);
    s.execute("filter.delete", &json!({ "name": "holes" })).unwrap();
    assert!(s.execute("filter.delete", &json!({ "name": "holes" })).is_err());

    // A damaged file is reported and never written over.
    let file = dir.join("filters.json");
    std::fs::write(&file, b"{ not json").unwrap();
    assert!(s.execute("filter.save", &json!({ "name": "New", "criteria": circles })).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
    assert!(s.execute("filter.list", &json!({})).is_ok());

    forja_engine::settings_dir::set(None);
    std::fs::remove_dir_all(&dir).unwrap();
}
