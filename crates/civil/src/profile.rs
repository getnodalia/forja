// SPDX-License-Identifier: MIT OR Apache-2.0
//! Vertical alignments: grades between points of vertical intersection (PVIs), joined by
//! parabolic or circular curves, plus ground profiles and cross sections read off a surface.

use forja_geom::Vec2;

use crate::alignment::Alignment;
use crate::error::{Error, Result, finite};
use crate::tin::Tin;

/// Most PVIs one profile takes.
pub const MAX_PVIS: usize = 100_000;
/// Most samples a ground profile or a cross section returns.
pub const MAX_SAMPLES: usize = 500_000;

/// The vertical curve at a PVI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VCurve {
    /// A sharp change of grade.
    None,
    /// A parabola whose horizontal length is `length`, the usual road and rail curve.
    Parabola { length: f64 },
    /// A circular arc of `radius`.
    Circular { radius: f64 },
}

/// A point of vertical intersection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pvi {
    pub station: f64,
    pub elevation: f64,
    pub curve: VCurve,
}

/// Where a vertical curve begins and ends, and how sharp it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveInfo {
    pub pvi: usize,
    pub bvc_station: f64,
    pub bvc_elevation: f64,
    pub evc_station: f64,
    pub evc_elevation: f64,
    /// Grade entering and leaving, as rise over run.
    pub grade_in: f64,
    pub grade_out: f64,
    /// Horizontal length over the change of grade in percent (the design K value), or `None`
    /// when the grade does not change.
    pub k: Option<f64>,
}

/// A local extreme of the profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    pub station: f64,
    pub elevation: f64,
    pub high: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pvis: Vec<Pvi>,
    curves: Vec<Option<Resolved>>,
}

/// A curve with its geometry worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Resolved {
    bvc: f64,
    evc: f64,
    zb: f64,
    ze: f64,
    g1: f64,
    g2: f64,
    shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Parabola {
        length: f64,
    },
    /// `centre` is the circle's centre (station, elevation); `below` when the arc is its lower half.
    Circle {
        radius: f64,
        centre: Vec2,
        below: bool,
    },
}

impl Profile {
    pub fn new(name: impl Into<String>, pvis: Vec<Pvi>) -> Result<Profile> {
        let name = name.into();
        if pvis.len() < 2 {
            return Err(Error::Geometry(format!("profile \"{name}\" needs at least two points")));
        }
        if pvis.len() > MAX_PVIS {
            return Err(Error::TooLarge { what: "the profile", got: pvis.len(), limit: MAX_PVIS });
        }
        for (i, p) in pvis.iter().enumerate() {
            finite("a PVI station", p.station)?;
            finite("a PVI elevation", p.elevation)?;
            if i > 0 && p.station <= pvis[i - 1].station {
                return Err(Error::Geometry(format!("profile \"{name}\": PVI {} is not beyond PVI {}; stations must increase", i + 1, i)));
            }
        }
        let curves = (0..pvis.len()).map(|i| resolve(&name, &pvis, i)).collect::<Result<Vec<_>>>()?;
        for i in 0..pvis.len() - 1 {
            let end = curves[i].map_or(pvis[i].station, |c| c.evc);
            let start = curves[i + 1].map_or(pvis[i + 1].station, |c| c.bvc);
            if end > start + 1e-9 {
                return Err(Error::Geometry(format!(
                    "profile \"{name}\": the curves at PVI {} and PVI {} overlap (one ends at station {end:.3}, the next begins at {start:.3})",
                    i + 1,
                    i + 2
                )));
            }
        }
        Ok(Profile { name, pvis, curves })
    }

    pub fn pvis(&self) -> &[Pvi] {
        &self.pvis
    }

    pub fn start_station(&self) -> f64 {
        self.pvis.first().map_or(0.0, |p| p.station)
    }

    pub fn end_station(&self) -> f64 {
        self.pvis.last().map_or(0.0, |p| p.station)
    }

    /// Elevation at `station`, or `None` outside the profile.
    pub fn elevation(&self, station: f64) -> Option<f64> {
        self.at(station).map(|(z, _)| z)
    }

    /// Grade (rise over run) at `station`.
    pub fn grade(&self, station: f64) -> Option<f64> {
        self.at(station).map(|(_, g)| g)
    }

