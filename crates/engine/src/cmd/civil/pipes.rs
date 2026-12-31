// SPDX-License-Identifier: MIT OR Apache-2.0
//! Gravity pipe networks in the drawing: PIPENET, PIPEANALYZE, PIPESIZE and PIPEPROFILE.
//!
//! A structure is a circle, a pipe a line between two structures; each carries its definition as
//! extended data (application `FORJA_PIPES`, JSON v1) so the network survives DXF and DWG and
//! follows the geometry: the position of a structure is its circle's centre, so moving a circle
//! moves the network's plan, and a pipe's length and slope are always computed from the centres
//! and the inverts.

use std::collections::HashMap;

use forja_civil::pipes::{Catchment, Constants, Limits, Network, Options, Pipe, Rain, Report, Shape, Structure, analyze, size_pipes};
use forja_doc::{EntityKind, HAlign, Handle, LwPolyline, RawTag, Text, VAlign};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::{CommandSpec, Result, Session, add_on, ask, bad, civil, layer_param};
use crate::cmd::helpers::{circle, line};
use crate::cmd::{bool_or, f64_or, str_param};

pub(super) const APP: &str = "FORJA_PIPES";
const CHUNK: usize = 240;
const STRUCT_LAYER: &str = "C-STRM-STRC";
const PIPE_LAYER: &str = "C-STRM-PIPE";
/// Most structures or pipes one command takes.
const MAX_PARTS: usize = 100_000;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("pipenet", "Create Pipe Network...", run_net)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PIPENET))))
            .menu(&["Civil", "Pipe Network", "Create Pipe Network..."])
            .params("{name, structures: [{name, at: [x, y], rim?, sump?, diameter?, loss? (0.5), kind?, catchments?: [[area, c, tc]…], flow?}…], pipes: [{name, from, to, diameter | width + height, inv_up, inv_down, n? (0.013), material?}…], replace?: bool, layer?} → {network, structures, pipes}: structures are circles and pipes lines carrying their definition; `from` to `to` is the direction of flow"),
        CommandSpec::new("pipeanalyze", "Analyze Pipe Network...", run_analyze)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PIPEANALYZE))))
            .menu(&["Civil", "Pipe Network", "Analyze Pipe Network..."])
            .params("{network?, rain: intensity | {a, b, c} (i = a / (t + b)^c, t in minutes), units?: \"metric\" (mm/h, hectares, metres) | \"us\" (in/h, acres, feet), min_tc? (5), tailwater?, limits?: {min_cover, min_velocity, max_velocity, min_slope, max_slope, max_ratio}, mark?: bool (colour surcharged pipes and flooded structures red)} → {pipes: [{name, from, to, length, slope, flow, capacity, ratio, depth, velocity, froude, travel, condition, hglUp, hglDown, coverUp, coverDown}…], structures: [{name, flow, ca, tc, intensity, hgl, freeboard}…], issues: [{kind, item, message}…]}: rational method, Manning, hydraulic grade line"),
        CommandSpec::new("pipesize", "Size Pipes...", run_size)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PIPESIZE))))
            .menu(&["Civil", "Pipe Network", "Size Pipes..."])
            .params("{network?, rain, units?, min_tc?, tailwater?, sizes?: [diameters] (standard sizes of the unit system), ratio?: (0.8) flow over full capacity allowed} → {resized: [{pipe, old, new}…]}: the smallest standard diameter that carries each pipe's flow and is not smaller than the pipes feeding it; inverts are kept"),
        CommandSpec::new("pipeprofile", "Pipe Profile View...", run_profile)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::PIPEPROFILE))))
            .menu(&["Civil", "Pipe Network", "Pipe Profile View..."])
            .params("{network?, from: structure name (the run follows the flow to the outfall), at: [x, y], rain? (draws the grade line), units?, vscale? (vertical exaggeration, 5), layer? (prefix, default C-STRM-PROF)} → {structures, pipes, length}: structures as boxes from sump to rim, pipes as invert and crown lines, the water level when `rain` is given"),
    ]
}

// ---------- storage ----------

fn encode(v: &Value) -> Vec<RawTag> {
    let chars: Vec<char> = v.to_string().chars().collect();
    let mut tags = vec![RawTag { code: 1001, value: APP.into() }];
    tags.extend(chars.chunks(CHUNK).map(|c| RawTag { code: 1000, value: c.iter().collect() }));
    tags
}

