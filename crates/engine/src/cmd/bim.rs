// SPDX-License-Identifier: MIT OR Apache-2.0
//! Building information: walls, slabs, columns and beams drawn from parameters on Forja's own
//! building engine (`forja-bim`), doors and windows cut into walls, quantity takeoffs, priced
//! budgets and IFC4 import and export. An element is drawn as plain geometry that carries its
//! definition as extended data (`FORJA_BIM`), so it survives DXF and DWG.
//!
//! Distances in parameters are in drawing units (`$INSUNITS`); defaults are metric sizes
//! converted to them, and every report is in metres, square metres and cubic metres.

use forja_bim::{Element, Form, Kind, Measure, Opening, OpeningKind, Price, Surcharges};
use forja_doc::{EntityKind, Handle};
use forja_geom::Vec2;
use serde_json::{Value, json};

use super::civil::{layer_param, point3};
use super::exchange::write_file;
use super::file::{base64_decode, base64_encode};
use super::{CommandSpec, Result, Session, bad, bool_or, str_param};
use crate::EngineError;

mod codec;
mod interactive;
use codec::{Found, metres_per_unit};
use interactive::{Mode, Tool};

#[cfg(test)]
mod tests;

const DEFAULT_THICKNESS: f64 = 0.2;
const DEFAULT_HEIGHT: f64 = 2.8;
const DEFAULT_SLAB: f64 = 0.25;
const DEFAULT_BEAM_WIDTH: f64 = 0.3;
const DEFAULT_BEAM_DEPTH: f64 = 0.5;
const SILL_WINDOW: f64 = 0.9;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("wall", "Wall", run_wall)
            .menu(&["BIM", "Wall"])
            .params("{path: [[x,y],...] | handle (or the selected polyline: straight segments only), thickness?: default 0.2 m, height?: default 2.8 m, base?: elevation (default 0), material?, level?, name?, layer?: default A-WALL} → {handle, length, volume, ...}: a wall along a centre line, mitred at corners")
            .interactive(|_| Ok(Box::new(Tool::new(Mode::Wall)))),
        CommandSpec::new("slab", "Slab", run_slab)
            .menu(&["BIM", "Slab"])
            .params("{boundary: [[x,y],...] | handle (or the selected polyline), thickness?: default 0.25 m, base?, material?, level?, name?, layer?: default A-FLOR} → {handle, area, volume, ...}")
            .interactive(|_| Ok(Box::new(Tool::new(Mode::Slab)))),
        CommandSpec::new("column", "Column", run_column)
            .menu(&["BIM", "Column"])
            .params("{at: [x,y], width + depth | diameter, rotation?: degrees, height?: default 2.8 m, base?, material?, level?, name?, layer?: default S-COLS} → {handle, volume, ...}")
            .interactive(|_| Ok(Box::new(Tool::new(Mode::Column)))),
        CommandSpec::new("beam", "Beam", run_beam)
            .menu(&["BIM", "Beam"])
            .params("{from: [x,y], to: [x,y] | handle (a LINE), width?: default 0.3 m, depth?: default 0.5 m, base?: elevation of the beam's underside, material?, level?, name?, layer?: default S-BEAM} → {handle, length, volume, ...}")
            .interactive(|_| Ok(Box::new(Tool::new(Mode::Beam)))),
        CommandSpec::new("opening", "Door, Window or Void", run_opening)
            .menu(&["BIM", "Opening"])
            .params("{wall?: handle (default the selected wall), type?: \"door\"|\"window\"|\"void\" (default door), offset: distance along the wall to the opening's first edge | at: [x,y] a point beside the wall to centre it on, width?, height?: default door 0.9 x 2.1 m, window 1.2 x 1.2 m, void 1 x 1 m, sill?: default 0 (window 0.9 m), name?} → {handle, offset, openings}: cut through the wall's full thickness, deducted from its areas and volume; it must fit inside one straight segment and not overlap another opening")
            .interactive(|_| Ok(Box::new(Tool::new(Mode::Opening)))),
        CommandSpec::new("qto", "Quantity Takeoff...", run_qto)
            .menu(&["BIM", "Quantity Takeoff..."])
            .alias(&["takeoff"])
            .params("{groupByMaterial?: bool, groupByLevel?: bool, level?: only this level, layer?: only this layer, path? (a CSV file; else `data` base64 CSV is returned)} → {rows: [{kind, material, level, count, length, area, planArea, volume}], totals: {count, volume}, stale}: lengths in m, areas in m², volumes in m³, net of openings; the selection narrows it; `stale` lists elements whose geometry was stretched, rotated or scaled after they were made and which are left out")
            .noundo(),
        CommandSpec::new("budget", "Budget...", run_budget)
            .params("{prices: [{code?, description?, kind?: wall|slab|column|beam, material?, level?, measure: \"unit\"|\"m\"|\"m2\"|\"m3\", price}], overhead?: %, profit?: %, tax?: %, level?, layer?, path? (CSV file; else `data` base64)} → {lines, subtotal, overhead, profit, beforeTax, tax, total, unpriced}: every price rule prices the elements it matches; elements no rule matches are listed in `unpriced`")
            .noundo(),
        CommandSpec::new("ifcin", "Import IFC...", run_ifcin)
            .menu(&["BIM", "Import IFC..."])
            .params("{path | data: base64} → {elements, warnings, project, schema, handles}: walls, slabs, columns and beams whose body is an upward extrusion; everything else is counted in `warnings`"),
        CommandSpec::new("ifcout", "Export IFC...", run_ifcout)
            .menu(&["BIM", "Export IFC..."])
            .params("{project?: name, level?, layer?, path? (else the text is returned as base64 `data`)} → {path | data, elements, bytes}: IFC4 with storeys, extruded bodies, quantities, materials, openings, doors and windows; the selection narrows it")
            .noundo(),
    ]
}

