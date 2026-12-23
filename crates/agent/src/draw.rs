//! `draw`: many objects in one call, each on its layer.
//!
//! An item is an object as a person thinks of it (a line, a rectangle, a dimension, a wall) with
//! the layer it goes on. Later items reach earlier ones by the name they were given: a hatch
//! fills `"@plate"`, a radius dimension measures `"@hole"`.

use std::collections::HashMap;

use forja_doc::Handle;
use nodalia_assistant::commands::Commands;
use serde_json::{Map, Value, json};

use crate::Cad;
use crate::args;

/// Most items in one call.
pub const MAX_ITEMS: usize = 500;
/// How deep an item's values are searched for names.
const MAX_DEPTH: usize = 8;

/// The words an item's `type` takes besides command ids.
const KINDS: &[(&str, &str)] = &[
    ("polyline", "pline"),
    ("rectangle", "rectang"),
    ("rect", "rectang"),
    ("note", "mtext"),
    ("dimension", "dimlinear"),
    ("aligned_dimension", "dimaligned"),
    ("radius", "dimradius"),
    ("diameter", "dimdiameter"),
    ("angle", "dimangular"),
    ("leader", "mleader"),
    ("block", "insert"),
    ("center_mark", "centermark"),
    ("door", "opening"),
    ("window", "opening"),
];

/// What an item says about itself rather than about its shape.
const COMMON: [&str; 6] = ["type", "id", "layer", "color", "linetype", "lineweight"];

fn command(kind: &str) -> &str {
    KINDS.iter().find(|(k, _)| k.eq_ignore_ascii_case(kind)).map_or(kind, |(_, id)| id)
}