fn decode(xdata: &[RawTag]) -> Option<Value> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let end = xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(xdata.len(), |k| start + 1 + k);
    let text: String = xdata.get(start + 1..end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    serde_json::from_str(&text).ok()
}

/// The network an object of the drawing belongs to and, for a structure, its name.
pub(super) fn part_of(xdata: &[RawTag]) -> Option<(String, Option<String>)> {
    let v = decode(xdata)?;
    let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    Some((text("net")?, if text("k").as_deref() == Some("s") { text("name") } else { None }))
}

fn shape_json(s: Shape) -> Value {
    match s {
        Shape::Circular { diameter } => json!(["c", diameter]),
        Shape::Rectangular { width, height } => json!(["r", width, height]),
    }
}

fn shape_from(v: &Value) -> Option<Shape> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i)?.as_f64().filter(|f| f.is_finite());
    match a.first()?.as_str()? {
        "c" => Some(Shape::Circular { diameter: n(1)? }),
        "r" => Some(Shape::Rectangular { width: n(1)?, height: n(2)? }),
        _ => None,
    }
}

fn structure_json(net: &str, s: &Structure) -> Value {
    json!({
        "v": 1, "k": "s", "net": net, "name": s.name, "rim": s.rim, "sump": s.sump, "d": s.diameter,
        "loss": s.loss, "kind": s.kind, "q": s.flow,
        "cat": s.catchments.iter().map(|c| json!([c.area, c.c, c.tc])).collect::<Vec<_>>(),
    })
}

fn pipe_json(net: &str, p: &Pipe) -> Value {
    json!({
        "v": 1, "k": "p", "net": net, "name": p.name, "from": p.from, "to": p.to, "sh": shape_json(p.shape),
        "n": p.n, "iu": p.inv_up, "id": p.inv_down, "mat": p.material,
    })
}

fn structure_from(v: &Value, at: Vec2) -> Option<Structure> {
    let f = |k: &str| v.get(k)?.as_f64().filter(|x| x.is_finite());
    let mut s = Structure::new(v.get("name")?.as_str()?, at);
    s.rim = f("rim");
    s.sump = f("sump");
    s.diameter = f("d").unwrap_or(0.0);
    s.loss = f("loss").unwrap_or(0.5);
    s.flow = f("q").unwrap_or(0.0);
    s.kind = v.get("kind").and_then(Value::as_str).unwrap_or_default().to_string();
    for c in v.get("cat")?.as_array()? {
        let a = c.as_array()?;
        let n = |i: usize| a.get(i)?.as_f64().filter(|x| x.is_finite());
        s.catchments.push(Catchment { area: n(0)?, c: n(1)?, tc: n(2)? });
    }
    Some(s)
}

fn pipe_from(v: &Value) -> Option<Pipe> {
    let f = |k: &str| v.get(k)?.as_f64().filter(|x| x.is_finite());
    let st = |k: &str| v.get(k)?.as_str().map(str::to_string);
    let mut p = Pipe::new(st("name")?, st("from")?, st("to")?, shape_from(v.get("sh")?)?, f("iu")?, f("id")?);
    p.n = f("n")?;
    p.material = st("mat").unwrap_or_default();
    Some(p)
}

/// Draw a network: a circle per structure and a line per pipe, with their definitions.
pub(super) fn draw_network(s: &mut Session, net: &Network) -> Result<(usize, usize)> {
    for st in net.structures() {
        let r = if st.diameter > 0.0 { st.diameter / 2.0 } else { 0.6 };
        add_on(s, STRUCT_LAYER, circle(st.p, r), encode(&structure_json(&net.name, st)))?;
    }
    for (i, p) in net.pipes().iter().enumerate() {
        let Some((a, b)) = net.ends(i) else { continue };
        let (Some(sa), Some(sb)) = (net.structures().get(a), net.structures().get(b)) else { continue };
        add_on(s, PIPE_LAYER, line(sa.p, sb.p), encode(&pipe_json(&net.name, p)))?;
    }
    Ok((net.structures().len(), net.pipes().len()))
}

