//! LAYTRANS, LAYWALK and LAYVPI: translate layers to a standard, walk through layers one set at
//! a time, and isolate a layer in the active viewport.
//!
//! All three are plain JSON commands. LAYTRANS takes the translation as data (there is no
//! translator dialog and no DWS file reader), LAYWALK and LAYVPI also have a short typed form.

use forja_doc::Layer;
use serde_json::{Map, Value, json};

use super::super::qselect::wildcard;
use super::super::{bad, find_command, str_param};
use super::merge::{merge_into, names_param, plural, quoted, resolve_sources, xref_layer};
use super::{apply, loaded_linetype, obj_layers, prev_push, valid_name};
use crate::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};

// ---------------- LAYTRANS ----------------

/// `map` as `[(from, to)]`: an object `{"Old": "New"}` or a list of `{from, to}`.
fn pairs(p: &Value) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    match p.get("map") {
        Some(Value::Object(m)) => {
            for (k, v) in m.iter().take(10_000) {
                let to = v.as_str().ok_or_else(|| bad("laytrans", format!("the new name of layer `{k}` must be text")))?;
                out.push((k.clone(), to.trim().to_string()));
            }
        }
        Some(Value::Array(a)) => {
            for e in a.iter().take(10_000) {
                let (Some(from), Some(to)) = (str_param(e, "from"), str_param(e, "to")) else {
                    return Err(bad("laytrans", "every `map` entry needs `from` and `to`"));
                };
                out.push((from.trim().to_string(), to.trim().to_string()));
            }
        }
        _ => {}
    }
    if out.is_empty() {
        return Err(bad("laytrans", "`map` is required: {\"Old layer\": \"Standard layer\", ...}"));
    }
    Ok(out)
}

/// The standard's layer definitions: `standard: [{name, color?, linetype?, lineweight?, ...}]`.
fn standards(p: &Value) -> Result<Vec<(String, Value)>> {
    let mut out = Vec::new();
    for e in p.get("standard").and_then(Value::as_array).into_iter().flatten().take(10_000) {
        let name = str_param(e, "name").map(str::trim).ok_or_else(|| bad("laytrans", "every `standard` layer needs a `name`"))?;
        out.push((name.to_string(), e.clone()));
    }
    Ok(out)
}

