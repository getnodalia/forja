//! DIM, the smart dimensioning command, typed at the command line.

use forja_doc::{DimKind, Dimension, EntityKind, Handle};
use forja_engine::Session;
use forja_engine::geom::Vec2;
use serde_json::json;

fn type_lines(s: &mut Session, lines: &[&str]) {
    for l in lines {
        s.cmdline(l).unwrap();
    }
}

fn dims(s: &Session) -> Vec<(Handle, Dimension)> {
    s.doc().unwrap().model.iter().filter_map(|e| if let EntityKind::Dimension(d) = &e.kind { Some((e.handle, d.clone())) } else { None }).collect()
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) {
    s.execute("line", &json!({"points": [a, b]})).unwrap();
}

#[track_caller]
fn assert_prompt(s: &Session, part: &str) {
    assert!(s.prompt_text().contains(part), "prompt: {:?}, log: {:?}", s.prompt_text(), s.log);
}

#[test]
fn two_points_make_a_linear_dimension_and_dim_keeps_asking() {
    let mut s = Session::new();
    s.cmdline("dim").unwrap();
    assert_prompt(&s, "Select objects or specify first extension line origin");
    for keyword in ["Angular", "Baseline", "Continue", "Ordinate", "aliGn", "Distribute", "Layer", "Undo"] {
        assert_prompt(&s, keyword);
    }
    type_lines(&mut s, &["0,0"]);
    assert_prompt(&s, "Specify second extension line origin");
    type_lines(&mut s, &["10,0", "5,3"]);
    assert_prompt(&s, "Select objects or specify first extension line origin");
    type_lines(&mut s, &["20,0", "20,8", "24,4", ""]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let d = dims(&s);
    assert_eq!(d.len(), 2);
    assert!((d[0].1.measurement - 10.0).abs() < 1e-9);
    assert!(matches!(d[0].1.kind, DimKind::Linear { rotation } if rotation.abs() < 1e-9));
    assert!((d[1].1.measurement - 8.0).abs() < 1e-9);
    // The whole command is one undo step.
    s.undo().unwrap();
    assert!(dims(&s).is_empty());
}

#[test]
fn undo_removes_the_last_dimension_of_the_command() {
    let mut s = Session::new();
    type_lines(&mut s, &["dim", "0,0", "10,0", "5,3", "0,20", "10,20", "5,23", "u"]);
    assert_eq!(dims(&s).len(), 1);
    assert!(dims(&s)[0].1.p13.y.abs() < 1e-9);
    type_lines(&mut s, &["u", "u", ""]);
    assert!(dims(&s).is_empty());
    assert!(s.log.iter().any(|l| l.contains("Nothing to undo")), "{:?}", s.log);
}

#[test]
fn a_picked_line_is_dimensioned_aligned_or_along_an_axis() {
    let mut s = Session::new();
    line(&mut s, [0.0, 0.0], [8.0, 6.0]);
    // Inside the line's extents: aligned, the line's length.
    type_lines(&mut s, &["dim", "4,3"]);
    assert_prompt(&s, "Specify dimension line location or second line for angle");
    type_lines(&mut s, &["1,5"]);
    // Above them: the horizontal extent. Beside them: the vertical one.
    type_lines(&mut s, &["4,3", "4,12", "4,3", "14,3", ""]);
    let d = dims(&s);
    assert_eq!(d.len(), 3, "{:?}", s.log);
    assert_eq!(d[0].1.kind, DimKind::Aligned);
    assert!((d[0].1.measurement - 10.0).abs() < 1e-9);
    assert!((d[1].1.measurement - 8.0).abs() < 1e-9);
    assert!((d[2].1.measurement - 6.0).abs() < 1e-9);
}

#[test]
fn a_second_line_makes_an_angular_dimension() {
    let mut s = Session::new();
    line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    line(&mut s, [0.0, 0.0], [0.0, 10.0]);
    type_lines(&mut s, &["dim", "5,0", "0,5"]);
    assert_prompt(&s, "Specify dimension arc line location");
    type_lines(&mut s, &["3,3", ""]);
    let d = dims(&s);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].1.kind, DimKind::Angular);
    assert!((d[0].1.measurement - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{}", d[0].1.measurement);
}

#[test]
fn circles_take_a_diameter_and_arcs_a_radius_unless_told_otherwise() {
    let mut s = Session::new();
    s.execute("circle", &json!({"center": [0, 0], "radius": 5})).unwrap();
    s.execute("arc", &json!({"center": [30, 0], "radius": 4, "start": 0, "end": 90})).unwrap();
    let on_arc = "32.8284271247,2.8284271247";
    type_lines(&mut s, &["dim", "5,0"]);
    assert_prompt(&s, "Specify diameter dimension location");
    type_lines(&mut s, &["9,9", "-5,0", "r"]);
    assert_prompt(&s, "Specify radius dimension location");
    type_lines(&mut s, &["-9,9", on_arc]);
    assert_prompt(&s, "Specify radius dimension location");
    type_lines(&mut s, &["36,-6", on_arc, "d", "25,-6", ""]);
    let d = dims(&s);
    let kinds: Vec<_> = d.iter().map(|(_, d)| (d.kind, d.measurement)).collect();
    assert_eq!(kinds.len(), 4, "{:?}", s.log);
    for ((kind, value), (want, size)) in
        kinds.iter().zip([(DimKind::Diameter, 10.0), (DimKind::Radius, 5.0), (DimKind::Radius, 4.0), (DimKind::Diameter, 8.0)])
    {
        assert_eq!(*kind, want);
        assert!((value - size).abs() < 1e-6, "{kinds:?}");
    }
}

#[test]
fn an_arc_can_be_dimensioned_by_length_or_angle() {
    let mut s = Session::new();
    s.execute("arc", &json!({"center": [0, 0], "radius": 4, "start": 0, "end": 90})).unwrap();
    let on_arc = "2.8284271247,2.8284271247";
    type_lines(&mut s, &["dim", on_arc, "l", "6,6", on_arc, "n", "6,6", ""]);
    let d = dims(&s);
    assert_eq!(d.len(), 2, "{:?}", s.log);
    assert_eq!(d[0].1.kind, DimKind::ArcLength);
    assert!((d[0].1.measurement - 2.0 * std::f64::consts::PI).abs() < 1e-6, "{}", d[0].1.measurement);
    assert!(matches!(d[1].1.kind, DimKind::Angular3P));
}

#[test]
fn the_angular_ordinate_and_continue_options_run_and_come_back() {
    let mut s = Session::new();
    // Angular by three points, after Enter at its first prompt.
    type_lines(&mut s, &["dim", "a", "", "0,0", "10,0", "0,10", "3,3"]);
    assert_prompt(&s, "Select objects or specify first extension line origin");
    type_lines(&mut s, &["o", "20,0", "20,8"]);
    assert_prompt(&s, "Select objects or specify first extension line origin");
    type_lines(&mut s, &["40,0", "50,0", "45,3", "c", "65,0"]);
    // Continue asks for more points until Enter twice (Select, then nothing).
    assert_prompt(&s, "Specify a second extension line origin");
    type_lines(&mut s, &["", ""]);
    assert_prompt(&s, "Select objects or specify first extension line origin");
    type_lines(&mut s, &[""]);
    assert!(s.running.is_none());
    let d = dims(&s);
    assert_eq!(d.len(), 4, "{:?}", s.log);
    assert!(matches!(d[0].1.kind, DimKind::Angular3P));
    assert!(matches!(d[1].1.kind, DimKind::Ordinate { .. }));
    assert!((d[3].1.measurement - 15.0).abs() < 1e-9);
}

#[test]
fn align_puts_dimension_lines_on_the_base_line() {
    let mut s = Session::new();
    type_lines(&mut s, &["dim", "0,0", "10,0", "5,3", "12,0", "20,0", "16,7", "g"]);
    assert_prompt(&s, "Select base dimension");
    type_lines(&mut s, &["5,3"]);
    assert_prompt(&s, "Select dimensions to align");
    type_lines(&mut s, &["16,7", "", ""]);
    let d = dims(&s);
    assert!((d[1].1.defpt.y - 3.0).abs() < 1e-9, "{:?} {:?}", d[1].1.defpt, s.log);
    assert!(s.running.is_none(), "{}", s.prompt_text());
}

#[test]
fn distribute_spaces_dimension_lines_evenly_or_by_an_offset() {
    let mut s = Session::new();
    type_lines(&mut s, &["dim", "0,0", "10,0", "5,2", "0,0", "10,0", "5,3", "0,0", "10,0", "5,10", "d"]);
    assert_prompt(&s, "Equal/Offset");
    type_lines(&mut s, &["e"]);
    assert_prompt(&s, "Select dimensions to distribute");
    type_lines(&mut s, &["5,2", "5,3", "5,10", ""]);
    let d = dims(&s);
    let mut ys: Vec<f64> = d.iter().map(|(_, d)| d.defpt.y).collect();
    ys.sort_by(f64::total_cmp);
    assert!((ys[1] - 6.0).abs() < 1e-9, "{ys:?} {:?}", s.log);

    type_lines(&mut s, &["d", "o"]);
    assert_prompt(&s, "Select base dimension");
    type_lines(&mut s, &["5,2", "5,6", "5,10", "", "1.5", ""]);
    let mut ys: Vec<f64> = dims(&s).iter().map(|(_, d)| d.defpt.y).collect();
    ys.sort_by(f64::total_cmp);
    assert!((ys[1] - 3.5).abs() < 1e-9 && (ys[2] - 5.0).abs() < 1e-9, "{ys:?} {:?}", s.log);
    assert!(s.running.is_none(), "{}", s.prompt_text());
}

#[test]
fn layer_puts_new_dimensions_on_it() {
    let mut s = Session::new();
    s.execute("layer.new", &json!({"name": "Cotas"})).unwrap();
    type_lines(&mut s, &["dim", "l"]);
    assert_prompt(&s, "Enter dimension layer name");
    type_lines(&mut s, &["nope"]);
    assert!(s.log.iter().any(|l| l.contains("Cannot find layer")), "{:?}", s.log);
    type_lines(&mut s, &["l", "cotas", "0,0", "10,0", "5,3", ""]);
    let layer = |s: &Session, i: usize| {
        let h = dims(s)[i].0;
        s.doc().unwrap().entity(h).unwrap().common.layer.clone()
    };
    assert_eq!(layer(&s, 0), "Cotas");
    // It stays (DIMLAYER), for the other dimension commands too, until `.` sets it back.
    type_lines(&mut s, &["dimlinear 0,10 10,10 5,13"]);
    assert_eq!(layer(&s, 1), "Cotas");
    type_lines(&mut s, &["dim", "l", ".", "0,20", "10,20", "5,23", ""]);
    assert_eq!(layer(&s, 2), "0");
}

#[test]
fn a_picked_dimension_is_moved() {
    let mut s = Session::new();
    type_lines(&mut s, &["dim", "0,0", "10,0", "5,3", "5,3"]);
    assert_prompt(&s, "Specify new location for dimension text");
    type_lines(&mut s, &["5,6", ""]);
    let d = dims(&s);
    assert_eq!(d.len(), 1, "{:?}", s.log);
    assert!((d[0].1.defpt.y - 6.0).abs() < 1e-9, "{:?}", d[0].1.defpt);
}

#[test]
fn an_endpoint_is_an_origin_not_a_picked_line() {
    let mut s = Session::new();
    line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    type_lines(&mut s, &["dim", "10,0"]);
    assert_prompt(&s, "Specify second extension line origin");
    type_lines(&mut s, &["10,5", "14,2", ""]);
    let d = dims(&s);
    assert!(d[0].1.p13.xy().near(Vec2::new(10.0, 0.0), 1e-9));
    assert!((d[0].1.measurement - 5.0).abs() < 1e-9);
}

#[test]
fn dimcontinue_select_picks_the_end_to_continue_from() {
    let mut s = Session::new();
    type_lines(&mut s, &["dimlinear 0,0 10,0 5,3", "dimlinear 100,0 110,0 105,3", "dimcontinue", ""]);
    assert_prompt(&s, "Select continued dimension");
    // Picked near its left end: the chain goes on from that extension line.
    type_lines(&mut s, &["1,3", "-5,0", "", ""]);
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let d = dims(&s);
    assert_eq!(d.len(), 3, "{:?}", s.log);
    assert!(d[2].1.p13.xy().near(Vec2::new(0.0, 0.0), 1e-9), "{:?}", d[2].1.p13);
    assert!(d[2].1.p14.xy().near(Vec2::new(-5.0, 0.0), 1e-9));
}

#[test]
fn junk_answers_re_prompt() {
    let mut s = Session::new();
    for l in ["dim", "x", "1e999,0", "a", "nan", "\u{3b8}", "", "c", "b", "g", "", "d", "junk", "", "l", "", "u"] {
        s.cmdline(l).unwrap();
    }
    s.cancel();
    assert!(s.running.is_none());
}
