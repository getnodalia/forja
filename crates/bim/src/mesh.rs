// SPDX-License-Identifier: MIT OR Apache-2.0
//! Parts of a building that arrive as a triangle mesh: what most tools write for anything that is
//! not a plain extrusion (the real IFC files from other programs are mostly like this). A mesh is
//! kept exactly as it came, with the IFC class, name, level and material it was filed under, and
//! measured honestly: its volume only when it is a closed surface.

use std::collections::HashMap;

use crate::error::{Error, Result, finite};

/// Most vertices one part may have.
pub const MAX_VERTICES: usize = 1_000_000;
/// Most triangles one part may have.
pub const MAX_TRIANGLES: usize = 2_000_000;
/// The IFC classes a mesh part is written back as. They share one constructor shape in IFC4, so
/// the class survives a round trip; anything else is filed as a proxy and says so.
pub const CLASSES: &[&str] = &[
    "IFCWALL",
    "IFCSLAB",
    "IFCBEAM",
    "IFCCOLUMN",
    "IFCROOF",
    "IFCMEMBER",
    "IFCFOOTING",
    "IFCRAILING",
    "IFCPLATE",
    "IFCCOVERING",
    "IFCCURTAINWALL",
    "IFCBUILDINGELEMENTPROXY",
];

/// A triangle mesh with the identity of the building part it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// The IFC class in upper case, such as `IFCWALL`.
    pub class: String,
    pub name: String,
    pub level: String,
    pub material: String,
    /// World coordinates in drawing units.
    pub vertices: Vec<[f64; 3]>,
    /// Corner indices into `vertices`, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

/// What a mesh measures, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Surface area, m².
    pub area: f64,
    /// Enclosed volume, m³: `None` when the surface is not closed, because then it encloses nothing.
    pub volume: Option<f64>,
    /// Whether every edge is shared by exactly two triangles that traverse it in opposite directions.
    pub closed: bool,
}

impl Mesh {
    pub fn validate(&self) -> Result<()> {
        if self.vertices.len() > MAX_VERTICES {
            return Err(Error::TooLarge { what: "mesh vertices", got: self.vertices.len(), limit: MAX_VERTICES });
        }
        if self.triangles.len() > MAX_TRIANGLES {
            return Err(Error::TooLarge { what: "mesh triangles", got: self.triangles.len(), limit: MAX_TRIANGLES });
        }
        if self.triangles.is_empty() {
            return Err(Error::Invalid("a mesh needs at least one triangle".into()));
        }
        for text in [&self.class, &self.name, &self.level, &self.material] {
            if text.chars().count() > 255 || text.chars().any(char::is_control) {
                return Err(Error::Invalid("a mesh's class, name, level and material are at most 255 characters with no control characters".into()));
            }
        }
        for v in &self.vertices {
            for c in v {
                finite("a mesh vertex", *c)?;
                if c.abs() > 1.0e9 {
                    return Err(Error::Invalid("a mesh vertex is outside ±1e9".into()));
                }
            }
        }
        let n = self.vertices.len();
        if self.triangles.iter().any(|t| t.iter().any(|i| *i as usize >= n)) {
            return Err(Error::Invalid("a triangle names a vertex that does not exist".into()));
        }
        Ok(())
    }

    /// The IFC class it is written as: its own when IFC4 files it with the common constructor,
    /// a building element proxy otherwise.
    pub fn written_class(&self) -> &str {
        CLASSES.iter().copied().find(|c| *c == self.class).unwrap_or("IFCBUILDINGELEMENTPROXY")
    }

