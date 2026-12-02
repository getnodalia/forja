// SPDX-License-Identifier: MIT OR Apache-2.0
//! Triangulated irregular networks (TIN): the terrain surface of civil design.
//!
//! [`Tin::build`] triangulates survey points into a Delaunay triangulation, forces breaklines
//! (ridges, ditches, kerbs) into it as edges, and drops triangles that are too long (the long thin
//! triangles that join a surface across a gap). [`Tin::from_mesh`] takes triangles from
//! elsewhere (a LandXML surface, the 3D faces of a drawing) as they are.
//!
//! The triangulation works on coordinates snapped to a 2^28 grid over the extent of the points, so
//! its orientation and in-circle tests are exact integer arithmetic: the topology can never be
//! corrupted by rounding, whatever the input. Two points closer than that grid (extent / 2.7e8)
//! count as the same point. Elevations are never snapped.

use std::collections::{HashMap, HashSet};

use forja_geom::{Vec2, Vec3};

use crate::{Error, Result, error::finite};

/// Most points one surface takes.
pub const MAX_POINTS: usize = 2_000_000;
const INF: u32 = u32::MAX;
const GRID_BITS: u32 = 28;

/// What [`Tin::build`] does besides triangulating.
#[derive(Clone, Debug, Default)]
pub struct TinOptions {
    /// Polylines forced into the surface as edges. Their vertices are surface points.
    pub breaklines: Vec<Vec<Vec3>>,
    /// Drop triangles with a side (in plan) longer than this: the usual way to keep a surface from
    /// bridging a lake or a gap in the survey.
    pub max_edge: Option<f64>,
}

/// A terrain surface: points with elevations and the triangles between them.
#[derive(Clone, Debug)]
pub struct Tin {
    pub points: Vec<Vec3>,
    /// Counter-clockwise (seen from above) triangles, as indices into `points`.
    pub triangles: Vec<[u32; 3]>,
    grid: Grid,
}

impl Tin {
    /// Triangulate `points` (and the vertices of the breaklines).
    pub fn build(points: &[Vec3], opts: &TinOptions) -> Result<Tin> {
        let total = points.len() + opts.breaklines.iter().map(Vec::len).sum::<usize>();
        if total > MAX_POINTS {
            return Err(Error::TooLarge { what: "the point set", got: total, limit: MAX_POINTS });
        }
        let all: Vec<Vec3> = points.iter().copied().chain(opts.breaklines.iter().flatten().copied()).collect();
        if let Some(bad) = all.iter().find(|p| !p.is_finite()) {
            return Err(Error::Invalid(format!("a point has a coordinate that is not a finite number: ({}, {}, {})", bad.x, bad.y, bad.z)));
        }
        let frame = Frame::of(&all)?;
        let mut pts: Vec<Vec3> = Vec::new();
        let mut q: Vec<[i64; 2]> = Vec::new();
        let mut index: HashMap<[i64; 2], u32> = HashMap::new();
        let mut id_of = |p: Vec3, pts: &mut Vec<Vec3>, q: &mut Vec<[i64; 2]>| -> u32 {
            let key = frame.snap(p);
            *index.entry(key).or_insert_with(|| {
                pts.push(p);
                q.push(key);
                (pts.len() - 1) as u32
            })
        };
        for p in points {
            id_of(*p, &mut pts, &mut q);
        }
        let mut constraints: Vec<(u32, u32)> = Vec::new();
        for line in &opts.breaklines {
            let ids: Vec<u32> = line.iter().map(|p| id_of(*p, &mut pts, &mut q)).collect();
            constraints.extend(ids.windows(2).filter(|w| w[0] != w[1]).map(|w| (w[0], w[1])));
        }
        let mut mesh = Mesh::delaunay(&q)?;
        mesh.enforce(&q, &constraints, &pts)?;
        let mut triangles = mesh.real_triangles();
        // Snapping can leave a sliver whose real orientation is zero or reversed: it has no area.
        triangles.retain(|t| {
            let (a, b, c) = (pts[t[0] as usize].xy(), pts[t[1] as usize].xy(), pts[t[2] as usize].xy());
            (b - a).cross(c - a) > 0.0
        });
        if triangles.is_empty() {
            return Err(Error::Degenerate("all the points are in a line".into()));
        }
        if let Some(max) = opts.max_edge {
            let max = finite("the maximum edge length", max)?;
            triangles.retain(|t| (0..3).all(|i| pts[t[i] as usize].xy().dist(pts[t[(i + 1) % 3] as usize].xy()) <= max));
        }
        Ok(Tin::with_grid(pts, triangles))
    }

