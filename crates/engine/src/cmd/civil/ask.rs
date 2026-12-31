// SPDX-License-Identifier: MIT OR Apache-2.0
//! The prompts of the civil commands from a button, a menu or the command line. Each command is a
//! list of questions; the answers become the same JSON the command takes from a script, and its
//! own body runs with it, so a clicked road and a scripted one are the same road.

use forja_civil::Element;
use forja_doc::{EntityKind, Handle, LwPolyline};
use forja_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use super::align::{alignment_of, all_alignments, profile_of};
use super::{SURFACE_LAYER, format_station, pipes, tin_on_layer};
use crate::cmd::machines::{SelOutcome, SelectPhase, number};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{EngineError, Result, Session};

/// The body of a command: the function its JSON form runs.
pub type Run = fn(&mut Session, &Value) -> Result<Value>;
type Check = fn(&Session, &Value) -> Result<()>;
type Fallback = fn(&Session, &Value) -> Option<f64>;

/// Most points one command takes by clicking.
const MAX_POINTS: usize = 10_000;

/// What a number may be.
#[derive(Clone, Copy, PartialEq)]
enum Range {
    Any,
    /// Zero leaves the thing out.
    ZeroOrMore,
    Positive,
}

/// Which object answers an object question.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Alignment,
    Polyline,
    Network,
    Structure,
}

enum Ask {
    /// Any number of objects, left selected for the command's body.
    Objects,
    /// One object. A selected one, or the only one in the drawing, answers by itself.
    Object(Of, &'static str),
    /// A number stored under `key`, typed in hundredths when `percent`.
    Number { key: &'static str, message: &'static str, range: Range, percent: bool, default: Fallback },
    /// A point stored under `key`.
    Point { key: &'static str, message: &'static str },
    /// Points until Enter, stored under `points`.
    Points { first: &'static str, next: &'static str },
    /// Stations and elevations until Enter, stored under `pvis`.
    Profile,
    /// A point the command answers at once, again and again until Enter.
    Probe { key: &'static str, message: &'static str },
}

/// A civil command as a conversation.
pub struct Script {
    name: &'static str,
    asks: &'static [Ask],
    /// What must exist in the drawing, checked once the objects are known and before any number is
    /// asked, so that nobody types five answers to be told that there is no surface.
    check: Check,
    /// The answers as the command's parameters.
    build: fn(&Session, &Value) -> Result<Value>,
    run: Run,
    /// What to say about the result.
    say: fn(&Value) -> Vec<String>,
}

pub struct Talk {
    script: &'static Script,
    at: usize,
    checked: bool,
    answers: Value,
    points: Vec<Vec2>,
    /// The vertical points so far, and the station waiting for its elevation, then for its curve.
    pvis: Vec<[f64; 3]>,
    station: Option<f64>,
    elevation: Option<f64>,
    select: SelectPhase,
}

impl Talk {
    pub fn new(script: &'static Script) -> Talk {
        Talk {
            script,
            at: 0,
            checked: false,
            answers: json!({}),
            points: Vec::new(),
            pvis: Vec::new(),
            station: None,
            elevation: None,
            select: SelectPhase::default(),
        }
    }

    fn ask(&self) -> Option<&'static Ask> {
        self.script.asks.get(self.at)
    }

    /// Go to the next question that needs the person, or run the command after the last one.
    /// An answer the command refuses (a radius that does not fit, a road with no profile) is asked
    /// for again.
    fn advance(&mut self, s: &mut Session) -> Result<Step> {
        let asked = self.at;
        self.at += 1;
        self.settle(s).inspect_err(|_| self.at = asked)
    }

