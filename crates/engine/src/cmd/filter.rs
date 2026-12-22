// SPDX-License-Identifier: MIT OR Apache-2.0
//! FILTER: select objects by conditions on their properties, joined with AND, OR, XOR and NOT, and
//! keep the conditions under a name for the next time.
//!
//! The conditions are JSON, the same for scripts, the dialog and the file that keeps the named
//! ones: `{property, operator?, value}` is a condition, a list is an AND, and `{all: [..]}`,
//! `{any: [..]}`, `{xor: [a, b]}` and `{not: c}` group them.

use forja_doc::{Drawing, Entity, Handle};
use serde_json::{Value, json};

use super::machines::{SelOutcome, SelectPhase};
use super::qselect::{Op, compare, properties, property};
use super::{CommandSpec, always, bad, str_param, targets};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

mod names;

const CRITERIA: &str = "criteria: [conditions, all of them] | {all: [..]} | {any: [..]} | {xor: [a, b]} | {not: c}; a condition is \
                        {property, operator?: = != > < >= <= *, value}";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("filter", "Filter...", run_filter)
            .menu(&["Edit", "Filter..."])
            .alias(&["fi"])
            .params(
                "{criteria?, name? (a named filter; default: the current filter), applyTo?: drawing|selection, handles?} → {selected, \
                 filteredOut, handles}. criteria: [conditions, all of them] | {all: [..]} | {any: [..]} | {xor: [a, b]} | {not: c}; a condition \
                 is {property, operator?: \"=\"|\"!=\"|\">\"|\"<\"|\">=\"|\"<=\"|\"*\" (wildcard), value}",
            )
            .noundo()
            .interactive(|_| Ok(Box::new(FilterM::default()))),
        CommandSpec::new("filter.apply", "Apply Filter", run_filter)
            .params("the same as filter; typed, it asks for the objects to apply the current filter to")
            .noundo()
            .interactive(|_| Ok(Box::new(FilterM { apply: true, ..FilterM::default() }))),
        CommandSpec::new("filter.set", "Set Current Filter", run_set)
            .params("{criteria} | {name} → makes it the current filter, without selecting")
            .enabled(always)
            .noundo(),
        CommandSpec::new("filter.from", "Conditions From Object", run_from)
            .params("{handles? (default the selection; its first object)} → {criteria}: a condition per property of the object")
            .noundo(),
        CommandSpec::new("filter.list", "Named Filters", names::run_list)
            .params("{} → {filters: [{name, criteria}], current}")
            .enabled(always)
            .noundo(),
        CommandSpec::new("filter.save", "Save Filter", names::run_save)
            .params("{name, criteria? (default the current filter)}")
            .enabled(always)
            .noundo(),
        CommandSpec::new("filter.delete", "Delete Filter", names::run_delete).params("{name}").enabled(always).noundo(),
    ]
}

/// Most conditions and groups one filter holds, and how deep the groups nest.
const MAX_NODES: usize = 1000;
const MAX_DEPTH: usize = 32;
/// The longest property name and value.
const MAX_TEXT: usize = 4096;

/// A condition, or conditions joined by a logical operator.
#[derive(Clone, Debug)]
enum Node {
    Test { property: String, op: Op, value: Value },
    All(Vec<Node>),
    Any(Vec<Node>),
    Xor(Box<(Node, Node)>),
    Not(Box<Node>),
}

impl Node {
    fn parse(v: &Value) -> std::result::Result<Node, String> {
        let mut left = MAX_NODES;
        Self::parse_at(v, 0, &mut left)
    }

