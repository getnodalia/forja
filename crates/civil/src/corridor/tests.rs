// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;
use crate::alignment::{Element, PiPoint};
use crate::profile::{Pvi, VCurve};
use crate::tin::TinOptions;
use crate::volume::volume_between;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn straight(len: f64) -> Alignment {
    Alignment::new("L", 0.0, vec![Element::Line { a: v(0.0, 0.0), b: v(len, 0.0) }]).unwrap()
}

fn flat_profile(z: f64, len: f64) -> Profile {
    Profile::new("P", vec![Pvi { station: 0.0, elevation: z, curve: VCurve::None }, Pvi { station: len, elevation: z, curve: VCurve::None }]).unwrap()
}

/// A rectangle of ground, `z = base + cross * y`.
fn ground(x0: f64, x1: f64, y0: f64, y1: f64, base: f64, cross: f64) -> Tin {
    let pts: Vec<Vec3> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().map(|&(x, y)| Vec3::new(x, y, base + cross * y)).collect();
    Tin::build(&pts, &TinOptions::default()).unwrap()
}

fn lane(code: &str, width: f64, slope: f64, follow: bool) -> Sub {
    Sub::Slope { code: code.into(), width, slope, follow }
}

fn day(cut: f64, fill: f64) -> Sub {
    Sub::Daylight(DaylightSpec { code: "DAY".into(), cut, fill, max_width: 60.0 })
}

fn road(follow: bool, cut: f64, fill: f64) -> Assembly {
    let side = vec![lane("LANE", 3.5, -0.02, follow), day(cut, fill)];
    Assembly::new("road", side.clone(), side).unwrap()
}

#[test]
fn a_road_on_flat_ground_has_the_trapezoid_fill_of_a_textbook() {
    let (a, p) = (straight(100.0), flat_profile(1.0, 100.0));
    let g = ground(-50.0, 150.0, -50.0, 50.0, 0.0, 0.0);
    let c = build(&a, &p, &road(false, 2.0, 2.0), None, Some(&g), &Options { step: 25.0, ..Options::default() }).unwrap();
    assert_eq!(c.sections.len(), 5);
    let s = &c.sections[2];
    // Crown 1.000; lane edge 1 - 0.07 = 0.93; the fill slope falls 1 in 2 to the ground.
    let edge = 1.0 - 0.02 * 3.5;
    let reach = 3.5 + edge * 2.0;
    let codes: Vec<&str> = s.points.iter().map(|q| q.code.as_str()).collect();
    assert_eq!(codes, ["DAY", "LANE", "CL", "LANE", "DAY"]);
    assert!(close(s.points[4].offset, reach, 1e-6) && close(s.points[0].offset, -reach, 1e-6), "{:?}", s.points);
    assert!(close(s.points[4].z, 0.0, 1e-6));
    // Area: each side a lane trapezoid plus the slope triangle.
    let side = 3.5 * (1.0 + edge) / 2.0 + 0.5 * (edge * 2.0) * edge;
    assert!(close(s.fill, 2.0 * side, 1e-6) && s.cut == 0.0, "{} vs {}", s.fill, 2.0 * side);
    assert!(close(c.fill, 2.0 * side * 100.0, 1e-4), "{}", c.fill);
    assert_eq!(c.cut, 0.0);
    assert_eq!((s.left, s.right), (DaylightStatus::Found, DaylightStatus::Found));
    assert_eq!(c.incomplete, 0);
}

#[test]
fn a_road_in_a_trench_has_the_cut_area_and_cut_slopes() {
    let (a, p) = (straight(60.0), flat_profile(-1.0, 60.0));
    let g = ground(-50.0, 100.0, -50.0, 50.0, 0.0, 0.0);
    let c = build(&a, &p, &road(false, 2.0, 3.0), None, Some(&g), &Options { step: 20.0, ..Options::default() }).unwrap();
    let edge = -1.0 - 0.02 * 3.5;
    let depth = -edge;
    let side = 3.5 * ((1.0 + depth) / 2.0) + 0.5 * (depth * 2.0) * depth;
    let s = &c.sections[1];
    assert!(close(s.points[4].offset, 3.5 + depth * 2.0, 1e-6), "{:?}", s.points);
    assert!(close(s.cut, 2.0 * side, 1e-6) && s.fill == 0.0);
    assert!(close(c.cut, 2.0 * side * 60.0, 1e-4));
}

