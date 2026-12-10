// SPDX-License-Identifier: MIT OR Apache-2.0
//! Oracles: closed-form full-flow Manning, the textbook partial-flow ratios of a circular pipe,
//! the rational method by hand, and the behaviour of the graph checks.

use forja_geom::Vec2;

use super::*;

const M: Constants = Constants::METRIC;

fn circ(d: f64) -> Shape {
    Shape::Circular { diameter: d }
}

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tolerance {tol})");
}

/// Two structures `run` apart on the x axis joined by one pipe, with a catchment at the first.
fn single(run: f64, fall: f64, d: f64, area: f64, c: f64) -> Network {
    let mut a = Structure::new("A", Vec2::new(0.0, 0.0));
    a.catchments.push(Catchment { area, c, tc: 5.0 });
    a.rim = Some(100.0);
    let mut b = Structure::new("B", Vec2::new(run, 0.0));
    b.rim = Some(100.0);
    let p = Pipe::new("P", "A", "B", circ(d), 90.0, 90.0 - fall);
    Network::new("n", vec![a, b], vec![p]).unwrap()
}

#[test]
fn full_flow_matches_the_closed_form() {
    // Q = (pi/4) D^2 (D/4)^(2/3) sqrt(S) / n.
    let (d, n, s): (f64, f64, f64) = (0.5, 0.013, 0.005);
    let expected = std::f64::consts::FRAC_PI_4 * d * d * (d / 4.0).powf(2.0 / 3.0) * s.sqrt() / n;
    close(full_flow(M, circ(d), n, s), expected, 1e-12);
    // The usual constant 0.3117 D^(8/3) sqrt(S) / n.
    close(full_flow(M, circ(d), n, s), 0.311_685 * d.powf(8.0 / 3.0) * s.sqrt() / n, 1e-5);
}

#[test]
fn partial_flow_ratios_match_the_textbook_curves() {
    let (d, n, s) = (1.0, 0.013, 0.004);
    let qf = full_flow(M, circ(d), n, s);
    let vf = qf / circ(d).full().area;
    let ratios = |yd: f64| {
        let sec = circ(d).section(yd * d);
        let q = manning(M, sec, n, s);
        (sec.area / circ(d).full().area, q / qf, q / sec.area / vf)
    };
    let (a, q, v) = ratios(0.5);
    close(a, 0.5, 1e-12);
    close(q, 0.5, 1e-12);
    close(v, 1.0, 1e-12);
    let (a, q, v) = ratios(0.8);
    close(a, 0.8576, 1e-4);
    close(q, 0.977, 1e-3);
    close(v, 1.140, 1e-3);
    // The largest flow is 1.0757 of the full flow, at 0.938 of the diameter.
    let (best_q, best_y) = (0..=1000).map(|i| f64::from(i) / 1000.0).map(|y| (ratios(y).1, y)).fold((0.0, 0.0), |m, c| if c.0 > m.0 { c } else { m });
    close(best_q, 1.0757, 1e-4);
    close(best_y, 0.938, 2e-3);
}

#[test]
fn normal_depth_inverts_manning() {
    let (d, n, s) = (0.6, 0.013, 0.01);
    let qf = full_flow(M, circ(d), n, s);
    for f in [0.05, 0.2, 0.5, 0.8, 0.97] {
        let q = f * qf;
        let Depth::Open(y) = normal_depth(M, circ(d), n, s, q) else { panic!("{f} should be open") };
        close(manning(M, circ(d).section(y), n, s), q, 1e-9 * qf);
        assert!(y < d);
    }
    assert_eq!(normal_depth(M, circ(d), n, s, 1.01 * qf), Depth::Surcharged);
    assert_eq!(normal_depth(M, circ(d), n, 0.0, 0.01), Depth::Surcharged);
    assert_eq!(normal_depth(M, circ(d), n, -0.01, 0.01), Depth::Surcharged);
    assert_eq!(normal_depth(M, circ(d), n, f64::NAN, 0.01), Depth::Surcharged);
    assert_eq!(normal_depth(M, circ(d), n, s, 0.0), Depth::Open(0.0));
}

