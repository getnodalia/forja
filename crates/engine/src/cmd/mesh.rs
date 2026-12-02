// SPDX-License-Identifier: MIT OR Apache-2.0
//! Triangle meshes on Forja's own mesh engine (`forja-mesh`): OBJIN and STLIN draw a file as 3D
//! faces, OBJOUT and STLOUT write 3D faces and polyface meshes to a file, MESHINFO reports area,
//! enclosed volume, bounds and whether the mesh is watertight.

use std::collections::HashMap;

use forja_doc::{EntityKind, Face3d, Handle};
use forja_geom::Vec3;
use forja_mesh::Mesh;
use serde_json::{Value, json};

use super::civil::{add_on, layer_param};
use super::exchange::write_file;
use super::file::{base64_decode, base64_encode};
use super::{CommandSpec, bad, bool_or, str_param};
use crate::{Result, Session};

const MESH_LAYER: &str = "MESH";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("objin", "Import OBJ Mesh...", run_obj_in)
            .menu(&["File", "Import OBJ Mesh..."])
            .params("{path | data: base64, layer?: default MESH} → {handles, vertices, triangles, watertight, area}: each triangle becomes a 3D face"),
        CommandSpec::new("stlin", "Import STL Mesh...", run_stl_in)
            .menu(&["File", "Import STL Mesh..."])
            .params("{path | data: base64, layer?: default MESH} → {handles, vertices, triangles, watertight, area}: binary or ASCII STL; each triangle becomes a 3D face"),
        CommandSpec::new("objout", "Export OBJ Mesh...", run_obj_out)
            .menu(&["File", "Export OBJ Mesh..."])
            .params("{path? (else returns the file as base64 `data`), layer?} → {path | data, vertices, triangles}: writes the 3D faces and polyface meshes of `layer`, else the selected ones, else every one in the current space")
            .noundo(),
        CommandSpec::new("stlout", "Export STL Mesh...", run_stl_out)
            .menu(&["File", "Export STL Mesh..."])
            .params("{path? (else returns the file as base64 `data`), layer?, ascii?: bool (default false: binary)} → {path | data, vertices, triangles}: writes the 3D faces and polyface meshes of `layer`, else the selected ones, else every one in the current space")
            .noundo(),
        CommandSpec::new("meshinfo", "Mesh Properties", run_info)
            .menu(&["Tools", "Inquiry", "Mesh Properties"])
            .params("{layer?} → {vertices, triangles, area, volume, watertight, openEdges, badEdges, degenerate, min, max}: measures the 3D faces and polyface meshes of `layer`, else the selected ones, else every one in the current space; `volume` is meaningful only when watertight")
            .noundo(),
    ]
}

fn read_bytes(cmd: &str, p: &Value) -> Result<Vec<u8>> {
    if let Some(path) = str_param(p, "path") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            return crate::capped_read::read_capped(std::path::Path::new(path), super::file::MAX_DRAWING_BYTES)
                .map_err(|e| bad(cmd, format!("{path}: {e}")));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            return Err(bad(cmd, "paths are not available on the web; pass `data`"));
        }
    }
    let data = str_param(p, "data").ok_or_else(|| bad(cmd, "`path` or `data` (base64) is required"))?;
    base64_decode(data).ok_or_else(|| bad(cmd, "invalid base64"))
}

/// Draws the mesh as 3D faces on `layer`.
fn draw(s: &mut Session, cmd: &str, p: &Value, mesh: &Mesh) -> Result<Value> {
    let layer = layer_param(cmd, p, "layer", MESH_LAYER)?;
    let mut handles = Vec::with_capacity(mesh.triangles.len().min(100_000));
    for i in 0..mesh.triangles.len() {
        let Some([a, b, c]) = mesh.corners(i) else { continue };
        let h = add_on(s, &layer, EntityKind::Face3d(Face3d { corners: [a, b, c, c], hidden_edges: 0 }), Vec::new())?;
        if handles.len() < 100_000 {
            handles.push(h.hex());
        }
    }
    let check = mesh.check();
    Ok(json!({
        "handles": handles, "vertices": mesh.vertices.len(), "triangles": mesh.triangles.len(),
        "watertight": check.watertight(), "area": mesh.area(),
    }))
}

