// SPDX-License-Identifier: MIT OR Apache-2.0
//! Mesh parts in a drawing: what other programs write for anything that is not a plain extrusion.
//! A part is drawn as a polyface mesh on the layer `IFC-<CLASS>` and carries only its identity
//! (class, name, level, material) as extended data of the application `FORJA_IFC`: the geometry
//! is the polyface itself, so MOVE, ROTATE, SCALE and grips all act on what gets exported and
//! nothing is kept twice. A mesh too big for one polyface record is drawn as several, tied by
//! a group id, and put back together (welded along the cuts) when it is read.

use std::collections::{BTreeMap, HashMap};

use forja_bim::Mesh;
use forja_doc::{EntityKind, Handle, PolyfaceMesh, RawTag, Space};
use forja_geom::Vec3;
use serde_json::{Value, json};

use super::super::bad;
use super::super::civil::add_on;
use crate::{Result, Session};

/// The extended-data application name.
pub const APP: &str = "FORJA_IFC";
const CHUNK: usize = 240;
/// Most vertices or faces one polyface holds: DXF counts them in 16 bits.
const MAX_PART: usize = 30_000;

/// The layer a class is drawn on: `IFCWALL` → `IFC-WALL`.
pub fn layer_for(class: &str) -> String {
    let tail: String = class.strip_prefix("IFC").unwrap_or(class).chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect();
    if tail.is_empty() { "IFC-PART".into() } else { format!("IFC-{tail}") }
}

struct Ident {
    class: String,
    name: String,
    level: String,
    material: String,
    group: Option<String>,
}

fn encode(m: &Mesh, group: Option<&str>) -> Vec<RawTag> {
    let mut doc = json!({ "v": 1, "c": m.class, "n": m.name, "l": m.level, "m": m.material });
    if let Some(g) = group {
        doc["g"] = json!(g);
    }
    let chars: Vec<char> = doc.to_string().chars().collect();
    let mut tags = vec![RawTag { code: 1001, value: APP.into() }];
    tags.extend(chars.chunks(CHUNK).map(|c| RawTag { code: 1000, value: c.iter().collect() }));
    tags
}

fn decode(xdata: &[RawTag]) -> Option<Ident> {
    let start = xdata.iter().position(|t| t.code == 1001 && t.value == APP)?;
    let end = xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(xdata.len(), |k| start + 1 + k);
    let text: String = xdata.get(start + 1..end)?.iter().filter(|t| t.code == 1000).map(|t| t.value.as_str()).collect();
    if text.len() > 8_192 {
        return None;
    }
    let v: Value = serde_json::from_str(&text).ok()?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Some(Ident {
        class: s("c")?,
        name: s("n").unwrap_or_default(),
        level: s("l").unwrap_or_default(),
        material: s("m").unwrap_or_default(),
        group: s("g"),
    })
}

/// The edges the triangulation added inside flat faces: an edge shared by exactly two triangles
/// that lie in one plane is not a visible edge of the part (a polyface hides it with a negative
/// index), so a wall shows its outline and not the diagonals the mesh was cut along.
fn flat_edges(m: &Mesh) -> std::collections::HashSet<(u32, u32)> {
    let point = |i: u32| m.vertices.get(i as usize).copied().unwrap_or([0.0; 3]);
    let normal = |t: &[u32; 3]| -> Option<[f64; 3]> {
        let (a, b, c) = (point(t[0]), point(t[1]), point(t[2]));
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        (len.is_finite() && len > 1e-12).then(|| [n[0] / len, n[1] / len, n[2] / len])
    };
    let mut shared: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (k, t) in m.triangles.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            shared.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let mut hidden = std::collections::HashSet::new();
    for ((a, b), tris) in shared {
        let [x, y] = tris.as_slice() else { continue };
        let (Some(nx), Some(ny)) = (m.triangles.get(*x).and_then(normal), m.triangles.get(*y).and_then(normal)) else { continue };
        if nx[0] * ny[0] + nx[1] * ny[1] + nx[2] * ny[2] > 1.0 - 1e-9 {
            hidden.insert((a, b));
        }
    }
    hidden
}

/// Cut `m` into polyface-sized pieces: each has its own vertex list and 1-based face records.
fn split(m: &Mesh) -> Vec<PolyfaceMesh> {
    let mut parts = Vec::new();
    let flat = flat_edges(m);
    let (mut map, mut cur): (HashMap<u32, i32>, PolyfaceMesh) = (HashMap::new(), PolyfaceMesh { vertices: Vec::new(), faces: Vec::new() });
    for t in &m.triangles {
        let new = t.iter().filter(|i| !map.contains_key(i)).count();
        if cur.vertices.len() + new > MAX_PART || cur.faces.len() >= MAX_PART {
            parts.push(std::mem::replace(&mut cur, PolyfaceMesh { vertices: Vec::new(), faces: Vec::new() }));
            map.clear();
        }
        let mut face = [0i32; 4];
        for (slot, i) in face.iter_mut().zip(t) {
            *slot = *map.entry(*i).or_insert_with(|| {
                let v = m.vertices.get(*i as usize).copied().unwrap_or([0.0; 3]);
                cur.vertices.push(Vec3::new(v[0], v[1], v[2]));
                i32::try_from(cur.vertices.len()).unwrap_or(i32::MAX)
            });
        }
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            if flat.contains(&(a.min(b), a.max(b))) {
                face[i] = -face[i];
            }
        }
        cur.faces.push(face);
    }
    if !cur.faces.is_empty() {
        parts.push(cur);
    }
    parts
}

