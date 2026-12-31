// SPDX-License-Identifier: MIT OR Apache-2.0
use forja_geom::Vec2;
use serde_json::json;

use super::*;

fn answer(s: &mut Session, name: &str, inputs: &[Input]) -> String {
    let before = s.log.len();
    s.start(name).unwrap();
    for i in inputs {
        assert!(s.running.is_some(), "{name} ended before {i:?}: {:?}", s.log);
        s.input(i.clone()).unwrap_or_else(|e| panic!("{name} at {i:?}: {e}"));
    }
    assert!(s.running.is_none(), "{name} still asks {:?}", s.current_prompt().map(|p| p.display()));
    s.log[before..].join("\n")
}

/// The answer is refused: the command says why and keeps asking the same.
fn refused(s: &mut Session, i: Input, why: &str) {
    let asked = s.current_prompt().map(|p| p.message);
    s.input(i.clone()).unwrap();
    assert!(s.log.last().is_some_and(|l| l.contains(why)), "{i:?}: {:?}", s.log.last());
    assert_eq!(s.current_prompt().map(|p| p.message), asked);
}

fn t(v: &str) -> Input {
    Input::Text(v.into())
}

fn at(x: f64, y: f64) -> Input {
    Input::Point(Vec2::new(x, y))
}

fn ground(s: &mut Session) {
    let mut pts = Vec::new();
    for i in 0..=12 {
        for j in 0..=8 {
            let (x, y) = (-60.0 + 20.0 * f64::from(i), -80.0 + 20.0 * f64::from(j));
            pts.push(json!([x, y, 100.0 + x * 0.02 + y * 0.01]));
        }
    }
    s.execute("surfcreate", &json!({ "points": pts })).unwrap();
}

fn on_layer(s: &Session, layer: &str) -> usize {
    s.doc().unwrap().model.iter().filter(|e| e.common.layer == layer).count()
}

/// Every civil command of the ribbon that needs an answer asks for it instead of failing.
#[test]
fn every_civil_tool_asks_for_what_it_needs() {
    for id in [
        "surfcreate",
        "surfcontour",
        "surfelev",
        "surfvolume",
        "alignpi",
        "alignpoly",
        "alignstations",
        "alignlocate",
        "designcheck",
        "profileset",
        "profileelev",
        "superelevation",
        "corridor",
        "corridorsections",
        "pipenet",
        "pipeanalyze",
        "pipesize",
        "pipeprofile",
    ] {
        assert!(crate::find_command(id).unwrap().interactive.is_some(), "{id}");
    }
}

#[test]
fn a_road_is_designed_by_answering() {
    let mut s = Session::new();
    ground(&mut s);
    // A corner of 90 degrees with 60 on each side takes a radius of 30, offered as 20.
    s.start("alignpi").unwrap();
    for p in [at(0.0, 0.0), at(60.0, 0.0), at(60.0, 60.0), Input::Enter] {
        s.input(p).unwrap();
    }
    assert_eq!(s.current_prompt().unwrap().default.as_deref(), Some("20"));
    s.input(Input::Enter).unwrap();
    assert!(s.running.is_none());
    // The only alignment answers by itself from here on.
    s.set_selection(Vec::new());
    let said = answer(&mut s, "profileset", &[t("0"), t("101"), t("50"), t("102"), t("20"), t("100"), t("101"), t("0"), Input::Enter]);
    assert!(said.contains("1 vertical curves"), "{said}");
    assert!(answer(&mut s, "profileelev", &[t("20")]).contains("Elevation 101.400, grade 2.00 %"));
    assert!(answer(&mut s, "alignlocate", &[at(30.0, -5.0), Input::Enter]).contains("Station 0+030.00, offset 5.000"));
    assert!(answer(&mut s, "superelevation", &[Input::Enter, t("7"), t("10")]).contains("1 curves"));
    answer(&mut s, "alignstations", &[t("25")]);
    assert!(on_layer(&s, "C-ROAD-TEXT") >= 10);
    let said = answer(&mut s, "corridor", &[Input::Enter, Input::Enter, t("1.5")]);
    assert!(said.contains("sections. Cut"), "{said}");
    assert_eq!(on_layer(&s, "C-ROAD-SHLD"), 2);
    let views = answer(&mut s, "corridorsections", &[Input::Enter, t("0"), Input::Enter, at(0.0, -300.0)]);
    assert!(views.contains("section views"), "{views}");
    assert!(answer(&mut s, "designcheck", &[Input::Enter, Input::Enter]).contains("meets the criteria"));
    assert!(answer(&mut s, "designcheck", &[t("50"), t("1%")]).contains("below the minimum 50"));
}