#[test]
fn rectangular_section_is_exact() {
    let shape = Shape::Rectangular { width: 1.2, height: 0.8 };
    let (n, s, q) = (0.013, 0.003, 0.5);
    let Depth::Open(y) = normal_depth(M, shape, n, s, q) else { panic!("open") };
    let sec = shape.section(y);
    close(sec.area, 1.2 * y, 1e-12);
    close(sec.perimeter, 1.2 + 2.0 * y, 1e-12);
    close(manning(M, sec, n, s), q, 1e-9);
    close(friction_slope(M, sec, n, q), s, 1e-9);
}

#[test]
fn us_units_agree_with_metric() {
    // 1 ft pipe in the US constants against the same pipe in metres.
    let (n, s) = (0.013, 0.01);
    let us = full_flow(Constants::US, circ(1.0), n, s);
    let si = full_flow(M, circ(0.3048), n, s);
    close(us * 0.3048_f64.powi(3), si, 1e-3 * si);
}

#[test]
fn rational_method_by_hand() {
    let net = single(100.0, 0.5, 0.6, 2.0, 0.5);
    let r = analyze(&net, &Options::new(Rain::Constant(100.0))).unwrap();
    // Q = C i A / 360 with i in mm/h and A in hectares.
    close(r.structures[0].flow, 100.0 * 2.0 * 0.5 / 360.0, 1e-12);
    close(r.pipes[0].flow, 100.0 * 2.0 * 0.5 / 360.0, 1e-12);
    // US: Q = C i A.
    let mut o = Options::new(Rain::Constant(4.0));
    o.units = Constants::US;
    let r = analyze(&net, &o).unwrap();
    close(r.structures[0].flow, 4.0 * 2.0 * 0.5, 1e-12);
}

#[test]
fn intensity_follows_the_idf_curve_at_the_time_of_concentration() {
    let net = single(100.0, 0.5, 0.6, 1.0, 1.0);
    let rain = Rain::Idf { a: 1000.0, b: 10.0, c: 0.8 };
    let r = analyze(&net, &Options::new(rain)).unwrap();
    close(r.structures[0].tc, 5.0, 1e-12);
    close(r.structures[0].intensity, 1000.0 / 15.0_f64.powf(0.8), 1e-9);
    // Downstream, the time of concentration has grown by the travel time in the pipe.
    close(r.structures[1].tc, 5.0 + r.pipes[0].travel, 1e-9);
    assert!(r.pipes[0].travel > 0.0);
}

fn tee() -> Network {
    // A and B drain to J, J to the outfall O.
    let mut a = Structure::new("A", Vec2::new(0.0, 0.0));
    a.catchments.push(Catchment { area: 1.0, c: 0.9, tc: 10.0 });
    let mut b = Structure::new("B", Vec2::new(0.0, 80.0));
    b.catchments.push(Catchment { area: 0.5, c: 0.8, tc: 5.0 });
    let j = Structure::new("J", Vec2::new(100.0, 40.0));
    let o = Structure::new("O", Vec2::new(200.0, 40.0));
    Network::new(
        "tee",
        vec![a, b, j, o],
        vec![
            Pipe::new("AJ", "A", "J", circ(0.45), 99.0, 98.0),
            Pipe::new("BJ", "B", "J", circ(0.45), 99.0, 98.0),
            Pipe::new("JO", "J", "O", circ(0.6), 97.8, 96.8),
        ],
    )
    .unwrap()
}

#[test]
fn flows_add_up_and_the_longest_path_sets_the_time() {
    let net = tee();
    let r = analyze(&net, &Options::new(Rain::Idf { a: 800.0, b: 8.0, c: 0.75 })).unwrap();
    let (ja, jo) = (&r.structures[2], &r.pipes[2]);
    close(ja.ca, 1.0 * 0.9 + 0.5 * 0.8, 1e-12);
    // The time at J is the larger of the two arrival times.
    let from_a = 10.0 + r.pipes[0].travel;
    let from_b = 5.0 + r.pipes[1].travel;
    close(ja.tc, from_a.max(from_b), 1e-12);
    close(ja.intensity, 800.0 / (ja.tc + 8.0).powf(0.75), 1e-9);
    close(jo.flow, ja.intensity * ja.ca / 360.0, 1e-12);
    // The outfall adds no area: it discharges what arrives, at its own (longer) time.
    close(r.structures[3].ca, ja.ca, 1e-12);
    assert!(r.structures[3].tc > ja.tc);
    assert!(r.issues.iter().all(|i| i.kind != "diverges"));
}

