//! COPYTOLAYER, XPLODE and BCOUNT: copy objects to another layer, explode with chosen properties
//! for the pieces, and count block references.

use forja_color::Color;
use forja_doc::{Drawing, Entity, EntityKind, Handle, Lineweight};
use forja_geom::{Mat3, Vec2};
use serde_json::{Map, Value, json};

use super::curves::{KW, is_locked};
use super::machines::{SelOutcome, SelectPhase};
use super::modify::{explode_kind, explode_with, transform_entities};
use super::{CommandSpec, bad, bool_or, find_command, point_param, str_param, targets};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("copytolayer", "Copy Objects to New Layer", run_copytolayer)
            .menu(&["Format", "Layer Tools", "Copy Objects to New Layer"])
            .params("{handles? (default the selection), layer (an existing layer), delta?: [dx, dy] (default in place)} → {handles: the copies}")
            .interactive(|_| Ok(Box::new(CopyToLayerM::default()))),
        CommandSpec::new("xplode", "Explode with Properties", run_xplode)
            .menu(&["Modify", "Explode with Properties"])
            .params(
                "{handles? (default the selection), color?, layer? (an existing layer), linetype? (loaded), lineweight? (mm), \
                 inherit?: bool (block pieces drawn ByBlock on layer 0 take the block reference's properties)} \
                 → {handles: the pieces, left: objects that can't be exploded}",
            )
            .interactive(|_| Ok(Box::new(XplodeM::default()))),
        CommandSpec::new("bcount", "Count Blocks", run_bcount)
            .menu(&["Tools", "Count Blocks"])
            .params(
                "{handles?} (default: every block reference in the current space; nested references are not counted) → {blocks: {name: n}, total}",
            )
            .noundo()
            .interactive(|_| Ok(Box::new(BcountM::default()))),
    ]
}

fn hex(hs: &[Handle]) -> Vec<String> {
    hs.iter().map(|h| h.hex()).collect()
}

/// `n object(s)`, for messages.
fn objects(n: usize) -> String {
    if n == 1 { "1 object".into() } else { format!("{n} objects") }
}

/// Echo a result's `message`, line by line.
fn echo_message(s: &mut Session, r: &Value) {
    for l in r.get("message").and_then(Value::as_str).unwrap_or_default().lines() {
        s.echo(l.to_string());
    }
}

/// The layer named `name` as the drawing spells it.
fn existing_layer(s: &Session, cmd: &str, name: &str) -> Result<String> {
    s.doc()?.layer(name.trim()).map(|l| l.name.clone()).ok_or_else(|| bad(cmd, format!("no layer `{}`", name.trim())))
}

// ---------------- COPYTOLAYER ----------------

fn run_copytolayer(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "copytolayer";
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad(CMD, "select the objects to copy"));
    }
    let layer = existing_layer(s, CMD, str_param(p, "layer").ok_or_else(|| bad(CMD, "`layer` is required"))?)?;
    let delta = match p.get("delta") {
        None | Some(Value::Null) => Vec2::ZERO,
        Some(_) => point_param(p, "delta").ok_or_else(|| bad(CMD, "`delta` must be [dx, dy]"))?,
    };
    let made = transform_entities(s, &hs, &Mat3::translate(delta), true)?;
    let d = s.doc_mut()?;
    for h in &made {
        d.modify_entity(*h, |e| e.common.layer = layer.clone())?;
    }
    let msg = format!("{} copied to layer \"{layer}\".", objects(made.len()));
    Ok(json!({ "handles": hex(&made), "message": msg }))
}

/// Typed COPYTOLAYER: the objects, an object on the destination layer (or its Name), then a base
/// point and a second point; Enter at the base point copies in place.
#[derive(Default)]
struct CopyToLayerM {
    sel: SelectPhase,
    layer: Option<String>,
    naming: bool,
    base: Option<Vec2>,
}

