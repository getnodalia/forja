//! Changing a dynamic block reference's custom properties.
//!
//! A changed reference shows an anonymous block (`*U12`) made from its current one with the
//! change applied, and says so the way AutoCAD's own references do, so AutoCAD still reads it as
//! a reference to the dynamic block: the anonymous block's BLOCK_RECORD carries
//! `AcDbBlockRepBTag` xdata naming the dynamic block's record, each copied object keeps the
//! `AcDbBlockRepETag` xdata that pairs it with its object in the dynamic block, and the reference's
//! `AcDbBlockRepresentation` data holds its values (created when it had none) and its history
//! says what was done to it (AutoCAD replays the history when the dynamic block is redefined).
//!
//! Every value but an alignment and a base point can change; [`super::eval`] says what the actions
//! that follow do. A parameter that an action Forja can't evaluate follows (a polar stretch)
//! keeps its value.

use std::collections::{BTreeMap, HashMap, HashSet};

use forja_geom::{Mat3, TAU, Vec2, Vec3};

use super::eval::{ROOM, angle, applied, blocked, evaluate, supported, turned};
use super::graph::tag;
use super::reference::{Prop, properties, zero_angle};
use super::{ActionKind, DynamicBlock, ParameterKind, Val, Value, dynamic_block, reference};
use crate::foreign::{ForeignExtra, ForeignObject};
use crate::{Block, Drawing, Entity, EntityKind, Handle, RawTag};

/// Xdata application naming a copied object's object in the dynamic block (its element tag).
const ETAG: &str = "AcDbBlockRepETag";
/// Xdata application marking the copies an array action made.
const ARRAYED: &str = "AcDbBlockArrayActionTag";
/// Xdata application naming an anonymous block's dynamic block.
const BTAG: &str = "AcDbBlockRepBTag";

/// The element tag (`AcDbBlockRepETag` 1071) in `x`, if it has one.
fn etag_in(x: &[RawTag]) -> Option<i64> {
    let at = x.iter().position(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(ETAG))?;
    x.iter().skip(at + 1).take_while(|t| t.code != 1001).find(|t| t.code == 1071).and_then(|t| t.value.trim().parse().ok())
}

/// The object the element tag in `x` was given to.
fn etag_handle(x: &[RawTag]) -> Option<Handle> {
    let at = x.iter().position(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(ETAG))?;
    x.iter().skip(at + 1).take_while(|t| t.code != 1001).find(|t| t.code == 1005).and_then(|t| Handle::parse_hex(&t.value))
}

/// The element tag of object `e`: its own xdata (where the importer keeps it), else any kept in the
/// foreign data.
fn etag(d: &Drawing, e: &Entity) -> Option<i64> {
    etag_in(&e.common.xdata).or_else(|| etag_in(&d.foreign.entities.get(&e.handle)?.xdata))
}

/// Each object of `b` keyed by its element tag, or by its position when it has none.
fn by_tag(d: &Drawing, b: &Block) -> Vec<(i64, Handle)> {
    b.entities.iter().enumerate().map(|(i, e)| (etag(d, e).unwrap_or(i as i64 + 1_000_000), e.handle)).collect()
}

/// The file handle of block `name`'s BLOCK_RECORD, as the kept data refers to it.
pub(super) fn record_handle(d: &Drawing, name: &str) -> Option<Handle> {
    let key = name.to_ascii_uppercase();
    d.foreign.targets.iter().find(|(_, (k, n))| k == "BLOCK_RECORD" && *n == key).map(|(h, _)| *h)
}

/// The object entry `key` of dictionary `dict` refers to.
fn entry(d: &Drawing, dict: Handle, key: &str) -> Option<Handle> {
    dictionary_entry(d.foreign.objects.iter().find(|o| o.handle == dict)?, key)
}

/// The object entry `key` (any case) of dictionary object `o` names.
fn dictionary_entry(o: &ForeignObject, key: &str) -> Option<Handle> {
    let mut tags = o.tags.iter();
    while let Some(t) = tags.next() {
        if t.code == 3 && t.value.eq_ignore_ascii_case(key) {
            return tags.next().filter(|t| t.code == 350 || t.code == 360).and_then(|t| Handle::parse_hex(&t.value));
        }
    }
    None
}

/// Every entry of dictionary `dict`: (key, object).
fn entries(d: &Drawing, dict: Handle) -> Vec<(String, Handle)> {
    d.foreign.objects.iter().find(|o| o.handle == dict).map(dictionary_entries).unwrap_or_default()
}

/// Every entry of dictionary object `o`: (key, object).
fn dictionary_entries(o: &ForeignObject) -> Vec<(String, Handle)> {
    let mut out = Vec::new();
    let mut key: Option<&str> = None;
    for t in &o.tags {
        match t.code {
            3 => key = Some(&t.value),
            350 | 360 => {
                if let (Some(k), Some(h)) = (key.take(), Handle::parse_hex(&t.value)) {
                    out.push((k.to_string(), h));
                }
            }
            _ => {}
        }
    }
    out
}

/// A parameter's current value on the reference: the value it was given, else the block's own.
fn current(m: &DynamicBlock, values: &BTreeMap<i32, Value>, node: i32) -> Option<Val> {
    let p = m.parameters.iter().find(|p| p.node == node)?;
    let given = values.get(&node);
    Some(match (&p.kind, given) {
        (_, Some(Value::Text { value })) => Val::Text(value.clone()),
        (_, Some(Value::Point { at })) => Val::Point(*at),
        (_, Some(Value::Points { base, end })) => Val::Points(*base, *end),
        (_, Some(Value::Flip { base, end, flipped })) => Val::Flip(*base, *end, *flipped),
        (ParameterKind::Visibility { states, .. }, None) => Val::Text(states.first().map(|s| s.name.clone()).unwrap_or_default()),
        (ParameterKind::Point { at, .. }, None) => Val::Point(*at),
        (
            ParameterKind::Linear { base, end, .. }
            | ParameterKind::Polar { base, end, .. }
            | ParameterKind::Xy { base, end, .. }
            | ParameterKind::Rotation { base, end, .. }
            | ParameterKind::Alignment { base, end },
            None,
        ) => Val::Points(*base, *end),
        (ParameterKind::Flip { base, end, .. }, None) => Val::Flip(*base, *end, false),
        // A lookup's value is worked out from its tables; until one is chosen it has none.
        (ParameterKind::Lookup { .. }, None) => Val::Text(String::new()),
        _ => return None,
    })
}

/// Every parameter's value, given `values`.
pub(super) fn all(m: &DynamicBlock, values: &BTreeMap<i32, Value>) -> BTreeMap<i32, Val> {
    m.parameters.iter().filter_map(|p| Some((p.node, current(m, values, p.node)?))).collect()
}

/// `v` as a value set allows it: the nearest listed value, a multiple of the increment from the
/// minimum, within the minimum and maximum.
fn allowed(set: &super::ValueSet, v: f64) -> f64 {
    let mut v = v;
    if set.is_list() && !set.list.is_empty() {
        v = set.list.iter().copied().fold(f64::NAN, |best, x| if best.is_nan() || (x - v).abs() < (best - v).abs() { x } else { best });
    }
    if set.has_increment() && set.increment > 0.0 {
        let from = if set.has_minimum() { set.minimum } else { 0.0 };
        v = from + ((v - from) / set.increment).round() * set.increment;
    }
    if set.has_minimum() {
        v = v.max(set.minimum);
    }
    if set.has_maximum() && set.maximum > 0.0 {
        v = v.min(set.maximum);
    }
    v
}

/// Angle `v` (radians) as a value set allows it, in the turn that starts at its minimum.
fn allowed_angle(set: &super::ValueSet, v: f64) -> f64 {
    let from = if set.has_minimum() { set.minimum } else { 0.0 };
    allowed(set, from + (v - from).rem_euclid(TAU))
}

/// A linear parameter's points for distance `dist`: the end point moves along the parameter, or
/// both points move apart from the midpoint.
fn linear_points(base: Vec3, end: Vec3, dist: f64, from_midpoint: bool) -> (Vec3, Vec3) {
    let dir = end - base;
    let len = dir.len();
    let u = if len > 1e-12 { dir * (1.0 / len) } else { Vec3::new(1.0, 0.0, 0.0) };
    if from_midpoint {
        let mid = (base + end) * 0.5;
        (mid - u * (dist / 2.0), mid + u * (dist / 2.0))
    } else {
        (base, base + u * dist)
    }
}