    /// Answer the object questions that the drawing answers by itself; run when nothing is left.
    fn settle(&mut self, s: &mut Session) -> Result<Step> {
        loop {
            match self.ask() {
                Some(Ask::Objects) => {
                    self.select = SelectPhase::begin(s);
                    if !self.select.done {
                        return Ok(Step::Continue);
                    }
                }
                Some(Ask::Object(of, _)) => {
                    let selected = s.selection();
                    let Some(answer) = selected.iter().find_map(|h| answer_of(s, *of, *h)).or_else(|| only(s, *of)) else {
                        missing(s, *of)?;
                        return Ok(Step::Continue);
                    };
                    self.keep(answer);
                }
                other => {
                    if !self.checked {
                        (self.script.check)(s, &self.answers)?;
                        self.checked = true;
                    }
                    if other.is_some() {
                        return Ok(Step::Continue);
                    }
                    let p = (self.script.build)(s, &self.answers)?;
                    let r = (self.script.run)(s, &p)?;
                    for line in (self.script.say)(&r) {
                        s.echo(line);
                    }
                    return Ok(Step::Done);
                }
            }
            self.at += 1;
        }
    }

    fn keep(&mut self, (key, value): (&'static str, Value)) {
        self.answers[key] = value;
    }

    fn profile_input(&mut self, s: &mut Session, i: &Input) -> Result<Step> {
        if matches!(i, Input::Keyword(_)) {
            (self.station, self.elevation) = (None, None);
            self.pvis.pop();
            return Ok(Step::Continue);
        }
        let typed = typed_number(i)?;
        match (self.station, self.elevation, typed) {
            (None, _, Some(v)) => {
                if self.pvis.last().is_some_and(|p| p[0] >= v) {
                    return Err(EngineError::Other("Each station must be past the one before.".into()));
                }
                self.station = Some(v);
            }
            (None, _, None) => {
                if self.pvis.len() < 2 {
                    return Err(EngineError::Other("A profile needs at least two stations.".into()));
                }
                let last = self.pvis.len() - 1;
                let pvis: Vec<Value> = self
                    .pvis
                    .iter()
                    .enumerate()
                    .map(|(i, p)| if i == 0 || i == last || p[2] <= 0.0 { json!([p[0], p[1]]) } else { json!([p[0], p[1], "parabola", p[2]]) })
                    .collect();
                self.answers["pvis"] = json!(pvis);
                return self.advance(s);
            }
            (Some(_), None, None) => return Err(EngineError::Other("Requires a number.".into())),
            (Some(st), None, Some(z)) => {
                if self.pvis.is_empty() {
                    self.pvis.push([st, z, 0.0]);
                    self.station = None;
                } else {
                    self.elevation = Some(z);
                }
            }
            (Some(st), Some(z), curve) => {
                let curve = curve.unwrap_or(0.0);
                if curve < 0.0 {
                    return Err(EngineError::Other("Requires a number that is zero or more.".into()));
                }
                if self.pvis.len() >= MAX_POINTS {
                    return Err(EngineError::Other("Too many points.".into()));
                }
                self.pvis.push([st, z, curve]);
                (self.station, self.elevation) = (None, None);
            }
        }
        Ok(Step::Continue)
    }
}

/// The number typed, `None` for Enter.
fn typed_number(i: &Input) -> Result<Option<f64>> {
    match i {
        Input::Text(t) => {
            let t = t.trim().trim_end_matches('%');
            number(t).filter(|v| v.is_finite()).map(Some).ok_or_else(|| EngineError::Other("Requires a number.".into()))
        }
        Input::Enter => Ok(None),
        _ => Err(EngineError::Other("Requires a number.".into())),
    }
}

/// The answer `h` gives to a question about `of`, when it is one.
fn answer_of(s: &Session, of: Of, h: Handle) -> Option<(&'static str, Value)> {
    let e = s.doc().ok()?.entity(h)?;
    match of {
        Of::Alignment => alignment_of("alignment", s, h).ok().map(|_| ("handle", json!(h.hex()))),
        Of::Polyline => matches!(e.kind, EntityKind::LwPolyline(_)).then(|| ("handle", json!(h.hex()))),
        Of::Network => pipes::part_of(&e.common.xdata).map(|(net, _)| ("network", json!(net))),
        Of::Structure => pipes::part_of(&e.common.xdata).and_then(|(net, st)| Some(("structure", json!([net, st?])))),
    }
}

/// The drawing's only alignment or network.
fn only(s: &Session, of: Of) -> Option<(&'static str, Value)> {
    match of {
        Of::Alignment => match all_alignments(s).ok()?.as_slice() {
            [(h, ..)] => Some(("handle", json!(h.hex()))),
            _ => None,
        },
        Of::Network => match pipes::all_networks("pipes", s).ok()?.as_slice() {
            [f] => Some(("network", json!(f.net.name))),
            _ => None,
        },
        Of::Polyline | Of::Structure => None,
    }
}

/// An error when there is nothing in the drawing that could answer.
fn missing(s: &Session, of: Of) -> Result<()> {
    let none = match of {
        Of::Network | Of::Structure => pipes::all_networks("pipes", s)?.is_empty(),
        Of::Alignment | Of::Polyline => false,
    };
    if none { Err(EngineError::Other("There is no pipe network in the drawing yet: create one first.".into())) } else { Ok(()) }
}

fn tidy(v: f64) -> String {
    let text = format!("{v:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

impl Interactive for Talk {
    fn name(&self) -> &'static str {
        self.script.name
    }

    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        // With something missing there is nothing to ask: say what and end.
        self.settle(s).or_else(|e| {
            s.echo(e.to_string());
            Ok(Step::Done)
        })
    }

    fn prompt(&self, s: &Session) -> Prompt {
        match self.ask() {
            None => Prompt::new("", Accept::NUMBER),
            Some(Ask::Objects) => self.select.prompt(),
            Some(Ask::Object(_, message)) => Prompt::new(*message, Accept::SELECT),
            Some(Ask::Number { message, default, percent, .. }) => {
                let p = Prompt::new(*message, Accept::NUMBER);
                match default(s, &self.answers) {
                    Some(v) => p.default(tidy(if *percent { v * 100.0 } else { v })),
                    None => p,
                }
            }
            Some(Ask::Point { message, .. } | Ask::Probe { message, .. }) => Prompt::new(*message, Accept::POINT),
            Some(Ask::Points { first, .. }) if self.points.is_empty() => Prompt::new(*first, Accept::POINT),
            Some(Ask::Points { next, .. }) => Prompt::new(*next, Accept::POINT).kw(&["Undo"]).base_opt(self.points.last().copied()),
            Some(Ask::Profile) => match (self.station, self.elevation) {
                (None, _) if self.pvis.is_empty() => Prompt::new("Specify first station", Accept::NUMBER),
                (None, _) => Prompt::new("Specify next station", Accept::NUMBER).kw(&["Undo"]),
                (Some(_), None) => Prompt::new("Specify elevation at that station", Accept::NUMBER),
                (Some(_), Some(_)) => Prompt::new("Specify vertical curve length there", Accept::NUMBER).default("0"),
            },
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        match self.ask() {
            None => Ok(Step::Done),
            Some(Ask::Objects) => match self.select.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => {
                    s.set_selection(hs);
                    self.advance(s)
                }
            },
            Some(Ask::Object(of, _)) => match i {
                Input::Pick(hs) => match hs.iter().find_map(|h| answer_of(s, *of, *h)) {
                    Some(answer) => {
                        self.keep(answer);
                        self.advance(s)
                    }
                    None => Err(EngineError::Other(
                        match of {
                            Of::Alignment | Of::Polyline => "That is not a polyline or an alignment.",
                            Of::Network => "That is not part of a pipe network.",
                            Of::Structure => "That is not a structure of a pipe network: pick one of its circles.",
                        }
                        .into(),
                    )),
                },
                Input::Enter => Ok(Step::Done),
                _ => Ok(Step::Continue),
            },
            Some(Ask::Number { key, range, percent, default, .. }) => {
                let v = match typed_number(&i)? {
                    Some(v) if *percent => v / 100.0,
                    Some(v) => v,
                    None => default(s, &self.answers).ok_or_else(|| EngineError::Other("Requires a number.".into()))?,
                };
                match range {
                    Range::Positive if v <= 0.0 => return Err(EngineError::Other("Requires a number above zero.".into())),
                    Range::ZeroOrMore if v < 0.0 => return Err(EngineError::Other("Requires a number that is zero or more.".into())),
                    _ => {}
                }
                self.keep((key, json!(v)));
                self.advance(s)
            }
            Some(Ask::Point { key, .. }) => match i {
                Input::Point(p) => {
                    self.keep((key, json!([p.x, p.y])));
                    self.advance(s)
                }
                Input::Enter => Ok(Step::Done),
                _ => Err(EngineError::Other("Requires a point.".into())),
            },
            Some(Ask::Probe { key, .. }) => match i {
                Input::Point(p) => {
                    self.keep((key, json!([p.x, p.y])));
                    let q = (self.script.build)(s, &self.answers)?;
                    let r = (self.script.run)(s, &q)?;
                    for line in (self.script.say)(&r) {
                        s.echo(line);
                    }
                    Ok(Step::Continue)
                }
                Input::Enter => Ok(Step::Done),
                _ => Err(EngineError::Other("Requires a point.".into())),
            },
            Some(Ask::Points { .. }) => match i {
                Input::Point(p) => {
                    if self.points.len() >= MAX_POINTS {
                        return Err(EngineError::Other("Too many points.".into()));
                    }
                    if self.points.last().is_none_or(|q| q.dist(p) > 0.0) {
                        self.points.push(p);
                    }
                    Ok(Step::Continue)
                }
                Input::Keyword(_) => {
                    self.points.pop();
                    Ok(Step::Continue)
                }
                Input::Enter if self.points.is_empty() => Ok(Step::Done),
                Input::Enter if self.points.len() < 2 => Err(EngineError::Other("At least two points are needed.".into())),
                Input::Enter => {
                    let points: Vec<Value> = self.points.iter().map(|p| json!([p.x, p.y])).collect();
                    self.keep(("points", json!(points)));
                    self.advance(s)
                }
                _ => Err(EngineError::Other("Requires a point.".into())),
            },
            Some(Ask::Profile) => self.profile_input(s, &i),
        }
    }

    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        if self.points.is_empty() {
            return Vec::new();
        }
        let mut line = self.points.clone();
        if matches!(self.ask(), Some(Ask::Points { .. })) {
            line.push(cursor);
        }
        let vertices = line.into_iter().map(PolyVertex::new).collect();
        vec![EntityKind::LwPolyline(LwPolyline { vertices, closed: false, const_width: 0.0, elevation: 0.0, plinegen: false })]
    }
}

