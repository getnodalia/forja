// SPDX-License-Identifier: MIT OR Apache-2.0
//! Civil design: TIN surfaces, contours, volumes, alignments with stationing, profiles and
//! LandXML, all on Forja's own civil engine (`forja-civil`). Surfaces are drawn as 3D faces on a
//! layer, contours as polylines at their elevation, alignments as polylines that carry their
//! definition (lines, arcs, clothoid spirals, profiles) as extended data, so everything survives
//! DXF and DWG and can be edited by other programs as plain geometry.

use std::collections::HashMap;

use forja_civil::Tin;
use forja_doc::{EntityKind, Handle, RawTag, Space};
use forja_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::{CommandSpec, bad, f64_or, f64_req, point_req, str_param};

use crate::{EngineError, Result, Session};

mod align;
mod ask;
mod corridor;
mod landxml;
mod pipes;
mod surface;
mod survey;

/// Most numbers or points one command takes from its parameters.
pub(super) const MAX_INPUT: usize = 2_000_000;
/// The layer surfaces are drawn on unless told otherwise.
pub(super) const SURFACE_LAYER: &str = "C-TOPO-TIN";

pub fn specs() -> Vec<CommandSpec> {
    let mut v = surface::specs();
    v.extend(align::specs());
    v.extend(corridor::specs());
    v.extend(pipes::specs());
    v.extend(landxml::specs());
    v.extend(survey::specs());
    v
}

/// A civil engine error as a command error.
pub(super) fn civil(cmd: &str, e: forja_civil::Error) -> EngineError {
    bad(cmd, e.to_string())
}

/// A layer name from `key`, or `default`.
pub(super) fn layer_param(cmd: &str, p: &Value, key: &str, default: &str) -> Result<String> {
    let name = str_param(p, key).unwrap_or(default).trim();
    if name.is_empty() || name.chars().count() > 255 || name.chars().any(|c| c.is_control() || "<>/\\\":;?*|=,`".contains(c)) {
        return Err(bad(cmd, format!("`{key}` is not a valid layer name")));
    }
    Ok(name.to_string())
}

/// Add an entity on `layer` (made if needed) with extended data.
pub(super) fn add_on(s: &mut Session, layer: &str, kind: EntityKind, xdata: Vec<RawTag>) -> Result<Handle> {
    let mut common = s.current_common();
    common.layer = layer.to_string();
    common.xdata = xdata;
    let space = s.space();
    Ok(s.doc_mut()?.add(&space, common, kind)?)
}

/// `[x, y, z]` (or `[x, y]`, z = 0) or `{x, y, z}` as a point.
pub(super) fn point3(v: &Value) -> Option<Vec3> {
    let n = |x: &Value| x.as_f64().filter(|f| f.is_finite());
    match v {
        Value::Array(a) if a.len() == 2 || a.len() == 3 => Some(Vec3::new(n(&a[0])?, n(&a[1])?, a.get(2).map_or(Some(0.0), n)?)),
        Value::Object(o) => Some(Vec3::new(n(o.get("x")?)?, n(o.get("y")?)?, o.get("z").map_or(Some(0.0), n)?)),
        _ => None,
    }
}

pub(super) fn points3_param(cmd: &str, p: &Value, key: &str) -> Result<Option<Vec<Vec3>>> {
    let Some(v) = p.get(key).filter(|v| !v.is_null()) else { return Ok(None) };
    let a = v.as_array().ok_or_else(|| bad(cmd, format!("`{key}` must be a list of [x, y, z] points")))?;
    if a.len() > MAX_INPUT {
        return Err(bad(cmd, format!("`{key}` has {} points; the limit is {MAX_INPUT}", a.len())));
    }
    a.iter().map(|x| point3(x).ok_or_else(|| bad(cmd, format!("`{key}`: {x} is not an [x, y, z] point")))).collect::<Result<Vec<_>>>().map(Some)
}

/// Every object of the current space, as (handle, layer, kind) clones narrowed by `pick`.
pub(super) fn scan<T>(s: &Session, mut pick: impl FnMut(Handle, &str, &EntityKind) -> Option<T>) -> Result<Vec<T>> {
    let d = s.doc()?;
    let space: Space = s.space();
    let Some(store) = d.space(&space) else { return Ok(Vec::new()) };
    Ok(store.iter().filter_map(|e| pick(e.handle, &e.common.layer, &e.kind)).collect())
}

/// The TIN of the 3D faces on `layer` in the current space.
pub(super) fn tin_on_layer(cmd: &str, s: &Session, layer: &str) -> Result<Tin> {
    let faces: Vec<[Vec3; 3]> = scan(s, |_, l, k| match k {
        EntityKind::Face3d(f) if l.eq_ignore_ascii_case(layer) => Some(f.corners),
        _ => None,
    })?
    .into_iter()
    .flat_map(|c| {
        let tri = [[c[0], c[1], c[2]]];
        // A fourth corner that is not the third makes a second triangle.
        if c[3] != c[2] { vec![tri[0], [c[0], c[2], c[3]]] } else { tri.to_vec() }
    })
    .collect();
    if faces.is_empty() {
        return Err(bad(
            cmd,
            format!("there are no 3D faces on layer \"{layer}\": create a surface first (SURFCREATE) or name the layer with `surface`"),
        ));
    }
    let mut index: HashMap<[u64; 3], u32> = HashMap::new();
    let mut points: Vec<Vec3> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::with_capacity(faces.len());
    for f in faces {
        let mut t = [0u32; 3];
        for (k, c) in f.iter().enumerate() {
            let key = [c.x.to_bits(), c.y.to_bits(), c.z.to_bits()];
            t[k] = *index.entry(key).or_insert_with(|| {
                points.push(*c);
                (points.len() - 1) as u32
            });
        }
        tris.push(t);
    }
    Tin::from_mesh(points, tris).map_err(|e| civil(cmd, e))
}

/// The surface a command works on: the layer named by `surface`.
pub(super) fn surface_param(cmd: &str, s: &Session, p: &Value, key: &str) -> Result<Tin> {
    let layer = layer_param(cmd, p, key, SURFACE_LAYER)?;
    tin_on_layer(cmd, s, &layer)
}

/// A station as engineers write it: 1250.5 is `1+250.50`.
pub fn format_station(station: f64) -> String {
    if !station.is_finite() {
        return "?".into();
    }
    let sign = if station < 0.0 { "-" } else { "" };
    let rounded = (station.abs() * 100.0).round() / 100.0;
    let km = (rounded / 1000.0).floor();
    let m = rounded - km * 1000.0;
    format!("{sign}{km:.0}+{m:06.2}")
}

pub(super) fn vec2_json(v: Vec2) -> Value {
    json!([v.x, v.y])
}

pub(super) fn positive(cmd: &str, p: &Value, key: &str) -> Result<f64> {
    let v = f64_req(cmd, p, key)?;
    if v.is_finite() && v > 0.0 { Ok(v) } else { Err(bad(cmd, format!("`{key}` must be a number greater than zero"))) }
}

pub(super) fn at_param(cmd: &str, p: &Value) -> Result<Vec2> {
    point_req(cmd, p, "at")
}

pub(super) fn opt_f64(p: &Value, key: &str, default: f64) -> f64 {
    let v = f64_or(p, key, default);
    if v.is_finite() { v } else { default }
}

#[cfg(test)]
mod tests;
