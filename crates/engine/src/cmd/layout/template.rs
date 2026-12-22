// SPDX-License-Identifier: MIT OR Apache-2.0
//! LAYOUT Template: layouts of a template drawing (`.dwt`, `.dwg` or `.dxf`) added to the open
//! one, with their page setups, paper space objects and what those use. A name the drawing has is
//! numbered; the file's model space is not read in.

use std::path::Path;

use forja_doc::{Drawing, EntityKind, Layout};
use forja_geom::Mat3;
use serde_json::{Value, json};

use super::super::blocks::{import_layouts, read_drawing};
use super::super::qselect::wildcard;
use super::super::{bad, str_param};
use super::viewports::next_viewport_id;
use crate::{EngineError, Result, Session};

const CMD: &str = "layout.template";

/// The most layouts one call adds.
const MAX_LAYOUTS: usize = 256;

/// The template at `path`, its errors under this command's name.
pub(super) fn read(path: &str) -> Result<Drawing> {
    // A name without extension also means the .dwt that LAYOUT SAveas writes for it.
    let dwt = format!("{path}.dwt");
    let bare = Path::new(path).extension().is_none();
    let path = if bare && Path::new(&dwt).is_file() { dwt.as_str() } else { path };
    read_drawing(path).map_err(|e| match e {
        EngineError::BadParams { msg, .. } => bad(CMD, msg),
        other => other,
    })
}

/// The patterns of `names` (`"a,b*"` or a list); everything when not given.
fn patterns(p: &Value) -> Result<Vec<String>> {
    let pats: Vec<String> = match p.get("names") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(t)) => t.split(',').take(MAX_LAYOUTS).map(|n| n.trim().to_string()).collect(),
        Some(Value::Array(a)) => a.iter().take(MAX_LAYOUTS).filter_map(Value::as_str).map(|n| n.trim().to_string()).collect(),
        Some(_) => return Err(bad(CMD, "`names` must be a text such as \"A1,A3*\" or a list of names")),
    };
    let pats: Vec<String> = pats.into_iter().filter(|n| !n.is_empty()).collect();
    Ok(if pats.is_empty() { vec!["*".into()] } else { pats })
}

/// (name in the file, name it takes here) for each layout of `src` the patterns match.
fn picks(d: &Drawing, src: &Drawing, pats: &[String]) -> Result<Vec<(String, String)>> {
    let mut from: Vec<&Layout> = src.layouts.iter().collect();
    from.sort_by_key(|l| l.tab_order);
    let mut taken: std::collections::BTreeSet<String> = d.layouts.iter().map(|l| l.name.to_ascii_lowercase()).collect();
    let mut out = Vec::new();
    for l in from.iter().filter(|l| pats.iter().any(|p| wildcard(p, &l.name))).take(MAX_LAYOUTS) {
        let base = super::name_form(CMD, &l.name)?;
        let free = |n: &String| !taken.contains(&n.to_ascii_lowercase());
        let name = std::iter::once(base.to_string())
            .chain((2..=10_000).map(|i| format!("{base} ({i})")))
            .find(free)
            .ok_or_else(|| bad(CMD, format!("too many layouts are called `{base}`")))?;
        let name = super::name_form(CMD, &name)?.to_string();
        taken.insert(name.to_ascii_lowercase());
        out.push((l.name.clone(), name));
    }
    if out.is_empty() {
        let has: Vec<&str> = from.iter().take(50).map(|l| l.name.as_str()).collect();
        return Err(bad(CMD, format!("no layout matches `{}` (the file has: {})", pats.join(","), has.join(", "))));
    }
    Ok(out)
}

/// Keep the imported sheet the size it was: paper units are millimetres or the drawing's.
fn keep_paper_size(layout: &mut Layout, from_mm: f64, to_mm: f64) {
    if (from_mm - to_mm).abs() < 1e-9 {
    } else if (from_mm - 1.0).abs() < 1e-9 {
        layout.page.paper_mm = true;
    } else {
        // Inches into a millimetre drawing: the paper objects are drawn in the new unit.
        let k = from_mm / to_mm;
        let m = Mat3::scale(k, k);
        let entities: Vec<_> = layout.entities.iter().map(|e| (**e).clone()).collect();
        layout.entities = Default::default();
        for mut e in entities {
            e.kind.transform(&m);
            layout.entities.push(e);
        }
        layout.view = layout.view.map(|(c, h)| (c * k, h * k));
        layout.limits = layout.limits.map(|(a, b)| (a * k, b * k));
    }
}

pub(super) fn run_template(s: &mut Session, p: &Value) -> Result<Value> {
    let path = str_param(p, "path").ok_or_else(|| bad(CMD, "`path` is required"))?;
    let pats = patterns(p)?;
    if s.doc()?.refedit.is_some() {
        return Err(bad(CMD, "A block reference is being edited in place: finish with REFCLOSE (Save or Discard) first."));
    }
    let src = read(path)?;
    let mut d = s.doc()?.clone();
    let picks = picks(&d, &src, &pats)?;
    let mut viewport = next_viewport_id(&d);
    import_layouts(&mut d, &src, &picks);
    for (from, to) in &picks {
        let Some(from_mm) = src.layout(from).map(|l| forja_render::paper::page_unit_mm(&src, &l.page)) else { continue };
        let Some(to_mm) = d.layout(to).map(|l| forja_render::paper::page_unit_mm(&d, &l.page)) else { continue };
        let Some(layout) = d.layouts.iter_mut().find(|l| l.name == *to) else { continue };
        keep_paper_size(layout, from_mm, to_mm);
        let entities: Vec<_> = layout.entities.iter().map(|e| (**e).clone()).collect();
        layout.entities = Default::default();
        for mut e in entities {
            // Viewport ids are the drawing's: 1 is a layout's own sheet view.
            if let EntityKind::Viewport(v) = &mut e.kind
                && v.id != 1
            {
                v.id = viewport;
                viewport = viewport.saturating_add(1);
            }
            layout.entities.push(e);
        }
    }
    *s.doc_mut()? = d;
    s.touch();
    Ok(json!({ "layouts": picks.iter().map(|(_, to)| to).collect::<Vec<_>>(), "path": path }))
}
