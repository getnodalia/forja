//! Making a block dynamic in the Block Editor: BPARAMETER, BACTION, BGRIPSET, BCYCLEORDER, BVSTATE,
//! BVHIDE, BVSHOW and BLOOKUPTABLE, and the commands that list, change and delete what they make.
//! Points are the Block Editor's (the block's base point is the origin) and angles are in degrees;
//! the data itself is [`forja_doc::dynblock::author`]'s. Typed, they ask as AutoCAD does
//! ([`super::author_prompts`]).

use forja_doc::Handle;
use forja_doc::dynblock::author::{self, ActionChange, NewAction, NewParameter, NewState, ParameterChange};
use forja_doc::dynblock::{ActionKind, DynamicBlock, GripPart, LookupColumn, Parameter, ParameterKind, ValueSet};
use forja_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::author_prompts as typed;
use super::bedit::editing;
use crate::cmd::{CommandSpec, bad, point_value, points_param, str_param, targets};
use crate::{EngineError, Result, Session};

/// One command for each type of parameter and action, for menus and palettes: BPARAMETER and
/// BACTION with the type chosen.
fn one_type() -> impl Iterator<Item = CommandSpec> {
    macro_rules! parameter {
        ($id:literal, $kind:literal, $label:literal) => {
            CommandSpec::new($id, $label, |s, p| run_bparameter(s, &of_type(p, $kind)))
                .menu(&["Tools", "Dynamic Block", "Parameter", $label])
                .params("as BPARAMETER, its type given")
                .enabled(editing)
                .interactive(|s| typed::ParameterM::of(s, $kind))
        };
    }
    macro_rules! action {
        ($id:literal, $kind:literal, $label:literal) => {
            CommandSpec::new($id, $label, |s, p| run_baction(s, &of_type(p, $kind)))
                .menu(&["Tools", "Dynamic Block", "Action", $label])
                .params("as BACTION, its type given")
                .enabled(editing)
                .interactive(|s| typed::ActionM::of(s, $kind))
        };
    }
    [
        parameter!("bparameter.point", "point", "Point"),
        parameter!("bparameter.linear", "linear", "Linear"),
        parameter!("bparameter.polar", "polar", "Polar"),
        parameter!("bparameter.xy", "xy", "XY"),
        parameter!("bparameter.rotation", "rotation", "Rotation"),
        parameter!("bparameter.flip", "flip", "Flip"),
        parameter!("bparameter.visibility", "visibility", "Visibility"),
        parameter!("bparameter.lookup", "lookup", "Lookup"),
        action!("baction.move", "move", "Move"),
        action!("baction.stretch", "stretch", "Stretch"),
        action!("baction.scale", "scale", "Scale"),
        action!("baction.rotate", "rotate", "Rotate"),
        action!("baction.flip", "flip", "Flip"),
        action!("baction.array", "array", "Array"),
        action!("baction.lookup", "lookup", "Lookup"),
    ]
    .into_iter()
}

/// `p` with its type.
fn of_type(p: &Value, kind: &str) -> Value {
    let mut p = p.as_object().cloned().unwrap_or_default();
    p.insert("type".into(), json!(kind));
    Value::Object(p)
}