    /// A surface from triangles given as they are (not necessarily Delaunay), checked to name
    /// existing points and not to be flat in plan.
    pub fn from_mesh(points: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Result<Tin> {
        if points.len() > MAX_POINTS {
            return Err(Error::TooLarge { what: "the point set", got: points.len(), limit: MAX_POINTS });
        }
        if points.iter().any(|p| !p.is_finite()) {
            return Err(Error::Invalid("a surface point has a coordinate that is not a finite number".into()));
        }
        let n = points.len() as u32;
        let mut out = Vec::with_capacity(triangles.len());
        for t in triangles {
            if t.iter().any(|&i| i >= n) {
                return Err(Error::Invalid(format!(
                    "a triangle names point {} but the surface has {n} points",
                    t.iter().max().copied().unwrap_or(0)
                )));
            }
            let (a, b, c) = (points[t[0] as usize].xy(), points[t[1] as usize].xy(), points[t[2] as usize].xy());
            let area2 = (b - a).cross(c - a);
            if area2 == 0.0 {
                continue;
            }
            out.push(if area2 > 0.0 { t } else { [t[0], t[2], t[1]] });
        }
        Ok(Tin::with_grid(points, out))
    }

    fn with_grid(points: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Tin {
        let grid = Grid::build(&points, &triangles);
        Tin { points, triangles, grid }
    }

    /// The corners of triangle `i`.
    pub fn corners(&self, i: usize) -> Option<[Vec3; 3]> {
        let t = self.triangles.get(i)?;
        Some([*self.points.get(t[0] as usize)?, *self.points.get(t[1] as usize)?, *self.points.get(t[2] as usize)?])
    }

    /// The triangle that contains this plan position (on a shared edge, either of them).
    pub fn triangle_at(&self, p: Vec2) -> Option<usize> {
        self.grid.candidates(p).iter().copied().find(|&i| self.corners(i).is_some_and(|c| inside(c, p)))
    }

    /// The surface elevation at a plan position, `None` outside the surface.
    pub fn elevation(&self, p: Vec2) -> Option<f64> {
        let c = self.corners(self.triangle_at(p)?)?;
        Some(plane_z(c, p))
    }

    /// Slope (rise over run, 0 for flat) and aspect (the direction the surface faces downhill,
    /// radians counter-clockwise from +X) at a plan position.
    pub fn slope_aspect(&self, p: Vec2) -> Option<(f64, f64)> {
        let c = self.corners(self.triangle_at(p)?)?;
        let (gx, gy) = gradient(c);
        let slope = gx.hypot(gy);
        Some((slope, if slope > 0.0 { (-gy).atan2(-gx) } else { 0.0 }))
    }

    /// Plan area of the surface.
    pub fn area_2d(&self) -> f64 {
        (0..self.triangles.len()).filter_map(|i| self.corners(i)).map(|c| ((c[1].xy() - c[0].xy()).cross(c[2].xy() - c[0].xy())).abs() / 2.0).sum()
    }

    /// Surface area, measuring the slope.
    pub fn area_3d(&self) -> f64 {
        (0..self.triangles.len()).filter_map(|i| self.corners(i)).map(|c| (c[1] - c[0]).cross(c[2] - c[0]).len() / 2.0).sum()
    }

    /// Lowest and highest elevation, `None` for an empty surface.
    pub fn z_range(&self) -> Option<(f64, f64)> {
        let mut it = self.points.iter().map(|p| p.z);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), z| (lo.min(z), hi.max(z))))
    }

    /// The plan bounding box, `None` for an empty surface.
    pub fn bounds(&self) -> Option<(Vec2, Vec2)> {
        let first = self.points.first()?.xy();
        Some(self.points.iter().fold((first, first), |(lo, hi), p| (lo.min(p.xy()), hi.max(p.xy()))))
    }
}