#[test]
fn a_pipe_at_normal_depth_has_a_grade_line_parallel_to_its_invert() {
    let net = single(100.0, 0.5, 0.6, 1.0, 0.8);
    let r = analyze(&net, &Options::new(Rain::Constant(60.0))).unwrap();
    let p = &r.pipes[0];
    assert_eq!(p.condition, "free");
    let y = p.depth.unwrap();
    close(p.hgl_down.unwrap(), 89.5 + y, 1e-9);
    // The grade line rises by friction slope times the barrel length, which at normal depth is
    // the bed slope times the length: the barrel is a hair longer than the plan run.
    close(p.hgl_up.unwrap(), 90.0 + y, 1e-4);
    // The structure carries the water level plus its entry loss.
    let v = p.velocity.unwrap();
    close(r.structures[0].hgl.unwrap(), p.hgl_up.unwrap() + 0.5 * v * v / (2.0 * M.g), 1e-9);
    // Froude number of the open flow: V / sqrt(g A / T).
    let sec = circ(0.6).section(y);
    close(p.froude.unwrap(), v / (M.g * sec.area / sec.top).sqrt(), 1e-9);
}

#[test]
fn tailwater_above_the_crown_backs_the_grade_line_up_with_full_friction() {
    let net = single(100.0, 0.5, 0.6, 1.0, 0.8);
    let mut o = Options::new(Rain::Constant(60.0));
    o.tailwater = Some(92.0);
    let r = analyze(&net, &o).unwrap();
    let p = &r.pipes[0];
    close(p.hgl_down.unwrap(), 92.0, 1e-12);
    let q = p.flow;
    let sf = friction_slope(M, circ(0.6).section(0.6), 0.013, q);
    let length = p.geometry.length;
    close(p.hgl_up.unwrap(), 92.0 + sf * length, 1e-9);
    assert!(p.hgl_up.unwrap() > 92.0);
}

#[test]
fn flooding_is_reported_when_the_grade_line_passes_the_rim() {
    let mut net = single(100.0, 0.5, 0.6, 1.0, 0.8);
    // Rebuild with a rim below the water level.
    let mut a = net.structures()[0].clone();
    a.rim = Some(90.2);
    let b = net.structures()[1].clone();
    net = Network::new("n", vec![a, b], net.pipes().to_vec()).unwrap();
    let mut o = Options::new(Rain::Constant(60.0));
    o.tailwater = Some(92.0);
    let r = analyze(&net, &o).unwrap();
    assert!(r.structures[0].freeboard.unwrap() < 0.0);
    assert!(r.issues.iter().any(|i| i.kind == "flooding" && i.item == "A" && i.message.contains("above the rim")), "{:?}", r.issues);
}

#[test]
fn surcharge_and_capacity_are_flagged() {
    // A small pipe on a flat grade with a big catchment.
    let net = single(100.0, 0.1, 0.3, 5.0, 0.9);
    let mut o = Options::new(Rain::Constant(100.0));
    o.limits.max_ratio = Some(0.8);
    let r = analyze(&net, &o).unwrap();
    assert_eq!(r.pipes[0].condition, "surcharged");
    assert!(r.pipes[0].ratio.unwrap() > 1.0);
    assert!(r.issues.iter().any(|i| i.kind == "surcharge"));
    // A moderate flow is under the limit's complaint and over a stricter one.
    let net = single(100.0, 1.0, 0.6, 1.0, 0.5);
    let mut o = Options::new(Rain::Constant(100.0));
    let ratio = analyze(&net, &o).unwrap().pipes[0].ratio.unwrap();
    assert!(ratio < 1.0);
    o.limits.max_ratio = Some(ratio * 0.9);
    assert!(analyze(&net, &o).unwrap().issues.iter().any(|i| i.kind == "capacity"));
    o.limits.max_ratio = Some(ratio * 1.1);
    assert!(analyze(&net, &o).unwrap().issues.iter().all(|i| i.kind != "capacity"));
}