pub(super) fn specs() -> Vec<CommandSpec> {
    let mut all = vec![
        CommandSpec::new("bparameter", "Block Parameter", run_bparameter)
            .params(
                "{type: \"linear\"|\"polar\"|\"xy\"|\"point\"|\"rotation\"|\"flip\"|\"visibility\"|\"lookup\", \
                 base and end: points (linear, polar, xy; flip: its reflection line; rotation: its center, and radius with angle? and baseAngle? in place of end), \
                 at: point (point, visibility, lookup), label?, angleLabel? (polar), xLabel?, yLabel? (xy), description?, states?: [not flipped, flipped] (flip), \
                 values?: {list: [n]} | {increment?, min?, max?} (linear, polar, rotation: degrees), angles? (polar), xValues?, yValues? (xy), \
                 labelAt?: point, grips?: number, name? (in the Block Editor), chain?: bool, showProperties?: bool} → {node, label}",
            )
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::ParameterM::default()))),
        CommandSpec::new("baction", "Block Action", run_baction)
            .alias(&["bactiontool"])
            .params(
                "{type: \"move\"|\"stretch\"|\"scale\"|\"rotate\"|\"flip\"|\"array\"|\"lookup\", parameter: its node, label or name, \
                 handles? (default the selection), parameters?: [node or label] (parameters it acts on too), \
                 point?: \"base\"|\"end\"|\"baseXEndY\"|\"endXBaseY\"|\"at\" (move, stretch; default the end), \
                 frame: [corner, corner] or a polygon's points (stretch), multiplier?, angleOffset? (move, stretch), \
                 columnOffset, rowOffset? (array: the distances between copies), at?: point, name?} → {node, name}",
            )
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::ActionM::default()))),
        CommandSpec::new("bgripset", "Parameter Grips", run_bgripset)
            .menu(&["Tools", "Dynamic Block", "Parameter Grips"])
            .params("{parameter: node, label or name, grips: number} → {node, grips}")
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::GripSetM::default()))),
        CommandSpec::new("bcycleorder", "Insertion Cycling Order", run_bcycleorder)
            .params("{order?: [grip nodes] (the grips Ctrl goes through while the block is inserted; the others don't cycle)} → {grips}")
            .enabled(editing),
        CommandSpec::new("bvstate", "Visibility States", run_bvstate)
            .menu(&["Tools", "Dynamic Block", "Visibility States..."])
            .alias(&["-bvstate"])
            .params(
                "{action?: \"list\"|\"new\"|\"set\"|\"rename\"|\"delete\"|\"order\", name? (the state), \
                 shows?: \"like\"|\"hide\"|\"show\" (new: what the current state shows (default), nothing, or everything), to? (rename), \
                 order?: [every state's name]} → {current, states}",
            )
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::StateM::default()))),
        CommandSpec::new("bvhide", "Make Invisible", |s, p| run_visible(s, p, false))
            .menu(&["Tools", "Dynamic Block", "Make Invisible"])
            .params("{handles? (default the selection), states?: \"current\"|\"all\"|[names] (default current)} → {objects}")
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::VisibleM::new(false)))),
        CommandSpec::new("bvshow", "Make Visible", |s, p| run_visible(s, p, true))
            .menu(&["Tools", "Dynamic Block", "Make Visible"])
            .params("{handles? (default the selection), states?: \"current\"|\"all\"|[names] (default current)} → {objects}")
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::VisibleM::new(true)))),
        CommandSpec::new("blookuptable", "Lookup Table", run_blookuptable)
            .menu(&["Tools", "Dynamic Block", "Lookup Table..."])
            .params(
                "{parameter: a lookup parameter's node, label or name, columns?: [{parameter, property?: \"UpdatedX\"|\"UpdatedY\" (a position), unmatched?}], \
                 rows?: [[a value for each column, then the lookup's value]]} (with no columns or rows, only lists the table) → {parameter, columns, rows}",
            )
            .enabled(editing),
        CommandSpec::new("block.elements", "List Parameters and Actions", |s, _| elements(s))
            .params("{} → {parameters, actions, grips, state, states}")
            .enabled(editing)
            .noundo(),
        CommandSpec::new("block.element.set", "Change Parameter or Action", run_set)
            .params(
                "{node: a parameter or action (its node, label or name), then what changes: for a parameter as BPARAMETER takes it (null values: none), \
                 for an action type's own values as BACTION takes them, handles?, point?, at?, name?} → {node}",
            )
            .enabled(editing),
        CommandSpec::new("block.element.delete", "Delete Parameter or Action", run_delete)
            .params("{nodes: [parameters and actions: node, label or name]} (a parameter's actions go with it) → {deleted}")
            .enabled(editing)
            .interactive(|_| Ok(Box::new(typed::DeleteM))),
    ];
    all.extend(one_type());
    all
}

/// The block's parameters and actions (block coordinates), none when it has none.
pub(super) fn model(s: &Session) -> Result<DynamicBlock> {
    Ok(s.state()?.block_elements().unwrap_or_default())
}

/// From the Block Editor's coordinates to the block's.
pub(super) fn to_block(s: &Session) -> Result<Vec3> {
    Ok(s.state()?.block_edit.as_ref().map(|b| b.base()).unwrap_or_default().to3(0.0))
}

/// The parameter or action a node number, label or name in the Block Editor means.
fn node_of(m: &DynamicBlock, v: &Value, actions: bool) -> Option<i32> {
    if let Some(n) = v.as_i64().and_then(|n| i32::try_from(n).ok()) {
        let known = m.parameters.iter().any(|p| p.node == n) || (actions && m.actions.iter().any(|a| a.node == n));
        return known.then_some(n);
    }
    let t = v.as_str()?.trim();
    let named = |p: &&Parameter| labels(&p.kind).iter().any(|l| l.eq_ignore_ascii_case(t));
    let p = m.parameters.iter().find(named).or_else(|| m.parameters.iter().find(|p| p.element.eq_ignore_ascii_case(t)));
    p.map(|p| p.node).or_else(|| m.actions.iter().find(|a| actions && a.name.eq_ignore_ascii_case(t)).map(|a| a.node))
}

