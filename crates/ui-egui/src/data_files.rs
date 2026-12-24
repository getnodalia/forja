// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Civil, BIM and mesh exchange commands (`ptsin`, `landxmlin`, `objin`, `stlin`, `ifcin` and
//! their `…out` twins, and the `qto` and `budget` reports) from a menu or the command line: each asks for a file with the host's file dialog, then
//! runs the engine command on it. Calls with parameters (scripts, the control channel, MCP) never
//! get here and never open a dialog.

use serde_json::{Value, json};

use crate::{CadApp, Pick};

/// What the dialog asks for: opening a file or saving one with this extension.
enum Ask {
    Open,
    Save(&'static str),
}

fn ask(id: &str) -> Option<Ask> {
    Some(match id {
        "ptsin" | "landxmlin" | "objin" | "stlin" | "ifcin" => Ask::Open,
        "ifcout" => Ask::Save("ifc"),
        "ptsout" | "qto" | "budget" => Ask::Save("csv"),
        "landxmlout" => Ask::Save("xml"),
        "objout" => Ask::Save("obj"),
        "stlout" => Ask::Save("stl"),
        _ => return None,
    })
}

/// Handle a menu or typed exchange command without parameters. `None` where `id` is not one, or
/// the host has no file dialog (the engine command then reports what it needs).
pub fn route(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !params.is_null() {
        return None;
    }
    let id = forja_engine::cmd::resolve_alias(id);
    let pick = match ask(&id)? {
        Ask::Open => Pick::Open,
        Ask::Save(ext) => {
            let title = app.session.state().map(|s| s.title.clone()).unwrap_or_default();
            let stem = std::path::Path::new(&title).file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty());
            Pick::Save(format!("{}.{ext}", stem.unwrap_or_else(|| "Drawing".into())))
        }
    };
    app.pick_then(pick, move |app, path| {
        // A large IFC takes seconds to read, so it is read off the window's thread.
        #[cfg(not(target_arch = "wasm32"))]
        if id == "ifcin" {
            return app.import_ifc(path);
        }
        app.run(&id, json!({ "path": path }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;
    use forja_engine::Session;
    use std::{cell::RefCell, rc::Rc};

    fn app_asking(log: Rc<RefCell<Vec<Pick>>>) -> CadApp {
        let services = Services {
            pick_open: Some(Box::new(move || None)),
            pick_save: Some(Box::new(|_: &str| None)),
            start_pick: Some(Box::new(move |pick, _| log.borrow_mut().push(pick))),
            ..Services::default()
        };
        CadApp::new(Session::new(), services)
    }

    #[test]
    fn imports_ask_for_a_file_and_exports_suggest_a_name() {
        let log = Rc::default();
        let mut app = app_asking(Rc::clone(&log));
        for id in ["ptsin", "landxmlin", "objin", "stlin", "surveyin", "ifcin"] {
            assert!(route(&mut app, id, &Value::Null).is_some(), "{id}");
            app.pending_pick = None;
        }
        for id in ["ptsout", "landxmlout", "objout", "stlout", "ifcout", "qto"] {
            assert!(route(&mut app, id, &Value::Null).is_some(), "{id}");
            app.pending_pick = None;
        }
        let asked = log.borrow();
        assert_eq!(asked.iter().filter(|p| **p == Pick::Open).count(), 6);
        let saves: Vec<&Pick> = asked.iter().filter(|p| **p != Pick::Open).collect();
        assert_eq!(saves.len(), 6);
        assert!(saves.iter().any(|p| matches!(p, Pick::Save(n) if n == "Drawing1.csv")), "{saves:?}");
    }

    #[test]
    fn calls_with_parameters_and_other_commands_are_left_alone() {
        let mut app = app_asking(Rc::default());
        assert!(route(&mut app, "ptsin", &json!({ "path": "p.csv" })).is_none());
        assert!(route(&mut app, "line", &Value::Null).is_none());
        let mut bare = CadApp::new(Session::new(), Services::default());
        assert!(route(&mut bare, "ptsin", &Value::Null).is_none(), "no dialog without a host picker");
    }
}
