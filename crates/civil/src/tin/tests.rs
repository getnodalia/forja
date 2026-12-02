// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;

use super::*;

/// A deterministic generator (xorshift64*), so the tests need no dependency and never flake.
pub(crate) struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub(crate) fn random_points(n: usize, seed: u64) -> Vec<Vec3> {
    let mut r = Rng(seed);
    (0..n).map(|_| Vec3::new(r.next() * 1000.0, r.next() * 600.0, r.next() * 30.0)).collect()
}

fn cross(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b - a).cross(c - a)
}

fn hull_area(points: &[Vec3]) -> f64 {
    let mut p: Vec<Vec2> = points.iter().map(|p| p.xy()).collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    let mut h: Vec<Vec2> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        for &x in &p {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], x) <= 0.0 {
                h.pop();
            }
            h.push(x);
        }
        h.pop();
        if pass == 0 {
            p.reverse();
        }
    }
    h.iter().enumerate().map(|(i, a)| a.cross(h[(i + 1) % h.len()])).sum::<f64>() / 2.0
}

/// Every triangle counter-clockwise, every edge shared by at most two triangles, and no edge
/// used twice in the same direction.
fn assert_manifold(t: &Tin) {
    let mut edges: HashMap<(u32, u32), usize> = HashMap::new();
    for tri in &t.triangles {
        let c = [t.points[tri[0] as usize].xy(), t.points[tri[1] as usize].xy(), t.points[tri[2] as usize].xy()];
        assert!(cross(c[0], c[1], c[2]) > 0.0, "triangle {tri:?} is not counter-clockwise");
        for i in 0..3 {
            *edges.entry((tri[i], tri[(i + 1) % 3])).or_insert(0) += 1;
        }
    }
    assert!(edges.values().all(|&n| n == 1), "an edge is used twice in one direction");
}

fn assert_delaunay(t: &Tin, skip: &dyn Fn(u32, u32) -> bool) {
    let mut by_edge: HashMap<(u32, u32), u32> = HashMap::new();
    for tri in &t.triangles {
        for i in 0..3 {
            by_edge.insert((tri[i], tri[(i + 1) % 3]), tri[(i + 2) % 3]);
        }
    }
    for (&(u, w), &p) in &by_edge {
        let Some(&q) = by_edge.get(&(w, u)) else { continue };
        if skip(u, w) {
            continue;
        }
        let pt = |i: u32| t.points[i as usize].xy();
        let (a, b, c, d) = (pt(u), pt(w), pt(p), pt(q));
        let adx = a - d;
        let (bdx, cdx) = (b - d, c - d);
        let det = (adx.len2()) * bdx.cross(cdx) + bdx.len2() * cdx.cross(adx) + cdx.len2() * adx.cross(bdx);
        assert!(det <= 1e-6 * adx.len2().max(1.0), "edge {u}-{w} is not Delaunay (det {det})");
    }
}

#[test]
fn random_points_triangulate_to_the_convex_hull() {
    for (n, seed) in [(3, 1), (4, 2), (10, 3), (200, 4), (2000, 5)] {
        let pts = random_points(n, seed);
        let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
        assert_manifold(&tin);
        assert_delaunay(&tin, &|_, _| false);
        let (a, h) = (tin.area_2d(), hull_area(&pts));
        assert!((a - h).abs() <= 1e-9 * h, "n={n}: triangles cover {a} but the hull is {h}");
    }
}

#[test]
fn triangle_count_follows_euler() {
    let pts = random_points(500, 9);
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    // 2n - 2 - h triangles for n points with h on the hull.
    let hull_edges = {
        let mut edges: HashMap<(u32, u32), ()> = HashMap::new();
        for t in &tin.triangles {
            for i in 0..3 {
                edges.insert((t[i], t[(i + 1) % 3]), ());
            }
        }
        edges.keys().filter(|(a, b)| !edges.contains_key(&(*b, *a))).count()
    };
    assert_eq!(tin.triangles.len(), 2 * tin.points.len() - 2 - hull_edges);
}

#[test]
fn a_grid_with_cocircular_points_triangulates() {
    let mut pts = Vec::new();
    for i in 0..12 {
        for j in 0..9 {
            pts.push(Vec3::new(i as f64 * 10.0, j as f64 * 10.0, (i + j) as f64));
        }
    }
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    assert_manifold(&tin);
    assert_eq!(tin.triangles.len(), 11 * 8 * 2);
    assert!((tin.area_2d() - 110.0 * 80.0).abs() < 1e-6);
}

#[test]
fn collinear_start_points_do_not_break_the_seed() {
    let mut pts: Vec<Vec3> = (0..6).map(|i| Vec3::new(i as f64, 0.0, 0.0)).collect();
    pts.push(Vec3::new(2.5, 3.0, 1.0));
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    assert_manifold(&tin);
    assert_eq!(tin.triangles.len(), 5);
}