/// The property names a parameter shows.
pub(super) fn labels(k: &ParameterKind) -> Vec<&str> {
    match k {
        ParameterKind::Polar { label, angle_label, .. } => vec![label, angle_label],
        ParameterKind::Xy { x_label, y_label, .. } => vec![x_label, y_label],
        k => k.label().into_iter().collect(),
    }
}

/// The parameter `key` names.
pub(super) fn parameter(m: &DynamicBlock, cmd: &str, p: &Value, key: &str) -> Result<Parameter> {
    let v = p.get(key).ok_or_else(|| bad(cmd, format!("`{key}` is required: a parameter's node or label")))?;
    let node = node_of(m, v, false);
    m.parameters.iter().find(|p| Some(p.node) == node).cloned().ok_or_else(|| bad(cmd, format!("the block has no parameter {v}")))
}

/// Reads a parameter's or an action's values: those not given stay as they were.
struct Given<'a> {
    cmd: &'a str,
    p: &'a Value,
    /// Added to every point.
    base: Vec3,
}

impl Given<'_> {
    fn has(&self, key: &str) -> Option<&Value> {
        self.p.get(key).filter(|v| !v.is_null())
    }
    fn point(&self, key: &str, was: Option<Vec3>) -> Result<Vec3> {
        match self.has(key) {
            Some(v) => point_value(v).map(|q| q.to3(0.0) + self.base).ok_or_else(|| bad(self.cmd, format!("`{key}` must be a point [x, y]"))),
            None => was.ok_or_else(|| bad(self.cmd, format!("`{key}` ([x, y]) is required"))),
        }
    }
    fn point_opt(&self, key: &str) -> Result<Option<Vec3>> {
        self.has(key).map(|_| self.point(key, None)).transpose()
    }
    fn number(&self, key: &str, was: f64) -> Result<f64> {
        match self.has(key) {
            Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(self.cmd, format!("`{key}` must be a number"))),
            None => Ok(was),
        }
    }
    fn text(&self, key: &str, was: &str) -> Result<String> {
        match self.has(key) {
            Some(v) => v.as_str().map(str::to_string).ok_or_else(|| bad(self.cmd, format!("`{key}` must be text"))),
            None => Ok(was.to_string()),
        }
    }
    fn text_opt(&self, key: &str) -> Result<Option<String>> {
        self.has(key).map(|_| self.text(key, "")).transpose()
    }
    fn flag(&self, key: &str) -> Result<Option<bool>> {
        self.has(key).map(|v| v.as_bool().ok_or_else(|| bad(self.cmd, format!("`{key}` must be true or false")))).transpose()
    }
    fn count(&self, key: &str) -> Result<Option<usize>> {
        let n = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok());
        self.has(key).map(|v| n(v).ok_or_else(|| bad(self.cmd, format!("`{key}` must be a whole number from 0 up")))).transpose()
    }
    /// The values a distance (or, in degrees, an angle) can take: null for any.
    fn values(&self, key: &str, angles: bool, was: &ValueSet) -> Result<ValueSet> {
        let v = match self.p.get(key) {
            None => return Ok(was.clone()),
            Some(Value::Null) => return Ok(ValueSet::default()),
            Some(v) if v.is_object() => v,
            Some(_) => return Err(bad(self.cmd, format!("`{key}` must be {{list: [n]}} or {{increment, min, max}}"))),
        };
        let unit = |n: f64| if angles { n.to_radians() } else { n };
        let number = |v: &Value| v.as_f64().filter(|n| n.is_finite()).map(unit).ok_or_else(|| bad(self.cmd, format!("`{key}`: {v} is not a number")));
        if let Some(list) = v.get("list").filter(|l| !l.is_null()) {
            let list = list.as_array().ok_or_else(|| bad(self.cmd, format!("`{key}`: `list` must be numbers")))?;
            return Ok(ValueSet { flags: 8, list: list.iter().map(number).collect::<Result<_>>()?, ..Default::default() });
        }
        let mut set = ValueSet::default();
        for (name, bit) in [("min", 1), ("max", 2), ("increment", 4)] {
            let Some(n) = v.get(name).filter(|n| !n.is_null()) else { continue };
            set.flags |= bit;
            let slot = match bit {
                1 => &mut set.minimum,
                2 => &mut set.maximum,
                _ => &mut set.increment,
            };
            *slot = number(n)?;
        }
        Ok(set)
    }

    /// A parameter of kind `kind`, from what is given and `was`.
    fn kind(&self, kind: &str, was: Option<&ParameterKind>) -> Result<ParameterKind> {
        use ParameterKind as P;
        let none = ValueSet::default();
        Ok(match (kind, was) {
            ("linear", _) => {
                let (b, e, l, t, v, mid) = match was {
                    Some(P::Linear { base, end, label, description, values, from_midpoint }) => {
                        (Some(*base), Some(*end), label.as_str(), description.as_str(), values, *from_midpoint)
                    }
                    _ => (None, None, "", "", &none, false),
                };
                P::Linear {
                    base: self.point("base", b)?,
                    end: self.point("end", e)?,
                    label: self.text("label", l)?,
                    description: self.text("description", t)?,
                    values: self.values("values", false, v)?,
                    from_midpoint: self.flag("fromMidpoint")?.unwrap_or(mid),
                }
            }
            ("polar", _) => {
                let (b, e, l, t, v, al, av) = match was {
                    Some(P::Polar { base, end, label, description, values, angle_label, angles }) => {
                        (Some(*base), Some(*end), label.as_str(), description.as_str(), values, angle_label.as_str(), angles)
                    }
                    _ => (None, None, "", "", &none, "", &none),
                };
                P::Polar {
                    base: self.point("base", b)?,
                    end: self.point("end", e)?,
                    label: self.text("label", l)?,
                    description: self.text("description", t)?,
                    values: self.values("values", false, v)?,
                    angle_label: self.text("angleLabel", al)?,
                    angles: self.values("angles", true, av)?,
                }
            }
            ("xy", _) => {
                let (b, e, xl, yl, xv, yv) = match was {
                    Some(P::Xy { base, end, x_label, y_label, x_values, y_values }) => {
                        (Some(*base), Some(*end), x_label.as_str(), y_label.as_str(), x_values, y_values)
                    }
                    _ => (None, None, "", "", &none, &none),
                };
                P::Xy {
                    base: self.point("base", b)?,
                    end: self.point("end", e)?,
                    x_label: self.text("xLabel", xl)?,
                    y_label: self.text("yLabel", yl)?,
                    x_values: self.values("xValues", false, xv)?,
                    y_values: self.values("yValues", false, yv)?,
                }
            }
            ("rotation", _) => self.rotation(was)?,
            ("flip", _) => {
                let (b, e, l, t, st) = match was {
                    Some(P::Flip { base, end, label, description, states }) => {
                        (Some(*base), Some(*end), label.as_str(), description.as_str(), states.clone())
                    }
                    _ => (None, None, "", "", [String::new(), String::new()]),
                };
                let states = match self.has("states").map(|v| (v.get(0).and_then(Value::as_str), v.get(1).and_then(Value::as_str))) {
                    Some((Some(no), Some(yes))) => [no.to_string(), yes.to_string()],
                    Some(_) => return Err(bad(self.cmd, "`states` must be [not flipped, flipped]: two names")),
                    None => st,
                };
                let (base, end) = (self.point("base", b)?, self.point("end", e)?);
                P::Flip { base, end, label: self.text("label", l)?, description: self.text("description", t)?, states }
            }
            ("point" | "visibility" | "lookup", _) => {
                let (a, l, t) = match was {
                    Some(
                        P::Point { at, label, description } | P::Lookup { at, label, description } | P::Visibility { at, label, description, .. },
                    ) => (Some(*at), label.as_str(), description.as_str()),
                    _ => (None, "", ""),
                };
                let (at, label, description) = (self.point("at", a)?, self.text("label", l)?, self.text("description", t)?);
                match (kind, was) {
                    ("point", _) => P::Point { at, label, description },
                    ("lookup", _) => P::Lookup { at, label, description },
                    (_, Some(P::Visibility { controlled, states, .. })) => {
                        P::Visibility { at, label, description, controlled: controlled.clone(), states: states.clone() }
                    }
                    _ => P::Visibility { at, label, description, controlled: Vec::new(), states: Vec::new() },
                }
            }
            (k, _) => {
                let known = "linear, polar, xy, point, rotation, flip, visibility or lookup";
                return Err(bad(self.cmd, format!("`type`: \"{k}\" is not one Forja makes ({known})")));
            }
        })
    }

    /// A rotation: its center, and the point its angle is at, given or a radius away at an angle
    /// from the base angle's direction.
    fn rotation(&self, was: Option<&ParameterKind>) -> Result<ParameterKind> {
        let none = ValueSet::default();
        let (b, e, z, l, t, v) = match was {
            Some(ParameterKind::Rotation { base, end, zero, label, description, values }) => {
                (Some(*base), Some(*end), Some(*zero), label.as_str(), description.as_str(), values)
            }
            _ => (None, None, None, "", "", &none),
        };
        let base = self.point("base", b)?;
        let arm = |p: Option<Vec3>| p.zip(b).map(|(p, b)| (p - b).xy());
        let radius = match (self.has("radius"), self.point_opt("end")?) {
            (Some(_), _) => self.number("radius", 0.0)?,
            (None, Some(e)) => (e - base).len(),
            (None, None) => arm(e).map(Vec2::len).ok_or_else(|| bad(self.cmd, "`radius` (or `end`) is required"))?,
        };
        if radius <= 0.0 {
            return Err(bad(self.cmd, "the radius must be more than 0"));
        }
        let from = arm(z).map_or(0.0, |v| v.angle().to_degrees());
        let from = self.number("baseAngle", from)?.to_radians();
        let end = match self.point_opt("end")? {
            Some(e) => e,
            None => {
                let turned = arm(e).zip(arm(z)).map_or(0.0, |(e, z)| (e.angle() - z.angle()).to_degrees());
                base + Vec2::from_angle(from + self.number("angle", turned)?.to_radians()).to3(0.0) * radius
            }
        };
        let zero = base + Vec2::from_angle(from).to3(0.0) * radius;
        Ok(ParameterKind::Rotation {
            base,
            end,
            zero,
            label: self.text("label", l)?,
            description: self.text("description", t)?,
            values: self.values("values", true, v)?,
        })
    }

    /// An action of kind `kind`, from what is given and `was`.
    fn action(&self, kind: &str, was: Option<&ActionKind>) -> Result<ActionKind> {
        let (m, o) = match was {
            Some(ActionKind::Move { multiplier, angle_offset } | ActionKind::Stretch { multiplier, angle_offset, .. }) => {
                (*multiplier, angle_offset.to_degrees())
            }
            _ => (1.0, 0.0),
        };
        let multiplier = self.number("multiplier", m)?;
        let angle_offset = self.number("angleOffset", o)?.to_radians();
        Ok(match kind {
            "move" => ActionKind::Move { multiplier, angle_offset },
            "stretch" => {
                let frame = match (self.has("frame"), was) {
                    (None, Some(ActionKind::Stretch { frame, .. })) => frame.clone(),
                    _ => points_param(self.p, "frame")
                        .map(|f| f.into_iter().map(|p| p + self.base.xy()).collect())
                        .ok_or_else(|| bad(self.cmd, "`frame` must be two corners or a polygon's points"))?,
                };
                ActionKind::Stretch { frame, vertices: Vec::new(), multiplier, angle_offset }
            }
            "scale" => ActionKind::Scale { own_base: false },
            "rotate" => ActionKind::Rotate { own_base: false },
            "flip" => ActionKind::Flip,
            "array" => {
                let (r, c) = match was {
                    Some(ActionKind::Array { row_offset, column_offset }) => (*row_offset, *column_offset),
                    _ => (0.0, 0.0),
                };
                ActionKind::Array { row_offset: self.number("rowOffset", r)?, column_offset: self.number("columnOffset", c)? }
            }
            "lookup" => ActionKind::Lookup { columns: Vec::new(), rows: Vec::new() },
            k => return Err(bad(self.cmd, format!("`type`: \"{k}\" is not move, stretch, scale, rotate, flip, array or lookup"))),
        })
    }

    fn part(&self) -> Result<Option<GripPart>> {
        let part = |v: &Value| v.as_str().and_then(GripPart::from_name);
        self.has("point").map(|v| part(v).ok_or_else(|| bad(self.cmd, "`point` must be base, end, baseXEndY, endXBaseY or at"))).transpose()
    }

    /// The objects given, and the parameters with them.
    fn selection(&self, s: &Session, m: &DynamicBlock) -> Result<Vec<Handle>> {
        let mut out = targets(s, self.p)?;
        for v in self.has("parameters").and_then(Value::as_array).into_iter().flatten() {
            let node = node_of(m, v, false).ok_or_else(|| bad(self.cmd, format!("the block has no parameter {v}")))?;
            out.extend(m.parameters.iter().filter(|p| p.node == node).map(|p| p.handle));
        }
        Ok(out)
    }
}

