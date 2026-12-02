// SPDX-License-Identifier: MIT OR Apache-2.0
use thiserror::Error;

/// Why a civil computation or file could not be used.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum Error {
    /// A number was NaN or infinite, or out of the range the operation accepts.
    #[error("{0}")]
    Invalid(String),
    /// More input than the engine accepts.
    #[error("{what} is too large: {got} (the limit is {limit})")]
    TooLarge { what: &'static str, got: usize, limit: usize },
    /// The points cannot form a surface (fewer than three, or all in a line).
    #[error("the points do not form a surface: {0}")]
    Degenerate(String),
    /// Two breaklines cross, so the surface would have two elevations at one place.
    #[error("breaklines cross near ({x}, {y})")]
    CrossingBreaklines { x: f64, y: f64 },
    /// A file is not valid LandXML (or not valid XML), with where and why.
    #[error("{0}")]
    Format(String),
    /// An alignment or profile whose parts do not join up or overlap.
    #[error("{0}")]
    Geometry(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn finite(what: &str, v: f64) -> Result<f64> {
    if v.is_finite() { Ok(v) } else { Err(Error::Invalid(format!("{what} must be a finite number"))) }
}