/// The changes one property change makes, before actions run: parameter values by graph id.
#[derive(Default)]
struct Plan {
    set: BTreeMap<i32, Val>,
    /// The block's base point, from which lookup tables measure positions.
    base: Vec3,
}

impl Plan {
    /// Set the value a lookup table cell gives property `property` of parameter `node`.
    fn cell(&mut self, m: &DynamicBlock, values: &BTreeMap<i32, Value>, node: i32, property: &str, cell: &str) -> Result<(), String> {
        let p = m.parameters.iter().find(|p| p.node == node).ok_or("A lookup table refers to a missing parameter.")?;
        match (&p.kind, property.to_ascii_lowercase().as_str()) {
            (_, "lookupstring") | (ParameterKind::Visibility { .. }, "visibilitystate") => {
                self.set.insert(node, Val::Text(cell.to_string()));
            }
            (ParameterKind::Linear { from_midpoint, .. }, "updateddistance" | "distance") => {
                let dist = cell
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("A lookup table gives \"{cell}\" for a distance."))?;
                let Some(Val::Points(b, e)) = self.set.get(&node).cloned().or_else(|| current(m, values, node)) else { return Ok(()) };
                let (b2, e2) = linear_points(b, e, dist, *from_midpoint);
                self.set.insert(node, Val::Points(b2, e2));
            }
            (ParameterKind::Point { .. }, axis @ ("updatedx" | "updatedy")) => {
                let v = number(cell)?;
                let Some(Val::Point(p)) = self.set.get(&node).cloned().or_else(|| current(m, values, node)) else { return Ok(()) };
                let p = if axis == "updatedx" { Vec3::new(self.base.x + v, p.y, p.z) } else { Vec3::new(p.x, self.base.y + v, p.z) };
                self.set.insert(node, Val::Point(p));
            }
            (_, other) => return Err(format!("A lookup table sets {other}, which Forja can't change yet.")),
        }
        Ok(())
    }

    /// Lookup parameter `node` set to `value`: every lookup table that sets it gives its row's
    /// inputs. A table without that value is left alone; none having it is an error.
    fn lookup(&mut self, m: &DynamicBlock, values: &BTreeMap<i32, Value>, node: i32, value: &str, skip: Option<usize>) -> Result<bool, String> {
        let mut found = false;
        for (i, a) in m.actions.iter().enumerate() {
            let ActionKind::Lookup { columns, rows } = &a.kind else { continue };
            if Some(i) == skip {
                continue;
            }
            let Some(out) = columns.iter().position(|c| c.lookup && c.node == node) else { continue };
            let Some(row) = rows.iter().find(|r| r.get(out).is_some_and(|v| v.trim().eq_ignore_ascii_case(value.trim()))) else { continue };
            found = true;
            for (c, cell) in columns.iter().zip(row) {
                self.cell(m, values, c.node, &c.property, cell)?;
            }
        }
        Ok(found)
    }

    /// After input property `property` of parameter `node` changed: a lookup table with that input
    /// whose inputs (with the new value) match a row gives its lookup value, and the lookup's
    /// other tables then set their inputs for that value (as AutoCAD does).
    fn chain(&mut self, m: &DynamicBlock, values: &BTreeMap<i32, Value>, node: i32, property: &str) -> Result<(), String> {
        let read = |plan: &Plan, n: i32, prop: &str| -> Option<String> {
            let v = plan.set.get(&n).cloned().or_else(|| current(m, values, n))?;
            match (v, prop.to_ascii_lowercase().as_str()) {
                (Val::Text(t), "visibilitystate" | "lookupstring") => Some(t),
                (Val::Points(b, e), "updateddistance" | "distance") => Some(format!("{}", (e - b).len())),
                (Val::Point(p), "updatedx") => Some(format!("{}", p.x - plan.base.x)),
                (Val::Point(p), "updatedy") => Some(format!("{}", p.y - plan.base.y)),
                _ => None,
            }
        };
        for (i, a) in m.actions.iter().enumerate() {
            let ActionKind::Lookup { columns, rows } = &a.kind else { continue };
            if !columns.iter().any(|c| !c.lookup && c.node == node && c.property.eq_ignore_ascii_case(property)) {
                continue;
            }
            let Some(out) = columns.iter().position(|c| c.lookup) else { continue };
            let lookup_node = columns.get(out).map_or(0, |c| c.node);
            let hit = rows.iter().find(|r| {
                columns.iter().enumerate().filter(|(_, c)| !c.lookup).all(|(j, c)| match (r.get(j), read(self, c.node, &c.property)) {
                    (Some(cell), Some(v)) => same(cell, &v),
                    _ => false,
                })
            });
            if let Some(v) = hit.and_then(|r| r.get(out)).cloned() {
                self.set.insert(lookup_node, Val::Text(v.clone()));
                self.lookup(m, values, lookup_node, &v, Some(i))?;
            }
        }
        Ok(())
    }
}

/// Whether table cell `cell` reads as `value` (numbers compare as numbers).
fn same(cell: &str, value: &str) -> bool {
    match (cell.trim().parse::<f64>(), value.trim().parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0),
        _ => cell.trim().eq_ignore_ascii_case(value.trim()),
    }
}

/// A number typed for a property, in drawing units.
fn number(value: &str) -> Result<f64, String> {
    value.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("\"{value}\" is not a number."))
}

/// Set custom property `name` (as the Properties palette names it, any case) of dynamic block
/// reference `insert` to `value` (lengths and positions in drawing units, as Properties shows them).
pub fn set_property(d: &mut Drawing, insert: Handle, name: &str, value: &str) -> Result<(), String> {
    let r = reference(d, insert).ok_or("Not a dynamic block reference.")?;
    let m = dynamic_block(d, &r.definition).ok_or("Not a dynamic block reference.")?;
    let EntityKind::Insert(ins) = &d.entity(insert).ok_or("No such object.")?.kind else { return Err("Not a block reference.".into()) };
    let (sx, sy) = (ins.scale.x.abs().max(1e-12), ins.scale.y.abs().max(1e-12));
    let block_base = d.block(&r.definition).map(|b| b.base).unwrap_or_default();
    let want = name.trim();
    let (p, prop) = m
        .parameters
        .iter()
        .filter(|p| p.show_properties)
        .find_map(|p| properties(p).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(want)).map(|(_, prop)| (p, prop)))
        .ok_or_else(|| format!("The reference has no property \"{name}\"."))?;
    if prop != Prop::Lookup && blocked(&m, p.node) {
        return Err(format!("Forja can't change {name} yet: an action that follows it isn't supported."));
    }
    let mut plan = Plan { base: block_base, ..Default::default() };
    // A length typed for the property, in block units along `scale`.
    let length = |set: &super::ValueSet, scale: f64| -> Result<f64, String> {
        let typed = number(value)? / scale;
        let v = if typed > 0.0 { allowed(set, typed) } else { typed };
        if v > 0.0 { Ok(v) } else { Err(format!("{name} must be more than 0.")) }
    };
    let now = current(&m, &r.values, p.node);
    let points = || match now {
        Some(Val::Points(b, e)) => Ok((b, e)),
        _ => Err(format!("{name} has no points.")),
    };
    match &p.kind {
        ParameterKind::Visibility { states, label, .. } => {
            let s = states.iter().find(|s| s.name.eq_ignore_ascii_case(value.trim())).ok_or_else(|| {
                format!("\"{value}\" is not a state of {label}: {}.", states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))
            })?;
            plan.set.insert(p.node, Val::Text(s.name.clone()));
            plan.chain(&m, &r.values, p.node, "VisibilityState")?;
        }
        ParameterKind::Lookup { label, .. } => {
            plan.set.insert(p.node, Val::Text(value.trim().to_string()));
            if !plan.lookup(&m, &r.values, p.node, value, None)? {
                return Err(format!("\"{value}\" is not a value of {label}."));
            }
        }
        ParameterKind::Linear { values, from_midpoint, .. } => {
            let dist = length(values, sx)?;
            let (b, e) = points()?;
            let (b2, e2) = linear_points(b, e, dist, *from_midpoint);
            plan.set.insert(p.node, Val::Points(b2, e2));
            plan.chain(&m, &r.values, p.node, "UpdatedDistance")?;
        }
        ParameterKind::Polar { values, .. } if prop == Prop::Distance => {
            let dist = length(values, sx)?;
            let (b, e) = points()?;
            plan.set.insert(p.node, Val::Points(b, linear_points(b, e, dist, false).1));
            plan.chain(&m, &r.values, p.node, "UpdatedDistance")?;
        }
        ParameterKind::Polar { angles: values, .. } | ParameterKind::Rotation { values, .. } => {
            let (b, e) = points()?;
            let a = allowed_angle(values, number(value)?.to_radians()) + zero_angle(&p.kind);
            plan.set.insert(p.node, Val::Points(b, b + turned(Vec3::new((e - b).len(), 0.0, 0.0), a)));
        }
        ParameterKind::Xy { x_values, y_values, .. } => {
            let (b, e) = points()?;
            let far = |d: f64, v: f64| if d < 0.0 { -v } else { v };
            let e = if prop == Prop::X {
                Vec3::new(b.x + far(e.x - b.x, length(x_values, sx)?), e.y, e.z)
            } else {
                Vec3::new(e.x, b.y + far(e.y - b.y, length(y_values, sy)?), e.z)
            };
            plan.set.insert(p.node, Val::Points(b, e));
        }
        ParameterKind::Flip { states: [no, yes], label, .. } => {
            let want = value.trim();
            let flipped = match (want.eq_ignore_ascii_case(no), want.eq_ignore_ascii_case(yes)) {
                (true, _) => false,
                (_, true) => true,
                _ => return Err(format!("\"{value}\" is not a state of {label}: {no}, {yes}.")),
            };
            let Some(Val::Flip(b, e, _)) = now else { return Err(format!("{name} has no reflection line.")) };
            plan.set.insert(p.node, Val::Flip(b, e, flipped));
        }
        ParameterKind::Point { .. } => {
            let Some(Val::Point(at)) = now else { return Err(format!("{name} has no position.")) };
            let v = number(value)?;
            let (at, changed) = if prop == Prop::X {
                (Vec3::new(block_base.x + v / sx, at.y, at.z), "UpdatedX")
            } else {
                (Vec3::new(at.x, block_base.y + v / sy, at.z), "UpdatedY")
            };
            plan.set.insert(p.node, Val::Point(at));
            plan.chain(&m, &r.values, p.node, changed)?;
        }
        _ => return Err(format!("Forja can't change {name} yet.")),
    }
    apply(d, insert, &r.definition, &r.values, &plan.set, p.node)
}

