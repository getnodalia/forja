//! The Block Editor's authoring commands typed: BPARAMETER, BACTION, BGRIPSET, -BVSTATE, BVHIDE and
//! BVSHOW ask for each value as AutoCAD does, then run the command ([`super::author`]).

use std::collections::VecDeque;
use std::sync::Arc;

use forja_doc::dynblock::author::{grip_choices, places, suits};
use forja_doc::dynblock::{ActionKind, GripPart, Parameter, ParameterKind};
use forja_doc::{Drawing, EntityKind, Handle, Line};
use forja_geom::{Vec2, Vec3};
use serde_json::{Map, Value, json};

use super::author::{self, kind_name, labels, model, new_state_name, to_block, usual_grips};
use crate::cmd::curves::{KW, pick_aperture};
use crate::cmd::machines::{SelOutcome, SelectPhase};
use crate::units::parse_distance;
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

fn wrong(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

/// Text that answers a prompt, whichever way it came.
fn answer(i: &Input) -> Option<&str> {
    match i {
        Input::Text(t) | Input::Keyword(t) => Some(t.trim()),
        _ => None,
    }
}

/// A distance, or an angle in degrees, typed.
fn number(s: &Session, t: &str, angle: bool) -> Result<f64> {
    let n = if angle { s.angle_settings().amount(t).map(f64::to_degrees) } else { parse_distance(t) };
    n.filter(|n| n.is_finite()).ok_or_else(|| wrong(format!("\"{t}\" is not a number.")))
}

/// Run a command's last step: what is wrong with it is said, and the command ends.
fn end(s: &mut Session, r: Result<Value>) -> Result<Step> {
    match r {
        Ok(_) => Ok(Step::Done),
        Err(e) => {
            s.echo(e.to_string());
            Ok(Step::Cancel)
        }
    }
}

fn hexes(hs: &[Handle]) -> Vec<String> {
    hs.iter().map(|h| h.hex()).collect()
}

// ---------------- BPARAMETER ----------------

const ONE_VISIBILITY: &str = "The block already has a visibility parameter; a block has only one.";

const TYPES: &[(&str, &str)] = &[
    ("pOint", "point"),
    ("Linear", "linear"),
    ("Polar", "polar"),
    ("XY", "xy"),
    ("Rotation", "rotation"),
    ("Flip", "flip"),
    ("Visibility", "visibility"),
    ("looKup", "lookup"),
];

/// The value sets of a type: the parameter, what it is a set of, and whether of angles.
fn sets(kind: &str) -> &'static [(&'static str, &'static str, bool)] {
    match kind {
        "linear" => &[("values", "distance", false)],
        "polar" => &[("values", "distance", false), ("angles", "angle", true)],
        "xy" => &[("xValues", "horizontal distance", false), ("yValues", "vertical distance", false)],
        "rotation" => &[("values", "angle", true)],
        _ => &[],
    }
}

/// The labels of a type.
fn label_keys(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "polar" => &[("label", "distance property label"), ("angleLabel", "angle property label")],
        "xy" => &[("xLabel", "horizontal distance property label"), ("yLabel", "vertical distance property label")],
        "linear" => &[("label", "distance property label")],
        "rotation" => &[("label", "rotation property label")],
        "flip" => &[("label", "flip property label")],
        "point" => &[("label", "position property label")],
        "visibility" => &[("label", "visibility property label")],
        _ => &[("label", "lookup property label")],
    }
}

/// An option of the first prompt being answered.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Text(&'static str, &'static str),
    YesNo(&'static str, &'static str, bool),
    SetType(usize),
    List(usize),
    Limit(usize, &'static str, &'static str),
    BaseAngle,
}

/// BPARAMETER: the type, its points, its label's place and its grips; its names and values at the
/// first point's options.
#[derive(Default)]
pub(super) struct ParameterM {
    kind: Option<&'static str>,
    given: Map<String, Value>,
    asking: VecDeque<Ask>,
    first: Option<Vec2>,
    /// The end point, or the rotation's radius.
    second: bool,
    /// The rotation's default angle.
    angle: bool,
    label: bool,
}