#[test]
fn daylight_on_a_cross_fall_meets_the_ground_on_each_side() {
    // The ground falls to the right: z = 0.05 * y, and the right of a road heading +x is -y.
    let (a, p) = (straight(40.0), flat_profile(1.0, 40.0));
    let g = ground(-20.0, 60.0, -40.0, 40.0, 0.0, 0.05);
    let c = build(&a, &p, &road(false, 2.0, 2.0), None, Some(&g), &Options::default()).unwrap();
    let s = &c.sections[1];
    let edge = 1.0 - 0.07;
    // Right (y = -(3.5 + t)): edge - t/2 = -0.05 (3.5 + t).
    let t_right = (edge + 0.05 * 3.5) / (0.5 - 0.05);
    // Left (y = 3.5 + t): edge - t/2 = 0.05 (3.5 + t).
    let t_left = (edge - 0.05 * 3.5) / (0.5 + 0.05);
    assert!(close(s.points[4].offset, 3.5 + t_right, 1e-6), "{} vs {}", s.points[4].offset, 3.5 + t_right);
    assert!(close(s.points[0].offset, -(3.5 + t_left), 1e-6), "{} vs {}", s.points[0].offset, -(3.5 + t_left));
    // Every daylight point lies on the ground, whatever the section.
    for sec in &c.sections {
        for q in [&sec.points[0], &sec.points[4]] {
            let w = a.offset_point(sec.station, q.offset).unwrap();
            assert!(close(g.elevation(w).unwrap(), q.z, 1e-6));
        }
    }
}

#[test]
fn the_corridor_surface_agrees_with_the_end_area_volumes() {
    let (a, p) = (straight(100.0), flat_profile(1.0, 100.0));
    let g = ground(-60.0, 160.0, -60.0, 60.0, 0.0, 0.0);
    let c = build(&a, &p, &road(false, 2.0, 2.0), None, Some(&g), &Options::default()).unwrap();
    let top = c.surface(&a).unwrap();
    // A different method, on a different representation: a grid over the two surfaces.
    let v = volume_between(&g, &top, 0.1).unwrap();
    assert!((v.fill - c.fill).abs() / c.fill < 0.01, "grid {} vs end area {}", v.fill, c.fill);
    assert!(v.cut < 1e-6);
}

#[test]
fn volumes_between_sections_are_the_average_end_area_times_the_length() {
    // A profile rising 1 in 10 over flat ground: the fill grows along the road.
    let a = straight(100.0);
    let p = Profile::new(
        "P",
        vec![Pvi { station: 0.0, elevation: 0.5, curve: VCurve::None }, Pvi { station: 100.0, elevation: 10.5, curve: VCurve::None }],
    )
    .unwrap();
    let g = ground(-80.0, 180.0, -80.0, 80.0, 0.0, 0.0);
    let c = build(&a, &p, &road(false, 2.0, 2.0), None, Some(&g), &Options { step: 10.0, ..Options::default() }).unwrap();
    let total: f64 = c.volumes.iter().map(|s| s.fill).sum();
    assert!(close(total, c.fill, 1e-6));
    for (w, vs) in c.sections.windows(2).zip(&c.volumes) {
        assert!(close(vs.fill, (w[0].fill + w[1].fill) / 2.0 * (w[1].station - w[0].station), 1e-9));
    }
    // The area is quadratic in the height, and the average end area of a quadratic over-counts a
    // little: the exact integral is lower, and close.
    let exact: f64 = {
        let area = |h: f64| {
            let edge = h - 0.07;
            2.0 * (3.5 * (h + edge) / 2.0 + edge * edge)
        };
        (0..=10_000).map(|i| area(0.5 + 10.0 * (i as f64 + 0.5) / 10_001.0) * 100.0 / 10_001.0).sum()
    };
    assert!(c.fill >= exact && (c.fill - exact) / exact < 0.01, "{} vs exact {}", c.fill, exact);
}