// ---------- what the questions fall back on ----------

fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn points(v: &Value) -> Vec<Vec2> {
    let one = |p: &Value| Some(Vec2::new(p.get(0)?.as_f64()?, p.get(1)?.as_f64()?));
    v.get("points").and_then(Value::as_array).into_iter().flatten().filter_map(one).collect()
}

/// `v` cut to 1, 2 or 5 times a power of ten.
fn round_down(v: f64) -> f64 {
    if !(v.is_finite() && v > 0.0) {
        return 0.0;
    }
    let ten = 10f64.powf(v.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|k| k * ten).find(|x| *x <= v * (1.0 + 1e-9)).unwrap_or(ten)
}

fn surface(s: &Session, _: &Value) -> Result<()> {
    tin_on_layer("surface", s, SURFACE_LAYER)
        .map(|_| ())
        .map_err(|_| EngineError::Other("There is no surface in the drawing yet: create one from its points first.".into()))
}

fn anything(_: &Session, _: &Value) -> Result<()> {
    Ok(())
}

fn with_profile(s: &Session, a: &Value) -> Result<()> {
    let h = super::align::handle_param("profile", s, a)?;
    profile_of("profile", s, &json!({}), h)
        .map(|_| ())
        .map_err(|_| EngineError::Other("The alignment has no profile yet: define its elevations first.".into()))
}

