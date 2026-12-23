//! Dynamic block references: which dynamic block a block reference shows, the values it was given
//! and the custom properties those make.
//!
//! A reference whose values differ from the block's own refers to an anonymous block (`*U12`)
//! holding the result, and its extension dictionary says what it is: `AcDbBlockRepresentation`
//! has `AcDbRepData` (pointing at the dynamic block's BLOCK_RECORD) and an `AppDataCache` whose
//! `ACAD_ENHANCEDBLOCKDATA` dictionary holds one XRECORD per parameter, keyed by its graph id, with
//! the value in block coordinates. A reference to the dynamic block itself has the block's values.

use std::collections::{BTreeMap, HashMap};

use forja_geom::Vec3;
use serde::Serialize;

use super::eval::{angle, blocked};
use super::{ActionKind, DynamicBlock, Parameter, ParameterKind, dynamic_block};
use crate::foreign::ForeignObject;
use crate::{Drawing, EntityKind, Handle};

/// Most values one reference is read with.
const MAX_VALUES: usize = 10_000;

/// A parameter's value on one reference, in block coordinates.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Value {
    /// A visibility state's name or a lookup value.
    Text { value: String },
    /// A point parameter's position.
    Point { at: Vec3 },
    /// A two-point parameter's points.
    Points { base: Vec3, end: Vec3 },
    /// A flip parameter's reflection line, and whether it is flipped.
    Flip { base: Vec3, end: Vec3, flipped: bool },
}

/// What one custom property of a parameter is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prop {
    State,
    Lookup,
    Flip,
    Distance,
    Angle,
    /// A position's or a horizontal and vertical distance's x or y.
    X,
    Y,
}

/// The custom properties of parameter `p`, as the Properties palette names them.
pub(super) fn properties(p: &Parameter) -> Vec<(String, Prop)> {
    match &p.kind {
        ParameterKind::Linear { label, .. } => vec![(label.clone(), Prop::Distance)],
        ParameterKind::Polar { label, angle_label, .. } => vec![(label.clone(), Prop::Distance), (angle_label.clone(), Prop::Angle)],
        ParameterKind::Xy { x_label, y_label, .. } => vec![(x_label.clone(), Prop::X), (y_label.clone(), Prop::Y)],
        ParameterKind::Rotation { label, .. } => vec![(label.clone(), Prop::Angle)],
        ParameterKind::Flip { label, .. } => vec![(label.clone(), Prop::Flip)],
        ParameterKind::Point { label, .. } => vec![(format!("{label} X"), Prop::X), (format!("{label} Y"), Prop::Y)],
        ParameterKind::Visibility { label, .. } => vec![(label.clone(), Prop::State)],
        ParameterKind::Lookup { label, .. } => vec![(label.clone(), Prop::Lookup)],
        ParameterKind::Alignment { .. } | ParameterKind::BasePoint { .. } | ParameterKind::Other { .. } => Vec::new(),
    }
}

/// The direction rotation parameter `kind`'s angle is measured from (block coordinates).
pub(super) fn zero_angle(kind: &ParameterKind) -> f64 {
    match kind {
        ParameterKind::Rotation { base, zero, .. } => angle(*zero - *base),
        _ => 0.0,
    }
}

/// A dynamic block reference.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    /// The dynamic block it shows (its name in the drawing).
    pub definition: String,
    /// The values it was given, by parameter graph id; parameters missing here have the block's
    /// own values.
    pub values: BTreeMap<i32, Value>,
}

/// One custom property of a reference, as the Properties palette shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomProperty {
    pub name: String,
    pub value: String,
    /// The values it may be set to, when it is a choice (visibility states, lookup values, a
    /// distance's list).
    pub choices: Vec<String>,
    /// Forja can change it ([`super::set_property`]): a visibility state, a distance, a
    /// position, or a lookup whose tables set only those.
    pub editable: bool,
}

fn objects(d: &Drawing) -> HashMap<Handle, &ForeignObject> {
    d.foreign.objects.iter().map(|o| (o.handle, o)).collect()
}