// ---------- parameters ----------

fn opt_num(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a number"))),
    }
}

fn opt_pos(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match opt_num(cmd, p, key)? {
        Some(x) if x <= 0.0 => Err(bad(cmd, format!("`{key}` must be above 0"))),
        other => Ok(other),
    }
}

fn opt_text(cmd: &str, p: &Value, key: &str) -> Result<String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(t)) => Ok(t.clone()),
        Some(_) => Err(bad(cmd, format!("`{key}` must be text"))),
    }
}

fn percent(cmd: &str, p: &Value, key: &str) -> Result<f64> {
    let v = opt_num(cmd, p, key)?.unwrap_or(0.0);
    if !(0.0..=1000.0).contains(&v) {
        return Err(bad(cmd, format!("`{key}` is a percentage from 0 to 1000")));
    }
    Ok(v)
}

fn point2(cmd: &str, p: &Value, key: &str) -> Result<Option<Vec2>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => point3(v).map(|q| Some(Vec2::new(q.x, q.y))).ok_or_else(|| bad(cmd, format!("`{key}` must be a point [x, y]"))),
    }
}

fn points2(cmd: &str, p: &Value, key: &str) -> Result<Option<Vec<Vec2>>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let a = v.as_array().ok_or_else(|| bad(cmd, format!("`{key}` must be a list of [x, y] points")))?;
    if a.len() > forja_bim::geometry::MAX_POLYGON_VERTICES {
        return Err(bad(cmd, format!("`{key}` has {} points; the limit is {}", a.len(), forja_bim::geometry::MAX_POLYGON_VERTICES)));
    }
    a.iter()
        .map(|x| point3(x).map(|q| Vec2::new(q.x, q.y)).ok_or_else(|| bad(cmd, format!("`{key}`: {x} is not an [x, y] point"))))
        .collect::<Result<Vec<_>>>()
        .map(Some)
}

fn handle_param(cmd: &str, p: &Value, key: &str) -> Result<Option<Handle>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(Handle::parse_hex)
            .or_else(|| v.as_u64().map(Handle))
            .map(Some)
            .ok_or_else(|| bad(cmd, format!("`{key}`: {v} is not an object handle"))),
    }
}

/// What every element command shares.
struct Attrs {
    material: String,
    level: String,
    name: String,
    layer: Option<String>,
    base: Option<f64>,
    /// Metres per drawing unit: the defaults are metric.
    k: f64,
}

