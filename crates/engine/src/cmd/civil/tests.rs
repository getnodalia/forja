// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::{Value, json};

use super::*;
use crate::Session;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// A plane z = 100 + 0.1 x + 0.05 y over a 200 x 200 square, as survey points.
fn plane_points() -> Value {
    let mut pts = Vec::new();
    for i in 0..=4 {
        for j in 0..=4 {
            let (x, y) = (f64::from(i) * 50.0, f64::from(j) * 50.0);
            pts.push(json!([x, y, 100.0 + 0.1 * x + 0.05 * y]));
        }
    }
    Value::Array(pts)
}

fn session_with_surface() -> Session {
    let mut s = Session::new();
    s.execute("surfcreate", &json!({ "points": plane_points() })).unwrap();
    s
}

#[test]
fn a_surface_is_made_queried_contoured_and_measured() {
    let mut s = Session::new();
    let r = s.execute("surfcreate", &json!({ "points": plane_points() })).unwrap();
    assert_eq!(r["triangles"], 32);
    assert_eq!(r["points"], 25);
    let faces = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Face3d(_)) && e.common.layer == SURFACE_LAYER).count();
    assert_eq!(faces, 32);
    // Elevation and slope come from the faces on the layer, not from hidden state.
    let e = s.execute("surfelev", &json!({ "at": [100.0, 100.0] })).unwrap();
    assert!(close(e["elevation"].as_f64().unwrap(), 115.0, 1e-9));
    assert!(close(e["slope"].as_f64().unwrap(), 0.1f64.hypot(0.05), 1e-9));
    assert!(s.execute("surfelev", &json!({ "at": [500.0, 100.0] })).unwrap()["elevation"].is_null());
    // Contours every 5 m: z runs 100..130, so levels 100, 105 … 130 (seven), several lines each.
    let c = s.execute("surfcontour", &json!({ "interval": 5.0 })).unwrap();
    assert_eq!(c["levels"], 7);
    assert!(c["lines"].as_u64().unwrap() >= 5);
    let on = |layer: &str| s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count();
    assert!(on("C-TOPO-CONT-MAJR") >= 1 && on("C-TOPO-CONT-MINR") >= 1);
    // Every contour polyline sits at its elevation and has a vertex count.
    let ok = s.doc().unwrap().model.iter().all(|e| match &e.kind {
        EntityKind::LwPolyline(p) => p.elevation >= 100.0 - 1e-9 && p.elevation <= 130.0 + 1e-9 && p.vertices.len() >= 2,
        _ => true,
    });
    assert!(ok);
    // Volume above a datum of 110: the plane is above it where 0.1x + 0.05y > 10.
    let v = s.execute("surfvolume", &json!({ "datum": 110.0 })).unwrap();
    let (cut, fill) = (v["cut"].as_f64().unwrap(), v["fill"].as_f64().unwrap());
    assert!(cut > 0.0 && fill > 0.0);
    assert!(close(cut - fill, v["net"].as_f64().unwrap(), 1e-6));
    assert!(close(v["area"].as_f64().unwrap(), 40_000.0, 1e-6));
    // The exact net volume of a plane over a square is area * (mean elevation - datum).
    assert!(close(cut - fill, 40_000.0 * (115.0 - 110.0), 1.0), "net {}", cut - fill);
}

#[test]
fn the_selection_can_be_the_survey() {
    let mut s = Session::new();
    let mut hs = Vec::new();
    for (x, y, z) in [(0.0, 0.0, 1.0), (10.0, 0.0, 2.0), (0.0, 10.0, 3.0), (10.0, 10.0, 4.0)] {
        hs.push(s.execute("point", &json!({ "at": [x, y] })).unwrap()["handles"][0].clone());
        let last = s.doc().unwrap().model.iter().last().unwrap().handle;
        s.doc_mut()
            .unwrap()
            .modify_entity(last, |e| {
                if let EntityKind::Point(p) = &mut e.kind {
                    p.p.z = z;
                }
            })
            .unwrap();
    }
    let all: Vec<_> = s.doc().unwrap().model.handles();
    s.set_selection(all);
    let r = s.execute("surfcreate", &json!({})).unwrap();
    assert_eq!(r["triangles"], 2);
    let e = s.execute("surfelev", &json!({ "at": [5.0, 5.0] })).unwrap();
    assert!(close(e["elevation"].as_f64().unwrap(), 2.5, 1e-9));
}