/// How a parameter's kind is called in commands.
pub(super) fn kind_name(k: &ParameterKind) -> &'static str {
    match k {
        ParameterKind::Linear { .. } => "linear",
        ParameterKind::Polar { .. } => "polar",
        ParameterKind::Xy { .. } => "xy",
        ParameterKind::Rotation { .. } => "rotation",
        ParameterKind::Flip { .. } => "flip",
        ParameterKind::Point { .. } => "point",
        ParameterKind::Visibility { .. } => "visibility",
        ParameterKind::Lookup { .. } => "lookup",
        _ => "other",
    }
}

fn action_name(k: &ActionKind) -> &'static str {
    match k {
        ActionKind::Move { .. } => "move",
        ActionKind::Stretch { .. } => "stretch",
        ActionKind::Scale { .. } => "scale",
        ActionKind::Rotate { .. } => "rotate",
        ActionKind::Flip => "flip",
        ActionKind::Array { .. } => "array",
        ActionKind::Lookup { .. } => "lookup",
        _ => "other",
    }
}

/// How many grips a new parameter gets when it isn't said.
pub(super) fn usual_grips(k: &str) -> usize {
    if k == "linear" { 2 } else { 1 }
}

pub(super) fn run_bparameter(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "bparameter";
    let g = Given { cmd: CMD, p, base: to_block(s)? };
    let kind = str_param(p, "type").ok_or_else(|| bad(CMD, "`type` is required"))?.trim().to_ascii_lowercase();
    let new = NewParameter { kind: g.kind(&kind, None)?, label_at: g.point_opt("labelAt")?, grips: g.count("grips")?.unwrap_or(usual_grips(&kind)) };
    let change =
        ParameterChange { show_properties: g.flag("showProperties")?, chain: g.flag("chain")?, element: g.text_opt("name")?, ..Default::default() };
    let node = s.state_mut()?.author(|d, name| {
        let node = author::add_parameter(d, name, &new)?;
        if change.show_properties.is_some() || change.chain.is_some() || change.element.is_some() {
            author::change_parameter(d, name, node, &change)?;
        }
        Ok(node)
    })?;
    let label = model(s)?.parameters.iter().find(|p| p.node == node).and_then(|p| labels(&p.kind).first().map(ToString::to_string));
    Ok(json!({ "node": node, "label": label }))
}