impl ParameterM {
    /// BPARAMETER with its type chosen in a menu or the palette.
    pub(super) fn of(s: &Session, kind: &'static str) -> Result<Box<dyn Interactive>> {
        if kind == "visibility" && s.state()?.block_states().is_some() {
            return Err(wrong(ONE_VISIBILITY));
        }
        Ok(Box::new(ParameterM { kind: Some(kind), ..Default::default() }))
    }
    fn kind(&self) -> &'static str {
        self.kind.unwrap_or_default()
    }
    fn one_point(&self) -> bool {
        matches!(self.kind(), "point" | "visibility" | "lookup")
    }
    /// A visibility or lookup parameter is only its grip: it has no label apart.
    fn has_label(&self) -> bool {
        !matches!(self.kind(), "visibility" | "lookup")
    }
    fn first_prompt(&self) -> Prompt {
        let message = match self.kind() {
            "linear" => "Specify start point",
            "flip" => "Specify base point of reflection line",
            "point" | "visibility" | "lookup" => "Specify parameter location",
            _ => "Specify base point",
        };
        let mut options = vec!["Name", "Label"];
        if self.has_label() && self.kind() != "flip" {
            options.push("Chain");
        }
        options.extend(["Description", "Palette"]);
        if !sets(self.kind()).is_empty() {
            options.push("Value set");
        }
        Prompt::new(message, Accept::POINT).kw(&options)
    }
    fn ask(&self, a: Ask) -> Prompt {
        let set = |i: usize| sets(self.kind()).get(i).map_or("distance", |s| s.1);
        match a {
            Ask::Text(_, what) => Prompt::new(format!("Enter {what}"), Accept { number: true, ..Accept::TEXT }),
            Ask::YesNo(_, q, yes) => Prompt::new(q, KW).kw(&["Yes", "No"]).default(if yes { "Yes" } else { "No" }),
            Ask::SetType(i) => Prompt::new(format!("Enter {} value set type", set(i)), KW).kw(&["None", "List", "Increment"]).default("None"),
            Ask::List(i) => Prompt::new(format!("Enter list of {} values (separated by commas)", set(i)), Accept::TEXT),
            Ask::Limit(i, _, what) => Prompt::new(format!("Enter {what} {}", set(i)), Accept { number: true, ..Accept::TEXT }),
            Ask::BaseAngle => Prompt::new("Specify base angle", Accept::POINT_OR_NUMBER).default("0").base_opt(self.first),
        }
    }
    /// What an option of the first prompt asks for.
    fn option(&mut self, k: &str) {
        let asks: Vec<Ask> = match k {
            "Name" => vec![Ask::Text("name", "parameter name")],
            "Label" => label_keys(self.kind()).iter().map(|(key, what)| Ask::Text(key, what)).collect(),
            "Chain" => vec![Ask::YesNo("chain", "Evaluate associated actions when parameter is edited by another action?", false)],
            "Description" => vec![Ask::Text("description", "property description")],
            "Palette" => vec![Ask::YesNo("showProperties", "Display property in Properties palette?", true)],
            _ => (0..sets(self.kind()).len()).map(Ask::SetType).collect(),
        };
        self.asking.extend(asks);
    }
    /// The value set `i` being made.
    fn set(&mut self, i: usize) -> Option<&mut Map<String, Value>> {
        let key = sets(self.kind()).get(i)?.0;
        self.given.entry(key).or_insert_with(|| json!({})).as_object_mut()
    }
    fn answered(&mut self, s: &Session, a: Ask, i: &Input) -> Result<()> {
        let t = answer(i);
        match a {
            Ask::Text(key, _) => {
                if let Some(t) = t {
                    self.check_label(s, key, t)?;
                    self.given.insert(key.into(), json!(t));
                }
            }
            Ask::YesNo(key, _, usual) => {
                self.given.insert(key.into(), json!(t.map_or(usual, |t| t.to_ascii_uppercase().starts_with('Y'))));
            }
            Ask::SetType(n) => {
                if let Some(key) = sets(self.kind()).get(n).map(|s| s.0) {
                    self.given.remove(key);
                }
                match t.and_then(|t| t.chars().next()).map(|c| c.to_ascii_uppercase()) {
                    Some('L') => self.asking.push_front(Ask::List(n)),
                    Some('I') => {
                        for (key, what) in [("max", "maximum"), ("min", "minimum"), ("increment", "increment for")] {
                            self.asking.push_front(Ask::Limit(n, key, what));
                        }
                    }
                    _ => {}
                }
                // This one is answered; those it leads to come next.
                self.asking.retain(|x| *x != a);
                return Ok(());
            }
            Ask::List(n) => {
                let angle = sets(self.kind()).get(n).is_some_and(|s| s.2);
                let list =
                    t.unwrap_or_default().split([',', ' ']).filter(|t| !t.is_empty()).map(|t| number(s, t, angle)).collect::<Result<Vec<f64>>>()?;
                if let Some(set) = self.set(n).filter(|_| !list.is_empty()) {
                    set.insert("list".into(), json!(list));
                }
            }
            Ask::Limit(n, key, _) => {
                let angle = sets(self.kind()).get(n).is_some_and(|s| s.2);
                let v = t.map(|t| number(s, t, angle)).transpose()?;
                if let (Some(v), Some(set)) = (v, self.set(n)) {
                    set.insert(key.into(), json!(v));
                }
            }
            Ask::BaseAngle => {
                let v = match (i, self.first) {
                    (Input::Point(p), Some(b)) => (*p - b).angle().to_degrees(),
                    _ => t.map(|t| number(s, t, true)).transpose()?.unwrap_or(0.0),
                };
                self.given.insert("baseAngle".into(), json!(v));
            }
        }
        self.asking.pop_front();
        Ok(())
    }
    /// A label another parameter has is refused where it is typed.
    fn check_label(&self, s: &Session, key: &str, t: &str) -> Result<()> {
        let taken = |p: &Parameter| labels(&p.kind).iter().any(|l| l.eq_ignore_ascii_case(t));
        if key.to_ascii_lowercase().ends_with("label") && model(s)?.parameters.iter().any(taken) {
            return Err(wrong(format!("Another parameter is already called \"{t}\".")));
        }
        Ok(())
    }
    fn finish(&mut self, s: &mut Session, grips: usize) -> Result<Step> {
        self.given.insert("grips".into(), json!(grips));
        self.given.insert("type".into(), json!(self.kind()));
        let r = author::run_bparameter(s, &Value::Object(self.given.clone()));
        end(s, r)
    }
    /// The grips it can have.
    fn grips(&self) -> &'static [usize] {
        let z = Vec3::ZERO;
        let t = String::new;
        match self.kind() {
            "linear" => grip_choices(&ParameterKind::Linear {
                base: z,
                end: z,
                label: t(),
                description: t(),
                values: Default::default(),
                from_midpoint: false,
            }),
            "polar" => grip_choices(&ParameterKind::Polar {
                base: z,
                end: z,
                label: t(),
                description: t(),
                values: Default::default(),
                angle_label: t(),
                angles: Default::default(),
            }),
            "xy" => grip_choices(&ParameterKind::Xy {
                base: z,
                end: z,
                x_label: t(),
                y_label: t(),
                x_values: Default::default(),
                y_values: Default::default(),
            }),
            _ => &[0, 1],
        }
    }
}

