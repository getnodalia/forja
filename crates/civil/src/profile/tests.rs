// SPDX-License-Identifier: MIT OR Apache-2.0
use forja_geom::Vec3;

use super::*;
use crate::alignment::Element;
use crate::tin::TinOptions;

fn pvi(station: f64, elevation: f64, curve: VCurve) -> Pvi {
    Pvi { station, elevation, curve }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn crest() -> Profile {
    // +4 % to -2 % over a 200 m parabola centred on PVI 2 at station 500.
    Profile::new(
        "crest",
        vec![pvi(0.0, 100.0, VCurve::None), pvi(500.0, 120.0, VCurve::Parabola { length: 200.0 }), pvi(1000.0, 110.0, VCurve::None)],
    )
    .unwrap()
}

#[test]
fn straights_follow_the_grade() {
    let p = Profile::new("s", vec![pvi(0.0, 10.0, VCurve::None), pvi(100.0, 15.0, VCurve::None)]).unwrap();
    assert!(close(p.elevation(40.0).unwrap(), 12.0, 1e-12));
    assert!(close(p.grade(40.0).unwrap(), 0.05, 1e-12));
    assert!(p.elevation(-1.0).is_none() && p.elevation(101.0).is_none() && p.elevation(f64::NAN).is_none());
}

#[test]
fn a_parabolic_crest_matches_the_textbook_formulas() {
    let p = crest();
    let infos = p.curve_infos();
    assert_eq!(infos.len(), 1);
    let c = infos[0];
    assert!(close(c.bvc_station, 400.0, 1e-9) && close(c.evc_station, 600.0, 1e-9));
    assert!(close(c.bvc_elevation, 116.0, 1e-9), "{}", c.bvc_elevation);
    assert!(close(c.evc_elevation, 118.0, 1e-9));
    // K = L / |A| with A in percent: 200 / 6.
    assert!(close(c.k.unwrap(), 200.0 / 6.0, 1e-9));
    // The curve's offset from the PVI at the middle is A*L/800 (here 6*200/800 = 1.5 m below).
    assert!(close(p.elevation(500.0).unwrap(), 120.0 - 1.5, 1e-9));
    // Continuity of elevation and grade at both ends.
    for s in [400.0, 600.0] {
        let (lo, hi) = (p.elevation(s - 1e-7).unwrap(), p.elevation(s + 1e-7).unwrap());
        assert!(close(lo, hi, 1e-5));
        assert!(close(p.grade(s - 1e-7).unwrap(), p.grade(s + 1e-7).unwrap(), 1e-6));
    }
}

#[test]
fn the_high_point_is_where_the_grade_is_zero() {
    let p = crest();
    let ex = p.extremes();
    assert_eq!(ex.len(), 1);
    assert!(ex[0].high);
    // g(x) = 0.04 - 0.06 x / 200 -> x = 133.33 from the BVC.
    assert!(close(ex[0].station, 400.0 + 200.0 * 0.04 / 0.06, 1e-9));
    assert!(close(p.grade(ex[0].station).unwrap(), 0.0, 1e-9));
    let sag = Profile::new(
        "sag",
        vec![pvi(0.0, 100.0, VCurve::None), pvi(500.0, 90.0, VCurve::Parabola { length: 200.0 }), pvi(1000.0, 100.0, VCurve::None)],
    )
    .unwrap();
    assert!(!sag.extremes()[0].high);
    // A curve whose grades do not change sign has no extreme.
    let climb = Profile::new(
        "climb",
        vec![pvi(0.0, 0.0, VCurve::None), pvi(500.0, 20.0, VCurve::Parabola { length: 100.0 }), pvi(1000.0, 60.0, VCurve::None)],
    )
    .unwrap();
    assert!(climb.extremes().is_empty());
}

#[test]
fn a_circular_curve_is_tangent_and_on_its_circle() {
    let p = Profile::new(
        "c",
        vec![pvi(0.0, 100.0, VCurve::None), pvi(500.0, 120.0, VCurve::Circular { radius: 3000.0 }), pvi(1000.0, 110.0, VCurve::None)],
    )
    .unwrap();
    let c = p.curve_infos()[0];
    // Tangent and continuity at both ends.
    assert!(close(p.grade(c.bvc_station).unwrap(), 0.04, 1e-6));
    assert!(close(p.grade(c.evc_station).unwrap(), -0.02, 1e-6));
    assert!(close(p.elevation(c.bvc_station).unwrap(), c.bvc_elevation, 1e-6));
    assert!(close(p.elevation(c.evc_station).unwrap(), c.evc_elevation, 1e-6));
    // Close to the parabola of the same horizontal length.
    let len = c.evc_station - c.bvc_station;
    let para =
        Profile::new("p", vec![pvi(0.0, 100.0, VCurve::None), pvi(500.0, 120.0, VCurve::Parabola { length: len }), pvi(1000.0, 110.0, VCurve::None)])
            .unwrap();
    assert!(close(p.elevation(500.0).unwrap(), para.elevation(500.0).unwrap(), 0.01));
    // The crest of a circular curve is at its highest.
    let top = p.extremes()[0];
    assert!(top.high && top.elevation > p.elevation(top.station - 5.0).unwrap() && top.elevation > p.elevation(top.station + 5.0).unwrap());
}

#[test]
fn bad_profiles_are_refused() {
    let two = |a: Pvi, b: Pvi| Profile::new("x", vec![a, b]);
    assert!(Profile::new("x", vec![]).is_err());
    assert!(two(pvi(0.0, 0.0, VCurve::None), pvi(0.0, 5.0, VCurve::None)).is_err());
    assert!(two(pvi(10.0, 0.0, VCurve::None), pvi(0.0, 5.0, VCurve::None)).is_err());
    assert!(two(pvi(0.0, f64::NAN, VCurve::None), pvi(1.0, 5.0, VCurve::None)).is_err());
    assert!(two(pvi(0.0, 0.0, VCurve::Parabola { length: 10.0 }), pvi(1.0, 5.0, VCurve::None)).is_err());
    let mid = |curve| Profile::new("x", vec![pvi(0.0, 0.0, VCurve::None), pvi(100.0, 10.0, curve), pvi(200.0, 0.0, VCurve::None)]);
    assert!(mid(VCurve::Parabola { length: 300.0 }).is_err(), "a curve running past its neighbours");
    assert!(mid(VCurve::Parabola { length: -5.0 }).is_err());
    assert!(mid(VCurve::Parabola { length: f64::INFINITY }).is_err());
    assert!(mid(VCurve::Circular { radius: 0.0 }).is_err());
    assert!(mid(VCurve::Circular { radius: 1e9 }).is_err());
    // Two curves that overlap.
    let overlap = vec![
        pvi(0.0, 0.0, VCurve::None),
        pvi(100.0, 10.0, VCurve::Parabola { length: 120.0 }),
        pvi(150.0, 0.0, VCurve::Parabola { length: 100.0 }),
        pvi(400.0, 0.0, VCurve::None),
    ];
    assert!(Profile::new("x", overlap).is_err());
}

#[test]
fn ground_profile_and_cross_section_sample_the_surface() {
    // A plane rising 0.1 per metre east and 0.05 per metre north, over 0..200.
    let z = |x: f64, y: f64| 100.0 + 0.1 * x + 0.05 * y;
    let mut pts = Vec::new();
    for i in 0..=4 {
        for j in 0..=4 {
            let (x, y) = (i as f64 * 50.0, j as f64 * 50.0);
            pts.push(Vec3::new(x, y, z(x, y)));
        }
    }
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    let a = Alignment::new("a", 0.0, vec![Element::Line { a: Vec2::new(10.0, 100.0), b: Vec2::new(250.0, 100.0) }]).unwrap();
    let g = ground_profile(&tin, &a, 20.0).unwrap();
    assert!(close(g[0].elevation.unwrap(), z(10.0, 100.0), 1e-9));
    assert!(close(g[5].elevation.unwrap(), z(110.0, 100.0), 1e-9));
    // The alignment leaves the surface at x > 200.
    assert!(g.last().unwrap().elevation.is_none());
    let sec = cross_section(&tin, &a, 100.0, 30.0, 20.0, 10.0).unwrap();
    assert_eq!(sec.first().unwrap().offset, -30.0);
    assert_eq!(sec.last().unwrap().offset, 20.0);
    // Offsets are positive to the right: heading east, right is south (y decreases).
    let at = |o: f64| sec.iter().find(|s| close(s.offset, o, 1e-9)).and_then(|s| s.elevation).unwrap();
    assert!(close(at(10.0), z(110.0, 90.0), 1e-9));
    assert!(close(at(-10.0), z(110.0, 110.0), 1e-9));
    assert!(ground_profile(&tin, &a, 0.0).is_err());
    assert!(ground_profile(&tin, &a, 1e-9).is_err());
    assert!(cross_section(&tin, &a, 100.0, -1.0, 5.0, 1.0).is_err());
    assert!(cross_section(&tin, &a, 9999.0, 5.0, 5.0, 1.0).is_err());
}