pub(super) fn run_baction(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "baction";
    let m = model(s)?;
    let g = Given { cmd: CMD, p, base: to_block(s)? };
    let followed = parameter(&m, CMD, p, "parameter")?;
    let kind = str_param(p, "type").ok_or_else(|| bad(CMD, "`type` is required"))?.trim().to_ascii_lowercase();
    let kind = g.action(&kind, None)?;
    let places = author::places(&followed.kind);
    let usual = [GripPart::End, GripPart::At].into_iter().find(|p| places.iter().any(|q| q.0 == *p)).unwrap_or(GripPart::At);
    let selection = if matches!(kind, ActionKind::Lookup { .. }) { Vec::new() } else { g.selection(s, &m)? };
    let new = NewAction { kind, parameter: followed.node, point: g.part()?.unwrap_or(usual), selection, at: g.point_opt("at")? };
    let element = g.text_opt("name")?;
    let node = s.state_mut()?.author(|d, name| {
        let node = author::add_action(d, name, &new)?;
        if element.is_some() {
            author::change_action(d, name, node, &ActionChange { element, ..Default::default() })?;
        }
        Ok(node)
    })?;
    let name = model(s)?.actions.iter().find(|a| a.node == node).map(|a| a.name.clone());
    Ok(json!({ "node": node, "name": name }))
}