#[test]
fn a_surface_answers_its_questions() {
    let mut s = Session::new();
    ground(&mut s);
    let said = answer(&mut s, "surfcontour", &[Input::Enter]);
    assert!(said.contains("contour lines"), "{said}");
    let said = answer(&mut s, "surfelev", &[at(10.0, 10.0), at(5000.0, 0.0), Input::Enter]);
    assert!(said.contains("Elevation 100.300") && said.contains("outside the surface"), "{said}");
    // Levelling to the lowest point only cuts.
    assert!(answer(&mut s, "surfvolume", &[Input::Enter]).contains("fill 0.00"));
}

#[test]
fn a_pipe_network_is_drawn_analyzed_and_sized() {
    let mut s = Session::new();
    ground(&mut s);
    let said = answer(&mut s, "pipenet", &[at(100.0, 0.0), at(50.0, 0.0), at(0.0, 0.0), Input::Enter, t("0.15"), Input::Enter, t("2"), t("0.5")]);
    assert!(said.contains("Network 1: 3 structures and 2 pipes"), "{said}");
    s.set_selection(Vec::new());
    let said = answer(&mut s, "pipeanalyze", &[t("80")]);
    assert!(said.contains("P1: flow") && said.contains("P2: flow"), "{said}");
    assert!(answer(&mut s, "pipesize", &[t("80")]).contains("P2: 0.15 to"));
    let first = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Circle(_))).unwrap().handle;
    let pipe = s.doc().unwrap().model.iter().find(|e| e.common.layer == "C-STRM-PIPE").unwrap().handle;
    s.start("pipeprofile").unwrap();
    refused(&mut s, Input::Pick(vec![pipe]), "not a structure");
    s.input(Input::Pick(vec![first])).unwrap();
    s.input(at(0.0, -200.0)).unwrap();
    assert!(s.running.is_none() && s.log.iter().any(|l| l.contains("Profile through 3 structures")), "{:?}", s.log);
    // A second network takes the next free name, and then the commands ask which one.
    answer(&mut s, "pipenet", &[at(0.0, 50.0), at(50.0, 50.0), Input::Enter, Input::Enter, Input::Enter, Input::Enter, Input::Enter]);
    s.set_selection(Vec::new());
    assert!(answer(&mut s, "pipesize", &[Input::Pick(vec![first]), Input::Enter]).contains(':'));
}

/// What is missing is said before any question, and a refused answer is asked for again.
#[test]
fn missing_pieces_are_said_first_and_bad_answers_are_asked_again() {
    let mut s = Session::new();
    for (id, needs) in
        [("surfcontour", "surface"), ("surfelev", "surface"), ("surfvolume", "surface"), ("pipeanalyze", "network"), ("pipeprofile", "network")]
    {
        s.start(id).unwrap();
        assert!(s.log.last().is_some_and(|l| l.contains(needs)), "{id}: {:?}", s.log);
        assert!(s.running.is_none(), "{id}");
    }
    s.execute("alignpi", &json!({ "pis": [[0, 0], [60, 0], [60, 60]] })).unwrap();
    s.set_selection(Vec::new());
    s.start("corridor").unwrap();
    assert!(s.running.is_none() && s.log.last().is_some_and(|l| l.contains("no profile")), "{:?}", s.log);
    let count = s.doc().unwrap().model.len();
    s.start("alignpi").unwrap();
    for p in [at(0.0, 0.0), at(60.0, 0.0), at(60.0, 60.0), Input::Enter] {
        s.input(p).unwrap();
    }
    refused(&mut s, t("-5"), "zero or more");
    refused(&mut s, t("abc"), "Requires a number");
    refused(&mut s, t("5000"), "overlap");
    assert_eq!(s.doc().unwrap().model.len(), count);
    s.input(t("10")).unwrap();
    assert!(s.running.is_none());
    assert_eq!(s.doc().unwrap().model.len(), count + 1);
    s.start("alignpi").unwrap();
    s.cancel();
    assert!(s.running.is_none());
}

#[test]
fn round_numbers_are_offered() {
    assert_eq!([round_down(37.0), round_down(0.99), round_down(5.0), round_down(-1.0), round_down(f64::NAN)], [20.0, 0.5, 5.0, 0.0, 0.0]);
    assert_eq!([tidy(3.5), tidy(-0.0), tidy(20.0)], ["3.5", "0", "20"]);
}