/// Drag grip `part` of parameter `node` of dynamic block reference `insert` to `to` (drawing
/// coordinates), as AutoCAD's dynamic grips do: a distance's end grip (or base grip) changes the
/// distance by the drag along the parameter, snapped to its value set (both ends move when the
/// distance is measured from its midpoint); a position grip moves the position, a rotation grip
/// turns to the point, and a flip grip changes to the other state wherever it is let go. The
/// actions and lookups follow as for [`set_property`].
pub fn drag_grip(d: &mut Drawing, insert: Handle, node: i32, part: super::GripPart, to: Vec2) -> Result<(), String> {
    use super::GripPart;
    if !to.is_finite() {
        return Err("Invalid point.".into());
    }
    let r = reference(d, insert).ok_or("Not a dynamic block reference.")?;
    let m = dynamic_block(d, &r.definition).ok_or("Not a dynamic block reference.")?;
    let EntityKind::Insert(ins) = &d.entity(insert).ok_or("No such object.")?.kind else { return Err("Not a block reference.".into()) };
    let base = d.block(&r.definition).map(|b| b.base.xy()).unwrap_or_default();
    let q = ins.transform(base).inverse().ok_or("The reference has a zero scale.")?.apply(to);
    let p = m.parameters.iter().find(|p| p.node == node).ok_or("The reference has no such parameter.")?;
    if blocked(&m, node) {
        return Err("Forja can't change that parameter yet: an action that follows it isn't supported.".into());
    }
    let mut plan = Plan { base: d.block(&r.definition).map(|b| b.base).unwrap_or_default(), ..Default::default() };
    match (&p.kind, part) {
        (ParameterKind::Linear { values, from_midpoint, label, .. }, GripPart::Base | GripPart::End) => {
            let Some(Val::Points(b, e)) = current(&m, &r.values, node) else { return Err(format!("{label} has no points.")) };
            let len = (e - b).len();
            if len < 1e-12 {
                return Err(format!("{label} has no direction."));
            }
            let u = (e - b) * (1.0 / len);
            let q = Vec3::new(q.x, q.y, b.z);
            let raw = if *from_midpoint {
                2.0 * (q - (b + e) * 0.5).dot(u).abs()
            } else if part == GripPart::End {
                (q - b).dot(u)
            } else {
                (e - q).dot(u)
            };
            let dist = allowed(values, raw);
            if !(raw > 0.0 && dist > 0.0 && dist.is_finite()) {
                return Err(format!("{label} must be more than 0."));
            }
            let (b2, e2) = match (from_midpoint, part) {
                (true, _) => linear_points(b, e, dist, true),
                (false, GripPart::Base) => (e - u * dist, e),
                (false, _) => (b, b + u * dist),
            };
            plan.set.insert(node, Val::Points(b2, e2));
            plan.chain(&m, &r.values, node, "UpdatedDistance")?;
        }
        (ParameterKind::Point { label, .. }, GripPart::At) => {
            let Some(Val::Point(at)) = current(&m, &r.values, node) else { return Err(format!("{label} has no position.")) };
            plan.set.insert(node, Val::Point(Vec3::new(q.x, q.y, at.z)));
            plan.chain(&m, &r.values, node, "UpdatedX")?;
        }
        (ParameterKind::Flip { .. }, GripPart::At) => {
            let Some(Val::Flip(b, e, was)) = current(&m, &r.values, node) else { return Err("The flip has no reflection line.".into()) };
            plan.set.insert(node, Val::Flip(b, e, !was));
        }
        (
            ParameterKind::Rotation { .. } | ParameterKind::Polar { .. } | ParameterKind::Xy { .. },
            GripPart::Base | GripPart::End | GripPart::BaseXEndY | GripPart::EndXBaseY,
        ) => {
            let Some(Val::Points(b, e)) = current(&m, &r.values, node) else { return Err("The parameter has no points.".into()) };
            let (b2, e2) = dragged(&p.kind, part, (b, e), Vec3::new(q.x, q.y, b.z))?;
            plan.set.insert(node, Val::Points(b2, e2));
            if matches!(p.kind, ParameterKind::Polar { .. }) {
                plan.chain(&m, &r.values, node, "UpdatedDistance")?;
            }
        }
        _ => return Err("That grip can't be dragged.".into()),
    }
    apply(d, insert, &r.definition, &r.values, &plan.set, node)
}

/// The points of an angle, a distance and angle, or a horizontal and vertical distance after its
/// grip `part` is dragged to `q`, within its value sets.
fn dragged(kind: &ParameterKind, part: super::GripPart, (b, e): (Vec3, Vec3), q: Vec3) -> Result<(Vec3, Vec3), String> {
    use super::GripPart::{Base, BaseXEndY, End, EndXBaseY};
    let on_point = || "The grip can't be dropped on the parameter's other point.".to_string();
    match kind {
        ParameterKind::Rotation { values, .. } if part == End => {
            if (q - b).len() < 1e-12 {
                return Err(on_point());
            }
            let zero = zero_angle(kind);
            let a = allowed_angle(values, angle(q - b) - zero) + zero;
            Ok((b, b + turned(Vec3::new((e - b).len(), 0.0, 0.0), a)))
        }
        ParameterKind::Polar { values, angles, .. } if matches!(part, Base | End) => {
            // From the point that stays to the one that moves.
            let (from, way) = if part == End { (b, q - b) } else { (e, e - q) };
            let dist = allowed(values, way.len());
            if way.len() < 1e-12 || dist <= 0.0 {
                return Err(on_point());
            }
            let v = turned(Vec3::new(dist, 0.0, 0.0), allowed_angle(angles, angle(way)));
            Ok(if part == End { (from, from + v) } else { (from - v, from) })
        }
        ParameterKind::Xy { x_values, y_values, .. } => {
            // Each coordinate moves on its own, away from the point that stays.
            let axis = |set: &super::ValueSet, stays: f64, to: f64| {
                let v = allowed(set, (to - stays).abs());
                if to < stays { stays - v } else { stays + v }
            };
            let (base_x, base_y) = (matches!(part, Base | BaseXEndY), matches!(part, Base | EndXBaseY));
            let (mut b2, mut e2) = (b, e);
            if base_x {
                b2.x = axis(x_values, e.x, q.x)
            } else {
                e2.x = axis(x_values, b.x, q.x)
            }
            if base_y {
                b2.y = axis(y_values, e.y, q.y)
            } else {
                e2.y = axis(y_values, b.y, q.y)
            }
            Ok((b2, e2))
        }
        _ => Err("That grip can't be dragged.".into()),
    }
}