pub(super) fn run_bgripset(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "bgripset";
    let node = parameter(&model(s)?, CMD, p, "parameter")?.node;
    let grips = Given { cmd: CMD, p, base: Vec3::ZERO }.count("grips")?.ok_or_else(|| bad(CMD, "`grips` is required"))?;
    let change = ParameterChange { grips: Some(grips), ..Default::default() };
    s.state_mut()?.author(|d, name| author::change_parameter(d, name, node, &change))?;
    Ok(json!({ "node": node, "grips": grips }))
}

fn run_bcycleorder(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(v) = p.get("order").filter(|v| !v.is_null()) {
        let nodes = v.as_array().and_then(|a| a.iter().map(|n| n.as_i64().and_then(|n| i32::try_from(n).ok())).collect::<Option<Vec<i32>>>());
        let order = nodes.ok_or_else(|| bad("bcycleorder", "`order` must be grip nodes"))?;
        s.state_mut()?.author(|d, name| author::set_cycle(d, name, &order))?;
    }
    Ok(json!({ "grips": s.state()?.block_author_elements().map(|e| e.grips).unwrap_or_default() }))
}

fn states_json(s: &Session) -> Result<Value> {
    let (current, states) = s.state()?.block_states().unzip();
    let names: Vec<String> = states.into_iter().flatten().map(|v| v.name).collect();
    Ok(json!({ "current": current, "states": names }))
}

