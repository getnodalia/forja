// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading tessellated bodies: `IfcTriangulatedFaceSet`, `IfcPolygonalFaceSet`, `IfcFacetedBrep`
//! (and the face-based surface models built the same way), also through `IfcMappedItem`. Polygons
//! with more than three corners are cut into triangles, bridging any holes into the outline.

use std::collections::{BTreeSet, HashMap};

use super::{IDENTITY, Xf, axis2, axis3, coords, cross, dot, point3, unit};
use crate::mesh::{MAX_TRIANGLES, MAX_VERTICES, Mesh};
use crate::step::{Entity, StepFile, Value};

/// Deepest chain of mapped items followed.
const MAX_DEPTH: usize = 8;
/// Longest polygon that is ear-clipped; longer ones are cut as a fan.
const MAX_EAR_CLIP: usize = 2_000;

/// The triangles collected from one product, in file units.
#[derive(Default)]
pub(super) struct Soup {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// What was met and not read, for the warnings.
    pub unread: BTreeSet<String>,
    full: bool,
}

impl Soup {
    fn vertex(&mut self, p: [f64; 3]) -> Option<u32> {
        if self.vertices.len() >= MAX_VERTICES {
            self.full = true;
            return None;
        }
        self.vertices.push(p);
        u32::try_from(self.vertices.len() - 1).ok()
    }

    fn triangle(&mut self, t: [u32; 3], flip: bool) {
        if self.triangles.len() >= MAX_TRIANGLES {
            self.full = true;
            return;
        }
        self.triangles.push(if flip { [t[0], t[2], t[1]] } else { t });
    }

    /// A polygon with holes given by corners, cut into triangles that keep its winding.
    fn polygon(&mut self, outer: &[[f64; 3]], holes: &[Vec<[f64; 3]>], flip: bool) {
        if outer.len() < 3 {
            return;
        }
        let (corners, tris) = triangulate(outer, holes);
        let Some(ids) = corners.iter().map(|p| self.vertex(*p)).collect::<Option<Vec<u32>>>() else { return };
        for t in tris {
            if let (Some(a), Some(b), Some(c)) = (ids.get(t[0]), ids.get(t[1]), ids.get(t[2])) {
                self.triangle([*a, *b, *c], flip);
            }
        }
    }
}

/// The axis to drop when flattening `p` into its plane (the one its Newell normal points along most).
fn flat_axis(p: &[[f64; 3]]) -> usize {
    let n = p.len();
    let mut normal = [0.0f64; 3];
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
        normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
        normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    if normal[0].abs() >= normal[1].abs() && normal[0].abs() >= normal[2].abs() {
        0
    } else if normal[1].abs() >= normal[2].abs() {
        1
    } else {
        2
    }
}

fn flatten(q: [f64; 3], drop: usize) -> [f64; 2] {
    match drop {
        0 => [q[1], q[2]],
        1 => [q[2], q[0]],
        _ => [q[0], q[1]],
    }
}

fn area2(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1]).sum()
}

