// SPDX-License-Identifier: MIT OR Apache-2.0
//! Plan geometry of building elements: polygon area and orientation, the outline of a wall from
//! its centre line, and a check that an outline is a simple polygon.

use forja_geom::Vec2;

use crate::error::{Error, Result};

/// Most vertices of a wall path.
pub const MAX_WALL_VERTICES: usize = 500;
/// Most vertices of a slab or an imported outline.
pub const MAX_POLYGON_VERTICES: usize = 5_000;
/// A corner that would push the mitre further than this many half-thicknesses is refused.
const MITRE_LIMIT: f64 = 8.0;

/// Signed area of a polygon (positive when counter-clockwise).
pub fn signed_area(p: &[Vec2]) -> f64 {
    let mut sum = 0.0;
    for (i, a) in p.iter().enumerate() {
        let b = p.get((i + 1) % p.len()).copied().unwrap_or(*a);
        sum += a.cross(b);
    }
    sum / 2.0
}

/// Length of a closed outline.
pub fn perimeter(p: &[Vec2]) -> f64 {
    p.iter().enumerate().map(|(i, a)| a.dist(p.get((i + 1) % p.len()).copied().unwrap_or(*a))).sum()
}

/// Length of an open path.
pub fn path_length(p: &[Vec2]) -> f64 {
    p.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// `p` counter-clockwise, whichever way it was given.
pub fn counter_clockwise(mut p: Vec<Vec2>) -> Vec<Vec2> {
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    p
}

/// Whether the open segments `a-b` and `c-d` cross at a point interior to both.
fn crosses(a: Vec2, b: Vec2, c: Vec2, d: Vec2, eps: f64) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).cross(r - p);
    let (d1, d2) = (side(a, b, c), side(a, b, d));
    let (d3, d4) = (side(c, d, a), side(c, d, b));
    ((d1 > eps && d2 < -eps) || (d1 < -eps && d2 > eps)) && ((d3 > eps && d4 < -eps) || (d3 < -eps && d4 > eps))
}

/// Error unless the closed outline has no two edges that cross.
pub fn require_simple(what: &str, p: &[Vec2]) -> Result<()> {
    let n = p.len();
    let scale = p.iter().fold(0.0_f64, |m, v| m.max(v.x.abs()).max(v.y.abs())).max(1.0);
    let eps = scale * scale * 1e-12;
    // A vertex lying on an edge that does not meet it: the outline folds onto itself.
    let touch = scale * 1e-9;
    for (i, v) in p.iter().enumerate() {
        for j in 0..n {
            if j == i || (j + 1) % n == i {
                continue;
            }
            let (a, b) = (p[j], p[(j + 1) % n]);
            let ab = b - a;
            let len2 = ab.len2();
            if len2 <= 0.0 {
                continue;
            }
            let t = ((*v - a).dot(ab) / len2).clamp(0.0, 1.0);
            if v.dist(a + ab * t) <= touch {
                return Err(Error::Geometry(format!("{what} touches itself near ({:.3}, {:.3})", v.x, v.y)));
            }
        }
    }
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if crosses(a, b, p[j], p[(j + 1) % n], eps) {
                return Err(Error::Geometry(format!("{what} crosses itself near ({:.3}, {:.3})", a.x, a.y)));
            }
        }
    }
    Ok(())
}

/// Counter-clockwise outline of a wall of `thickness` along `path`, corners mitred.
pub fn wall_outline(path: &[Vec2], thickness: f64) -> Result<Vec<Vec2>> {
    if path.len() < 2 {
        return Err(Error::Invalid("a wall needs at least two points".into()));
    }
    if path.len() > MAX_WALL_VERTICES {
        return Err(Error::TooLarge { what: "wall path", got: path.len(), limit: MAX_WALL_VERTICES });
    }
    let half = thickness / 2.0;
    let mut dirs = Vec::with_capacity(path.len() - 1);
    for w in path.windows(2) {
        let d = w[1] - w[0];
        if d.len() <= thickness * 1e-6 || !d.len().is_finite() {
            return Err(Error::Geometry("a wall segment has no length (two equal points in a row)".into()));
        }
        dirs.push(d.normalized());
    }
    // Normal pointing to the left of the direction of travel.
    let left = |d: Vec2| Vec2::new(-d.y, d.x);
    let mut lefts = Vec::with_capacity(path.len());
    let mut rights = Vec::with_capacity(path.len());
    for (i, p) in path.iter().enumerate() {
        let offset = match (i.checked_sub(1).and_then(|k| dirs.get(k)), dirs.get(i)) {
            (None, Some(d)) | (Some(d), None) => left(*d) * half,
            (Some(d0), Some(d1)) => {
                let (n0, n1) = (left(*d0), left(*d1));
                let denom = 1.0 + n0.dot(n1);
                // denom = 2 cos²(turn/2): the mitre is half / cos(turn/2) long.
                if denom <= 2.0 / (MITRE_LIMIT * MITRE_LIMIT) {
                    return Err(Error::Geometry(format!(
                        "the wall turns too sharply at ({:.3}, {:.3}); end the wall there and start another",
                        p.x, p.y
                    )));
                }
                (n0 + n1) * (half / denom)
            }
            (None, None) => Vec2::new(0.0, 0.0),
        };
        lefts.push(*p + offset);
        rights.push(*p - offset);
    }
    let mut outline = rights;
    outline.extend(lefts.into_iter().rev());
    require_simple("the wall", &outline)?;
    Ok(counter_clockwise(outline))
}