/// The elevation of the plane through a triangle, at a plan position.
pub(crate) fn plane_z(c: [Vec3; 3], p: Vec2) -> f64 {
    let (gx, gy) = gradient(c);
    c[0].z + gx * (p.x - c[0].x) + gy * (p.y - c[0].y)
}

fn gradient(c: [Vec3; 3]) -> (f64, f64) {
    let (u, v) = (c[1] - c[0], c[2] - c[0]);
    let det = u.x * v.y - u.y * v.x;
    if det == 0.0 {
        return (0.0, 0.0);
    }
    ((u.z * v.y - v.z * u.y) / det, (v.z * u.x - u.z * v.x) / det)
}

fn inside(c: [Vec3; 3], p: Vec2) -> bool {
    let (a, b, d) = (c[0].xy(), c[1].xy(), c[2].xy());
    let area = (b - a).cross(d - a);
    let tol = area.abs() * 1e-12;
    (b - a).cross(p - a) >= -tol && (d - b).cross(p - b) >= -tol && (a - d).cross(p - d) >= -tol
}

/// Triangles bucketed on a regular grid, to find the one under a position without a scan.
#[derive(Clone, Debug, Default)]
struct Grid {
    origin: Vec2,
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<usize>>,
}

impl Grid {
    fn build(points: &[Vec3], triangles: &[[u32; 3]]) -> Grid {
        let Some(first) = points.first() else { return Grid::default() };
        let (lo, hi) = points.iter().fold((first.xy(), first.xy()), |(lo, hi), p| (lo.min(p.xy()), hi.max(p.xy())));
        let side = ((triangles.len() as f64).sqrt().ceil() as usize).clamp(1, 1024);
        let extent = (hi.x - lo.x).max(hi.y - lo.y).max(f64::MIN_POSITIVE);
        let cell = extent / side as f64;
        let nx = (((hi.x - lo.x) / cell).floor() as usize + 1).min(side + 1);
        let ny = (((hi.y - lo.y) / cell).floor() as usize + 1).min(side + 1);
        let mut g = Grid { origin: lo, cell, nx, ny, cells: vec![Vec::new(); nx * ny] };
        for (i, t) in triangles.iter().enumerate() {
            let ps = [points[t[0] as usize].xy(), points[t[1] as usize].xy(), points[t[2] as usize].xy()];
            let (tl, th) = (ps[0].min(ps[1]).min(ps[2]), ps[0].max(ps[1]).max(ps[2]));
            let (x0, y0) = g.cell_of(tl);
            let (x1, y1) = g.cell_of(th);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    g.cells[y * nx + x].push(i);
                }
            }
        }
        g
    }

    fn cell_of(&self, p: Vec2) -> (usize, usize) {
        let cx = (((p.x - self.origin.x) / self.cell).floor().max(0.0) as usize).min(self.nx - 1);
        let cy = (((p.y - self.origin.y) / self.cell).floor().max(0.0) as usize).min(self.ny - 1);
        (cx, cy)
    }

    fn candidates(&self, p: Vec2) -> &[usize] {
        if self.cells.is_empty() || !p.is_finite() {
            return &[];
        }
        let (cx, cy) = self.cell_of(p);
        self.cells.get(cy * self.nx + cx).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// The snapping of the plan extent onto the integer grid the triangulation computes on.
struct Frame {
    lo: Vec2,
    scale: f64,
}

impl Frame {
    fn of(points: &[Vec3]) -> Result<Frame> {
        let first = points.first().ok_or_else(|| Error::Degenerate("there are no points".into()))?;
        let (lo, hi) = points.iter().fold((first.xy(), first.xy()), |(lo, hi), p| (lo.min(p.xy()), hi.max(p.xy())));
        let extent = (hi.x - lo.x).max(hi.y - lo.y);
        if extent <= 0.0 || !extent.is_finite() {
            return Err(Error::Degenerate("all the points are in one place".into()));
        }
        Ok(Frame { lo, scale: ((1u64 << GRID_BITS) - 1) as f64 / extent })
    }

    fn snap(&self, p: Vec3) -> [i64; 2] {
        [((p.x - self.lo.x) * self.scale).round() as i64, ((p.y - self.lo.y) * self.scale).round() as i64]
    }
}

type Q = [i64; 2];

/// Twice the signed area of a, b, c: positive when c is left of a→b. Exact.
fn orient(a: Q, b: Q, c: Q) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}