/// Every pipe network drawn in the current space with the handles of its structure circles and
/// pipe lines, in drawing order.
pub(super) struct Found {
    pub net: Network,
    pub structure_handles: Vec<Handle>,
    pub pipe_handles: Vec<Handle>,
}

pub(super) fn all_networks(cmd: &str, s: &Session) -> Result<Vec<Found>> {
    let d = s.doc()?;
    let space = s.space();
    let Some(store) = d.space(&space) else { return Ok(Vec::new()) };
    type Parts = (Vec<(Structure, Handle)>, Vec<(Pipe, Handle)>);
    let mut order: Vec<String> = Vec::new();
    let mut parts: HashMap<String, Parts> = HashMap::new();
    for e in store.iter() {
        let Some(v) = decode(&e.common.xdata) else { continue };
        let Some(name) = v.get("net").and_then(Value::as_str) else { continue };
        let entry = parts.entry(name.to_string()).or_insert_with(|| {
            order.push(name.to_string());
            (Vec::new(), Vec::new())
        });
        match (v.get("k").and_then(Value::as_str), &e.kind) {
            (Some("s"), EntityKind::Circle(c)) => {
                if let Some(st) = structure_from(&v, Vec2::new(c.center.x, c.center.y)) {
                    entry.0.push((st, e.handle));
                }
            }
            (Some("p"), _) => {
                if let Some(p) = pipe_from(&v) {
                    entry.1.push((p, e.handle));
                }
            }
            _ => {}
        }
    }
    order
        .into_iter()
        .map(|name| {
            let (structs, pipes) = parts.remove(&name).unwrap_or_default();
            let (sh, ph): (Vec<Handle>, Vec<Handle>) = (structs.iter().map(|x| x.1).collect(), pipes.iter().map(|x| x.1).collect());
            let net = Network::new(name.clone(), structs.into_iter().map(|x| x.0).collect(), pipes.into_iter().map(|x| x.0).collect())
                .map_err(|e| bad(cmd, format!("pipe network \"{name}\" in the drawing is damaged: {e}")))?;
            Ok(Found { net, structure_handles: sh, pipe_handles: ph })
        })
        .collect()
}

fn pick(cmd: &str, s: &Session, p: &Value) -> Result<Found> {
    let mut all = all_networks(cmd, s)?;
    match str_param(p, "network") {
        Some(n) => match all.iter().position(|f| f.net.name == n) {
            Some(i) => Ok(all.swap_remove(i)),
            None => Err(bad(
                cmd,
                format!("there is no pipe network named \"{n}\" (found: {})", all.iter().map(|f| f.net.name.as_str()).collect::<Vec<_>>().join(", ")),
            )),
        },
        None => match all.len() {
            0 => Err(bad(cmd, "there is no pipe network in the drawing: create one with PIPENET or import LandXML")),
            1 => Ok(all.remove(0)),
            _ => {
                Err(bad(cmd, format!("name the network with `network`: {}", all.iter().map(|f| f.net.name.as_str()).collect::<Vec<_>>().join(", "))))
            }
        },
    }
}

// ---------- parameters ----------

fn num(cmd: &str, v: &Value, key: &str) -> Result<Option<f64>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_f64().filter(|f| f.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a number"))),
    }
}

fn req(cmd: &str, v: &Value, key: &str) -> Result<f64> {
    num(cmd, v, key)?.ok_or_else(|| bad(cmd, format!("`{key}` (number) is required")))
}

fn text(cmd: &str, v: &Value, key: &str) -> Result<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string).filter(|t| !t.is_empty()).ok_or_else(|| bad(cmd, format!("`{key}` (text) is required")))
}

