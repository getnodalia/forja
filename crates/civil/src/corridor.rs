// SPDX-License-Identifier: MIT OR Apache-2.0
//! Corridors: the road (or rail, or canal) built along an alignment and a profile from an
//! assembly of cross-section parts, with superelevation, daylighting against an existing surface
//! and earthwork by average end area.
//!
//! An [`Assembly`] is what Civil 3D calls an assembly of subassemblies: two ordered lists, one per
//! side, of parts that start at the centre line and go outward. A part is a [`Sub::Slope`] (a lane
//! or a shoulder: width and cross slope), a [`Sub::Step`] (a kerb or a ditch wall: a horizontal and
//! a vertical move) or the closing [`Sub::Daylight`] that runs cut or fill slopes out until they
//! meet the existing ground.
//!
//! Conventions: offsets are positive to the right of the direction of travel, and a slope is the
//! rise over the horizontal distance **going outward**, so a lane that falls away from the crown
//! has a negative slope. The finished-grade profile gives the elevation at the centre line.
//!
//! What it does not do: the corridor surface is the top of the assembly only (no pavement layers),
//! the section is rotated about the centre line, volumes use the average end area along the centre
//! line with no curvature correction, and the daylight search steps along the section in
//! [`DAYLIGHT_STEP`] increments, so a ground feature narrower than that can be missed.

use forja_geom::{Vec2, Vec3};

use crate::alignment::Alignment;
use crate::error::{Error, Result, finite};
use crate::profile::Profile;
use crate::tin::Tin;

mod areas;
mod daylight;
mod superelev;
pub use areas::section_areas;
pub use superelev::{SuperEntry, SuperSettings, SuperTable, auto_super};

/// Most sections one corridor holds.
pub const MAX_STATIONS: usize = 20_000;
/// Most parts on one side of an assembly.
pub const MAX_SUBS: usize = 64;
/// How far the daylight search advances between tests of the ground, in metres.
pub const DAYLIGHT_STEP: f64 = 0.25;

/// One part of an assembly, going outward from the centre line.
#[derive(Clone, Debug, PartialEq)]
pub enum Sub {
    /// A lane, shoulder or other width with a constant cross slope. With `follow`, the slope is
    /// taken from the superelevation table on that side while one is in force.
    Slope { code: String, width: f64, slope: f64, follow: bool },
    /// A move of `dx` outward (zero for a vertical face) and `dz` up: a kerb, a ditch wall.
    Step { code: String, dx: f64, dz: f64 },
    /// The cut and fill slopes that end the section at the existing ground. It must be last.
    Daylight(DaylightSpec),
}

/// Slopes that end a section on the existing ground.
#[derive(Clone, Debug, PartialEq)]
pub struct DaylightSpec {
    pub code: String,
    /// Horizontal run per 1 of rise for a cut slope (3 means 3:1).
    pub cut: f64,
    /// Horizontal run per 1 of fall for a fill slope.
    pub fill: f64,
    /// The widest the daylight slope may run before the search gives up.
    pub max_width: f64,
}

impl Sub {
    pub fn code(&self) -> &str {
        match self {
            Sub::Slope { code, .. } | Sub::Step { code, .. } => code,
            Sub::Daylight(d) => &d.code,
        }
    }
}

fn check_code(code: &str) -> Result<()> {
    if code.is_empty() || code.chars().count() > 32 || !code.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return Err(Error::Invalid(format!("the code \"{code}\" must be 1 to 32 letters, digits, - or _")));
    }
    Ok(())
}

/// The two sides of a corridor cross section.
#[derive(Clone, Debug, PartialEq)]
pub struct Assembly {
    pub name: String,
    pub left: Vec<Sub>,
    pub right: Vec<Sub>,
}

impl Assembly {
    pub fn new(name: impl Into<String>, left: Vec<Sub>, right: Vec<Sub>) -> Result<Assembly> {
        let a = Assembly { name: name.into(), left, right };
        a.check()?;
        Ok(a)
    }