pub(super) fn run_bvstate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "bvstate";
    let action = str_param(p, "action").unwrap_or("list").trim().to_ascii_lowercase();
    if action == "list" {
        return states_json(s);
    }
    let Some((current, states)) = s.state()?.block_states() else {
        return Err(EngineError::Other("The block has no visibility parameter: add one first (BPARAMETER, Visibility).".into()));
    };
    let g = Given { cmd: CMD, p, base: Vec3::ZERO };
    let given = g.text("name", "")?.trim().to_string();
    let existing = || {
        let found = states.iter().find(|v| v.name.eq_ignore_ascii_case(&given)).map(|v| v.name.clone());
        found.ok_or_else(|| bad(CMD, format!("there is no visibility state \"{given}\"")))
    };
    let mut show = current.clone();
    match action.as_str() {
        "new" => {
            let shows = match g.text("shows", "like")?.trim().to_ascii_lowercase().as_str() {
                "like" => NewState::Like(&current),
                "hide" => NewState::HideAll,
                "show" => NewState::ShowAll,
                o => return Err(bad(CMD, format!("`shows`: \"{o}\" is not like, hide or show"))),
            };
            show = if given.is_empty() { new_state_name(&states.iter().map(|v| v.name.as_str()).collect::<Vec<_>>()) } else { given };
            s.state_mut()?.author(|d, name| author::add_state(d, name, &show, shows))?;
        }
        "set" => show = existing()?,
        "rename" => {
            let (old, to) = (existing()?, g.text("to", "")?.trim().to_string());
            s.state_mut()?.author(|d, name| author::rename_state(d, name, &old, &to))?;
            if old == current {
                show = to;
            }
        }
        "delete" => {
            let old = existing()?;
            s.state_mut()?.author(|d, name| author::remove_state(d, name, &old))?;
            if old == current {
                show = states.iter().find(|v| v.name != old).map(|v| v.name.clone()).unwrap_or_default();
            }
        }
        "order" => {
            let names =
                p.get("order").and_then(Value::as_array).and_then(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>());
            let names = names.ok_or_else(|| bad(CMD, "`order` must be every state's name"))?;
            s.state_mut()?.author(|d, name| author::order_states(d, name, &names))?;
        }
        a => return Err(bad(CMD, format!("`action`: \"{a}\" is not list, new, set, rename, delete or order"))),
    }
    s.state_mut()?.show_block_state(&show);
    states_json(s)
}

/// The first "VisibilityState1", "VisibilityState2"… no state has.
pub(super) fn new_state_name(used: &[&str]) -> String {
    let free = |n: &String| !used.iter().any(|u| u.eq_ignore_ascii_case(n));
    (1..).map(|i| format!("VisibilityState{i}")).find(free).unwrap_or_default()
}

pub(super) fn run_visible(s: &mut Session, p: &Value, show: bool) -> Result<Value> {
    let cmd = if show { "bvshow" } else { "bvhide" };
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(cmd, "select the objects first"));
    }
    let Some((current, _)) = s.state()?.block_states() else {
        return Err(EngineError::Other("The block has no visibility parameter: add one first (BPARAMETER, Visibility).".into()));
    };
    let states: Option<Vec<String>> = match p.get("states") {
        None | Some(Value::Null) => Some(vec![current]),
        Some(Value::String(t)) if t.eq_ignore_ascii_case("current") => Some(vec![current]),
        Some(Value::String(t)) if t.eq_ignore_ascii_case("all") => None,
        Some(Value::Array(a)) => Some(
            a.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<_>>().ok_or_else(|| bad(cmd, "`states` must be the states' names"))?,
        ),
        Some(_) => return Err(bad(cmd, "`states` must be \"current\", \"all\" or the states' names")),
    };
    s.state_mut()?.author(|d, name| author::set_visible(d, name, states.as_deref(), &hs, show))?;
    s.set_selection(Vec::new());
    Ok(json!({ "objects": hs.len() }))
}

fn run_blookuptable(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "blookuptable";
    let m = model(s)?;
    let table = parameter(&m, CMD, p, "parameter")?;
    if !matches!(table.kind, ParameterKind::Lookup { .. }) {
        return Err(bad(CMD, format!("{} is not a lookup parameter", table.element)));
    }
    let (mut columns, mut rows) = lookup(&m, table.node);
    let (new_columns, new_rows) = (p.get("columns").filter(|v| !v.is_null()), p.get("rows").filter(|v| !v.is_null()));
    if new_columns.is_some() || new_rows.is_some() {
        if let Some(v) = new_columns {
            columns = v.as_array().ok_or_else(|| bad(CMD, "`columns` must be a list"))?.iter().map(|c| column(&m, c)).collect::<Result<_>>()?;
        }
        if !columns.iter().any(|c| c.node == table.node) {
            columns.push(LookupColumn { node: table.node, property: "lookupString".into(), lookup: true, unmatched: String::new() });
        }
        if let Some(v) = new_rows {
            let cell = |c: &Value| c.as_str().map(str::to_string).or_else(|| c.as_f64().map(|n| n.to_string()));
            let row = |r: &Value| r.as_array().filter(|r| r.len() == columns.len()).and_then(|r| r.iter().map(cell).collect::<Option<Vec<_>>>());
            let read = v.as_array().and_then(|a| a.iter().map(row).collect::<Option<Vec<_>>>());
            rows = read.ok_or_else(|| bad(CMD, format!("`rows` must be lists of {} values", columns.len())))?;
        }
        s.state_mut()?.author(|d, name| author::set_lookup(d, name, table.node, &columns, &rows))?;
        (columns, rows) = lookup(&model(s)?, table.node);
    }
    let shown = |c: &LookupColumn| {
        let p = m.parameters.iter().find(|p| p.node == c.node);
        let label = p.and_then(|p| labels(&p.kind).first().map(ToString::to_string));
        json!({ "parameter": c.node, "label": label, "property": c.property, "lookup": c.lookup, "unmatched": c.unmatched })
    };
    Ok(json!({ "parameter": table.node, "columns": columns.iter().map(shown).collect::<Vec<_>>(), "rows": rows }))
}

