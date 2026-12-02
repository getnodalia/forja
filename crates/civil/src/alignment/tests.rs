// SPDX-License-Identifier: MIT OR Apache-2.0
use std::f64::consts::{FRAC_PI_2, PI};

use super::*;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn pi(x: f64, y: f64, radius: f64, spiral: f64) -> PiPoint {
    PiPoint { p: v(x, y), radius, spiral }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn a_line_has_the_length_station_and_heading_of_a_line() {
    let a = Alignment::new("L", 1000.0, vec![Element::Line { a: v(0.0, 0.0), b: v(30.0, 40.0) }]).unwrap();
    assert!(close(a.length(), 50.0, 1e-12));
    assert!(close(a.end_station(), 1050.0, 1e-12));
    let f = a.frame(1025.0).unwrap();
    assert!(f.point.near(v(15.0, 20.0), 1e-9));
    assert!(close(f.heading, (40.0f64).atan2(30.0), 1e-12));
    assert_eq!(f.curvature, 0.0);
    assert!(a.frame(999.0).is_none() && a.frame(1051.0).is_none());
}

#[test]
fn offsets_are_positive_to_the_right() {
    let a = Alignment::new("L", 0.0, vec![Element::Line { a: v(0.0, 0.0), b: v(100.0, 0.0) }]).unwrap();
    assert!(a.offset_point(50.0, 5.0).unwrap().near(v(50.0, -5.0), 1e-9));
    assert!(a.offset_point(50.0, -5.0).unwrap().near(v(50.0, 5.0), 1e-9));
    let so = a.station_offset(v(30.0, -7.0)).unwrap();
    assert!(close(so.station, 30.0, 1e-9) && close(so.offset, 7.0, 1e-9));
    let so = a.station_offset(v(30.0, 7.0)).unwrap();
    assert!(close(so.offset, -7.0, 1e-9));
}

#[test]
fn an_arc_has_the_length_and_curvature_of_its_radius() {
    // A quarter circle of radius 100 about the origin, counter-clockwise from (100,0) to (0,100).
    let e = Element::Arc { start: v(100.0, 0.0), end: v(0.0, 100.0), center: v(0.0, 0.0), ccw: true };
    let a = Alignment::new("A", 0.0, vec![e]).unwrap();
    assert!(close(a.length(), 100.0 * FRAC_PI_2, 1e-9));
    let mid = a.frame(a.length() / 2.0).unwrap();
    assert!(mid.point.near(v(100.0 * (PI / 4.0).cos(), 100.0 * (PI / 4.0).sin()), 1e-9));
    assert!(close(mid.curvature, 0.01, 1e-12));
    assert!(close(mid.heading, PI / 4.0 + FRAC_PI_2, 1e-9));
    // Clockwise: curvature turns negative.
    let cw = Element::Arc { start: v(0.0, 100.0), end: v(100.0, 0.0), center: v(0.0, 0.0), ccw: false };
    let a = Alignment::new("B", 0.0, vec![cw]).unwrap();
    assert!(close(a.length(), 100.0 * FRAC_PI_2, 1e-9));
    assert!(a.frame(10.0).unwrap().curvature < 0.0);
}

#[test]
fn a_clothoid_matches_its_closed_form_at_small_angles() {
    // From a straight to curvature 1/200 over 40: the heading change is length*k1/2.
    let e = Element::Spiral { start: v(0.0, 0.0), heading: 0.0, k0: 0.0, k1: 0.005, length: 40.0 };
    let f = e.frame_at(40.0);
    assert!(close(f.heading, 40.0 * 0.005 / 2.0, 1e-12));
    assert!(close(f.curvature, 0.005, 1e-12));
    // The clothoid series: x = L - L^5/(40 (RL)^2) + L^9/(3456 (RL)^4), y = L^3/(6 R L) - L^7/(336 (RL)^3).
    let (l, rl) = (40.0f64, 200.0 * 40.0);
    let x = l - l.powi(5) / (40.0 * rl * rl) + l.powi(9) / (3456.0 * rl.powi(4));
    let y = l.powi(3) / (6.0 * rl) - l.powi(7) / (336.0 * rl.powi(3));
    assert!(close(f.point.x, x, 1e-5), "x {} vs {}", f.point.x, x);
    assert!(close(f.point.y, y, 1e-5), "y {} vs {}", f.point.y, y);
}

#[test]
fn a_pi_alignment_with_a_plain_curve_is_exact() {
    let a = Alignment::from_pis("P", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(100.0, 0.0, 30.0, 0.0), pi(100.0, 100.0, 0.0, 0.0)]).unwrap();
    // The tangent length of a 90 degree curve is the radius: 70 + arc + 70.
    assert!(close(a.length(), 140.0 + 30.0 * FRAC_PI_2, 1e-6), "{}", a.length());
    let end = a.frame(a.length()).unwrap();
    assert!(end.point.near(v(100.0, 100.0), 1e-6));
    assert!(close(end.heading, FRAC_PI_2, 1e-9));
}

