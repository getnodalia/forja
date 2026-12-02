// SPDX-License-Identifier: MIT OR Apache-2.0
//! Contour lines of a surface.
//!
//! Each triangle that a level cuts gives one segment; segments are joined end to end through the
//! triangle edges they cross (an edge is the same crossing for both triangles on it, so the
//! joining is exact and never depends on comparing coordinates). A vertex exactly at a level
//! counts as just above it, so a contour never runs along an edge.

use std::collections::HashMap;

use forja_geom::Vec2;

use crate::tin::Tin;
use crate::{Error, Result, error::finite};

/// Most levels one call makes.
pub const MAX_LEVELS: usize = 20_000;

/// One contour: a polyline of constant elevation.
#[derive(Clone, Debug, PartialEq)]
pub struct ContourLine {
    pub level: f64,
    pub points: Vec<Vec2>,
    /// The line comes back to its start (the last point is not repeated).
    pub closed: bool,
}

/// The multiples of `interval` (offset by `base`) between `lo` and `hi`.
pub fn levels(lo: f64, hi: f64, interval: f64, base: f64) -> Result<Vec<f64>> {
    let (lo, hi, interval, base) = (
        finite("the lowest elevation", lo)?,
        finite("the highest elevation", hi)?,
        finite("the contour interval", interval)?,
        finite("the base elevation", base)?,
    );
    if interval <= 0.0 {
        return Err(Error::Invalid("the contour interval must be greater than zero".into()));
    }
    let first = ((lo - base) / interval).ceil();
    let last = ((hi - base) / interval).floor();
    let n = if last >= first { last - first + 1.0 } else { 0.0 };
    if n > MAX_LEVELS as f64 {
        return Err(Error::TooLarge { what: "the number of contour levels", got: n as usize, limit: MAX_LEVELS });
    }
    Ok((0..n as usize).map(|i| base + (first + i as f64) * interval).collect())
}

/// The contours of `tin` at each of `levels`, in level order.
pub fn contours(tin: &Tin, levels: &[f64]) -> Result<Vec<ContourLine>> {
    if levels.len() > MAX_LEVELS {
        return Err(Error::TooLarge { what: "the number of contour levels", got: levels.len(), limit: MAX_LEVELS });
    }
    let mut out = Vec::new();
    for &level in levels {
        finite("a contour level", level)?;
        out.extend(level_lines(tin, level));
    }
    Ok(out)
}

type EdgeKey = (u32, u32);

fn level_lines(tin: &Tin, level: f64) -> Vec<ContourLine> {
    let z = |i: u32| tin.points.get(i as usize).map_or(f64::NAN, |p| p.z);
    // For each cut triangle: the two edges it is cut through.
    let mut segments: Vec<(EdgeKey, EdgeKey)> = Vec::new();
    for t in &tin.triangles {
        let above: [bool; 3] = [z(t[0]) >= level, z(t[1]) >= level, z(t[2]) >= level];
        if above[0] == above[1] && above[1] == above[2] {
            continue;
        }
        let cut: Vec<EdgeKey> = (0..3).filter(|&i| above[i] != above[(i + 1) % 3]).map(|i| edge(t[i], t[(i + 1) % 3])).collect();
        if let [a, b] = cut[..] {
            segments.push((a, b));
        }
    }
    // Each edge is the end of at most two segments.
    let mut ends: HashMap<EdgeKey, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        ends.entry(*a).or_default().push(i);
        ends.entry(*b).or_default().push(i);
    }
    let point = |k: EdgeKey| crossing(tin, k, level);
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    // Open lines first (they start at an edge with one segment), then whatever is left is closed.
    let mut starts: Vec<usize> = (0..segments.len()).filter(|&i| ends[&segments[i].0].len() == 1 || ends[&segments[i].1].len() == 1).collect();
    starts.extend(0..segments.len());
    for s in starts {
        if used[s] {
            continue;
        }
        let (a, b) = segments[s];
        let (first, mut next) = if ends[&a].len() == 1 {
            (a, b)
        } else if ends[&b].len() == 1 {
            (b, a)
        } else {
            (a, b)
        };
        used[s] = true;
        let mut keys = vec![first, next];
        let mut closed = false;
        while let Some(&n) = ends[&next].iter().find(|&&j| !used[j]) {
            used[n] = true;
            let (x, y) = segments[n];
            next = if x == next { y } else { x };
            if next == first {
                closed = true;
                break;
            }
            keys.push(next);
        }
        if closed {
            keys.pop();
        }
        lines.push(ContourLine { level, points: keys.into_iter().filter_map(point).collect(), closed });
    }
    lines
}