/// An object copied within block `name` has the tag of the one it was copied from: it loses it.
fn drop_copied_tags(d: &mut Drawing, name: &str) {
    let Some(b) = d.block(name).cloned() else { return };
    let mut seen: HashMap<i64, Handle> = HashMap::new();
    let mut copied: Vec<Handle> = Vec::new();
    for e in b.entities.iter() {
        let Some(t) = etag_in(&e.common.xdata) else { continue };
        // The original is the one the tag names, else the first.
        let names = |h: Handle| b.entities.get(h).is_some_and(|e| etag_handle(&e.common.xdata) == Some(h));
        match seen.get(&t).copied() {
            Some(first) if names(e.handle) && !names(first) => {
                copied.push(first);
                seen.insert(t, e.handle);
            }
            Some(_) => copied.push(e.handle),
            None => {
                seen.insert(t, e.handle);
            }
        }
    }
    if copied.is_empty() {
        return;
    }
    let mut b = (*b).clone();
    for h in copied {
        b.entities.modify(h, |e| {
            let x = &mut e.common.xdata;
            if let Some(at) = x.iter().position(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(ETAG)) {
                let end = x.iter().skip(at + 1).position(|t| t.code == 1001).map_or(x.len(), |n| at + 1 + n);
                x.drain(at..end);
            }
        });
    }
    let key = d.blocks.keys().find(|k| k.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string());
    d.blocks.insert(key, std::sync::Arc::new(b));
}

/// Give every object of block `name` that has none its element tag, so a reference's copies can be
/// paired with them (AutoCAD writes them when it first makes a copy): the next number free.
pub(super) fn tag_elements(d: &mut Drawing, name: &str) -> i64 {
    drop_copied_tags(d, name);
    let Some(b) = d.block(name).cloned() else { return 0 };
    let mut used: HashSet<i64> = b.entities.iter().filter_map(|e| etag(d, e)).collect();
    let after = |used: &HashSet<i64>| used.iter().max().map_or(0, |m| m.saturating_add(1));
    if b.entities.iter().all(|e| etag(d, e).is_some()) {
        return after(&used);
    }
    let bare: Vec<Handle> = b.entities.iter().filter(|e| etag(d, e).is_none()).map(|e| e.handle).collect();
    let mut b = (*b).clone();
    let mut next = 0i64;
    for h in bare {
        while !used.insert(next) {
            next += 1;
        }
        b.entities.modify(h, |e| {
            e.common.xdata.extend([tag(1001, ETAG), tag(1070, "1"), tag(1071, next.to_string()), tag(1005, h.hex())]);
        });
    }
    let key = d.blocks.keys().find(|k| k.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string());
    d.blocks.insert(key, std::sync::Arc::new(b));
    after(&used)
}

/// How the text of attribute definition `is` differs from `was` (block coordinates): the
/// reference's attribute of that tag follows it.
fn text_change(was: &crate::Text, is: &crate::Text) -> Option<Mat3> {
    let (from, to) = (was.insert.xy(), is.insert.xy());
    let grown = if was.height > 1e-12 { is.height / was.height } else { 1.0 };
    let turn = is.rotation - was.rotation;
    let m = Mat3::translate(to).then_before(Mat3::rotate(turn)).then_before(Mat3::scale(grown, grown)).then_before(Mat3::translate(-from));
    ((to - from).len() > 1e-12 || turn.abs() > 1e-12 || (grown - 1.0).abs() > 1e-12).then_some(m)
}

/// The text of every attribute definition of `b`, by upper-case tag.
fn attribute_texts(b: &Block) -> HashMap<String, crate::Text> {
    let text = |e: &Entity| match &e.kind {
        EntityKind::AttDef(a) => Some((a.tag.to_ascii_uppercase(), a.text.clone())),
        _ => None,
    };
    b.entities.iter().filter_map(|e| text(e)).collect()
}

/// The visibility the states of `m` in `values` give the objects of the dynamic block.
pub(super) fn shown(m: &DynamicBlock, values: &BTreeMap<i32, Val>) -> HashMap<Handle, bool> {
    let mut out = HashMap::new();
    for p in &m.parameters {
        let (ParameterKind::Visibility { controlled, states, .. }, Some(Val::Text(state))) = (&p.kind, values.get(&p.node)) else { continue };
        let visible: HashSet<Handle> =
            states.iter().find(|s| s.name.eq_ignore_ascii_case(state)).map(|s| s.visible.iter().copied().collect()).unwrap_or_default();
        for h in controlled {
            out.insert(*h, visible.contains(h));
        }
    }
    out
}

/// Give `insert` a new anonymous block with the plan's values applied (what the actions of the
/// changed parameters do to the block's objects and to the parameters they carry, and the
/// visibility states), and record the new values on it.
fn apply(
    d: &mut Drawing,
    insert: Handle,
    definition: &str,
    values: &BTreeMap<i32, Value>,
    set: &BTreeMap<i32, Val>,
    direct: i32,
) -> Result<(), String> {
    let m = dynamic_block(d, definition).ok_or("Not a dynamic block reference.")?;
    let EntityKind::Insert(ins) = &d.entity(insert).ok_or("No such object.")?.kind else { return Err("Not a block reference.".into()) };
    let ins = ins.clone();
    tag_elements(d, definition);
    let def = d.block(definition).cloned().ok_or("The dynamic block is missing.")?;
    let old_block = d.block(&ins.block).cloned().ok_or("The reference's block is missing.")?;
    let (home, recorded) = (all(&m, &BTreeMap::new()), all(&m, values));
    // The result is worked out from the dynamic block itself. Where the reference already shows
    // what an action Forja can't evaluate did, the change is made to what it shows instead.
    let keep = m.actions.iter().any(|a| !supported(&a.kind) && a.connections.iter().any(|(n, _)| recorded.get(n) != home.get(n)));
    let outcome = evaluate(&m, &def, &home, &recorded, set, keep);
    let src = if keep { old_block.clone() } else { def.clone() };
    // The dynamic block's object each object of `src` is a copy of.
    let source: HashMap<Handle, Handle> = if keep {
        let def_by_tag: HashMap<i64, Handle> = by_tag(d, &def).into_iter().collect();
        by_tag(d, &src).into_iter().filter_map(|(t, h)| def_by_tag.get(&t).map(|dh| (h, *dh))).collect()
    } else {
        def.entities.iter().map(|e| (e.handle, e.handle)).collect()
    };
    let shown = shown(&m, &outcome.values);
    // The new anonymous block.
    let name = d.anonymous_block_name("*U");
    // AutoCAD's anonymous copies have no units of their own.
    let mut b =
        Block { name: name.clone(), anonymous: true, xref_path: None, array: None, units: 0, entities: crate::EntityStore::new(), ..(*src).clone() };
    // Each object's copies: one, or as many as the array actions make.
    let mut made: Vec<(Handle, usize, Entity)> = Vec::new();
    let mut copies: HashMap<(Handle, usize), Handle> = HashMap::new();
    let mut room = ROOM;
    for e in src.entities.iter() {
        let from = source.get(&e.handle);
        let ops = from.and_then(|h| outcome.ops.get(h)).map(Vec::as_slice).unwrap_or_default();
        let mut c: Entity = (**e).clone();
        if let Some(v) = from.and_then(|h| shown.get(h)) {
            c.common.visible = *v;
        }
        let all = applied(c, ops, room);
        room = room.saturating_sub(all.len() - 1);
        for (i, c) in all.into_iter().enumerate() {
            copies.insert((e.handle, i), d.new_handle());
            made.push((e.handle, i, c));
        }
    }
    for (was, i, mut c) in made {
        let copy = |h: &Handle| copies.get(&(*h, i)).or_else(|| copies.get(&(*h, 0))).copied();
        let Some(nh) = copy(&was) else { continue };
        c.handle = nh;
        // The copy's own xdata names the copy, not its original (as the kept data below does).
        for t in &mut c.common.xdata {
            if t.code == 1005 && Handle::parse_hex(&t.value) == Some(was) {
                t.value = nh.hex();
            }
        }
        if i > 0 {
            c.common.xdata.extend([tag(1001, ARRAYED), tag(1070, "1")]);
        }
        if let EntityKind::Hatch(h) = &mut c.kind {
            for l in &mut h.loops {
                l.sources = l.sources.iter().map(|s| copy(s).unwrap_or(*s)).collect();
            }
        }
        b.entities.push(c);
    }
    let copies: HashMap<Handle, Handle> = copies.into_iter().filter(|((_, i), _)| *i == 0).map(|((h, _), nh)| (h, nh)).collect();
    // How the definition of each attribute changed: the reference's attribute of that tag moves
    // with it, as AutoCAD moves it.
    let was = attribute_texts(&old_block);
    let attributes: HashMap<String, Mat3> =
        attribute_texts(&b).into_iter().filter_map(|(k, is)| Some((k.clone(), text_change(was.get(&k)?, &is)?))).collect();
    refill_hatches(&mut b);
    let def_record = Some(record_handle(d, definition).unwrap_or_else(|| {
        let h = d.new_handle();
        let f = std::sync::Arc::make_mut(&mut d.foreign);
        f.targets.insert(h, ("BLOCK_RECORD".to_string(), definition.to_ascii_uppercase()));
        h
    }));
    let old = ins.block.clone();
    d.blocks.insert(name.clone(), std::sync::Arc::new(b));
    let f = std::sync::Arc::make_mut(&mut d.foreign);
    for (old_h, new_h) in &copies {
        if let Some(mut x) = f.entities.get(old_h).cloned() {
            for t in &mut x.xdata {
                if t.code == 1005 && Handle::parse_hex(&t.value) == Some(*old_h) {
                    t.value = new_h.hex();
                }
            }
            x.xdict = None;
            // Reactors within the block (an associative hatch's outline) follow to the copies;
            // ones outside it are not ours.
            x.reactors = x.reactors.iter().filter_map(|r| copies.get(r).copied()).collect();
            f.entities.insert(*new_h, x);
        }
    }
    if let Some(rec) = def_record {
        let xdata = vec![tag(1001, BTAG), tag(1070, "1"), tag(1005, rec.hex())];
        f.records.insert(("BLOCK_RECORD".into(), name.to_ascii_uppercase()), ForeignExtra { xdata, ..Default::default() });
    }
    // A change in block coordinates, as the reference places it.
    let to_world = ins.transform(src.base.xy());
    let from_world = to_world.inverse().unwrap_or(Mat3::IDENTITY);
    d.modify_entity(insert, |e| {
        if let EntityKind::Insert(i) = &mut e.kind {
            i.block = name.clone();
            for a in &mut i.attribs {
                if let Some(m) = attributes.get(&a.tag.to_ascii_uppercase()) {
                    let mut k = EntityKind::Text(a.text.clone());
                    k.transform(&to_world.then_before(*m).then_before(from_world));
                    if let EntityKind::Text(t) = k {
                        a.text = t;
                    }
                }
            }
        }
    })
    .map_err(|e| e.to_string())?;
    let was = current(&m, values, direct);
    // The values that changed, and those set (also to what they were).
    let new: BTreeMap<i32, Val> = outcome.values.into_iter().filter(|(n, v)| set.contains_key(n) || recorded.get(n) != Some(v)).collect();
    record_values(d, insert, def_record, &m, &new, (direct, was.as_ref()));
    drop_if_unused(d, &old);
    Ok(())
}