/// Triangles that tile a polygon with holes, keeping the outer ring's winding. Returns every
/// corner (the outer ring, then each hole's) and the triangles as indices into them.
fn triangulate(outer: &[[f64; 3]], holes: &[Vec<[f64; 3]>]) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let n = outer.len();
    let mut pts: Vec<[f64; 3]> = outer.to_vec();
    if n < 3 {
        return (pts, Vec::new());
    }
    if n == 3 && holes.is_empty() {
        return (pts, vec![[0, 1, 2]]);
    }
    let drop = flat_axis(outer);
    let mut flat: Vec<[f64; 2]> = outer.iter().map(|q| flatten(*q, drop)).collect();
    let total = area2(&flat);
    let fan = |pts: Vec<[f64; 3]>| {
        let tris = (1..n - 1).map(|i| [0, i, i + 1]).collect();
        (pts, tris)
    };
    if total == 0.0 || !total.is_finite() || n > MAX_EAR_CLIP {
        return fan(pts);
    }
    let sign = total.signum();
    let mut ring: Vec<usize> = (0..n).collect();
    // Holes are bridged into the ring, the one reaching furthest right first.
    let mut pending: Vec<Vec<usize>> = Vec::new();
    for h in holes.iter().filter(|h| h.len() >= 3 && h.len() <= MAX_EAR_CLIP) {
        let base = pts.len();
        pts.extend(h.iter().copied());
        flat.extend(h.iter().map(|q| flatten(*q, drop)));
        let mut idx: Vec<usize> = (base..base + h.len()).collect();
        // A hole turns the other way from the ring around it.
        if area2(&flat[base..]).signum() == sign {
            idx.reverse();
        }
        pending.push(idx);
    }
    let right = |h: &Vec<usize>| h.iter().map(|&i| flat[i][0]).fold(f64::NEG_INFINITY, f64::max);
    pending.sort_by(|a, b| right(b).total_cmp(&right(a)));
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * sign;
    for hole in pending {
        let Some(mpos) = (0..hole.len()).max_by(|&i, &j| flat[hole[i]][0].total_cmp(&flat[hole[j]][0])) else { continue };
        let m = flat[hole[mpos]];
        // The nearest ring edge the ray from the hole's rightmost point to +x crosses.
        let mut best: Option<(f64, usize)> = None;
        for i in 0..ring.len() {
            let (a, b) = (flat[ring[i]], flat[ring[(i + 1) % ring.len()]]);
            if (a[1] - m[1]) * (b[1] - m[1]) > 0.0 || a[1] == b[1] {
                continue;
            }
            let x = a[0] + (m[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x >= m[0] && best.is_none_or(|(bx, _)| x < bx) {
                best = Some((x, i));
            }
        }
        let Some((ix, edge)) = best else { continue };
        let (ia, ib) = (edge, (edge + 1) % ring.len());
        let mut at = if flat[ring[ia]][0] >= flat[ring[ib]][0] { ia } else { ib };
        // A reflex corner inside the triangle (M, hit, P) would block the bridge: take the one
        // that leaves the ray at the smallest angle instead.
        let hit = [ix, m[1]];
        let p = flat[ring[at]];
        let mut best_angle = f64::INFINITY;
        for (k, &r) in ring.iter().enumerate() {
            let q = flat[r];
            let ccw = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| turn(a, b, c) >= 0.0;
            let tri_in = if turn(m, hit, p) >= 0.0 {
                ccw(m, hit, q) && ccw(hit, p, q) && ccw(p, m, q)
            } else {
                ccw(m, p, q) && ccw(p, hit, q) && ccw(hit, m, q)
            };
            if k != at && tri_in && q != m && q != p {
                let angle = (q[1] - m[1]).abs() / (q[0] - m[0]).abs().max(1e-300);
                if angle < best_angle {
                    best_angle = angle;
                    at = k;
                }
            }
        }
        let mut merged: Vec<usize> = Vec::with_capacity(ring.len() + hole.len() + 2);
        merged.extend_from_slice(&ring[..=at]);
        for k in 0..=hole.len() {
            merged.push(hole[(mpos + k) % hole.len()]);
        }
        merged.push(ring[at]);
        merged.extend_from_slice(&ring[at + 1..]);
        ring = merged;
    }
    let inside = |a: [f64; 2], b: [f64; 2], c: [f64; 2], q: [f64; 2]| turn(a, b, q) >= 0.0 && turn(b, c, q) >= 0.0 && turn(c, a, q) >= 0.0;
    let mut out = Vec::with_capacity(ring.len());
    let mut guard = 0usize;
    let limit = ring.len() * ring.len() + 8;
    while ring.len() > 3 && guard < limit {
        guard += 1;
        let m = ring.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            if turn(flat[a], flat[b], flat[c]) <= 0.0 {
                return false;
            }
            !ring.iter().any(|&q| {
                let same = |k: usize| flat[q] == flat[k];
                q != a && q != b && q != c && !same(a) && !same(b) && !same(c) && inside(flat[a], flat[b], flat[c], flat[q])
            })
        });
        let Some(i) = ear else { break };
        out.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    // What is left is a triangle, or a polygon too degenerate to clip: a fan covers it.
    if let [first, tail @ ..] = ring.as_slice() {
        for w in tail.windows(2) {
            out.push([*first, w[0], w[1]]);
        }
    }
    (pts, out)
}

