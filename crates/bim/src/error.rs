// SPDX-License-Identifier: MIT OR Apache-2.0
use thiserror::Error;

/// Why a building element, a quantity or an IFC file could not be used.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum Error {
    /// A number was NaN, infinite or outside the range the operation accepts.
    #[error("{0}")]
    Invalid(String),
    /// More input than the engine accepts.
    #[error("{what} is too large: {got} (the limit is {limit})")]
    TooLarge { what: &'static str, got: usize, limit: usize },
    /// The geometry cannot make a solid (a self-crossing outline, a turn too sharp for the wall).
    #[error("{0}")]
    Geometry(String),
    /// A file is not valid IFC (STEP) text, with where and why.
    #[error("{0}")]
    Format(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn finite(what: &str, v: f64) -> Result<f64> {
    if v.is_finite() { Ok(v) } else { Err(Error::Invalid(format!("{what} must be a finite number"))) }
}

/// `v` when it is a finite number above zero and no more than `max`.
pub(crate) fn positive(what: &str, v: f64, max: f64) -> Result<f64> {
    if v.is_finite() && v > 0.0 && v <= max { Ok(v) } else { Err(Error::Invalid(format!("{what} must be a number above 0 and at most {max}"))) }
}
