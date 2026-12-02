// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::{Value, json};

use crate::Session;

/// A unit cube as twelve triangles, as an OBJ file.
const CUBE_OBJ: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
f 1 3 2\nf 1 4 3\nf 5 6 7\nf 5 7 8\nf 1 2 6\nf 1 6 5\nf 2 3 7\nf 2 7 6\nf 3 4 8\nf 3 8 7\nf 4 1 5\nf 4 5 8\n";

fn b64(s: &str) -> String {
    crate::cmd::file::base64_encode(s.as_bytes())
}

#[test]
fn an_obj_cube_is_drawn_measured_and_exported_both_ways() {
    let mut s = Session::new();
    let r = s.execute("objin", &json!({ "data": b64(CUBE_OBJ) })).unwrap();
    assert_eq!(r["triangles"], 12);
    assert_eq!(r["vertices"], 8);
    assert_eq!(r["watertight"], true);

    let info = s.execute("meshinfo", &json!({})).unwrap();
    assert_eq!(info["watertight"], true);
    assert!((info["volume"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((info["area"].as_f64().unwrap() - 6.0).abs() < 1e-12);

    let stl = s.execute("stlout", &json!({})).unwrap();
    let bytes = crate::cmd::file::base64_decode(stl["data"].as_str().unwrap()).unwrap();
    assert_eq!(bytes.len(), 84 + 12 * 50);
    let mut t = Session::new();
    t.execute("stlin", &json!({ "data": stl["data"] })).unwrap();
    assert!((t.execute("meshinfo", &json!({})).unwrap()["volume"].as_f64().unwrap() - 1.0).abs() < 1e-6);

    let obj = s.execute("objout", &json!({ "layer": "MESH" })).unwrap();
    let text = String::from_utf8(crate::cmd::file::base64_decode(obj["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(text.lines().filter(|l| l.starts_with("f ")).count(), 12);
}

#[test]
fn an_open_mesh_is_reported_and_an_empty_drawing_is_an_error() {
    let mut s = Session::new();
    assert!(s.execute("meshinfo", &json!({})).is_err());
    let open: String = CUBE_OBJ.lines().take(8 + 11).collect::<Vec<_>>().join("\n");
    s.execute("objin", &json!({ "data": b64(&open), "layer": "ROOF" })).unwrap();
    let info = s.execute("meshinfo", &json!({ "layer": "roof" })).unwrap();
    assert_eq!(info["watertight"], false);
    assert_eq!(info["openEdges"], 3);
}

#[test]
fn bad_files_and_parameters_are_errors_not_panics() {
    let mut s = Session::new();
    assert!(s.execute("objin", &json!({})).is_err());
    assert!(s.execute("objin", &json!({ "data": "!!!" })).is_err());
    assert!(s.execute("objin", &json!({ "data": b64("v 0 0 0\nf 1 2 3\n") })).is_err());
    assert!(s.execute("stlin", &json!({ "data": b64("solid x\nvertex 1 2\n") })).is_err());
    assert!(s.execute("objin", &json!({ "data": b64(CUBE_OBJ), "layer": "a/b" })).is_err());
    for cmd in ["objin", "stlin", "objout", "stlout", "meshinfo"] {
        for junk in [Value::Null, json!([]), json!({ "layer": 5, "data": 7, "path": [] })] {
            let _ = s.execute(cmd, &junk);
        }
    }
}