/// Positive when d is strictly inside the circle through the counter-clockwise a, b, c. Exact.
fn incircle(a: Q, b: Q, c: Q, d: Q) -> i128 {
    let l = |p: Q| ((p[0] - d[0]) as i128, (p[1] - d[1]) as i128);
    let (ax, ay) = l(a);
    let (bx, by) = l(b);
    let (cx, cy) = l(c);
    let (al, bl, cl) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    al * (bx * cy - by * cx) + bl * (cx * ay - cy * ax) + cl * (ax * by - ay * bx)
}

fn strictly_between(a: Q, b: Q, p: Q) -> bool {
    let (d, e) = ((b[0] - a[0]) as i128, (b[1] - a[1]) as i128);
    let t = (p[0] - a[0]) as i128 * d + (p[1] - a[1]) as i128 * e;
    t > 0 && t < d * d + e * e
}

/// A triangulation with "ghost" triangles (a vertex at infinity) around the hull, so that every
/// edge has two triangles and inserting a point outside the hull is the same as inside it.
struct Mesh {
    v: Vec<[u32; 3]>,
    n: Vec<[u32; 3]>,
    alive: Vec<bool>,
    free: Vec<u32>,
    /// Some triangle of each vertex.
    vt: Vec<u32>,
    stamp: Vec<u32>,
    epoch: u32,
}

impl Mesh {
    fn delaunay(q: &[Q]) -> Result<Mesh> {
        let mut order: Vec<u32> = (0..q.len() as u32).collect();
        order.sort_by_key(|&i| morton(q[i as usize]));
        let seed = Mesh::seed(q, &order)?;
        let mut mesh = Mesh { v: vec![], n: vec![], alive: vec![], free: vec![], vt: vec![INF; q.len()], stamp: vec![], epoch: 0 };
        let (a, b, c) = (seed[0], seed[1], seed[2]);
        let tris = [[a, b, c], [b, a, INF], [c, b, INF], [a, c, INF]];
        mesh.link_new(&tris);
        let mut hint = 0u32;
        for &p in order.iter().filter(|p| !seed.contains(p)) {
            hint = mesh.insert(q, p, hint)?;
        }
        for t in 0..mesh.v.len() {
            if mesh.alive[t] {
                for &x in &mesh.v[t] {
                    if x != INF {
                        mesh.vt[x as usize] = t as u32;
                    }
                }
            }
        }
        Ok(mesh)
    }

    /// Three points that are not in a line, counter-clockwise.
    fn seed(q: &[Q], order: &[u32]) -> Result<[u32; 3]> {
        let (a, b) = (
            *order.first().ok_or_else(|| Error::Degenerate("there are no points".into()))?,
            *order.get(1).ok_or_else(|| Error::Degenerate("fewer than three points".into()))?,
        );
        let c = order.iter().copied().skip(2).find(|&c| orient(q[a as usize], q[b as usize], q[c as usize]) != 0);
        let c = c.ok_or_else(|| Error::Degenerate("all the points are in a line".into()))?;
        Ok(if orient(q[a as usize], q[b as usize], q[c as usize]) > 0 { [a, b, c] } else { [a, c, b] })
    }

