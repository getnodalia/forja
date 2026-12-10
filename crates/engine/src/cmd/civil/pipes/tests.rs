// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::{Value, json};

use super::*;
use crate::Session;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// A at the head of the run with a 1 ha catchment, then B, then the outfall C; 100 m apart.
fn net_json(name: &str) -> Value {
    json!({
        "name": name,
        "structures": [
            { "name": "A", "at": [0, 0], "rim": 101.0, "diameter": 1.2, "catchments": [[1.0, 0.9, 5.0]] },
            { "name": "B", "at": [100, 0], "rim": 100.5 },
            { "name": "C", "at": [200, 0], "rim": 100.0 }
        ],
        "pipes": [
            { "name": "P1", "from": "A", "to": "B", "diameter": 0.3, "inv_up": 99.0, "inv_down": 98.5 },
            { "name": "P2", "from": "B", "to": "C", "diameter": 0.3, "inv_up": 98.4, "inv_down": 97.9, "material": "PVC" }
        ]
    })
}

fn with_net() -> Session {
    let mut s = Session::new();
    s.execute("pipenet", &net_json("Storm")).unwrap();
    s
}

fn count(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count()
}

#[test]
fn a_network_is_drawn_and_read_back() {
    let mut s = with_net();
    assert_eq!((count(&s, STRUCT_LAYER), count(&s, PIPE_LAYER)), (3, 2));
    let all = all_networks("t", &s).unwrap();
    assert_eq!(all.len(), 1);
    let n = &all[0].net;
    assert_eq!((n.structures().len(), n.pipes().len()), (3, 2));
    assert_eq!(n.structures()[0].catchments.len(), 1);
    assert_eq!(n.pipes()[1].material, "PVC");
    // The same name again is refused unless it replaces.
    let e = s.execute("pipenet", &net_json("Storm")).unwrap_err();
    assert!(e.to_string().contains("replace"), "{e}");
    let mut p = net_json("Storm");
    p["replace"] = json!(true);
    s.execute("pipenet", &p).unwrap();
    assert_eq!((count(&s, STRUCT_LAYER), count(&s, PIPE_LAYER)), (3, 2));
    // A second network of another name sits beside it.
    s.execute("pipenet", &net_json("Other")).unwrap();
    assert_eq!(count(&s, PIPE_LAYER), 4);
    assert!(s.execute("pipeanalyze", &json!({ "rain": 100 })).unwrap_err().to_string().contains("network"));
}

#[test]
fn analysis_matches_the_rational_method() {
    let mut s = with_net();
    let r = s.execute("pipeanalyze", &json!({ "rain": 100.0 })).unwrap();
    // Q = C i A / 360 = 0.9 * 100 * 1 / 360.
    let q = r["pipes"][0]["flow"].as_f64().unwrap();
    assert!(close(q, 0.25, 1e-12), "{q}");
    assert_eq!(r["pipes"][0]["from"], "A");
    assert!(close(r["pipes"][0]["length"].as_f64().unwrap(), 100.0_f64.hypot(0.5), 1e-9));
    assert!(close(r["pipes"][0]["slope"].as_f64().unwrap(), 0.005, 1e-12));
    assert!(r["structures"].as_array().unwrap().len() == 3);
    // 0.25 m³/s in a 300 mm pipe at 0.5% is over capacity.
    assert!(r["issues"].as_array().unwrap().iter().any(|i| i["kind"] == "surcharge"));
}

#[test]
fn marking_colours_the_failures_and_sizing_fixes_them() {
    let mut s = with_net();
    s.execute("pipeanalyze", &json!({ "rain": 100.0, "mark": true })).unwrap();
    let red = s.doc().unwrap().model.iter().filter(|e| e.common.layer == PIPE_LAYER && e.common.color == forja_color::Color::Index(1)).count();
    assert!(red >= 1);
    let r = s.execute("pipesize", &json!({ "rain": 100.0 })).unwrap();
    let resized = r["resized"].as_array().unwrap();
    assert!(!resized.is_empty());
    assert!(resized.iter().all(|c| c["new"].as_f64() > c["old"].as_f64()));
    // After sizing, nothing is surcharged and every pipe runs within 80% of its capacity.
    let after = s.execute("pipeanalyze", &json!({ "rain": 100.0 })).unwrap();
    assert!(after["issues"].as_array().unwrap().iter().all(|i| i["kind"] != "surcharge"), "{after}");
    for p in after["pipes"].as_array().unwrap() {
        assert!(p["ratio"].as_f64().unwrap() <= 0.8 + 1e-9, "{p}");
    }
}

