// SPDX-License-Identifier: MIT OR Apache-2.0
use thiserror::Error;

/// Why a mesh or a mesh file could not be used.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum Error {
    /// The file is not valid, with where and why.
    #[error("{0}")]
    Format(String),
    /// More input than the engine accepts.
    #[error("{what} is too large: {got} (the limit is {limit})")]
    TooLarge { what: &'static str, got: usize, limit: usize },
    /// The file holds no triangles.
    #[error("the file holds no triangles")]
    Empty,
}

pub type Result<T> = std::result::Result<T, Error>;