/// Work out what `insert` shows again from dynamic block `definition` as it is now, with the
/// `values` it was given and `state` in place of a visibility state the block no longer has.
pub(super) fn again(
    d: &mut Drawing,
    insert: Handle,
    definition: &str,
    values: &BTreeMap<i32, Value>,
    state: Option<(i32, String)>,
) -> Result<(), String> {
    let shows = |d: &Drawing| match d.entity(insert).map(|e| &e.kind) {
        Some(EntityKind::Insert(i)) => Some(i.block.clone()),
        _ => None,
    };
    let was = shows(d);
    apply(d, insert, definition, values, &state.into_iter().map(|(n, s)| (n, Val::Text(s))).collect(), 0)?;
    // The block it showed is gone (unless another reference shows it): the new one takes its name.
    if let (Some(was), Some(now)) = (was, shows(d))
        && was.starts_with('*')
        && d.block(&was).is_none()
        && let Some(b) = d.blocks.remove(&now)
    {
        let b = Block { name: was.clone(), ..(*b).clone() };
        d.blocks.insert(was.clone(), std::sync::Arc::new(b));
        let key = |n: &str| ("BLOCK_RECORD".to_string(), n.to_ascii_uppercase());
        let f = std::sync::Arc::make_mut(&mut d.foreign);
        if let Some(x) = f.records.remove(&key(&now)) {
            f.records.insert(key(&was), x);
        }
        d.modify_entity(insert, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.block = was;
            }
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The objects `root` and what it owns, directly or through what it owns.
pub(super) fn owned(d: &Drawing, root: Handle) -> HashSet<Handle> {
    let objects = super::ObjectIndex::new(d);
    let mut out = HashSet::new();
    let mut todo = vec![root];
    while let Some(h) = todo.pop() {
        if let Some(o) = objects.0.get(&h).filter(|_| out.insert(h)) {
            todo.extend(o.tags.iter().filter(|t| t.code == 360).filter_map(|t| Handle::parse_hex(&t.value)));
        }
    }
    out
}

/// The dictionary of `insert`'s values as a dynamic block reference (`AcDbBlockRepresentation`).
pub(super) fn representation(d: &Drawing, insert: Handle) -> Option<Handle> {
    let xdict = d.foreign.entities.get(&insert)?.xdict?;
    entry(d, xdict, "AcDbBlockRepresentation")
}

/// `insert` shows anonymous block `shows`, made from block `definition`, which has no parameters
/// any more: it shows the block itself, with nothing kept of the values it had.
pub(super) fn undynamic(d: &mut Drawing, insert: Handle, shows: &str, definition: &str) {
    let Some(rec) = record_handle(d, definition) else { return };
    let made_from = |x: &ForeignExtra| {
        let at = x.xdata.iter().position(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(BTAG))?;
        x.xdata.iter().skip(at + 1).take_while(|t| t.code != 1001).find(|t| t.code == 1005).and_then(|t| Handle::parse_hex(&t.value))
    };
    if d.foreign.records.get(&("BLOCK_RECORD".to_string(), shows.to_ascii_uppercase())).and_then(made_from) != Some(rec) {
        return;
    }
    let Some(name) = d.block(definition).map(|b| b.name.clone()) else { return };
    let changed = d.modify_entity(insert, |e| {
        if let EntityKind::Insert(i) = &mut e.kind {
            i.block = name;
        }
    });
    if changed.is_err() {
        return;
    }
    if let (Some(rep), Some(xdict)) = (representation(d, insert), d.foreign.entities.get(&insert).and_then(|x| x.xdict)) {
        let gone = owned(d, rep);
        let f = std::sync::Arc::make_mut(&mut d.foreign);
        f.objects.retain(|o| !gone.contains(&o.handle));
        if let Some(x) = f.objects.iter_mut().find(|o| o.handle == xdict)
            && let Some(at) = x.tags.iter().position(|t| t.code == 3 && t.value.eq_ignore_ascii_case("AcDbBlockRepresentation"))
        {
            x.tags.drain(at..(at + 2).min(x.tags.len()));
        }
    }
    drop_if_unused(d, shows);
}

/// Associative hatches of block `b` whose loop is one closed polyline of the block take its
/// outline again (it may have been stretched).
fn refill_hatches(b: &mut Block) {
    // Each loop gets its own copy of the outline, so many small loops on one big outline multiply it;
    // past this many vertices in all, the remaining loops keep the outline they have.
    const MAX_REFILLED_VERTICES: usize = 4_000_000;
    let mut budget = MAX_REFILLED_VERTICES;
    let outlines: HashMap<Handle, Vec<forja_geom::PolyVertex>> = b
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::LwPolyline(pl) if pl.closed => Some((e.handle, pl.vertices.clone())),
            _ => None,
        })
        .collect();
    let hatches: Vec<Handle> = b.entities.iter().filter(|e| matches!(&e.kind, EntityKind::Hatch(h) if h.associative)).map(|e| e.handle).collect();
    for h in hatches {
        b.entities.modify(h, |e| {
            if let EntityKind::Hatch(hh) = &mut e.kind {
                for l in &mut hh.loops {
                    if let [s] = l.sources.as_slice()
                        && let Some(vs) = outlines.get(s)
                        && let Some(left) = budget.checked_sub(vs.len())
                    {
                        budget = left;
                        l.vertices.clone_from(vs);
                    }
                }
            }
        });
    }
}