impl Interactive for ParameterM {
    fn name(&self) -> &'static str {
        "BPARAMETER"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.kind.is_none() {
            let types: Vec<&str> = TYPES.iter().map(|t| t.0).collect();
            return Prompt::new("Enter parameter type", KW).kw(&types);
        }
        if let Some(a) = self.asking.front() {
            return self.ask(*a);
        }
        let Some(base) = self.first else { return self.first_prompt() };
        if !self.second && !self.one_point() {
            return match self.kind() {
                "rotation" => Prompt::new("Specify radius of parameter", Accept::POINT_OR_NUMBER).base(base).distance(),
                "flip" => Prompt::new("Specify endpoint of reflection line", Accept::POINT).base(base),
                _ => Prompt::new("Specify endpoint", Accept::POINT).base(base),
            };
        }
        if self.kind() == "rotation" && !self.angle {
            return Prompt::new("Specify default rotation angle", Accept::POINT_OR_NUMBER).kw(&["Base angle"]).default("0").base(base);
        }
        if !self.label && self.has_label() {
            return Prompt::new("Specify label location", Accept::POINT);
        }
        let counts: Vec<String> = self.grips().iter().map(ToString::to_string).collect();
        let counts: Vec<&str> = counts.iter().map(String::as_str).collect();
        Prompt::new("Enter number of grips", KW).kw(&counts).default(usual_grips(self.kind()).to_string())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.kind.is_none() {
            let Some(t) = answer(&i) else { return Ok(if i == Input::Enter { Step::Done } else { Step::Continue }) };
            self.kind = Some(TYPES.iter().find(|k| k.0 == t).ok_or_else(|| wrong("Choose one of the types."))?.1);
            if self.kind() == "visibility" && s.state()?.block_states().is_some() {
                s.echo(ONE_VISIBILITY);
                return Ok(Step::Cancel);
            }
            return Ok(Step::Continue);
        }
        if let Some(a) = self.asking.front().copied() {
            self.answered(s, a, &i)?;
            return Ok(Step::Continue);
        }
        let Some(base) = self.first else {
            match i {
                Input::Point(p) => {
                    self.first = Some(p);
                    self.given.insert(if self.one_point() { "at" } else { "base" }.into(), json!([p.x, p.y]));
                }
                Input::Keyword(k) => self.option(&k),
                Input::Enter => return Ok(Step::Done),
                _ => {}
            }
            return Ok(Step::Continue);
        };
        if !self.second && !self.one_point() {
            match (&i, self.kind()) {
                (Input::Point(p), "rotation") => self.given.insert("radius".into(), json!(p.dist(base))),
                (Input::Text(t), "rotation") => self.given.insert("radius".into(), json!(number(s, t, false)?)),
                (Input::Point(p), k) => {
                    let level = |a: f64, b: f64| (a - b).abs() < 1e-9;
                    if p.dist(base) < 1e-9 || (k == "xy" && (level(p.x, base.x) || level(p.y, base.y))) {
                        return Err(wrong("The two points must be apart (both horizontally and vertically for two distances)."));
                    }
                    self.given.insert("end".into(), json!([p.x, p.y]))
                }
                _ => return Ok(Step::Continue),
            };
            if self.given.get("radius").and_then(Value::as_f64).is_some_and(|r| r <= 0.0) {
                return Err(wrong("The radius must be more than 0."));
            }
            self.second = true;
            return Ok(Step::Continue);
        }
        if self.kind() == "rotation" && !self.angle {
            let from = self.given.get("baseAngle").and_then(Value::as_f64).unwrap_or(0.0);
            let v = match &i {
                Input::Keyword(_) => {
                    self.asking.push_front(Ask::BaseAngle);
                    return Ok(Step::Continue);
                }
                Input::Point(p) => (*p - base).angle().to_degrees() - from,
                Input::Text(t) => number(s, t, true)?,
                Input::Enter => 0.0,
                _ => return Ok(Step::Continue),
            };
            self.given.insert("angle".into(), json!(v));
            self.angle = true;
            return Ok(Step::Continue);
        }
        if !self.label && self.has_label() {
            match i {
                Input::Point(p) => {
                    self.given.insert("labelAt".into(), json!([p.x, p.y]));
                    self.label = true;
                }
                Input::Enter => self.label = true,
                _ => {}
            }
            return Ok(Step::Continue);
        }
        let grips = match answer(&i) {
            Some(t) => t.parse().ok().filter(|n| self.grips().contains(n)).ok_or_else(|| wrong("Choose one of the numbers."))?,
            None => usual_grips(self.kind()),
        };
        self.finish(s, grips)
    }
}

