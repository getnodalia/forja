//! DIMSTYLE helpers: comparing two styles, style overrides and -DIMSTYLE's prompts.

use forja_doc::{DIMVARS, DimStyle, Drawing, EntityKind, Handle};
use serde_json::{Map, Value, json};

use super::{block_dims_using, dims_using, dimstyles_json, run_dimstyle, run_dimstyle_current};
use crate::cmd::machines::{SelOutcome, SelectPhase};
use crate::cmd::{bad, str_param};
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

/// Drop the stored `*D` blocks of the dimensions that use `style`, so they are drawn again from
/// the style as it is now.
pub(super) fn redraw_dimensions(d: &mut Drawing, style: &str) -> Result<()> {
    for (_, h) in dims_using(d, style) {
        d.modify_entity(h, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.block = None;
            }
        })?;
    }
    for (block, h) in block_dims_using(d, style) {
        if let Some(b) = d.blocks.get_mut(&block) {
            std::sync::Arc::make_mut(b).entities.modify(h, |e| {
                if let EntityKind::Dimension(dm) = &mut e.kind {
                    dm.block = None;
                }
            });
        }
    }
    Ok(())
}

/// `dimstyle {name, override: true, …}`: set the variables of the current style as overrides
/// (SETVAR), leaving the style itself as it is. All or nothing.
pub(super) fn set_overrides(s: &mut Session, name: &str, p: &Value) -> Result<Value> {
    let d = s.doc()?;
    let current = d.header.str("DIMSTYLE", "Standard");
    if !current.eq_ignore_ascii_case(name) {
        return Err(bad("dimstyle", format!("overrides apply to the current style, `{current}`")));
    }
    let mut scratch = d.dim_style(&current).cloned().unwrap_or_default();
    let mut vars = Vec::new();
    for (key, value) in p.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "name" | "current" | "override")) {
        let field = DimStyle::field_name(key);
        let var = field.and_then(|f| DIMVARS.iter().find(|(_, x)| *x == f)).map(|(v, _)| *v);
        let Some(var) = var else { return Err(bad("dimstyle", format!("`{key}` is not a dimension variable"))) };
        if !scratch.apply_fields(&Map::from_iter([(key.clone(), value.clone())])).is_empty() {
            return Err(bad("dimstyle", format!("bad value for `{key}`")));
        }
        vars.push((var, value.clone()));
    }
    if vars.is_empty() {
        return Err(bad("dimstyle", "no dimension variables given"));
    }
    for (var, value) in vars {
        crate::sysvars::set(s, var, &value)?;
    }
    Ok(dimstyles_json(s.doc()?))
}

fn style_named<'a>(d: &'a Drawing, name: &str) -> Result<&'a DimStyle> {
    d.dim_style(name).ok_or_else(|| bad("dimstyle", format!("no dimension style `{name}`")))
}

/// The variables that differ between two styles, as (variable, field, first, second).
pub fn differences(first: &DimStyle, second: &DimStyle) -> Vec<(&'static str, &'static str, Value, Value)> {
    let a = serde_json::to_value(first).unwrap_or_default();
    let b = serde_json::to_value(second).unwrap_or_default();
    let mut out: Vec<(&'static str, &'static str, Value, Value)> = Vec::new();
    for (var, field) in DIMVARS {
        let (x, y) = (a.get(*field).cloned().unwrap_or_default(), b.get(*field).cloned().unwrap_or_default());
        if x != y && !out.iter().any(|(v, ..)| v == var) {
            out.push((*var, *field, x, y));
        }
    }
    out
}

pub(super) fn run_compare(s: &mut Session, p: &Value) -> Result<Value> {
    let first = str_param(p, "first").ok_or_else(|| bad("dimstyle.compare", "`first` is required"))?;
    let second = str_param(p, "second").ok_or_else(|| bad("dimstyle.compare", "`second` is required"))?;
    let d = s.doc()?;
    let (a, b) = (style_named(d, first)?, style_named(d, second)?);
    let rows: Vec<Value> = differences(a, b)
        .into_iter()
        .map(|(variable, field, x, y)| json!({ "variable": variable, "field": field, "first": x, "second": y }))
        .collect();
    Ok(json!({ "first": a.name, "second": b.name, "differences": rows }))
}

/// The current style with its overrides: what new dimensions are drawn with.
fn effective_style(d: &Drawing) -> DimStyle {
    d.dim_style(&d.header.str("DIMSTYLE", "Standard")).cloned().unwrap_or_default().with_overrides(&d.dim_overrides())
}

