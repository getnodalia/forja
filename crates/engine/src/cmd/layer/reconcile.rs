//! New-layer reconciliation: the layers a drawing had when its baseline was taken are known, and
//! every layer added since (by hand, by a paste, an insert or a script) is unreconciled until
//! somebody accepts it. The baseline travels in the drawing.

use std::collections::{BTreeSet, HashSet};

use forja_doc::Drawing;
use serde_json::{Value, json};

use super::super::bad;
use super::super::qselect::wildcard;
use super::merge::{names_param, plural};
use crate::{Result, Session};

/// Header variable of the known layers, lower case, as a JSON list; empty without a baseline.
/// Files keep it in an XRECORD of the same name (`forja-io`).
const KEY: &str = "FORJA_LAYERBASELINE";

/// The layers known at the baseline (`None`: no baseline, so no layer counts as new).
pub(super) struct Known(Option<BTreeSet<String>>);

impl Known {
    pub(super) fn of(d: &Drawing) -> Known {
        Known(serde_json::from_str(&d.header.str(KEY, "")).ok())
    }
    pub(super) fn is_new(&self, layer: &str) -> bool {
        self.0.as_ref().is_some_and(|k| !k.contains(&layer.to_ascii_lowercase()))
    }
}

/// The names of the layers added since the baseline and not accepted yet.
pub fn unreconciled_layers(d: &Drawing) -> HashSet<String> {
    let known = Known::of(d);
    if known.0.is_none() {
        return HashSet::new();
    }
    d.layers.iter().filter(|l| known.is_new(&l.name)).map(|l| l.name.clone()).collect()
}

fn save(d: &mut Drawing, known: &BTreeSet<String>) {
    d.header.set_str(KEY, &serde_json::to_string(known).unwrap_or_default());
}

/// A renamed layer stays known, or new, under its new name.
pub(super) fn renamed(d: &mut Drawing, old: &str, new: &str) {
    if let Some(mut known) = Known::of(d).0 {
        if known.remove(&old.to_ascii_lowercase()) {
            known.insert(new.to_ascii_lowercase());
        } else {
            known.remove(&new.to_ascii_lowercase());
        }
        save(d, &known);
    }
}

/// Deleted layers are no longer known: made again, they are new.
pub(super) fn forget_deleted(d: &mut Drawing) {
    if let Some(mut known) = Known::of(d).0 {
        let before = known.len();
        known.retain(|n| d.layer(n).is_some());
        if known.len() != before {
            save(d, &known);
        }
    }
}

/// `layer.reconcile {names?}`: accept the named new layers (wildcards allowed), or all of them.
/// Without a baseline yet, the present layers become it.
pub(super) fn run_reconcile(s: &mut Session, p: &Value) -> Result<Value> {
    let pats = names_param(p, "names");
    let given = !matches!(p.get("names"), None | Some(Value::Null));
    if given && pats.is_empty() {
        return Err(bad("layer.reconcile", "`names` must be a list of layer names"));
    }
    let d = s.doc()?;
    let Some(mut known) = Known::of(d).0 else {
        let known: BTreeSet<String> = d.layers.iter().map(|l| l.name.to_ascii_lowercase()).collect();
        let msg = format!("{} taken as the baseline. Layers added from now on are unreconciled.", plural(known.len(), "layer"));
        save(s.doc_mut()?, &known);
        return Ok(json!({ "reconciled": [], "baseline": true, "message": msg }));
    };
    for pat in &pats {
        if !d.layers.iter().any(|l| wildcard(pat.trim(), &l.name)) {
            return Err(bad("layer.reconcile", format!("no layer matches `{}`", pat.trim())));
        }
    }
    let accepted: Vec<String> = d
        .layers
        .iter()
        .filter(|l| !known.contains(&l.name.to_ascii_lowercase()) && (!given || pats.iter().any(|pat| wildcard(pat.trim(), &l.name))))
        .map(|l| l.name.clone())
        .collect();
    let msg = if accepted.is_empty() { "No unreconciled layers.".to_string() } else { format!("{} reconciled.", plural(accepted.len(), "layer")) };
    if !accepted.is_empty() {
        known.extend(accepted.iter().map(|n| n.to_ascii_lowercase()));
        save(s.doc_mut()?, &known);
    }
    Ok(json!({ "reconciled": accepted, "baseline": false, "message": msg }))
}
