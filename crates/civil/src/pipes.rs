// SPDX-License-Identifier: MIT OR Apache-2.0
//! Gravity pipe networks: structures (manholes, inlets, outfalls) joined by pipes, with the
//! hydraulics of a storm or sanitary sewer.
//!
//! * [`Network`] holds the parts and checks the graph: unique names, pipes between two different
//!   structures, no loops.
//! * [`analyze`] runs the rational method down the network (intensity at the time of
//!   concentration, travel time in each pipe), Manning's equation in every pipe (capacity, normal
//!   depth, velocity, Froude number), the hydraulic grade line from the outfall back up through
//!   friction and structure losses, and the design checks (capacity, surcharge, flooding, cover,
//!   velocity, slope).
//! * [`size_pipes`] picks the smallest standard diameter that carries each pipe's flow.
//!
//! The model is steady and one-dimensional: flow is the design peak, a pipe is at uniform flow
//! unless it is backed up, and the grade line is a standard-step estimate with friction taken at
//! the depth of the downstream end, not a gradually-varied-flow profile. A structure with several
//! outgoing pipes sends everything down the lowest one and says so. Nothing here is a substitute
//! for a design review or certifies a design.

mod analysis;
mod design;
mod hydraulics;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use forja_geom::Vec2;

use crate::error::{Error, Result};

pub use analysis::{Issue, Limits, Options, PipeResult, Rain, Report, StructureResult, analyze};
pub use design::{Resize, size_pipes};
pub use hydraulics::{Constants, Depth, Section, Shape, friction_slope, full_flow, manning, normal_depth};

/// Most structures, and most pipes, one network holds.
pub const MAX_ITEMS: usize = 100_000;

/// A drainage area that runs off to a structure (rational method).
#[derive(Clone, Debug, PartialEq)]
pub struct Catchment {
    /// Hectares (metric) or acres (US).
    pub area: f64,
    /// Runoff coefficient, 0 to 1.
    pub c: f64,
    /// Time of concentration to the structure, in minutes.
    pub tc: f64,
}

/// A manhole, inlet, outfall or junction.
#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
    pub name: String,
    pub p: Vec2,
    /// Rim (cover or grate) elevation; `None` when the file gives none.
    pub rim: Option<f64>,
    pub sump: Option<f64>,
    /// Inside diameter, 0 when not known.
    pub diameter: f64,
    /// Energy loss coefficient K: the loss is K v² / 2g with v the outgoing pipe's velocity.
    pub loss: f64,
    pub kind: String,
    pub catchments: Vec<Catchment>,
    /// A fixed inflow added at this structure, in the flow unit.
    pub flow: f64,
}

impl Structure {
    pub fn new(name: impl Into<String>, p: Vec2) -> Structure {
        Structure { name: name.into(), p, rim: None, sump: None, diameter: 0.0, loss: 0.5, kind: String::new(), catchments: Vec::new(), flow: 0.0 }
    }
}

/// A pipe from one structure to another, in the direction the water flows.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe {
    pub name: String,
    pub from: String,
    pub to: String,
    pub shape: Shape,
    /// Manning's roughness.
    pub n: f64,
    /// Invert (inside bottom) elevation where it leaves `from`, and where it enters `to`.
    pub inv_up: f64,
    pub inv_down: f64,
    pub material: String,
}

impl Pipe {
    pub fn new(name: impl Into<String>, from: impl Into<String>, to: impl Into<String>, shape: Shape, inv_up: f64, inv_down: f64) -> Pipe {
        Pipe { name: name.into(), from: from.into(), to: to.into(), shape, n: 0.013, inv_up, inv_down, material: String::new() }
    }
}

/// Where a pipe lies: its plan run, its length along the barrel, and its slope as fall over run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// Plan distance between the two structure centres.
    pub run: f64,
    /// Length of the barrel (the plan run and the fall together).
    pub length: f64,
    /// Fall over plan run, negative when the pipe rises. Infinite for a pipe with no plan run.
    pub slope: f64,
}

/// A checked network: every pipe joins two different structures that exist, and following the
/// flow never comes back round.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub name: String,
    structures: Vec<Structure>,
    pipes: Vec<Pipe>,
    from: Vec<usize>,
    to: Vec<usize>,
    /// Structures from the farthest upstream to the outfalls.
    order: Vec<usize>,
    out_pipes: Vec<Vec<usize>>,
    in_pipes: Vec<Vec<usize>>,
}

fn finite(what: &str, name: &str, v: f64) -> Result<f64> {
    if v.is_finite() { Ok(v) } else { Err(Error::Invalid(format!("{what} of \"{name}\" must be a finite number"))) }
}

