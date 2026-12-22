//! Whole drawings, made only with the tools a model has.

use forja_agent::Cad;
use forja_engine::Session;
use nodalia_assistant::{Host, Lang, ToolOutput};
use serde_json::{Value, json};

fn call(s: &mut Session, tool: &str, input: Value) -> Value {
    rich(s, tool, input).value
}

fn rich(s: &mut Session, tool: &str, input: Value) -> ToolOutput {
    Cad::new(s, Lang::English).call_rich(tool, &input).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

/// Keep a picture (base64 PNG) to look at when `FORJA_SHOWCASE_DIR` is set.
fn picture(s: &mut Session, name: &str, input: Value) {
    let out = rich(s, "view_drawing", input);
    assert_eq!(out.images.len(), 1);
    if let Some(dir) = std::env::var_os("FORJA_SHOWCASE_DIR") {
        let path = std::path::Path::new(&dir).join(format!("{name}.b64"));
        std::fs::write(path, &out.images[0].data).unwrap();
    }
}

fn blank() -> Session {
    let mut s = Session::default();
    s.new_drawing(true);
    s
}

fn findings(s: &mut Session) -> Vec<String> {
    let v = call(s, "review_drawing", json!({}));
    v["findings"].as_array().unwrap().iter().map(|f| f["message"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_flat_from_nothing_to_its_sheet() {
    let mut s = blank();
    let set = call(
        &mut s,
        "set_up_drawing",
        json!({"units": "m", "scale": "1:50", "dimension_ends": "ticks", "layers": [
            {"name": "MUROS", "color": "white", "lineweight": 0.5}, {"name": "PUERTAS", "color": "cyan", "lineweight": 0.25},
            {"name": "VENTANAS", "color": "blue", "lineweight": 0.25}, {"name": "MOBILIARIO", "color": 8, "lineweight": 0.18},
            {"name": "COTAS", "color": "red", "lineweight": 0.18}, {"name": "TEXTOS", "color": "white"},
            {"name": "EJES", "color": "red", "linetype": "CENTER", "lineweight": 0.18}]}),
    );
    assert!(set["textHeights"].is_object(), "{set}");
    let drawn = call(
        &mut s,
        "draw",
        json!({"layer": "MUROS", "items": [
            {"type": "wall", "id": "out", "path": [[2,0],[9,0],[9,7],[0,7],[0,0],[2,0]], "thickness": 0.3, "height": 2.7},
            {"type": "wall", "id": "mid", "path": [[5.4,0.15],[5.4,6.85]], "thickness": 0.1, "height": 2.7},
            {"type": "wall", "id": "bed", "path": [[5.45,3.5],[8.85,3.5]], "thickness": 0.1, "height": 2.7},
            {"type": "door", "wall": "@out", "offset": 0, "width": 0.9, "height": 2.1, "layer": "PUERTAS"},
            {"type": "door", "wall": "@mid", "offset": 2.2, "width": 0.8, "height": 2.1, "swing": "right", "layer": "PUERTAS"},
            {"type": "door", "wall": "@mid", "offset": 4.4, "width": 0.8, "height": 2.1, "swing": "right", "layer": "PUERTAS"},
            {"type": "window", "wall": "@out", "at": [9, 2.4], "width": 1.4, "height": 1.2, "sill": 0.9, "layer": "VENTANAS"},
            {"type": "window", "wall": "@out", "at": [9, 5.9], "width": 1.4, "height": 1.2, "sill": 0.9, "layer": "VENTANAS"},
            {"type": "window", "wall": "@out", "at": [0, 4.5], "width": 2.0, "height": 1.2, "sill": 0.9, "layer": "VENTANAS"},
            {"type": "rectangle", "p1": [6.6, 0.3], "p2": [8.0, 2.2], "layer": "MOBILIARIO"},
            {"type": "rectangle", "p1": [6.6, 4.8], "p2": [8.0, 6.7], "layer": "MOBILIARIO"},
            {"type": "rectangle", "p1": [0.25, 1.0], "p2": [1.1, 3.0], "fillet": 0.1, "layer": "MOBILIARIO"},
            {"type": "note", "at": [2.4, 4.4], "text": "Salón-cocina\n34.50 m²", "width": 2.4, "layer": "TEXTOS"},
            {"type": "note", "at": [6.4, 2.9], "text": "Dormitorio 1", "width": 2.0, "layer": "TEXTOS"},
            {"type": "note", "at": [6.4, 4.5], "text": "Dormitorio 2", "width": 2.0, "layer": "TEXTOS"},
            {"type": "dimension", "p1": [-0.15, -0.15], "p2": [9.15, -0.15], "at": [4.5, -1.6], "layer": "COTAS"},
            {"type": "dimension", "p1": [0, -0.15], "p2": [5.4, -0.15], "at": [2.7, -1.0], "layer": "COTAS"},
            {"type": "dimension", "p1": [5.4, -0.15], "p2": [9, -0.15], "at": [7.2, -1.0], "layer": "COTAS"},
            {"type": "dimension", "p1": [-0.15, -0.15], "p2": [-0.15, 7.15], "at": [-1.0, 3.5], "layer": "COTAS"}
        ]}),
    );
    assert_eq!(drawn["drawn"].as_array().map_or(19, Vec::len), 19, "{drawn}");
    assert_eq!(findings(&mut s), Vec::<String>::new());
    picture(&mut s, "flat-model", json!({}));
    let sheet = call(
        &mut s,
        "make_sheet",
        json!({"name": "Planta", "paper": "A3", "scale": "1:50", "language": "es", "views": [{"title": "Planta baja"}],
               "title_block": {"project": "Vivienda", "title": "Planta acotada", "number": "A-01", "author": "Estudio", "date": "2026-12-22"}}),
    );
    assert!(sheet.to_string().contains("1:50"), "{sheet}");
    picture(&mut s, "flat-sheet", json!({"sheet": "Planta"}));

    // The whole job comes undone at once.
    let mut cad = Cad::new(&mut s, Lang::English);
    let steps = cad.undo_depth();
    assert_eq!(steps, 3, "one step for each call that changed something");
    cad.undo(steps).unwrap();
    let left = call(&mut s, "read_objects", json!({}));
    assert_eq!(left["count"], 0, "{left}");
}

#[test]
fn a_flange_in_plan_and_section() {
    let mut s = blank();
    call(
        &mut s,
        "set_up_drawing",
        json!({"units": "mm", "scale": "1:2", "layers": [
            {"name": "OUTLINE", "lineweight": 0.5}, {"name": "CENTER", "color": "red", "linetype": "CENTER", "lineweight": 0.18},
            {"name": "HATCH", "color": 8, "lineweight": 0.18}, {"name": "DIM", "color": "blue", "lineweight": 0.18}]}),
    );
    let mut items = vec![
        json!({"type": "circle", "id": "od", "center": [0,0], "radius": 82.5}),
        json!({"type": "circle", "id": "bore", "center": [0,0], "radius": 30.15}),
        json!({"type": "circle", "id": "pcd", "center": [0,0], "radius": 62.5, "layer": "CENTER"}),
        json!({"type": "line", "points": [[-92,0],[92,0]], "layer": "CENTER"}),
        json!({"type": "line", "points": [[0,-92],[0,92]], "layer": "CENTER"}),
    ];
    for k in 0..4 {
        let a = (45.0 + 90.0 * f64::from(k)).to_radians();
        items.push(json!({"type": "circle", "id": format!("h{k}"), "center": [62.5 * a.cos(), 62.5 * a.sin()], "radius": 9}));
    }
    items.extend([
        json!({"type": "polyline", "id": "top", "vertices": [[130,30.15],[148,30.15],[148,82.5],[130,82.5]], "closed": true}),
        json!({"type": "polyline", "id": "bottom", "vertices": [[130,-30.15],[148,-30.15],[148,-82.5],[130,-82.5]], "closed": true}),
        json!({"type": "line", "points": [[122,0],[156,0]], "layer": "CENTER"}),
        json!({"type": "hatch", "handles": ["@top", "@bottom"], "pattern": "ANSI31", "layer": "HATCH"}),
        json!({"type": "diameter", "handle": "@od", "at": [-75, 75], "layer": "DIM"}),
        json!({"type": "diameter", "handle": "@h0", "at": [80, 70], "layer": "DIM"}),
        json!({"type": "dimension", "p1": [130,-82.5], "p2": [148,-82.5], "at": [139,-100], "layer": "DIM"}),
        json!({"type": "dimension", "p1": [148,-82.5], "p2": [148,82.5], "at": [170,0], "layer": "DIM"}),
    ]);
    call(&mut s, "draw", json!({"layer": "OUTLINE", "items": items}));
    picture(&mut s, "flange-model", json!({}));
    assert_eq!(findings(&mut s), Vec::<String>::new());
    let texts = call(&mut s, "read_objects", json!({"what": "objects", "type": "Dimension"}));
    assert_eq!(texts["count"], 4, "{texts}");
    call(&mut s, "make_sheet", json!({"name": "Flange", "paper": "A3", "title_block": {"title": "Flange DN50 PN16"}}));
    picture(&mut s, "flange-sheet", json!({"sheet": "Flange"}));
}

#[test]
fn a_wrong_item_draws_nothing_and_says_which() {
    let mut s = blank();
    let mut cad = Cad::new(&mut s, Lang::English);
    let before = cad.undo_depth();
    let e = cad
        .call("draw", &json!({"items": [{"type": "circle", "center": [0,0], "radius": 5}, {"type": "circle", "center": [0,0], "radius": -1}]}))
        .unwrap_err();
    assert!(e.contains('2'), "{e}");
    assert_eq!(cad.undo_depth(), before);
    assert_eq!(cad.call("read_objects", &json!({})).unwrap()["count"], 0);
}

#[test]
fn review_finds_what_is_wrong() {
    let mut s = blank();
    call(
        &mut s,
        "draw",
        json!({"items": [
            {"type": "circle", "center": [0,0], "radius": 50}, {"type": "circle", "center": [0,0], "radius": 50},
            {"type": "polyline", "vertices": [[100,0],[200,0],[200,100],[100,100],[100,0.4]]},
            {"type": "text", "at": [0,150], "text": "One over", "height": 5}, {"type": "text", "at": [3,151], "text": "the other", "height": 5},
            {"type": "text", "at": [0,-80], "text": "tiny", "height": 0.05},
            {"type": "dimension", "p1": [100,0], "p2": [200,0], "at": [150,-20], "text": "120"}
        ]}),
    );
    let v = call(&mut s, "review_drawing", json!({}));
    let kinds: Vec<&str> = v["findings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
    for k in ["duplicate", "openOutline", "textOverlap", "smallText", "dimensionText"] {
        assert!(kinds.contains(&k), "{k} missing: {v}");
    }
}

#[test]
fn every_tool_survives_any_input() {
    let mut s = blank();
    let mut cad = Cad::new(&mut s, Lang::Spanish);
    let names: Vec<String> = cad.tools().into_iter().map(|t| t.name).collect();
    assert!(names.len() > 8);
    let odd = [
        json!(null),
        json!([]),
        json!({}),
        json!({"items": [null, 3, {"type": 7}, {"type": "wall", "wall": "@x"}], "name": "\u{0}", "scale": "0:0", "window": [[1e308, 0], [0, 0]]}),
        json!({"items": [{"type": "line", "points": [[1e308, 1e308], [-1e308, -1e308]]}], "scale": "1:1e-300", "units": "mm", "name": "x", "views": [{"window": [[0,0],[0,0]]}]}),
        json!({"command": "open", "params": {"path": "/etc/passwd"}, "steps": [{"command": "quit"}], "limit": -4, "size": 1e18}),
    ];
    for n in &names {
        for v in &odd {
            let _ = cad.call_rich(n, v);
            let _ = cad.describe(n, v);
        }
    }
}

#[test]
fn from_home_an_agent_is_told_to_start_a_drawing_and_can() {
    let mut s = Session::empty();
    assert_eq!(Cad::new(&mut s, Lang::English).context().unwrap()["open"], false);
    for tool in ["draw", "set_up_drawing", "view_drawing", "read_objects", "run_command"] {
        let refused = Cad::new(&mut s, Lang::English).call_rich(tool, &json!({})).unwrap_err();
        assert!(refused.contains("new_drawing"), "{tool}: {refused}");
    }
    call(&mut s, "new_drawing", json!({"units": "mm"}));
    assert_eq!(s.docs.len(), 1);
}