fn parse_structure(cmd: &str, v: &Value) -> Result<Structure> {
    let at = v.get("at").and_then(crate::cmd::point_value).ok_or_else(|| bad(cmd, "a structure needs `at`: [x, y]"))?;
    let mut s = Structure::new(text(cmd, v, "name")?, at);
    s.rim = num(cmd, v, "rim")?;
    s.sump = num(cmd, v, "sump")?;
    s.diameter = num(cmd, v, "diameter")?.unwrap_or(0.0);
    s.loss = num(cmd, v, "loss")?.unwrap_or(0.5);
    s.flow = num(cmd, v, "flow")?.unwrap_or(0.0);
    s.kind = str_param(v, "kind").unwrap_or_default().to_string();
    for c in v.get("catchments").and_then(Value::as_array).into_iter().flatten() {
        let a = c.as_array().filter(|a| a.len() >= 2).ok_or_else(|| bad(cmd, "a catchment is [area, c, tc?]"))?;
        let n = |i: usize| a.get(i).and_then(Value::as_f64).filter(|f| f.is_finite());
        s.catchments.push(Catchment {
            area: n(0).ok_or_else(|| bad(cmd, "catchment area"))?,
            c: n(1).ok_or_else(|| bad(cmd, "catchment coefficient"))?,
            tc: n(2).unwrap_or(5.0),
        });
    }
    Ok(s)
}

fn parse_pipe(cmd: &str, v: &Value) -> Result<Pipe> {
    let shape = match (num(cmd, v, "diameter")?, num(cmd, v, "width")?, num(cmd, v, "height")?) {
        (Some(d), None, None) => Shape::Circular { diameter: d },
        (None, Some(width), Some(height)) => Shape::Rectangular { width, height },
        _ => return Err(bad(cmd, "a pipe needs `diameter`, or `width` and `height`")),
    };
    let mut p = Pipe::new(text(cmd, v, "name")?, text(cmd, v, "from")?, text(cmd, v, "to")?, shape, req(cmd, v, "inv_up")?, req(cmd, v, "inv_down")?);
    if let Some(n) = num(cmd, v, "n")? {
        p.n = n;
    }
    p.material = str_param(v, "material").unwrap_or_default().to_string();
    Ok(p)
}

fn options(cmd: &str, p: &Value) -> Result<Options> {
    let units = match str_param(p, "units").unwrap_or("metric") {
        "metric" | "si" => Constants::METRIC,
        "us" | "imperial" => Constants::US,
        other => return Err(bad(cmd, format!("`units` is \"metric\" or \"us\", not \"{other}\""))),
    };
    let rain = match p.get("rain") {
        Some(Value::Number(n)) => Rain::Constant(n.as_f64().unwrap_or(f64::NAN)),
        Some(r @ Value::Object(_)) => match num(cmd, r, "intensity")? {
            Some(i) => Rain::Constant(i),
            None => Rain::Idf { a: req(cmd, r, "a")?, b: req(cmd, r, "b")?, c: req(cmd, r, "c")? },
        },
        _ => return Err(bad(cmd, "`rain` is required: an intensity (mm/h or in/h) or {a, b, c} for i = a / (t + b)^c")),
    };
    let mut o = Options::new(rain);
    o.units = units;
    o.min_tc = num(cmd, p, "min_tc")?.unwrap_or(5.0);
    o.tailwater = num(cmd, p, "tailwater")?;
    if let Some(l) = p.get("limits").filter(|l| l.is_object()) {
        o.limits = Limits {
            min_cover: num(cmd, l, "min_cover")?,
            min_velocity: num(cmd, l, "min_velocity")?,
            max_velocity: num(cmd, l, "max_velocity")?,
            min_slope: num(cmd, l, "min_slope")?,
            max_slope: num(cmd, l, "max_slope")?,
            max_ratio: num(cmd, l, "max_ratio")?,
        };
    }
    Ok(o)
}

// ---------- PIPENET ----------

pub(super) fn run_net(s: &mut Session, p: &Value) -> Result<Value> {
    let name = text("pipenet", p, "name")?;
    let list = |key: &str| -> Result<&Vec<Value>> {
        let a = p.get(key).and_then(Value::as_array).ok_or_else(|| bad("pipenet", format!("`{key}` (list) is required")))?;
        if a.len() > MAX_PARTS { Err(bad("pipenet", format!("`{key}` has {} items; the limit is {MAX_PARTS}", a.len()))) } else { Ok(a) }
    };
    let structures = list("structures")?.iter().map(|v| parse_structure("pipenet", v)).collect::<Result<Vec<_>>>()?;
    let pipes = list("pipes")?.iter().map(|v| parse_pipe("pipenet", v)).collect::<Result<Vec<_>>>()?;
    let net = Network::new(name.clone(), structures, pipes).map_err(|e| civil("pipenet", e))?;
    let _ = layer_param("pipenet", p, "layer", STRUCT_LAYER)?;
    let existing = all_networks("pipenet", s).ok().and_then(|v| v.into_iter().find(|f| f.net.name == name));
    if let Some(old) = existing {
        if !bool_or(p, "replace", false) {
            return Err(bad("pipenet", format!("a pipe network named \"{name}\" already exists: pass `replace: true` to redraw it")));
        }
        for h in old.structure_handles.into_iter().chain(old.pipe_handles) {
            s.doc_mut()?.remove_entity(h);
        }
    }
    let (ns, np) = draw_network(s, &net)?;
    Ok(json!({ "network": name, "structures": ns, "pipes": np }))
}

