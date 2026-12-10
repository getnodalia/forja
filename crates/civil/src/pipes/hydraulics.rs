// SPDX-License-Identifier: MIT OR Apache-2.0
//! Open-channel hydraulics of a pipe running part full: Manning's equation on a circular or
//! rectangular section, normal depth, and the friction slope of a given flow.

use crate::error::{Error, Result};

/// The constants that tie the formulas to a system of units. Lengths are in the drawing's unit
/// (metres or feet), flows in the cubic of it per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constants {
    /// 1 for metres, 1.486 for feet.
    pub manning_k: f64,
    /// Gravity, in length per second squared.
    pub g: f64,
    /// Rational method: Q = `rational_k` · C · i · A with i in mm/h and A in hectares (metric), or
    /// in/h and acres (US customary).
    pub rational_k: f64,
}

impl Constants {
    pub const METRIC: Constants = Constants { manning_k: 1.0, g: 9.806_65, rational_k: 1.0 / 360.0 };
    pub const US: Constants = Constants { manning_k: 1.486, g: 32.174, rational_k: 1.0 };
}

/// A pipe's cross-section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Circular { diameter: f64 },
    Rectangular { width: f64, height: f64 },
}

/// Area, wetted perimeter and water-surface width of the flow in a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub area: f64,
    pub perimeter: f64,
    pub top: f64,
}

impl Section {
    /// Hydraulic radius, 0 for an empty section.
    pub fn radius(&self) -> f64 {
        if self.perimeter > 0.0 { self.area / self.perimeter } else { 0.0 }
    }
}

/// Depth of the largest flow of a circular pipe, as a fraction of the diameter. A circular pipe
/// carries more than it does full (1.0757 times) from here to the crown.
const CIRCULAR_MAX_FLOW_DEPTH: f64 = 0.9382;

impl Shape {
    pub fn validate(self) -> Result<()> {
        let ok = |v: f64| v.is_finite() && v > 0.0;
        match self {
            Shape::Circular { diameter } if ok(diameter) => Ok(()),
            Shape::Rectangular { width, height } if ok(width) && ok(height) => Ok(()),
            _ => Err(Error::Invalid("a pipe's size must be a number greater than zero".into())),
        }
    }

    /// Inside height of the pipe.
    pub fn rise(self) -> f64 {
        match self {
            Shape::Circular { diameter } => diameter,
            Shape::Rectangular { height, .. } => height,
        }
    }

    /// The flow section when the water is `depth` deep (clamped between empty and full).
    pub fn section(self, depth: f64) -> Section {
        let y = depth.clamp(0.0, self.rise());
        match self {
            Shape::Circular { diameter: d } => {
                let theta = 2.0 * (1.0 - 2.0 * y / d).clamp(-1.0, 1.0).acos();
                Section { area: d * d / 8.0 * (theta - theta.sin()), perimeter: d * theta / 2.0, top: d * (theta / 2.0).sin() }
            }
            Shape::Rectangular { width, .. } => Section { area: width * y, perimeter: width + 2.0 * y, top: width },
        }
    }

    pub fn full(self) -> Section {
        match self {
            Shape::Circular { diameter: d } => Section { area: std::f64::consts::FRAC_PI_4 * d * d, perimeter: std::f64::consts::PI * d, top: 0.0 },
            Shape::Rectangular { width, height } => Section { area: width * height, perimeter: 2.0 * (width + height), top: width },
        }
    }
}

/// Manning's flow in a section on a given slope.
pub fn manning(k: Constants, sec: Section, n: f64, slope: f64) -> f64 {
    if sec.area <= 0.0 || slope <= 0.0 {
        return 0.0;
    }
    k.manning_k / n * sec.area * sec.radius().powf(2.0 / 3.0) * slope.sqrt()
}

/// Flow when the pipe runs full (what a gravity pipe carries before it surcharges).
pub fn full_flow(k: Constants, shape: Shape, n: f64, slope: f64) -> f64 {
    manning(k, shape.full(), n, slope)
}

/// How deep the water runs in a pipe at uniform flow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Depth {
    /// Free surface at this depth.
    Open(f64),
    /// The flow is more than the pipe carries full: it surcharges.
    Surcharged,
}

/// Normal depth of flow `q` on a slope (`Surcharged` above the full-flow capacity; a pipe with no
/// fall has no normal depth and is `Surcharged` for any flow).
pub fn normal_depth(k: Constants, shape: Shape, n: f64, slope: f64, q: f64) -> Depth {
    if q <= 0.0 {
        return Depth::Open(0.0);
    }
    let cap = full_flow(k, shape, n, slope);
    if slope.is_nan() || slope <= 0.0 || q > cap {
        return Depth::Surcharged;
    }
    let top = match shape {
        Shape::Circular { diameter } => CIRCULAR_MAX_FLOW_DEPTH * diameter,
        Shape::Rectangular { height, .. } => height,
    };
    let (mut lo, mut hi) = (0.0, top);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if manning(k, shape.section(mid), n, slope) < q {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-13 * top {
            break;
        }
    }
    Depth::Open(0.5 * (lo + hi))
}

/// Manning friction slope of flow `q` in a section: (q n / (k A R^(2/3)))².
pub fn friction_slope(k: Constants, sec: Section, n: f64, q: f64) -> f64 {
    if sec.area <= 0.0 || sec.perimeter <= 0.0 {
        return 0.0;
    }
    let v = q * n / (k.manning_k * sec.area * sec.radius().powf(2.0 / 3.0));
    v * v
}
