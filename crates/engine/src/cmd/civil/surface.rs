// SPDX-License-Identifier: MIT OR Apache-2.0
//! SURFCREATE, SURFCONTOUR, SURFELEV and SURFVOLUME.

use forja_civil::{TinOptions, contours, levels, volume_between, volume_to_datum};
use forja_doc::{Face3d, LwPolyline};
use forja_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::{
    CommandSpec, EntityKind, Result, SURFACE_LAYER, Session, add_on, ask, at_param, bad, civil, layer_param, opt_f64, points3_param, positive,
    surface_param,
};
use crate::cmd::{bool_or, str_param};

/// Most contour lines one SURFCONTOUR draws.
const MAX_CONTOURS: usize = 200_000;

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("surfcreate", "Create TIN Surface", run_create)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::SURFCREATE))))
            .menu(&["Civil", "Surface", "Create TIN Surface"])
            .alias(&["tin"])
            .params("{points?: [[x,y,z]…] (else the selected points, 3D polylines, 3D faces and polylines with elevation), breaklines?: [[[x,y,z]…]…], selectionAsBreaklines?: bool (the selected 3D polylines and polylines are breaklines), maxEdge?: drop triangles with a longer side, layer?: default C-TOPO-TIN} → {handles, triangles, points}: draws one 3D face per triangle"),
        CommandSpec::new("surfcontour", "Surface Contours", run_contour)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::SURFCONTOUR))))
            .menu(&["Civil", "Surface", "Contours"])
            .alias(&["contours"])
            .params("{surface?: layer of the surface's 3D faces (default C-TOPO-TIN), interval: > 0, base?: 0, majorEvery?: 5 (0: none), layer?: C-TOPO-CONT-MINR, majorLayer?: C-TOPO-CONT-MAJR} → {lines, levels, handles}: polylines at their elevation"),
        CommandSpec::new("surfelev", "Surface Elevation", run_elev)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::SURFELEV))))
            .menu(&["Civil", "Surface", "Elevation at Point"])
            .params("{surface?, at: [x,y]} → {elevation|null, slope, aspectDegrees}")
            .noundo(),
        CommandSpec::new("surfvolume", "Surface Volume", run_volume)
            .interactive(|_| Ok(Box::new(ask::Talk::new(&ask::SURFVOLUME))))
            .menu(&["Civil", "Surface", "Volume"])
            .params("{surface?: the existing ground, datum: elevation} or {surface?, design: layer of the design surface, cell: grid size > 0} → {cut, fill, net, area}")
            .noundo(),
    ]
}

/// Points and breaklines from the selection.
fn selection_input(s: &Session, as_breaklines: bool) -> Result<(Vec<Vec3>, Vec<Vec<Vec3>>)> {
    let d = s.doc()?;
    let (mut pts, mut lines) = (Vec::new(), Vec::new());
    for h in s.selection() {
        let Some(e) = d.entity(h) else { continue };
        match &e.kind {
            EntityKind::Point(p) => pts.push(p.p),
            EntityKind::Face3d(f) => pts.extend(f.corners),
            EntityKind::Polyline3d(p) if as_breaklines => lines.push(p.points.clone()),
            EntityKind::Polyline3d(p) => pts.extend(p.points.iter().copied()),
            EntityKind::LwPolyline(p) => {
                let v: Vec<Vec3> = p.vertices.iter().map(|q| Vec3::new(q.p.x, q.p.y, p.elevation)).collect();
                if as_breaklines { lines.push(v) } else { pts.extend(v) }
            }
            _ => {}
        }
    }
    Ok((pts, lines))
}

fn breaklines_param(p: &Value) -> Result<Vec<Vec<Vec3>>> {
    let Some(v) = p.get("breaklines").filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let list = v.as_array().ok_or_else(|| bad("surfcreate", "`breaklines` must be a list of lists of [x, y, z] points"))?;
    list.iter().map(|l| points3_param("surfcreate", &json!({ "b": l }), "b").map(Option::unwrap_or_default)).collect()
}