#[test]
fn a_pi_alignment_with_spirals_is_continuous_in_position_and_heading() {
    let a = Alignment::from_pis("S", 500.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(200.0, 0.0, 100.0, 50.0), pi(200.0, 200.0, 0.0, 0.0)]).unwrap();
    let els = a.elements();
    assert_eq!(els.iter().filter(|e| matches!(e, Element::Spiral { .. })).count(), 2);
    for w in els.windows(2) {
        assert!(w[0].end().near(w[1].start(), JOIN_TOLERANCE), "gap {:?} {:?}", w[0].end(), w[1].start());
        let h0 = w[0].frame_at(w[0].length()).heading;
        let h1 = w[1].frame_at(0.0).heading;
        assert!(close(deflection(h0, h1), 0.0, 1e-6), "kink of {} rad", deflection(h0, h1));
    }
    let end = a.frame(a.end_station()).unwrap();
    assert!(end.point.near(v(200.0, 200.0), 1e-4));
    assert!(close(end.heading, FRAC_PI_2, 1e-6));
    // Curvature climbs from 0 to 1/R through the first spiral and stays at 1/R on the arc.
    let mid_arc = els.iter().position(|e| matches!(e, Element::Arc { .. })).unwrap();
    assert!(close(els[mid_arc].frame_at(1.0).curvature, 0.01, 1e-9));
}

#[test]
fn station_and_offset_round_trip_along_a_designed_alignment() {
    let a = Alignment::from_pis("R", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(200.0, 0.0, 100.0, 50.0), pi(200.0, 200.0, 0.0, 0.0)]).unwrap();
    for k in 1..20 {
        let s = a.length() * k as f64 / 20.0;
        for off in [-12.0, 0.0, 9.0] {
            let p = a.offset_point(s, off).unwrap();
            let back = a.station_offset(p).unwrap();
            assert!(close(back.station, s, 1e-4), "station {} vs {s}", back.station);
            assert!(close(back.offset, off, 1e-4), "offset {} vs {off}", back.offset);
        }
    }
}

#[test]
fn a_polyline_with_bulges_becomes_lines_and_arcs_and_back() {
    let pts = [PolyPoint { p: v(0.0, 0.0), bulge: 0.0 }, PolyPoint { p: v(10.0, 0.0), bulge: 1.0 }, PolyPoint { p: v(10.0, 10.0), bulge: 0.0 }];
    let a = Alignment::from_polyline("Pl", 0.0, &pts).unwrap();
    assert_eq!(a.elements().len(), 2);
    // Bulge 1 is a half circle over a chord of 10: radius 5.
    assert!(close(a.elements()[1].length(), 5.0 * PI, 1e-9));
    let back = a.polyline(0.001);
    assert!(back.first().is_some_and(|p| p.p.near(v(0.0, 0.0), 1e-9)));
    assert!(back.last().is_some_and(|p| p.p.near(v(10.0, 10.0), 1e-9)));
    assert!(close(back[1].bulge, 1.0, 1e-9));
}

#[test]
fn stations_are_marked_at_multiples_of_the_interval() {
    let a = Alignment::new("L", 1013.0, vec![Element::Line { a: v(0.0, 0.0), b: v(100.0, 0.0) }]).unwrap();
    assert_eq!(a.station_marks(50.0).unwrap(), vec![1013.0, 1050.0, 1100.0, 1113.0]);
    assert!(a.station_marks(0.0).is_err());
    assert!(a.station_marks(f64::NAN).is_err());
    assert!(a.station_marks(1e-6).is_err());
}

#[test]
fn bad_input_is_an_error_not_a_wrong_answer() {
    assert!(Alignment::new("none", 0.0, vec![]).is_err());
    assert!(Alignment::new("nan", 0.0, vec![Element::Line { a: v(0.0, 0.0), b: v(f64::NAN, 1.0) }]).is_err());
    assert!(Alignment::new("station", f64::INFINITY, vec![Element::Line { a: v(0.0, 0.0), b: v(1.0, 0.0) }]).is_err());
    // A gap between two elements.
    let gap = vec![Element::Line { a: v(0.0, 0.0), b: v(10.0, 0.0) }, Element::Line { a: v(11.0, 0.0), b: v(20.0, 0.0) }];
    assert!(Alignment::new("gap", 0.0, gap).is_err());
    // One PI, a collinear curve, a radius too big for its tangents, a spiral too long.
    assert!(Alignment::from_pis("x", 0.0, &[pi(0.0, 0.0, 0.0, 0.0)]).is_err());
    // A radius on a PI with no deflection designs nothing: the road stays straight.
    let straight = Alignment::from_pis("x", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(10.0, 0.0, 5.0, 0.0), pi(20.0, 0.0, 0.0, 0.0)]).unwrap();
    assert!(close(straight.length(), 20.0, 1e-9));
    assert!(Alignment::from_pis("x", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(10.0, 0.0, 500.0, 0.0), pi(10.0, 10.0, 0.0, 0.0)]).is_err());
    assert!(Alignment::from_pis("x", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(100.0, 0.0, 50.0, 400.0), pi(100.0, 100.0, 0.0, 0.0)]).is_err());
    assert!(Alignment::from_pis("x", 0.0, &[pi(0.0, 0.0, 0.0, 0.0), pi(f64::NAN, 0.0, 5.0, 0.0), pi(1.0, 1.0, 0.0, 0.0)]).is_err());
}

#[test]
fn queries_on_hostile_numbers_return_none() {
    let a = Alignment::new("L", 0.0, vec![Element::Line { a: v(0.0, 0.0), b: v(10.0, 0.0) }]).unwrap();
    assert!(a.frame(f64::NAN).is_none());
    assert!(a.offset_point(5.0, f64::NAN).is_none());
    assert!(a.station_offset(v(f64::NAN, 0.0)).is_none());
}