// ---------- PIPEANALYZE ----------

fn opt(v: Option<f64>) -> Value {
    v.filter(|f| f.is_finite()).map_or(Value::Null, |f| json!(f))
}

fn report_json(net: &Network, r: &Report) -> Value {
    let pipes: Vec<Value> = r
        .pipes
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (a, b) = net.ends(i).unwrap_or((0, 0));
            let nm = |k: usize| net.structures().get(k).map(|s| s.name.clone()).unwrap_or_default();
            json!({
                "name": x.name, "from": nm(a), "to": nm(b), "length": x.geometry.length, "slope": opt(Some(x.geometry.slope)),
                "flow": x.flow, "capacity": opt(x.capacity), "ratio": opt(x.ratio), "depth": opt(x.depth), "velocity": opt(x.velocity),
                "froude": opt(x.froude), "travel": x.travel, "condition": x.condition, "hglUp": opt(x.hgl_up), "hglDown": opt(x.hgl_down),
                "coverUp": opt(x.cover_up), "coverDown": opt(x.cover_down),
            })
        })
        .collect();
    let structures: Vec<Value> = r
        .structures
        .iter()
        .map(|x| json!({ "name": x.name, "flow": x.flow, "ca": x.ca, "tc": x.tc, "intensity": x.intensity, "hgl": opt(x.hgl), "freeboard": opt(x.freeboard) }))
        .collect();
    let issues: Vec<Value> = r.issues.iter().map(|i| json!({ "kind": i.kind, "item": i.item, "message": i.message })).collect();
    json!({ "pipes": pipes, "structures": structures, "issues": issues })
}

pub(super) fn run_analyze(s: &mut Session, p: &Value) -> Result<Value> {
    let found = pick("pipeanalyze", s, p)?;
    let opts = options("pipeanalyze", p)?;
    let report = analyze(&found.net, &opts).map_err(|e| civil("pipeanalyze", e))?;
    if bool_or(p, "mark", false) {
        let red = |s: &mut Session, h: Handle| -> Result<()> {
            s.doc_mut()?.modify_entity(h, |e| e.common.color = forja_color::Color::Index(1))?;
            Ok(())
        };
        for (i, h) in found.pipe_handles.iter().enumerate() {
            if report.pipes.get(i).is_some_and(|x| x.condition == "surcharged" || x.condition == "adverse") {
                red(s, *h)?;
            }
        }
        for (i, h) in found.structure_handles.iter().enumerate() {
            if report.structures.get(i).and_then(|x| x.freeboard).is_some_and(|f| f < 0.0) {
                red(s, *h)?;
            }
        }
    }
    let mut out = report_json(&found.net, &report);
    out["network"] = json!(found.net.name);
    Ok(out)
}

// ---------- PIPESIZE ----------

const SIZES_METRIC: [f64; 18] = [0.15, 0.2, 0.25, 0.3, 0.375, 0.45, 0.525, 0.6, 0.675, 0.75, 0.9, 1.05, 1.2, 1.35, 1.5, 1.8, 2.1, 2.4];
const SIZES_US_IN: [f64; 18] = [6.0, 8.0, 10.0, 12.0, 15.0, 18.0, 21.0, 24.0, 27.0, 30.0, 36.0, 42.0, 48.0, 54.0, 60.0, 72.0, 84.0, 96.0];