#[test]
fn duplicates_are_merged_and_degenerate_input_is_refused() {
    let mut pts = random_points(50, 11);
    pts.extend(pts.clone());
    assert_eq!(Tin::build(&pts, &TinOptions::default()).unwrap().points.len(), 50);
    assert!(matches!(Tin::build(&[], &TinOptions::default()), Err(Error::Degenerate(_))));
    assert!(matches!(Tin::build(&[Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)], &TinOptions::default()), Err(Error::Degenerate(_))));
    let line: Vec<Vec3> = (0..10).map(|i| Vec3::new(i as f64, 2.0 * i as f64, 0.0)).collect();
    assert!(matches!(Tin::build(&line, &TinOptions::default()), Err(Error::Degenerate(_))));
    assert!(matches!(Tin::build(&[Vec3::new(f64::NAN, 0.0, 0.0); 3], &TinOptions::default()), Err(Error::Invalid(_))));
}

#[test]
fn elevation_of_a_plane_is_exact() {
    let plane = |x: f64, y: f64| 12.0 + 0.05 * x - 0.02 * y;
    let pts: Vec<Vec3> = random_points(300, 21).into_iter().map(|p| Vec3::new(p.x, p.y, plane(p.x, p.y))).collect();
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    let mut r = Rng(5);
    let mut hits = 0;
    for _ in 0..500 {
        let p = Vec2::new(r.next() * 1000.0, r.next() * 600.0);
        if let Some(z) = tin.elevation(p) {
            hits += 1;
            assert!((z - plane(p.x, p.y)).abs() < 1e-9, "z {z} at {p:?}");
        }
    }
    assert!(hits > 400, "most positions are inside the surface ({hits})");
    assert!(tin.elevation(Vec2::new(-5.0, -5.0)).is_none());
    assert!(tin.elevation(Vec2::new(f64::NAN, 0.0)).is_none());
    let (slope, aspect) = tin.slope_aspect(Vec2::new(500.0, 300.0)).unwrap();
    assert!((slope - 0.05f64.hypot(0.02)).abs() < 1e-9);
    // The plane rises towards +x and falls towards +y: downhill is (-0.05, +0.02).
    assert!((aspect - (0.02f64).atan2(-0.05)).abs() < 1e-9);
}

#[test]
fn areas_of_a_tilted_square() {
    let pts = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 10.0), Vec3::new(10.0, 10.0, 10.0), Vec3::new(0.0, 10.0, 0.0)];
    let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
    assert!((tin.area_2d() - 100.0).abs() < 1e-9);
    assert!((tin.area_3d() - 100.0 * 2f64.sqrt()).abs() < 1e-9);
    assert_eq!(tin.z_range(), Some((0.0, 10.0)));
}

#[test]
fn max_edge_drops_long_triangles() {
    let mut pts = vec![];
    for i in 0..5 {
        for j in 0..5 {
            pts.push(Vec3::new(i as f64, j as f64, 0.0));
            pts.push(Vec3::new(100.0 + i as f64, j as f64, 0.0));
        }
    }
    let all = Tin::build(&pts, &TinOptions::default()).unwrap();
    let cut = Tin::build(&pts, &TinOptions { max_edge: Some(2.0), ..TinOptions::default() }).unwrap();
    assert!(cut.triangles.len() < all.triangles.len());
    assert!((cut.area_2d() - 2.0 * 16.0).abs() < 1e-9);
    assert!(cut.elevation(Vec2::new(50.0, 2.0)).is_none(), "no surface across the gap");
}

#[test]
fn a_breakline_becomes_an_edge() {
    let pts = random_points(400, 31);
    // A long diagonal that the plain Delaunay triangulation certainly crosses edges of.
    let line = vec![Vec3::new(50.0, 40.0, 5.0), Vec3::new(500.0, 300.0, 9.0), Vec3::new(900.0, 80.0, 7.0)];
    let tin = Tin::build(&pts, &TinOptions { breaklines: vec![line.clone()], ..TinOptions::default() }).unwrap();
    assert_manifold(&tin);
    let find = |p: Vec3| tin.points.iter().position(|q| q.xy() == p.xy()).unwrap() as u32;
    let ids: Vec<u32> = line.iter().map(|p| find(*p)).collect();
    let edges: std::collections::HashSet<(u32, u32)> = tin.triangles.iter().flat_map(|t| (0..3).map(move |i| (t[i], t[(i + 1) % 3]))).collect();
    for w in ids.windows(2) {
        assert!(edges.contains(&(w[0], w[1])) || edges.contains(&(w[1], w[0])), "breakline segment {w:?} is not an edge");
    }
    let constrained = |a: u32, b: u32| ids.windows(2).any(|w| (w[0] == a && w[1] == b) || (w[0] == b && w[1] == a));
    assert_delaunay(&tin, &constrained);
    let h = hull_area(&tin.points);
    assert!((tin.area_2d() - h).abs() <= 1e-9 * h);
    // The breakline's own elevation survives.
    assert_eq!(tin.points[ids[1] as usize].z, 9.0);
}