    /// Where each vertical curve starts and ends.
    pub fn curve_infos(&self) -> Vec<CurveInfo> {
        self.curves
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let c = (*c)?;
                let len = c.evc - c.bvc;
                let change = (c.g2 - c.g1).abs() * 100.0;
                let k = (change > 1e-12).then_some(len / change);
                Some(CurveInfo {
                    pvi: i,
                    bvc_station: c.bvc,
                    bvc_elevation: c.zb,
                    evc_station: c.evc,
                    evc_elevation: c.ze,
                    grade_in: c.g1,
                    grade_out: c.g2,
                    k,
                })
            })
            .collect()
    }

    /// The crest and sag points where the grade passes through zero inside a vertical curve.
    pub fn extremes(&self) -> Vec<Extreme> {
        let mut out = Vec::new();
        for c in self.curves.iter().flatten() {
            if c.g1 == c.g2 {
                continue;
            }
            // Where the grade is zero.
            let station = match c.shape {
                Shape::Parabola { length } => c.bvc - c.g1 * length / (c.g2 - c.g1),
                Shape::Circle { centre, .. } => centre.x,
            };
            if station < c.bvc - 1e-9 || station > c.evc + 1e-9 {
                continue;
            }
            if let Some(z) = self.elevation(station) {
                out.push(Extreme { station, elevation: z, high: c.g1 > c.g2 });
            }
        }
        out
    }

    fn at(&self, station: f64) -> Option<(f64, f64)> {
        if !station.is_finite() || station < self.start_station() - 1e-9 || station > self.end_station() + 1e-9 {
            return None;
        }
        let station = station.clamp(self.start_station(), self.end_station());
        // The curve that contains it, else the straight between two curves.
        let i = self.pvis.partition_point(|p| p.station <= station).saturating_sub(1).min(self.pvis.len() - 2);
        for j in [i, i + 1] {
            if let Some(c) = self.curves.get(j).copied().flatten().filter(|c| station >= c.bvc - 1e-12 && station <= c.evc + 1e-12) {
                return Some(on_curve(&c, station));
            }
        }
        // On the tangent from PVI i to PVI i+1.
        let (a, b) = (self.pvis[i], self.pvis[i + 1]);
        let g = (b.elevation - a.elevation) / (b.station - a.station);
        Some((a.elevation + g * (station - a.station), g))
    }
}

fn grade_between(a: &Pvi, b: &Pvi) -> f64 {
    (b.elevation - a.elevation) / (b.station - a.station)
}

fn resolve(name: &str, pvis: &[Pvi], i: usize) -> Result<Option<Resolved>> {
    let p = pvis[i];
    if i == 0 || i + 1 == pvis.len() {
        return match p.curve {
            VCurve::None => Ok(None),
            _ => Err(Error::Geometry(format!("profile \"{name}\": the first and last points cannot have a vertical curve"))),
        };
    }
    let g1 = grade_between(&pvis[i - 1], &p);
    let g2 = grade_between(&p, &pvis[i + 1]);
    match p.curve {
        VCurve::None => Ok(None),
        _ if (g2 - g1).abs() < 1e-12 => Ok(None),
        VCurve::Parabola { length } => {
            let length = finite("a vertical curve length", length)?;
            if length < 0.0 {
                return Err(Error::Invalid("a vertical curve length cannot be negative".into()));
            }
            if length == 0.0 {
                return Ok(None);
            }
            let (bvc, evc) = (p.station - length / 2.0, p.station + length / 2.0);
            check_fits(name, pvis, i, bvc, evc)?;
            Ok(Some(Resolved {
                bvc,
                evc,
                zb: p.elevation - g1 * length / 2.0,
                ze: p.elevation + g2 * length / 2.0,
                g1,
                g2,
                shape: Shape::Parabola { length },
            }))
        }
        VCurve::Circular { radius } => {
            let radius = finite("a vertical curve radius", radius)?;
            if radius <= 0.0 {
                return Err(Error::Invalid("a vertical curve radius must be greater than zero".into()));
            }
            let (t1, t2) = (g1.atan(), g2.atan());
            let tangent = radius * ((t2 - t1).abs() / 2.0).tan();
            let (bvc, evc) = (p.station - tangent * t1.cos(), p.station + tangent * t2.cos());
            check_fits(name, pvis, i, bvc, evc)?;
            let zb = p.elevation - tangent * t1.sin();
            let ze = p.elevation + tangent * t2.sin();
            let sag = t2 > t1;
            let n = if sag { Vec2::new(-t1.sin(), t1.cos()) } else { Vec2::new(t1.sin(), -t1.cos()) };
            let centre = Vec2::new(bvc, zb) + n * radius;
            Ok(Some(Resolved { bvc, evc, zb, ze, g1, g2, shape: Shape::Circle { radius, centre, below: sag } }))
        }
    }
}