    fn check(&self) -> Result<()> {
        for (side, subs) in [("left", &self.left), ("right", &self.right)] {
            if subs.len() > MAX_SUBS {
                return Err(Error::TooLarge { what: "the assembly side", got: subs.len(), limit: MAX_SUBS });
            }
            for (i, sub) in subs.iter().enumerate() {
                check_code(sub.code())?;
                match sub {
                    Sub::Slope { width, slope, .. } => {
                        finite("a width", *width)?;
                        finite("a slope", *slope)?;
                        if *width <= 0.0 || *width > 1000.0 || slope.abs() > 10.0 {
                            return Err(Error::Invalid(format!("{side} part {}: the width must be in (0, 1000] and the slope within ±10", i + 1)));
                        }
                    }
                    Sub::Step { dx, dz, .. } => {
                        finite("a step", *dx)?;
                        finite("a step", *dz)?;
                        if *dx < 0.0 || *dx > 1000.0 || dz.abs() > 1000.0 || (*dx == 0.0 && *dz == 0.0) {
                            return Err(Error::Invalid(format!(
                                "{side} part {}: a step needs dx in [0, 1000], dz within ±1000, and some movement",
                                i + 1
                            )));
                        }
                    }
                    Sub::Daylight(d) => {
                        for (what, v) in [("the cut slope", d.cut), ("the fill slope", d.fill), ("the daylight width", d.max_width)] {
                            finite(what, v)?;
                        }
                        if d.cut <= 0.0 || d.cut > 1000.0 || d.fill <= 0.0 || d.fill > 1000.0 || d.max_width <= 0.0 || d.max_width > 10_000.0 {
                            return Err(Error::Invalid(format!(
                                "{side} part {}: daylight slopes must be in (0, 1000] and the width in (0, 10000]",
                                i + 1
                            )));
                        }
                        if i + 1 != subs.len() {
                            return Err(Error::Invalid(format!("{side}: the daylight must be the last part")));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn needs_ground(&self) -> bool {
        self.left.iter().chain(&self.right).any(|s| matches!(s, Sub::Daylight(_)))
    }
}

/// How a daylight slope ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaylightStatus {
    /// The side has no daylight part.
    NotRequested,
    /// The slope met the ground.
    Found,
    /// It ran to the widest allowed without meeting the ground.
    TooWide,
    /// It left the existing surface before meeting the ground.
    OutsideSurface,
}

/// One point of a section.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionPoint {
    pub code: String,
    /// Distance from the alignment, positive to the right.
    pub offset: f64,
    pub z: f64,
}

/// The cross section at one station, left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub station: f64,
    /// The alignment's position and heading here.
    pub point: Vec2,
    pub heading: f64,
    pub points: Vec<SectionPoint>,
    pub left: DaylightStatus,
    pub right: DaylightStatus,
    /// The existing ground sampled across the section (offset, elevation), where it exists.
    pub ground: Vec<(f64, f64)>,
    pub cut: f64,
    pub fill: f64,
    /// False when part of the section is off the existing surface, so its areas are lower bounds.
    pub complete: bool,
}

/// What to build.
#[derive(Clone, Debug)]
pub struct Options {
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// Regular spacing of the sections; sections are also made at every geometry and profile
    /// change and at each end.
    pub step: f64,
    /// Spacing of the ground samples across a section.
    pub ground_step: f64,
}

impl Default for Options {
    fn default() -> Options {
        Options { from: None, to: None, step: 20.0, ground_step: 0.5 }
    }
}

/// Earthwork between two consecutive sections.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeStep {
    pub from: f64,
    pub to: f64,
    pub cut: f64,
    pub fill: f64,
}

/// A built corridor.
#[derive(Clone, Debug, PartialEq)]
pub struct Corridor {
    pub sections: Vec<Section>,
    pub volumes: Vec<VolumeStep>,
    pub cut: f64,
    pub fill: f64,
    /// Sections whose ground was not fully known.
    pub incomplete: usize,
}

/// A line along the corridor that joins the same point of every section.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureLine {
    pub code: String,
    pub points: Vec<Vec3>,
}

impl Corridor {
    /// The corridor's world points, one per section point, in section order.
    fn world(&self, alignment: &Alignment) -> Vec<Vec<Vec3>> {
        self.sections
            .iter()
            .map(|s| {
                s.points
                    .iter()
                    .map(|p| alignment.offset_point(s.station, p.offset).map_or(Vec3::new(s.point.x, s.point.y, p.z), |q| Vec3::new(q.x, q.y, p.z)))
                    .collect()
            })
            .collect()
    }

    /// A line for each point of the section, from the first to the last station.
    pub fn feature_lines(&self, alignment: &Alignment) -> Vec<FeatureLine> {
        let world = self.world(alignment);
        let Some(first) = self.sections.first() else { return Vec::new() };
        (0..first.points.len())
            .map(|i| FeatureLine { code: first.points[i].code.clone(), points: world.iter().filter_map(|w| w.get(i).copied()).collect() })
            .collect()
    }