fn edge(a: u32, b: u32) -> EdgeKey {
    (a.min(b), a.max(b))
}

fn crossing(tin: &Tin, k: EdgeKey, level: f64) -> Option<Vec2> {
    let (a, b) = (*tin.points.get(k.0 as usize)?, *tin.points.get(k.1 as usize)?);
    let t = if b.z == a.z { 0.0 } else { (level - a.z) / (b.z - a.z) };
    Some(a.xy().lerp(b.xy(), t.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use forja_geom::Vec3;

    use super::*;
    use crate::tin::TinOptions;

    fn cone(n: usize) -> Tin {
        // A cone of height 100 and base radius 100, on a jittered grid of points.
        let mut pts = Vec::new();
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (-120.0 + 240.0 * i as f64 / n as f64, -120.0 + 240.0 * j as f64 / n as f64);
                let (x, y) = (x + ((i * 7 + j * 3) % 5) as f64 * 0.31, y + ((i * 5 + j * 11) % 7) as f64 * 0.27);
                pts.push(Vec3::new(x, y, (100.0 - x.hypot(y)).max(0.0)));
            }
        }
        Tin::build(&pts, &TinOptions::default()).unwrap()
    }

    #[test]
    fn levels_are_the_multiples_of_the_interval() {
        assert_eq!(levels(0.3, 5.2, 1.0, 0.0).unwrap(), vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(levels(10.0, 12.0, 1.0, 0.5).unwrap(), vec![10.5, 11.5]);
        assert!(levels(0.0, 1.0, 0.0, 0.0).is_err());
        assert!(levels(0.0, 1.0, f64::NAN, 0.0).is_err());
        assert!(levels(0.0, 1e12, 1.0, 0.0).is_err(), "a million levels are refused");
        assert!(levels(5.0, 1.0, 1.0, 0.0).unwrap().is_empty());
    }

    #[test]
    fn the_contours_of_a_cone_are_circles_of_the_right_radius() {
        let tin = cone(60);
        let lines = contours(&tin, &[20.0, 50.0, 80.0]).unwrap();
        assert_eq!(lines.len(), 3, "one closed line per level");
        for l in &lines {
            assert!(l.closed);
            let r = 100.0 - l.level;
            for p in &l.points {
                assert!((p.len() - r).abs() < 1.0, "level {} point at radius {} (expected {r})", l.level, p.len());
            }
            // The length of a polygon inscribed in the circle is close to 2*pi*r.
            let len: f64 = (0..l.points.len()).map(|i| l.points[i].dist(l.points[(i + 1) % l.points.len()])).sum();
            assert!((len - std::f64::consts::TAU * r).abs() < 0.02 * r, "level {} length {len}", l.level);
        }
    }

    #[test]
    fn a_plane_gives_straight_open_lines_that_end_on_the_hull() {
        let pts: Vec<Vec3> = (0..=10).flat_map(|i| (0..=10).map(move |j| Vec3::new(i as f64, j as f64, i as f64 * 2.0 + 0.5))).collect();
        let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
        let lines = contours(&tin, &[5.0, 11.0]).unwrap();
        assert_eq!(lines.len(), 2);
        for l in &lines {
            assert!(!l.closed);
            let x = (l.level - 0.5) / 2.0;
            assert!(l.points.iter().all(|p| (p.x - x).abs() < 1e-9));
            let ys: Vec<f64> = l.points.iter().map(|p| p.y).collect();
            assert!((ys.iter().cloned().fold(f64::INFINITY, f64::min) - 0.0).abs() < 1e-9);
            assert!((ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - 10.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_level_on_a_vertex_makes_no_line_along_an_edge() {
        let pts: Vec<Vec3> = (0..=4).flat_map(|i| (0..=4).map(move |j| Vec3::new(i as f64, j as f64, if i == 2 { 3.0 } else { 0.0 }))).collect();
        let tin = Tin::build(&pts, &TinOptions::default()).unwrap();
        // The ridge along x = 2 is exactly at level 3: each side's line ends on the ridge, as one
        // polyline per side and not a pile of zero-length segments.
        let lines = contours(&tin, &[3.0]).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.points.len() >= 5 && l.points.iter().all(|p| p.x == 2.0)));
        assert!(contours(&tin, &[f64::NAN]).is_err());
        assert!(contours(&tin, &[100.0]).unwrap().is_empty());
    }
}