// ---------------- picking a parameter ----------------

/// The parameter named, or the one drawn nearest to the point picked.
fn picked(s: &Session, i: &Input) -> Result<Option<Parameter>> {
    let m = model(s)?;
    match i {
        Input::Text(t) | Input::Keyword(t) => {
            let v = t.trim().parse::<i32>().map_or_else(|_| json!(t), |n| json!(n));
            author::parameter(&m, "parameter", &json!({ "p": v }), "p")
                .map(Some)
                .map_err(|_| wrong(format!("There is no parameter \"{}\".", t.trim())))
        }
        Input::Point(p) => {
            let q = *p + to_block(s)?.xy();
            let far = pick_aperture(s) * 2.0;
            let near = m.parameters.iter().map(|x| (distance(&x.kind, q), x)).filter(|x| x.0 <= far).min_by(|a, b| a.0.total_cmp(&b.0));
            near.map(|x| Some(x.1.clone())).ok_or_else(|| wrong("There is no parameter there."))
        }
        _ => Ok(None),
    }
}

/// How far `p` is from where a parameter is.
fn distance(k: &ParameterKind, p: Vec2) -> f64 {
    let segment = |a: Vec3, b: Vec3| {
        let (a, b) = (a.xy(), b.xy());
        let u = b - a;
        let t = if u.len2() > 0.0 { ((p - a).dot(u) / u.len2()).clamp(0.0, 1.0) } else { 0.0 };
        p.dist(a + u * t)
    };
    match k {
        ParameterKind::Linear { base, end, .. }
        | ParameterKind::Polar { base, end, .. }
        | ParameterKind::Xy { base, end, .. }
        | ParameterKind::Alignment { base, end }
        | ParameterKind::Rotation { base, end, .. }
        | ParameterKind::Flip { base, end, .. } => segment(*base, *end),
        ParameterKind::Point { at, .. }
        | ParameterKind::Visibility { at, .. }
        | ParameterKind::Lookup { at, .. }
        | ParameterKind::BasePoint { at } => p.dist(at.xy()),
        ParameterKind::Other { .. } => f64::INFINITY,
    }
}

