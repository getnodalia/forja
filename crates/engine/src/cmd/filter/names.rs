// SPDX-License-Identifier: MIT OR Apache-2.0
//! Named filters, kept in `filters.json` in the settings folder (in memory where there is none).

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Node;
use crate::cmd::{bad, str_param};
use crate::{Result, Session};

#[cfg(not(target_arch = "wasm32"))]
const FILE: &str = "filters.json";
#[cfg(not(target_arch = "wasm32"))]
const MAX_FILE_BYTES: usize = 4 << 20;
const MAX_FILTERS: usize = 500;
const MAX_NAME: usize = 255;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Named {
    pub name: String,
    pub criteria: Value,
}

impl Named {
    /// The file is hand-editable, so what it holds is checked like any other input.
    fn valid(&self) -> bool {
        valid_name(&self.name) && Node::parse(&self.criteria).is_ok()
    }
}

/// The names for this run where there is no settings folder.
static MEMORY: Mutex<Vec<Named>> = Mutex::new(Vec::new());

fn valid_name(n: &str) -> bool {
    !n.trim().is_empty() && n.len() <= MAX_NAME && n != "?" && !n.chars().any(char::is_control)
}

#[cfg(not(target_arch = "wasm32"))]
fn path() -> Option<std::path::PathBuf> {
    crate::settings_dir::current().map(|d| d.join(FILE))
}

/// Every named filter. `Err`: the file is there but cannot be read, and must not be written over.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn all() -> std::result::Result<Vec<Named>, String> {
    let Some(path) = path() else { return Ok(memory()) };
    if !path.exists() {
        return Ok(Vec::new());
    }
    let why = |e: String| format!("the named filters cannot be read: {}: {e}", path.display());
    let bytes = crate::capped_read::read_capped(&path, MAX_FILE_BYTES).map_err(|e| why(e.to_string()))?;
    let list: Vec<Named> = serde_json::from_slice(&bytes).map_err(|e| why(e.to_string()))?;
    Ok(list.into_iter().filter(Named::valid).take(MAX_FILTERS).collect())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn all() -> std::result::Result<Vec<Named>, String> {
    Ok(memory())
}

fn memory() -> Vec<Named> {
    MEMORY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

fn store(list: Vec<Named>) -> std::result::Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = path() {
        let bytes = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        return crate::atomic_write::write_atomic(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()));
    }
    *MEMORY.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list;
    Ok(())
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The conditions of the filter called `name`.
pub(super) fn find(name: &str) -> std::result::Result<Value, String> {
    all()?.into_iter().find(|f| same(&f.name, name)).map(|f| f.criteria).ok_or_else(|| format!("There is no filter named \"{}\".", name.trim()))
}

pub(super) fn run_list(s: &mut Session, _p: &Value) -> Result<Value> {
    // An unreadable file still leaves the current filter usable, so it is said and not an error.
    let (filters, problem) = match all() {
        Ok(l) => (l, None),
        Err(m) => (Vec::new(), Some(m)),
    };
    Ok(json!({ "filters": filters, "current": s.last_used.filter, "problem": problem }))
}

pub(super) fn run_save(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "filter.save";
    let name = str_param(p, "name").map(str::trim).filter(|n| valid_name(n)).ok_or_else(|| bad(cmd, "`name` is a name of one line"))?;
    let criteria = p.get("criteria").cloned().or_else(|| s.last_used.filter.clone()).ok_or_else(|| bad(cmd, "`criteria` is required"))?;
    Node::parse(&criteria).map_err(|m| bad(cmd, m))?;
    let mut list = all().map_err(|m| bad(cmd, m))?;
    let named = Named { name: name.into(), criteria };
    list.retain(|f| !same(&f.name, name));
    if list.len() >= MAX_FILTERS {
        return Err(bad(cmd, format!("there are already {MAX_FILTERS} named filters")));
    }
    list.push(named);
    list.sort_by_key(|f| f.name.to_lowercase());
    store(list).map_err(|m| bad(cmd, m))?;
    Ok(json!({ "name": name }))
}

pub(super) fn run_delete(_s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "filter.delete";
    let name = str_param(p, "name").ok_or_else(|| bad(cmd, "`name` is required"))?;
    let mut list = all().map_err(|m| bad(cmd, m))?;
    let before = list.len();
    list.retain(|f| !same(&f.name, name));
    if list.len() == before {
        return Err(bad(cmd, format!("there is no filter named \"{}\"", name.trim())));
    }
    store(list).map_err(|m| bad(cmd, m))?;
    Ok(json!({ "deleted": name.trim() }))
}