fn contour_interval(s: &Session, _: &Value) -> Option<f64> {
    let (lo, hi) = tin_on_layer("surface", s, SURFACE_LAYER).ok()?.z_range()?;
    Some(round_down((hi - lo) / 10.0)).filter(|v| *v > 0.0).or(Some(1.0))
}

fn lowest(s: &Session, _: &Value) -> Option<f64> {
    tin_on_layer("surface", s, SURFACE_LAYER).ok()?.z_range().map(|z| z.0)
}

/// The largest round radius that fits every corner of the points picked.
fn fitting_radius(_: &Session, a: &Value) -> Option<f64> {
    let p = points(a);
    let fits = p.windows(3).filter_map(|w| {
        let (u, v) = (w[1] - w[0], w[2] - w[1]);
        let turn = (v.angle() - u.angle()).sin().atan2((v.angle() - u.angle()).cos()).abs();
        // Half of each side is left for the next corner. A straight run takes any radius.
        (turn > 1e-6 && turn < std::f64::consts::PI - 1e-6).then(|| u.len().min(v.len()) / 2.0 / (turn / 2.0).tan())
    });
    fits.reduce(f64::min).map(round_down).or(Some(0.0))
}

fn first_invert(s: &Session, a: &Value) -> Option<f64> {
    let ground = tin_on_layer("surface", s, SURFACE_LAYER).ok().zip(points(a).first().copied()).and_then(|(t, p)| t.elevation(p));
    Some(ground.map_or(0.0, |z| ((z - 1.5) * 100.0).round() / 100.0))
}

