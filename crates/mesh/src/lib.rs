// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forja's mesh engine: triangle meshes and the file formats that carry them, with no UI and no
//! I/O of its own.
//!
//! * [`Mesh`]: vertices and triangles, with area, enclosed volume, bounds and a watertightness
//!   report ([`Mesh::check`]).
//! * [`obj`]: Wavefront OBJ reader and writer (polygons are fanned into triangles).
//! * [`stl`]: STL reader (ASCII or binary, detected by size) and writer (both).
//!
//! Every input is hostile: counts are capped, indices are checked, and coordinates must be
//! finite. A file that cannot be read is an [`Error`] that says where.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod error;
mod mesh;
pub mod obj;
pub mod stl;

pub use error::{Error, Result};
pub use mesh::{Check, MAX_TRIANGLES, MAX_VERTICES, Mesh};