const SELECT_PARAMETER: Accept = Accept { point: true, number: true, text: true, select: false, enter: true };

/// BGRIPSET: the parameter, then how many grips it has.
#[derive(Default)]
pub(super) struct GripSetM {
    parameter: Option<Parameter>,
}

impl Interactive for GripSetM {
    fn name(&self) -> &'static str {
        "BGRIPSET"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let Some(p) = &self.parameter else { return Prompt::new("Select parameter", SELECT_PARAMETER) };
        let counts: Vec<String> = grip_choices(&p.kind).iter().map(ToString::to_string).collect();
        let counts: Vec<&str> = counts.iter().map(String::as_str).collect();
        Prompt::new("Enter number of grip objects for parameter", KW).kw(&counts).default(usual_grips(kind_name(&p.kind)).to_string())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let Some(p) = &self.parameter else {
            self.parameter = picked(s, &i)?;
            return Ok(if self.parameter.is_some() { Step::Continue } else { Step::Done });
        };
        let grips =
            answer(&i).map_or(Some(usual_grips(kind_name(&p.kind))), |t| t.parse().ok()).ok_or_else(|| wrong("Choose one of the numbers."))?;
        let r = author::run_bgripset(s, &json!({ "parameter": p.node, "grips": grips }));
        end(s, r)
    }
}

/// Typed `block.element.delete`: parameters named or picked, until Enter.
pub(super) struct DeleteM;

impl Interactive for DeleteM {
    fn name(&self) -> &'static str {
        "BLOCK.ELEMENT.DELETE"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Select parameter to delete", SELECT_PARAMETER)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let Some(p) = picked(s, &i)? else { return Ok(Step::Done) };
        author::run_delete(s, &json!({ "nodes": [p.node] }))?;
        Ok(Step::Continue)
    }
}

// ---------------- BACTION ----------------

/// Each action type's option, its name in JSON and one of its kind.
fn action_types() -> [(&'static str, &'static str, ActionKind); 7] {
    [
        ("Array", "array", ActionKind::Array { row_offset: 1.0, column_offset: 1.0 }),
        ("Move", "move", ActionKind::Move { multiplier: 1.0, angle_offset: 0.0 }),
        ("Scale", "scale", ActionKind::Scale { own_base: false }),
        ("sTretch", "stretch", ActionKind::Stretch { frame: Vec::new(), vertices: Vec::new(), multiplier: 1.0, angle_offset: 0.0 }),
        ("Rotate", "rotate", ActionKind::Rotate { own_base: false }),
        ("Flip", "flip", ActionKind::Flip),
        ("Lookup", "lookup", ActionKind::Lookup { columns: Vec::new(), rows: Vec::new() }),
    ]
}

/// The action types a parameter can have: their option and name.
fn fits(p: &Parameter) -> Vec<(&'static str, &'static str)> {
    action_types().into_iter().filter(|a| suits(&a.2, &p.kind)).map(|a| (a.0, a.1)).collect()
}

/// BACTION: the parameter, what it does, which of its points it follows, a stretch's frame, the
/// objects, and an array's spacing.
#[derive(Default)]
pub(super) struct ActionM {
    parameter: Option<Parameter>,
    /// The type chosen in a menu or the palette, before the parameter.
    wanted: Option<&'static str>,
    kind: Option<&'static str>,
    point: Option<GripPart>,
    frame: Vec<Vec2>,
    polygon: bool,
    framed: bool,
    sel: SelectPhase,
    rows: Option<f64>,
}