#[test]
fn superelevation_follows_the_standard_transition_on_a_right_curve() {
    // East, then a right turn through a spiral-arc-spiral, then south-east.
    let al = Alignment::from_pis(
        "S",
        1000.0,
        &[
            PiPoint { p: v(0.0, 0.0), radius: 0.0, spiral: 0.0 },
            PiPoint { p: v(300.0, 0.0), radius: 200.0, spiral: 60.0 },
            PiPoint { p: v(500.0, -200.0), radius: 0.0, spiral: 0.0 },
        ],
    )
    .unwrap();
    let t = auto_super(&al, &SuperSettings { normal: 0.02, full: 0.06, runoff: None, tangent_fraction: 0.7, flat_radius: 1e9 }).unwrap();
    let e = t.entries();
    assert!(close(e[0].left, -0.02, 1e-12) && close(e[0].right, -0.02, 1e-12));
    let last = e.last().unwrap();
    assert!(close(last.left, -0.02, 1e-12) && close(last.right, -0.02, 1e-12) && close(last.station, al.end_station(), 1e-9));
    // The full slope holds on the arc: outside (left, on a right curve) rises, inside falls.
    let els = al.elements();
    let mut s = al.start_station;
    let mut arc = (0.0, 0.0);
    for el in els {
        if matches!(el, Element::Arc { .. }) {
            arc = (s, s + el.length());
        }
        s += el.length();
    }
    let mid = t.at((arc.0 + arc.1) / 2.0).unwrap();
    assert!(close(mid.0, 0.06, 1e-12) && close(mid.1, -0.06, 1e-12), "{mid:?}");
    // The spiral is the runoff: level outside lane at its start, full at the arc.
    let at_ts = t.at(arc.0 - 60.0).unwrap();
    assert!(close(at_ts.0, 0.0, 1e-9) && close(at_ts.1, -0.02, 1e-9), "{at_ts:?}");
    let at_sc = t.at(arc.0).unwrap();
    assert!(close(at_sc.0, 0.06, 1e-9) && close(at_sc.1, -0.06, 1e-9));
    // The inside lane stays at the normal slope until the outside lane has reached +normal.
    let cross = arc.0 - 60.0 + 60.0 * 0.02 / 0.06;
    let at_cross = t.at(cross).unwrap();
    assert!(close(at_cross.0, 0.02, 1e-9) && close(at_cross.1, -0.02, 1e-9), "{at_cross:?}");
    // Linear between entries.
    let half = t.at(arc.0 - 30.0).unwrap();
    assert!(half.0 > 0.0 && half.0 < 0.06 && half.1 <= -0.02 && half.1 > -0.06);
}

#[test]
fn a_left_curve_banks_the_other_way_and_a_curve_without_a_spiral_needs_a_runoff() {
    let al = Alignment::from_pis(
        "S",
        0.0,
        &[
            PiPoint { p: v(0.0, 0.0), radius: 0.0, spiral: 0.0 },
            PiPoint { p: v(300.0, 0.0), radius: 200.0, spiral: 0.0 },
            PiPoint { p: v(500.0, 200.0), radius: 0.0, spiral: 0.0 },
        ],
    )
    .unwrap();
    let mut set = SuperSettings { normal: 0.02, full: 0.06, runoff: None, tangent_fraction: 0.7, flat_radius: 1e9 };
    assert!(auto_super(&al, &set).is_err(), "no spiral and no runoff given");
    set.runoff = Some(40.0);
    let t = auto_super(&al, &set).unwrap();
    let mid = t.at(300.0 - 0.0).unwrap();
    // On a left curve the inside is the left: it falls, the right rises.
    assert!(mid.0 < 0.0 && mid.1 > 0.0, "{mid:?}");
    // 70 % of the runoff lies on the tangent: the outside lane is level 28 m before the curve starts.
    let tc = al.elements().iter().take_while(|e| !matches!(e, Element::Arc { .. })).map(Element::length).sum::<f64>();
    let flat = t.at(tc - 28.0).unwrap();
    assert!(close(flat.1, 0.0, 1e-9) && close(flat.0, -0.02, 1e-9), "{flat:?}");
    // A curve flatter than the limit keeps the crown.
    set.flat_radius = 150.0;
    let t = auto_super(&al, &set).unwrap();
    assert_eq!(t.entries().len(), 2);
}

