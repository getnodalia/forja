//! ATTREDEF: a block redefined from objects of the drawing, its references keeping the values of
//! the attributes that stay. BATTORDER: the order of a block's attributes, which is the order
//! INSERT asks for their values. ATTIPEDIT: the text of one attribute, picked in the drawing.

use std::sync::Arc;

use forja_doc::{EntityKind, Handle, entity_bounds};
use forja_geom::Vec2;
use serde_json::{Value, json};

use super::attedit::set_value_of;
use super::attribs::{attdefs, blocks_with_attdefs, sync};
use super::battman;
use super::{Keep, make_block};
use crate::cmd::machines::{SelOutcome, SelectPhase};
use crate::cmd::{CommandSpec, bad, curves, point_req, str_param, targets};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("attredef", "Redefine Block with Attributes", run_attredef)
            .menu(&["Modify", "Object", "Attribute", "Redefine Block with Attributes"])
            .params("{name (an existing block), base: [x,y], handles? (default the selection)} → {block, references, added: [tags], removed: [tags]}: the objects are erased; on existing references, attributes that stay keep their values, new ones get their defaults and the rest go")
            .interactive(|_| Ok(Box::new(AttredefM::default()))),
        CommandSpec::new("attipedit", "Edit Attribute In-Place", run_attipedit)
            .menu(&["Modify", "Object", "Attribute", "Edit Attribute In-Place"])
            .params("{handle (a block reference), tag (any case), value} → {tag, value, changed}")
            .interactive(|_| Ok(Box::new(AttipeditM::default()))),
        CommandSpec::new("battorder", "Attribute Order", run_battorder)
            .menu(&["Modify", "Object", "Attribute", "Attribute Order"])
            .params("{name? (a block; default the one open in the Block Editor), order: [every tag, in the new order]} → {block, order, references? (updated; in the Block Editor they follow with ATTSYNC)}")
            .interactive(|_| Ok(Box::new(BattorderM::default()))),
    ]
}

fn other(m: impl Into<String>) -> EngineError {
    EngineError::Other(m.into())
}

// ---------------- ATTREDEF ----------------

/// The block `name` as the drawing names it, if its definition can be replaced.
fn redefinable(s: &Session, name: &str) -> Result<String> {
    let d = s.doc()?;
    match crate::blockedit::refusal(d, name) {
        Some(why) => Err(other(why)),
        None => d.block(name).map(|b| b.name.clone()).ok_or_else(|| other(format!("Block \"{name}\" not found."))),
    }
}

struct Redefined {
    references: usize,
    added: Vec<String>,
    removed: Vec<String>,
}

/// Replace the definition of block `name` by the objects `hs` (erased from the drawing) with its
/// base point at `base`, and bring its references in line.
fn redefine(s: &mut Session, name: &str, base: Vec2, hs: &[Handle]) -> Result<Redefined> {
    let old = s.doc()?.block(name).cloned().ok_or_else(|| other(format!("Block \"{name}\" not found.")))?;
    let tags = |b: &forja_doc::Block| -> Vec<String> { attdefs(b).iter().map(|a| a.tag.clone()).collect() };
    make_block(s, name, base, hs, Keep::Delete, &old.description)?;
    // What the block is besides its objects stays.
    let d = s.doc_mut()?;
    if let Some(b) = d.blocks.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, b)| Arc::make_mut(b)) {
        (b.annotative, b.explodable, b.units) = (old.annotative, old.explodable, old.units);
    }
    let (_, references) = sync(s, name)?;
    let now = s.doc()?.block(name).map(|b| tags(b)).unwrap_or_default();
    let was = tags(&old);
    let missing =
        |a: &[String], b: &[String]| -> Vec<String> { a.iter().filter(|t| !b.iter().any(|o| o.eq_ignore_ascii_case(t))).cloned().collect() };
    Ok(Redefined { references, added: missing(&now, &was), removed: missing(&was, &now) })
}