    /// Area and volume with `metres` metres per drawing unit.
    pub fn measure(&self, metres: f64) -> Measure {
        // Measured from the first vertex: far from the origin, the volume formula would otherwise
        // subtract huge, nearly equal numbers.
        let o = self.vertices.first().copied().unwrap_or([0.0; 3]);
        let at = |i: u32| {
            let v = self.vertices.get(i as usize).copied().unwrap_or(o);
            [v[0] - o[0], v[1] - o[1], v[2] - o[2]]
        };
        let (mut area, mut six_volume) = (0.0, 0.0);
        // Per undirected edge: how many triangles use it, and the net direction they cross it in.
        let mut edges: HashMap<(u32, u32), (u32, i32)> = HashMap::new();
        for t in &self.triangles {
            let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            area += 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            six_volume += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
            for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (key, dir) = if p < q { ((p, q), 1) } else { ((q, p), -1) };
                let e = edges.entry(key).or_insert((0, 0));
                e.0 += 1;
                e.1 += dir;
            }
        }
        // Closed and consistently wound: every edge is shared by two triangles that cross it in
        // opposite directions.
        let closed = edges.values().all(|(n, net)| *n == 2 && *net == 0);
        let m = metres;
        Measure { area: area * m * m, volume: closed.then(|| (six_volume / 6.0).abs() * m * m * m), closed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(size: f64, flip: bool) -> Mesh {
        let v =
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]];
        let mut t: Vec<[u32; 3]> =
            vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]];
        if flip {
            t.iter_mut().for_each(|t| t.swap(1, 2));
        }
        Mesh {
            class: "IFCWALL".into(),
            name: "Block".into(),
            level: String::new(),
            material: String::new(),
            vertices: v.iter().map(|p| [p[0] * size, p[1] * size, p[2] * size]).collect(),
            triangles: t,
        }
    }

    #[test]
    fn a_closed_cube_encloses_its_volume_whichever_way_it_is_wound() {
        for flip in [false, true] {
            let m = cube(2.0, flip).measure(1.0);
            assert!(m.closed);
            assert!((m.volume.unwrap() - 8.0).abs() < 1e-9 && (m.area - 24.0).abs() < 1e-9, "{m:?}");
        }
        // Millimetres: a 2 000-unit cube is 8 m³.
        let m = cube(2000.0, false).measure(0.001);
        assert!((m.volume.unwrap() - 8.0).abs() < 1e-6);
    }

    #[test]
    fn a_small_part_far_from_the_origin_keeps_its_volume() {
        let mut m = cube(0.5, false);
        for v in &mut m.vertices {
            v[0] += 4.0e5;
            v[1] += 7.0e5;
            v[2] += 120.0;
        }
        assert!((m.measure(1.0).volume.unwrap() - 0.125).abs() < 1e-12);
    }

    #[test]
    fn an_open_or_inconsistent_surface_has_an_area_and_no_volume() {
        let mut open = cube(1.0, false);
        open.triangles.pop();
        let m = open.measure(1.0);
        assert!(!m.closed && m.volume.is_none() && m.area > 0.0, "{m:?}");
        // One triangle turned the wrong way is not a closed surface either.
        let mut twisted = cube(1.0, false);
        if let Some(t) = twisted.triangles.get_mut(0) {
            t.swap(1, 2);
        }
        assert!(twisted.measure(1.0).volume.is_none());
    }

    #[test]
    fn bad_meshes_are_rejected() {
        let mut m = cube(1.0, false);
        m.triangles.push([0, 1, 99]);
        assert!(m.validate().is_err());
        let mut m = cube(1.0, false);
        m.vertices[0][0] = f64::NAN;
        assert!(m.validate().is_err());
        let mut m = cube(1.0, false);
        m.triangles.clear();
        assert!(m.validate().is_err());
        assert!(cube(1.0, false).validate().is_ok());
    }

    #[test]
    fn unknown_classes_are_written_as_proxies() {
        let mut m = cube(1.0, false);
        assert_eq!(m.written_class(), "IFCWALL");
        m.class = "IFCFLOWTERMINAL".into();
        assert_eq!(m.written_class(), "IFCBUILDINGELEMENTPROXY");
    }
}
