//! -LAYER stAte: the option loop over layer states, run through the `layerstate.*` commands.
//! Import and Export (`.las` files) and Edit are not done yet.

use serde_json::json;

use super::{KW, NAME, call, message};
use crate::{Input, Prompt, Result, Session};

const OPTIONS: &[&str] = &["?", "Save", "Restore", "Edit", "Name", "Delete", "Import", "EXport"];

/// Where the state loop is.
#[derive(Clone, Debug, Default)]
pub(super) enum StateStage {
    #[default]
    Option,
    Save,
    /// Saving over the state of this name asks first.
    Overwrite(String),
    Restore,
    Delete,
    NameFrom,
    NameTo(String),
}

/// The saved state called `name`, in any case, under the name it was saved with.
fn existing(s: &Session, name: &str) -> Option<String> {
    s.doc().ok()?.layer_states.iter().find(|st| st.name.eq_ignore_ascii_case(name)).map(|st| st.name.clone())
}

pub(super) fn prompt(stage: &StateStage) -> Prompt {
    match stage {
        StateStage::Option => Prompt::new("Enter an option", KW).kw(OPTIONS),
        StateStage::Save => Prompt::new("Enter new layer state name", NAME),
        StateStage::Overwrite(n) => Prompt::new(format!("\"{n}\" already exists. Overwrite?"), KW).kw(&["Yes", "No"]).default("N"),
        StateStage::Restore => Prompt::new("Enter layer state name to restore", NAME).kw(&["?"]),
        StateStage::Delete => Prompt::new("Enter layer state name to delete", NAME),
        StateStage::NameFrom => Prompt::new("Enter layer state name to rename", NAME),
        StateStage::NameTo(_) => Prompt::new("Enter new layer state name", NAME),
    }
}

/// Run a `layerstate.*` command and say why when it is refused.
fn run(s: &mut Session, id: &str, p: &serde_json::Value) {
    if let Err(e) = call(s, id, p) {
        s.echo(message(&e));
    }
}

fn list(s: &mut Session) {
    if let Ok(v) = call(s, "layerstate.list", &json!({}))
        && let Some(m) = v.get("message").and_then(serde_json::Value::as_str)
    {
        s.echo(m.to_string());
    }
}

/// The state called `name`, or say there is none.
fn found(s: &mut Session, name: &str) -> Option<String> {
    let n = existing(s, name);
    if n.is_none() {
        s.echo(format!("Cannot find layer state \"{name}\"."));
    }
    n
}

/// One input. The next stage, or `None` to go back to -LAYER's options.
pub(super) fn input(s: &mut Session, stage: StateStage, i: &Input) -> Result<Option<StateStage>> {
    let text = match i {
        Input::Text(t) | Input::Keyword(t) => Some(t.trim().to_string()).filter(|t| !t.is_empty()),
        _ => None,
    };
    let next = match (stage, text) {
        (StateStage::Option, None) => return Ok(None),
        (StateStage::Option, Some(k)) => option(s, &k),
        (StateStage::Overwrite(n), k) => {
            if k.as_deref() == Some("Yes") {
                run(s, "layerstate.save", &json!({ "name": n }));
            }
            StateStage::Option
        }
        // Enter at a name goes back to the state options.
        (_, None) => StateStage::Option,
        (StateStage::Save, Some(n)) => match existing(s, &n) {
            Some(_) => StateStage::Overwrite(n),
            None => {
                run(s, "layerstate.save", &json!({ "name": n }));
                StateStage::Option
            }
        },
        (StateStage::Restore, Some(n)) if n == "?" => {
            list(s);
            StateStage::Restore
        }
        (StateStage::Restore, Some(n)) => {
            if let Some(n) = found(s, &n) {
                run(s, "layerstate.restore", &json!({ "name": n }));
            }
            StateStage::Option
        }
        (StateStage::Delete, Some(n)) => {
            if let Some(n) = found(s, &n) {
                run(s, "layerstate.delete", &json!({ "name": n }));
            }
            StateStage::Option
        }
        (StateStage::NameFrom, Some(n)) => found(s, &n).map_or(StateStage::Option, StateStage::NameTo),
        (StateStage::NameTo(from), Some(to)) => {
            run(s, "layerstate.rename", &json!({ "from": from, "to": to }));
            StateStage::Option
        }
    };
    Ok(Some(next))
}

fn option(s: &mut Session, k: &str) -> StateStage {
    match k {
        "Save" => StateStage::Save,
        "Restore" => StateStage::Restore,
        "Delete" => StateStage::Delete,
        "Name" => StateStage::NameFrom,
        "?" => {
            list(s);
            StateStage::Option
        }
        other => {
            s.echo(format!("-LAYER stAte {other} is not available yet."));
            StateStage::Option
        }
    }
}