fn run_attredef(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param(p, "name").ok_or_else(|| bad("attredef", "`name` is required"))?.to_string();
    let name = redefinable(s, &name)?;
    let base = point_req("attredef", p, "base")?;
    let hs = targets(s, p)?;
    let r = redefine(s, &name, base, &hs)?;
    Ok(json!({ "block": name, "references": r.references, "added": r.added, "removed": r.removed }))
}

#[derive(Default)]
struct AttredefM {
    name: Option<String>,
    sel: SelectPhase,
    objects: Option<Vec<Handle>>,
}

impl Interactive for AttredefM {
    fn name(&self) -> &'static str {
        "ATTREDEF"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match (&self.name, &self.objects) {
            (None, _) => Prompt::new("Enter name of the block you wish to redefine", Accept::TEXT).kw(&["?"]).takes_block(),
            (Some(_), None) => self.sel.prompt(),
            _ => Prompt::new("Specify insertion base point of new block", Accept::POINT),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (&self.name, &self.objects) {
            (None, _) => match &i {
                Input::Keyword(k) if k == "?" => list_blocks(s),
                Input::Text(t) if !t.trim().is_empty() => {
                    self.name = Some(redefinable(s, t.trim())?);
                    self.sel = SelectPhase::begin(s);
                    if self.sel.done {
                        self.objects = Some(self.sel.picked.clone());
                    }
                }
                Input::Enter => return Ok(Step::Done),
                _ => {}
            },
            (Some(_), None) => match self.sel.feed(s, &i)? {
                SelOutcome::More => {}
                SelOutcome::Empty => return Ok(Step::Cancel),
                SelOutcome::Done(hs) => self.objects = Some(hs),
            },
            (Some(name), Some(hs)) => match i {
                Input::Point(p) => {
                    match redefine(s, name, p, hs) {
                        Ok(r) => s.echo(format!("Block {name} redefined: {} reference{} updated.", r.references, plural(r.references))),
                        // A definition that can't be made (one that would contain itself) ends the command.
                        Err(e) => s.echo(e.to_string()),
                    }
                    return Ok(Step::Done);
                }
                Input::Enter => return Ok(Step::Cancel),
                _ => {}
            },
        }
        Ok(Step::Continue)
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn list_blocks(s: &mut Session) {
    let names = blocks_with_attdefs(s, "*");
    s.echo(if names.is_empty() { "No blocks with attributes.".to_string() } else { format!("Blocks with attributes: {}", names.join(", ")) });
}

// ---------------- ATTIPEDIT ----------------

/// The editable attribute of block reference `h` whose text is at `p` (within the pick
/// aperture): its place among the reference's attributes.
fn attribute_at(s: &Session, h: Handle, p: Vec2) -> Option<usize> {
    let d = s.doc().ok()?;
    let e = d.entity(h)?;
    let EntityKind::Insert(ins) = &e.kind else { return None };
    let shown = match d.header.i64("ATTMODE", 1) {
        0 => return None,
        m => move |invisible: bool| m == 2 || !invisible,
    };
    let aperture = curves::pick_aperture(s);
    ins.attribs
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.constant && shown(a.invisible))
        .filter_map(|(k, a)| {
            let mut t = (**e).clone();
            t.kind = EntityKind::Text(a.text.clone());
            let b = entity_bounds(d, &t, 0);
            // The distance to the box, 0 inside. A text without finite bounds is never picked.
            let away = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
            let finite = b.min.is_finite() && b.max.is_finite();
            let dist = Vec2::new(away(p.x, b.min.x, b.max.x), away(p.y, b.min.y, b.max.y)).dist(Vec2::ZERO);
            (finite && !b.is_empty() && dist <= aperture).then_some((k, dist))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// The attribute at `p` in the current space: of the block reference picked there, else of the
/// topmost one with an attribute's text around `p` (a pick finds a reference on its lines and
/// letters, not between the letters).
fn pick_attribute(s: &Session, p: Vec2) -> Option<(Handle, usize)> {
    if let Some(hit) = curves::pick_at(s, p).and_then(|h| Some((h, attribute_at(s, h, p)?))) {
        return Some(hit);
    }
    let st = s.state().ok()?;
    let d = s.doc().ok()?;
    let frozen = st.viewport_frozen();
    let refs: Vec<Handle> = d
        .space(&s.space())?
        .iter()
        .filter(|e| matches!(&e.kind, EntityKind::Insert(i) if !i.attribs.is_empty()) && crate::select::selectable(d, e, frozen))
        .map(|e| e.handle)
        .collect();
    refs.into_iter().rev().find_map(|h| Some((h, attribute_at(s, h, p)?)))
}

fn run_attipedit(s: &mut Session, p: &Value) -> Result<Value> {
    let h = targets(s, p)?.first().copied().ok_or_else(|| bad("attipedit", "`handle` (a block reference) is required"))?;
    let tag = str_param(p, "tag").ok_or_else(|| bad("attipedit", "`tag` is required"))?;
    let value = str_param(p, "value").ok_or_else(|| bad("attipedit", "`value` is required"))?.to_string();
    if curves::is_locked(s, h) {
        return Err(other("The object is on a locked layer."));
    }
    let found = match s.doc()?.entity(h).map(|e| &e.kind) {
        Some(EntityKind::Insert(i)) => i.attribs.iter().enumerate().find(|(_, a)| !a.constant && a.tag.eq_ignore_ascii_case(tag.trim())),
        _ => return Err(bad("attipedit", "`handle` is not a block reference")),
    };
    let (k, tag) = found
        .map(|(k, a)| (k, a.tag.clone()))
        .ok_or_else(|| other(format!("The block reference has no editable attribute tagged \"{}\".", tag.trim())))?;
    let changed = set_value_of(s, (h, k), value.clone())?;
    Ok(json!({ "tag": tag, "value": value, "changed": changed }))
}

#[derive(Default)]
struct AttipeditM {
    /// The attribute being edited: its reference, its place there, its tag and value.
    picked: Option<(Handle, usize, String, String)>,
}

impl Interactive for AttipeditM {
    fn name(&self) -> &'static str {
        "ATTIPEDIT"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match &self.picked {
            None => Prompt::new("Select an attribute to edit", Accept::POINT),
            Some((_, _, tag, value)) => Prompt::new(format!("Enter new value for {tag}"), Accept::TEXT).default(value.clone()),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (&self.picked, i) {
            (None, Input::Point(p)) => {
                let (h, k) = pick_attribute(s, p).ok_or_else(|| other("That is not an attribute of a block reference."))?;
                if curves::is_locked(s, h) {
                    return Err(other("The object is on a locked layer."));
                }
                if let Some(EntityKind::Insert(ins)) = s.doc()?.entity(h).map(|e| &e.kind)
                    && let Some(a) = ins.attribs.get(k)
                {
                    self.picked = Some((h, k, a.tag.clone(), a.text.value.clone()));
                }
                Ok(Step::Continue)
            }
            (Some((h, k, ..)), Input::Text(t) | Input::Keyword(t)) => {
                set_value_of(s, (*h, *k), t)?;
                Ok(Step::Done)
            }
            (_, Input::Enter) => Ok(Step::Done),
            _ => Ok(Step::Continue),
        }
    }
}

// ---------------- BATTORDER ----------------

/// The block BATTORDER works on: `name`, or none for the one open in the Block Editor.
type Target = Option<String>;

/// The name and the tags, in order, of the attributes of `t`.
fn order_of(s: &Session, t: &Target) -> Result<(String, Vec<String>)> {
    match t {
        Some(name) => battman::tags(s, name),
        None => {
            let name = s.state()?.block_editor().ok_or_else(|| other("The Block Editor is not open."))?.to_string();
            Ok((name, battman::tags_in(&s.doc()?.model)))
        }
    }
}

/// Put the attributes of `t` in the order of `tags`; returns how many references followed (none
/// from the Block Editor, whose changes reach the block with BSAVE).
fn order(s: &mut Session, t: &Target, tags: &[String]) -> Result<Option<usize>> {
    match t {
        Some(name) => {
            battman::set_order(s, name, tags)?;
            Ok(Some(sync(s, name)?.1))
        }
        None => {
            let (name, _) = order_of(s, t)?;
            let mut store = s.doc()?.model.clone();
            battman::order_store(&mut store, &name, tags)?;
            s.doc_mut()?.model = store;
            Ok(None)
        }
    }
}

fn run_battorder(s: &mut Session, p: &Value) -> Result<Value> {
    let target: Target = str_param(p, "name").map(str::to_string);
    if target.is_none() && s.state()?.block_editor().is_none() {
        return Err(bad("battorder", "`name` is required outside the Block Editor"));
    }
    let tags = battman::tag_list("battorder", p)?;
    let references = order(s, &target, &tags)?;
    let (block, order) = order_of(s, &target)?;
    let mut r = json!({ "block": block, "order": order });
    if let Some(n) = references {
        r["references"] = json!(n);
    }
    Ok(r)
}

#[derive(Default)]
struct BattorderM {
    target: Option<Target>,
    /// The tag being moved.
    tag: Option<String>,
}

impl BattorderM {
    fn list(&self, s: &mut Session, t: &Target) -> Result<()> {
        let (name, tags) = order_of(s, t)?;
        if tags.is_empty() {
            return Err(other(format!("Block \"{name}\" has no attribute definitions.")));
        }
        s.echo(format!("Attribute order of block {name}:"));
        for (i, tag) in tags.iter().enumerate() {
            s.echo(format!("  {}. {tag}", i + 1));
        }
        Ok(())
    }
}

impl Interactive for BattorderM {
    fn name(&self) -> &'static str {
        "BATTORDER"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if s.state()?.block_editor().is_some() {
            self.list(s, &None)?;
            self.target = Some(None);
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, s: &Session) -> Prompt {
        match (&self.target, &self.tag) {
            (None, _) => Prompt::new("Enter name of block", Accept::TEXT).kw(&["?"]).takes_block(),
            (Some(_), None) => Prompt::new("Enter tag of attribute to move", Accept::TEXT),
            (Some(t), Some(_)) => {
                let n = order_of(s, t).map_or(0, |(_, tags)| tags.len());
                Prompt::new(format!("Enter new position (1-{n})"), Accept::NUMBER)
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (&self.target, &self.tag) {
            (None, _) => match &i {
                Input::Keyword(k) if k == "?" => list_blocks(s),
                Input::Text(t) if !t.trim().is_empty() => {
                    let t = Some(t.trim().to_string());
                    self.list(s, &t)?;
                    self.target = Some(t);
                }
                Input::Enter => return Ok(Step::Done),
                _ => {}
            },
            (Some(target), None) => match &i {
                Input::Text(t) if !t.trim().is_empty() => {
                    let (name, tags) = order_of(s, target)?;
                    let tag = tags.into_iter().find(|o| o.eq_ignore_ascii_case(t.trim()));
                    self.tag = Some(tag.ok_or_else(|| other(format!("Block \"{name}\" has no attribute tagged \"{}\".", t.trim())))?);
                }
                Input::Enter => return Ok(Step::Done),
                _ => {}
            },
            (Some(target), Some(tag)) => {
                let place = match &i {
                    Input::Text(t) => crate::cmd::machines::number(t).ok_or_else(|| other("Requires an integer value."))?,
                    Input::Enter => {
                        self.tag = None;
                        return Ok(Step::Continue);
                    }
                    _ => return Ok(Step::Continue),
                };
                let (_, mut tags) = order_of(s, target)?;
                if place.fract() != 0.0 || !(1.0..=tags.len() as f64).contains(&place) {
                    return Err(other(format!("Requires an integer between 1 and {}.", tags.len())));
                }
                tags.retain(|t| t != tag);
                tags.insert((place as usize - 1).min(tags.len()), tag.clone());
                order(s, target, &tags)?;
                self.list(s, target)?;
                self.tag = None;
            }
        }
        Ok(Step::Continue)
    }
}