impl Attrs {
    fn read(cmd: &str, s: &Session, p: &Value) -> Result<Attrs> {
        let layer = match str_param(p, "layer") {
            Some(_) => Some(layer_param(cmd, p, "layer", "")?),
            None => None,
        };
        Ok(Attrs {
            material: opt_text(cmd, p, "material")?,
            level: opt_text(cmd, p, "level")?,
            name: opt_text(cmd, p, "name")?,
            layer,
            base: opt_num(cmd, p, "base")?,
            k: metres_per_unit(s)?,
        })
    }

    /// A default size given in metres, in drawing units.
    fn metric(&self, metres: f64) -> f64 {
        metres / self.k
    }

    /// Finish `e`: attributes, validation, drawing; the report.
    fn finish(self, cmd: &str, s: &mut Session, mut e: Element) -> Result<Value> {
        e.material = self.material;
        e.level = self.level;
        e.name = self.name;
        e.validate().map_err(|x| bad(cmd, x.to_string()))?;
        let h = codec::draw(s, cmd, &e, self.layer.as_deref())?;
        let q = forja_bim::quantities(&e).map_err(|x| bad(cmd, x.to_string()))?;
        let (m2, m3) = (self.k * self.k, self.k * self.k * self.k);
        Ok(json!({
            "handle": h.hex(),
            "kind": e.kind.name(),
            "length": q.length * self.k,
            "area": q.area(e.kind) * m2,
            "planArea": q.footprint_area * m2,
            "volume": q.net_volume * m3,
        }))
    }
}

/// The vertices of the polyline named by `handle`, or the selected one, and whether it is closed.
fn polyline_source(cmd: &str, s: &Session, p: &Value) -> Result<Option<(Vec<Vec2>, bool, f64)>> {
    let h = match handle_param(cmd, p, "handle")? {
        Some(h) => h,
        None => match s.selection().first() {
            Some(h) => *h,
            None => return Ok(None),
        },
    };
    let e = s.doc()?.entity(h).ok_or_else(|| bad(cmd, "that object does not exist"))?;
    match &e.kind {
        EntityKind::LwPolyline(pl) => {
            if pl.vertices.iter().any(|v| v.bulge != 0.0) {
                return Err(bad(cmd, "arcs are not supported: draw the polyline with straight segments"));
            }
            Ok(Some((pl.vertices.iter().map(|v| v.p).collect(), pl.closed, pl.elevation)))
        }
        _ => Err(bad(cmd, "that object is not a polyline")),
    }
}

fn unit_report(k: f64) -> Value {
    json!({ "metresPerUnit": k })
}

// ---------- the elements ----------

fn run_wall(s: &mut Session, p: &Value) -> Result<Value> {
    let a = Attrs::read("wall", s, p)?;
    let (path, elevation) = match points2("wall", p, "path")? {
        Some(path) => (path, 0.0),
        None => {
            let (pts, closed, z) = polyline_source("wall", s, p)?.ok_or_else(|| bad("wall", "give `path`, or select a polyline"))?;
            if closed {
                return Err(bad("wall", "a closed polyline is a ring of walls, which one wall cannot be: give it open, or draw one wall per side"));
            }
            (pts, z)
        }
    };
    let thickness = opt_pos("wall", p, "thickness")?.unwrap_or_else(|| a.metric(DEFAULT_THICKNESS));
    let height = opt_pos("wall", p, "height")?.unwrap_or_else(|| a.metric(DEFAULT_HEIGHT));
    let z0 = a.base.unwrap_or(elevation);
    a.finish("wall", s, Element::new(Kind::Wall, Form::Wall { path, thickness }, z0, height))
}

fn run_slab(s: &mut Session, p: &Value) -> Result<Value> {
    let a = Attrs::read("slab", s, p)?;
    let (outline, elevation) = match points2("slab", p, "boundary")? {
        Some(o) => (o, 0.0),
        None => {
            let (pts, _, z) = polyline_source("slab", s, p)?.ok_or_else(|| bad("slab", "give `boundary`, or select a polyline"))?;
            (pts, z)
        }
    };
    let thickness = opt_pos("slab", p, "thickness")?.unwrap_or_else(|| a.metric(DEFAULT_SLAB));
    let z0 = a.base.unwrap_or(elevation);
    a.finish("slab", s, Element::new(Kind::Slab, Form::Polygon { outline }, z0, thickness))
}