impl CopyToLayerM {
    fn finish(&self, s: &mut Session, delta: Vec2) -> Result<Step> {
        let r = run_copytolayer(s, &json!({ "handles": hex(&self.sel.picked), "layer": self.layer, "delta": [delta.x, delta.y] }))?;
        echo_message(s, &r);
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

impl Interactive for CopyToLayerM {
    fn name(&self) -> &'static str {
        "COPYTOLAYER"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if !self.sel.done {
            return self.sel.prompt();
        }
        if self.layer.is_none() {
            return if self.naming {
                Prompt::new("Enter destination layer name", Accept { number: true, ..Accept::TEXT })
            } else {
                Prompt::new("Select object on destination layer", Accept::SELECT).kw(&["Name"]).default("Name")
            };
        }
        match self.base {
            None => Prompt::new("Specify base point", Accept { enter: true, ..Accept::POINT }).kw(&["eXit"]).default("eXit"),
            Some(b) => Prompt::new("Specify second point of displacement", Accept::POINT).base(b),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if !self.sel.done {
            return Ok(if matches!(self.sel.feed(s, &i)?, SelOutcome::Empty) { Step::Done } else { Step::Continue });
        }
        if self.layer.is_none() {
            match i {
                Input::Text(t) | Input::Keyword(t) if self.naming => {
                    self.layer =
                        Some(existing_layer(s, "copytolayer", &t).map_err(|_| EngineError::Other(format!("Cannot find layer \"{}\".", t.trim())))?);
                }
                Input::Enter if self.naming => return Ok(Step::Done),
                Input::Enter | Input::Keyword(_) => self.naming = true,
                Input::Pick(hs) => {
                    let d = s.doc()?;
                    self.layer = hs.first().and_then(|h| d.entity(*h)).map(|e| e.common.layer.clone());
                }
                _ => {}
            }
            return Ok(Step::Continue);
        }
        match (self.base, i) {
            (None, Input::Point(p)) => {
                self.base = Some(p);
                Ok(Step::Continue)
            }
            (None, Input::Enter | Input::Keyword(_)) => self.finish(s, Vec2::ZERO),
            (Some(b), Input::Point(p)) => self.finish(s, p - b),
            _ => Ok(Step::Continue),
        }
    }
}

// ---------------- XPLODE ----------------

/// What XPLODE gives every piece.
#[derive(Default)]
struct Look {
    color: Option<Color>,
    layer: Option<String>,
    linetype: Option<String>,
    lineweight: Option<Lineweight>,
}

impl Look {
    /// Read and check the parameters before anything is exploded.
    fn read(s: &Session, p: &Value) -> Result<Look> {
        const CMD: &str = "xplode";
        let given = |key: &str| p.get(key).filter(|v| !v.is_null());
        let text =
            |key: &'static str| given(key).map(|v| v.as_str().map(str::trim).ok_or_else(|| bad(CMD, format!("`{key}` must be a name")))).transpose();
        let color = given("color").map(|c| super::props::parse_color(c).ok_or_else(|| bad(CMD, "bad colour"))).transpose()?;
        let layer = text("layer")?.map(|n| existing_layer(s, CMD, n)).transpose()?;
        let linetype = text("linetype")?
            .map(|n| match n.to_ascii_lowercase().as_str() {
                "bylayer" => Ok("ByLayer".to_string()),
                "byblock" => Ok("ByBlock".to_string()),
                _ => s.doc()?.linetype(n).map(|t| t.name.clone()).ok_or_else(|| bad(CMD, format!("linetype `{n}` is not loaded"))),
            })
            .transpose()?;
        let lineweight = given("lineweight").map(|v| super::layer::parse_lw(v).ok_or_else(|| bad(CMD, "bad lineweight"))).transpose()?;
        Ok(Look { color, layer, linetype, lineweight })
    }
    fn give(&self, e: &mut Entity) {
        let c = &mut e.common;
        c.color = self.color.unwrap_or(c.color);
        c.lineweight = self.lineweight.unwrap_or(c.lineweight);
        if let Some(l) = &self.layer {
            c.layer.clone_from(l);
        }
        if let Some(l) = &self.linetype {
            c.linetype.clone_from(l);
        }
    }
}

/// EXPLODE's pieces of `e`; with `inherit`, those of a block reference that are ByBlock take its
/// linetype and lineweight (EXPLODE gives them its layer and colour already).
fn pieces(d: &Drawing, e: &Entity, look: &Look, inherit: bool) -> Option<Vec<Entity>> {
    let mut out = explode_kind(d, e)?;
    for p in &mut out {
        if inherit && matches!(e.kind, EntityKind::Insert(_)) {
            if p.common.linetype.eq_ignore_ascii_case("ByBlock") {
                p.common.linetype.clone_from(&e.common.linetype);
            }
            if p.common.lineweight == Lineweight::ByBlock {
                p.common.lineweight = e.common.lineweight;
            }
        }
        look.give(p);
    }
    Some(out)
}

fn run_xplode(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad("xplode", "select the objects to explode"));
    }
    let look = Look::read(s, p)?;
    let inherit = bool_or(p, "inherit", false);
    let d = s.doc()?;
    // What explodes: off locked layers, and a kind that has pieces.
    let can: Vec<Handle> =
        hs.iter().copied().filter(|h| !is_locked(s, *h) && d.entity(*h).is_some_and(|e| explode_kind(d, e).is_some_and(|v| !v.is_empty()))).collect();
    let left = hs.len() - can.len();
    if can.is_empty() {
        return Err(bad("xplode", "none of the objects can be exploded"));
    }
    let made = explode_with(s, &can, |d, e| pieces(d, e, &look, inherit))?;
    let mut msg = format!("{} exploded.", objects(can.len()));
    if left > 0 {
        msg.push_str(&format!(" {left} can't be exploded or sit on a locked layer."));
    }
    Ok(json!({ "handles": hex(&made), "left": left, "message": msg }))
}