    /// The top of the corridor as triangles between consecutive sections.
    pub fn mesh(&self, alignment: &Alignment) -> Result<(Vec<Vec3>, Vec<[u32; 3]>)> {
        let world = self.world(alignment);
        let per = world.first().map_or(0, Vec::len);
        let total = per.saturating_mul(world.len());
        if total > crate::tin::MAX_POINTS {
            return Err(Error::TooLarge { what: "the corridor surface", got: total, limit: crate::tin::MAX_POINTS });
        }
        let points: Vec<Vec3> = world.iter().flatten().copied().collect();
        let mut tris = Vec::new();
        for k in 0..world.len().saturating_sub(1) {
            for i in 0..per.saturating_sub(1) {
                let (a, b) = ((k * per + i) as u32, (k * per + i + 1) as u32);
                let (c, d) = (((k + 1) * per + i) as u32, ((k + 1) * per + i + 1) as u32);
                // Split along the shorter diagonal so a twisted quad bends the least.
                let p = |j: u32| points.get(j as usize).copied().unwrap_or_default();
                if (p(a) - p(d)).len() <= (p(b) - p(c)).len() {
                    tris.push([a, b, d]);
                    tris.push([a, d, c]);
                } else {
                    tris.push([a, b, c]);
                    tris.push([b, d, c]);
                }
            }
        }
        Ok((points, tris))
    }