/// The table of lookup parameter `node`: the lookup action with a column for it.
fn lookup(m: &DynamicBlock, node: i32) -> (Vec<LookupColumn>, Vec<Vec<String>>) {
    let of = |a: &forja_doc::dynblock::Action| match &a.kind {
        ActionKind::Lookup { columns, rows } if columns.iter().any(|c| c.node == node) => Some((columns.clone(), rows.clone())),
        _ => None,
    };
    m.actions.iter().find_map(of).unwrap_or_default()
}

fn column(m: &DynamicBlock, c: &Value) -> Result<LookupColumn> {
    const CMD: &str = "blookuptable";
    let p = parameter(m, CMD, c, "parameter")?;
    let g = Given { cmd: CMD, p: c, base: Vec3::ZERO };
    let lookup = matches!(p.kind, ParameterKind::Lookup { .. });
    Ok(LookupColumn { node: p.node, property: g.text("property", "")?, lookup, unmatched: g.text("unmatched", "")? })
}

/// Everything BPARAMETER and BACTION made, in the Block Editor's coordinates, angles in degrees.
fn elements(s: &mut Session) -> Result<Value> {
    let all = s.state()?.block_author_elements().unwrap_or_default();
    serde_json::to_value(all).map_err(|e| bad("block.elements", e.to_string()))
}

fn run_set(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "block.element.set";
    let m = model(s)?;
    let v = p.get("node").ok_or_else(|| bad(CMD, "`node` is required: a parameter's or an action's node, label or name"))?;
    let node = node_of(&m, v, true).ok_or_else(|| bad(CMD, format!("the block has no parameter or action {v}")))?;
    let g = Given { cmd: CMD, p, base: to_block(s)? };
    if let Some(a) = m.actions.iter().find(|a| a.node == node) {
        let own = ["multiplier", "angleOffset", "frame", "rowOffset", "columnOffset"].iter().any(|k| g.has(k).is_some());
        let change = ActionChange {
            kind: own.then(|| g.action(action_name(&a.kind), Some(&a.kind))).transpose()?,
            point: g.part()?,
            selection: if g.has("handles").is_some() || g.has("parameters").is_some() { Some(g.selection(s, &m)?) } else { None },
            at: g.point_opt("at")?,
            element: g.text_opt("name")?,
        };
        s.state_mut()?.author(|d, name| author::change_action(d, name, node, &change))?;
        return Ok(json!({ "node": node }));
    }
    let Some(was) = m.parameters.iter().find(|p| p.node == node) else { return Err(bad(CMD, "no such parameter")) };
    let kind = kind_name(&was.kind);
    let change = ParameterChange {
        // One of a kind Forja doesn't make keeps what it is; its name and options change.
        kind: if kind == "other" { None } else { Some(g.kind(kind, Some(&was.kind))?) },
        show_properties: g.flag("showProperties")?,
        chain: g.flag("chain")?,
        grips: g.count("grips")?,
        element: g.text_opt("name")?,
        label_at: g.point_opt("labelAt")?,
    };
    s.state_mut()?.author(|d, name| author::change_parameter(d, name, node, &change))?;
    Ok(json!({ "node": node }))
}

pub(super) fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "block.element.delete";
    let m = model(s)?;
    let given = p.get("nodes").and_then(Value::as_array).filter(|a| !a.is_empty()).ok_or_else(|| bad(CMD, "`nodes` is required"))?;
    let find = |v: &Value| node_of(&m, v, true).ok_or_else(|| bad(CMD, format!("the block has no parameter or action {v}")));
    let nodes = given.iter().map(find).collect::<Result<Vec<i32>>>()?;
    s.state_mut()?.author(|d, name| {
        for n in &nodes {
            // An action goes with its parameter.
            let left = forja_doc::dynblock::dynamic_block(d, name).unwrap_or_default();
            if left.parameters.iter().any(|p| p.node == *n) || left.actions.iter().any(|a| a.node == *n) {
                author::remove(d, name, *n)?;
            }
        }
        Ok(())
    })?;
    Ok(json!({ "deleted": nodes.len() }))
}