/// Typed XPLODE: the objects, then one option; a property option asks for its value.
#[derive(Default)]
struct XplodeM {
    sel: SelectPhase,
    /// The JSON parameter being asked for, with its prompt.
    asking: Option<(&'static str, &'static str)>,
}

impl XplodeM {
    fn finish(&self, s: &mut Session, key: Option<(&str, Value)>) -> Result<Step> {
        let mut p = Map::new();
        p.insert("handles".into(), json!(hex(&self.sel.picked)));
        if let Some((k, v)) = key {
            p.insert(k.into(), v);
        }
        match run_xplode(s, &Value::Object(p)) {
            Ok(r) => {
                echo_message(s, &r);
                Ok(Step::Done)
            }
            // A bad value is asked for again.
            Err(EngineError::BadParams { msg, .. }) => Err(EngineError::Other(msg)),
            Err(e) => Err(e),
        }
    }
}

impl Interactive for XplodeM {
    fn name(&self) -> &'static str {
        "XPLODE"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if !self.sel.done {
            return self.sel.prompt();
        }
        match self.asking {
            Some((_, msg)) => Prompt::new(msg, Accept { number: true, ..Accept::TEXT }),
            None => Prompt::new("Enter an option", KW)
                .kw(&["Color", "LAyer", "LType", "LWeight", "Inherit from parent block", "Explode"])
                .default("Explode"),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if !self.sel.done {
            return Ok(if matches!(self.sel.feed(s, &i)?, SelOutcome::Empty) { Step::Done } else { Step::Continue });
        }
        match (self.asking, i) {
            (Some((key, _)), Input::Text(t) | Input::Keyword(t)) if !t.trim().is_empty() => self.finish(s, Some((key, json!(t.trim())))),
            (Some(_), Input::Enter) => {
                self.asking = None;
                Ok(Step::Continue)
            }
            (None, Input::Enter) => self.finish(s, None),
            (None, Input::Keyword(k)) => {
                self.asking = match k.as_str() {
                    "Color" => Some(("color", "New color for exploded objects")),
                    "LAyer" => Some(("layer", "Enter new layer name for exploded objects")),
                    "LType" => Some(("linetype", "Enter new linetype name for exploded objects")),
                    "LWeight" => Some(("lineweight", "Enter new lineweight for exploded objects")),
                    "Explode" => return self.finish(s, None),
                    _ => return self.finish(s, Some(("inherit", json!(true)))),
                };
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }
}

// ---------------- BCOUNT ----------------

fn run_bcount(s: &mut Session, p: &Value) -> Result<Value> {
    let count = find_command("count").ok_or_else(|| EngineError::UnknownCommand("count".into()))?;
    let r = (count.run)(s, &json!({ "handles": p.get("handles"), "nested": false }))?;
    let blocks = r.get("blocks").and_then(Value::as_object).cloned().unwrap_or_default();
    let total: u64 = blocks.values().filter_map(Value::as_u64).sum();
    let mut lines = vec![format!("{:<32} Count", "Block")];
    lines.extend(blocks.iter().map(|(n, c)| format!("{n:.<32} {c}")));
    if blocks.is_empty() {
        lines = vec!["No block references found.".into()];
    }
    Ok(json!({ "blocks": blocks, "total": total, "message": lines.join("\n") }))
}

/// Typed BCOUNT: the objects to look in, or Enter for the whole space.
#[derive(Default)]
struct BcountM {
    sel: SelectPhase,
}

impl BcountM {
    fn finish(s: &mut Session, p: &Value) -> Result<Step> {
        let r = run_bcount(s, p)?;
        echo_message(s, &r);
        s.set_selection(Vec::new());
        Ok(Step::Done)
    }
}

impl Interactive for BcountM {
    fn name(&self) -> &'static str {
        "BCOUNT"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            return BcountM::finish(s, &json!({ "handles": hex(&self.sel.picked) }));
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.sel.removing { self.sel.prompt() } else { Prompt::new("Press Enter to select all or select objects", Accept::SELECT) }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match self.sel.feed(s, &i)? {
            SelOutcome::More => Ok(Step::Continue),
            SelOutcome::Empty => BcountM::finish(s, &json!({})),
            SelOutcome::Done(hs) => BcountM::finish(s, &json!({ "handles": hex(&hs) })),
        }
    }
}
