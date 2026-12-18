//! PLAN: turn the view so a coordinate system's X axis runs across the screen. The Model tab's
//! view (or the active layout viewport's) is turned about its centre, as DVIEW TWist does, and
//! its centre and height stay. The current UCS is not changed; a 2D drawing has only the plan
//! view, so this is the whole of what AutoCAD's PLAN does here.

use serde_json::{Value, json};

use super::dview::{Target, record_viewport_edit, set_twist, snapshot, target};
use super::{CommandSpec, bad, str_param};
use crate::ucs::CurrentUcs;
use crate::{Accept, Input, Interactive, Prompt, Result, Session, Step};

const OPTIONS: &[&str] = &["Current ucs", "Ucs", "World"];

pub(super) fn spec() -> CommandSpec {
    CommandSpec::new("plan", "Plan View", run_plan)
        .menu(&["View", "Plan View"])
        .params("{option?: current | world | ucs, name?} (turns the view so the UCS X axis is horizontal; `ucs` needs a saved `name`; the UCS itself is not changed)")
        .noundo()
        .interactive(|s| {
            target(s)?;
            Ok(Box::new(PlanM::default()))
        })
}

/// The system an option names.
fn system(s: &Session, option: &str, name: Option<&str>) -> Result<CurrentUcs> {
    match option {
        "current" | "c" => Ok(s.ucs()),
        "world" | "w" => Ok(CurrentUcs::world()),
        "ucs" | "u" => {
            let name = name.filter(|n| !n.trim().is_empty()).ok_or_else(|| bad("plan", "`name` is required for the ucs option"))?;
            let saved = s.doc()?.ucss.iter().find(|u| u.name.eq_ignore_ascii_case(name)).cloned();
            let saved = saved.ok_or_else(|| bad("plan", format!("no UCS named \"{name}\"")))?;
            CurrentUcs::from_saved(&saved).map_err(|m| bad("plan", m))
        }
        other => Err(bad("plan", format!("unknown option `{other}` (current, world or ucs)"))),
    }
}

/// Turn the view for `ucs`: the drawing appears turned by minus the system's angle.
fn turn_to(s: &mut Session, ucs: &CurrentUcs) -> Result<f64> {
    let t = target(s)?;
    let before = snapshot(s)?;
    set_twist(s, t, -ucs.angle)?;
    if let Target::Viewport(h) = t {
        record_viewport_edit(s, before, h)?;
    }
    Ok(s.state()?.view().twist.to_degrees())
}

fn run_plan(s: &mut Session, p: &Value) -> Result<Value> {
    let option = str_param(p, "option").unwrap_or("current").to_ascii_lowercase();
    let ucs = system(s, &option, str_param(p, "name"))?;
    let twist = turn_to(s, &ucs)?;
    let option = match option.as_str() {
        "c" => "current".to_string(),
        "w" => "world".to_string(),
        "u" => "ucs".to_string(),
        _ => option,
    };
    Ok(json!({ "option": option, "twist": twist }))
}

#[derive(Default)]
struct PlanM {
    /// Asking for the name of a saved system.
    naming: bool,
}

impl Interactive for PlanM {
    fn name(&self) -> &'static str {
        "PLAN"
    }
    fn begin(&mut self, _s: &mut Session) -> Result<Step> {
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        if self.naming {
            return Prompt::new("Enter name of UCS", Accept::TEXT);
        }
        Prompt::new("Enter an option", super::super::curves::KW).kw(OPTIONS).default("Current ucs")
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if self.naming {
            let Input::Text(name) = i else { return Ok(Step::Continue) };
            let ucs = system(s, "ucs", Some(name.trim()))?;
            turn_to(s, &ucs)?;
            return Ok(Step::Done);
        }
        let word = match &i {
            Input::Keyword(k) => k.as_str(),
            Input::Enter => "Current ucs",
            _ => return Ok(Step::Continue),
        };
        match word {
            "Ucs" => {
                self.naming = true;
                Ok(Step::Continue)
            }
            other => {
                let option = if other == "World" { "world" } else { "current" };
                let ucs = system(s, option, None)?;
                turn_to(s, &ucs)?;
                Ok(Step::Done)
            }
        }
    }
}