impl ActionM {
    /// BACTION with its type chosen in a menu or the palette.
    pub(super) fn of(s: &Session, kind: &'static str) -> Result<Box<dyn Interactive>> {
        if !model(s)?.parameters.iter().any(|p| fits(p).iter().any(|f| f.1 == kind)) {
            return Err(wrong(format!("The block has no parameter a {kind} action can follow: add one first (BPARAMETER).")));
        }
        Ok(Box::new(ActionM { wanted: Some(kind), ..Default::default() }))
    }
    fn kind(&self) -> &'static str {
        self.kind.unwrap_or_default()
    }
    /// The points of the parameter an action can follow, with their options.
    fn points(&self) -> Vec<(&'static str, GripPart, Vec3)> {
        let Some(p) = &self.parameter else { return Vec::new() };
        let option = |g: GripPart| match g {
            GripPart::Base => "sTart point",
            GripPart::End => "Second point",
            GripPart::EndXBaseY => "Xcorner",
            GripPart::BaseXEndY => "Ycorner",
            GripPart::At => "Point",
        };
        let order = [GripPart::Base, GripPart::End, GripPart::EndXBaseY, GripPart::BaseXEndY, GripPart::At];
        let at = places(&p.kind);
        order.into_iter().filter_map(|g| at.iter().find(|p| p.0 == g).map(|p| (option(g), g, p.1))).collect()
    }
    fn is_xy(&self) -> bool {
        self.parameter.as_ref().is_some_and(|p| matches!(p.kind, ParameterKind::Xy { .. }))
    }
    /// The next question's step, after the parameter and the type are known.
    fn choose(&mut self, kind: &'static str) {
        self.kind = Some(kind);
        let points = self.points();
        if !matches!(kind, "move" | "stretch") {
            self.point = Some(GripPart::At);
        } else if let [one] = points.as_slice() {
            self.point = Some(one.1);
        }
        self.framed = kind != "stretch";
    }
    fn finish(&self, s: &mut Session, columns: f64) -> Result<Step> {
        let mut p = json!({ "type": self.kind(), "parameter": self.parameter.as_ref().map(|p| p.node), "handles": hexes(&self.sel.picked) });
        if matches!(self.kind(), "move" | "stretch")
            && let Some(at) = self.point
        {
            p["point"] = json!(at.name());
        }
        if self.kind() == "stretch" {
            p["frame"] = json!(self.frame.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>());
        }
        if self.kind() == "array" {
            p["columnOffset"] = json!(columns);
            p["rowOffset"] = json!(self.rows.unwrap_or(0.0));
        }
        let r = author::run_baction(s, &p);
        s.set_selection(Vec::new());
        end(s, r)
    }
    fn frame_input(&mut self, i: &Input) -> Result<Step> {
        match i {
            Input::Point(p) if self.polygon => self.frame.push(*p),
            Input::Point(p) => {
                self.frame.push(*p);
                self.framed = self.frame.len() == 2;
            }
            Input::Keyword(k) if k == "Undo" => {
                self.frame.pop();
            }
            Input::Keyword(_) => self.polygon = true,
            Input::Enter if self.polygon && self.frame.len() >= 3 => self.framed = true,
            Input::Enter if self.frame.is_empty() => return Ok(Step::Done),
            _ => return Err(wrong("The frame needs more points.")),
        }
        Ok(Step::Continue)
    }
}