fn ints(v: &Value) -> Option<Vec<usize>> {
    v.as_list()?
        .iter()
        .map(|i| match i {
            Value::Int(k) if *k >= 1 => usize::try_from(*k - 1).ok(),
            Value::Typed(_, t) => match t.first()? {
                Value::Int(k) if *k >= 1 => usize::try_from(*k - 1).ok(),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The points of an `IfcCartesianPointList3D`, moved by `xf`.
fn point_list(file: &StepFile, v: &Value, xf: &Xf) -> Option<Vec<[f64; 3]>> {
    let e = file.target(v)?;
    if e.name != "IFCCARTESIANPOINTLIST3D" {
        return None;
    }
    e.arg(0)
        .as_list()?
        .iter()
        .map(|row| {
            let r = row.as_list()?;
            Some(xf.apply([r.first()?.as_f64()?, r.get(1)?.as_f64()?, r.get(2)?.as_f64()?]))
        })
        .collect()
}

fn det(xf: &Xf) -> f64 {
    dot(xf.x, cross(xf.y, xf.z))
}

impl Xf {
    /// The inverse of a transform whose axes are perpendicular and of equal length.
    fn inverse(&self) -> Xf {
        let s2 = dot(self.x, self.x);
        let row = |r: [f64; 3]| [r[0] / s2, r[1] / s2, r[2] / s2];
        let x = row([self.x[0], self.y[0], self.z[0]]);
        let y = row([self.x[1], self.y[1], self.z[1]]);
        let z = row([self.x[2], self.y[2], self.z[2]]);
        let inv = Xf { o: [0.0; 3], x, y, z };
        let t = inv.rotate(self.o);
        Xf { o: [-t[0], -t[1], -t[2]], x, y, z }
    }
}

/// `IfcCartesianTransformationOperator3D` as a transform (scale folded into the axes).
fn operator(file: &StepFile, v: &Value) -> Option<Xf> {
    let e = file.target(v)?;
    if !e.name.starts_with("IFCCARTESIANTRANSFORMATIONOPERATOR3D") {
        return None;
    }
    let dir = |i: usize| -> Option<Option<[f64; 3]>> {
        match file.target(e.arg(i)) {
            Some(_) => Some(Some(unit(point3(file, e.arg(i))?)?)),
            None => Some(None),
        }
    };
    let (a1, a3) = (dir(0)?, dir(4)?);
    let z = a3.unwrap_or([0.0, 0.0, 1.0]);
    let r = a1.unwrap_or([1.0, 0.0, 0.0]);
    let k = dot(r, z);
    let x = unit([r[0] - k * z[0], r[1] - k * z[1], r[2] - k * z[2]]).or_else(|| unit(cross([0.0, 1.0, 0.0], z)))?;
    let y = cross(z, x);
    let o = match file.target(e.arg(2)) {
        Some(_) => point3(file, e.arg(2))?,
        None => [0.0; 3],
    };
    let s1 = e.arg(3).as_f64().unwrap_or(1.0);
    let (s2, s3) = if e.name.ends_with("NONUNIFORM") { (e.arg(5).as_f64().unwrap_or(s1), e.arg(6).as_f64().unwrap_or(s1)) } else { (s1, s1) };
    if !(s1.is_finite() && s2.is_finite() && s3.is_finite()) || s1 == 0.0 || s2 == 0.0 || s3 == 0.0 {
        return None;
    }
    let sc = |a: [f64; 3], s: f64| [a[0] * s, a[1] * s, a[2] * s];
    Some(Xf { o, x: sc(x, s1), y: sc(y, s2), z: sc(z, s3) })
}

/// A representation's items, as for solids: the `Body` ones, or failing that the solid-like ones.
fn body_items<'a>(file: &'a StepFile, product: &Entity) -> Vec<&'a Entity> {
    let Some(shape) = file.target(product.arg(6)) else { return Vec::new() };
    let reps: Vec<&Entity> = shape.arg(2).as_list().unwrap_or(&[]).iter().filter_map(|r| file.target(r)).collect();
    let is_body = |r: &&Entity| r.arg(1).as_str().is_some_and(|s| s.eq_ignore_ascii_case("Body"));
    let mut chosen: Vec<&Entity> = reps.iter().copied().filter(is_body).collect();
    if chosen.is_empty() {
        let solid_like = |r: &&Entity| {
            r.arg(2).as_str().is_some_and(|s| {
                ["Tessellation", "Brep", "SweptSolid", "SurfaceModel", "AdvancedBrep", "MappedRepresentation"]
                    .iter()
                    .any(|k| s.eq_ignore_ascii_case(k))
            })
        };
        chosen = reps.iter().copied().filter(solid_like).collect();
    }
    chosen.iter().flat_map(|r| r.arg(3).as_list().unwrap_or(&[]).iter().filter_map(|i| file.target(i))).collect()
}

/// The triangles of a product's body, or `None` when it has none this reader understands.
pub(super) fn read_body(file: &StepFile, product: &Entity, place: Xf) -> Option<Soup> {
    let mut soup = Soup::default();
    for item in body_items(file, product) {
        collect(file, item, place, 0, &mut soup);
    }
    (!soup.triangles.is_empty()).then_some(soup)
}

fn collect(file: &StepFile, item: &Entity, xf: Xf, depth: usize, soup: &mut Soup) {
    if depth > MAX_DEPTH {
        soup.unread.insert("mapped items nested too deep".into());
        return;
    }
    // A mirrored transform turns every triangle inside out.
    let flip = det(&xf) < 0.0;
    match item.name.as_str() {
        "IFCTRIANGULATEDFACESET" => {
            let Some(points) = point_list(file, item.arg(0), &xf) else { return };
            let pn = ints(item.arg(4));
            let base = soup.vertices.len();
            for p in &points {
                if soup.vertex(*p).is_none() {
                    return;
                }
            }
            for row in item.arg(3).as_list().unwrap_or(&[]) {
                let Some(ix) = ints(row).filter(|v| v.len() == 3) else { continue };
                let map = |i: usize| -> Option<u32> {
                    let k = match &pn {
                        Some(p) => *p.get(i)?,
                        None => i,
                    };
                    (k < points.len()).then(|| u32::try_from(base + k).ok()).flatten()
                };
                if let (Some(a), Some(b), Some(c)) = (map(ix[0]), map(ix[1]), map(ix[2])) {
                    soup.triangle([a, b, c], flip);
                }
            }
        }
        "IFCPOLYGONALFACESET" => {
            let Some(points) = point_list(file, item.arg(0), &xf) else { return };
            let pn = ints(item.arg(3));
            let corners = |v: &Value| -> Option<Vec<[f64; 3]>> {
                ints(v)?
                    .iter()
                    .map(|i| {
                        let k = match &pn {
                            Some(p) => *p.get(*i)?,
                            None => *i,
                        };
                        points.get(k).copied()
                    })
                    .collect()
            };
            for face in item.arg(2).as_list().unwrap_or(&[]) {
                let Some(f) = file.target(face) else { continue };
                let Some(outer) = corners(f.arg(0)) else { continue };
                let holes: Vec<Vec<[f64; 3]>> = if f.name == "IFCINDEXEDPOLYGONALFACEWITHVOIDS" {
                    f.arg(1).as_list().unwrap_or(&[]).iter().filter_map(&corners).collect()
                } else {
                    Vec::new()
                };
                soup.polygon(&outer, &holes, flip);
            }
        }
        "IFCFACETEDBREP" => shell(file, item.arg(0), &xf, flip, soup),
        "IFCFACEBASEDSURFACEMODEL" | "IFCSHELLBASEDSURFACEMODEL" => {
            for s in item.arg(0).as_list().unwrap_or(&[]) {
                shell(file, s, &xf, flip, soup);
            }
        }
        "IFCMAPPEDITEM" => {
            let Some(source) = file.target(item.arg(0)).filter(|s| s.name == "IFCREPRESENTATIONMAP") else { return };
            let Some(target) = operator(file, item.arg(1)) else {
                soup.unread.insert("a mapped item with a transform that is not read".into());
                return;
            };
            let origin = match file.target(source.arg(0)) {
                Some(o) if o.name == "IFCAXIS2PLACEMENT2D" => axis2(file, source.arg(0)),
                Some(_) => axis3(file, source.arg(0)),
                None => Some(IDENTITY),
            };
            let Some(origin) = origin else { return };
            let inner = origin.inverse().then(&target).then(&xf);
            if let Some(rep) = file.target(source.arg(1)) {
                for i in rep.arg(3).as_list().unwrap_or(&[]).iter().filter_map(|i| file.target(i)) {
                    collect(file, i, inner, depth + 1, soup);
                }
            }
        }
        "IFCEXTRUDEDAREASOLID" => {}
        other => {
            soup.unread.insert(format!("{other} bodies"));
        }
    }
}

/// Faces of an `IfcClosedShell` or `IfcOpenShell`.
fn shell(file: &StepFile, v: &Value, xf: &Xf, flip: bool, soup: &mut Soup) {
    let Some(sh) = file.target(v) else { return };
    let faces = match sh.name.as_str() {
        "IFCCLOSEDSHELL" | "IFCOPENSHELL" => sh.arg(0),
        _ => return,
    };
    let ring = |b: &Entity| -> Option<Vec<[f64; 3]>> {
        let lp = file.target(b.arg(0)).filter(|l| l.name == "IFCPOLYLOOP")?;
        let mut corners: Vec<[f64; 3]> = lp
            .arg(0)
            .as_list()?
            .iter()
            .filter_map(|r| coords(file, r))
            .map(|c| xf.apply([c.first().copied().unwrap_or(0.0), c.get(1).copied().unwrap_or(0.0), c.get(2).copied().unwrap_or(0.0)]))
            .collect();
        // A bound written with orientation .F. runs the other way round.
        if b.arg(1).as_enum() == Some("F") {
            corners.reverse();
        }
        (corners.len() >= 3).then_some(corners)
    };
    for f in faces.as_list().unwrap_or(&[]) {
        let Some(face) = file.target(f) else { continue };
        let bounds: Vec<&Entity> = face.arg(0).as_list().unwrap_or(&[]).iter().filter_map(|b| file.target(b)).collect();
        let oi = bounds.iter().position(|b| b.name == "IFCFACEOUTERBOUND").unwrap_or(0);
        let Some(outer_ring) = bounds.get(oi).and_then(|b| ring(b)) else { continue };
        let holes: Vec<Vec<[f64; 3]>> = bounds.iter().enumerate().filter(|(i, _)| *i != oi).filter_map(|(_, b)| ring(b)).collect();
        soup.polygon(&outer_ring, &holes, flip);
    }
}

/// Merge vertices that sit on the same point (to a millionth of a file unit) and drop the
/// triangles that collapse, so shared edges are shared. Coordinates are scaled by `f`.
pub(super) fn into_mesh(soup: Soup, f: f64, class: &str, name: String, level: String, material: String) -> Option<Mesh> {
    let mut keyed: HashMap<[i64; 3], u32> = HashMap::new();
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut remap: Vec<u32> = Vec::with_capacity(soup.vertices.len());
    for p in &soup.vertices {
        let key = [(p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64, (p[2] * 1e6).round() as i64];
        let id = *keyed.entry(key).or_insert_with(|| {
            vertices.push([p[0] * f, p[1] * f, p[2] * f]);
            (vertices.len() - 1) as u32
        });
        remap.push(id);
    }
    let triangles: Vec<[u32; 3]> = soup
        .triangles
        .iter()
        .filter_map(|t| {
            let m = [*remap.get(t[0] as usize)?, *remap.get(t[1] as usize)?, *remap.get(t[2] as usize)?];
            (m[0] != m[1] && m[1] != m[2] && m[0] != m[2]).then_some(m)
        })
        .collect();
    (!triangles.is_empty()).then_some(Mesh { class: class.to_string(), name, level, material, vertices, triangles })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(pts: &[[f64; 3]], tris: &[[usize; 3]]) -> f64 {
        tris.iter()
            .map(|t| {
                let [a, b, c] = [pts[t[0]], pts[t[1]], pts[t[2]]];
                let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
                0.5 * (u[0] * v[1] - u[1] * v[0])
            })
            .sum()
    }

    fn square(x: f64, y: f64, s: f64, ccw: bool) -> Vec<[f64; 3]> {
        let mut p = vec![[x, y, 0.0], [x + s, y, 0.0], [x + s, y + s, 0.0], [x, y + s, 0.0]];
        if !ccw {
            p.reverse();
        }
        p
    }

    #[test]
    fn a_concave_polygon_is_tiled_exactly_once() {
        // An L: 4 × 4 with the top right 2 × 2 missing.
        let l = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 2.0, 0.0], [2.0, 2.0, 0.0], [2.0, 4.0, 0.0], [0.0, 4.0, 0.0]];
        let (pts, tris) = triangulate(&l, &[]);
        assert_eq!(tris.len(), 4);
        assert!((area(&pts, &tris) - 12.0).abs() < 1e-12);
    }

    #[test]
    fn a_hole_is_cut_out_whichever_way_it_is_wound() {
        for hole_ccw in [true, false] {
            let (pts, tris) = triangulate(&square(0.0, 0.0, 4.0, true), &[square(1.0, 1.0, 2.0, hole_ccw)]);
            assert!((area(&pts, &tris) - 12.0).abs() < 1e-9, "hole ccw {hole_ccw}: {}", area(&pts, &tris));
            assert!(tris.len() >= 8);
        }
        // Clockwise outer ring: the winding is kept, so the area comes out negative.
        let (pts, tris) = triangulate(&square(0.0, 0.0, 4.0, false), &[square(1.0, 1.0, 2.0, true)]);
        assert!((area(&pts, &tris) + 12.0).abs() < 1e-9);
    }

    #[test]
    fn two_holes_and_a_hole_near_the_edge() {
        let holes = [square(0.5, 0.5, 1.0, true), square(2.5, 2.0, 1.0, true)];
        let (pts, tris) = triangulate(&square(0.0, 0.0, 4.0, true), &holes);
        assert!((area(&pts, &tris) - 14.0).abs() < 1e-9, "{}", area(&pts, &tris));
    }

    #[test]
    fn a_face_in_the_x_z_plane_is_flattened_correctly() {
        let wall: Vec<[f64; 3]> = square(0.0, 0.0, 4.0, true).iter().map(|p| [p[0], 7.0, p[1]]).collect();
        let hole: Vec<[f64; 3]> = square(1.0, 1.0, 1.0, true).iter().map(|p| [p[0], 7.0, p[1]]).collect();
        let (pts, tris) = triangulate(&wall, &[hole]);
        let flat: Vec<[f64; 3]> = pts.iter().map(|p| [p[0], p[2], 0.0]).collect();
        assert!((area(&flat, &tris).abs() - 15.0).abs() < 1e-9);
    }
}