#[test]
fn overlapping_transitions_and_bad_settings_are_refused() {
    let al = Alignment::from_pis(
        "S",
        0.0,
        &[
            PiPoint { p: v(0.0, 0.0), radius: 0.0, spiral: 0.0 },
            PiPoint { p: v(100.0, 0.0), radius: 80.0, spiral: 0.0 },
            PiPoint { p: v(180.0, 50.0), radius: 80.0, spiral: 0.0 },
            PiPoint { p: v(300.0, 0.0), radius: 0.0, spiral: 0.0 },
        ],
    )
    .unwrap();
    let set = SuperSettings { normal: 0.02, full: 0.06, runoff: Some(150.0), tangent_fraction: 0.7, flat_radius: 1e9 };
    assert!(auto_super(&al, &set).is_err());
    for bad in [
        SuperSettings { full: 0.01, ..set },
        SuperSettings { full: f64::NAN, ..set },
        SuperSettings { normal: -1.0, ..set },
        SuperSettings { tangent_fraction: 2.0, ..set },
        SuperSettings { runoff: Some(0.0), ..set },
    ] {
        assert!(auto_super(&al, &bad).is_err(), "{bad:?}");
    }
    assert!(SuperTable::new(vec![SuperEntry { station: 1.0, left: 0.0, right: 0.0 }, SuperEntry { station: 1.0, left: 0.0, right: 0.0 }]).is_err());
    assert!(SuperTable::new(vec![SuperEntry { station: 0.0, left: 2.0, right: 0.0 }]).is_err());
    assert!(SuperTable::new(Vec::new()).unwrap().at(5.0).is_none());
}

#[test]
fn lanes_that_follow_the_table_tilt_with_it_and_the_rest_do_not() {
    let (a, p) = (straight(100.0), flat_profile(10.0, 100.0));
    let table =
        SuperTable::new(vec![SuperEntry { station: 0.0, left: -0.02, right: -0.02 }, SuperEntry { station: 100.0, left: 0.06, right: -0.06 }])
            .unwrap();
    let sides = vec![lane("LANE", 3.5, -0.02, true), lane("SHLD", 2.0, -0.04, false)];
    let asm = Assembly::new("r", sides.clone(), sides).unwrap();
    let c = build(&a, &p, &asm, Some(&table), None, &Options { step: 50.0, ..Options::default() }).unwrap();
    let mid = &c.sections[1];
    assert!(close(mid.station, 50.0, 1e-9));
    // Halfway: left +0.02 going outward, right -0.04.
    let pt = |code: &str, off: f64| mid.points.iter().find(|q| q.code == code && (q.offset - off).abs() < 1e-9).unwrap().z;
    assert!(close(pt("LANE", -3.5), 10.0 + 0.02 * 3.5, 1e-9));
    assert!(close(pt("LANE", 3.5), 10.0 - 0.04 * 3.5, 1e-9));
    // The shoulder keeps its own slope.
    assert!(close(pt("SHLD", -5.5), 10.0 + 0.02 * 3.5 - 0.04 * 2.0, 1e-9));
    assert_eq!(c.cut + c.fill, 0.0, "with no ground there is no earthwork");
}

#[test]
fn sections_on_a_curve_sit_at_their_offsets_and_stations() {
    let al = Alignment::from_pis(
        "C",
        500.0,
        &[
            PiPoint { p: v(0.0, 0.0), radius: 0.0, spiral: 0.0 },
            PiPoint { p: v(200.0, 0.0), radius: 120.0, spiral: 40.0 },
            PiPoint { p: v(300.0, 150.0), radius: 0.0, spiral: 0.0 },
        ],
    )
    .unwrap();
    let p = flat_profile(5.0, 1.0e6);
    let p = Profile::new(
        "P",
        vec![Pvi { station: 400.0, elevation: 5.0, curve: VCurve::None }, Pvi { station: 5000.0, elevation: 5.0, curve: VCurve::None }],
    )
    .unwrap_or(p);
    let sides = vec![lane("LANE", 3.5, -0.02, false), lane("SHLD", 2.0, -0.04, false)];
    let asm = Assembly::new("r", sides.clone(), sides).unwrap();
    let c = build(&al, &p, &asm, None, None, &Options { step: 15.0, ..Options::default() }).unwrap();
    assert!(c.sections.len() > 10);
    // Section stations include every element boundary.
    let mut s = al.start_station;
    for e in al.elements() {
        assert!(c.sections.iter().any(|x| close(x.station, s, 1e-6)), "no section at {s}");
        s += e.length();
    }
    for sec in &c.sections {
        for q in &sec.points {
            let w = al.offset_point(sec.station, q.offset).unwrap();
            let so = al.station_offset(w).unwrap();
            assert!(close(so.offset, q.offset, 1e-6) && close(so.station, sec.station, 1e-6), "{so:?} vs {} {}", sec.station, q.offset);
        }
    }
}

