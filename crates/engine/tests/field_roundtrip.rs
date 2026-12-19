//! A field is the text it shows plus its definition in extended data: both survive a copy and a
//! DXF save and open.

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, set_io};
use serde_json::{Value, json};

fn made(r: &Value) -> String {
    r["handle"].as_str().or_else(|| r["handles"][0].as_str()).unwrap().to_string()
}

#[test]
fn a_field_survives_copy_and_the_dxf_round_trip() {
    set_io(IoHooks {
        read: |b, n| forja_io::read(b, n).map_err(|e| e.to_string()),
        write: |d, n| forja_io::write(d, n).map_err(|e| e.to_string()),
        plot: None,
    });
    let mut s = Session::new();
    let r = s.execute("field", &json!({ "kind": "date", "at": [0, 0], "time": 86400, "format": "yyyy-MM-dd" })).unwrap();
    let t = made(&r);
    let copy = s.execute("copy", &json!({ "handles": [t], "from": [0, 0], "to": [5, 0] })).unwrap();
    let u = s.execute("updatefield", &json!({ "handles": [made(&copy)] })).unwrap();
    assert_eq!(u["fields"], 1, "the copy carries its field");
    let dir = std::env::temp_dir().join(format!("forja-field-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.dxf");
    s.execute("saveas", &json!({ "path": path.to_str().unwrap() })).unwrap();
    let mut s2 = Session::new();
    s2.execute("open", &json!({ "path": path.to_str().unwrap() })).unwrap();
    let u = s2.execute("updatefield", &json!({})).unwrap();
    assert_eq!(u["fields"], 2, "both texts keep their fields: {u}");
    assert_eq!(u["updated"], 0, "{u}");
    // What the file shows is the value, so any other reader sees "1970-01-02".
    let texts: Vec<String> = s2
        .doc()
        .unwrap()
        .model
        .iter()
        .filter_map(|e| match &e.kind {
            forja_engine::doc::EntityKind::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec!["1970-01-02", "1970-01-02"]);
    std::fs::remove_dir_all(&dir).ok();
}