    /// The corridor top as a surface for queries (vertical faces are left out: a surface has one
    /// elevation at a place).
    pub fn surface(&self, alignment: &Alignment) -> Result<Tin> {
        let (points, tris) = self.mesh(alignment)?;
        Tin::from_mesh(points, tris)
    }
}

/// Build the corridor of `assembly` along `alignment` and `profile`.
///
/// `ground` is the existing surface, needed by a daylight part and by earthwork; without it the
/// corridor has sections only.
pub fn build(
    alignment: &Alignment,
    profile: &Profile,
    assembly: &Assembly,
    sup: Option<&SuperTable>,
    ground: Option<&Tin>,
    opts: &Options,
) -> Result<Corridor> {
    assembly.check()?;
    for (what, v) in [("the section spacing", opts.step), ("the ground sampling step", opts.ground_step)] {
        if !(v.is_finite() && v > 0.0) {
            return Err(Error::Invalid(format!("{what} must be a number greater than zero")));
        }
    }
    if assembly.needs_ground() && ground.is_none() {
        return Err(Error::Invalid("a daylight part needs an existing surface to meet".into()));
    }
    let stations = section_stations(alignment, profile, sup, opts)?;
    let mut sections = Vec::with_capacity(stations.len());
    for &st in &stations {
        sections.push(section_at(alignment, profile, assembly, sup, ground, opts, st)?);
    }
    let mut volumes = Vec::new();
    let (mut cut, mut fill) = (0.0, 0.0);
    for w in sections.windows(2) {
        let len = w[1].station - w[0].station;
        let step =
            VolumeStep { from: w[0].station, to: w[1].station, cut: (w[0].cut + w[1].cut) / 2.0 * len, fill: (w[0].fill + w[1].fill) / 2.0 * len };
        cut += step.cut;
        fill += step.fill;
        volumes.push(step);
    }
    let incomplete = sections.iter().filter(|s| !s.complete).count();
    Ok(Corridor { sections, volumes, cut, fill, incomplete })
}

fn section_stations(alignment: &Alignment, profile: &Profile, sup: Option<&SuperTable>, opts: &Options) -> Result<Vec<f64>> {
    let mut lo = alignment.start_station.max(profile.start_station());
    let mut hi = alignment.end_station().min(profile.end_station());
    if let Some(f) = opts.from {
        lo = lo.max(finite("the first station", f)?);
    }
    if let Some(t) = opts.to {
        hi = hi.min(finite("the last station", t)?);
    }
    if hi - lo <= 1e-6 {
        return Err(Error::Geometry(format!(
            "the alignment (stations {:.3} to {:.3}) and the profile ({:.3} to {:.3}) share no length to build on",
            alignment.start_station,
            alignment.end_station(),
            profile.start_station(),
            profile.end_station()
        )));
    }
    let n = ((hi - lo) / opts.step).ceil();
    if n > MAX_STATIONS as f64 {
        return Err(Error::TooLarge { what: "the number of sections", got: n as usize, limit: MAX_STATIONS });
    }
    let mut marks = vec![lo, hi];
    marks.extend((1..n as usize).map(|k| lo + opts.step * k as f64));
    let mut s = alignment.start_station;
    for e in alignment.elements() {
        marks.push(s);
        s += e.length();
        marks.push(s);
    }
    for p in profile.pvis() {
        marks.push(p.station);
    }
    for c in profile.curve_infos() {
        marks.push(c.bvc_station);
        marks.push(c.evc_station);
    }
    if let Some(t) = sup {
        marks.extend(t.entries().iter().map(|e| e.station));
    }
    marks.retain(|m| m.is_finite() && *m >= lo && *m <= hi);
    marks.sort_by(f64::total_cmp);
    marks.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    if marks.len() > MAX_STATIONS {
        return Err(Error::TooLarge { what: "the number of sections", got: marks.len(), limit: MAX_STATIONS });
    }
    Ok(marks)
}

fn section_at(
    alignment: &Alignment,
    profile: &Profile,
    assembly: &Assembly,
    sup: Option<&SuperTable>,
    ground: Option<&Tin>,
    opts: &Options,
    station: f64,
) -> Result<Section> {
    let station = station.clamp(profile.start_station(), profile.end_station());
    let z0 = profile.elevation(station).ok_or_else(|| Error::Geometry(format!("the profile has no elevation at station {station:.3}")))?;
    let frame = alignment.frame(station).ok_or_else(|| Error::Geometry(format!("station {station:.3} is not on the alignment")))?;
    let lane = sup.and_then(|t| t.at(station));
    let at = |offset: f64| alignment.offset_point(station, offset);
    let mut left = side(&assembly.left, -1.0, z0, lane.map(|l| l.0), station, alignment, ground);
    let mut right = side(&assembly.right, 1.0, z0, lane.map(|l| l.1), station, alignment, ground);
    left.points.reverse();
    let mut points = left.points;
    points.push(SectionPoint { code: "CL".into(), offset: 0.0, z: z0 });
    points.append(&mut right.points);
    let mut complete = true;
    let mut samples = Vec::new();
    let (mut cut, mut fill) = (0.0, 0.0);
    if let Some(tin) = ground {
        let design: Vec<(f64, f64)> = points.iter().map(|p| (p.offset, p.z)).collect();
        samples = areas::sample_ground(tin, &at, &design, opts.ground_step);
        let a = section_areas(&design, &samples);
        (cut, fill, complete) = (a.cut, a.fill, a.complete);
    }
    // A slope that never met the ground leaves the section short of where it should end.
    let short = |st: DaylightStatus| matches!(st, DaylightStatus::TooWide | DaylightStatus::OutsideSurface);
    complete &= !short(left.status) && !short(right.status);
    Ok(Section {
        station,
        point: frame.point,
        heading: frame.heading,
        points,
        left: left.status,
        right: right.status,
        ground: samples.into_iter().filter_map(|(o, z)| z.map(|z| (o, z))).collect(),
        cut,
        fill,
        complete,
    })
}

struct Side {
    points: Vec<SectionPoint>,
    status: DaylightStatus,
}

/// One side of the section, from the centre line outward. `sign` is -1 for the left.
fn side(subs: &[Sub], sign: f64, z0: f64, lane: Option<f64>, station: f64, alignment: &Alignment, ground: Option<&Tin>) -> Side {
    let (mut x, mut z) = (0.0_f64, z0);
    let mut points = Vec::with_capacity(subs.len());
    let mut status = DaylightStatus::NotRequested;
    for sub in subs {
        match sub {
            Sub::Slope { code, width, slope, follow } => {
                let sl = if *follow { lane.unwrap_or(*slope) } else { *slope };
                x += width;
                z += sl * width;
                points.push(SectionPoint { code: code.clone(), offset: sign * x, z });
            }
            Sub::Step { code, dx, dz } => {
                x += dx;
                z += dz;
                points.push(SectionPoint { code: code.clone(), offset: sign * x, z });
            }
            Sub::Daylight(d) => {
                let ground_at = |dist: f64| ground.and_then(|t| alignment.offset_point(station, sign * (x + dist)).and_then(|p| t.elevation(p)));
                let hit = daylight::find(d, z, ground_at);
                status = hit.status;
                points.push(SectionPoint { code: d.code.clone(), offset: sign * (x + hit.distance), z: hit.z });
            }
        }
    }
    Side { points, status }
}

#[cfg(test)]
mod tests;