fn first_station(s: &Session, a: &Value) -> Option<f64> {
    let h = super::align::handle_param("profile", s, a).ok()?;
    profile_of("profile", s, &json!({}), h).ok().map(|p| p.start_station())
}

/// The smallest radius the alignment has, as a criterion that it meets.
fn own_radius(s: &Session, a: &Value) -> Option<f64> {
    let h = super::align::handle_param("designcheck", s, a).ok()?;
    let (al, _) = alignment_of("designcheck", s, h).ok()?;
    let radii = al.elements().iter().filter_map(|e| if let Element::Arc { start, center, .. } = e { Some(start.dist(*center)) } else { None });
    Some(radii.reduce(f64::min).map_or(0.0, round_down))
}

macro_rules! number {
    ($key:literal, $message:literal, $range:ident, $default:expr) => {
        Ask::Number { key: $key, message: $message, range: Range::$range, percent: false, default: $default }
    };
}
macro_rules! percent {
    ($key:literal, $message:literal, $range:ident, $default:expr) => {
        Ask::Number { key: $key, message: $message, range: Range::$range, percent: true, default: $default }
    };
}

const ALIGNMENT: Ask = Ask::Object(Of::Alignment, "Select alignment");
const NETWORK: Ask = Ask::Object(Of::Network, "Select a pipe or structure of the network");
const RAIN: Ask = number!("rain", "Specify rainfall intensity (mm/h)", Positive, |_, _| Some(50.0));
const LANE: Ask = number!("lane", "Specify lane width", Positive, |_, _| Some(3.5));
const SHOULDER: Ask = number!("shoulder", "Specify shoulder width", ZeroOrMore, |_, _| Some(1.0));
const SIDE: Ask = number!("side", "Specify side slope (horizontal for each 1 up)", Positive, |_, _| Some(2.0));

fn same(_: &Session, a: &Value) -> Result<Value> {
    Ok(a.clone())
}

fn quiet(_: &Value) -> Vec<String> {
    Vec::new()
}