fn text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Bool(b) => i32::from(*b).to_string(),
        other => other.to_string(),
    }
}

fn echo_variables(s: &mut Session, st: &DimStyle) {
    let v = serde_json::to_value(st).unwrap_or_default();
    for (var, field) in DIMVARS {
        if let Some(x) = v.get(*field) {
            s.echo(format!("{var:<14} {}", text(x)));
        }
    }
}

/// Save the current style with its overrides under `name` and make it current.
fn save(s: &mut Session, name: &str, annotative: Option<bool>) -> Result<()> {
    let mut style = effective_style(s.doc()?);
    if let Some(a) = annotative {
        style.annotative = a;
    }
    let mut p = match serde_json::to_value(&style) {
        Ok(Value::Object(o)) => o,
        _ => return Err(bad("dimstyle", "the style can't be saved")),
    };
    p.insert("name".into(), json!(name));
    run_dimstyle(s, &Value::Object(p))?;
    s.doc_mut()?.sync_dim_vars();
    Ok(())
}

/// DIMSTYLE Apply: give the objects the current style and overrides, dropping their own.
fn apply_current(s: &mut Session, handles: &[Handle]) -> Result<usize> {
    let d = s.doc_mut()?;
    let style = d.header.str("DIMSTYLE", "Standard");
    let overrides = d.dim_overrides();
    let mut n = 0;
    for h in handles {
        d.modify_entity(*h, |e| match &mut e.kind {
            EntityKind::Dimension(dm) => {
                dm.style = style.clone();
                dm.overrides = overrides.clone();
                dm.block = None;
                n += 1;
            }
            EntityKind::Leader(l) => {
                l.style = style.clone();
                n += 1;
            }
            EntityKind::Tolerance(t) => {
                t.style = style.clone();
                n += 1;
            }
            _ => {}
        })?;
    }
    Ok(n)
}

/// Where -DIMSTYLE is.
#[derive(Default)]
enum At {
    #[default]
    Option,
    Save,
    Redefine(String),
    Restore,
    Variables,
    Annotative,
    AnnotativeName(bool),
    Pick(Then, SelectPhase),
}

/// What a picked dimension is for.
#[derive(Clone, Copy)]
enum Then {
    Restore,
    Variables,
    Apply,
}

/// -DIMSTYLE at the command line.
#[derive(Default)]
pub(super) struct DimStyleM {
    at: At,
}

const NAME: &str = "Enter a dimension style name, [?] or <select dimension>";

impl DimStyleM {
    fn list(s: &mut Session) -> Result<()> {
        let d = s.doc()?;
        let current = d.header.str("DIMSTYLE", "Standard");
        let names: Vec<String> = d.dim_styles.iter().map(|st| st.name.clone()).collect();
        s.echo("Named dimension styles:");
        for n in names {
            s.echo(format!("  {n}"));
        }
        s.echo(format!("Current dimension style: {current}"));
        Ok(())
    }

    fn option(&mut self, s: &mut Session, word: &str) -> Result<Step> {
        match word.to_ascii_lowercase().as_str() {
            "annotative" | "an" => self.at = At::Annotative,
            "save" | "s" => self.at = At::Save,
            "" | "restore" | "r" => self.at = At::Restore,
            "status" | "st" => {
                let st = effective_style(s.doc()?);
                echo_variables(s, &st);
                return Ok(Step::Done);
            }
            "variables" | "v" => self.at = At::Variables,
            "apply" | "a" => self.at = At::Pick(Then::Apply, SelectPhase::begin(s)),
            "?" => {
                Self::list(s)?;
                return Ok(Step::Done);
            }
            other => s.echo(format!("Invalid option keyword: {other}")),
        }
        Ok(Step::Continue)
    }

    /// A style name at the Restore and Variables prompts; `~name` lists how it differs from the
    /// current style.
    fn named(&mut self, s: &mut Session, name: &str, then: Then) -> Result<Step> {
        if name == "?" {
            Self::list(s)?;
            return Ok(Step::Continue);
        }
        let d = s.doc()?;
        if let Some(other) = name.strip_prefix('~') {
            let Some(other) = d.dim_style(other) else {
                s.echo(format!("No dimension style \"{other}\"."));
                return Ok(Step::Continue);
            };
            let here = effective_style(d);
            let rows = differences(other, &here);
            let heading = format!("Differences between {} and the current style:", other.name);
            s.echo(heading);
            for (var, _, x, y) in rows {
                s.echo(format!("{var:<14} {:<20} {}", text(&x), text(&y)));
            }
            return Ok(Step::Continue);
        }
        let Some(style) = d.dim_style(name).cloned() else {
            s.echo(format!("No dimension style \"{name}\"."));
            return Ok(Step::Continue);
        };
        match then {
            Then::Variables => echo_variables(s, &style),
            _ => {
                run_dimstyle_current(s, &json!({ "name": style.name }))?;
            }
        }
        Ok(Step::Done)
    }

