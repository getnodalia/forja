//! Forja's commands as an agent finds and runs them, and the undo that covers them.

use forja_engine::undoctl::{Control, MAX_UNDO};
use nodalia_assistant::commands::{Command, Commands, MAX_STEPS};
use serde_json::Value;

use crate::Cad;

/// A batch in Forja's own commands.
pub const EXAMPLE: &str = r#"[{"command": "rectang", "params": {"p1": [0, 0], "p2": [80, 50], "fillet": 5}}, {"command": "arrayrect", "params": {"handles": ["2F"], "rows": 2, "cols": 3, "rowSpacing": 30, "colSpacing": 25}}, {"command": "properties.set", "params": {"handles": [{"$ref": "1.handle"}], "layer": "OUTLINE"}}]"#;

/// Command families that are the person's: files, plotting, the clipboard, programs and the
/// window. `*` at the end is a prefix.
const FORBIDDEN: &[&str] = &[
    // Files and drawings.
    "new",
    "open",
    "close",
    "closeall",
    "qsave",
    "saveas",
    "saveverified",
    "document.*",
    "recover",
    "drawingrecovery",
    "wblock",
    "-wblock",
    "import",
    "export",
    "exportpdf",
    "attach",
    "share",
    "ifcin",
    "ifcout",
    "landxmlin",
    "landxmlout",
    "bc3in",
    "bc3out",
    "ptsin",
    "ptsout",
    "objin",
    "objout",
    "stlin",
    "stlout",
    "blocklibrary",
    "blocklibraries",
    "blocklibimport",
    "xattach",
    "xref",
    "-xref",
    "xbind",
    "xopen",
    "imageattach",
    "datalink",
    "datalinkupdate",
    "tableexport",
    "compare*",
    "layout.template",
    "layout.saveas",
    // Paper.
    "plot",
    "-plot",
    "preview",
    "publish",
    "pdfbook",
    "plottermanager",
    "-plottermanager",
    "stylesmanager",
    // Programs and settings.
    "script",
    "appload",
    "lisp",
    "aliasedit",
    "reinit",
    "options",
    // The clipboard.
    "cutclip",
    "cutbase",
    "copyclip",
    "copybase",
    "paste*",
    // Undo is the tools' own, and an editor swaps the drawing under them.
    "u",
    "undo",
    "redo",
    "mredo",
    "bedit",
    "bsave",
    "bsaveas",
    "bclose",
    "refedit",
    "refset",
    "refclose",
    "arrayclose",
];

/// Parameters that name a file or a folder.
const FILE_KEYS: [&str; 5] = ["file", "patternFile", "template", "folder", "dir"];

/// Parts of the variables that hold places on the person's disk or what may run there.
const PRIVATE_VARIABLES: [&str; 8] = ["PATH", "FILE", "TRUST", "SECURE", "LISP", "TEMPLATE", "PREFIX", "LOGIN"];

fn forbidden(id: &str) -> bool {
    FORBIDDEN.iter().any(|f| match f.strip_suffix('*') {
        Some(prefix) => id.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix)),
        None => id.eq_ignore_ascii_case(f),
    })
}

/// The command `id` stands for: an alias runs the same command, so it is judged as it.
fn named(id: &str) -> String {
    forja_engine::cmd::resolve_alias(id)
}

/// Why `params` may not be run: files are the person's, whichever command would touch them.
fn touches_files(id: &str, params: &Value) -> Result<(), String> {
    let is_text = |key: &str| params.get(key).is_some_and(Value::is_string);
    // `path` is a file for most commands and a curve's handle for the array along a path.
    let path = is_text("path") && !id.to_ascii_lowercase().contains("array");
    if path || FILE_KEYS.iter().any(|k| is_text(k)) {
        return Err("files are the person's to read and write: run it without a file name".into());
    }
    let variable = params.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_uppercase();
    let private = ["setvar", "getvar"].iter().any(|c| id.eq_ignore_ascii_case(c)) && PRIVATE_VARIABLES.iter().any(|p| variable.contains(p));
    if private { Err(format!("`{variable}` holds a place on the person's computer, which is theirs to set")) } else { Ok(()) }
}

/// Drops embedded files (base64 `data`) from a result: no use to a model, and large.
fn without_data(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut()
        && o.get("data").is_some_and(Value::is_string)
    {
        o.remove("data");
    }
    v
}