/// A lane, a shoulder and side slopes to the ground, on both sides; without a surface there is no
/// ground to meet and the road ends at its shoulders.
fn road(s: &Session, a: &Value) -> Result<Value> {
    let mut subs = vec![json!({ "type": "lane", "width": f(a, "lane") })];
    if f(a, "shoulder") > 0.0 {
        subs.push(json!({ "type": "shoulder", "width": f(a, "shoulder"), "slope": -0.04 }));
    }
    if surface(s, a).is_ok() {
        subs.push(json!({ "type": "daylight", "cut": f(a, "side"), "fill": f(a, "side") }));
    }
    Ok(json!({ "handle": a["handle"], "assembly": { "subs": subs } }))
}

/// The structures and pipes along the points picked, falling at one slope. Rims come from the
/// surface when there is one; every structure but the outfall drains the same area.
fn network(s: &Session, a: &Value) -> Result<Value> {
    let ground = tin_on_layer("surface", s, SURFACE_LAYER).ok();
    let taken: Vec<String> = pipes::all_networks("pipenet", s)?.into_iter().map(|n| n.net.name).collect();
    let name = (1..).map(|n| format!("Network {n}")).find(|n| !taken.contains(n)).unwrap_or_default();
    let p = points(a);
    let (slope, diameter, area) = (f(a, "slope"), f(a, "diameter"), f(a, "area"));
    let mut invert = f(a, "invert");
    let (mut structures, mut lines) = (Vec::new(), Vec::new());
    for (i, at) in p.iter().enumerate() {
        let mut st = json!({ "name": format!("S{}", i + 1), "at": [at.x, at.y], "sump": invert });
        if let Some(z) = ground.as_ref().and_then(|t| t.elevation(*at)) {
            st["rim"] = json!(z);
        }
        if let Some(next) = p.get(i + 1) {
            if area > 0.0 {
                st["catchments"] = json!([[area, 0.7, 5.0]]);
            }
            let down = invert - at.dist(*next) * slope;
            lines.push(json!({
                "name": format!("P{}", i + 1), "from": format!("S{}", i + 1), "to": format!("S{}", i + 2),
                "diameter": diameter, "inv_up": invert, "inv_down": down,
            }));
            invert = down;
        }
        structures.push(st);
    }
    Ok(json!({ "name": name, "structures": structures, "pipes": lines }))
}

fn list<'a>(r: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    // The command line is no place for more lines than this; the rest is in the command's result.
    r.get(key).and_then(Value::as_array).into_iter().flatten().take(40)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn say_alignment(r: &Value) -> Vec<String> {
    vec![format!("Alignment of {:.2}, ends at station {}.", f(r, "length"), format_station(f(r, "endStation")))]
}

fn say_corridor(r: &Value) -> Vec<String> {
    let mut out = vec![format!("{} sections. Cut {:.2}, fill {:.2}, net {:.2}.", f(r, "sections"), f(r, "cut"), f(r, "fill"), f(r, "net"))];
    if f(r, "incomplete") > 0.0 {
        out.push(format!("{} sections do not reach the ground.", f(r, "incomplete")));
    }
    out
}

fn say_analysis(r: &Value) -> Vec<String> {
    let mut out: Vec<String> = list(r, "pipes")
        .map(|p| {
            let full = p.get("ratio").and_then(Value::as_f64).map_or("?".into(), |v| format!("{:.0}", v * 100.0));
            format!("{}: flow {:.4}, {full} % of its capacity, velocity {:.2}", text(p, "name"), f(p, "flow"), f(p, "velocity"))
        })
        .collect();
    out.extend(list(r, "issues").map(|i| format!("{}: {}", text(i, "item"), text(i, "message"))));
    out
}