    fn link_new(&mut self, tris: &[[u32; 3]]) {
        let mut edges: HashMap<(u32, u32), (u32, usize)> = HashMap::new();
        let base = self.v.len() as u32;
        for (k, t) in tris.iter().enumerate() {
            self.v.push(*t);
            self.n.push([INF; 3]);
            self.alive.push(true);
            self.stamp.push(0);
            for i in 0..3 {
                edges.insert((t[(i + 1) % 3], t[(i + 2) % 3]), (base + k as u32, i));
            }
        }
        for (k, t) in tris.iter().enumerate() {
            for i in 0..3 {
                if let Some(&(other, _)) = edges.get(&(t[(i + 2) % 3], t[(i + 1) % 3])) {
                    self.n[base as usize + k][i] = other;
                }
            }
        }
    }

    fn alloc(&mut self, t: [u32; 3]) -> u32 {
        if let Some(i) = self.free.pop() {
            self.v[i as usize] = t;
            self.n[i as usize] = [INF; 3];
            self.alive[i as usize] = true;
            i
        } else {
            self.v.push(t);
            self.n.push([INF; 3]);
            self.alive.push(true);
            self.stamp.push(0);
            (self.v.len() - 1) as u32
        }
    }

    fn is_ghost(&self, t: u32) -> bool {
        self.v[t as usize].contains(&INF)
    }

    fn edge_index(&self, t: u32, a: u32, b: u32) -> Option<usize> {
        let v = self.v[t as usize];
        (0..3).find(|&i| v[(i + 1) % 3] == a && v[(i + 2) % 3] == b)
    }

    fn set_neighbor(&mut self, t: u32, a: u32, b: u32, to: u32) {
        if let Some(i) = self.edge_index(t, a, b) {
            self.n[t as usize][i] = to;
        }
    }

    /// Whether inserting `p` removes triangle `t`.
    fn conflicts(&self, q: &[Q], t: u32, p: u32) -> bool {
        let v = self.v[t as usize];
        let pq = q[p as usize];
        if let Some(g) = v.iter().position(|&x| x == INF) {
            let (a, b) = (q[v[(g + 1) % 3] as usize], q[v[(g + 2) % 3] as usize]);
            let o = orient(a, b, pq);
            return o > 0 || (o == 0 && strictly_between(a, b, pq));
        }
        incircle(q[v[0] as usize], q[v[1] as usize], q[v[2] as usize], pq) > 0
    }

    /// A triangle that `p` conflicts with, found by walking from `hint`.
    fn locate(&self, q: &[Q], p: u32, hint: u32) -> u32 {
        let pq = q[p as usize];
        let mut t = hint;
        if !self.alive[t as usize] {
            t = (0..self.v.len() as u32).find(|&i| self.alive[i as usize]).unwrap_or(0);
        }
        for _ in 0..self.v.len() * 2 + 16 {
            let v = self.v[t as usize];
            if let Some(g) = v.iter().position(|&x| x == INF) {
                if self.conflicts(q, t, p) {
                    return t;
                }
                t = self.n[t as usize][g];
                continue;
            }
            let step = (0..3).find(|&i| orient(q[v[(i + 1) % 3] as usize], q[v[(i + 2) % 3] as usize], pq) < 0);
            match step {
                Some(i) => t = self.n[t as usize][i],
                None => return t,
            }
        }
        (0..self.v.len() as u32).find(|&t| self.alive[t as usize] && self.conflicts(q, t, p)).unwrap_or(hint)
    }