fn run_column(s: &mut Session, p: &Value) -> Result<Value> {
    let a = Attrs::read("column", s, p)?;
    let center = point2("column", p, "at")?.or(point2("column", p, "center")?).ok_or_else(|| bad("column", "`at` ([x, y]) is required"))?;
    let (width, depth, diameter) = (opt_pos("column", p, "width")?, opt_pos("column", p, "depth")?, opt_pos("column", p, "diameter")?);
    let form = match (width, depth, diameter) {
        (None, None, Some(diameter)) => Form::Round { center, diameter },
        (Some(width), Some(depth), None) => {
            Form::Rect { center, width, depth, rotation: opt_num("column", p, "rotation")?.unwrap_or(0.0).to_radians() }
        }
        (Some(w), None, None) => Form::Rect { center, width: w, depth: w, rotation: opt_num("column", p, "rotation")?.unwrap_or(0.0).to_radians() },
        _ => return Err(bad("column", "give `width` and `depth` (a rectangle), or `diameter` (a round column), not both")),
    };
    let height = opt_pos("column", p, "height")?.unwrap_or_else(|| a.metric(DEFAULT_HEIGHT));
    let z0 = a.base.unwrap_or(0.0);
    a.finish("column", s, Element::new(Kind::Column, form, z0, height))
}

fn run_beam(s: &mut Session, p: &Value) -> Result<Value> {
    let a = Attrs::read("beam", s, p)?;
    let (from, to) = match (point2("beam", p, "from")?, point2("beam", p, "to")?) {
        (Some(f), Some(t)) => (f, t),
        (None, None) => {
            let h = match handle_param("beam", p, "handle")? {
                Some(h) => h,
                None => *s.selection().first().ok_or_else(|| bad("beam", "give `from` and `to`, or select a line"))?,
            };
            match s.doc()?.entity(h).map(|e| &e.kind) {
                Some(EntityKind::Line(l)) => (Vec2::new(l.a.x, l.a.y), Vec2::new(l.b.x, l.b.y)),
                _ => return Err(bad("beam", "that object is not a line")),
            }
        }
        _ => return Err(bad("beam", "give both `from` and `to`")),
    };
    let width = opt_pos("beam", p, "width")?.unwrap_or_else(|| a.metric(DEFAULT_BEAM_WIDTH));
    let depth = opt_pos("beam", p, "depth")?.unwrap_or_else(|| a.metric(DEFAULT_BEAM_DEPTH));
    let z0 = a.base.unwrap_or(0.0);
    a.finish("beam", s, Element::new(Kind::Beam, Form::Beam { from, to, width }, z0, depth))
}

fn run_opening(s: &mut Session, p: &Value) -> Result<Value> {
    let k = metres_per_unit(s)?;
    let kind = match str_param(p, "type") {
        None => OpeningKind::Door,
        Some(t) => OpeningKind::parse(t).ok_or_else(|| bad("opening", format!("`type` `{t}`: use door, window or void")))?,
    };
    let h = match handle_param("opening", p, "wall")? {
        Some(h) => h,
        None => *s.selection().first().ok_or_else(|| bad("opening", "give `wall`, or select the wall"))?,
    };
    let mut wall = codec::load("opening", s, h)?;
    if wall.kind != Kind::Wall {
        return Err(bad("opening", "only a wall can have openings"));
    }
    let (dw, dh, dsill) = match kind {
        OpeningKind::Door => (0.9, 2.1, 0.0),
        OpeningKind::Window => (1.2, 1.2, SILL_WINDOW),
        OpeningKind::Void => (1.0, 1.0, 0.0),
    };
    let width = opt_pos("opening", p, "width")?.unwrap_or(dw / k);
    let height = opt_pos("opening", p, "height")?.unwrap_or(dh / k);
    let sill = opt_num("opening", p, "sill")?.unwrap_or(dsill / k);
    let offset = match (opt_num("opening", p, "offset")?, point2("opening", p, "at")?) {
        (Some(o), None) => o,
        (None, Some(at)) => {
            let path = wall.axis().unwrap_or_default();
            forja_bim::geometry::project_along(&path, at).ok_or_else(|| bad("opening", "the wall has no length"))? - width / 2.0
        }
        _ => return Err(bad("opening", "give `offset` (distance along the wall) or `at` (a point to centre the opening on), not both")),
    };
    let o = Opening { kind, name: opt_text("opening", p, "name")?, offset, width, height, sill };
    wall.openings.push(o.clone());
    wall.validate().map_err(|x| bad("opening", x.to_string()))?;
    codec::store(s, "opening", h, &wall)?;
    let footprint = codec::draw_opening(s, &wall, &o)?;
    Ok(json!({ "handle": footprint.hex(), "wall": h.hex(), "offset": offset, "openings": wall.openings.len() }))
}