#[test]
fn bad_surface_input_is_an_error() {
    let mut s = Session::new();
    for bad in [
        json!({}),
        json!({ "points": [[0, 0, 0], [1, 1, 1]] }),
        json!({ "points": [[0, 0, 0], [1, 1, 1], [2, 2, 2]] }),
        json!({ "points": [[0, 0], "x", [1, 1]] }),
        json!({ "points": "no" }),
        json!({ "points": plane_points(), "layer": "a<b" }),
        json!({ "points": plane_points(), "breaklines": [[[0, 0, 0], [50, 50, 0]], [[0, 50, 0], [50, 0, 0]]] }),
    ] {
        assert!(s.execute("surfcreate", &bad).is_err(), "{bad}");
    }
    assert!(s.execute("surfcontour", &json!({ "interval": 5 })).is_err(), "no faces yet");
    let mut s = session_with_surface();
    for bad in [json!({}), json!({ "interval": 0 }), json!({ "interval": -1 }), json!({ "interval": "x" }), json!({ "interval": 1e-9 })] {
        assert!(s.execute("surfcontour", &bad).is_err(), "{bad}");
    }
    assert!(s.execute("surfvolume", &json!({})).is_err());
    assert!(s.execute("surfvolume", &json!({ "design": "NOPE", "cell": 5 })).is_err());
    assert!(s.execute("surfelev", &json!({})).is_err());
}

fn road(s: &mut Session) -> String {
    let r = s.execute("alignpi", &json!({ "name": "Main", "station": 1000.0, "pis": [[0, 0], [200, 0, 100, 40], [200, 150]] })).unwrap();
    r["handle"].as_str().unwrap().to_string()
}

#[test]
fn an_alignment_is_drawn_stored_and_queried() {
    let mut s = Session::new();
    let h = road(&mut s);
    let ent = s.doc().unwrap().entity(forja_doc::Handle::parse_hex(&h).unwrap()).unwrap().clone();
    assert!(matches!(ent.kind, EntityKind::LwPolyline(_)));
    // The definition rides in extended data in groups short enough for DXF.
    assert_eq!(ent.common.xdata[0].value, align::APP);
    assert!(ent.common.xdata.iter().skip(1).all(|t| t.code == 1000 && t.value.chars().count() <= 255));
    let len = s.execute("alignlocate", &json!({ "handle": h, "station": 1000.0 })).unwrap();
    assert!(close(len["point"][0].as_f64().unwrap(), 0.0, 1e-9) && close(len["point"][1].as_f64().unwrap(), 0.0, 1e-9));
    // Station -> point -> station and offset round trip, on the straight and through the curve.
    for st in [1010.0, 1150.0, 1230.0, 1300.0] {
        let at = s.execute("alignlocate", &json!({ "handle": h, "station": st, "offset": 7.0 })).unwrap();
        let back = s.execute("alignlocate", &json!({ "handle": h, "point": at["point"] })).unwrap();
        assert!(close(back["station"].as_f64().unwrap(), st, 1e-3), "{st}: {back}");
        assert!(close(back["offset"].as_f64().unwrap(), 7.0, 1e-3));
    }
    assert!(s.execute("alignlocate", &json!({ "handle": h, "station": 5.0 })).is_err());
    assert!(s.execute("alignlocate", &json!({ "handle": h })).is_err());
}