#[test]
fn a_pipe_without_fall_is_adverse() {
    let net = single(100.0, 0.0, 0.5, 1.0, 0.9);
    let r = analyze(&net, &Options::new(Rain::Constant(50.0))).unwrap();
    assert_eq!(r.pipes[0].condition, "adverse");
    assert!(r.issues.iter().any(|i| i.kind == "adverse-slope"));
    assert!(r.pipes[0].capacity.is_none());
    let net = single(100.0, -0.2, 0.5, 1.0, 0.9);
    let r = analyze(&net, &Options::new(Rain::Constant(50.0))).unwrap();
    assert_eq!(r.pipes[0].condition, "adverse");
}

#[test]
fn a_drop_connection_has_no_hydraulics_and_does_not_panic() {
    let net = single(0.0, 1.5, 0.5, 1.0, 0.9);
    let r = analyze(&net, &Options::new(Rain::Constant(50.0))).unwrap();
    assert_eq!(r.pipes[0].condition, "drop");
    assert!(r.issues.iter().any(|i| i.kind == "drop"));
    assert!(r.pipes[0].velocity.is_none());
    let g = net.geometry(0).unwrap();
    close(g.length, 1.5, 1e-12);
    assert!(g.slope.is_infinite());
}

#[test]
fn a_structure_with_two_outlets_sends_everything_down_the_lowest() {
    let mut a = Structure::new("A", Vec2::new(0.0, 0.0));
    a.catchments.push(Catchment { area: 1.0, c: 0.9, tc: 5.0 });
    let b = Structure::new("B", Vec2::new(100.0, 50.0));
    let c = Structure::new("C", Vec2::new(100.0, -50.0));
    let net = Network::new(
        "fork",
        vec![a, b, c],
        vec![Pipe::new("high", "A", "B", circ(0.5), 99.0, 98.0), Pipe::new("low", "A", "C", circ(0.5), 98.5, 97.5)],
    )
    .unwrap();
    let r = analyze(&net, &Options::new(Rain::Constant(80.0))).unwrap();
    let issue = r.issues.iter().find(|i| i.kind == "diverges").expect("diverges");
    assert!(issue.message.contains("low"));
    assert!(r.pipes[1].flow > 0.0);
    assert_eq!(r.pipes[0].flow, 0.0);
    assert_eq!(r.pipes[0].condition, "unrouted");
}

#[test]
fn cover_slope_velocity_and_size_limits() {
    let net = single(100.0, 0.5, 0.6, 0.1, 0.5);
    let mut o = Options::new(Rain::Constant(30.0));
    o.limits = Limits {
        min_cover: Some(10.0),
        min_velocity: Some(5.0),
        max_velocity: Some(0.1),
        min_slope: Some(0.01),
        max_slope: Some(0.001),
        max_ratio: None,
    };
    let kinds: Vec<&str> = analyze(&net, &o).unwrap().issues.iter().map(|i| i.kind).collect();
    for k in ["cover", "velocity-min", "velocity-max", "slope-min", "slope-max"] {
        assert!(kinds.contains(&k), "{k} missing from {kinds:?}");
    }
    // Cover is rim minus crown: 100 - (90 + 0.6) at the upstream end.
    let r = analyze(&net, &o).unwrap();
    close(r.pipes[0].cover_up.unwrap(), 9.4, 1e-12);
    close(r.pipes[0].cover_down.unwrap(), 100.0 - (89.5 + 0.6), 1e-12);
}

#[test]
fn smaller_downstream_pipes_and_raised_outlets_are_reported() {
    let mut a = Structure::new("A", Vec2::new(0.0, 0.0));
    a.catchments.push(Catchment { area: 0.1, c: 0.5, tc: 5.0 });
    let b = Structure::new("B", Vec2::new(100.0, 0.0));
    let c = Structure::new("C", Vec2::new(200.0, 0.0));
    let net =
        Network::new("n", vec![a, b, c], vec![Pipe::new("p1", "A", "B", circ(0.6), 99.0, 98.0), Pipe::new("p2", "B", "C", circ(0.4), 98.5, 97.0)])
            .unwrap();
    let r = analyze(&net, &Options::new(Rain::Constant(30.0))).unwrap();
    assert!(r.issues.iter().any(|i| i.kind == "diameter-decrease" && i.item == "p2"));
    assert!(r.issues.iter().any(|i| i.kind == "invert-rise" && i.item == "B"));
}

