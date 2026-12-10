// SPDX-License-Identifier: MIT OR Apache-2.0
//! The rational method down a network, Manning's equation in each pipe, the hydraulic grade line
//! back up from the outfall, and the design checks.
//!
//! Indexes below come from a validated [`Network`] (vectors are sized from it), so they cannot be
//! out of range.

use super::hydraulics::{Constants, Depth, Shape, friction_slope, full_flow, normal_depth};
use super::{Geometry, MAX_ITEMS, Network};
use crate::error::{Error, Result};

/// A pipe whose ends are closer than this (in the drawing's unit) in plan is a drop connection:
/// water falls rather than runs, and Manning's equation does not apply.
const DROP_RUN: f64 = 1e-3;

/// Rainfall intensity as a function of the time of concentration, in mm/h (metric) or in/h (US).
#[derive(Clone, Debug, PartialEq)]
pub enum Rain {
    Constant(f64),
    /// i = a / (t + b)^c with t in minutes.
    Idf {
        a: f64,
        b: f64,
        c: f64,
    },
}

impl Rain {
    pub fn validate(&self) -> Result<()> {
        let ok = match *self {
            Rain::Constant(i) => i.is_finite() && i >= 0.0,
            Rain::Idf { a, b, c } => a.is_finite() && a >= 0.0 && b.is_finite() && b >= 0.0 && c.is_finite() && c >= 0.0,
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Invalid("the rainfall must be an intensity of zero or more, or an a / (t + b)^c curve with a, b and c of zero or more".into()))
        }
    }

    pub fn intensity(&self, minutes: f64) -> f64 {
        match *self {
            Rain::Constant(i) => i,
            Rain::Idf { a, b, c } => a / (minutes.max(0.0) + b).max(1e-9).powf(c),
        }
    }
}

/// Limits the design is checked against; a limit left `None` is not checked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    /// Soil above the crown of a pipe.
    pub min_cover: Option<f64>,
    pub min_velocity: Option<f64>,
    pub max_velocity: Option<f64>,
    pub min_slope: Option<f64>,
    pub max_slope: Option<f64>,
    /// Flow over full-flow capacity above which a pipe is flagged (1 flags only surcharge).
    pub max_ratio: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub units: Constants,
    pub rain: Rain,
    /// Shortest time of concentration used at an inlet, in minutes.
    pub min_tc: f64,
    /// Water level at the outfalls; `None` lets each outfall run at the normal depth of its pipes.
    pub tailwater: Option<f64>,
    pub limits: Limits,
}

