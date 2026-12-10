// SPDX-License-Identifier: MIT OR Apache-2.0
//! Areas between a design section and the ground across it.

use forja_geom::Vec2;

use crate::tin::Tin;

/// Cut and fill areas of one section.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Areas {
    /// Where the ground is above the design.
    pub cut: f64,
    /// Where the ground is below the design.
    pub fill: f64,
    /// False when some of the section had no ground to compare with.
    pub complete: bool,
}

/// The ground across the section at the design's own offsets and at every `step` between its
/// outer ends, as (offset, elevation or `None` off the surface), sorted by offset.
pub(super) fn sample_ground(tin: &Tin, at: &impl Fn(f64) -> Option<Vec2>, design: &[(f64, f64)], step: f64) -> Vec<(f64, Option<f64>)> {
    let (Some(lo), Some(hi)) = (design.first().map(|d| d.0), design.last().map(|d| d.0)) else { return Vec::new() };
    let n = ((hi - lo) / step).ceil().clamp(1.0, 100_000.0) as usize;
    let mut offsets: Vec<f64> = design.iter().map(|d| d.0).collect();
    offsets.extend((1..n).map(|i| lo + (hi - lo) * i as f64 / n as f64));
    offsets.sort_by(f64::total_cmp);
    offsets.dedup();
    offsets.into_iter().map(|o| (o, at(o).and_then(|p| tin.elevation(p)))).collect()
}

/// Cut and fill areas between `design` (offset, elevation; piecewise linear, vertical steps
/// allowed) and `ground` samples (also piecewise linear between samples). Only the span of the
/// design is compared. Exact for piecewise-linear lines: where they cross, the two sides of the
/// crossing are counted on their own side.
pub fn section_areas(design: &[(f64, f64)], ground: &[(f64, Option<f64>)]) -> Areas {
    let mut out = Areas { complete: true, ..Areas::default() };
    for w in ground.windows(2) {
        let ((a, ga), (b, gb)) = (w[0], w[1]);
        let width = b - a;
        if width <= 0.0 {
            continue;
        }
        let (Some(ga), Some(gb)) = (ga, gb) else {
            out.complete = false;
            continue;
        };
        let Some(seg) = design.windows(2).find(|s| s[1].0 > s[0].0 && s[0].0 <= a + 1e-12 && b <= s[1].0 + 1e-12) else { continue };
        let line = |x: f64| seg[0].1 + (seg[1].1 - seg[0].1) * (x - seg[0].0) / (seg[1].0 - seg[0].0);
        let (d0, d1) = (ga - line(a), gb - line(b));
        if d0 >= 0.0 && d1 >= 0.0 {
            out.cut += (d0 + d1) / 2.0 * width;
        } else if d0 <= 0.0 && d1 <= 0.0 {
            out.fill -= (d0 + d1) / 2.0 * width;
        } else {
            let t = d0 / (d0 - d1);
            let (first, second) = (d0 * t * width / 2.0, d1 * (1.0 - t) * width / 2.0);
            if d0 > 0.0 {
                out.cut += first;
                out.fill -= second;
            } else {
                out.fill -= first;
                out.cut += second;
            }
        }
    }
    out
}
