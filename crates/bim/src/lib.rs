// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forja's building engine: parametric walls, slabs, columns and beams, their quantities, budgets
//! and IFC files, with no UI.
//!
//! * [`element`]: the elements, defined by parameters (a wall by its centre line, thickness and
//!   height, with doors and windows) and built into plan profiles that extrude to solids.
//! * [`geometry`]: mitred wall outlines, polygon area and the simple-polygon check.
//! * [`quantity`]: lengths, areas and volumes of each element, and the takeoff that groups them.
//! * [`budget`]: unit prices applied to a takeoff.
//! * [`mesh`]: parts that arrive as triangle meshes, kept as they came and measured only when closed.
//! * [`ifc`]: IFC4 files (ISO 16739-1, STEP physical file) written and read.
//!
//! Every input is hostile: sizes are capped, every number is checked for being finite, and an
//! element that cannot be built (a wall that folds over itself, an opening that does not fit) is an
//! [`Error`], never a plausible-looking wrong answer.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod bc3;
pub mod budget;
pub mod element;
mod error;
pub mod geometry;
pub mod ifc;
pub mod mesh;
pub mod quantity;
pub mod step;

pub use budget::{Budget, Measure, Price, Surcharges, budget, budget_csv};
pub use element::{DoorSymbol, Element, Form, Kind, Opening, OpeningKind, Profile, Swing};
pub use error::{Error, Result};
pub use mesh::Mesh;
pub use quantity::{Quantities, Row, quantities, takeoff, takeoff_csv};
