// SPDX-License-Identifier: MIT OR Apache-2.0
//! Wavefront OBJ: `v` vertices and `f` faces. Texture coordinates, normals, groups, materials and
//! everything else are ignored. Faces of more than three corners are fanned from the first, which
//! is exact for convex faces.

use std::fmt::Write as _;

use forja_geom::Vec3;

use crate::mesh::{MAX_TRIANGLES, MAX_VERTICES};
use crate::{Error, Mesh, Result};

/// Reads the triangles of an OBJ file.
pub fn read(text: &str) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => read_vertex(&mut mesh, words, n + 1)?,
            Some("f") => read_face(&mut mesh, words, n + 1)?,
            _ => {}
        }
    }
    mesh.validate()?;
    Ok(mesh)
}

fn read_vertex<'a>(mesh: &mut Mesh, mut w: impl Iterator<Item = &'a str>, line: usize) -> Result<()> {
    if mesh.vertices.len() >= MAX_VERTICES {
        return Err(Error::TooLarge { what: "the file's vertex list", got: mesh.vertices.len() + 1, limit: MAX_VERTICES });
    }
    let mut num = || -> Result<f64> {
        let v: f64 = w.next().and_then(|t| t.parse().ok()).ok_or_else(|| Error::Format(format!("line {line}: a vertex needs three numbers")))?;
        if v.is_finite() { Ok(v) } else { Err(Error::Format(format!("line {line}: a coordinate is not a finite number"))) }
    };
    let p = Vec3 { x: num()?, y: num()?, z: num()? };
    mesh.vertices.push(p);
    Ok(())
}

fn read_face<'a>(mesh: &mut Mesh, w: impl Iterator<Item = &'a str>, line: usize) -> Result<()> {
    let count = mesh.vertices.len();
    let mut corners: Vec<u32> = Vec::new();
    for tok in w {
        let first = tok.split('/').next().unwrap_or("");
        let n: i64 = first.parse().map_err(|_| Error::Format(format!("line {line}: `{tok}` is not a vertex index")))?;
        let idx = if n > 0 { n - 1 } else { i64::try_from(count).unwrap_or(i64::MAX).saturating_add(n) };
        let i = usize::try_from(idx).ok().filter(|&i| i < count).ok_or_else(|| Error::Format(format!("line {line}: vertex {n} does not exist")))?;
        corners.push(u32::try_from(i).map_err(|_| Error::Format(format!("line {line}: vertex index out of range")))?);
        if corners.len() > 4096 {
            return Err(Error::Format(format!("line {line}: a face with more than 4096 corners")));
        }
    }
    if corners.len() < 3 {
        return Err(Error::Format(format!("line {line}: a face needs at least three vertices")));
    }
    for k in 1..corners.len() - 1 {
        if mesh.triangles.len() >= MAX_TRIANGLES {
            return Err(Error::TooLarge { what: "the file's face list", got: mesh.triangles.len() + 1, limit: MAX_TRIANGLES });
        }
        mesh.triangles.push([corners[0], corners[k], corners[k + 1]]);
    }
    Ok(())
}

/// Writes the mesh as OBJ text, with 1-based face indices.
pub fn write(mesh: &Mesh, name: &str) -> String {
    let mut out = String::with_capacity(mesh.vertices.len() * 32 + mesh.triangles.len() * 24 + 64);
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let _ = writeln!(out, "# Forja mesh export\no {}", if clean.trim().is_empty() { "mesh" } else { clean.trim() });
    for v in &mesh.vertices {
        let _ = writeln!(out, "v {} {} {}", v.x, v.y, v.z);
    }
    for t in &mesh.triangles {
        let _ = writeln!(out, "f {} {} {}", t[0] + 1, t[1] + 1, t[2] + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quad_is_fanned_into_two_triangles_and_slashes_are_ignored() {
        let m = read("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 1\nf 1/1/1 2/2/1 3/3/1 4/4/1\n").unwrap();
        assert_eq!(m.triangles, vec![[0, 1, 2], [0, 2, 3]]);
        assert!((m.area() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn negative_indices_count_from_the_end() {
        let m = read("v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n").unwrap();
        assert_eq!(m.triangles, vec![[0, 1, 2]]);
    }

    #[test]
    fn bad_files_say_where() {
        assert!(read("v 0 0\n").unwrap_err().to_string().contains("line 1"));
        assert!(read("v 0 0 0\nf 1 2 3\n").unwrap_err().to_string().contains("line 2"));
        assert!(read("v 0 0 NaN\n").is_err());
        assert!(read("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2\n").is_err());
        assert_eq!(read("# nothing\n"), Err(Error::Empty));
    }

    #[test]
    fn writing_then_reading_gives_the_same_mesh() {
        let m = crate::mesh::tests::cube();
        let back = read(&write(&m, "cube")).unwrap();
        assert_eq!(back, m);
    }
}