#[test]
fn geometry_is_run_barrel_and_slope() {
    let net = single(30.0, 0.4, 0.3, 1.0, 0.5);
    let g = net.geometry(0).unwrap();
    close(g.run, 30.0, 1e-12);
    close(g.length, 30.0_f64.hypot(0.4), 1e-12);
    close(g.slope, 0.4 / 30.0, 1e-12);
    assert!(net.geometry(7).is_none());
}

#[test]
fn a_network_is_checked_when_it_is_built() {
    let s = |n: &str, x: f64| Structure::new(n, Vec2::new(x, 0.0));
    let ok = |from: &str, to: &str| Pipe::new(format!("{from}{to}"), from, to, circ(0.3), 10.0, 9.0);
    // A loop.
    let e = Network::new("n", vec![s("A", 0.0), s("B", 10.0)], vec![ok("A", "B"), ok("B", "A")]).unwrap_err();
    assert!(e.to_string().contains("loop"), "{e}");
    // A pipe to a structure that is not there.
    assert!(Network::new("n", vec![s("A", 0.0)], vec![ok("A", "Z")]).is_err());
    // A pipe from a structure to itself.
    assert!(Network::new("n", vec![s("A", 0.0)], vec![ok("A", "A")]).is_err());
    // Duplicate and empty names.
    assert!(Network::new("n", vec![s("A", 0.0), s("A", 1.0)], vec![]).is_err());
    assert!(Network::new("n", vec![s("", 0.0)], vec![]).is_err());
    assert!(Network::new("n", vec![s("A", 0.0), s("B", 1.0)], vec![ok("A", "B"), ok("A", "B")]).is_err());
    // Bad numbers.
    assert!(Network::new("n", vec![s("A", f64::NAN)], vec![]).is_err());
    let mut bad = ok("A", "B");
    bad.n = 0.0;
    assert!(Network::new("n", vec![s("A", 0.0), s("B", 1.0)], vec![bad]).is_err());
    let mut bad = ok("A", "B");
    bad.shape = circ(-1.0);
    assert!(Network::new("n", vec![s("A", 0.0), s("B", 1.0)], vec![bad]).is_err());
    let mut bad = ok("A", "B");
    bad.inv_up = f64::INFINITY;
    assert!(Network::new("n", vec![s("A", 0.0), s("B", 1.0)], vec![bad]).is_err());
    let mut st = s("A", 0.0);
    st.catchments.push(Catchment { area: 1.0, c: 1.5, tc: 5.0 });
    assert!(Network::new("n", vec![st], vec![]).is_err());
    // An empty network is fine and analyses to nothing.
    let empty = Network::new("n", vec![], vec![]).unwrap();
    let r = analyze(&empty, &Options::new(Rain::Constant(1.0))).unwrap();
    assert!(r.pipes.is_empty() && r.issues.is_empty());
}

#[test]
fn hostile_options_are_refused() {
    let net = single(100.0, 0.5, 0.6, 1.0, 0.5);
    for rain in
        [Rain::Constant(f64::NAN), Rain::Constant(-1.0), Rain::Idf { a: 1.0, b: -1.0, c: 1.0 }, Rain::Idf { a: f64::INFINITY, b: 1.0, c: 1.0 }]
    {
        assert!(analyze(&net, &Options::new(rain)).is_err());
    }
    let mut o = Options::new(Rain::Constant(10.0));
    o.min_tc = f64::NAN;
    assert!(analyze(&net, &o).is_err());
    let mut o = Options::new(Rain::Constant(10.0));
    o.tailwater = Some(f64::NAN);
    assert!(analyze(&net, &o).is_err());
    // Zero rain is a dry network, not an error.
    let r = analyze(&net, &Options::new(Rain::Constant(0.0))).unwrap();
    assert_eq!(r.pipes[0].condition, "dry");
}

#[test]
fn sizing_picks_the_smallest_diameter_that_fits() {
    let sizes = [0.3, 0.375, 0.45, 0.525, 0.6, 0.75, 0.9];
    let mut net = single(100.0, 0.5, 0.3, 3.0, 0.8);
    let o = Options::new(Rain::Constant(80.0));
    let changed = size_pipes(&mut net, &o, &sizes, 0.8).unwrap();
    assert_eq!(changed.len(), 1);
    let new = changed[0].new;
    let q = analyze(&net, &o).unwrap().pipes[0].flow;
    let slope = net.geometry(0).unwrap().slope;
    assert!(q <= 0.8 * full_flow(M, circ(new), 0.013, slope));
    // The next size down would not have done.
    let below = sizes.iter().copied().filter(|&d| d < new).fold(0.0, f64::max);
    assert!(below == 0.0 || q > 0.8 * full_flow(M, circ(below), 0.013, slope));
    // Sizing again changes nothing.
    assert!(size_pipes(&mut net, &o, &sizes, 0.8).unwrap().is_empty());
}