pub(super) fn run_create(s: &mut Session, p: &Value) -> Result<Value> {
    let layer = layer_param("surfcreate", p, "layer", SURFACE_LAYER)?;
    let given = points3_param("surfcreate", p, "points")?;
    let mut breaklines = breaklines_param(p)?;
    let (mut points, sel_lines) = match given {
        Some(g) => (g, Vec::new()),
        None => selection_input(s, bool_or(p, "selectionAsBreaklines", false))?,
    };
    breaklines.extend(sel_lines);
    if points.is_empty() && breaklines.is_empty() {
        return Err(bad("surfcreate", "give `points`, or select points, 3D polylines, 3D faces or polylines with an elevation"));
    }
    points.extend(breaklines.iter().flatten().copied());
    let max_edge = p.get("maxEdge").and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0);
    let tin = forja_civil::Tin::build(&points, &TinOptions { breaklines, max_edge }).map_err(|e| civil("surfcreate", e))?;
    let mut handles = Vec::with_capacity(tin.triangles.len());
    for i in 0..tin.triangles.len() {
        let Some([a, b, c]) = tin.corners(i) else { continue };
        let kind = EntityKind::Face3d(Face3d { corners: [a, b, c, c], hidden_edges: 0 });
        handles.push(add_on(s, &layer, kind, Vec::new())?.hex());
    }
    Ok(json!({ "handles": handles, "triangles": tin.triangles.len(), "points": tin.points.len(), "layer": layer }))
}

pub(super) fn run_contour(s: &mut Session, p: &Value) -> Result<Value> {
    let tin = surface_param("surfcontour", s, p, "surface")?;
    let interval = positive("surfcontour", p, "interval")?;
    let base = opt_f64(p, "base", 0.0);
    let (lo, hi) = tin.z_range().ok_or_else(|| bad("surfcontour", "the surface is empty"))?;
    let lv = levels(lo, hi, interval, base).map_err(|e| civil("surfcontour", e))?;
    let lines = contours(&tin, &lv).map_err(|e| civil("surfcontour", e))?;
    if lines.len() > MAX_CONTOURS {
        return Err(bad("surfcontour", format!("that makes {} contour lines; use a larger interval (the limit is {MAX_CONTOURS})", lines.len())));
    }
    let major_every = p.get("majorEvery").and_then(Value::as_u64).unwrap_or(5);
    let minor = layer_param("surfcontour", p, "layer", "C-TOPO-CONT-MINR")?;
    let major = layer_param("surfcontour", p, "majorLayer", "C-TOPO-CONT-MAJR")?;
    let mut handles = Vec::with_capacity(lines.len());
    for l in &lines {
        let k = ((l.level - base) / interval).round() as i64;
        let is_major = major_every > 0 && k.unsigned_abs().is_multiple_of(major_every);
        let vertices: Vec<PolyVertex> = l.points.iter().map(|&q| PolyVertex::new(q)).collect();
        let kind = EntityKind::LwPolyline(LwPolyline { vertices, closed: l.closed, const_width: 0.0, elevation: l.level, plinegen: false });
        handles.push(add_on(s, if is_major { &major } else { &minor }, kind, Vec::new())?.hex());
    }
    Ok(json!({ "lines": lines.len(), "levels": lv.len(), "handles": handles }))
}

pub(super) fn run_elev(s: &mut Session, p: &Value) -> Result<Value> {
    let tin = surface_param("surfelev", s, p, "surface")?;
    let at: Vec2 = at_param("surfelev", p)?;
    match (tin.elevation(at), tin.slope_aspect(at)) {
        (Some(z), Some((slope, aspect))) => {
            Ok(json!({ "elevation": z, "slope": slope, "slopePercent": slope * 100.0, "aspectDegrees": aspect.to_degrees().rem_euclid(360.0) }))
        }
        _ => Ok(json!({ "elevation": null, "message": "the point is outside the surface" })),
    }
}

pub(super) fn run_volume(s: &mut Session, p: &Value) -> Result<Value> {
    let ground = surface_param("surfvolume", s, p, "surface")?;
    let v = if let Some(design) = str_param(p, "design") {
        let layer = layer_param("surfvolume", &json!({ "design": design }), "design", design)?;
        let design = super::tin_on_layer("surfvolume", s, &layer)?;
        volume_between(&ground, &design, positive("surfvolume", p, "cell")?)
    } else {
        volume_to_datum(&ground, super::f64_req("surfvolume", p, "datum")?)
    }
    .map_err(|e| civil("surfvolume", e))?;
    Ok(json!({ "cut": v.cut, "fill": v.fill, "net": v.net(), "area": v.area }))
}
