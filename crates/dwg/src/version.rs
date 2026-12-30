// SPDX-License-Identifier: MIT OR Apache-2.0
//! The versions of the format this reader decodes, oldest first, so what changed in one can be
//! asked for with a comparison.

/// A version of the DWG format, by the release of AutoCAD that introduced it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    /// `AC1015`.
    #[default]
    R2000,
    /// `AC1018`: compressed sections in pages.
    R2004,
    /// `AC1021`: text apart from the data, as UTF-16. It has a container of its own.
    R2007,
    /// `AC1024`: handles counted apart from the data.
    R2010,
    /// `AC1027`.
    R2013,
    /// `AC1032`.
    R2018,
}

impl Version {
    /// The version with this code at the start of the file, if this reader decodes it.
    pub fn from_code(code: &str) -> Option<Version> {
        Some(match code {
            "AC1015" => Version::R2000,
            "AC1018" => Version::R2004,
            "AC1021" => Version::R2007,
            "AC1024" => Version::R2010,
            "AC1027" => Version::R2013,
            "AC1032" => Version::R2018,
            _ => return None,
        })
    }

    /// The code at the start of the file.
    pub fn code(self) -> &'static str {
        match self {
            Version::R2000 => "AC1015",
            Version::R2004 => "AC1018",
            Version::R2007 => "AC1021",
            Version::R2010 => "AC1024",
            Version::R2013 => "AC1027",
            Version::R2018 => "AC1032",
        }
    }
}
