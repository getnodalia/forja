// SPDX-License-Identifier: MIT OR Apache-2.0
//! Where a cut or fill slope from the edge of the assembly meets the existing ground.

use super::{DAYLIGHT_STEP, DaylightSpec, DaylightStatus};

pub(super) struct Hit {
    /// How far outward from the last design point the slope ran.
    pub distance: f64,
    pub z: f64,
    pub status: DaylightStatus,
}

/// March the slope outward from a design point at elevation `z0` and find where it crosses the
/// ground. Above the ground the slope falls at the fill slope; at or below it, it rises at the cut
/// slope. `ground_at(d)` is the ground `d` further out, or `None` off the surface.
pub(super) fn find(spec: &DaylightSpec, z0: f64, ground_at: impl Fn(f64) -> Option<f64>) -> Hit {
    let Some(g0) = ground_at(0.0) else { return Hit { distance: 0.0, z: z0, status: DaylightStatus::OutsideSurface } };
    if (z0 - g0).abs() < 1e-9 {
        return Hit { distance: 0.0, z: z0, status: DaylightStatus::Found };
    }
    let fill = z0 > g0;
    let rise = if fill { -1.0 / spec.fill } else { 1.0 / spec.cut };
    // Positive while the slope is on its starting side of the ground.
    let gap = |d: f64| -> Option<f64> {
        let h = z0 + rise * d - ground_at(d)?;
        Some(if fill { h } else { -h })
    };
    let mut prev = 0.0_f64;
    let mut d = 0.0_f64;
    while d < spec.max_width {
        let next = (d + DAYLIGHT_STEP).min(spec.max_width);
        match gap(next) {
            None => return Hit { distance: prev, z: z0 + rise * prev, status: DaylightStatus::OutsideSurface },
            Some(h) if h <= 0.0 => {
                let (mut lo, mut hi) = (prev, next);
                for _ in 0..60 {
                    let mid = (lo + hi) / 2.0;
                    match gap(mid) {
                        Some(g) if g > 0.0 => lo = mid,
                        _ => hi = mid,
                    }
                }
                let dist = (lo + hi) / 2.0;
                return Hit { distance: dist, z: z0 + rise * dist, status: DaylightStatus::Found };
            }
            Some(_) => prev = next,
        }
        d = next;
    }
    Hit { distance: spec.max_width, z: z0 + rise * spec.max_width, status: DaylightStatus::TooWide }
}
