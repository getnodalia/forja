// SPDX-License-Identifier: MIT OR Apache-2.0
//! STL, ASCII and binary. The reader tells them apart by size (a binary file is exactly
//! 84 + 50 × count bytes) and merges vertices that match exactly. Binary STL stores single
//! precision, so a written mesh comes back rounded to f32.

use std::collections::HashMap;
use std::fmt::Write as _;

use forja_geom::Vec3;

use crate::mesh::MAX_TRIANGLES;
use crate::{Error, Mesh, Result};

const HEADER: usize = 80;
const RECORD: usize = 50;

/// Reads an STL file (binary or ASCII).
pub fn read(bytes: &[u8]) -> Result<Mesh> {
    let mesh = match binary_count(bytes) {
        Some(n) => read_binary(bytes, n)?,
        None => read_ascii(std::str::from_utf8(bytes).map_err(|_| Error::Format("the file is neither a binary STL nor ASCII text".into()))?)?,
    };
    mesh.validate()?;
    Ok(mesh)
}

/// The triangle count when the size says this is a binary file.
fn binary_count(bytes: &[u8]) -> Option<usize> {
    let n = u32::from_le_bytes(bytes.get(HEADER..HEADER + 4)?.try_into().ok()?) as usize;
    (n.checked_mul(RECORD)?.checked_add(HEADER + 4)? == bytes.len()).then_some(n)
}

fn f32_at(b: &[u8], at: usize) -> Option<f64> {
    Some(f64::from(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)))
}

fn read_binary(bytes: &[u8], n: usize) -> Result<Mesh> {
    if n > MAX_TRIANGLES {
        return Err(Error::TooLarge { what: "the file", got: n, limit: MAX_TRIANGLES });
    }
    let mut mesh = Mesh::default();
    let mut index = HashMap::new();
    for i in 0..n {
        let base = HEADER + 4 + i * RECORD + 12;
        let mut v = [Vec3 { x: 0.0, y: 0.0, z: 0.0 }; 3];
        for (k, slot) in v.iter_mut().enumerate() {
            let at = base + k * 12;
            let (Some(x), Some(y), Some(z)) = (f32_at(bytes, at), f32_at(bytes, at + 4), f32_at(bytes, at + 8)) else {
                return Err(Error::Format(format!("triangle {} is cut short", i + 1)));
            };
            *slot = Vec3 { x, y, z };
        }
        mesh.push_triangle(&mut index, v[0], v[1], v[2])?;
    }
    Ok(mesh)
}

fn read_ascii(text: &str) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    let mut index = HashMap::new();
    let mut pending: Vec<Vec3> = Vec::with_capacity(3);
    for (n, line) in text.lines().enumerate() {
        let mut w = line.split_whitespace();
        if w.next() != Some("vertex") {
            continue;
        }
        let nums: Vec<f64> = w.filter_map(|t| t.parse().ok()).collect();
        let [x, y, z] = nums[..] else { return Err(Error::Format(format!("line {}: a vertex needs three numbers", n + 1))) };
        pending.push(Vec3 { x, y, z });
        if pending.len() == 3 {
            mesh.push_triangle(&mut index, pending[0], pending[1], pending[2])?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        return Err(Error::Format("the last facet has fewer than three vertices".into()));
    }
    Ok(mesh)
}

fn normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let n = Vec3 { x: b.x - a.x, y: b.y - a.y, z: b.z - a.z }.cross(Vec3 { x: c.x - a.x, y: c.y - a.y, z: c.z - a.z });
    if n.len() > 0.0 { n.normalized() } else { Vec3 { x: 0.0, y: 0.0, z: 0.0 } }
}

/// Writes a binary STL.
pub fn write_binary(mesh: &Mesh, name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + 4 + mesh.triangles.len() * RECORD);
    let mut head = format!("Forja {}", name.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect::<String>()).into_bytes();
    head.resize(HEADER, 0);
    out.extend_from_slice(&head);
    let tris: Vec<[Vec3; 3]> = (0..mesh.triangles.len()).filter_map(|i| mesh.corners(i)).collect();
    out.extend_from_slice(&u32::try_from(tris.len()).unwrap_or(u32::MAX).to_le_bytes());
    for [a, b, c] in tris {
        for p in [normal(a, b, c), a, b, c] {
            for v in [p.x, p.y, p.z] {
                out.extend_from_slice(&(v as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&[0, 0]);
    }
    out
}

/// Writes an ASCII STL.
pub fn write_ascii(mesh: &Mesh, name: &str) -> String {
    let clean: String = name.chars().filter(|c| c.is_ascii_graphic()).collect();
    let name = if clean.is_empty() { "mesh" } else { &clean };
    let mut out = format!("solid {name}\n");
    for [a, b, c] in (0..mesh.triangles.len()).filter_map(|i| mesh.corners(i)) {
        let n = normal(a, b, c);
        let _ = writeln!(out, "  facet normal {} {} {}\n    outer loop", n.x, n.y, n.z);
        for p in [a, b, c] {
            let _ = writeln!(out, "      vertex {} {} {}", p.x, p.y, p.z);
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    let _ = writeln!(out, "endsolid {name}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_round_trips_a_cube() {
        let m = crate::mesh::tests::cube();
        let back = read(&write_binary(&m, "cube")).unwrap();
        assert_eq!(back.triangles.len(), 12);
        assert_eq!(back.vertices.len(), 8);
        assert!(back.check().watertight());
        assert!((back.volume() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn ascii_round_trips_a_cube() {
        let m = crate::mesh::tests::cube();
        let back = read(write_ascii(&m, "cube").as_bytes()).unwrap();
        // Vertices are numbered in order of first use, so compare what the triangles say.
        let corners = |m: &Mesh| (0..m.triangles.len()).filter_map(|i| m.corners(i)).map(|c| c.map(|p| [p.x, p.y, p.z])).collect::<Vec<_>>();
        assert_eq!(corners(&back), corners(&m));
        assert!(back.check().watertight());
    }

    #[test]
    fn a_truncated_or_inconsistent_file_is_an_error() {
        let mut b = write_binary(&crate::mesh::tests::cube(), "x");
        b.truncate(b.len() - 7);
        assert!(read(&b).is_err());
        assert!(read(b"solid x\nvertex 0 0\n").is_err());
        assert!(read(b"solid x\nvertex 0 0 0\nvertex 1 0 0\n").is_err());
        assert!(read(&[0xff; 10]).is_err());
        assert!(read(b"").is_err());
    }

    #[test]
    fn a_huge_declared_count_is_not_allocated() {
        let mut b = vec![0u8; 84];
        b[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&b).is_err());
    }
}