/// `v` with each `"@name"` replaced by the handle of the item called so; in a list, by all of its
/// handles.
fn resolve(v: &Value, names: &HashMap<String, Vec<String>>, depth: usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err("the values are nested too deeply".into());
    }
    let find = |s: &str| -> Result<Option<&Vec<String>>, String> {
        let Some(name) = s.strip_prefix('@') else { return Ok(None) };
        names.get(name).map(Some).ok_or_else(|| format!("no earlier item is called `{name}`"))
    };
    Ok(match v {
        Value::String(s) => match find(s)? {
            Some(h) => json!(h.first().ok_or_else(|| format!("`{s}` drew nothing"))?),
            None => v.clone(),
        },
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for x in a {
                match x.as_str().map(find).transpose()?.flatten() {
                    Some(h) => out.extend(h.iter().map(|h| json!(h))),
                    None => out.push(resolve(x, names, depth + 1)?),
                }
            }
            Value::Array(out)
        }
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, x) in o {
                // Words are words: only what points at objects is a name.
                let text = matches!(k.as_str(), "text" | "cells" | "title" | "header" | "attribs");
                out.insert(k.clone(), if text { x.clone() } else { resolve(x, names, depth + 1)? });
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

impl Cad<'_> {
    pub(crate) fn draw(&mut self, input: &Value) -> Result<Value, String> {
        let items = input.get("items").and_then(Value::as_array).filter(|a| !a.is_empty()).ok_or("`items` is missing; give a list of objects")?;
        if items.len() > MAX_ITEMS {
            return Err(format!("{} items are too many for one call; the most is {MAX_ITEMS}", items.len()));
        }
        let default = args::text(input, "layer")?;
        let was = self.current_layer()?;
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        let mut made = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let handles = self.item(item, default, &names).map_err(|e| {
                let kind = item.get("type").and_then(Value::as_str).unwrap_or("?");
                format!("Item {} ({kind}): {e}", i + 1)
            })?;
            if let Some(id) = args::text(item, "id")? {
                names.insert(id.into(), handles.clone());
            }
            made.push(handles);
        }
        self.switch_layer(&was)?;
        let named: Map<String, Value> = names.into_iter().map(|(k, v)| (k, json!(v))).collect();
        let total: usize = made.iter().map(Vec::len).sum();
        let mut out = json!({"drawn": items.len(), "objects": total, "named": named});
        // The handles of what has no name fit in the answer only while they are few.
        if items.len() <= 60 {
            out["handles"] = json!(made);
        }
        Ok(out)
    }

    fn item(&mut self, item: &Value, default: Option<&str>, names: &HashMap<String, Vec<String>>) -> Result<Vec<String>, String> {
        let o = item.as_object().ok_or("an item must be an object with a `type`")?;
        let kind = args::text(item, "type")?.ok_or("`type` is missing")?;
        let id = command(kind);
        let mut params = Map::new();
        for (k, v) in o.iter().filter(|(k, _)| !COMMON.contains(&k.as_str())) {
            params.insert(k.clone(), v.clone());
        }
        if id == "opening" && kind != "opening" {
            params.insert("type".into(), json!(kind.to_ascii_lowercase()));
        }
        let params = resolve(&Value::Object(params), names, 0)?;
        let layer = args::text(item, "layer")?.or(default);
        if let Some(l) = layer {
            self.switch_layer(l)?;
        }
        let seed = self.session.doc().map_err(|e| e.to_string())?.handseed;
        // Building elements choose their own layer unless told.
        let own_layer = forja_engine::find_command(id).is_some_and(|c| c.params.contains("layer?: default"));
        let params = match (own_layer, layer, params) {
            (true, Some(l), Value::Object(mut p)) => {
                p.insert("layer".into(), json!(l));
                Value::Object(p)
            }
            (_, _, p) => p,
        };
        let result = Commands::run(self, id, &params)?;
        let handles = self.drawn_since(seed, &result)?;
        let mut look = Map::new();
        for k in ["color", "linetype", "lineweight"] {
            if let Some(v) = o.get(k).filter(|v| !v.is_null()) {
                look.insert(k.into(), v.clone());
            }
        }
        if !look.is_empty() && !handles.is_empty() {
            look.insert("handles".into(), json!(handles));
            self.exec("properties.set", &Value::Object(look))?;
        }
        Ok(handles)
    }

    /// The objects made since the drawing's next handle was `seed`, or those the command names.
    fn drawn_since(&mut self, seed: u64, result: &Value) -> Result<Vec<String>, String> {
        let st = self.session.state().map_err(|e| e.to_string())?;
        let next = st.doc.handseed;
        let store = st.doc.space(&st.space).ok_or("the drawing has no such space")?;
        let new: Vec<String> =
            (seed..next.min(seed.saturating_add(100_000))).map(Handle).filter(|h| store.get(*h).is_some()).map(Handle::hex).collect();
        if !new.is_empty() {
            return Ok(new);
        }
        let named = result.get("handles").and_then(Value::as_array).cloned().or_else(|| result.get("handle").map(|h| vec![h.clone()]));
        Ok(named.unwrap_or_default().iter().filter_map(Value::as_str).map(str::to_string).collect())
    }

    pub(crate) fn current_layer(&self) -> Result<String, String> {
        Ok(self.session.doc().map_err(|e| e.to_string())?.header.str("CLAYER", "0"))
    }

    /// Makes `name` the current layer, saying which there are when it is not one.
    pub(crate) fn switch_layer(&mut self, name: &str) -> Result<(), String> {
        let d = self.session.doc().map_err(|e| e.to_string())?;
        if d.header.str("CLAYER", "0").eq_ignore_ascii_case(name) {
            return Ok(());
        }
        if d.layer(name).is_none() {
            let known: Vec<&str> = d.layers.iter().take(40).map(|l| l.name.as_str()).collect();
            return Err(format!("there is no layer `{name}`: make it with set_up_drawing, or use one of {}", known.join(", ")));
        }
        self.exec("layer.current", &json!({"name": name})).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stand_for_handles_and_words_stay() {
        let names = HashMap::from([("plate".to_string(), vec!["2F".to_string(), "30".to_string()])]);
        let v = json!({"handle": "@plate", "handles": ["@plate", "31"], "text": "@plate"});
        assert_eq!(resolve(&v, &names, 0), Ok(json!({"handle": "2F", "handles": ["2F", "30", "31"], "text": "@plate"})));
        assert!(resolve(&json!(["@other"]), &names, 0).is_err_and(|e| e.contains("other")));
    }

    #[test]
    fn every_kind_is_a_command() {
        for (_, id) in KINDS {
            assert!(forja_engine::find_command(id).is_some(), "{id}");
        }
    }
}
