//! The tools as JSON, for the ways in that speak it: the control channel and `forja-cli mcp`.

use nodalia_assistant::{Host, Lang, ToolSpec};
use serde_json::{Value, json};

use crate::Cad;

fn listed(t: &ToolSpec) -> Value {
    json!({"name": t.name, "description": t.description, "inputSchema": t.schema, "readOnly": t.read_only, "pictures": t.visual})
}

/// Every tool: name, description, input schema, whether it only reads and whether it answers
/// with pictures.
pub fn tools_json(host: &dyn Host) -> Value {
    host.tools().iter().map(listed).collect()
}

/// [`tools_json`] without a drawing: the tools are the same for all.
pub fn all_tools_json() -> Value {
    tools_json(&Cad::new(&mut forja_engine::Session::empty(), Lang::English))
}

/// What an agent must know about Forja before using the tools.
pub fn guide() -> &'static str {
    crate::guide::GUIDE
}

/// Runs `{tool, input?}`: `{value, images: [{mediaType, data}]}`, the pictures in base64.
pub fn call_json(host: &mut dyn Host, params: &Value) -> Result<Value, String> {
    let tool = params.get("tool").and_then(Value::as_str).ok_or("missing `tool`")?;
    let input = match params.get("input") {
        None | Some(Value::Null) => json!({}),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return Err("`input` must be an object".into()),
    };
    if !host.tools().iter().any(|t| t.name == tool) {
        return Err(format!("there is no tool called `{tool}`; `agent.tools` lists them"));
    }
    let out = host.call_rich(tool, &input)?;
    let images: Vec<Value> = out.images.iter().map(|i| json!({"mediaType": i.media_type, "data": i.data})).collect();
    Ok(json!({"value": out.value, "images": images}))
}