fn check_fits(name: &str, pvis: &[Pvi], i: usize, bvc: f64, evc: f64) -> Result<()> {
    if bvc < pvis[i - 1].station - 1e-9 || evc > pvis[i + 1].station + 1e-9 {
        return Err(Error::Geometry(format!("profile \"{name}\": the vertical curve at PVI {} runs past a neighbouring PVI", i + 1)));
    }
    Ok(())
}

fn on_curve(c: &Resolved, station: f64) -> (f64, f64) {
    match c.shape {
        Shape::Parabola { length } => {
            let x = station - c.bvc;
            (c.zb + c.g1 * x + (c.g2 - c.g1) * x * x / (2.0 * length), c.g1 + (c.g2 - c.g1) * x / length)
        }
        Shape::Circle { radius, centre, below } => {
            let dx = (station - centre.x).clamp(-radius, radius);
            let h = (radius * radius - dx * dx).max(0.0).sqrt();
            let z = if below { centre.y - h } else { centre.y + h };
            let slope = if h > 1e-12 { if below { dx / h } else { -dx / h } } else { c.g2 };
            (z, slope)
        }
    }
}

/// One sample of the ground along an alignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundPoint {
    pub station: f64,
    /// `None` where the alignment leaves the surface.
    pub elevation: Option<f64>,
}

/// The surface's elevation at every `step` along the alignment (and at its ends).
pub fn ground_profile(tin: &Tin, alignment: &Alignment, step: f64) -> Result<Vec<GroundPoint>> {
    let marks = sample_stations(alignment.start_station, alignment.end_station(), step)?;
    Ok(marks.into_iter().map(|s| GroundPoint { station: s, elevation: alignment.frame(s).and_then(|f| tin.elevation(f.point)) }).collect())
}

/// One point of a cross section: distance from the alignment (positive right) and elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionPoint {
    pub offset: f64,
    pub elevation: Option<f64>,
}

/// The surface across the alignment at `station`, from `left` to `right` metres either side,
/// every `step`, left to right (negative offsets first).
pub fn cross_section(tin: &Tin, alignment: &Alignment, station: f64, left: f64, right: f64, step: f64) -> Result<Vec<SectionPoint>> {
    let (left, right) = (finite("the left width", left)?, finite("the right width", right)?);
    if left < 0.0 || right < 0.0 {
        return Err(Error::Invalid("the section widths cannot be negative".into()));
    }
    if alignment.frame(station).is_none() {
        return Err(Error::Invalid(format!("station {station} is not on the alignment")));
    }
    let offsets = sample_stations(-left, right, step)?;
    Ok(offsets
        .into_iter()
        .map(|o| SectionPoint { offset: o, elevation: alignment.offset_point(station, o).and_then(|p| tin.elevation(p)) })
        .collect())
}

fn sample_stations(a: f64, b: f64, step: f64) -> Result<Vec<f64>> {
    let step = finite("the sampling step", step)?;
    if step <= 0.0 {
        return Err(Error::Invalid("the sampling step must be greater than zero".into()));
    }
    let n = ((b - a) / step).ceil();
    if !(0.0..=MAX_SAMPLES as f64).contains(&n) {
        return Err(Error::TooLarge { what: "the number of samples", got: if n.is_finite() { n as usize } else { usize::MAX }, limit: MAX_SAMPLES });
    }
    let mut out: Vec<f64> = (0..n as usize).map(|i| a + step * i as f64).collect();
    out.push(b);
    Ok(out)
}

#[cfg(test)]
mod tests;