    fn picked(&mut self, s: &mut Session, then: Then, hs: Vec<Handle>) -> Result<Step> {
        if matches!(then, Then::Apply) {
            let n = apply_current(s, &hs)?;
            s.echo(format!("{n} object(s) updated."));
            return Ok(Step::Done);
        }
        let d = s.doc()?;
        let name = hs.iter().find_map(|h| match d.entity(*h).map(|e| &e.kind) {
            Some(EntityKind::Dimension(dm)) => Some(dm.style.clone()),
            _ => None,
        });
        match name {
            Some(n) => self.named(s, &n, then),
            None => {
                s.echo("That is not a dimension.");
                Ok(Step::Done)
            }
        }
    }
}

impl Interactive for DimStyleM {
    fn name(&self) -> &'static str {
        "-DIMSTYLE"
    }

    fn prompt(&self, _s: &Session) -> Prompt {
        match &self.at {
            At::Option => Prompt::new("Enter a dimension style option", Accept::TEXT)
                .kw(&["ANnotative", "Save", "Restore", "STatus", "Variables", "Apply", "?"])
                .default("Restore"),
            At::Save => Prompt::new("Enter name for new dimension style or [?]", Accept::TEXT),
            At::Redefine(_) => Prompt::new("That name is already in use, redefine it?", Accept::TEXT).kw(&["Yes", "No"]).default("No"),
            At::Restore | At::Variables => Prompt::new(NAME, Accept::TEXT),
            At::Annotative => Prompt::new("Create annotative dimension style?", Accept::TEXT).kw(&["Yes", "No"]).default("Yes"),
            At::AnnotativeName(_) => Prompt::new("Enter name for new dimension style or [?]", Accept::TEXT),
            At::Pick(_, sel) => sel.prompt(),
        }
    }

    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if matches!(i, Input::Cancel) {
            return Ok(Step::Cancel);
        }
        if let At::Pick(then, sel) = &mut self.at {
            let then = *then;
            return match sel.feed(s, &i)? {
                SelOutcome::More => Ok(Step::Continue),
                SelOutcome::Empty => Ok(Step::Done),
                SelOutcome::Done(hs) => self.picked(s, then, hs),
            };
        }
        let word = match i {
            Input::Text(t) | Input::Keyword(t) => t.trim().to_string(),
            Input::Enter => String::new(),
            _ => return Ok(Step::Continue),
        };
        match std::mem::take(&mut self.at) {
            At::Option => self.option(s, &word),
            At::Save => {
                if word == "?" {
                    Self::list(s)?;
                    self.at = At::Save;
                } else if word.is_empty() {
                    return Ok(Step::Cancel);
                } else if s.doc()?.dim_style(&word).is_some() {
                    self.at = At::Redefine(word);
                } else {
                    save(s, &word, None)?;
                    return Ok(Step::Done);
                }
                Ok(Step::Continue)
            }
            At::Redefine(name) => {
                if word.eq_ignore_ascii_case("yes") || word.eq_ignore_ascii_case("y") {
                    save(s, &name, None)?;
                    return Ok(Step::Done);
                }
                self.at = At::Save;
                Ok(Step::Continue)
            }
            at @ (At::Restore | At::Variables) => {
                let then = if matches!(at, At::Restore) { Then::Restore } else { Then::Variables };
                self.at = at;
                if word.is_empty() {
                    self.at = At::Pick(then, SelectPhase::single());
                    return Ok(Step::Continue);
                }
                self.named(s, &word, then)
            }
            At::Annotative => {
                let yes = !(word.eq_ignore_ascii_case("no") || word.eq_ignore_ascii_case("n"));
                self.at = At::AnnotativeName(yes);
                Ok(Step::Continue)
            }
            At::AnnotativeName(yes) => {
                if word == "?" {
                    Self::list(s)?;
                    self.at = At::AnnotativeName(yes);
                    Ok(Step::Continue)
                } else if word.is_empty() {
                    Ok(Step::Cancel)
                } else {
                    save(s, &word, Some(yes))?;
                    Ok(Step::Done)
                }
            }
            At::Pick(..) => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
mod tests;