#[test]
fn sizing_never_makes_a_pipe_smaller_than_the_one_feeding_it() {
    let mut a = Structure::new("A", Vec2::new(0.0, 0.0));
    a.flow = 0.5;
    let b = Structure::new("B", Vec2::new(100.0, 0.0));
    let c = Structure::new("C", Vec2::new(300.0, 0.0));
    let mut net =
        Network::new("n", vec![a, b, c], vec![Pipe::new("up", "A", "B", circ(0.3), 99.0, 98.0), Pipe::new("down", "B", "C", circ(0.3), 97.9, 90.0)])
            .unwrap();
    let sizes = [0.3, 0.45, 0.6, 0.9];
    let o = Options::new(Rain::Constant(0.0));
    size_pipes(&mut net, &o, &sizes, 0.9).unwrap();
    let (Shape::Circular { diameter: up }, Shape::Circular { diameter: down }) = (net.pipes()[0].shape, net.pipes()[1].shape) else {
        panic!("circular")
    };
    // The steep downstream pipe would fit a small pipe, but not one smaller than the feeder.
    assert!(down >= up, "{down} < {up}");
}

#[test]
fn sizing_refuses_bad_input_and_leaves_rectangular_pipes_alone() {
    let mut net = single(100.0, 0.5, 0.3, 1.0, 0.5);
    let o = Options::new(Rain::Constant(50.0));
    assert!(size_pipes(&mut net, &o, &[], 0.8).is_err());
    assert!(size_pipes(&mut net, &o, &[0.3, f64::NAN], 0.8).is_err());
    assert!(size_pipes(&mut net, &o, &[0.3], 0.0).is_err());
    assert!(size_pipes(&mut net, &o, &[0.3], 1.5).is_err());
    let mut net = {
        let mut n = single(100.0, 0.5, 0.3, 5.0, 0.9);
        n.set_shape(0, Shape::Rectangular { width: 0.4, height: 0.3 }).unwrap();
        n
    };
    assert!(size_pipes(&mut net, &o, &[0.3, 0.6], 0.8).unwrap().is_empty());
    assert!(net.set_shape(0, circ(0.0)).is_err());
    assert!(net.set_shape(9, circ(0.3)).is_err());
}

#[test]
fn a_big_network_analyses_and_stays_finite() {
    // A chain of 2000 structures.
    let n = 2000;
    let structures: Vec<Structure> = (0..n)
        .map(|i| {
            let mut s = Structure::new(format!("S{i}"), Vec2::new(f64::from(i) * 50.0, 0.0));
            if i % 10 == 0 {
                s.catchments.push(Catchment { area: 0.2, c: 0.7, tc: 6.0 });
            }
            s.rim = Some(200.0);
            s
        })
        .collect();
    let pipes: Vec<Pipe> = (0..n - 1)
        .map(|i| {
            Pipe::new(format!("P{i}"), format!("S{i}"), format!("S{}", i + 1), circ(0.9), 190.0 - f64::from(i) * 0.1, 189.9 - f64::from(i) * 0.1)
        })
        .collect();
    let net = Network::new("chain", structures, pipes).unwrap();
    let r = analyze(&net, &Options::new(Rain::Idf { a: 900.0, b: 9.0, c: 0.8 })).unwrap();
    assert_eq!(r.pipes.len(), (n - 1) as usize);
    assert!(r.pipes.iter().all(|p| p.flow.is_finite() && p.travel.is_finite()));
    assert!(r.structures.iter().all(|s| s.flow.is_finite()));
    // Contributing area only grows downstream along a chain (flow need not: the intensity falls
    // as the time of concentration grows).
    assert!(r.structures.windows(2).all(|w| w[1].ca >= w[0].ca - 1e-12));
    assert!(r.structures.windows(2).all(|w| w[1].tc >= w[0].tc - 1e-12));
}