/// `laytrans {map, standard?}`: rename and restyle layers to a standard. Each `map` entry sends
/// one layer's objects to the target layer and deletes the old layer (layers that map to the same
/// name merge). A target that is in `standard` takes that definition's properties, also when it
/// already exists; a target the standard does not define and the drawing lacks is created with the
/// old layer's properties, so it is a plain rename. Mapping a layer to itself only restyles it.
pub(super) fn run_laytrans(s: &mut Session, p: &Value) -> Result<Value> {
    let map = pairs(p)?;
    let std = standards(p)?;
    let d = s.doc()?;

    // Validate everything before the drawing changes.
    let mut plan: Vec<(String, String, Option<Value>)> = Vec::new(); // (from as drawn, to, standard)
    for (from, to) in &map {
        let l = d.layer(from).ok_or_else(|| bad("laytrans", format!("no layer `{from}`")))?;
        if !valid_name(to) {
            return Err(bad("laytrans", format!("`{to}` is not a valid layer name")));
        }
        if xref_layer(to) {
            return Err(bad("laytrans", format!("cannot translate into xref-dependent layer \"{to}\"")));
        }
        let target = d.layer(to).map_or_else(|| to.clone(), |t| t.name.clone());
        let def = std.iter().find(|(n, _)| n.eq_ignore_ascii_case(&target)).map(|(_, v)| v.clone());
        if let Some(v) = &def {
            let mut probe = Layer::new(&target);
            apply(&mut probe, v)?;
            loaded_linetype(d, "laytrans", v)?;
        }
        if plan.iter().any(|(f, _, _)| f.eq_ignore_ascii_case(&l.name)) {
            return Err(bad("laytrans", format!("layer `{}` is mapped twice", l.name)));
        }
        plan.push((l.name.clone(), target, def));
    }
    for (from, to, _) in &plan {
        if !from.eq_ignore_ascii_case(to) {
            // The layer goes away, so it must be a legal source and no other entry may use it as a target.
            resolve_sources(d, "laytrans", std::slice::from_ref(from), false)?;
            if plan.iter().any(|(f, t, _)| !f.eq_ignore_ascii_case(t) && t.eq_ignore_ascii_case(from)) {
                return Err(bad("laytrans", format!("layer `{from}` is both translated away and used as a target")));
            }
        }
    }

    let d = s.doc_mut()?;
    prev_push(d);
    let (mut created, mut restyled, mut moved) = (Vec::<String>::new(), Vec::<String>::new(), 0usize);
    let mut done = Vec::new();
    for (from, to, def) in &plan {
        let same = from.eq_ignore_ascii_case(to);
        if !same && d.layer(to).is_none() {
            let mut l = d.layer(from).cloned().unwrap_or_else(|| Layer::new(to));
            l.name = to.clone();
            d.layers.push(l);
            created.push(to.clone());
        }
        if let Some(v) = def {
            let lt = loaded_linetype(d, "laytrans", v)?;
            if let Some(l) = d.layer_mut(to) {
                apply(l, v)?;
                if let Some(lt) = lt {
                    l.linetype = lt;
                }
            }
            if !restyled.iter().any(|n| n.eq_ignore_ascii_case(to)) {
                restyled.push(to.clone());
            }
        }
        let n = if same { 0 } else { merge_into(d, std::slice::from_ref(from), to).0 };
        moved += n;
        done.push(json!({ "from": from, "to": to, "moved": n }));
    }
    let msg = format!("Translated {} ({} moved).", plural(plan.len(), "layer"), plural(moved, "object"));
    Ok(json!({ "translated": done, "created": created, "restyled": restyled, "moved": moved, "message": msg }))
}

// ---------------- LAYWALK ----------------

const WALK_KEY: &str = "FORJA_LAYWALK";

/// Layers matching `names` (or a comma-separated `pattern`), wildcards allowed, in drawing order.
fn walk_matches(s: &Session, p: &Value) -> Result<Vec<String>> {
    let mut pats = names_param(p, "names");
    if let Some(list) = str_param(p, "pattern") {
        pats.extend(list.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).take(1000));
    }
    if pats.is_empty() {
        return Err(bad("laywalk", "`names` (layer names or wildcards) or `restore: true` is required"));
    }
    let d = s.doc()?;
    let out: Vec<String> = d.layers.iter().filter(|l| pats.iter().any(|pat| wildcard(pat.trim(), &l.name))).map(|l| l.name.clone()).collect();
    if out.is_empty() {
        return Err(bad("laywalk", format!("no layer matches {}", pats.join(", "))));
    }
    Ok(out)
}

/// `laywalk {names | pattern}`: show only the matching layers (every other layer is turned off);
/// `laywalk {restore: true}` puts the layers back as they were before the first walk step.
pub(super) fn run_laywalk(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("restore").and_then(Value::as_bool) == Some(true) {
        let d = s.doc_mut()?;
        let snap = d.header.str(WALK_KEY, "");
        let layers: Vec<Layer> = serde_json::from_str(&snap).map_err(|_| bad("laywalk", "No layer walk to restore."))?;
        // Layers added or deleted while walking keep their present state; the walked ones return.
        for old in layers {
            if let Some(l) = d.layer_mut(&old.name) {
                l.on = old.on;
            }
        }
        d.header.set_str(WALK_KEY, "");
        return Ok(json!({ "message": "Layers are back as they were before LAYWALK." }));
    }
    let shown = walk_matches(s, p)?;
    let d = s.doc_mut()?;
    if d.header.str(WALK_KEY, "").is_empty() {
        let snap = serde_json::to_string(&d.layers).unwrap_or_default();
        d.header.set_str(WALK_KEY, &snap);
    }
    let mut hidden = 0usize;
    let mut frozen = Vec::new();
    for l in &mut d.layers {
        if shown.iter().any(|n| n.eq_ignore_ascii_case(&l.name)) {
            l.on = true;
            if l.frozen {
                frozen.push(l.name.clone());
            }
        } else if l.on {
            l.on = false;
            hidden += 1;
        }
    }
    let mut msg = format!("Showing {} ({hidden} turned off).", quoted(&shown));
    if !frozen.is_empty() {
        msg.push_str(&format!("\nStill frozen: {}.", frozen.join(", ")));
    }
    Ok(json!({ "shown": shown, "turnedOff": hidden, "frozen": frozen, "message": msg }))
}