    fn parse_at(v: &Value, depth: usize, left: &mut usize) -> std::result::Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err(format!("the groups nest more than {MAX_DEPTH} deep"));
        }
        *left = left.checked_sub(1).ok_or_else(|| format!("more than {MAX_NODES} conditions"))?;
        let mut list = |v: &Value| -> std::result::Result<Vec<Node>, String> {
            let items = v.as_array().filter(|a| !a.is_empty()).ok_or("a group needs a list with at least one condition")?;
            items.iter().map(|c| Self::parse_at(c, depth + 1, left)).collect()
        };
        if v.is_array() {
            return Ok(Node::All(list(v)?));
        }
        let o = v.as_object().ok_or(CRITERIA)?;
        if o.contains_key("property") {
            return Self::parse_test(v);
        }
        // Exactly one group key, so a misspelt or doubled one is not half obeyed.
        let mut keys = o.iter();
        let (Some((key, inner)), None) = (keys.next(), keys.next()) else { return Err(CRITERIA.into()) };
        match key.as_str() {
            "all" => Ok(Node::All(list(inner)?)),
            "any" => Ok(Node::Any(list(inner)?)),
            "xor" => {
                let mut two = list(inner)?.into_iter();
                match (two.next(), two.next(), two.next()) {
                    (Some(a), Some(b), None) => Ok(Node::Xor(Box::new((a, b)))),
                    _ => Err("xor joins exactly two conditions".into()),
                }
            }
            "not" => Ok(Node::Not(Box::new(Self::parse_at(inner, depth + 1, left)?))),
            _ => Err(CRITERIA.into()),
        }
    }

    fn parse_test(v: &Value) -> std::result::Result<Node, String> {
        let property = str_param(v, "property").map(str::trim).filter(|p| !p.is_empty() && p.len() <= MAX_TEXT).ok_or("`property` is a name")?;
        let op = match v.get("operator") {
            None | Some(Value::Null) => Op::Eq,
            Some(o) => o.as_str().and_then(Op::parse).ok_or("unknown operator (use =, !=, >, <, >=, <=, *)")?,
        };
        let value = match v.get("value") {
            Some(Value::String(s)) if s.len() > MAX_TEXT => return Err("`value` is too long".into()),
            Some(x @ (Value::String(_) | Value::Number(_) | Value::Bool(_))) => x.clone(),
            _ => return Err("`value` is a text, a number or true/false".into()),
        };
        Ok(Node::Test { property: property.into(), op, value })
    }

    /// Whether `e` meets the conditions. An object without a condition's property doesn't meet it.
    fn matches(&self, d: &Drawing, e: &Entity) -> bool {
        match self {
            Node::Test { property: p, op, value } => property(d, e, p).is_some_and(|v| compare(&v, *op, value)),
            Node::All(l) => l.iter().all(|n| n.matches(d, e)),
            Node::Any(l) => l.iter().any(|n| n.matches(d, e)),
            Node::Xor(two) => two.0.matches(d, e) != two.1.matches(d, e),
            Node::Not(n) => !n.matches(d, e),
        }
    }
}

/// The filter `p` names: its `criteria`, a named filter, or the current one. Checked, and made the
/// current filter.
fn criteria(s: &mut Session, cmd: &str, p: &Value) -> Result<Node> {
    let given = match (p.get("criteria"), str_param(p, "name")) {
        (Some(c), _) => c.clone(),
        (None, Some(name)) => names::find(name).map_err(|m| bad(cmd, m))?,
        (None, None) => s.last_used.filter.clone().ok_or_else(|| bad(cmd, "`criteria` or `name` is required"))?,
    };
    let node = Node::parse(&given).map_err(|m| bad(cmd, m))?;
    s.last_used.filter = Some(given);
    Ok(node)
}

fn run_set(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("criteria").is_none() && str_param(p, "name").is_none() {
        return Err(bad("filter.set", "`criteria` or `name` is required"));
    }
    criteria(s, "filter.set", p)?;
    Ok(json!({ "current": s.last_used.filter }))
}

/// What the filter is applied to: the objects given, the selection, or every object of the current
/// space a selection can take.
fn candidates(s: &Session, p: &Value) -> Result<Vec<Handle>> {
    if ["handles", "handle"].iter().any(|k| p.get(*k).is_some_and(|v| !v.is_null())) {
        return targets(s, p);
    }
    match str_param(p, "applyTo").unwrap_or("drawing") {
        "selection" => Ok(s.selection()),
        "drawing" => {
            let d = s.doc()?;
            let frozen = s.viewport_frozen();
            let all = d.space(&s.space()).map(|st| st.iter().filter(|e| crate::select::selectable(d, e, frozen)).map(|e| e.handle).collect());
            Ok(all.unwrap_or_default())
        }
        _ => Err(bad("filter", "applyTo: drawing or selection")),
    }
}