impl Commands for Cad<'_> {
    fn commands(&mut self) -> Vec<Command> {
        forja_engine::command_specs()
            .iter()
            .filter(|c| !forbidden(c.id))
            .map(|c| Command {
                id: c.id.into(),
                label: c.label.into(),
                place: c.menu.join(" › "),
                params: c.params.into(),
                aliases: c.aliases.iter().map(ToString::to_string).collect(),
            })
            .collect()
    }

    fn allowed(&self, id: &str) -> Result<(), String> {
        let id = named(id);
        if forbidden(&id) {
            Err(format!("`{id}` is not available to an agent: files, plotting, the clipboard and programs are the person's to handle"))
        } else {
            Ok(())
        }
    }

    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.allowed(id)?;
        let id = named(id);
        touches_files(&id, params)?;
        self.exec(&id, params).map(without_data)
    }

    fn undo_depth(&mut self) -> usize {
        // Every drawing counts: a turn that starts a new one can still be taken back.
        self.session.docs.iter().map(|d| d.undo.len()).sum()
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        self.step_back(steps, false)
    }

    fn join_undo(&mut self, depth: usize) {
        let made = Commands::undo_depth(self).saturating_sub(depth);
        let Ok(st) = self.session.state_mut() else { return };
        // The first of the steps holds the drawing as it was before them all.
        let start = st.undo.len().saturating_sub(made);
        if made > 1 {
            st.undo.truncate(start + 1);
            st.undo_ctl.marks.retain(|m| *m <= start);
        }
    }
}

impl Cad<'_> {
    /// Leaves room in the undo history for a whole batch: at its limit the history drops old steps
    /// as new ones come, and a failed batch could not be told apart from an empty one.
    pub(crate) fn make_room(&mut self) -> Result<(), String> {
        let st = self.session.state_mut().map_err(|e| e.to_string())?;
        if st.undo_ctl.control != Control::All {
            return Err("this drawing's undo is limited (UNDO Control), so a change could not be taken back: ask the person to set it to All".into());
        }
        if st.block_edit.is_some() {
            return Err("the Block Editor is open: ask the person to close it first".into());
        }
        let most = MAX_UNDO.saturating_sub(draw_steps());
        if let Some(extra) = st.undo.len().checked_sub(most).filter(|e| *e > 0) {
            st.undo.drain(..extra);
            for m in &mut st.undo_ctl.marks {
                *m = m.saturating_sub(extra);
            }
        }
        Ok(())
    }

    /// Takes the last `steps` changes back: in the drawing in front first, then in the others.
    pub(crate) fn step_back(&mut self, mut steps: usize, keep_redo: bool) -> Result<(), String> {
        let front = self.session.active;
        let order = std::iter::once(front).chain((0..self.session.docs.len()).rev().filter(|i| *i != front)).collect::<Vec<_>>();
        for i in order {
            if steps == 0 {
                break;
            }
            self.session.active = i;
            while steps > 0 && self.session.state().is_ok_and(|s| !s.undo.is_empty()) {
                if let Err(e) = self.session.undo() {
                    self.session.active = front;
                    return Err(e.to_string());
                }
                if !keep_redo && let Ok(st) = self.session.state_mut() {
                    st.redo.pop();
                }
                steps -= 1;
            }
        }
        self.session.active = front;
        if steps == 0 { Ok(()) } else { Err("the undo history does not go back that far".into()) }
    }
}

/// The most undo steps one tool call makes.
fn draw_steps() -> usize {
    // An object of `draw` takes at most its layer, itself and its colour.
    MAX_STEPS.max(crate::draw::MAX_ITEMS * 3).saturating_add(50)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn files_and_programs_are_refused_by_name_and_by_parameter() {
        for id in ["qsave", "OPEN", "lisp", "pasteclip", "document.bytes", "u", "plot"] {
            assert!(forbidden(id), "{id}");
        }
        for id in ["line", "ucs", "union", "wall", "layout.new", "pagesetup"] {
            assert!(!forbidden(id), "{id}");
        }
        assert_eq!(named("l"), "line");
        assert!(touches_files("qto", &json!({"path": "/tmp/x.csv"})).is_err());
        assert!(touches_files("insert", &json!({"name": "A", "file": "a.dwg"})).is_err());
        assert!(touches_files("wall", &json!({"path": [[0, 0], [1, 0]]})).is_ok());
        assert!(touches_files("arraypath", &json!({"path": "2F"})).is_ok());
        assert!(touches_files("setvar", &json!({"name": "savefilepath", "value": "/tmp"})).is_err());
        assert!(touches_files("setvar", &json!({"name": "PDMODE", "value": 3})).is_ok());
    }

    #[test]
    fn every_forbidden_command_exists() {
        let ids: Vec<&str> = forja_engine::command_specs().iter().map(|c| c.id).collect();
        for f in FORBIDDEN {
            let known = match f.strip_suffix('*') {
                Some(p) => ids.iter().any(|i| i.starts_with(p)),
                None => ids.contains(f),
            };
            assert!(known, "{f} is no command any more");
        }
    }
}