// ---------- reports ----------

/// The elements a report covers, the handles left out, and the unit scale.
struct Scope {
    found: Vec<Found>,
    stale: Vec<Handle>,
    k: f64,
}

fn scope(cmd: &str, s: &Session, p: &Value) -> Result<Scope> {
    let layer = str_param(p, "layer");
    let level = str_param(p, "level");
    let (found, stale) = codec::scan(s, layer, level, &s.selection())?;
    if found.is_empty() {
        return Err(bad(
            cmd,
            if stale.is_empty() {
                "there are no building elements here: draw some with WALL, SLAB, COLUMN or BEAM, or import an IFC file"
            } else {
                "every element was stretched, rotated or scaled after it was made, so none matches its definition: draw them again"
            },
        ));
    }
    Ok(Scope { found, stale, k: metres_per_unit(s)? })
}

impl Scope {
    fn elements(&self) -> Vec<Element> {
        self.found.iter().map(|f| f.element.clone()).collect()
    }
    fn stale_json(&self) -> Value {
        Value::Array(self.stale.iter().map(|h| json!(h.hex())).collect())
    }
}

fn deliver(cmd: &str, p: &Value, text: String, mut out: Value) -> Result<Value> {
    if let Some(path) = str_param(p, "path") {
        write_file(cmd, path, text.as_bytes())?;
        out["path"] = json!(path);
    } else {
        out["data"] = json!(base64_encode(text.as_bytes()));
    }
    out["bytes"] = json!(text.len());
    Ok(out)
}

fn run_qto(s: &mut Session, p: &Value) -> Result<Value> {
    let sc = scope("qto", s, p)?;
    let rows = forja_bim::takeoff(&sc.elements(), bool_or(p, "groupByMaterial", false), bool_or(p, "groupByLevel", false))
        .map_err(|e| bad("qto", e.to_string()))?;
    let rows: Vec<_> = rows.iter().map(|r| r.scaled(sc.k)).collect();
    let json_rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({ "kind": r.kind.name(), "material": r.material, "level": r.level, "count": r.count, "length": r.length, "area": r.area, "planArea": r.plan_area, "volume": r.volume })
        })
        .collect();
    let out = json!({
        "rows": json_rows,
        "totals": { "count": rows.iter().map(|r| r.count).sum::<usize>(), "volume": rows.iter().map(|r| r.volume).sum::<f64>() },
        "stale": sc.stale_json(),
    });
    if p.get("path").is_some() { deliver("qto", p, forja_bim::takeoff_csv(&rows, 3), out) } else { Ok(out) }
}

fn parse_price(i: usize, v: &Value) -> Result<Price> {
    let cmd = "budget";
    let field = |k: &str| v.get(k).filter(|x| !x.is_null());
    let text = |k: &str| -> Result<Option<String>> {
        match field(k) {
            None => Ok(None),
            Some(Value::String(t)) => Ok(Some(t.clone())),
            Some(_) => Err(bad(cmd, format!("price {}: `{k}` must be text", i + 1))),
        }
    };
    let kind = match text("kind")? {
        None => None,
        Some(k) => Some(Kind::parse(&k).ok_or_else(|| bad(cmd, format!("price {}: `kind` `{k}` is not wall, slab, column or beam", i + 1)))?),
    };
    let measure =
        text("measure")?.and_then(|m| Measure::parse(&m)).ok_or_else(|| bad(cmd, format!("price {}: `measure` must be unit, m, m2 or m3", i + 1)))?;
    let unit_price = field("price")
        .or_else(|| field("unitPrice"))
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or_else(|| bad(cmd, format!("price {}: `price` must be a number", i + 1)))?;
    Ok(Price {
        code: text("code")?.unwrap_or_default(),
        description: text("description")?.unwrap_or_default(),
        kind,
        material: text("material")?,
        level: text("level")?,
        measure,
        unit_price,
    })
}

