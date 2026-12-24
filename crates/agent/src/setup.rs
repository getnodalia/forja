//! Starting a drawing: its units, the scale it will be printed at and what follows from it (text,
//! dimension and linetype sizes), and its layers.

use forja_doc::Drawing;
use serde_json::{Value, json};

use crate::Cad;
use crate::args;

/// Units by the name an agent uses: `$INSUNITS`, millimetres in one, decimals of a dimension.
const UNITS: [(&str, i64, f64, u8); 5] = [("mm", 4, 1.0, 0), ("cm", 5, 10.0, 1), ("m", 6, 1000.0, 2), ("in", 1, 25.4, 2), ("ft", 2, 304.8, 2)];

/// Sizes on paper, in millimetres (ISO 3098 lettering, ISO 129 dimensions).
const NOTE: f64 = 2.5;
const LABEL: f64 = 3.5;
const HEADING: f64 = 5.0;
/// A linetype unit (a dash of `HIDDEN` is a quarter of one) on paper.
const LINETYPE: f64 = 0.25;

/// Most layers one call makes.
const MAX_LAYERS: usize = 100;

pub fn unit_name(insunits: i64) -> &'static str {
    UNITS.iter().find(|u| u.1 == insunits).map_or("unitless", |u| u.0)
}

/// Millimetres in one drawing unit; a drawing that does not say is taken as millimetres.
pub fn unit_mm(d: &Drawing) -> f64 {
    let code = d.header.i64("INSUNITS", 0);
    UNITS.iter().find(|u| u.1 == code).map_or(1.0, |u| u.2)
}

impl Cad<'_> {
    /// A blank drawing in front. The one that is open is used when nothing was ever drawn in it.
    pub(crate) fn new_drawing(&mut self, input: &Value) -> Result<Value, String> {
        let metric = !matches!(args::text(input, "units")?, Some("in" | "ft"));
        let blank = self.session.state().is_ok_and(|s| s.path.is_none() && s.doc.entity_count() == 0 && s.undo.is_empty());
        if blank {
            let is_metric = self.session.doc().is_ok_and(|d| d.header.i64("MEASUREMENT", 0) == 1);
            if is_metric == metric {
                return Ok(json!({"title": self.session.state().map_err(|e| e.to_string())?.title, "note": "The open drawing was already blank."}));
            }
        }
        self.session.new_drawing(metric);
        Ok(json!({"title": self.session.state().map_err(|e| e.to_string())?.title}))
    }

    pub(crate) fn set_up(&mut self, input: &Value) -> Result<Value, String> {
        let units = args::text(input, "units")?;
        let scale = input.get("scale").filter(|v| !v.is_null()).map(args::scale).transpose()?;
        let unit = match units {
            Some(name) => {
                let found = UNITS.iter().find(|u| u.0.eq_ignore_ascii_case(name)).ok_or("`units` must be mm, cm, m, in or ft")?;
                self.exec("units", &json!({"insunits": found.1}))?;
                Some(found)
            }
            None => None,
        };
        let mut out = json!({});
        if let Some(n) = scale {
            let mm = unit_mm(self.session.doc().map_err(|e| e.to_string())?);
            // Drawing units in a millimetre of paper.
            let k = n / mm;
            let decimals = unit.map(|u| u.3).or_else(|| UNITS.iter().find(|u| (u.2 - mm).abs() < 1e-9).map(|u| u.3)).unwrap_or(2);
            self.sizes(n, k, decimals, input)?;
            out["scale"] = json!(args::scale_name(n));
            out["textHeights"] = json!({"note": NOTE * k, "label": LABEL * k, "heading": HEADING * k});
            out["dimensionStyle"] = json!(style_name(n));
        }
        let layers = input.get("layers").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        if layers.len() > MAX_LAYERS {
            return Err(format!("{} layers are too many for one call; the most is {MAX_LAYERS}", layers.len()));
        }
        for l in layers {
            self.make_layer(l)?;
        }
        out["units"] = json!(unit_name(self.session.doc().map_err(|e| e.to_string())?.header.i64("INSUNITS", 0)));
        out["layers"] = json!(self.session.doc().map_err(|e| e.to_string())?.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>());
        Ok(out)
    }

    /// Text, dimensions and linetypes that read at `1:n`, `k` drawing units to a millimetre.
    fn sizes(&mut self, n: f64, k: f64, decimals: u8, input: &Value) -> Result<(), String> {
        let ticks = match args::text(input, "dimension_ends")? {
            Some("ticks") => true,
            None | Some("arrows") => false,
            Some(_) => return Err("`dimension_ends` must be arrows or ticks".into()),
        };
        let decimals = match input.get("decimals").filter(|v| !v.is_null()) {
            Some(v) => v.as_u64().filter(|d| *d <= 8).ok_or("`decimals` must be from 0 to 8")?,
            None => u64::from(decimals),
        };
        self.exec(
            "dimstyle",
            &json!({
                "name": style_name(n), "current": true, "scale": k, "textHeight": NOTE, "arrowSize": NOTE, "tickSize": if ticks { 1.5 } else { 0.0 },
                "extOffset": 1.0, "extExtend": 1.5, "textGap": 0.8, "baselineSpacing": 8.0, "centerMark": 2.5, "decimals": decimals,
                "textAbove": 1, "textInsideHorizontal": false, "textOutsideHorizontal": false, "zeroSuppression": if decimals > 1 { 0 } else { 8 },
            }),
        )?;
        self.exec(
            "mleaderstyle",
            &json!({"name": "Standard", "arrowSize": NOTE * k, "textHeight": NOTE * k, "landingGap": 0.8 * k, "dogleg": 4.0 * k}),
        )?;
        let metric = self.session.doc().map_err(|e| e.to_string())?.header.i64("MEASUREMENT", 0) == 1;
        let dashes = LINETYPE * k * if metric { 1.0 } else { 25.4 };
        for (name, value) in [("TEXTSIZE", json!(NOTE * k)), ("LTSCALE", json!(dashes)), ("PSLTSCALE", json!(0))] {
            self.exec("setvar", &json!({"name": name, "value": value}))?;
        }
        Ok(())
    }

    /// Makes a layer, or changes the one of that name.
    fn make_layer(&mut self, l: &Value) -> Result<(), String> {
        let name = args::text(l, "name")?.map(str::trim).filter(|n| !n.is_empty()).ok_or("a layer needs a `name`")?;
        if let Some(lt) = args::text(l, "linetype")?
            && self.session.doc().map_err(|e| e.to_string())?.linetype(lt).is_none()
        {
            self.exec("linetype", &json!({"load": lt}))?;
        }
        let exists = self.session.doc().map_err(|e| e.to_string())?.layer(name).is_some();
        let mut p = json!({"name": name});
        for key in ["color", "linetype", "lineweight"] {
            if let Some(v) = l.get(key).filter(|v| !v.is_null()) {
                p[key] = v.clone();
            }
        }
        if !exists {
            self.exec("layer.new", &p).map_err(|e| format!("layer `{name}`: {e}"))?;
        }
        for key in ["plot", "description", "transparency"] {
            if let Some(v) = l.get(key).filter(|v| !v.is_null()) {
                p[key] = v.clone();
            }
        }
        self.exec("layer.set", &p).map_err(|e| format!("layer `{name}`: {e}")).map(|_| ())
    }
}

fn style_name(n: f64) -> String {
    format!("Scale {}", args::scale_name(n).replace(':', "-"))
}