impl Interactive for ActionM {
    fn name(&self) -> &'static str {
        "BACTION"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let Some(p) = &self.parameter else { return Prompt::new("Select parameter", SELECT_PARAMETER) };
        if self.kind.is_none() {
            let options: Vec<&str> = fits(p).iter().map(|f| f.0).collect();
            return Prompt::new("Enter action type", KW).kw(&options);
        }
        if self.point.is_none() {
            let options: Vec<&str> = self.points().iter().map(|p| p.0).collect();
            return Prompt::new("Specify parameter point to associate with action", Accept::POINT).kw(&options).default("Second point");
        }
        if !self.framed {
            return match (self.polygon, self.frame.last()) {
                (false, None) => Prompt::new("Specify first corner of stretch frame", Accept::POINT).kw(&["CPolygon"]),
                (false, Some(c)) => Prompt::new("Specify opposite corner", Accept::POINT).corner(*c),
                (true, None) => Prompt::new("Specify first point of stretch frame", Accept::POINT),
                (true, Some(c)) => Prompt::new("Specify next point", Accept::POINT).kw(&["Undo"]).base(*c),
            };
        }
        if !self.sel.done {
            return self.sel.prompt();
        }
        let ask = |what: &str| Prompt::new(format!("Enter the distance between {what}"), Accept::POINT_OR_NUMBER).distance();
        if self.is_xy() && self.rows.is_none() { ask("rows (---)") } else { ask("columns (|||)") }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.parameter.is_none() {
            let Some(p) = picked(s, &i)? else { return Ok(Step::Done) };
            let fits = fits(&p);
            if fits.is_empty() {
                return Err(wrong(format!("No action can follow {}.", p.element)));
            }
            let one = match (self.wanted, fits.as_slice()) {
                (Some(w), all) if all.iter().any(|f| f.1 == w) => Some(w),
                (Some(w), _) => return Err(wrong(format!("A {w} action can't follow {}.", p.element))),
                (None, [one]) => Some(one.1),
                (None, _) => None,
            };
            self.parameter = Some(p);
            if let Some(kind) = one {
                self.choose(kind);
                if self.kind() == "lookup" {
                    return self.finish(s, 0.0);
                }
            }
            return Ok(Step::Continue);
        }
        if self.kind.is_none() {
            let Some(t) = answer(&i) else { return Ok(if i == Input::Enter { Step::Done } else { Step::Continue }) };
            let kind =
                self.parameter.as_ref().and_then(|p| fits(p).into_iter().find(|f| f.0 == t)).ok_or_else(|| wrong("Choose one of the types."))?;
            self.choose(kind.1);
            return Ok(Step::Continue);
        }
        if self.point.is_none() {
            let points = self.points();
            self.point = match &i {
                Input::Point(p) => {
                    let q = *p + to_block(s)?.xy();
                    points.iter().min_by(|a, b| a.2.xy().dist(q).total_cmp(&b.2.xy().dist(q))).map(|p| p.1)
                }
                Input::Enter => Some(GripPart::End),
                i => answer(i).and_then(|t| points.iter().find(|p| p.0 == t)).map(|p| p.1),
            };
            return Ok(Step::Continue);
        }
        if !self.framed {
            return self.frame_input(&i);
        }
        if !self.sel.done {
            return Ok(match self.sel.feed(s, &i)? {
                SelOutcome::More => Step::Continue,
                SelOutcome::Empty => Step::Done,
                SelOutcome::Done(_) if self.kind() == "array" => Step::Continue,
                SelOutcome::Done(_) => return self.finish(s, 0.0),
            });
        }
        let Some(t) = answer(&i) else { return Ok(if i == Input::Enter { Step::Done } else { Step::Continue }) };
        let n = number(s, t, false)?;
        if n == 0.0 {
            return Err(wrong("The distance between copies must be other than 0."));
        }
        if self.is_xy() && self.rows.is_none() {
            self.rows = Some(n);
            return Ok(Step::Continue);
        }
        self.finish(s, n)
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        if self.framed || self.frame.is_empty() {
            return Vec::new();
        }
        let mut pts = self.frame.clone();
        if let ([a], false) = (self.frame.as_slice(), self.polygon) {
            pts = vec![*a, Vec2::new(cursor.x, a.y), cursor, Vec2::new(a.x, cursor.y)];
        } else {
            pts.push(cursor);
        }
        let next = pts.iter().cycle().skip(1);
        pts.iter().zip(next).map(|(a, b)| EntityKind::Line(Line { a: a.to3(0.0), b: b.to3(0.0) })).collect()
    }
}

// ---------------- visibility states ----------------

#[derive(Clone, Copy, PartialEq)]
enum StateAsk {
    Option,
    NewName,
    NewShows,
    Set,
    Delete,
}

/// -BVSTATE: New, Set or Delete.
pub(super) struct StateM {
    ask: StateAsk,
    name: String,
}

impl Default for StateM {
    fn default() -> Self {
        StateM { ask: StateAsk::Option, name: String::new() }
    }
}

impl StateM {
    fn states(s: &Session) -> (String, Vec<String>) {
        let st = s.state().ok().and_then(|st| st.block_states());
        st.map(|(c, v)| (c, v.into_iter().map(|v| v.name).collect())).unwrap_or_default()
    }
}