fn run_budget(s: &mut Session, p: &Value) -> Result<Value> {
    let list =
        p.get("prices").and_then(Value::as_array).filter(|a| !a.is_empty()).ok_or_else(|| bad("budget", "`prices` must be a list of price rules"))?;
    if list.len() > forja_bim::budget::MAX_PRICES {
        return Err(bad("budget", format!("{} price rules; the limit is {}", list.len(), forja_bim::budget::MAX_PRICES)));
    }
    let prices = list.iter().enumerate().map(|(i, v)| parse_price(i, v)).collect::<Result<Vec<_>>>()?;
    let surcharges =
        Surcharges { overhead: percent("budget", p, "overhead")?, profit: percent("budget", p, "profit")?, tax: percent("budget", p, "tax")? };
    let sc = scope("budget", s, p)?;
    let b = forja_bim::budget(&sc.elements(), &prices, sc.k, surcharges).map_err(|e| bad("budget", e.to_string()))?;
    let lines: Vec<Value> = b
        .lines
        .iter()
        .map(|l| {
            json!({ "code": l.code, "description": l.description, "measure": l.measure.name(), "unit": l.measure.unit(), "quantity": l.quantity, "unitPrice": l.unit_price, "amount": l.amount, "elements": l.elements })
        })
        .collect();
    let unpriced_handles: Vec<Value> = b.unpriced.iter().filter_map(|n| sc.found.get(n.checked_sub(1)?)).map(|f| json!(f.handle.hex())).collect();
    let out = json!({
        "lines": lines, "subtotal": b.subtotal, "overhead": b.overhead, "profit": b.profit, "beforeTax": b.before_tax, "tax": b.tax, "total": b.total,
        "unpriced": b.unpriced, "unpricedHandles": unpriced_handles, "units": unit_report(sc.k), "stale": sc.stale_json(),
    });
    if p.get("path").is_some() { deliver("budget", p, forja_bim::budget_csv(&b, 2), out) } else { Ok(out) }
}

// ---------- IFC ----------

fn read_text(cmd: &str, p: &Value) -> Result<String> {
    let bytes = if let Some(path) = str_param(p, "path") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::capped_read::read_capped(std::path::Path::new(path), super::file::MAX_DRAWING_BYTES)
                .map_err(|e| bad(cmd, format!("{path}: {e}")))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(bad(cmd, "paths are not available on the web; pass `data`"));
        }
    } else {
        let data = str_param(p, "data").ok_or_else(|| bad(cmd, "`path` or `data` (base64) is required"))?;
        base64_decode(data).ok_or_else(|| bad(cmd, "invalid base64"))?
    };
    // IFC text is ASCII (non-ASCII is escaped); anything else is read as Latin-1 rather than refused.
    Ok(match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().into_iter().map(char::from).collect(),
    })
}

fn run_ifcin(s: &mut Session, p: &Value) -> Result<Value> {
    let k = metres_per_unit(s)?;
    let text = read_text("ifcin", p)?;
    let imported = forja_bim::ifc::read(&text, k).map_err(|e| bad("ifcin", e.to_string()))?;
    let mut handles = Vec::with_capacity(imported.elements.len());
    for e in &imported.elements {
        handles.push(codec::draw(s, "ifcin", e, None)?.hex());
    }
    Ok(
        json!({ "elements": handles.len(), "warnings": imported.warnings, "project": imported.project, "schema": imported.schema, "handles": handles }),
    )
}

fn run_ifcout(s: &mut Session, p: &Value) -> Result<Value> {
    let sc = scope("ifcout", s, p)?;
    let mut opts = forja_bim::ifc::WriteOptions { metres: sc.k, ..Default::default() };
    if let Some(name) = p.get("project").filter(|v| !v.is_null()) {
        opts.project = name.as_str().ok_or_else(|| bad("ifcout", "`project` must be text"))?.to_string();
    }
    let text = forja_bim::ifc::write(&sc.elements(), &opts).map_err(|e: forja_bim::Error| -> EngineError { bad("ifcout", e.to_string()) })?;
    deliver("ifcout", p, text, json!({ "elements": sc.found.len(), "stale": sc.stale_json() }))
}