/// Counter-clockwise rectangle of `width` by `depth` centred on `center`, turned by `rotation` radians.
pub fn rectangle(center: Vec2, width: f64, depth: f64, rotation: f64) -> Vec<Vec2> {
    let (hx, hy) = (width / 2.0, depth / 2.0);
    [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)].iter().map(|(x, y)| center + Vec2::new(*x, *y).rotate(rotation)).collect()
}

/// The point at `distance` along `path` and the unit direction there.
pub fn point_along(path: &[Vec2], distance: f64) -> Option<(Vec2, Vec2)> {
    let mut left = distance;
    for w in path.windows(2) {
        let len = w[0].dist(w[1]);
        if left <= len + 1e-9 {
            let d = (w[1] - w[0]).normalized();
            return Some((w[0] + d * left.clamp(0.0, len), d));
        }
        left -= len;
    }
    None
}

/// How far along `path` the point of the path nearest to `p` is.
pub fn project_along(path: &[Vec2], p: Vec2) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    let mut at = 0.0;
    for w in path.windows(2) {
        let d = w[1] - w[0];
        let len = d.len();
        if len > 0.0 {
            let t = ((p - w[0]).dot(d) / (len * len)).clamp(0.0, 1.0);
            let dist = (w[0] + d * t).dist(p);
            if best.is_none_or(|(b, _)| dist < b - 1e-12) {
                best = Some((dist, at + t * len));
            }
        }
        at += len;
    }
    best.map(|(_, along)| along)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_projects_onto_the_nearest_part_of_the_path() {
        let path = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 5.0)];
        assert!((project_along(&path, Vec2::new(4.0, 3.0)).unwrap() - 4.0).abs() < 1e-12);
        assert!((project_along(&path, Vec2::new(12.0, 2.0)).unwrap() - 12.0).abs() < 1e-12);
        assert!((project_along(&path, Vec2::new(-5.0, 0.0)).unwrap()).abs() < 1e-12);
        assert!(project_along(&path[..1], Vec2::new(0.0, 0.0)).is_none());
    }

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn straight_wall_is_a_rectangle() {
        let o = wall_outline(&[v(0.0, 0.0), v(10.0, 0.0)], 0.3).unwrap();
        assert_eq!(o.len(), 4);
        assert!((signed_area(&o) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn mitred_corner_area_is_exact() {
        // An L of two 4 m legs, 0.2 m thick: the outer corner square is included once.
        let o = wall_outline(&[v(0.0, 0.0), v(4.0, 0.0), v(4.0, 4.0)], 0.2).unwrap();
        // centre line 8 m * 0.2 = 1.6, plus the corner: the mitre adds 0.1 * 0.1 on the outside and removes it inside.
        assert!((signed_area(&o) - 1.6).abs() < 1e-9, "{}", signed_area(&o));
    }

    #[test]
    fn clockwise_path_gives_the_same_outline_area() {
        let a = wall_outline(&[v(0.0, 0.0), v(4.0, 0.0), v(4.0, 4.0)], 0.2).unwrap();
        let b = wall_outline(&[v(0.0, 0.0), v(0.0, 4.0), v(4.0, 4.0)], 0.2).unwrap();
        assert!((signed_area(&a) - signed_area(&b)).abs() < 1e-9);
        assert!(signed_area(&b) > 0.0);
    }

    #[test]
    fn hairpin_turn_is_refused() {
        let e = wall_outline(&[v(0.0, 0.0), v(5.0, 0.0), v(0.0, 0.1)], 0.3).unwrap_err();
        assert!(matches!(e, Error::Geometry(_)), "{e}");
        let e = wall_outline(&[v(0.0, 0.0), v(5.0, 0.0), v(0.0, 0.0)], 0.3).unwrap_err();
        assert!(matches!(e, Error::Geometry(_)), "{e}");
    }

    #[test]
    fn short_inner_leg_that_folds_over_itself_is_refused() {
        // Thick wall, tiny leg: the inner offsets cross.
        let e = wall_outline(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 0.2), v(0.0, 0.2)], 1.0).unwrap_err();
        assert!(matches!(e, Error::Geometry(_)), "{e}");
    }

    #[test]
    fn zero_length_segment_and_too_many_points_are_errors() {
        assert!(wall_outline(&[v(0.0, 0.0), v(0.0, 0.0)], 0.3).is_err());
        assert!(wall_outline(&[v(0.0, 0.0)], 0.3).is_err());
        let many: Vec<Vec2> = (0..=MAX_WALL_VERTICES).map(|i| v(i as f64, 0.0)).collect();
        assert!(matches!(wall_outline(&many, 0.3), Err(Error::TooLarge { .. })));
    }

    #[test]
    fn bow_tie_is_not_simple() {
        let bow = [v(0.0, 0.0), v(2.0, 2.0), v(2.0, 0.0), v(0.0, 2.0)];
        assert!(require_simple("the outline", &bow).is_err());
        let sq = [v(0.0, 0.0), v(2.0, 0.0), v(2.0, 2.0), v(0.0, 2.0)];
        assert!(require_simple("the outline", &sq).is_ok());
    }

    #[test]
    fn point_along_walks_the_path() {
        let path = [v(0.0, 0.0), v(4.0, 0.0), v(4.0, 3.0)];
        let (p, d) = point_along(&path, 5.0).unwrap();
        assert!(p.near(v(4.0, 1.0), 1e-12) && d.near(v(0.0, 1.0), 1e-12));
        assert!(point_along(&path, 7.5).is_none());
    }
}
