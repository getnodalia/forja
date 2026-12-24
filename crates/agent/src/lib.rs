//! What an AI agent works with in Forja.
//!
//! One [`Cad`] over a [`Session`] serves both doors: the chat panel in the window and MCP
//! clients, whether they reach the open window or a session without one. The tools sit on the
//! command registry a person's clicks go through, so an agent can do what a person can and leaves
//! the same undo steps; on top of it are the few tools that make a whole project practical: set
//! the drawing up for its scale, draw many objects in one call, lay a sheet out with its title
//! block, look at the result and check it.
//!
//! Files are the person's: no tool here opens, saves, plots or reads a path.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use forja_engine::Session;
use nodalia_assistant::commands::{self, Commands};
use nodalia_assistant::{Host, Lang, ToolOutput, ToolSpec};
use serde_json::{Value, json};

mod args;
mod draw;
mod guide;
mod json;
mod look;
mod registry;
mod setup;
mod sheet;
mod specs;

pub use json::{all_tools_json, call_json, guide, tools_json};

/// Most objects a snapshot of the drawing lists; the model reads the rest with `read_objects`.
const SNAPSHOT_OBJECTS: usize = 120;

/// What an agent is told on Home.
const NOTHING_OPEN: &str = "no drawing is open: start one with new_drawing";

/// An agent's hands on the open drawing.
pub struct Cad<'a> {
    pub(crate) session: &'a mut Session,
    lang: Lang,
}

impl<'a> Cad<'a> {
    pub fn new(session: &'a mut Session, lang: Lang) -> Self {
        Cad { session, lang }
    }

    /// Runs one engine command, with its error as text.
    pub(crate) fn exec(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.session.execute(id, params).map_err(|e| e.to_string())
    }

    /// Runs `f` as one undo step: what it changed is put back when it fails.
    fn as_one(&mut self, f: impl FnOnce(&mut Self) -> Result<Value, String>) -> Result<Value, String> {
        let before = Commands::undo_depth(self);
        let space = self.session.state().map_err(|e| e.to_string())?.space.clone();
        let result = f(self);
        match result {
            Ok(v) => {
                self.join_undo(before);
                Ok(v)
            }
            Err(e) => {
                let steps = Commands::undo_depth(self).saturating_sub(before);
                Commands::undo(self, steps).map_err(|u| format!("{e}. The part that was drawn could not be undone: {u}"))?;
                if let Ok(st) = self.session.state_mut() {
                    st.space = space;
                }
                Err(format!("{e}. Nothing was changed."))
            }
        }
    }

    fn change(&mut self, tool: &str, input: &Value) -> Option<Result<Value, String>> {
        Some(match tool {
            "new_drawing" => self.new_drawing(input),
            "set_up_drawing" => self.as_one(|c| c.set_up(input)),
            "draw" => self.as_one(|c| c.draw(input)),
            "make_sheet" => self.as_one(|c| c.make_sheet(input)),
            _ => return None,
        })
    }

    fn read(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        match tool {
            "read_objects" => self.read_objects(input),
            "review_drawing" => self.exec("review.drawing", &json!({})),
            other => Err(format!("there is no tool called `{other}`")),
        }
    }
}

impl Host for Cad<'_> {
    fn app_name(&self) -> &str {
        "Forja"
    }

    fn guide(&self) -> String {
        guide::GUIDE.into()
    }

    fn context(&mut self) -> Result<Value, String> {
        if self.session.docs.is_empty() {
            return Ok(json!({"open": false, "note": NOTHING_OPEN}));
        }
        let mut out = self.exec("drawing.inspect", &json!({"limit": SNAPSHOT_OBJECTS}))?;
        let units = self.session.doc().map_err(|e| e.to_string())?.header.i64("INSUNITS", 0);
        if let Some(o) = out.as_object_mut() {
            // Where the file is kept is the person's business.
            for key in ["path", "undo", "view"] {
                o.remove(key);
            }
            o.insert("units".into(), json!(setup::unit_name(units)));
            let listed = o.get("entities").and_then(Value::as_array).map_or(0, Vec::len);
            let all: u64 = o.get("counts").and_then(Value::as_object).map_or(0, |c| c.values().filter_map(Value::as_u64).sum());
            if all > listed as u64 {
                o.insert("note".into(), json!(format!("Only the first {listed} of {all} objects are listed: read the others with read_objects.")));
            }
        }
        Ok(out)
    }

    fn tools(&self) -> Vec<ToolSpec> {
        let mut all = specs::own();
        all.extend(commands::tools("Forja", registry::EXAMPLE));
        all
    }

    fn call(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        let read_only = self.tools().iter().any(|t| t.name == tool && t.read_only);
        if self.session.docs.is_empty() && tool != "new_drawing" && tool != "list_commands" {
            return Err(NOTHING_OPEN.into());
        }
        if !read_only && !self.session.docs.is_empty() {
            self.make_room()?;
        }
        if let Some(done) = commands::call(self, tool, input) {
            return done;
        }
        match self.change(tool, input) {
            Some(done) => done,
            None => self.read(tool, input),
        }
    }

    fn call_rich(&mut self, tool: &str, input: &Value) -> Result<ToolOutput, String> {
        if tool == "view_drawing" && !self.session.docs.is_empty() { self.view(input) } else { self.call(tool, input).map(ToolOutput::from) }
    }

    fn review(&mut self) -> Option<String> {
        let found = self.exec("review.drawing", &json!({})).ok()?;
        let findings = found.get("findings")?.as_array().filter(|f| !f.is_empty())?;
        let lines: Vec<String> = findings.iter().filter_map(|f| f.get("message").and_then(Value::as_str)).map(|m| format!("- {m}")).collect();
        Some(lines.join("\n"))
    }

    fn describe(&self, tool: &str, input: &Value) -> Option<String> {
        guide::describe(self.lang, tool, input)
    }

    fn suggestions(&self, lang: Lang) -> Vec<String> {
        guide::suggestions(lang)
    }

    fn undo_depth(&mut self) -> usize {
        Commands::undo_depth(self)
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        self.step_back(steps, true)
    }
}