impl Network {
    pub fn new(name: impl Into<String>, structures: Vec<Structure>, pipes: Vec<Pipe>) -> Result<Network> {
        let name = name.into();
        if structures.len() > MAX_ITEMS || pipes.len() > MAX_ITEMS {
            return Err(Error::TooLarge { what: "the pipe network", got: structures.len().max(pipes.len()), limit: MAX_ITEMS });
        }
        let mut index: HashMap<&str, usize> = HashMap::with_capacity(structures.len());
        for (i, s) in structures.iter().enumerate() {
            if s.name.is_empty() || index.insert(s.name.as_str(), i).is_some() {
                return Err(Error::Invalid(format!("structure names must be unique and not empty (\"{}\")", s.name)));
            }
            finite("the position", &s.name, s.p.x + s.p.y)?;
            for (what, v) in [("the rim", s.rim), ("the sump", s.sump)] {
                if let Some(v) = v {
                    finite(what, &s.name, v)?;
                }
            }
            if !(s.diameter.is_finite() && s.diameter >= 0.0 && s.loss.is_finite() && s.loss >= 0.0 && s.flow.is_finite() && s.flow >= 0.0) {
                return Err(Error::Invalid(format!("structure \"{}\": diameter, loss coefficient and flow must be zero or more", s.name)));
            }
            for c in &s.catchments {
                if !(c.area.is_finite() && c.area >= 0.0 && c.c.is_finite() && (0.0..=1.0).contains(&c.c) && c.tc.is_finite() && c.tc >= 0.0) {
                    return Err(Error::Invalid(format!(
                        "structure \"{}\": a catchment needs an area of zero or more, a runoff coefficient from 0 to 1 and a time of concentration of zero or more",
                        s.name
                    )));
                }
            }
        }
        let mut seen: HashMap<&str, ()> = HashMap::with_capacity(pipes.len());
        let (mut from, mut to) = (Vec::with_capacity(pipes.len()), Vec::with_capacity(pipes.len()));
        for p in &pipes {
            if p.name.is_empty() || seen.insert(p.name.as_str(), ()).is_some() {
                return Err(Error::Invalid(format!("pipe names must be unique and not empty (\"{}\")", p.name)));
            }
            let find = |n: &str| {
                index
                    .get(n)
                    .copied()
                    .ok_or_else(|| Error::Invalid(format!("pipe \"{}\" joins \"{n}\", which is not a structure of the network", p.name)))
            };
            let (a, b) = (find(&p.from)?, find(&p.to)?);
            if a == b {
                return Err(Error::Invalid(format!("pipe \"{}\" starts and ends at the same structure", p.name)));
            }
            p.shape.validate()?;
            if !(p.n.is_finite() && p.n > 0.0 && p.n < 1.0) {
                return Err(Error::Invalid(format!("pipe \"{}\": Manning's n must be between 0 and 1", p.name)));
            }
            finite("the upstream invert", &p.name, p.inv_up)?;
            finite("the downstream invert", &p.name, p.inv_down)?;
            from.push(a);
            to.push(b);
        }
        let order = topological(structures.len(), &from, &to)
            .ok_or_else(|| Error::Geometry("the pipes form a loop: water cannot flow round a circuit, check the flow directions".into()))?;
        let mut out_pipes = vec![Vec::new(); structures.len()];
        let mut in_pipes = vec![Vec::new(); structures.len()];
        for (i, (&a, &b)) in from.iter().zip(&to).enumerate() {
            if let Some(v) = out_pipes.get_mut(a) {
                v.push(i);
            }
            if let Some(v) = in_pipes.get_mut(b) {
                v.push(i);
            }
        }
        Ok(Network { name, structures, pipes, from, to, order, out_pipes, in_pipes })
    }

    pub fn structures(&self) -> &[Structure] {
        &self.structures
    }

    pub fn pipes(&self) -> &[Pipe] {
        &self.pipes
    }

    /// Index of the structure a pipe leaves and of the one it enters.
    pub fn ends(&self, pipe: usize) -> Option<(usize, usize)> {
        Some((*self.from.get(pipe)?, *self.to.get(pipe)?))
    }

    /// Structure indexes from the farthest upstream to the outfalls.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// Pipes that leave a structure.
    pub fn outgoing(&self, structure: usize) -> &[usize] {
        self.out_pipes.get(structure).map_or(&[], Vec::as_slice)
    }

    /// Pipes that enter a structure.
    pub fn incoming(&self, structure: usize) -> &[usize] {
        self.in_pipes.get(structure).map_or(&[], Vec::as_slice)
    }

    pub fn geometry(&self, pipe: usize) -> Option<Geometry> {
        let p = self.pipes.get(pipe)?;
        let (a, b) = self.ends(pipe)?;
        let run = (self.structures.get(a)?.p - self.structures.get(b)?.p).len();
        let fall = p.inv_up - p.inv_down;
        Some(Geometry {
            run,
            length: run.hypot(fall),
            slope: if run > 1e-9 {
                fall / run
            } else if fall == 0.0 {
                0.0
            } else {
                f64::INFINITY * fall.signum()
            },
        })
    }

    /// Replace a pipe's size.
    pub fn set_shape(&mut self, pipe: usize, shape: Shape) -> Result<()> {
        shape.validate()?;
        self.pipes.get_mut(pipe).ok_or_else(|| Error::Invalid("no such pipe".into()))?.shape = shape;
        Ok(())
    }
}

/// Kahn's algorithm: upstream structures first, `None` when there is a loop.
fn topological(n: usize, from: &[usize], to: &[usize]) -> Option<Vec<usize>> {
    let mut indeg = vec![0usize; n];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (&a, &b) in from.iter().zip(to) {
        *indeg.get_mut(b)? += 1;
        out.get_mut(a)?.push(b);
    }
    let mut stack: Vec<usize> = (0..n).filter(|&i| indeg.get(i) == Some(&0)).rev().collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = stack.pop() {
        order.push(i);
        for &j in out.get(i)? {
            let d = indeg.get_mut(j)?;
            *d -= 1;
            if *d == 0 {
                stack.push(j);
            }
        }
    }
    (order.len() == n).then_some(order)
}