/// The value records AutoCAD keeps for a reference to `m`, with the block's own values: one per
/// parameter and per action that has a value of its own. Each starts with the two numbers AutoCAD
/// writes for its type (read from its own drawings), then the value.
fn own_records(m: &DynamicBlock) -> HashMap<String, Vec<RawTag>> {
    let record = |[a, b]: [i32; 2]| {
        let mut t = vec![tag(100, "AcDbXrecord"), tag(280, "1"), tag(1071, a.to_string()), tag(1071, b.to_string())];
        t.extend([tag(70, "25"), tag(70, "104")]);
        t
    };
    let point = |t: &mut Vec<RawTag>, p: Vec3| t.extend([tag(10, p.x.to_string()), tag(20, p.y.to_string()), tag(30, p.z.to_string())]);
    let normal = Vec3::new(0.0, 0.0, -1.0);
    let mut out = HashMap::new();
    for p in &m.parameters {
        let t = match &p.kind {
            ParameterKind::Linear { base, end, .. } => {
                let mut t = record([18_597_260, 25_303_744]);
                [*base, *end, normal].into_iter().for_each(|p| point(&mut t, p));
                t
            }
            ParameterKind::Xy { base, end, .. } => {
                let mut t = record([2_550_941, 3_467_982]);
                [*base, *end, normal].into_iter().for_each(|p| point(&mut t, p));
                t
            }
            ParameterKind::Rotation { base, end, zero, .. } => {
                let mut t = record([50_242_585, 68_333_042]);
                [*base, *end, normal, *zero].into_iter().for_each(|p| point(&mut t, p));
                t
            }
            ParameterKind::Flip { base, end, .. } => {
                let mut t = record([6_887_019, 9_372_877]);
                [*base, *end, normal].into_iter().for_each(|p| point(&mut t, p));
                t.push(tag(70, "0"));
                t
            }
            ParameterKind::Point { at, .. } => {
                let mut t = record([11_324_608, 15_407_465]);
                point(&mut t, *at);
                t
            }
            ParameterKind::Visibility { at, states, .. } => {
                let mut t = record([135_625_452, 184_556_386]);
                point(&mut t, *at);
                t.push(tag(1, states.first().map(|s| s.name.clone()).unwrap_or_default()));
                t
            }
            ParameterKind::Lookup { at, .. } => {
                let mut t = record([18_605_567, 25_317_787]);
                point(&mut t, *at);
                t.push(tag(1, ""));
                t
            }
            // No drawing says what AutoCAD writes for these; they get a record when they change.
            ParameterKind::Polar { .. } | ParameterKind::Alignment { .. } | ParameterKind::BasePoint { .. } | ParameterKind::Other { .. } => {
                continue;
            }
        };
        out.insert(p.node.to_string(), t);
    }
    for a in &m.actions {
        let t = match &a.kind {
            ActionKind::Stretch { .. } => [record([6_895_636, 9_291_323]), vec![tag(40, "0.0")]].concat(),
            ActionKind::Move { .. } => [record([1_553_528, 2_094_574]), vec![tag(40, "0.0")]].concat(),
            ActionKind::Flip => [record([575_085, 763_560]), vec![tag(70, "0"), tag(70, "0")]].concat(),
            ActionKind::Scale { .. } | ActionKind::Rotate { .. } => {
                let mut t = record(if matches!(a.kind, ActionKind::Rotate { .. }) { [4_195_796, 5_656_503] } else { [2_551_693, 3_435_815] });
                point(&mut t, Vec3::ZERO);
                t
            }
            _ => continue,
        };
        out.insert(a.node.to_string(), t);
    }
    out
}

/// The value records of the references to the dynamic block whose record is `def_record` (from
/// any one of them, by graph id): AutoCAD's layout of each record, class ids included.
///
/// Each record is copied once at most: a key naming a record an earlier key already took is
/// skipped. Records are copied per key (and copied again per key when a new reference's data is
/// made), so a file listing one large record under many keys would otherwise multiply its size by
/// the key count (CWE-400); AutoCAD gives every key its own record.
fn templates(d: &Drawing, def_record: Handle) -> HashMap<String, Vec<RawTag>> {
    let objects: HashMap<Handle, &ForeignObject> = d.foreign.objects.iter().map(|o| (o.handle, o)).collect();
    // Dictionary entries looked up through the index, not by scanning every object per
    // dictionary (which is quadratic in the object count).
    let entry = |dict: Handle, key: &str| objects.get(&dict).and_then(|o| dictionary_entry(o, key));
    let mut out: HashMap<String, Vec<RawTag>> = HashMap::new();
    let mut taken: HashSet<Handle> = HashSet::new();
    for rep in d.foreign.objects.iter().filter(|o| o.kind.eq_ignore_ascii_case("DICTIONARY")) {
        // A representation dictionary whose data names this dynamic block.
        let Some(rd) = dictionary_entry(rep, "AcDbRepData").and_then(|h| objects.get(&h)) else { continue };
        if !rd.tags.iter().any(|t| t.code == 340 && Handle::parse_hex(&t.value) == Some(def_record)) {
            continue;
        }
        let Some(values) = dictionary_entry(rep, "AppDataCache").and_then(|c| entry(c, "ACAD_ENHANCEDBLOCKDATA")) else { continue };
        let Some(values) = objects.get(&values) else { continue };
        for (k, h) in dictionary_entries(values) {
            if out.contains_key(&k) || taken.contains(&h) {
                continue;
            }
            if let Some(x) = objects.get(&h).filter(|x| x.kind.eq_ignore_ascii_case("XRECORD")) {
                taken.insert(h);
                out.insert(k, x.tags.clone());
            }
        }
    }
    out
}

/// A dictionary object `h` owned by `owner` with `entries`.
fn dictionary(h: Handle, owner: Handle, entries: &[(&str, Handle)]) -> ForeignObject {
    let mut tags = vec![tag(5, h.hex()), tag(330, owner.hex()), tag(100, "AcDbDictionary"), tag(280, "1"), tag(281, "1")];
    for (k, v) in entries {
        tags.push(tag(3, *k));
        tags.push(tag(360, v.hex()));
    }
    ForeignObject { handle: h, kind: "DICTIONARY".into(), tags }
}

/// `tags` (a template's groups) as new record `h` owned by `owner`: the template's handle, owner
/// and reactors are not ours (inside reactor brackets, 102, everything goes).
fn own(mut tags: Vec<RawTag>, h: Handle, owner: Handle) -> Vec<RawTag> {
    let mut inside = false;
    tags.retain(|t| {
        if t.code == 102 {
            inside = t.value.starts_with('{');
            return false;
        }
        !(inside || t.code == 5 || t.code == 330)
    });
    let at = tags.iter().position(|t| t.code == 100).unwrap_or(0);
    tags.insert(at, tag(330, owner.hex()));
    tags.insert(0, tag(5, h.hex()));
    tags
}

