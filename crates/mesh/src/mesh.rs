// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::HashMap;

use forja_geom::Vec3;

use crate::{Error, Result};

/// Most vertices a mesh takes.
pub const MAX_VERTICES: usize = 4_000_000;
/// Most triangles a mesh takes.
pub const MAX_TRIANGLES: usize = 8_000_000;

/// A triangle mesh: shared vertices and triangles that index them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vec3>,
    /// Triangles as indices into `vertices`, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

/// What [`Mesh::check`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// Edges used by exactly one triangle (holes in the surface).
    pub open_edges: usize,
    /// Edges used by more than two triangles, or twice in the same direction (a fold or a flipped
    /// triangle).
    pub bad_edges: usize,
    /// Triangles with a repeated vertex or zero area.
    pub degenerate: usize,
}

impl Check {
    /// True when the mesh encloses a volume: every edge is shared by exactly two triangles that
    /// walk it in opposite directions.
    pub fn watertight(&self) -> bool {
        self.open_edges == 0 && self.bad_edges == 0
    }
}

impl Mesh {
    /// The index of `p`, adding it when no vertex has exactly its coordinates. `index` is the
    /// lookup the caller keeps while it fills the mesh.
    pub fn intern(&mut self, index: &mut HashMap<[u64; 3], u32>, p: Vec3) -> Result<u32> {
        let key = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        if let Some(&i) = index.get(&key) {
            return Ok(i);
        }
        if self.vertices.len() >= MAX_VERTICES {
            return Err(Error::TooLarge { what: "the mesh", got: self.vertices.len() + 1, limit: MAX_VERTICES });
        }
        let i =
            u32::try_from(self.vertices.len()).map_err(|_| Error::TooLarge { what: "the mesh", got: self.vertices.len(), limit: MAX_VERTICES })?;
        self.vertices.push(p);
        index.insert(key, i);
        Ok(i)
    }

    /// Adds a triangle by its corners, sharing vertices that match exactly.
    pub fn push_triangle(&mut self, index: &mut HashMap<[u64; 3], u32>, a: Vec3, b: Vec3, c: Vec3) -> Result<()> {
        if self.triangles.len() >= MAX_TRIANGLES {
            return Err(Error::TooLarge { what: "the mesh", got: self.triangles.len() + 1, limit: MAX_TRIANGLES });
        }
        let t = [self.intern(index, a)?, self.intern(index, b)?, self.intern(index, c)?];
        self.triangles.push(t);
        Ok(())
    }

    /// The corners of triangle `i`, or `None` for an index outside the mesh.
    pub fn corners(&self, i: usize) -> Option<[Vec3; 3]> {
        let t = self.triangles.get(i)?;
        Some([*self.vertices.get(t[0] as usize)?, *self.vertices.get(t[1] as usize)?, *self.vertices.get(t[2] as usize)?])
    }

    /// Total surface area.
    pub fn area(&self) -> f64 {
        (0..self.triangles.len()).filter_map(|i| self.corners(i)).map(|[a, b, c]| 0.5 * sub(b, a).cross(sub(c, a)).len()).sum()
    }

    /// The volume the mesh encloses: the sum of signed tetrahedra against the origin, taken about
    /// the mesh's own centre so that a far-away part does not cost precision. Positive when the
    /// triangles face outward; meaningful only when [`Check::watertight`].
    pub fn volume(&self) -> f64 {
        let Some([lo, hi]) = self.bounds() else { return 0.0 };
        let o = Vec3 { x: (lo.x + hi.x) / 2.0, y: (lo.y + hi.y) / 2.0, z: (lo.z + hi.z) / 2.0 };
        (0..self.triangles.len()).filter_map(|i| self.corners(i)).map(|[a, b, c]| sub(a, o).dot(sub(b, o).cross(sub(c, o))) / 6.0).sum()
    }

    /// The corners of the box around the mesh (`[min, max]`), or `None` for an empty mesh.
    pub fn bounds(&self) -> Option<[Vec3; 2]> {
        let first = *self.vertices.first()?;
        let mut lo = first;
        let mut hi = first;
        for v in &self.vertices {
            lo = Vec3 { x: lo.x.min(v.x), y: lo.y.min(v.y), z: lo.z.min(v.z) };
            hi = Vec3 { x: hi.x.max(v.x), y: hi.y.max(v.y), z: hi.z.max(v.z) };
        }
        Some([lo, hi])
    }

    /// Looks for holes, folds and degenerate triangles.
    pub fn check(&self) -> Check {
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        let mut out = Check::default();
        for (i, t) in self.triangles.iter().enumerate() {
            let flat =
                t[0] == t[1] || t[1] == t[2] || t[0] == t[2] || self.corners(i).is_none_or(|[a, b, c]| sub(b, a).cross(sub(c, a)).len() == 0.0);
            if flat {
                out.degenerate += 1;
                continue;
            }
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            let back = edges.get(&(b, a)).copied().unwrap_or(0);
            if n > 1 || (n == 1 && back > 1) {
                if a < b {
                    out.bad_edges += 1;
                }
            } else if back == 0 {
                out.open_edges += 1;
            }
        }
        out
    }

    /// Checks that every index names a vertex and every coordinate is finite.
    pub fn validate(&self) -> Result<()> {
        if self.triangles.is_empty() {
            return Err(Error::Empty);
        }
        if self.vertices.iter().any(|v| !v.is_finite()) {
            return Err(Error::Format("a vertex has a coordinate that is not a finite number".into()));
        }
        if self.triangles.iter().any(|t| t.iter().any(|&i| i as usize >= self.vertices.len())) {
            return Err(Error::Format("a triangle names a vertex that does not exist".into()));
        }
        Ok(())
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A unit cube from 12 outward-facing triangles.
    pub(crate) fn cube() -> Mesh {
        let v = |x: f64, y: f64, z: f64| Vec3 { x, y, z };
        let p = [v(0., 0., 0.), v(1., 0., 0.), v(1., 1., 0.), v(0., 1., 0.), v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)];
        let t = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
        Mesh { vertices: p.to_vec(), triangles: t.to_vec() }
    }

    #[test]
    fn a_cube_is_watertight_with_unit_volume_and_area_six() {
        let m = cube();
        assert!(m.check().watertight());
        assert!((m.volume() - 1.0).abs() < 1e-12);
        assert!((m.area() - 6.0).abs() < 1e-12);
    }

    #[test]
    fn a_missing_face_leaves_open_edges() {
        let mut m = cube();
        m.triangles.pop();
        let c = m.check();
        assert!(!c.watertight());
        assert_eq!(c.open_edges, 3);
    }

    #[test]
    fn a_flipped_triangle_is_a_bad_edge_and_inward_volume_is_negative() {
        let mut m = cube();
        m.triangles[0].swap(1, 2);
        assert!(m.check().bad_edges > 0);
        let mut inside_out = cube();
        inside_out.triangles.iter_mut().for_each(|t| t.swap(1, 2));
        assert!((inside_out.volume() + 1.0).abs() < 1e-12);
    }

    #[test]
    fn volume_is_exact_far_from_the_origin() {
        let mut m = cube();
        m.vertices.iter_mut().for_each(|v| v.x += 1.0e9);
        assert!((m.volume() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn validate_rejects_bad_indices_and_nan() {
        let mut m = cube();
        m.triangles[0][0] = 99;
        assert!(m.validate().is_err());
        let mut n = cube();
        n.vertices[0].x = f64::NAN;
        assert!(n.validate().is_err());
        assert_eq!(Mesh::default().validate(), Err(Error::Empty));
    }
}