#[test]
fn stations_are_labelled_at_the_interval_and_both_ends() {
    let mut s = Session::new();
    let h = road(&mut s);
    let r = s.execute("alignstations", &json!({ "handle": h, "interval": 100.0 })).unwrap();
    let labels: Vec<&str> = r["stations"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(labels.first(), Some(&"1+000.00"));
    assert!(labels.contains(&"1+100.00") && labels.contains(&"1+200.00"));
    let texts = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Text(_))).count();
    assert_eq!(texts, labels.len());
    assert_eq!(format_station(1250.5), "1+250.50");
    assert_eq!(format_station(-12.0), "-0+012.00");
    assert_eq!(format_station(0.0), "0+000.00");
    assert_eq!(format_station(f64::NAN), "?");
}

#[test]
fn a_profile_is_defined_stored_and_sampled() {
    let mut s = Session::new();
    let h = road(&mut s);
    let r =
        s.execute("profileset", &json!({ "handle": h, "name": "Rasante", "pvis": [[1000, 100], [1150, 112, "parabola", 60], [1300, 106]] })).unwrap();
    assert_eq!(r["curves"], 1);
    let e = s.execute("profileelev", &json!({ "handle": h, "station": 1000.0 })).unwrap();
    assert!(close(e["elevation"].as_f64().unwrap(), 100.0, 1e-9));
    let mid = s.execute("profileelev", &json!({ "handle": h, "station": 1150.0 })).unwrap();
    // A = |(-6/150) - (12/150)| = 12 %; L = 60: the middle sits A*L/800 = 0.9 below the PVI.
    assert!(close(mid["elevation"].as_f64().unwrap(), 112.0 - 0.9, 1e-9));
    assert_eq!(mid["extremes"].as_array().unwrap().len(), 1);
    let many = s.execute("profileelev", &json!({ "handle": h, "step": 50.0 })).unwrap();
    assert_eq!(many["samples"].as_array().unwrap().len(), 7);
    assert!(s.execute("profileelev", &json!({ "handle": h, "station": 9999.0 })).is_err());
    assert!(s.execute("profileelev", &json!({ "handle": h, "name": "none", "station": 1000.0 })).is_err());
    // Replacing a profile of the same name keeps one.
    s.execute("profileset", &json!({ "handle": h, "name": "Rasante", "pvis": [[1000, 90], [1300, 100]] })).unwrap();
    let e = s.execute("profileelev", &json!({ "handle": h, "station": 1000.0 })).unwrap();
    assert!(close(e["elevation"].as_f64().unwrap(), 90.0, 1e-9));
    for bad in [
        json!({ "handle": h, "pvis": [[1000, 100]] }),
        json!({ "handle": h, "pvis": [[1000, 100], [1000, 101]] }),
        json!({ "handle": h, "pvis": [[1000, 100], [1100, 105, "parabola", 5000], [1200, 100]] }),
        json!({ "handle": h, "pvis": [[1000, 100], [1100, 105, "spline", 5], [1200, 100]] }),
        json!({ "handle": h, "pvis": "x" }),
        json!({ "handle": h }),
    ] {
        assert!(s.execute("profileset", &bad).is_err(), "{bad}");
    }
}

