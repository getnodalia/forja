//! Reading the drawing: its objects as data, and the drawing itself as a picture.

use forja_doc::Space;
use forja_engine::render_look::RenderLook;
use forja_render::raster::View;
use nodalia_assistant::{Image, ToolOutput};
use serde_json::{Value, json};

use crate::Cad;
use crate::args;

/// The picture's longest side, in pixels: what it is by default and at most.
const PICTURE: u64 = 1400;
const LARGEST: u64 = 2000;
/// Most objects one answer lists.
const MAX_OBJECTS: u64 = 200;

impl Cad<'_> {
    pub(crate) fn read_objects(&mut self, input: &Value) -> Result<Value, String> {
        let command = match args::text(input, "what")? {
            None | Some("objects") => "entities",
            Some("texts") => "texts",
            Some("shapes") => "shapes",
            Some(_) => return Err("`what` must be objects, texts or shapes".into()),
        };
        let mut p = json!({"limit": input.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, MAX_OBJECTS)});
        for key in ["type", "layer", "contains", "offset", "crossing", "selected"] {
            if let Some(v) = input.get(key).filter(|v| !v.is_null()) {
                p[key] = v.clone();
            }
        }
        if let Some(w) = args::window(input, "window")? {
            p["window"] = json!([[w.min.x, w.min.y], [w.max.x, w.max.y]]);
        }
        self.exec(command, &p)
    }

    /// Draws the drawing, a part of it or a sheet, dark on white as it prints.
    pub(crate) fn view(&mut self, input: &Value) -> Result<ToolOutput, String> {
        let window = args::window(input, "window")?;
        let side = input.get("size").and_then(Value::as_u64).unwrap_or(PICTURE).clamp(200, LARGEST) as u32;
        let transparency = self.session.settings.transparency_display;
        let st = self.session.state().map_err(|e| e.to_string())?;
        let space = match args::text(input, "sheet")? {
            Some(name) => {
                let names: Vec<&str> = st.doc.layouts.iter().map(|l| l.name.as_str()).collect();
                let found = st.doc.layout(name).ok_or_else(|| format!("there is no sheet `{name}`: there are {}", names.join(", ")))?;
                Space::Paper(found.name.clone())
            }
            None => Space::Model,
        };
        let look = RenderLook::from_params(&st.doc, &json!({"background": "white"}))?;
        let opts = forja_render::Options { view: window, transparency, plot_style_table: look.plot_style_table.clone(), ..Default::default() };
        let list = forja_render::build_plot(&st.doc, &space, &opts);
        let bounds = window.unwrap_or_else(|| list.sheet.map_or(list.bounds, |s| s.bounds()));
        if bounds.is_empty() {
            return Err("there is nothing drawn yet".into());
        }
        // As wide or as tall as what it shows, up to four times.
        let aspect = (bounds.width().max(1e-9) / bounds.height().max(1e-9)).clamp(0.25, 4.0);
        let (w, h) = if aspect >= 1.0 { (side, (f64::from(side) / aspect) as u32) } else { ((f64::from(side) * aspect) as u32, side) };
        let margin = if window.is_some() { 0.0 } else { 0.04 };
        let view = View::fit(&bounds, w, h, margin);
        let png = forja_render::raster::render_png(&list, &view, &look.raster()).ok_or("the picture could not be drawn")?;
        let shown = view.world_bounds();
        let value = json!({
            "shows": [[shown.min.x, shown.min.y], [shown.max.x, shown.max.y]],
            "unitsPerPixel": 1.0 / view.scale,
            "truncated": list.truncated,
        });
        Ok(ToolOutput { value, images: vec![Image::png(&png)] })
    }
}