/// Typed LAYWALK: names or wildcards, or Restore, until Enter.
pub(super) struct WalkM;

const NAME: Accept = Accept { number: true, ..Accept::TEXT };

impl Interactive for WalkM {
    fn name(&self) -> &'static str {
        "LAYWALK"
    }
    fn begin(&mut self, _s: &mut Session) -> Result<Step> {
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter layer name or wildcard to show", NAME).kw(&["Restore"])
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let result = match i {
            Input::Keyword(k) if k == "Restore" => run_laywalk(s, &json!({ "restore": true })).map(|v| (v, true)),
            Input::Text(t) if !t.trim().is_empty() => run_laywalk(s, &json!({ "pattern": t.trim() })).map(|v| (v, false)),
            Input::Enter => return Ok(Step::Done),
            _ => return Ok(Step::Continue),
        };
        match result {
            Ok((v, restored)) => {
                if let Some(m) = v.get("message").and_then(Value::as_str) {
                    s.echo(m);
                }
                Ok(if restored { Step::Done } else { Step::Continue })
            }
            Err(EngineError::BadParams { msg, .. }) => Err(EngineError::Other(msg)),
            Err(e) => Err(e),
        }
    }
}

// ---------------- LAYVPI ----------------

/// `layvpi {handles?, layers?, viewport?}`: in a layout viewport (the active one, or `viewport`),
/// freeze every layer except those of the selected objects (or the named `layers`).
pub(super) fn run_layvpi(s: &mut Session, p: &Value) -> Result<Value> {
    let vp = match str_param(p, "viewport") {
        Some(h) => h.to_string(),
        None => s
            .state()?
            .active_viewport()
            .map(|(h, _)| h.hex())
            .ok_or_else(|| bad("layvpi", "make a layout viewport active (double-click inside it) or pass `viewport`"))?,
    };
    let keep = if p.get("layers").is_some() {
        let d = s.doc()?;
        names_param(p, "layers")
            .iter()
            .map(|n| d.layer(n.trim()).map(|l| l.name.clone()).ok_or_else(|| bad("layvpi", format!("no layer `{}`", n.trim()))))
            .collect::<Result<Vec<_>>>()?
    } else {
        obj_layers(s, p)?
    };
    if keep.is_empty() {
        return Err(bad("layvpi", "select objects on the layers to isolate"));
    }
    let d = s.doc()?;
    let current = d.header.str("CLAYER", "0");
    let freeze: Vec<String> = d
        .layers
        .iter()
        .filter(|l| !keep.iter().any(|k| k.eq_ignore_ascii_case(&l.name)) && !l.name.eq_ignore_ascii_case(&current))
        .map(|l| l.name.clone())
        .collect();
    let spec = find_command("viewport.set").ok_or_else(|| EngineError::UnknownCommand("viewport.set".into()))?;
    let mut set = Map::new();
    set.insert("handles".into(), json!([vp]));
    set.insert("freeze".into(), json!(freeze));
    set.insert("thaw".into(), json!(keep));
    (spec.run)(s, &Value::Object(set))?;
    let msg = format!("Isolated {} in the viewport ({} frozen there).", quoted(&keep), freeze.len());
    Ok(json!({ "isolated": keep, "frozen": freeze, "message": msg }))
}