#[test]
fn ground_profile_and_section_read_the_surface() {
    let mut s = Session::new();
    s.execute("surfcreate", &json!({ "points": plane_points() })).unwrap();
    let r = s.execute("alignpi", &json!({ "pis": [[10, 100], [190, 100]] })).unwrap();
    let h = r["handle"].as_str().unwrap();
    let g = s.execute("profileground", &json!({ "handle": h, "step": 30.0 })).unwrap();
    let first = &g["samples"][0];
    assert!(close(first["elevation"].as_f64().unwrap(), 100.0 + 1.0 + 5.0, 1e-9));
    let sec = s.execute("crosssection", &json!({ "handle": h, "station": 90.0, "left": 10.0, "right": 10.0, "step": 5.0 })).unwrap();
    let samples = sec["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 5);
    // Heading east, right is south: the ground is lower there (0.05 per metre).
    assert!(close(samples[0]["elevation"].as_f64().unwrap() - samples[4]["elevation"].as_f64().unwrap(), 0.05 * 20.0, 1e-9));
    assert!(s.execute("crosssection", &json!({ "handle": h, "station": 90.0, "step": 0 })).is_err());
}

#[test]
fn a_drawn_polyline_becomes_an_alignment_and_keeps_other_xdata() {
    let mut s = Session::new();
    s.execute("pline", &json!({ "points": [[0, 0], [100, 0], [100, 100]] })).unwrap();
    let h = s.doc().unwrap().model.iter().last().unwrap().handle;
    s.doc_mut()
        .unwrap()
        .modify_entity(h, |e| e.common.xdata = vec![RawTag { code: 1001, value: "OTHERAPP".into() }, RawTag { code: 1000, value: "keep me".into() }])
        .unwrap();
    let r = s.execute("alignpoly", &json!({ "handle": h.hex(), "name": "Pl", "station": 50.0 })).unwrap();
    assert!(close(r["length"].as_f64().unwrap(), 200.0, 1e-9));
    assert!(close(r["endStation"].as_f64().unwrap(), 250.0, 1e-9));
    let x = s.doc().unwrap().entity(h).unwrap().common.xdata.clone();
    assert!(x.iter().any(|t| t.value == "keep me") && x.iter().any(|t| t.value == align::APP));
    // Doing it again replaces, never duplicates, this application's data.
    s.execute("alignpoly", &json!({ "handle": h.hex() })).unwrap();
    let x = s.doc().unwrap().entity(h).unwrap().common.xdata.clone();
    assert_eq!(x.iter().filter(|t| t.code == 1001 && t.value == align::APP).count(), 1);
    // Something that is not a polyline is refused.
    s.execute("circle", &json!({ "center": [0, 0], "radius": 5 })).unwrap();
    let c = s.doc().unwrap().model.iter().last().unwrap().handle;
    assert!(s.execute("alignpoly", &json!({ "handle": c.hex() })).is_err());
    assert!(s.execute("alignstations", &json!({ "handle": c.hex() })).is_err());
}

#[test]
fn landxml_goes_out_and_comes_back() {
    let mut s = session_with_surface();
    s.execute("point", &json!({ "at": [5, 6] })).unwrap();
    let h = road(&mut s);
    s.execute("profileset", &json!({ "handle": h, "pvis": [[1000, 10], [1200, 12], [1300, 11]] })).unwrap();
    let out = s.execute("landxmlout", &json!({})).unwrap();
    assert_eq!((out["points"].as_u64(), out["surfaces"].as_u64(), out["alignments"].as_u64()), (Some(1), Some(1), Some(1)));
    let data = out["data"].as_str().unwrap().to_string();
    let mut t = Session::new();
    let r = t.execute("landxmlin", &json!({ "data": data })).unwrap();
    assert_eq!(r["points"], 1);
    assert_eq!(r["profiles"], 1);
    assert!(r["warnings"].as_array().unwrap().is_empty(), "{r}");
    let faces = t.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Face3d(_))).count();
    assert_eq!(faces, 32);
    // The imported alignment is the same road: same stations, same points.
    let h2 = t.doc().unwrap().model.iter().find(|e| e.common.layer == "C-ROAD-CNTR").unwrap().handle.hex();
    let a = s.execute("alignlocate", &json!({ "handle": h, "station": 1180.0 })).unwrap();
    let b = t.execute("alignlocate", &json!({ "handle": h2, "station": 1180.0 })).unwrap();
    assert!(close(a["point"][0].as_f64().unwrap(), b["point"][0].as_f64().unwrap(), 5e-3));
    assert!(close(a["point"][1].as_f64().unwrap(), b["point"][1].as_f64().unwrap(), 5e-3));
    let z = t.execute("profileelev", &json!({ "handle": h2, "station": 1100.0 })).unwrap();
    assert!(close(z["elevation"].as_f64().unwrap(), 11.0, 1e-9));
    // Not LandXML, and not text at all.
    assert!(t.execute("landxmlin", &json!({ "data": "PGZvby8+" })).is_err());
    assert!(t.execute("landxmlin", &json!({ "data": "////" })).is_err());
    assert!(t.execute("landxmlin", &json!({})).is_err());
}