    fn insert(&mut self, q: &[Q], p: u32, hint: u32) -> Result<u32> {
        let start = self.locate(q, p, hint);
        self.epoch += 1;
        let mut cavity = vec![start];
        self.stamp[start as usize] = self.epoch;
        let mut i = 0;
        while let Some(&t) = cavity.get(i) {
            i += 1;
            for k in 0..3 {
                let nb = self.n[t as usize][k];
                if nb != INF && self.stamp[nb as usize] != self.epoch && self.conflicts(q, nb, p) {
                    self.stamp[nb as usize] = self.epoch;
                    cavity.push(nb);
                }
            }
        }
        let mut boundary: Vec<(u32, u32, u32)> = Vec::new();
        for &t in &cavity {
            let v = self.v[t as usize];
            for k in 0..3 {
                let nb = self.n[t as usize][k];
                if nb == INF || self.stamp[nb as usize] != self.epoch {
                    boundary.push((v[(k + 1) % 3], v[(k + 2) % 3], nb));
                }
            }
        }
        for &t in &cavity {
            self.alive[t as usize] = false;
            self.free.push(t);
        }
        let mut by_start: HashMap<u32, u32> = HashMap::new();
        let mut by_end: HashMap<u32, u32> = HashMap::new();
        let mut made = Vec::with_capacity(boundary.len());
        for &(a, b, outside) in &boundary {
            let t = self.alloc([a, b, p]);
            by_start.insert(a, t);
            by_end.insert(b, t);
            self.n[t as usize][2] = outside;
            if outside != INF {
                self.set_neighbor(outside, b, a, t);
            }
            made.push(t);
        }
        for &t in &made {
            let [a, b, _] = self.v[t as usize];
            let (next, prev) = (by_start.get(&b).copied(), by_end.get(&a).copied());
            match (next, prev) {
                (Some(nx), Some(pv)) => {
                    self.n[t as usize][0] = nx;
                    self.n[t as usize][1] = pv;
                }
                _ => return Err(Error::Invalid("the triangulation could not be completed (inconsistent cavity)".into())),
            }
        }
        Ok(made.iter().copied().find(|&t| !self.is_ghost(t)).or(made.first().copied()).unwrap_or(0))
    }

    /// The triangles around vertex `u`, starting from one of them.
    fn fan(&self, u: u32) -> Vec<u32> {
        let start = self.vt[u as usize];
        let mut out = vec![start];
        let mut t = start;
        for _ in 0..self.v.len() {
            let Some(i) = self.v[t as usize].iter().position(|&x| x == u) else { break };
            t = self.n[t as usize][(i + 2) % 3];
            if t == start || t == INF {
                break;
            }
            out.push(t);
        }
        out
    }

    /// The triangle that has the directed edge u→w, if the mesh has that edge.
    fn tri_with_edge(&self, u: u32, w: u32) -> Option<u32> {
        self.fan(u).into_iter().find(|&t| self.edge_index(t, u, w).is_some())
    }

    /// Replace the edge u–w by the other diagonal of its two triangles (u,w,p) and (w,u,q).
    fn flip(&mut self, u: u32, w: u32) -> Option<(u32, u32)> {
        let t1 = self.tri_with_edge(u, w)?;
        let t2 = self.tri_with_edge(w, u)?;
        let p = self.v[t1 as usize][self.edge_index(t1, u, w)?];
        let r = self.v[t2 as usize][self.edge_index(t2, w, u)?];
        // Neighbours across the four outer edges of the quadrilateral.
        let across = |m: &Mesh, t: u32, x: u32, y: u32| -> Option<u32> {
            let v = m.v[t as usize];
            let opposite = (0..3).find(|&i| v[i] != x && v[i] != y)?;
            Some(m.n[t as usize][opposite])
        };
        let (na, nb, nc, nd) = (across(self, t1, w, p)?, across(self, t1, p, u)?, across(self, t2, u, r)?, across(self, t2, r, w)?);
        self.v[t1 as usize] = [u, r, p];
        self.v[t2 as usize] = [r, w, p];
        self.n[t1 as usize] = [t2, nb, nc];
        self.n[t2 as usize] = [na, t1, nd];
        for (out, a, b, to) in [(na, p, w, t2), (nb, u, p, t1), (nc, r, u, t1), (nd, w, r, t2)] {
            if out != INF {
                self.set_neighbor(out, a, b, to);
            }
        }
        for (x, t) in [(u, t1), (r, t1), (p, t1), (w, t2)] {
            self.vt[x as usize] = t;
        }
        Some((p, r))
    }