fn run_obj_in(s: &mut Session, p: &Value) -> Result<Value> {
    let bytes = read_bytes("objin", p)?;
    let text = String::from_utf8(bytes).map_err(|_| bad("objin", "the file is not UTF-8 text"))?;
    let mesh = forja_mesh::obj::read(&text).map_err(|e| bad("objin", e.to_string()))?;
    draw(s, "objin", p, &mesh)
}

fn run_stl_in(s: &mut Session, p: &Value) -> Result<Value> {
    let mesh = forja_mesh::stl::read(&read_bytes("stlin", p)?).map_err(|e| bad("stlin", e.to_string()))?;
    draw(s, "stlin", p, &mesh)
}

/// The mesh of the faces `p` and the drawing select.
fn mesh_of(s: &Session, cmd: &str, p: &Value) -> Result<Mesh> {
    let layer = str_param(p, "layer");
    let selected: Vec<Handle> = if layer.is_some() { Vec::new() } else { s.selection() };
    let d = s.doc()?;
    let space = s.space();
    let Some(store) = d.space(&space) else { return Err(bad(cmd, "the drawing has no 3D faces or meshes")) };
    let mut faces: Vec<Face3d> = Vec::new();
    for e in store.iter() {
        if layer.is_some_and(|l| !e.common.layer.eq_ignore_ascii_case(l)) || (!selected.is_empty() && !selected.contains(&e.handle)) {
            continue;
        }
        match &e.kind {
            EntityKind::Face3d(f) => faces.push(f.clone()),
            EntityKind::PolyfaceMesh(m) => faces.extend(m.faces3d()),
            _ => {}
        }
    }
    if faces.is_empty() {
        return Err(bad(cmd, "there are no 3D faces or polyface meshes to use; draw some, select them or name a `layer`"));
    }
    let mut mesh = Mesh::default();
    let mut index: HashMap<[u64; 3], u32> = HashMap::new();
    for f in faces {
        let c = f.corners;
        mesh.push_triangle(&mut index, c[0], c[1], c[2]).map_err(|e| bad(cmd, e.to_string()))?;
        if c[3] != c[2] {
            mesh.push_triangle(&mut index, c[0], c[2], c[3]).map_err(|e| bad(cmd, e.to_string()))?;
        }
    }
    Ok(mesh)
}

fn deliver(cmd: &str, p: &Value, bytes: &[u8], mesh: &Mesh) -> Result<Value> {
    let counts = (mesh.vertices.len(), mesh.triangles.len());
    match str_param(p, "path") {
        Some(path) => {
            write_file(cmd, path, bytes)?;
            Ok(json!({ "path": path, "bytes": bytes.len(), "vertices": counts.0, "triangles": counts.1 }))
        }
        None => Ok(json!({ "data": base64_encode(bytes), "bytes": bytes.len(), "vertices": counts.0, "triangles": counts.1 })),
    }
}

fn run_obj_out(s: &mut Session, p: &Value) -> Result<Value> {
    let mesh = mesh_of(s, "objout", p)?;
    let name = str_param(p, "layer").unwrap_or("mesh");
    deliver("objout", p, forja_mesh::obj::write(&mesh, name).as_bytes(), &mesh)
}

fn run_stl_out(s: &mut Session, p: &Value) -> Result<Value> {
    let mesh = mesh_of(s, "stlout", p)?;
    let name = str_param(p, "layer").unwrap_or("mesh");
    let bytes =
        if bool_or(p, "ascii", false) { forja_mesh::stl::write_ascii(&mesh, name).into_bytes() } else { forja_mesh::stl::write_binary(&mesh, name) };
    deliver("stlout", p, &bytes, &mesh)
}

fn vec_json(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn run_info(s: &mut Session, p: &Value) -> Result<Value> {
    let mesh = mesh_of(s, "meshinfo", p)?;
    let c = mesh.check();
    let [lo, hi] = mesh.bounds().unwrap_or([Vec3::new(0.0, 0.0, 0.0); 2]);
    Ok(json!({
        "vertices": mesh.vertices.len(), "triangles": mesh.triangles.len(), "area": mesh.area(), "volume": mesh.volume(),
        "watertight": c.watertight(), "openEdges": c.open_edges, "badEdges": c.bad_edges, "degenerate": c.degenerate,
        "min": vec_json(lo), "max": vec_json(hi),
    }))
}

#[cfg(test)]
mod tests;