/// Record values `set` (by parameter graph id) in `insert`'s representation data, and the direct
/// change (of parameter `direct`, from value `old`) in its history, creating them when the reference has none. A
/// new reference's data gets a record for everything other references of the dynamic block have
/// (AutoCAD keeps one for each parameter and most actions), with its own values; with no other
/// reference to copy, it gets the records AutoCAD would write ([`own_records`]).
fn record_values(
    d: &mut Drawing,
    insert: Handle,
    def_record: Option<Handle>,
    m: &DynamicBlock,
    set: &BTreeMap<i32, Val>,
    (direct, old): (i32, Option<&Val>),
) {
    let xdict = d.foreign.entities.get(&insert).and_then(|x| x.xdict);
    let rep = xdict.and_then(|x| entry(d, x, "AcDbBlockRepresentation"));
    let cache = rep.and_then(|r| entry(d, r, "AppDataCache"));
    let data = cache.and_then(|c| entry(d, c, "ACAD_ENHANCEDBLOCKDATA"));
    let mut templates = def_record.map(|r| templates(d, r)).unwrap_or_default();
    if templates.is_empty() {
        templates = own_records(m);
    }
    let param = |node: i32| m.parameters.iter().find(|p| p.node == node).map(|p| &p.kind);
    let at = |node: i32| match param(node) {
        Some(
            ParameterKind::Visibility { at, .. }
            | ParameterKind::Lookup { at, .. }
            | ParameterKind::Point { at, .. }
            | ParameterKind::BasePoint { at },
        ) => *at,
        _ => Vec3::ZERO,
    };
    let mut objects: Vec<ForeignObject> = Vec::new();
    let mut fresh: Vec<(String, Vec<RawTag>)> = Vec::new();
    let (cache, data) = match (cache, data) {
        (Some(c), Some(h)) => (c, h),
        _ => {
            // Create the representation: reference xdict ▸ AcDbBlockRepresentation ▸ AcDbRepData
            // (the dynamic block's record) and AppDataCache ▸ ACAD_ENHANCEDBLOCKDATA.
            let Some(rec) = def_record else { return };
            let xd = xdict.unwrap_or_else(|| d.new_handle());
            let (rep, rd, cache, data) = (d.new_handle(), d.new_handle(), d.new_handle(), d.new_handle());
            objects.push(dictionary(rep, xd, &[("AcDbRepData", rd), ("AppDataCache", cache)]));
            objects.push(ForeignObject {
                handle: rd,
                kind: "ACDB_BLOCKREPRESENTATION_DATA".into(),
                tags: vec![tag(5, rd.hex()), tag(330, rep.hex()), tag(100, "AcDbBlockRepresentationData"), tag(70, "1"), tag(340, rec.hex())],
            });
            objects.push(dictionary(cache, rep, &[("ACAD_ENHANCEDBLOCKDATA", data)]));
            objects.push(dictionary(data, cache, &[]));
            // Every record the other references have, with this reference's values: its
            // parameters' positions and defaults (lookups as Properties shows them); action
            // records as they are.
            let lookups: HashMap<String, String> = super::custom_properties(d, insert)
                .map(|(_, ps)| ps.into_iter().map(|p| (p.name.to_ascii_uppercase(), p.value)).collect())
                .unwrap_or_default();
            let mut keys: Vec<&String> = templates.keys().collect();
            keys.sort();
            for k in keys {
                let (Ok(node), Some(t)) = (k.parse::<i32>(), templates.get(k)) else { continue };
                let mut tags = t.clone();
                match param(node) {
                    Some(ParameterKind::Visibility { .. } | ParameterKind::Point { .. } | ParameterKind::BasePoint { .. }) => {
                        write_value(&mut tags, &Val::Point(at(node)));
                    }
                    Some(ParameterKind::Lookup { label, .. }) => {
                        write_value(&mut tags, &Val::Point(at(node)));
                        if let Some(v) = lookups.get(&label.to_ascii_uppercase()) {
                            write_value(&mut tags, &Val::Text(v.clone()));
                        }
                    }
                    _ => {}
                }
                if let Some(v) = current(m, &BTreeMap::new(), node) {
                    write_value(&mut tags, &v);
                }
                fresh.push((k.clone(), tags));
            }
            let f = std::sync::Arc::make_mut(&mut d.foreign);
            match f.objects.iter_mut().find(|o| Some(o.handle) == xdict) {
                Some(x) => {
                    x.tags.push(tag(3, "AcDbBlockRepresentation"));
                    x.tags.push(tag(360, rep.hex()));
                }
                None => {
                    objects.push(dictionary(xd, insert, &[("AcDbBlockRepresentation", rep)]));
                    f.entities.entry(insert).or_default().xdict = Some(xd);
                }
            }
            (cache, data)
        }
    };
    let existing: HashMap<String, Handle> = match objects.iter().find(|o| o.handle == data) {
        Some(_) => HashMap::new(),
        None => entries(d, data).into_iter().collect(),
    };
    let mut add: Vec<(String, Handle)> = Vec::new();
    for (key, mut tags) in fresh {
        if let Some(v) = key.parse::<i32>().ok().and_then(|n| set.get(&n)) {
            write_value(&mut tags, v);
        }
        let h = d.new_handle();
        objects.push(ForeignObject { handle: h, kind: "XRECORD".into(), tags: own(tags, h, data) });
        add.push((key, h));
    }
    for (node, v) in set {
        let key = node.to_string();
        if add.iter().any(|(k, _)| *k == key) {
            continue;
        }
        match existing.get(&key) {
            Some(h) => {
                let f = std::sync::Arc::make_mut(&mut d.foreign);
                if let Some(x) = f.objects.iter_mut().find(|o| o.handle == *h) {
                    write_value(&mut x.tags, v);
                }
            }
            None => {
                let h = d.new_handle();
                let mut tags = templates.get(&key).cloned().unwrap_or_else(|| {
                    let p = at(*node);
                    vec![tag(100, "AcDbXrecord"), tag(280, "1"), tag(10, p.x.to_string()), tag(20, p.y.to_string()), tag(30, p.z.to_string())]
                });
                write_value(&mut tags, v);
                objects.push(ForeignObject { handle: h, kind: "XRECORD".into(), tags: own(tags, h, data) });
                add.push((key, h));
            }
        }
    }
    // A flip action keeps its parameter's state too.
    for a in m.actions.iter().filter(|a| matches!(a.kind, ActionKind::Flip)) {
        let Some(Val::Flip(_, _, f)) = a.connections.iter().find_map(|(n, _)| set.get(n)) else { continue };
        let key = a.node.to_string();
        let made = add.iter().find(|(k, _)| *k == key).map(|(_, h)| *h);
        let kept = existing.get(&key).copied();
        if let Some(h) = made.or(kept) {
            let f_ = std::sync::Arc::make_mut(&mut d.foreign);
            if let Some(x) = objects.iter_mut().chain(f_.objects.iter_mut()).find(|o| o.handle == h) {
                write_flip(&mut x.tags, *f);
            }
        }
    }
    // The history: AutoCAD replays it over the dynamic block (when the block is redefined), so
    // it must say what was done to this reference.
    let history = entry(d, cache, "ACAD_ENHANCEDBLOCKHISTORY").filter(|h| d.foreign.objects.iter().any(|o| o.handle == *h));
    let mut new_history = None;
    if let (Some(v), Some(p)) = (set.get(&direct), m.parameters.iter().find(|p| p.node == direct)) {
        match history {
            Some(h) => {
                let f = std::sync::Arc::make_mut(&mut d.foreign);
                if let Some(x) = f.objects.iter_mut().find(|o| o.handle == h) {
                    write_history(&mut x.tags, p, old, v);
                }
            }
            None => {
                let h = d.new_handle();
                let mut tags = vec![tag(5, h.hex()), tag(330, cache.hex()), tag(100, "AcDbXrecord"), tag(280, "1"), tag(1070, "3")];
                write_history(&mut tags, p, old, v);
                objects.push(ForeignObject { handle: h, kind: "XRECORD".into(), tags });
                new_history = Some(h);
            }
        }
    }
    let f = std::sync::Arc::make_mut(&mut d.foreign);
    f.objects.extend(objects);
    if let Some(x) = f.objects.iter_mut().find(|o| o.handle == data) {
        for (k, h) in add {
            x.tags.push(tag(3, k));
            x.tags.push(tag(360, h.hex()));
        }
    }
    if let (Some(h), Some(x)) = (new_history, f.objects.iter_mut().find(|o| o.handle == cache)) {
        x.tags.push(tag(3, "ACAD_ENHANCEDBLOCKHISTORY"));
        x.tags.push(tag(360, h.hex()));
    }
}