pub static SURFCREATE: Script = Script {
    name: "SURFCREATE",
    asks: &[Ask::Objects],
    check: anything,
    build: same,
    run: super::surface::run_create,
    say: |r| vec![format!("Surface of {} triangles from {} points.", f(r, "triangles"), f(r, "points"))],
};
pub static SURFCONTOUR: Script = Script {
    name: "SURFCONTOUR",
    asks: &[number!("interval", "Specify contour interval", Positive, contour_interval)],
    check: surface,
    build: same,
    run: super::surface::run_contour,
    say: |r| vec![format!("{} contour lines at {} levels.", f(r, "lines"), f(r, "levels"))],
};
pub static SURFELEV: Script = Script {
    name: "SURFELEV",
    asks: &[Ask::Probe { key: "at", message: "Specify a point on the surface" }],
    check: surface,
    build: same,
    run: super::surface::run_elev,
    say: |r| match r.get("elevation").and_then(Value::as_f64) {
        Some(z) => vec![format!("Elevation {z:.3}, slope {:.2} %.", f(r, "slopePercent"))],
        None => vec!["The point is outside the surface.".into()],
    },
};
pub static SURFVOLUME: Script = Script {
    name: "SURFVOLUME",
    asks: &[number!("datum", "Specify the elevation to level the ground to", Any, lowest)],
    check: surface,
    build: same,
    run: super::surface::run_volume,
    say: |r| vec![format!("Cut {:.2}, fill {:.2}, net {:.2} over an area of {:.2}.", f(r, "cut"), f(r, "fill"), f(r, "net"), f(r, "area"))],
};
pub static ALIGNPI: Script = Script {
    name: "ALIGNPI",
    asks: &[
        Ask::Points { first: "Specify start of the alignment", next: "Specify next point of intersection" },
        number!("radius", "Specify curve radius at the corners", ZeroOrMore, fitting_radius),
    ],
    check: anything,
    build: |_, a| {
        let r = f(a, "radius");
        Ok(json!({ "pis": points(a).iter().map(|p| json!([p.x, p.y, r])).collect::<Vec<_>>() }))
    },
    run: super::align::run_alignpi,
    say: say_alignment,
};
pub static ALIGNPOLY: Script = Script {
    name: "ALIGNPOLY",
    asks: &[Ask::Object(Of::Polyline, "Select polyline")],
    check: anything,
    build: same,
    run: super::align::run_alignpoly,
    say: say_alignment,
};
pub static ALIGNSTATIONS: Script = Script {
    name: "ALIGNSTATIONS",
    asks: &[ALIGNMENT, number!("interval", "Specify station interval", Positive, |_, _| Some(20.0))],
    check: anything,
    build: same,
    run: super::align::run_stations,
    say: quiet,
};
pub static ALIGNLOCATE: Script = Script {
    name: "ALIGNLOCATE",
    asks: &[ALIGNMENT, Ask::Probe { key: "point", message: "Specify a point beside the alignment" }],
    check: anything,
    build: same,
    run: super::align::run_locate,
    say: |r| vec![format!("Station {}, offset {:.3}.", text(r, "stationText"), f(r, "offset"))],
};
pub static PROFILESET: Script = Script {
    name: "PROFILESET",
    asks: &[ALIGNMENT, Ask::Profile],
    check: anything,
    build: same,
    run: super::align::run_profileset,
    say: |r| vec![format!("Profile with {} vertical curves.", f(r, "curves"))],
};
pub static PROFILEELEV: Script = Script {
    name: "PROFILEELEV",
    asks: &[ALIGNMENT, number!("station", "Specify station", Any, first_station)],
    check: with_profile,
    build: same,
    run: super::align::run_profileelev,
    say: |r| vec![format!("Elevation {:.3}, grade {:.2} %.", f(r, "elevation"), f(r, "grade") * 100.0)],
};
pub static SUPERELEVATION: Script = Script {
    name: "SUPERELEVATION",
    asks: &[
        ALIGNMENT,
        percent!("normal", "Specify normal lane slope (%)", ZeroOrMore, |_, _| Some(0.02)),
        percent!("full", "Specify full superelevation (%)", Positive, |_, _| Some(0.06)),
        number!("runoff", "Specify runoff length", Positive, |_, _| Some(30.0)),
    ],
    check: anything,
    build: same,
    run: super::corridor::run_super,
    say: |r| vec![format!("Superelevation set for {} curves.", f(r, "curves"))],
};
pub static CORRIDOR: Script = Script {
    name: "CORRIDOR",
    asks: &[ALIGNMENT, LANE, SHOULDER, SIDE],
    check: with_profile,
    build: road,
    run: super::corridor::run_corridor,
    say: say_corridor,
};
pub static CORRIDORSECTIONS: Script = Script {
    name: "CORRIDORSECTIONS",
    asks: &[ALIGNMENT, LANE, SHOULDER, SIDE, Ask::Point { key: "origin", message: "Specify where to draw the sections" }],
    check: with_profile,
    build: |s, a| {
        let mut p = road(s, a)?;
        p["origin"] = a["origin"].clone();
        Ok(p)
    },
    run: super::corridor::run_views,
    say: |r| vec![format!("{} section views.", f(r, "views"))],
};
pub static DESIGNCHECK: Script = Script {
    name: "DESIGNCHECK",
    asks: &[
        ALIGNMENT,
        number!("minRadius", "Specify minimum curve radius, 0 for none", ZeroOrMore, own_radius),
        percent!("maxGrade", "Specify maximum grade (%), 0 for none", ZeroOrMore, |_, _| Some(0.08)),
    ],
    check: anything,
    build: |_, a| {
        let mut p = json!({ "handle": a["handle"] });
        for key in ["minRadius", "maxGrade"] {
            if f(a, key) > 0.0 {
                p[key] = a[key].clone();
            }
        }
        Ok(p)
    },
    run: super::corridor::run_check,
    say: |r| {
        let issues: Vec<String> = list(r, "issues").map(|i| format!("{}: {}", text(i, "stationText"), text(i, "message"))).collect();
        if issues.is_empty() { vec!["The alignment meets the criteria.".into()] } else { issues }
    },
};
pub static PIPENET: Script = Script {
    name: "PIPENET",
    asks: &[
        Ask::Points { first: "Specify the first structure, upstream", next: "Specify next structure downstream" },
        number!("diameter", "Specify pipe diameter", Positive, |_, _| Some(0.3)),
        number!("invert", "Specify invert elevation at the start", Any, first_invert),
        percent!("slope", "Specify pipe slope (%)", ZeroOrMore, |_, _| Some(0.01)),
        number!("area", "Specify area drained to each structure (ha)", ZeroOrMore, |_, _| Some(0.1)),
    ],
    check: anything,
    build: network,
    run: pipes::run_net,
    say: |r| vec![format!("{}: {} structures and {} pipes.", text(r, "network"), f(r, "structures"), f(r, "pipes"))],
};
pub static PIPEANALYZE: Script = Script {
    name: "PIPEANALYZE",
    asks: &[NETWORK, RAIN],
    check: anything,
    build: |_, a| Ok(json!({ "network": a["network"], "rain": a["rain"], "mark": true })),
    run: pipes::run_analyze,
    say: say_analysis,
};
pub static PIPESIZE: Script = Script {
    name: "PIPESIZE",
    asks: &[NETWORK, RAIN],
    check: anything,
    build: same,
    run: pipes::run_size,
    say: |r| {
        let changed: Vec<String> =
            list(r, "resized").map(|c| format!("{}: {} to {}", text(c, "pipe"), tidy(f(c, "old")), tidy(f(c, "new")))).collect();
        if changed.is_empty() { vec!["Every pipe already has the size it needs.".into()] } else { changed }
    },
};
pub static PIPEPROFILE: Script = Script {
    name: "PIPEPROFILE",
    asks: &[
        Ask::Object(Of::Structure, "Select the structure where the profile starts"),
        Ask::Point { key: "at", message: "Specify where to draw the profile" },
    ],
    check: anything,
    build: |_, a| Ok(json!({ "network": a["structure"][0], "from": a["structure"][1], "at": a["at"] })),
    run: pipes::run_profile,
    say: |r| vec![format!("Profile through {} structures, {:.2} long.", f(r, "structures"), f(r, "length"))],
};

#[cfg(test)]
mod tests;