    fn real_triangles(&self) -> Vec<[u32; 3]> {
        (0..self.v.len()).filter(|&t| self.alive[t] && !self.is_ghost(t as u32)).map(|t| self.v[t]).collect()
    }

    /// Force every constraint segment into the mesh as an edge (Sloan's flip algorithm).
    fn enforce(&mut self, q: &[Q], constraints: &[(u32, u32)], pts: &[Vec3]) -> Result<()> {
        let mut fixed: HashSet<(u32, u32)> = HashSet::new();
        let mut work: Vec<(u32, u32)> = constraints.to_vec();
        work.reverse();
        let mut guard = 0usize;
        while let Some((a, b)) = work.pop() {
            guard += 1;
            if guard > constraints.len() * 4 + q.len() + 64 {
                return Err(Error::Invalid("the breaklines could not be placed in the surface".into()));
            }
            if self.tri_with_edge(a, b).is_some() {
                fixed.insert(key(a, b));
                continue;
            }
            match self.insert_segment(q, a, b, &mut fixed, pts)? {
                Some(mid) => {
                    work.push((mid, b));
                    work.push((a, mid));
                }
                None => {
                    fixed.insert(key(a, b));
                }
            }
        }
        Ok(())
    }

    /// Make the edge a–b. When a vertex lies exactly on it, return that vertex: the segment is
    /// then two segments.
    fn insert_segment(&mut self, q: &[Q], a: u32, b: u32, fixed: &mut HashSet<(u32, u32)>, pts: &[Vec3]) -> Result<Option<u32>> {
        let (qa, qb) = (q[a as usize], q[b as usize]);
        let Some((mut l, mut r)) = self.first_crossed(q, a, b) else {
            return self.vertex_on(q, a, b).map(Some).ok_or_else(|| Error::Invalid("a breakline could not be placed in the surface".into()));
        };
        let mut crossed: Vec<(u32, u32)> = Vec::new();
        let mut from = self.tri_with_edge(l, r).ok_or_else(|| Error::Invalid("inconsistent triangulation".into()))?;
        for _ in 0..self.v.len() + 8 {
            crossed.push((l, r));
            if fixed.contains(&key(l, r)) {
                let p = (pts[l as usize].xy() + pts[r as usize].xy()) * 0.5;
                return Err(Error::CrossingBreaklines { x: p.x, y: p.y });
            }
            let x = self.v[from as usize].iter().copied().find(|&x| x != l && x != r).unwrap_or(INF);
            if x == b || x == INF {
                break;
            }
            match orient(qa, qb, q[x as usize]) {
                0 => return Ok(Some(x)),
                o if o > 0 => l = x,
                _ => r = x,
            }
            from = self.tri_with_edge(l, r).ok_or_else(|| Error::Invalid("inconsistent triangulation".into()))?;
        }
        self.flip_crossed(q, a, b, crossed, fixed)?;
        Ok(None)
    }

    /// A vertex strictly inside the segment a–b that the segment passes through along an edge of a
    /// fan of `a`.
    fn vertex_on(&self, q: &[Q], a: u32, b: u32) -> Option<u32> {
        let (qa, qb) = (q[a as usize], q[b as usize]);
        self.fan(a)
            .into_iter()
            .flat_map(|t| self.v[t as usize])
            .find(|&x| x != INF && x != a && x != b && orient(qa, qb, q[x as usize]) == 0 && strictly_between(qa, qb, q[x as usize]))
    }