#[test]
fn hostile_parameters_never_panic() {
    let junk = [
        json!(null),
        json!({}),
        json!({ "handle": "ZZZZ" }),
        json!({ "handle": 1e300, "station": f64::MAX }),
        json!({ "points": [[1e308, 1e308, 1e308], [-1e308, 0, 0], [0, 1e308, 0], [1e-320, 1e-320, 1e-320]] }),
        json!({ "pis": [[0, 0], [1e300, 0, 1e300, 1e300], [0, 1e300]] }),
        json!({ "pis": [[0, 0], [10, 0, 5, 5], [10, 10], [0, 10, 3, 1e-300], [0, 0]] }),
        json!({ "interval": 1e-300, "step": 1e-300, "cell": 1e-300, "datum": f64::MAX }),
        json!({ "pvis": [[1e308, 1e308], [-1e308, 0]] }),
        json!({ "data": "A".repeat(100) }),
        json!({ "station": "x", "offset": [], "at": {}, "layer": 5 }),
    ];
    for cmd in [
        "surfcreate",
        "surfcontour",
        "surfelev",
        "surfvolume",
        "alignpi",
        "alignpoly",
        "alignstations",
        "alignlocate",
        "profileset",
        "profileelev",
        "profileground",
        "crosssection",
        "landxmlin",
        "landxmlout",
    ] {
        let mut s = session_with_surface();
        road(&mut s);
        for j in &junk {
            let _ = s.execute(cmd, j);
        }
    }
}

fn b64(text: &str) -> String {
    crate::cmd::file::base64_encode(text.as_bytes())
}

fn point_layers(s: &Session) -> Vec<String> {
    s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Point(_))).map(|e| e.common.layer.clone()).collect()
}