/// The object entry `key` of dictionary `dict` refers to.
fn entry(objects: &HashMap<Handle, &ForeignObject>, dict: Handle, key: &str) -> Option<Handle> {
    let o = objects.get(&dict)?;
    let mut tags = o.tags.iter();
    while let Some(t) = tags.next() {
        if t.code == 3 && t.value.eq_ignore_ascii_case(key) {
            return tags.next().filter(|t| t.code == 350 || t.code == 360).and_then(|t| Handle::parse_hex(&t.value));
        }
    }
    None
}

/// Every entry of dictionary `dict`: (key, object).
fn entries(objects: &HashMap<Handle, &ForeignObject>, dict: Handle) -> Vec<(String, Handle)> {
    let Some(o) = objects.get(&dict) else { return Vec::new() };
    let mut out = Vec::new();
    let mut key: Option<&str> = None;
    for t in &o.tags {
        match t.code {
            3 => key = Some(t.value.as_str()),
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

/// A value XRECORD: its text (group 1) when it has one, else its points (10/20/30); a flip's points
/// are followed by whether it is flipped (70).
fn value(o: &ForeignObject, flip: bool) -> Option<Value> {
    if let Some(t) = o.tags.iter().find(|t| t.code == 1) {
        return Some(Value::Text { value: t.value.clone() });
    }
    let num = |code: i32, i: usize| {
        o.tags.iter().filter(|t| t.code == code).nth(i).and_then(|t| t.value.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
    };
    let point = |i: usize| Some(Vec3::new(num(10, i)?, num(20, i)?, num(30, i).unwrap_or(0.0)));
    match (point(0), point(1)) {
        (Some(base), Some(end)) if flip => {
            let state = o.tags.iter().skip_while(|t| t.code != 10).filter(|t| t.code == 70).last();
            Some(Value::Flip { base, end, flipped: state.is_some_and(|t| t.value.trim() != "0") })
        }
        (Some(base), Some(end)) => Some(Value::Points { base, end }),
        (Some(at), None) => Some(Value::Point { at }),
        _ => None,
    }
}

/// The dynamic block reference `insert` is, or `None` when it isn't one.
pub fn reference(d: &Drawing, insert: Handle) -> Option<Reference> {
    let EntityKind::Insert(ins) = &d.entity(insert)?.kind else { return None };
    let objects = objects(d);
    let rep = d.foreign.entities.get(&insert).and_then(|x| x.xdict).and_then(|x| entry(&objects, x, "AcDbBlockRepresentation"));
    let Some(rep) = rep else {
        // No representation: a reference to a dynamic block with its own values.
        return dynamic_block(d, &ins.block)
            .is_some()
            .then(|| Reference { definition: d.block(&ins.block).map_or_else(|| ins.block.clone(), |b| b.name.clone()), values: BTreeMap::new() });
    };
    let data = entry(&objects, rep, "AcDbRepData").and_then(|h| objects.get(&h).copied())?;
    let target = data.tags.iter().find(|t| t.code == 340).and_then(|t| Handle::parse_hex(&t.value))?;
    let (kind, name) = d.foreign.targets.get(&target)?;
    let definition = d.block(name).filter(|_| kind == "BLOCK_RECORD")?.name.clone();
    let m = dynamic_block(d, &definition)?;
    let flips: std::collections::HashSet<i32> =
        m.parameters.iter().filter(|p| matches!(p.kind, ParameterKind::Flip { .. })).map(|p| p.node).collect();
    let mut values = BTreeMap::new();
    let cache = entry(&objects, rep, "AppDataCache").and_then(|c| entry(&objects, c, "ACAD_ENHANCEDBLOCKDATA"));
    for (key, h) in cache.map(|c| entries(&objects, c)).unwrap_or_default().into_iter().take(MAX_VALUES) {
        let Ok(node) = key.trim().parse::<i32>() else { continue };
        if let Some(v) = objects.get(&h).and_then(|o| value(o, flips.contains(&node))) {
            values.insert(node, v);
        }
    }
    Some(Reference { definition, values })
}

/// A number as the drawing shows lengths (LUPREC decimals).
fn number(d: &Drawing, v: f64) -> String {
    let prec = usize::try_from(d.header.i64("LUPREC", 4).clamp(0, 8)).unwrap_or(4);
    format!("{v:.prec$}")
}

/// An angle as Properties shows it: degrees, with AUPREC decimals (two at least).
fn degrees(d: &Drawing, a: f64) -> String {
    let prec = usize::try_from(d.header.i64("AUPREC", 0).clamp(2, 8)).unwrap_or(2);
    let a = a.rem_euclid(std::f64::consts::TAU).to_degrees();
    // Just under a full turn reads as none.
    format!("{:.prec$}", if a > 360.0 - 0.5 * 0.1f64.powi(i32::try_from(prec).unwrap_or(2)) { 0.0 } else { a })
}

/// Whether table cell `cell` reads as `value` (numbers compare as numbers).
fn same(cell: &str, value: &str) -> bool {
    match (cell.trim().parse::<f64>(), value.trim().parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0),
        _ => cell.trim().eq_ignore_ascii_case(value.trim()),
    }
}

/// The current values of a reference's parameters, for evaluating its lookup tables.
struct Current<'a> {
    m: &'a DynamicBlock,
    values: &'a BTreeMap<i32, Value>,
    /// The block's base point, from which positions are measured.
    base: Vec3,
}

impl Current<'_> {
    /// Parameter `node`'s value of property `property`, as table cells write it.
    fn property(&self, node: i32, property: &str) -> Option<String> {
        let p = self.m.parameters.iter().find(|p| p.node == node)?;
        let v = self.values.get(&node);
        match (&p.kind, property.to_ascii_lowercase().as_str()) {
            (ParameterKind::Visibility { states, .. }, "visibilitystate") => match v {
                Some(Value::Text { value }) => Some(value.clone()),
                _ => states.first().map(|s| s.name.clone()),
            },
            (ParameterKind::Linear { base, end, .. }, "updateddistance" | "distance") => {
                let (b, e) = match v {
                    Some(Value::Points { base, end }) => (*base, *end),
                    _ => (*base, *end),
                };
                Some(format!("{}", (e - b).len()))
            }
            (ParameterKind::Point { at, .. }, prop @ ("updatedx" | "updatedy")) => {
                let at = match v {
                    Some(Value::Point { at }) => *at,
                    _ => *at,
                };
                Some(format!("{}", if prop == "updatedx" { at.x - self.base.x } else { at.y - self.base.y }))
            }
            (ParameterKind::Lookup { .. }, "lookupstring") => match v {
                Some(Value::Text { value }) => Some(value.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Lookup parameter `node`'s value: the value every lookup table that sets it gives for the
    /// current inputs, or the tables' "no match" name ("Custom") when they don't agree or a table
    /// has no matching row. Also the values it may be set to.
    fn lookup(&self, node: i32) -> (String, Vec<String>) {
        let mut found: Option<Option<String>> = None;
        let mut unmatched = String::from("Custom");
        let mut choices: Vec<String> = Vec::new();
        for a in &self.m.actions {
            let ActionKind::Lookup { columns, rows } = &a.kind else { continue };
            let Some(out) = columns.iter().position(|c| c.lookup && c.node == node) else { continue };
            if rows.is_empty() {
                continue;
            }
            if let Some(c) = columns.get(out) {
                unmatched = c.unmatched.clone();
            }
            for r in rows {
                if let Some(v) = r.get(out).filter(|v| !choices.contains(v)) {
                    choices.push(v.clone());
                }
            }
            let hit = rows.iter().find(|r| {
                columns.iter().enumerate().filter(|(_, c)| !c.lookup).all(|(i, c)| match (r.get(i), self.property(c.node, &c.property)) {
                    (Some(cell), Some(v)) => same(cell, &v),
                    _ => false,
                })
            });
            let v = hit.and_then(|r| r.get(out).cloned());
            found = Some(match found {
                None => v,
                Some(prev) if prev == v => prev,
                Some(_) => None,
            });
        }
        (found.flatten().unwrap_or(unmatched), choices)
    }
}

/// The custom properties block reference `insert` shows (the Properties palette's Custom
/// section): its dynamic block's name and, in parameter order, each parameter shown in Properties
/// with its value. Lengths and positions are in drawing units (block units × the reference's
/// scale); positions are relative to the block's base point.
pub fn custom_properties(d: &Drawing, insert: Handle) -> Option<(String, Vec<CustomProperty>)> {
    let r = reference(d, insert)?;
    let EntityKind::Insert(ins) = &d.entity(insert)?.kind else { return None };
    let m = dynamic_block(d, &r.definition)?;
    let base = d.block(&r.definition).map(|b| b.base).unwrap_or_default();
    let (sx, sy) = (ins.scale.x.abs(), ins.scale.y.abs());
    let cur = Current { m: &m, values: &r.values, base };
    let mut out = Vec::new();
    for p in m.parameters.iter().filter(|p| p.show_properties) {
        let points = |b: &Vec3, e: &Vec3| match r.values.get(&p.node) {
            Some(Value::Points { base, end }) => (*base, *end),
            _ => (*b, *e),
        };
        for (name, prop) in properties(p) {
            let set = |values: &super::ValueSet, show: &dyn Fn(f64) -> String| {
                if values.is_list() { values.list.iter().map(|x| show(*x)).collect() } else { Vec::new() }
            };
            let (value, choices): (String, Vec<String>) = match (&p.kind, prop) {
                (ParameterKind::Linear { base: b, end: e, values, .. } | ParameterKind::Polar { base: b, end: e, values, .. }, Prop::Distance) => {
                    let (b, e) = points(b, e);
                    (number(d, (e - b).len() * sx), set(values, &|x| number(d, x * sx)))
                }
                (ParameterKind::Polar { base: b, end: e, angles: values, .. } | ParameterKind::Rotation { base: b, end: e, values, .. }, _) => {
                    let (b, e) = points(b, e);
                    (degrees(d, angle(e - b) - zero_angle(&p.kind)), set(values, &|x| degrees(d, x)))
                }
                (ParameterKind::Xy { base: b, end: e, x_values, y_values, .. }, prop) => {
                    let (b, e) = points(b, e);
                    match prop {
                        Prop::X => (number(d, (e.x - b.x).abs() * sx), set(x_values, &|x| number(d, x * sx))),
                        _ => (number(d, (e.y - b.y).abs() * sy), set(y_values, &|x| number(d, x * sy))),
                    }
                }
                (ParameterKind::Flip { states: [no, yes], .. }, _) => {
                    let flipped = matches!(r.values.get(&p.node), Some(Value::Flip { flipped: true, .. }));
                    (if flipped { yes.clone() } else { no.clone() }, vec![no.clone(), yes.clone()])
                }
                (ParameterKind::Point { at, .. }, prop) => {
                    let at = match r.values.get(&p.node) {
                        Some(Value::Point { at }) => *at,
                        _ => *at,
                    };
                    (if prop == Prop::X { number(d, (at.x - base.x) * sx) } else { number(d, (at.y - base.y) * sy) }, Vec::new())
                }
                (ParameterKind::Visibility { states, .. }, _) => {
                    (cur.property(p.node, "VisibilityState").unwrap_or_default(), states.iter().map(|s| s.name.clone()).collect())
                }
                (ParameterKind::Lookup { .. }, _) => cur.lookup(p.node),
                _ => continue,
            };
            let editable = if prop == Prop::Lookup { lookup_sets_what_changes(&m, p.node) } else { !blocked(&m, p.node) };
            out.push(CustomProperty { name, value, choices, editable });
        }
    }
    Some((r.definition, out))
}

/// Whether every lookup table that sets lookup parameter `node` sets only what
/// [`super::set_property`] can apply with it: visibility states, distances and positions.
fn lookup_sets_what_changes(m: &DynamicBlock, node: i32) -> bool {
    let mut any = false;
    for a in &m.actions {
        let ActionKind::Lookup { columns, rows } = &a.kind else { continue };
        if rows.is_empty() || !columns.iter().any(|c| c.lookup && c.node == node) {
            continue;
        }
        any = true;
        if !columns.iter().all(|c| {
            let known = ["lookupstring", "visibilitystate", "updateddistance", "distance", "updatedx", "updatedy"];
            known.iter().any(|k| c.property.eq_ignore_ascii_case(k)) && (c.lookup || !blocked(m, c.node))
        }) {
            return false;
        }
    }
    any
}
