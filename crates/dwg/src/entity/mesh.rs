// SPDX-License-Identifier: MIT OR Apache-2.0
//! Subdivision meshes. Unlike a POLYLINE mesh, the whole topology lives in one
//! object. Keep the face list flat, in DXF order, even for large polygons.

use crate::bits::Bits;
use crate::error::{Error, Result};

/// Level-zero geometry and smoothing settings of an AcDbSubDMesh, version 2.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Whether smoothing blends the creases.
    pub blend: bool,
    /// Number of subdivision steps, never applied during import.
    pub level: u32,
    /// Vertex coordinates before subdivision.
    pub vertices: Vec<[f64; 3]>,
    /// For each face, its size followed by that many zero-based vertex indices.
    pub faces: Vec<u32>,
    /// Pairs of zero-based vertex indices.
    pub edges: Vec<[u32; 2]>,
    /// In edge order. Empty when none are stored.
    pub creases: Vec<f64>,
}

// Even a two-bit zero eventually expands to a DXF tag. Bound the total number of
// components as well as checking each array against the bits left in this object.
fn count(f: &mut Bits<'_>, budget: &mut usize, width: usize) -> Result<usize> {
    let n = f.bl()?;
    let n = f.count(n, 2 * width, "mesh array")?;
    if n > *budget / width {
        return Err(Error::TooLarge("mesh"));
    }
    *budget -= n * width;
    Ok(n)
}

fn index(f: &mut Bits<'_>, vertices: usize) -> Result<u32> {
    let i = f.bl()?;
    if i as usize >= vertices {
        return Err(Error::Invalid("mesh vertex index"));
    }
    Ok(i)
}

fn faces(f: &mut Bits<'_>, mut left: usize, vertices: usize) -> Result<Vec<u32>> {
    let mut list = Vec::with_capacity(left.min(1024));
    while left > 0 {
        let n = f.bl()?;
        if n < 3 || n as usize >= left {
            return Err(Error::Invalid("mesh face size"));
        }
        list.push(n);
        for _ in 0..n {
            list.push(index(f, vertices)?);
        }
        left -= 1 + n as usize;
    }
    Ok(list)
}

pub(super) fn read(f: &mut Bits<'_>) -> Result<Mesh> {
    if f.bs()? != 2 {
        return Err(Error::Invalid("mesh version"));
    }
    let blend = f.bit()?;
    let level = f.bl()?;
    if level > i32::MAX as u32 {
        return Err(Error::Invalid("mesh subdivision level"));
    }
    let mut budget = 1 << 20;
    let n = count(f, &mut budget, 3)?;
    let vertices = f.list(n, |f| {
        let point = f.bd3()?;
        point.into_iter().all(f64::is_finite).then_some(point).ok_or(Error::Invalid("mesh vertex"))
    })?;
    let size = count(f, &mut budget, 1)?;
    let faces = faces(f, size, n)?;
    let edge_count = count(f, &mut budget, 2)?;
    let edges = f.list(edge_count, |f| Ok([index(f, n)?, index(f, n)?]))?;
    let crease_count = count(f, &mut budget, 1)?;
    if crease_count != 0 && crease_count != edge_count {
        return Err(Error::Invalid("mesh crease count"));
    }
    let creases = f.list(crease_count, |f| {
        let v = f.bd()?;
        v.is_finite().then_some(v).ok_or(Error::Invalid("mesh crease"))
    })?;
    if f.bl()? != 0 {
        return Err(Error::Invalid("mesh property overrides"));
    }
    Ok(Mesh { blend, level, vertices, faces, edges, creases })
}