#[test]
fn many_breaklines_keep_the_surface_whole() {
    let pts = random_points(600, 41);
    let mut r = Rng(77);
    let mut lines = Vec::new();
    for k in 0..6 {
        // Parallel breaklines never cross.
        let y = 60.0 + k as f64 * 90.0;
        let a = Vec3::new(30.0 + r.next() * 50.0, y + r.next() * 20.0, 3.0);
        let b = Vec3::new(800.0 + r.next() * 100.0, y + r.next() * 20.0, 6.0);
        lines.push(vec![a, b]);
    }
    let tin = Tin::build(&pts, &TinOptions { breaklines: lines.clone(), ..TinOptions::default() }).unwrap();
    assert_manifold(&tin);
    let edges: std::collections::HashSet<(u32, u32)> = tin.triangles.iter().flat_map(|t| (0..3).map(move |i| (t[i], t[(i + 1) % 3]))).collect();
    for l in &lines {
        let ids: Vec<u32> = l.iter().map(|p| tin.points.iter().position(|q| q.xy() == p.xy()).unwrap() as u32).collect();
        assert!(edges.contains(&(ids[0], ids[1])) || edges.contains(&(ids[1], ids[0])));
    }
    let h = hull_area(&tin.points);
    assert!((tin.area_2d() - h).abs() <= 1e-9 * h);
}

#[test]
fn a_breakline_through_a_point_is_split_there() {
    let mut pts = random_points(100, 51);
    pts.push(Vec3::new(100.0, 100.0, 0.0));
    pts.push(Vec3::new(200.0, 100.0, 0.0));
    pts.push(Vec3::new(300.0, 100.0, 0.0));
    let line = vec![Vec3::new(100.0, 100.0, 1.0), Vec3::new(300.0, 100.0, 1.0)];
    let tin = Tin::build(&pts, &TinOptions { breaklines: vec![line], ..TinOptions::default() }).unwrap();
    assert_manifold(&tin);
    let find = |x: f64| tin.points.iter().position(|q| q.x == x && q.y == 100.0).unwrap() as u32;
    let edges: std::collections::HashSet<(u32, u32)> = tin.triangles.iter().flat_map(|t| (0..3).map(move |i| (t[i], t[(i + 1) % 3]))).collect();
    for (a, b) in [(100.0, 200.0), (200.0, 300.0)] {
        let (a, b) = (find(a), find(b));
        assert!(edges.contains(&(a, b)) || edges.contains(&(b, a)));
    }
}

#[test]
fn crossing_breaklines_are_refused() {
    let pts = random_points(200, 61);
    let a = vec![Vec3::new(100.0, 100.0, 1.0), Vec3::new(700.0, 500.0, 1.0)];
    let b = vec![Vec3::new(100.0, 500.0, 2.0), Vec3::new(700.0, 100.0, 2.0)];
    let r = Tin::build(&pts, &TinOptions { breaklines: vec![a, b], ..TinOptions::default() });
    assert!(matches!(r, Err(Error::CrossingBreaklines { .. })), "{r:?}");
}

#[test]
fn from_mesh_checks_indices_and_fixes_orientation() {
    let pts = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 1.0)];
    let t = Tin::from_mesh(pts.clone(), vec![[0, 2, 1], [0, 1, 1]]).unwrap();
    assert_eq!(t.triangles, vec![[0, 1, 2]], "clockwise triangle reversed, flat one dropped");
    assert!(Tin::from_mesh(pts, vec![[0, 1, 9]]).is_err());
}

#[test]
fn huge_and_tiny_coordinates_still_triangulate() {
    // UTM-sized coordinates with centimetre detail, and a very small site.
    let big: Vec<Vec3> = random_points(300, 71).into_iter().map(|p| Vec3::new(500_000.0 + p.x, 4_500_000.0 + p.y, p.z)).collect();
    let tin = Tin::build(&big, &TinOptions::default()).unwrap();
    assert_manifold(&tin);
    let small: Vec<Vec3> = random_points(300, 72).into_iter().map(|p| Vec3::new(p.x * 1e-6, p.y * 1e-6, p.z)).collect();
    assert_manifold(&Tin::build(&small, &TinOptions::default()).unwrap());
}