/// Draw a mesh part; the handles of the polyfaces it took (one unless it was too big).
pub fn draw(s: &mut Session, cmd: &str, m: &Mesh) -> Result<Vec<Handle>> {
    m.validate().map_err(|e| bad(cmd, e.to_string()))?;
    let layer = layer_for(&m.class);
    let mut handles = Vec::new();
    for part in split(m) {
        handles.push(add_on(s, &layer, EntityKind::PolyfaceMesh(part), encode(m, None))?);
    }
    if handles.len() > 1 {
        let id = handles[0].hex();
        for h in &handles {
            s.doc_mut()?.modify_entity(*h, |e| {
                let tags = encode(m, Some(&id));
                let start = e.common.xdata.iter().position(|t| t.code == 1001 && t.value == APP).unwrap_or(e.common.xdata.len());
                let end = e.common.xdata.iter().skip(start + 1).position(|t| t.code == 1001).map_or(e.common.xdata.len(), |k| start + 1 + k);
                e.common.xdata.splice(start..end, tags);
            })?;
        }
    }
    Ok(handles)
}

/// A mesh part found in the drawing, with every polyface that makes it up.
pub struct MeshFound {
    pub handles: Vec<Handle>,
    pub mesh: Mesh,
}

struct Builder {
    found: MeshFound,
    weld: Option<HashMap<[u64; 3], u32>>,
}

impl Builder {
    fn add(&mut self, p: &PolyfaceMesh) {
        let mut local = vec![None; p.vertices.len()];
        for f in &p.faces {
            let mut corners: Vec<u32> = Vec::with_capacity(4);
            for raw in f {
                if *raw == 0 {
                    break;
                }
                let Some(ix) = usize::try_from(raw.unsigned_abs()).ok().and_then(|i| i.checked_sub(1)).filter(|i| *i < p.vertices.len()) else {
                    corners.clear();
                    break;
                };
                let id = match local.get(ix).copied().flatten() {
                    Some(id) => id,
                    None => {
                        let v = p.vertices.get(ix).copied().unwrap_or(Vec3::ZERO);
                        let xyz = [v.x, v.y, v.z];
                        let id = match &mut self.weld {
                            Some(w) => {
                                let key = xyz.map(f64::to_bits);
                                *w.entry(key).or_insert_with(|| {
                                    self.found.mesh.vertices.push(xyz);
                                    u32::try_from(self.found.mesh.vertices.len() - 1).unwrap_or(u32::MAX)
                                })
                            }
                            None => {
                                self.found.mesh.vertices.push(xyz);
                                u32::try_from(self.found.mesh.vertices.len() - 1).unwrap_or(u32::MAX)
                            }
                        };
                        if let Some(slot) = local.get_mut(ix) {
                            *slot = Some(id);
                        }
                        id
                    }
                };
                corners.push(id);
            }
            if corners.len() >= 3 {
                if let [a, b, c, ..] = corners[..] {
                    self.found.mesh.triangles.push([a, b, c]);
                }
                if let [a, _, c, d] = corners[..] {
                    self.found.mesh.triangles.push([a, c, d]);
                }
            }
        }
    }
}

/// The mesh parts of the current space (optionally on a layer, on a level, or among the
/// selected objects), each one whole: pieces of a split mesh are joined again.
pub fn scan(s: &Session, layer: Option<&str>, level: Option<&str>, selected: &[Handle]) -> Result<Vec<MeshFound>> {
    let d = s.doc()?;
    let space: Space = s.space();
    let Some(store) = d.space(&space) else { return Ok(Vec::new()) };
    let mut builders: Vec<Builder> = Vec::new();
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for e in store.iter() {
        let EntityKind::PolyfaceMesh(p) = &e.kind else { continue };
        if !selected.is_empty() && !selected.contains(&e.handle) {
            continue;
        }
        if layer.is_some_and(|l| !e.common.layer.eq_ignore_ascii_case(l)) {
            continue;
        }
        let Some(id) = decode(&e.common.xdata) else { continue };
        if level.is_some_and(|l| !id.level.eq_ignore_ascii_case(l)) {
            continue;
        }
        let at = match id.group.as_ref().and_then(|g| groups.get(g)) {
            Some(i) => *i,
            None => {
                builders.push(Builder {
                    found: MeshFound {
                        handles: Vec::new(),
                        mesh: Mesh {
                            class: id.class,
                            name: id.name,
                            level: id.level,
                            material: id.material,
                            vertices: Vec::new(),
                            triangles: Vec::new(),
                        },
                    },
                    weld: id.group.is_some().then(HashMap::new),
                });
                let i = builders.len() - 1;
                if let Some(g) = id.group {
                    groups.insert(g, i);
                }
                i
            }
        };
        if let Some(b) = builders.get_mut(at) {
            b.found.handles.push(e.handle);
            b.add(p);
        }
    }
    Ok(builders.into_iter().map(|b| b.found).filter(|f| !f.mesh.triangles.is_empty()).collect())
}