/// Record the direct change of parameter `p` to `v` in a reference's history (groups `tags`):
/// after its header (`280 1`, `1070 3`), an entry per change: `1071` the id, `300` what, then
/// the value. A visibility state or lookup value goes by the property's name (`1` the text), as
/// does a distance (`40`, in block units: typed in Properties, it replaces its grips' drags); a
/// position as the drag of its grip, `GRIPLOC` with how far it is from where the dynamic block
/// has it (`11/21/31`), when the change moves it (from `old`). An entry for the same id is
/// replaced; a grip back in its place has none.
fn write_history(tags: &mut Vec<RawTag>, p: &super::Parameter, old: Option<&Val>, v: &Val) {
    let grip = |id: i32, moved: Vec3| {
        let home = moved.x.abs() < 1e-9 && moved.y.abs() < 1e-9 && moved.z.abs() < 1e-9;
        let e = vec![
            tag(1071, id.to_string()),
            tag(300, "GRIPLOC"),
            tag(11, moved.x.to_string()),
            tag(21, moved.y.to_string()),
            tag(31, moved.z.to_string()),
        ];
        (id, if home { Vec::new() } else { e })
    };
    // Each grip with where it was, where it is and where the dynamic block has it.
    let grips = |places: &[(Vec3, Vec3, Vec3)]| -> Vec<(i32, Vec<RawTag>)> {
        p.grips
            .iter()
            .zip(places)
            .filter(|(g, (was, is, _))| **g != 0 && (*was - *is).len() > 1e-9)
            .map(|(g, (_, is, home))| grip(*g, *is - *home))
            .collect()
    };
    let was = match old {
        Some(Val::Point(q)) => Some(*q),
        _ => None,
    };
    let changes: Vec<(i32, Vec<RawTag>)> = match (&p.kind, v) {
        (ParameterKind::Visibility { label, .. } | ParameterKind::Lookup { label, .. }, Val::Text(t)) => {
            vec![(p.node, vec![tag(1071, p.node.to_string()), tag(300, label.clone()), tag(1, t.clone())])]
        }
        (ParameterKind::Linear { label, .. }, Val::Points(b, e)) => {
            let mut c: Vec<(i32, Vec<RawTag>)> = p.grips.iter().filter(|g| **g != 0).map(|g| (*g, Vec::new())).collect();
            c.push((p.node, vec![tag(1071, p.node.to_string()), tag(300, label.clone()), tag(40, (*e - *b).len().to_string())]));
            c
        }
        // The points moved as their grips would move them.
        (ParameterKind::Polar { base, end, .. } | ParameterKind::Xy { base, end, .. }, Val::Points(b, e)) => {
            let (wb, we) = match old {
                Some(Val::Points(b, e)) => (*b, *e),
                _ => (*base, *end),
            };
            grips(&[(wb, *b, *base), (we, *e, *end)])
        }
        // AutoCAD writes nothing here for an angle or a flip: their records say it all.
        (ParameterKind::Point { at, .. }, Val::Point(q)) => grips(&[(was.unwrap_or(*at), *q, *at)]),
        _ => return,
    };
    // The header, then the entries (each from its 1071).
    let start = tags.iter().position(|t| t.code == 1071).unwrap_or(tags.len());
    let mut entries: Vec<Vec<RawTag>> = Vec::new();
    for t in tags.drain(start..) {
        if t.code == 1071 || entries.is_empty() {
            entries.push(Vec::new());
        }
        if let Some(e) = entries.last_mut() {
            e.push(t);
        }
    }
    let id = |e: &[RawTag]| e.first().filter(|t| t.code == 1071).and_then(|t| t.value.trim().parse::<i32>().ok());
    entries.retain(|e| !changes.iter().any(|(c, _)| id(e) == Some(*c)));
    entries.extend(changes.into_iter().map(|(_, e)| e).filter(|e| !e.is_empty()));
    tags.extend(entries.into_iter().flatten());
}

/// Write a flip's state into its record: the last group 70 after the record's version groups.
fn write_flip(tags: &mut Vec<RawTag>, flipped: bool) {
    let state = if flipped { "1" } else { "0" };
    let after = tags.iter().rposition(|t| t.code == 10 || t.code == 30).unwrap_or(0);
    let versions = if after == 0 { 2 } else { 0 };
    match tags.iter_mut().skip(after).filter(|t| t.code == 70).skip(versions).last() {
        Some(t) => t.value = state.into(),
        None => tags.push(tag(70, state)),
    }
}

/// Write value `v` into a value record's groups: its text (group 1), or its points in order over
/// the record's points (10/20/30), adding them when it has fewer.
fn write_value(tags: &mut Vec<RawTag>, v: &Val) {
    let points: Vec<Vec3> = match v {
        Val::Text(t) => {
            match tags.iter_mut().find(|x| x.code == 1) {
                Some(x) => x.value.clone_from(t),
                None => tags.push(tag(1, t.clone())),
            }
            return;
        }
        Val::Point(p) => vec![*p],
        Val::Points(b, e) => vec![*b, *e],
        Val::Flip(b, e, f) => {
            write_value(tags, &Val::Points(*b, *e));
            write_flip(tags, *f);
            return;
        }
    };
    for (i, p) in points.iter().enumerate() {
        // The i-th point's groups, else new ones before any text.
        let find = |tags: &[RawTag], code: i32, n: usize| tags.iter().enumerate().filter(|(_, t)| t.code == code).nth(n).map(|(j, _)| j);
        match (find(tags, 10, i), find(tags, 20, i)) {
            (Some(jx), Some(jy)) => {
                if let Some(t) = tags.get_mut(jx) {
                    t.value = p.x.to_string();
                }
                if let Some(t) = tags.get_mut(jy) {
                    t.value = p.y.to_string();
                }
                if let Some(t) = find(tags, 30, i).and_then(|jz| tags.get_mut(jz)) {
                    t.value = p.z.to_string();
                }
            }
            _ => {
                let at = tags.iter().position(|t| t.code == 1).unwrap_or(tags.len());
                tags.splice(at..at, [tag(10, p.x.to_string()), tag(20, p.y.to_string()), tag(30, p.z.to_string())]);
            }
        }
    }
}

/// Remove anonymous block `name` when nothing refers to it any more (the block a changed
/// reference used to show), with the data kept for its record.
fn drop_if_unused(d: &mut Drawing, name: &str) {
    if !name.starts_with('*') {
        return;
    }
    let refers = |e: &Entity| matches!(&e.kind, EntityKind::Insert(i) if i.block.eq_ignore_ascii_case(name));
    let used = d.model.iter().any(|e| refers(e))
        || d.layouts.iter().any(|l| l.entities.iter().any(|e| refers(e)))
        || d.blocks.values().any(|b| b.entities.iter().any(|e| refers(e)));
    if used {
        return;
    }
    if let Some(b) = d.blocks.remove(name) {
        let f = std::sync::Arc::make_mut(&mut d.foreign);
        f.records.remove(&("BLOCK_RECORD".to_string(), name.to_ascii_uppercase()));
        f.records.remove(&("BLOCK".to_string(), name.to_ascii_uppercase()));
        for e in b.entities.iter() {
            f.entities.remove(&e.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(h: u64, tag_value: Option<&str>) -> Entity {
        let mut e = Entity::new(Handle(h), EntityKind::Line(crate::Line { a: Vec3::ZERO, b: Vec3::ZERO }));
        if let Some(v) = tag_value {
            e.common.xdata = vec![tag(1001, ETAG), tag(1071, v)];
        }
        e
    }

    #[test]
    fn element_tags_are_read_from_the_entitys_own_xdata() {
        let d = Drawing::new_imperial();
        let mut def = Block::new("DEF");
        def.entities.push(tagged(1, Some("10")));
        def.entities.push(tagged(2, Some("20")));
        let mut anon = Block::new("*U1");
        // Reordered, and the first object left out.
        anon.entities.push(tagged(5, Some("20")));
        anon.entities.push(tagged(6, None));
        assert_eq!(by_tag(&d, &def), vec![(10, Handle(1)), (20, Handle(2))]);
        assert_eq!(by_tag(&d, &anon), vec![(20, Handle(5)), (1_000_001, Handle(6))]);
    }

    #[test]
    fn a_value_record_listed_under_many_keys_is_copied_once() {
        // One large XRECORD named by many keys of a reference's value dictionary: the templates
        // keep one copy, not one per key.
        let mut d = Drawing::new_imperial();
        let (def_record, rep, rd, cache, values, record) = (Handle(0x10), Handle(0x20), Handle(0x21), Handle(0x22), Handle(0x23), Handle(0x24));
        let keys: Vec<String> = (0..1000).map(|i| i.to_string()).collect();
        let entries: Vec<(&str, Handle)> = keys.iter().map(|k| (k.as_str(), record)).collect();
        let f = std::sync::Arc::make_mut(&mut d.foreign);
        f.objects.push(dictionary(rep, Handle(1), &[("AcDbRepData", rd), ("AppDataCache", cache)]));
        f.objects.push(ForeignObject { handle: rd, kind: "ACDB_BLOCKREPRESENTATION_DATA".into(), tags: vec![tag(340, def_record.hex())] });
        f.objects.push(dictionary(cache, rep, &[("ACAD_ENHANCEDBLOCKDATA", values)]));
        f.objects.push(dictionary(values, cache, &entries));
        f.objects.push(ForeignObject { handle: record, kind: "XRECORD".into(), tags: (0..1000).map(|_| tag(1, "x")).collect() });
        let t = templates(&d, def_record);
        assert_eq!(t.len(), 1, "one record, one template");
        assert_eq!(t.get("0").map(Vec::len), Some(1000));
    }
}