impl Interactive for StateM {
    fn name(&self) -> &'static str {
        "BVSTATE"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if s.state()?.block_states().is_none() {
            s.echo("The block has no visibility parameter: add one first (BPARAMETER, Visibility).");
            return Ok(Step::Cancel);
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, s: &Session) -> Prompt {
        let (current, names) = StateM::states(s);
        let text = Accept { number: true, ..Accept::TEXT };
        match self.ask {
            StateAsk::Option => Prompt::new("Enter an option", KW).kw(&["New", "Set", "Delete"]),
            StateAsk::NewName => {
                let used: Vec<&str> = names.iter().map(String::as_str).collect();
                Prompt::new("Enter name for new visibility state", text).default(new_state_name(&used))
            }
            StateAsk::NewShows => {
                Prompt::new("Enter a new state option", KW).kw(&["Hide all", "Show all", "Current visibility"]).default("Current visibility")
            }
            StateAsk::Set => Prompt::new("Enter visibility state to set current", text).default(current),
            StateAsk::Delete => Prompt::new("Enter visibility state to delete", text).default(current),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let t = answer(&i).map(str::to_string);
        let (current, _) = StateM::states(s);
        let p = match (self.ask, t) {
            (StateAsk::Option, None) => return Ok(if i == Input::Enter { Step::Done } else { Step::Continue }),
            (StateAsk::Option, Some(t)) => {
                self.ask = match t.as_str() {
                    "New" => StateAsk::NewName,
                    "Set" => StateAsk::Set,
                    "Delete" => StateAsk::Delete,
                    _ => return Err(wrong("Choose one of the options.")),
                };
                return Ok(Step::Continue);
            }
            (StateAsk::NewName, t) => {
                self.name = t.unwrap_or_default();
                if StateM::states(s).1.iter().any(|n| n.eq_ignore_ascii_case(&self.name)) {
                    return Err(wrong(format!("There is already a visibility state called \"{}\".", self.name)));
                }
                self.ask = StateAsk::NewShows;
                return Ok(Step::Continue);
            }
            (StateAsk::NewShows, t) => {
                let shows = match t.as_deref() {
                    Some("Hide all") => "hide",
                    Some("Show all") => "show",
                    _ => "like",
                };
                json!({ "action": "new", "name": self.name, "shows": shows })
            }
            (StateAsk::Set, t) => json!({ "action": "set", "name": t.unwrap_or(current) }),
            (StateAsk::Delete, t) => json!({ "action": "delete", "name": t.unwrap_or(current) }),
        };
        author::run_bvstate(s, &p).map(|_| Step::Done)
    }
}

/// BVHIDE and BVSHOW: the objects, then whether for the state shown or for all of them. BVSHOW
/// shows what the state hides while it asks.
pub(super) struct VisibleM {
    show: bool,
    sel: SelectPhase,
    /// The drawing before BVSHOW showed the hidden objects.
    before: Option<Arc<Drawing>>,
}

impl VisibleM {
    pub(super) fn new(show: bool) -> Self {
        VisibleM { show, sel: SelectPhase::default(), before: None }
    }
    fn put_back(&mut self, s: &mut Session) {
        if let (Some(d), Ok(st)) = (self.before.take(), s.state_mut()) {
            st.doc = d;
            st.revision += 1;
        }
    }
}

impl Interactive for VisibleM {
    fn name(&self) -> &'static str {
        if self.show { "BVSHOW" } else { "BVHIDE" }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if s.state()?.block_states().is_none() {
            s.echo("The block has no visibility parameter: add one first (BPARAMETER, Visibility).");
            return Ok(Step::Cancel);
        }
        self.sel = SelectPhase::begin(s);
        if self.show {
            let st = s.state_mut()?;
            self.before = Some(st.doc.clone());
            st.show_every_state();
            st.revision += 1;
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if !self.sel.done {
            return self.sel.prompt();
        }
        let how = if self.show { "visible" } else { "invisible" };
        Prompt::new(format!("Make {how} for current state or all visibility states"), KW).kw(&["Current", "All"]).default("Current")
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if !self.sel.done {
            if matches!(self.sel.feed(s, &i)?, SelOutcome::Empty) {
                self.put_back(s);
                return Ok(Step::Done);
            }
            return Ok(Step::Continue);
        }
        let states = if answer(&i) == Some("All") { "all" } else { "current" };
        self.put_back(s);
        let r = author::run_visible(s, &json!({ "handles": hexes(&self.sel.picked), "states": states }), self.show);
        end(s, r)
    }
    fn cancelled(&mut self, s: &mut Session) {
        self.put_back(s);
    }
}
