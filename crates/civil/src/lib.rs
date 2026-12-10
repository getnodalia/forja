// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forja's civil engine: terrain surfaces and road geometry, with no UI and no I/O.
//!
//! * [`tin`]: Delaunay triangulation of survey points with breaklines (constrained edges),
//!   elevation, slope and aspect queries.
//! * [`contour`]: contour lines of a surface, joined into polylines.
//! * [`volume`]: exact cut and fill against a datum, and grid volume between two surfaces.
//! * [`survey`]: survey point files (PNEZD and the other column orders), read and written.
//! * [`corridor`]: assemblies, superelevation, daylighting and earthwork along an alignment and profile.
//! * [`pipes`]: gravity pipe networks: rational-method flow, Manning hydraulics, hydraulic grade line,
//!   design checks and pipe sizing.
//! * [`alignment`]: horizontal alignments of lines, circular arcs and clothoid spirals, with
//!   stationing, offsets and the design of tangent-tangent (PI) alignments.
//!
//! Every input is hostile: sizes are capped, every number is checked for being finite, and a
//! result that cannot be trusted (a spiral too long for its deflection, crossing breaklines, an
//! alignment with a gap) is an [`Error`], never a plausible-looking wrong answer.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod alignment;
pub mod contour;
pub mod corridor;
mod error;
pub mod landxml;
mod landxml_pipes;
pub mod pipes;
pub mod profile;
pub mod survey;
pub mod tin;
pub mod volume;
pub mod xml;
pub use alignment::{Alignment, Element, Frame, PiPoint, PolyPoint, StationOffset};
pub use contour::{ContourLine, contours, levels};
pub use error::{Error, Result};
pub use profile::{Profile, Pvi, VCurve};
pub use tin::{Tin, TinOptions};
pub use volume::{Volume, volume_between, volume_to_datum};