#[test]
fn survey_points_are_imported_with_their_numbers_and_exported_back() {
    let mut s = Session::new();
    let csv = "Point,Northing,Easting,Elevation,Description\n1,5000.5,2000.25,101.2,TREE\n2,5010,2005,100.9,\"EDGE, PAVED\"\n";
    let r = s.execute("ptsin", &json!({ "data": b64(csv) })).unwrap();
    assert_eq!(r["points"], 2);
    assert_eq!(r["format"], "PNEZD");
    assert_eq!(r["delimiter"], "comma");
    let first = s.doc().unwrap().model.iter().find_map(|e| if let EntityKind::Point(p) = &e.kind { Some(p.p) } else { None }).unwrap();
    assert_eq!(first, forja_geom::Vec3::new(2000.25, 5000.5, 101.2), "easting is X, northing is Y");
    let out = s.execute("ptsout", &json!({})).unwrap();
    let text = String::from_utf8(crate::cmd::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(text, "1,5000.5,2000.25,101.2,TREE\n2,5010,2005,100.9,\"EDGE, PAVED\"\n");
    // A different order and delimiter on the way out.
    let out = s.execute("ptsout", &json!({ "format": "PENZ", "delimiter": "tab", "decimals": 1 })).unwrap();
    let text = String::from_utf8(crate::cmd::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(text, "1\t2000.2\t5000.5\t101.2\n2\t2005\t5010\t100.9\n");
}

#[test]
fn survey_numbers_and_descriptions_survive_a_dxf_round_trip() {
    let mut s = Session::new();
    s.execute("ptsin", &json!({ "data": b64("7 100 200 5 LAMP POST\n8 101 201 6 KERB\n") })).unwrap();
    let bytes = forja_io::write(s.doc().unwrap(), "p.dxf").unwrap();
    let mut t = Session::new();
    *t.doc_mut().unwrap() = forja_io::read(&bytes, "p.dxf").unwrap();
    let out = t.execute("ptsout", &json!({})).unwrap();
    let text = String::from_utf8(crate::cmd::file::base64_decode(out["data"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(text, "7,100,200,5,LAMP POST\n8,101,201,6,KERB\n");
}

#[test]
fn survey_import_can_split_layers_by_code_and_label_the_points() {
    let mut s = Session::new();
    let r = s.execute("ptsin", &json!({ "data": b64("1,10,20,3,TREE\n2,11,21,4,TREE\n3,12,22,5,\n"), "layerByCode": true, "labels": true })).unwrap();
    assert_eq!(r["points"], 3);
    let mut layers = point_layers(&s);
    layers.sort();
    assert_eq!(layers, ["C-TOPO-PNTS", "C-TOPO-PNTS-TREE", "C-TOPO-PNTS-TREE"]);
    // Numbered points with a description get three label rows; the third has two.
    let texts = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Text(_))).count();
    assert_eq!(texts, 3 + 3 + 2);
    // Only the points on one layer, or only the selection, are exported.
    let out = s.execute("ptsout", &json!({ "layer": "C-TOPO-PNTS-TREE" })).unwrap();
    assert_eq!(out["points"], 2);
}

#[test]
fn survey_commands_refuse_bad_input_without_changing_the_drawing() {
    let mut s = Session::new();
    for p in [
        json!({}),
        json!({ "data": "////" }),
        json!({ "data": b64("") }),
        json!({ "data": b64("a,b,c\nd,e,f\n") }),
        json!({ "data": b64("1,2,3\n"), "format": "PNN" }),
        json!({ "data": b64("1,2,3\n"), "delimiter": "pipe" }),
        json!({ "data": b64("1,2,3\n"), "layer": "bad/layer" }),
        json!({ "data": b64("1,2,3\n"), "textHeight": -1 }),
    ] {
        assert!(s.execute("ptsin", &p).is_err(), "{p}");
    }
    assert!(point_layers(&s).is_empty());
    assert!(s.execute("ptsout", &json!({})).is_err(), "nothing to export");
    s.execute("ptsin", &json!({ "data": b64("1 2 3\n") })).unwrap();
    assert!(s.execute("ptsout", &json!({ "decimals": 99 })).is_err());
    assert!(s.execute("ptsout", &json!({ "format": "Q" })).is_err());
    assert!(s.execute("ptsout", &json!({ "layer": "NOPE" })).is_err());
}

#[test]
fn survey_points_feed_a_surface() {
    let mut s = Session::new();
    let mut text = String::new();
    for i in 0..=4 {
        for j in 0..=4 {
            text.push_str(&format!("{},{},{},{}\n", i * 5 + j, j * 50, i * 50, 100 + i + j));
        }
    }
    s.execute("ptsin", &json!({ "data": b64(&text), "format": "PNEZ" })).unwrap();
    let all: Vec<_> = s.doc().unwrap().model.iter().map(|e| e.handle).collect();
    s.set_selection(all);
    let r = s.execute("surfcreate", &json!({})).unwrap();
    assert_eq!(r["points"], 25);
}

#[test]
fn survey_labels_size_themselves_to_the_survey_unless_told() {
    let height =
        |s: &Session| s.doc().unwrap().model.iter().find_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.height) } else { None }).unwrap();
    let mut s = Session::new();
    s.execute("ptsin", &json!({ "data": b64("1,0,0,5\n2,0,1200,6\n"), "labels": true })).unwrap();
    assert!(close(height(&s), 10.0, 1e-9), "1200 wide: {}", height(&s));
    let mut s = Session::new();
    s.execute("ptsin", &json!({ "data": b64("1,0,0,5\n"), "labels": true })).unwrap();
    assert!(close(height(&s), 2.5, 1e-9), "one point has no extent");
    let mut s = Session::new();
    s.execute("ptsin", &json!({ "data": b64("1,0,0,5\n2,0,1200,6\n"), "labels": true, "textHeight": 3 })).unwrap();
    assert!(close(height(&s), 3.0, 1e-9));
}