impl Options {
    pub fn new(rain: Rain) -> Options {
        Options { units: Constants::METRIC, rain, min_tc: 5.0, tailwater: None, limits: Limits::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PipeResult {
    pub name: String,
    pub geometry: Geometry,
    /// Design flow entering the pipe.
    pub flow: f64,
    /// Flow the pipe carries full; `None` when it has no fall.
    pub capacity: Option<f64>,
    /// `flow / capacity`.
    pub ratio: Option<f64>,
    /// Normal depth; `None` when surcharged, dry or a drop.
    pub depth: Option<f64>,
    pub velocity: Option<f64>,
    pub froude: Option<f64>,
    /// Minutes the water takes to run the length of the pipe.
    pub travel: f64,
    /// `free`, `dry`, `surcharged`, `adverse` (no fall) or `drop`.
    pub condition: &'static str,
    /// Water level at the upstream and downstream ends; `None` for a pipe that carries no flow in
    /// the model (an extra outlet of a structure).
    pub hgl_up: Option<f64>,
    pub hgl_down: Option<f64>,
    /// Soil above the crown at each end, where the structures have a rim.
    pub cover_up: Option<f64>,
    pub cover_down: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructureResult {
    pub name: String,
    /// Flow leaving the structure (the design flow of its outgoing pipe, or of the outfall).
    pub flow: f64,
    /// Runoff area times coefficient arriving here.
    pub ca: f64,
    pub tc: f64,
    pub intensity: f64,
    /// Water level in the structure.
    pub hgl: Option<f64>,
    /// Rim minus water level; negative means the structure floods.
    pub freeboard: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub kind: &'static str,
    pub item: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub structures: Vec<StructureResult>,
    pub pipes: Vec<PipeResult>,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Copy)]
struct Hyd {
    capacity: Option<f64>,
    depth: Option<f64>,
    velocity: Option<f64>,
    froude: Option<f64>,
    travel: f64,
    condition: &'static str,
    surcharged: bool,
}

fn hydraulics(k: Constants, shape: Shape, n: f64, geo: Geometry, q: f64) -> Hyd {
    let none = Hyd { capacity: None, depth: None, velocity: None, froude: None, travel: 0.0, condition: "drop", surcharged: false };
    if geo.run < DROP_RUN {
        return none;
    }
    let capacity = (geo.slope > 0.0).then(|| full_flow(k, shape, n, geo.slope));
    if q <= 0.0 {
        return Hyd { capacity, depth: Some(0.0), velocity: Some(0.0), froude: Some(0.0), travel: 0.0, condition: "dry", surcharged: false };
    }
    match normal_depth(k, shape, n, geo.slope, q) {
        Depth::Open(y) => {
            let sec = shape.section(y);
            let v = if sec.area > 0.0 { q / sec.area } else { 0.0 };
            let froude = (sec.top > 0.0 && sec.area > 0.0).then(|| v / (k.g * sec.area / sec.top).sqrt());
            let travel = if v > 0.0 { geo.length / v / 60.0 } else { 0.0 };
            Hyd { capacity, depth: Some(y), velocity: Some(v), froude, travel, condition: "free", surcharged: false }
        }
        Depth::Surcharged => {
            let v = q / shape.full().area;
            Hyd {
                capacity,
                depth: None,
                velocity: Some(v),
                froude: None,
                travel: geo.length / v / 60.0,
                condition: if geo.slope > 0.0 { "surcharged" } else { "adverse" },
                surcharged: true,
            }
        }
    }
}

/// Run the whole analysis.
pub fn analyze(net: &Network, opts: &Options) -> Result<Report> {
    opts.rain.validate()?;
    if !(opts.min_tc.is_finite() && opts.min_tc >= 0.0) || opts.tailwater.is_some_and(|t| !t.is_finite()) {
        return Err(Error::Invalid("the minimum time of concentration must be zero or more and the tailwater a number".into()));
    }
    let k = opts.units;
    let (ns, np) = (net.structures().len(), net.pipes().len());
    if ns > MAX_ITEMS || np > MAX_ITEMS {
        return Err(Error::TooLarge { what: "the pipe network", got: ns.max(np), limit: MAX_ITEMS });
    }
    let mut issues: Vec<Issue> = Vec::new();
    let mut push = |kind: &'static str, item: &str, message: String| issues.push(Issue { kind, item: item.to_string(), message });

    // The pipe that carries a structure's flow: the lowest of its outlets.
    let primary: Vec<Option<usize>> = (0..ns)
        .map(|s| {
            let outs = net.outgoing(s);
            let best = outs.iter().copied().min_by(|&a, &b| net.pipes()[a].inv_up.total_cmp(&net.pipes()[b].inv_up));
            if outs.len() > 1 {
                push(
                    "diverges",
                    &net.structures()[s].name,
                    format!(
                        "{} pipes leave this structure: all the flow is sent down the lowest ({}); the others carry none in this model",
                        outs.len(),
                        best.map_or("", |b| net.pipes()[b].name.as_str())
                    ),
                );
            }
            best
        })
        .collect();

    // Flow, time of concentration and intensity, upstream to downstream.
    let (mut ca, mut tc, mut fixed) = (vec![0.0f64; ns], vec![0.0f64; ns], vec![0.0f64; ns]);
    let mut structures: Vec<StructureResult> = Vec::with_capacity(ns);
    structures.resize_with(ns, || StructureResult { name: String::new(), flow: 0.0, ca: 0.0, tc: 0.0, intensity: 0.0, hgl: None, freeboard: None });
    let mut pipe_hyd: Vec<Option<Hyd>> = vec![None; np];
    let mut pipe_flow = vec![0.0f64; np];
    for &s in net.order() {
        let st = &net.structures()[s];
        for c in &st.catchments {
            ca[s] += c.c * c.area;
            tc[s] = tc[s].max(c.tc.max(opts.min_tc));
        }
        fixed[s] += st.flow;
        let intensity = opts.rain.intensity(tc[s].max(opts.min_tc));
        let q = opts.units.rational_k * intensity * ca[s] + fixed[s];
        structures[s] = StructureResult { name: st.name.clone(), flow: q, ca: ca[s], tc: tc[s], intensity, hgl: None, freeboard: None };
        if let Some(p) = primary[s] {
            let pipe = &net.pipes()[p];
            let geo = net.geometry(p).unwrap_or(Geometry { run: 0.0, length: 0.0, slope: 0.0 });
            let h = hydraulics(k, pipe.shape, pipe.n, geo, q);
            pipe_flow[p] = q;
            pipe_hyd[p] = Some(h);
            let t = net.ends(p).map_or(s, |e| e.1);
            ca[t] += ca[s];
            fixed[t] += fixed[s];
            tc[t] = tc[t].max(tc[s] + h.travel);
        }
    }

    // Water levels, downstream to upstream.
    let mut level: Vec<Option<f64>> = vec![None; ns];
    let mut hgl_up: Vec<Option<f64>> = vec![None; np];
    let mut hgl_down: Vec<Option<f64>> = vec![None; np];
    for &s in net.order().iter().rev() {
        let Some(p) = primary[s] else {
            // An outfall: the tailwater, or the highest level its pipes run at on their own.
            level[s] = opts.tailwater.or_else(|| {
                net.incoming(s)
                    .iter()
                    .filter_map(|&i| {
                        let pipe = &net.pipes()[i];
                        let hy = pipe_hyd[i]?;
                        Some(pipe.inv_down + if hy.surcharged { pipe.shape.rise() } else { hy.depth.unwrap_or(0.0) })
                    })
                    .reduce(f64::max)
            });
            continue;
        };
        let (pipe, geo) = (&net.pipes()[p], net.geometry(p).unwrap_or(Geometry { run: 0.0, length: 0.0, slope: 0.0 }));
        let (Some(hy), Some(h_to)) = (pipe_hyd[p], net.ends(p).and_then(|e| level[e.1])) else { continue };
        let rise = pipe.shape.rise();
        let own = if hy.surcharged { rise } else { hy.depth.unwrap_or(0.0) };
        let down = h_to.max(pipe.inv_down + own);
        let up = if hy.condition == "drop" {
            down.max(pipe.inv_up)
        } else {
            let end_depth = (down - pipe.inv_down).clamp(own, rise);
            let sf = friction_slope(k, pipe.shape.section(end_depth), pipe.n, pipe_flow[p]);
            (down + sf * geo.length).max(pipe.inv_up + own)
        };
        hgl_up[p] = Some(up);
        hgl_down[p] = Some(down);
        let v = hy.velocity.unwrap_or(0.0);
        level[s] = Some(up + net.structures()[s].loss * v * v / (2.0 * k.g));
    }

    // Results and checks.
    for (s, st) in net.structures().iter().enumerate() {
        structures[s].hgl = level[s];
        structures[s].freeboard = st.rim.zip(level[s]).map(|(r, h)| r - h);
        if let Some(f) = structures[s].freeboard.filter(|&f| f < -1e-9) {
            push("flooding", &st.name, format!("the water level is {:.3} above the rim: the structure floods", -f));
        }
    }
    let lim = &opts.limits;
    let mut pipes: Vec<PipeResult> = Vec::with_capacity(np);
    for (i, pipe) in net.pipes().iter().enumerate() {
        let geo = net.geometry(i).unwrap_or(Geometry { run: 0.0, length: 0.0, slope: 0.0 });
        let (a, b) = net.ends(i).unwrap_or((0, 0));
        let hy = pipe_hyd[i].unwrap_or(Hyd {
            capacity: None,
            depth: None,
            velocity: None,
            froude: None,
            travel: 0.0,
            condition: "dry",
            surcharged: false,
        });
        let off_path = pipe_hyd[i].is_none();
        let rise = pipe.shape.rise();
        let cover = |st: usize, inv: f64| net.structures()[st].rim.map(|r| r - (inv + rise));
        let (cover_up, cover_down) = (cover(a, pipe.inv_up), cover(b, pipe.inv_down));
        let ratio = hy.capacity.filter(|&c| c > 0.0).map(|c| pipe_flow[i] / c);
        let name = pipe.name.as_str();
        if !off_path {
            match hy.condition {
                "adverse" => push(
                    "adverse-slope",
                    name,
                    format!("the pipe has no fall ({:.4}) and carries {:.4}: it can only run full under pressure", geo.slope, pipe_flow[i]),
                ),
                "surcharged" => push(
                    "surcharge",
                    name,
                    format!("the design flow {:.4} is more than the {:.4} the pipe carries full", pipe_flow[i], hy.capacity.unwrap_or(0.0)),
                ),
                "drop" => push("drop", name, "the pipe has no plan length (a drop connection): no hydraulics are computed for it".into()),
                _ => {}
            }
            if let (Some(r), Some(m)) = (ratio, lim.max_ratio)
                && r > m
                && !hy.surcharged
            {
                push("capacity", name, format!("the pipe runs at {:.0}% of its full capacity, over the {:.0}% limit", r * 100.0, m * 100.0));
            }
            if let (Some(v), Some(m)) = (hy.velocity, lim.max_velocity)
                && v > m
            {
                push("velocity-max", name, format!("velocity {v:.2} is over the maximum {m:.2}"));
            }
            if let (Some(v), Some(m)) = (hy.velocity, lim.min_velocity)
                && pipe_flow[i] > 0.0
                && v < m
            {
                push("velocity-min", name, format!("velocity {v:.2} is under the minimum {m:.2}: solids can settle"));
            }
        }
        if hy.condition != "drop" {
            if let Some(m) = lim.min_slope.filter(|&m| geo.slope < m) {
                push("slope-min", name, format!("slope {:.4} is under the minimum {m:.4}", geo.slope));
            }
            if let Some(m) = lim.max_slope.filter(|&m| geo.slope > m) {
                push("slope-max", name, format!("slope {:.4} is over the maximum {m:.4}", geo.slope));
            }
        }
        if let Some(m) = lim.min_cover {
            for (c, end) in [(cover_up, "upstream"), (cover_down, "downstream")] {
                if let Some(c) = c.filter(|&c| c < m) {
                    push("cover", name, format!("cover at the {end} end is {c:.3}, under the minimum {m:.3}"));
                }
            }
        }
        pipes.push(PipeResult {
            name: pipe.name.clone(),
            geometry: geo,
            flow: pipe_flow[i],
            capacity: hy.capacity,
            ratio,
            depth: hy.depth,
            velocity: hy.velocity,
            froude: hy.froude,
            travel: hy.travel,
            condition: if off_path { "unrouted" } else { hy.condition },
            hgl_up: hgl_up[i],
            hgl_down: hgl_down[i],
            cover_up,
            cover_down,
        });
    }
    // A pipe that gets smaller going downstream, and an outlet set above an incoming pipe.
    for (s, p) in primary.iter().enumerate() {
        let Some(p) = *p else { continue };
        let out = &net.pipes()[p];
        for &i in net.incoming(s) {
            let inc = &net.pipes()[i];
            if out.shape.rise() + 1e-9 < inc.shape.rise() {
                push(
                    "diameter-decrease",
                    &out.name,
                    format!(
                        "\"{}\" ({:.3}) is smaller than the \"{}\" ({:.3}) that feeds it",
                        out.name,
                        out.shape.rise(),
                        inc.name,
                        inc.shape.rise()
                    ),
                );
            }
            if out.inv_up > inc.inv_down + 1e-6 {
                push(
                    "invert-rise",
                    &net.structures()[s].name,
                    format!("\"{}\" leaves {:.3} above the invert of \"{}\" arriving: water backs up", out.name, out.inv_up - inc.inv_down, inc.name),
                );
            }
        }
    }
    Ok(Report { structures, pipes, issues })
}