    /// The first edge the segment a→b crosses, left end first.
    fn first_crossed(&self, q: &[Q], a: u32, b: u32) -> Option<(u32, u32)> {
        let (qa, qb) = (q[a as usize], q[b as usize]);
        self.fan(a).into_iter().find_map(|t| {
            let v = self.v[t as usize];
            let i = v.iter().position(|&x| x == a)?;
            let (c, d) = (v[(i + 1) % 3], v[(i + 2) % 3]);
            if c == INF || d == INF {
                return None;
            }
            (orient(qa, q[c as usize], qb) > 0 && orient(qa, q[d as usize], qb) < 0).then_some((d, c))
        })
    }

    fn flip_crossed(&mut self, q: &[Q], a: u32, b: u32, crossed: Vec<(u32, u32)>, fixed: &mut HashSet<(u32, u32)>) -> Result<()> {
        let (qa, qb) = (q[a as usize], q[b as usize]);
        let crosses = |x: u32, y: u32| {
            orient(qa, qb, q[x as usize]) * orient(qa, qb, q[y as usize]) < 0
                && orient(q[x as usize], q[y as usize], qa) * orient(q[x as usize], q[y as usize], qb) < 0
        };
        let mut queue: std::collections::VecDeque<(u32, u32)> = crossed.into();
        let mut made: Vec<(u32, u32)> = Vec::new();
        let mut guard = 0usize;
        while let Some((u, w)) = queue.pop_front() {
            guard += 1;
            if guard > self.v.len() * 8 + 1024 {
                return Err(Error::Invalid("the breaklines could not be placed in the surface".into()));
            }
            let (Some(t1), Some(t2)) = (self.tri_with_edge(u, w), self.tri_with_edge(w, u)) else { continue };
            let p = self.v[t1 as usize][self.edge_index(t1, u, w).unwrap_or(0)];
            let r = self.v[t2 as usize][self.edge_index(t2, w, u).unwrap_or(0)];
            let convex =
                p != INF && r != INF && orient(q[p as usize], q[r as usize], q[u as usize]) * orient(q[p as usize], q[r as usize], q[w as usize]) < 0;
            if !convex {
                queue.push_back((u, w));
                continue;
            }
            self.flip(u, w);
            if crosses(p, r) {
                queue.push_back((p, r));
            } else {
                made.push((p, r));
            }
        }
        fixed.insert(key(a, b));
        self.restore_delaunay(q, made, fixed);
        Ok(())
    }

    /// Flip the edges the constraint recovery made back wherever that makes the mesh more Delaunay.
    fn restore_delaunay(&mut self, q: &[Q], mut edges: Vec<(u32, u32)>, fixed: &HashSet<(u32, u32)>) {
        for _ in 0..8 {
            let mut changed = false;
            for e in &mut edges {
                let (u, w) = *e;
                if fixed.contains(&key(u, w)) {
                    continue;
                }
                let (Some(t1), Some(t2)) = (self.tri_with_edge(u, w), self.tri_with_edge(w, u)) else { continue };
                let p = self.v[t1 as usize][self.edge_index(t1, u, w).unwrap_or(0)];
                let r = self.v[t2 as usize][self.edge_index(t2, w, u).unwrap_or(0)];
                if p == INF || r == INF || incircle(q[u as usize], q[w as usize], q[p as usize], q[r as usize]) <= 0 {
                    continue;
                }
                if let Some(new) = self.flip(u, w) {
                    *e = new;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn morton(p: Q) -> u64 {
    fn spread(mut x: u64) -> u64 {
        x &= 0x0fff_ffff;
        x = (x | (x << 16)) & 0x0000_ffff_0000_ffff;
        x = (x | (x << 8)) & 0x00ff_00ff_00ff_00ff;
        x = (x | (x << 4)) & 0x0f0f_0f0f_0f0f_0f0f;
        x = (x | (x << 2)) & 0x3333_3333_3333_3333;
        (x | (x << 1)) & 0x5555_5555_5555_5555
    }
    spread(p[0].max(0) as u64) | (spread(p[1].max(0) as u64) << 1)
}

#[cfg(test)]
mod tests;