/// Select the objects of `from` that meet `filter`; returns how many did not.
fn apply(s: &mut Session, filter: &Node, from: &[Handle]) -> Result<usize> {
    let d = s.doc()?;
    let kept: Vec<Handle> = from.iter().copied().filter(|h| d.entity(*h).is_some_and(|e| filter.matches(d, e))).collect();
    let out = from.len() - kept.len();
    s.remember_selection(&kept);
    s.set_selection(kept);
    Ok(out)
}

fn run_filter(s: &mut Session, p: &Value) -> Result<Value> {
    let from = candidates(s, p)?;
    let filter = criteria(s, "filter", p)?;
    let out = apply(s, &filter, &from)?;
    let sel = s.selection();
    Ok(json!({
        "selected": sel.len(),
        "filteredOut": out,
        "handles": sel.iter().map(|h| h.hex()).collect::<Vec<_>>(),
        "message": format!("{} item(s) selected", sel.len()),
    }))
}

fn run_from(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    let d = s.doc()?;
    let e = hs.iter().find_map(|h| d.entity(*h)).ok_or_else(|| bad("filter.from", "select an object to take the conditions from"))?;
    let list: Vec<Value> = properties(d, e)
        .into_iter()
        .filter(|(k, v)| k != "handle" && v.as_str().is_none_or(|t| t.len() <= MAX_TEXT))
        .take(MAX_NODES - 1)
        .map(|(k, v)| json!({ "property": k, "operator": "=", "value": v }))
        .collect();
    Ok(json!({ "criteria": list }))
}

/// FILTER typed: a named filter (or Enter for the current one), then the objects to apply it to.
/// `filter.apply`, which the dialog starts, goes straight to the objects with the current filter.
#[derive(Default)]
struct FilterM {
    apply: bool,
    filter: Option<Node>,
    sel: SelectPhase,
}

impl FilterM {
    fn choose(&mut self, s: &mut Session, p: &Value) -> Result<Step> {
        self.filter = Some(criteria(s, "filter", p)?);
        s.echo("Applying filter to selection.");
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            let hs = self.sel.picked.clone();
            return self.finish(s, &hs);
        }
        Ok(Step::Continue)
    }

    fn finish(&self, s: &mut Session, hs: &[Handle]) -> Result<Step> {
        if let Some(f) = &self.filter {
            match apply(s, f, hs)? {
                0 => {}
                1 => s.echo("1 was filtered out."),
                n => s.echo(format!("{n} were filtered out.")),
            }
        }
        s.echo("Exiting filtered selection.");
        Ok(Step::Done)
    }
}

impl Interactive for FilterM {
    fn name(&self) -> &'static str {
        "FILTER"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if !self.apply {
            return Ok(Step::Continue);
        }
        if s.last_used.filter.is_none() {
            s.echo("There is no current filter.");
            return Ok(Step::Done);
        }
        self.choose(s, &json!({}))
    }
    fn prompt(&self, s: &Session) -> Prompt {
        if self.filter.is_some() {
            return self.sel.prompt();
        }
        let p = Prompt::new("Enter filter name", Accept::TEXT).kw(&["?"]);
        if s.last_used.filter.is_some() { p.default("current") } else { p }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.filter.is_some() {
            return match self.sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => {
                    s.echo("Exiting filtered selection.");
                    Ok(Step::Done)
                }
                SelOutcome::Done(hs) => self.finish(s, &hs),
            };
        }
        match &i {
            Input::Enter if s.last_used.filter.is_some() => self.choose(s, &json!({})),
            Input::Enter => Ok(Step::Done),
            Input::Text(t) | Input::Keyword(t) if t.trim() == "?" => {
                let list = names::all().map_err(|m| bad("filter", m))?;
                if list.is_empty() {
                    s.echo("No named filters.");
                }
                for f in list {
                    s.echo(format!("  {}", f.name));
                }
                Ok(Step::Continue)
            }
            Input::Text(t) | Input::Keyword(t) => match names::find(t) {
                Ok(c) => self.choose(s, &json!({ "criteria": c })),
                Err(m) => {
                    s.echo(m);
                    Ok(Step::Continue)
                }
            },
            _ => Ok(Step::Continue),
        }
    }
}