pub(super) fn run_size(s: &mut Session, p: &Value) -> Result<Value> {
    let Found { mut net, pipe_handles, .. } = pick("pipesize", s, p)?;
    let opts = options("pipesize", p)?;
    let sizes: Vec<f64> = match p.get("sizes").and_then(Value::as_array) {
        Some(a) if a.len() <= 1000 => {
            a.iter().map(|v| v.as_f64().ok_or_else(|| bad("pipesize", "`sizes` must be numbers"))).collect::<Result<_>>()?
        }
        Some(_) => return Err(bad("pipesize", "too many sizes")),
        None if opts.units == Constants::US => SIZES_US_IN.iter().map(|d| d / 12.0).collect(),
        None => SIZES_METRIC.to_vec(),
    };
    let ratio = f64_or(p, "ratio", 0.8);
    let changed = size_pipes(&mut net, &opts, &sizes, ratio).map_err(|e| civil("pipesize", e))?;
    let by_name: HashMap<&str, usize> = net.pipes().iter().enumerate().map(|(i, x)| (x.name.as_str(), i)).collect();
    for c in &changed {
        let Some(&i) = by_name.get(c.pipe.as_str()) else { continue };
        let (Some(pipe), Some(&h)) = (net.pipes().get(i), pipe_handles.get(i)) else { continue };
        let tags = encode(&pipe_json(&net.name, pipe));
        s.doc_mut()?.modify_entity(h, |e| e.common.xdata = tags)?;
    }
    Ok(json!({ "network": net.name, "resized": changed.iter().map(|c| json!({ "pipe": c.pipe, "old": c.old, "new": c.new })).collect::<Vec<_>>() }))
}

// ---------- PIPEPROFILE ----------

fn poly(pts: Vec<Vec2>, closed: bool) -> EntityKind {
    EntityKind::LwPolyline(LwPolyline {
        vertices: pts.into_iter().map(|q| PolyVertex::with_bulge(q, 0.0)).collect(),
        closed,
        const_width: 0.0,
        elevation: 0.0,
        plinegen: false,
    })
}