#[test]
fn feature_lines_and_the_mesh_join_the_sections() {
    let (a, p) = (straight(100.0), flat_profile(2.0, 100.0));
    let sides = vec![lane("LANE", 3.5, -0.02, false), Sub::Step { code: "KERB".into(), dx: 0.0, dz: 0.15 }, lane("WALK", 2.0, 0.02, false)];
    let asm = Assembly::new("urban", sides.clone(), sides).unwrap();
    let c = build(&a, &p, &asm, None, None, &Options { step: 25.0, ..Options::default() }).unwrap();
    let n = c.sections[0].points.len();
    assert_eq!(n, 7);
    let lines = c.feature_lines(&a);
    assert_eq!(lines.len(), n);
    assert!(lines.iter().all(|l| l.points.len() == c.sections.len()));
    assert_eq!(lines[3].code, "CL");
    let (pts, tris) = c.mesh(&a).unwrap();
    assert_eq!(pts.len(), n * c.sections.len());
    assert_eq!(tris.len(), 2 * (n - 1) * (c.sections.len() - 1));
    assert!(tris.iter().flatten().all(|&i| (i as usize) < pts.len()));
}

#[test]
fn a_daylight_that_cannot_meet_the_ground_says_why() {
    let (a, p) = (straight(40.0), flat_profile(30.0, 40.0));
    let g = ground(-20.0, 60.0, -40.0, 40.0, 0.0, 0.0);
    let narrow = Assembly::new(
        "n",
        vec![lane("L", 3.5, -0.02, false), Sub::Daylight(DaylightSpec { code: "D".into(), cut: 2.0, fill: 2.0, max_width: 10.0 })],
        vec![lane("L", 3.5, -0.02, false)],
    )
    .unwrap();
    let c = build(&a, &p, &narrow, None, Some(&g), &Options::default()).unwrap();
    assert_eq!(c.sections[0].left, DaylightStatus::TooWide);
    assert_eq!(c.sections[0].right, DaylightStatus::NotRequested);
    // A small ground patch: the slope leaves it.
    let small = ground(-20.0, 60.0, -6.0, 6.0, 0.0, 0.0);
    let wide = road(false, 2.0, 2.0);
    let c = build(&a, &p, &wide, None, Some(&small), &Options::default()).unwrap();
    assert_eq!(c.sections[0].right, DaylightStatus::OutsideSurface);
    assert!(c.incomplete > 0, "an off-surface section is flagged, not silently counted");
}

#[test]
fn hostile_input_is_refused_not_trusted() {
    let (a, p) = (straight(100.0), flat_profile(1.0, 100.0));
    let g = ground(-50.0, 150.0, -50.0, 50.0, 0.0, 0.0);
    let ok = road(false, 2.0, 2.0);
    for step in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(build(&a, &p, &ok, None, Some(&g), &Options { step, ..Options::default() }).is_err());
        assert!(build(&a, &p, &ok, None, Some(&g), &Options { ground_step: step, ..Options::default() }).is_err());
    }
    assert!(build(&a, &p, &ok, None, Some(&g), &Options { step: 1e-6, ..Options::default() }).is_err(), "billions of sections");
    assert!(build(&a, &p, &ok, None, None, &Options::default()).is_err(), "daylight with no surface");
    assert!(build(&a, &p, &ok, None, Some(&g), &Options { from: Some(500.0), ..Options::default() }).is_err(), "nothing to build");
    assert!(build(&a, &p, &ok, None, Some(&g), &Options { from: Some(f64::NAN), ..Options::default() }).is_err());
    let bad = [
        vec![lane("L", 0.0, 0.0, false)],
        vec![lane("L", f64::NAN, 0.0, false)],
        vec![lane("L", 3.0, 11.0, false)],
        vec![lane("bad code", 3.0, 0.0, false)],
        vec![lane("", 3.0, 0.0, false)],
        vec![Sub::Step { code: "S".into(), dx: 0.0, dz: 0.0 }],
        vec![Sub::Step { code: "S".into(), dx: -1.0, dz: 1.0 }],
        vec![day(2.0, 2.0), lane("L", 3.0, 0.0, false)],
        vec![Sub::Daylight(DaylightSpec { code: "D".into(), cut: 0.0, fill: 2.0, max_width: 10.0 })],
        vec![Sub::Daylight(DaylightSpec { code: "D".into(), cut: 2.0, fill: 2.0, max_width: f64::INFINITY })],
        (0..=MAX_SUBS).map(|_| lane("L", 1.0, 0.0, false)).collect(),
    ];
    for side in bad {
        assert!(Assembly::new("bad", side, Vec::new()).is_err());
    }
}
