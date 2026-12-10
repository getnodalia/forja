// SPDX-License-Identifier: MIT OR Apache-2.0
//! Choosing pipe sizes: the smallest standard diameter that carries each pipe's design flow.

use super::Network;
use super::analysis::{Options, analyze};
use super::hydraulics::{Shape, full_flow};
use crate::error::{Error, Result};

/// A pipe whose size changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Resize {
    pub pipe: String,
    pub old: f64,
    pub new: f64,
}

/// Passes at most: sizes change travel times, which change flows, which can change sizes.
const MAX_PASSES: usize = 12;

/// Size every circular pipe: the smallest of `sizes` (diameters, in the drawing's unit) that is not
/// smaller than any pipe feeding it and carries the pipe's flow at no more than `max_ratio` of its
/// full capacity. Inverts and slopes are kept. A pipe that no listed size carries gets the largest
/// and stays flagged by [`analyze`]. Rectangular pipes and pipes with no fall are left alone.
pub fn size_pipes(net: &mut Network, opts: &Options, sizes: &[f64], max_ratio: f64) -> Result<Vec<Resize>> {
    if sizes.is_empty() || sizes.len() > 1000 || sizes.iter().any(|d| !(d.is_finite() && *d > 0.0)) {
        return Err(Error::Invalid("the standard sizes must be a list of diameters greater than zero".into()));
    }
    if !(max_ratio.is_finite() && max_ratio > 0.0 && max_ratio <= 1.0) {
        return Err(Error::Invalid("the fill ratio must be greater than 0 and at most 1".into()));
    }
    let mut sizes = sizes.to_vec();
    sizes.sort_by(f64::total_cmp);
    sizes.dedup();
    let before: Vec<Shape> = net.pipes().iter().map(|p| p.shape).collect();
    for _ in 0..MAX_PASSES {
        let report = analyze(net, opts)?;
        let mut changed = false;
        let order: Vec<usize> = net.order().to_vec();
        for s in order {
            let outs: Vec<usize> = net.outgoing(s).to_vec();
            for p in outs {
                let Some(res) = report.pipes.get(p) else { continue };
                let (pipe, geo) = match (net.pipes().get(p), net.geometry(p)) {
                    (Some(pipe), Some(geo)) => (pipe, geo),
                    _ => continue,
                };
                let Shape::Circular { diameter: current } = pipe.shape else { continue };
                if res.flow <= 0.0 || geo.slope <= 0.0 || res.condition == "unrouted" {
                    continue;
                }
                let feeding = net
                    .incoming(s)
                    .iter()
                    .filter_map(|&i| match net.pipes().get(i)?.shape {
                        Shape::Circular { diameter } => Some(diameter),
                        Shape::Rectangular { .. } => None,
                    })
                    .fold(0.0, f64::max);
                let fits =
                    |d: f64| d >= feeding - 1e-9 && res.flow <= max_ratio * full_flow(opts.units, Shape::Circular { diameter: d }, pipe.n, geo.slope);
                let chosen = sizes.iter().copied().find(|&d| fits(d)).or(sizes.last().copied()).unwrap_or(current);
                if (chosen - current).abs() > 1e-12 {
                    net.set_shape(p, Shape::Circular { diameter: chosen })?;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Ok(net
        .pipes()
        .iter()
        .zip(before)
        .filter_map(|(p, old)| match (old, p.shape) {
            (Shape::Circular { diameter: a }, Shape::Circular { diameter: b }) if (a - b).abs() > 1e-12 => {
                Some(Resize { pipe: p.name.clone(), old: a, new: b })
            }
            _ => None,
        })
        .collect())
}