#[test]
fn a_profile_view_draws_the_run_and_the_grade_line() {
    let mut s = with_net();
    let r = s.execute("pipeprofile", &json!({ "from": "A", "at": [0, -200], "rain": 20.0 })).unwrap();
    assert_eq!((r["structures"].as_i64(), r["pipes"].as_i64()), (Some(3), Some(2)));
    assert!(close(r["length"].as_f64().unwrap(), 200.0, 1e-9));
    assert_eq!(count(&s, "C-STRM-PROF-STRC"), 3);
    assert_eq!(count(&s, "C-STRM-PROF-PIPE"), 4);
    assert_eq!(count(&s, "C-STRM-PROF-HGL"), 2);
    assert!(count(&s, "C-STRM-PROF-TEXT") >= 5);
    let e = s.execute("pipeprofile", &json!({ "from": "Z", "at": [0, 0] })).unwrap_err();
    assert!(e.to_string().contains("no structure"), "{e}");
}

#[test]
fn landxml_carries_the_network_out_and_back_in() {
    let mut s = with_net();
    let out = s.execute("landxmlout", &json!({})).unwrap();
    assert_eq!(out["networks"], 1);
    let mut t = Session::new();
    let r = t.execute("landxmlin", &json!({ "data": out["data"] })).unwrap();
    assert_eq!(r["pipes"], 2);
    let a = s.execute("pipeanalyze", &json!({ "rain": 80.0 })).unwrap();
    let b = t.execute("pipeanalyze", &json!({ "rain": 80.0 })).unwrap();
    for (x, y) in a["pipes"].as_array().unwrap().iter().zip(b["pipes"].as_array().unwrap()) {
        assert!(close(x["flow"].as_f64().unwrap(), y["flow"].as_f64().unwrap(), 1e-9));
        assert!(close(x["length"].as_f64().unwrap(), y["length"].as_f64().unwrap(), 1e-5));
        assert!(close(x["velocity"].as_f64().unwrap_or(0.0), y["velocity"].as_f64().unwrap_or(0.0), 1e-6));
    }
}

#[test]
fn hostile_parameters_are_errors() {
    let mut s = Session::new();
    for p in [
        json!({}),
        json!({ "name": "x" }),
        json!({ "name": "x", "structures": [{ "name": "A" }], "pipes": [] }),
        json!({ "name": "x", "structures": [{ "name": "A", "at": [0, 0] }, { "name": "A", "at": [1, 1] }], "pipes": [] }),
        json!({ "name": "x", "structures": [{ "name": "A", "at": [0, 0] }], "pipes": [{ "name": "P", "from": "A", "to": "Z", "diameter": 0.3, "inv_up": 1, "inv_down": 0 }] }),
        json!({ "name": "x", "structures": [{ "name": "A", "at": [0, 0] }, { "name": "B", "at": [1, 1] }], "pipes": [{ "name": "P", "from": "A", "to": "B", "diameter": -1, "inv_up": 1, "inv_down": 0 }] }),
        json!({ "name": "x", "structures": [{ "name": "A", "at": [0, 0], "catchments": [[1, 5]] }], "pipes": [] }),
        json!({ "name": "x", "structures": [{ "name": "A", "at": [0, 0], "catchments": [[1]] }], "pipes": [] }),
    ] {
        assert!(s.execute("pipenet", &p).is_err(), "{p}");
    }
    let mut s = with_net();
    for p in [
        json!({}),
        json!({ "rain": "heavy" }),
        json!({ "rain": -5 }),
        json!({ "rain": { "a": 1 } }),
        json!({ "rain": 10, "units": "furlongs" }),
        json!({ "rain": 10, "min_tc": "x" }),
        json!({ "rain": 10, "network": "Nope" }),
    ] {
        assert!(s.execute("pipeanalyze", &p).is_err(), "{p}");
        assert!(s.execute("pipesize", &p).is_err(), "{p}");
    }
    assert!(s.execute("pipesize", &json!({ "rain": 10, "ratio": 2 })).is_err());
    assert!(s.execute("pipesize", &json!({ "rain": 10, "sizes": [] })).is_err());
    assert!(s.execute("pipeprofile", &json!({ "from": "A", "at": [0, 0], "vscale": 0 })).is_err());
    assert!(s.execute("pipeprofile", &json!({ "from": "A" })).is_err());
}

#[test]
fn us_units_size_in_standard_inches() {
    let mut s = Session::new();
    let mut p = net_json("US");
    // Feet and acres: rebuild with a 2 acre catchment on 12 in pipes.
    p["structures"][0]["catchments"] = json!([[2.0, 0.9, 5.0]]);
    p["pipes"][0]["diameter"] = json!(1.0);
    p["pipes"][1]["diameter"] = json!(1.0);
    s.execute("pipenet", &p).unwrap();
    let r = s.execute("pipesize", &json!({ "rain": 4.0, "units": "us" })).unwrap();
    for c in r["resized"].as_array().unwrap() {
        let inches = c["new"].as_f64().unwrap() * 12.0;
        assert!(close(inches, inches.round(), 1e-9), "{inches}");
    }
}
