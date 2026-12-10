// SPDX-License-Identifier: MIT OR Apache-2.0
//! SAVEVERIFIED: save the drawing, read the file back from where it was written and compare it
//! with the drawing in memory, so that "saved" means "saved without losing anything" and not only
//! "some bytes were written". The save is the normal one (SAVEAS with a path, QSAVE without), with
//! everything it reports; the verification is added to its answer.

use forja_doc::Drawing;
use serde_json::{Value, json};

use super::super::{CommandSpec, bad, bool_or, str_param};
use super::{is_drawing_file, run_qsave_reporting, run_saveas_reporting, verifier};
use crate::{Result, Session};

pub(super) fn spec() -> CommandSpec {
    CommandSpec::new("saveverified", "Save and Verify", run)
        .params(
            "{path?, version?, binary?, portableFonts?, strict?: bool} → {path, bytes, verified, differences, lost, added, changed, entities, list, \
             notSaved?}: saves, reads the file back and compares it with the drawing; `strict` makes any difference an error",
        )
        .noundo()
}

/// Objects in every space and block of `d`.
fn entity_count(d: &Drawing) -> usize {
    std::iter::once(&d.model)
        .chain(d.layouts.iter().map(|l| &l.entities))
        .chain(d.blocks.values().map(|b| &b.entities))
        .fold(0usize, |n, s| n.saturating_add(s.len()))
}

/// The bytes of the file now at `path`: from disk natively. The web has no file to read back.
fn read_back(path: &str) -> Result<Vec<u8>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::capped_read::read_capped(std::path::Path::new(path), super::MAX_DRAWING_BYTES)
            .map_err(|e| bad("saveverified", format!("the file was saved but cannot be read back from {path}: {e}")))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        Err(bad("saveverified", "the browser hands the file to a download: there is nothing to read back here"))
    }
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let (Some(read), Some(compare)) = (super::io().map(|h| h.read), verifier()) else {
        return Err(bad("saveverified", "file formats are not available in this build"));
    };
    let target = str_param(p, "path").map(str::to_string).or_else(|| s.state().ok().and_then(|st| st.path.clone()));
    if !target.as_deref().is_some_and(is_drawing_file) {
        return Err(bad(
            "saveverified",
            if target.is_none() {
                "the drawing has no file name yet: give a `path`"
            } else {
                "only a DXF or DWG file can be verified; use SAVEAS for images and PDF"
            },
        ));
    }
    let strict = bool_or(p, "strict", false);
    // The drawing as it is saved: the host drawing while the Block Editor is open.
    let before = s.state()?.drawing().clone();
    let mut r = if str_param(p, "path").is_some() { run_saveas_reporting(s, p)? } else { run_qsave_reporting(s, p)? };
    let path = r.get("path").and_then(Value::as_str).unwrap_or_default().to_string();
    let bytes = read_back(&path)?;
    let after = read(&bytes, &path).map_err(|e| bad("saveverified", format!("the file was saved to {path} but does not read back: {e}")))?;
    let report = compare(&before, &after);
    let n = |k: &str| report.get(k).and_then(Value::as_u64).unwrap_or(0);
    // What the file gained is not a loss: only lost, changed and uncounted differences fail it.
    let differences = n("lost") + n("changed") + n("omitted");
    let verified = differences == 0;
    if let Some(o) = r.as_object_mut() {
        o.insert("verified".into(), json!(verified));
        o.insert("differences".into(), json!(differences));
        o.insert("entities".into(), json!(entity_count(&before)));
        o.insert("readBack".into(), json!(bytes.len()));
        for k in ["lost", "added", "changed", "defaults", "omitted", "list"] {
            o.insert(k.into(), report.get(k).cloned().unwrap_or(Value::Null));
        }
    }
    if verified {
        s.echo(format!("Saved to {path} and read back: nothing lost ({} objects).", entity_count(&before)));
    } else {
        let first = report
            .get("list")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .take(3)
                    .filter_map(|d| Some(format!("{}: {}", d.get("place")?.as_str()?, d.get("detail")?.as_str()?)))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        let msg = format!(
            "Saved to {path}, but reading it back shows {differences} difference(s): {} lost, {} added, {} changed. {first}",
            n("lost"),
            n("added"),
            n("changed")
        );
        s.echo(msg.clone());
        if strict {
            return Err(bad("saveverified", msg));
        }
    }
    Ok(r)
}