pub(super) fn run_profile(s: &mut Session, p: &Value) -> Result<Value> {
    let found = pick("pipeprofile", s, p)?;
    let net = &found.net;
    let start = text("pipeprofile", p, "from")?;
    let at = p.get("at").and_then(crate::cmd::point_value).ok_or_else(|| bad("pipeprofile", "`at` ([x, y] of the profile's origin) is required"))?;
    let vscale = num("pipeprofile", p, "vscale")?.unwrap_or(5.0);
    if vscale <= 0.0 {
        return Err(bad("pipeprofile", "`vscale` must be greater than zero"));
    }
    let prefix = layer_param("pipeprofile", p, "layer", "C-STRM-PROF")?;
    let mut here = net
        .structures()
        .iter()
        .position(|x| x.name == start)
        .ok_or_else(|| bad("pipeprofile", format!("there is no structure \"{start}\" in network \"{}\"", net.name)))?;
    // Follow the flow down the lowest outlet of each structure to the outfall.
    let mut chain: Vec<(usize, Option<usize>)> = Vec::new();
    loop {
        let next = net.outgoing(here).iter().copied().min_by(|&a, &b| net.pipes()[a].inv_up.total_cmp(&net.pipes()[b].inv_up));
        chain.push((here, next));
        match next.and_then(|i| net.ends(i)) {
            Some((_, to)) if chain.len() <= net.structures().len() => here = to,
            _ => break,
        }
    }
    let report = if p.get("rain").is_some() { Some(analyze(net, &options("pipeprofile", p)?).map_err(|e| civil("pipeprofile", e))?) } else { None };

    // Station of each structure along the run, and the elevation range.
    let mut station = vec![0.0f64];
    for &(_, pipe) in &chain {
        if let Some(g) = pipe.and_then(|i| net.geometry(i)) {
            station.push(station.last().copied().unwrap_or(0.0) + g.run);
        }
    }
    let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut bounds = |z: f64| {
        zmin = zmin.min(z);
        zmax = zmax.max(z);
    };
    for &(si, pipe) in &chain {
        let st = &net.structures()[si];
        for z in [st.rim, st.sump].into_iter().flatten() {
            bounds(z);
        }
        if let Some(pp) = pipe.map(|i| &net.pipes()[i]) {
            bounds(pp.inv_up);
            bounds(pp.inv_up + pp.shape.rise());
        }
    }
    if let Some(pp) = chain.last().and_then(|&(si, _)| net.incoming(si).first()).map(|&i| &net.pipes()[i]) {
        bounds(pp.inv_down);
        bounds(pp.inv_down + pp.shape.rise());
    }
    if !zmin.is_finite() {
        return Err(bad("pipeprofile", "the run has no elevations to draw"));
    }
    let len = station.last().copied().unwrap_or(0.0);
    let th = ((len.max(1.0)) / 70.0).max(1e-6);
    let map = |x: f64, z: f64| Vec2::new(at.x + x, at.y + (z - zmin) * vscale);
    let style = s.doc()?.header.str("TEXTSTYLE", "Standard");
    let label = |s: &mut Session, layer: &str, at: Vec2, rot: f64, v: String| -> Result<()> {
        let pt = Vec3::new(at.x, at.y, 0.0);
        let kind = EntityKind::Text(Text {
            insert: pt,
            align_pt: Some(pt),
            height: th,
            value: v,
            rotation: rot,
            width_factor: 1.0,
            oblique: 0.0,
            style: style.clone(),
            halign: HAlign::Left,
            valign: VAlign::Bottom,
        });
        add_on(s, layer, kind, Vec::new())?;
        Ok(())
    };
    let mut ground = Vec::new();
    for (k, &(si, pipe)) in chain.iter().enumerate() {
        let st = &net.structures()[si];
        let x = station.get(k).copied().unwrap_or(len);
        let half = if st.diameter > 0.0 { st.diameter / 2.0 } else { 0.3 };
        let inv = pipe.map(|i| net.pipes()[i].inv_up).or_else(|| net.incoming(si).first().map(|&i| net.pipes()[i].inv_down));
        let bottom = st.sump.or(inv).unwrap_or(zmin);
        let top = st.rim.unwrap_or_else(|| inv.map_or(zmax, |z| z + 1.0));
        add_on(
            s,
            &format!("{prefix}-STRC"),
            poly(vec![map(x - half, bottom), map(x + half, bottom), map(x + half, top), map(x - half, top)], true),
            Vec::new(),
        )?;
        if st.rim.is_some() {
            ground.push(map(x, top));
        }
        label(s, &format!("{prefix}-TEXT"), map(x - half, top) + Vec2::new(0.0, th * 0.5), 0.0, st.name.clone())?;
    }
    if ground.len() >= 2 {
        add_on(s, &format!("{prefix}-GND"), poly(ground, false), Vec::new())?;
    }
    for (k, &(_, pipe)) in chain.iter().enumerate() {
        let Some(i) = pipe else { continue };
        let pp = &net.pipes()[i];
        let (x0, x1) = (station.get(k).copied().unwrap_or(0.0), station.get(k + 1).copied().unwrap_or(len));
        let rise = pp.shape.rise();
        add_on(s, &format!("{prefix}-PIPE"), poly(vec![map(x0, pp.inv_up), map(x1, pp.inv_down)], false), Vec::new())?;
        add_on(s, &format!("{prefix}-PIPE"), poly(vec![map(x0, pp.inv_up + rise), map(x1, pp.inv_down + rise)], false), Vec::new())?;
        if let Some((u, d)) = report.as_ref().and_then(|r| r.pipes.get(i)).and_then(|r| r.hgl_up.zip(r.hgl_down)) {
            add_on(s, &format!("{prefix}-HGL"), poly(vec![map(x0, u), map(x1, d)], false), Vec::new())?;
        }
        let g = net.geometry(i);
        let desc = format!(
            "{} {} {:.2}%",
            pp.name,
            match pp.shape {
                Shape::Circular { diameter } => format!("D{diameter:.3}"),
                Shape::Rectangular { width, height } => format!("{width:.2}x{height:.2}"),
            },
            g.map_or(0.0, |g| g.slope * 100.0)
        );
        // Two rows below the run, so neighbouring descriptions don't sit on each other or on the pipe lines.
        let row = if k % 2 == 0 { 2.5 } else { 4.0 };
        label(s, &format!("{prefix}-TEXT"), Vec2::new(at.x + x0 + (x1 - x0) * 0.04, at.y - th * row), 0.0, desc)?;
    }
    Ok(json!({ "network": net.name, "structures": chain.len(), "pipes": chain.iter().filter(|c| c.1.is_some()).count(), "length": len }))
}

#[cfg(test)]
mod tests;
