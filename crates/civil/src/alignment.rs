// SPDX-License-Identifier: MIT OR Apache-2.0
//! Horizontal alignments: the centreline of a road, rail or pipe, made of straights (tangents),
//! circular arcs and clothoid (Euler) spirals, with stationing along it.
//!
//! Offsets are positive to the right of the direction of travel, as in Civil 3D. Directions are
//! radians counter-clockwise from +X (convert from bearings and azimuths at the file boundary).
//! A spiral is stored as what it is, a curve whose curvature changes linearly with the distance
//! along it, and is evaluated by Gauss–Legendre integration, so any clothoid (entry, exit,
//! compound, partial) works and none is approximated by a polynomial.

use forja_geom::{PI, TAU, Vec2, bulge_to_arc, ccw_sweep, norm_angle};

use crate::{Error, Result, error::finite};

/// How far apart (drawing units) the end of one element and the start of the next may be.
pub const JOIN_TOLERANCE: f64 = 0.01;
/// Most elements one alignment takes.
pub const MAX_ELEMENTS: usize = 100_000;

/// One part of an alignment.
#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Line {
        a: Vec2,
        b: Vec2,
    },
    /// A circular arc from `start` to `end` about `center`, counter-clockwise when `ccw`.
    Arc {
        start: Vec2,
        end: Vec2,
        center: Vec2,
        ccw: bool,
    },
    /// A clothoid from `start`, leaving in direction `heading`, whose curvature goes from `k0` to
    /// `k1` (1/radius, positive turning left) over `length`.
    Spiral {
        start: Vec2,
        heading: f64,
        k0: f64,
        k1: f64,
        length: f64,
    },
}

/// A point on an alignment: where it is, which way it points, and how sharply it turns there
/// (1/radius, positive to the left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub point: Vec2,
    pub heading: f64,
    pub curvature: f64,
}

/// Where a point lies relative to an alignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StationOffset {
    pub station: f64,
    /// Distance from the alignment, positive to the right.
    pub offset: f64,
    /// The nearest point on the alignment.
    pub point: Vec2,
}

/// A vertex of the polyline an alignment is drawn as, with the bulge of the segment that starts
/// at it (DXF convention).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolyPoint {
    pub p: Vec2,
    pub bulge: f64,
}

/// A point of intersection of an alignment's tangents, with the curve designed there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PiPoint {
    pub p: Vec2,
    /// Radius of the circular curve at this PI; 0 for a sharp corner.
    pub radius: f64,
    /// Length of each of the two transition spirals; 0 for none.
    pub spiral: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    pub name: String,
    pub start_station: f64,
    elements: Vec<Element>,
}

const GL_NODES: [f64; 5] = [-0.906_179_845_938_664, -0.538_469_310_105_683_1, 0.0, 0.538_469_310_105_683_1, 0.906_179_845_938_664];
const GL_WEIGHTS: [f64; 5] =
    [0.236_926_885_056_189_1, 0.478_628_670_499_366_5, 0.568_888_888_888_888_9, 0.478_628_670_499_366_5, 0.236_926_885_056_189_1];

impl Element {
    pub fn start(&self) -> Vec2 {
        match self {
            Element::Line { a, .. } => *a,
            Element::Arc { start, .. } | Element::Spiral { start, .. } => *start,
        }
    }

    pub fn end(&self) -> Vec2 {
        match self {
            Element::Line { b, .. } => *b,
            Element::Arc { end, .. } => *end,
            Element::Spiral { .. } => self.frame_at(self.length()).point,
        }
    }

    pub fn length(&self) -> f64 {
        match self {
            Element::Line { a, b } => a.dist(*b),
            Element::Arc { start, end, center, ccw } => {
                let r = start.dist(*center);
                let (a0, a1) = (center.angle_to(*start), center.angle_to(*end));
                r * if *ccw { ccw_sweep(a0, a1) } else { ccw_sweep(a1, a0) }
            }
            Element::Spiral { length, .. } => *length,
        }
    }

    /// The position, direction and curvature `s` along the element (clamped to it).
    pub fn frame_at(&self, s: f64) -> Frame {
        let s = s.clamp(0.0, self.length());
        match self {
            Element::Line { a, b } => {
                let h = a.angle_to(*b);
                Frame { point: *a + Vec2::from_angle(h) * s, heading: h, curvature: 0.0 }
            }
            Element::Arc { start, center, ccw, .. } => {
                let r = start.dist(*center).max(f64::MIN_POSITIVE);
                let sign = if *ccw { 1.0 } else { -1.0 };
                let a = center.angle_to(*start) + sign * s / r;
                Frame { point: Vec2::polar(*center, r, a), heading: a + sign * PI / 2.0, curvature: sign / r }
            }
            Element::Spiral { start, heading, k0, k1, length } => {
                let (dx, dy) = spiral_offset(*heading, *k0, *k1, *length, s);
                let k = k0 + (k1 - k0) * s / length;
                Frame { point: *start + Vec2::new(dx, dy), heading: spiral_heading(*heading, *k0, *k1, *length, s), curvature: k }
            }
        }
    }

    /// The distance along the element of the point on it nearest to `p`, and that distance.
    fn nearest(&self, p: Vec2) -> (f64, f64) {
        let len = self.length();
        let s = match self {
            Element::Line { a, b } => {
                let d = *b - *a;
                (((p - *a).dot(d)) / d.len2().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0) * len
            }
            Element::Arc { start, end, center, ccw } => {
                let r = start.dist(*center).max(f64::MIN_POSITIVE);
                let a0 = center.angle_to(*start);
                let ap = if p.near(*center, 1e-12) { a0 } else { center.angle_to(p) };
                let along = if *ccw { ccw_sweep_zero(a0, ap) } else { ccw_sweep_zero(ap, a0) };
                if along * r <= len {
                    along * r
                } else {
                    // Past the end: the nearer of the two ends.
                    if p.dist(*start) <= p.dist(*end) { 0.0 } else { len }
                }
            }
            Element::Spiral { .. } => self.nearest_on_spiral(p),
        };
        (s, self.frame_at(s).point.dist(p))
    }

    fn nearest_on_spiral(&self, p: Vec2) -> f64 {
        let len = self.length();
        const SAMPLES: usize = 64;
        let at = |i: usize| len * i as f64 / SAMPLES as f64;
        let best = (0..=SAMPLES).min_by(|&a, &b| self.frame_at(at(a)).point.dist(p).total_cmp(&self.frame_at(at(b)).point.dist(p))).unwrap_or(0);
        let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(SAMPLES)));
        for _ in 0..60 {
            let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if self.frame_at(m1).point.dist(p) <= self.frame_at(m2).point.dist(p) { hi = m2 } else { lo = m1 }
        }
        (lo + hi) / 2.0
    }
}

/// Counter-clockwise sweep from `a` to `b` in `[0, 2π)` (0 when equal, unlike `ccw_sweep`).
fn ccw_sweep_zero(a: f64, b: f64) -> f64 {
    norm_angle(b - a)
}

fn spiral_heading(h0: f64, k0: f64, k1: f64, len: f64, s: f64) -> f64 {
    h0 + k0 * s + (k1 - k0) * s * s / (2.0 * len)
}

/// The displacement from the start of a clothoid to the point `s` along it.
fn spiral_offset(h0: f64, k0: f64, k1: f64, len: f64, s: f64) -> (f64, f64) {
    if s <= 0.0 {
        return (0.0, 0.0);
    }
    let turn = k0.abs().max(k1.abs()) * s;
    let pieces = (4.0 + (turn / 0.15).ceil()).min(4096.0) as usize;
    let (mut x, mut y) = (0.0, 0.0);
    for i in 0..pieces {
        let (a, b) = (s * i as f64 / pieces as f64, s * (i + 1) as f64 / pieces as f64);
        let (mid, half) = ((a + b) / 2.0, (b - a) / 2.0);
        for (n, w) in GL_NODES.iter().zip(GL_WEIGHTS) {
            let h = spiral_heading(h0, k0, k1, len, mid + half * n);
            x += w * half * h.cos();
            y += w * half * h.sin();
        }
    }
    (x, y)
}

impl Alignment {
    /// An alignment from elements that run end to end (each ends where the next starts, within
    /// [`JOIN_TOLERANCE`]).
    pub fn new(name: impl Into<String>, start_station: f64, elements: Vec<Element>) -> Result<Alignment> {
        Alignment::with_tolerance(name, start_station, elements, JOIN_TOLERANCE)
    }

    pub fn with_tolerance(name: impl Into<String>, start_station: f64, elements: Vec<Element>, tol: f64) -> Result<Alignment> {
        let name = name.into();
        finite("the start station", start_station)?;
        if elements.is_empty() {
            return Err(Error::Geometry(format!("alignment \"{name}\" has no elements")));
        }
        if elements.len() > MAX_ELEMENTS {
            return Err(Error::TooLarge { what: "the alignment", got: elements.len(), limit: MAX_ELEMENTS });
        }
        for (i, e) in elements.iter().enumerate() {
            check_element(&name, i, e, tol)?;
        }
        for (i, w) in elements.windows(2).enumerate() {
            let gap = w[0].end().dist(w[1].start());
            if gap > tol {
                return Err(Error::Geometry(format!(
                    "alignment \"{name}\": element {} ends {gap:.4} away from where element {} starts",
                    i + 1,
                    i + 2
                )));
            }
        }
        Ok(Alignment { name, start_station, elements })
    }

    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    pub fn length(&self) -> f64 {
        self.elements.iter().map(Element::length).sum()
    }

    pub fn end_station(&self) -> f64 {
        self.start_station + self.length()
    }

    /// The frame at a station; stations a hair outside the alignment (rounding) are clamped, and
    /// ones further out are `None`.
    pub fn frame(&self, station: f64) -> Option<Frame> {
        let mut s = station - self.start_station;
        let total = self.length();
        if !s.is_finite() || s < -1e-6 || s > total + 1e-6 {
            return None;
        }
        s = s.clamp(0.0, total);
        for e in &self.elements {
            let l = e.length();
            if s <= l {
                return Some(e.frame_at(s));
            }
            s -= l;
        }
        self.elements.last().map(|e| e.frame_at(e.length()))
    }

    /// The point at `offset` (positive right) from the alignment at `station`.
    pub fn offset_point(&self, station: f64, offset: f64) -> Option<Vec2> {
        if !offset.is_finite() {
            return None;
        }
        let f = self.frame(station)?;
        Some(f.point + right_normal(f.heading) * offset)
    }

    /// The station and offset of the point of the alignment nearest to `p`.
    pub fn station_offset(&self, p: Vec2) -> Option<StationOffset> {
        if !p.is_finite() {
            return None;
        }
        let mut best: Option<(usize, f64, f64)> = None;
        for (i, e) in self.elements.iter().enumerate() {
            let (s, d) = e.nearest(p);
            if best.is_none_or(|(_, _, bd)| d < bd) {
                best = Some((i, s, d));
            }
        }
        let (i, s, _) = best?;
        let before: f64 = self.elements.iter().take(i).map(Element::length).sum();
        let f = self.elements.get(i)?.frame_at(s);
        Some(StationOffset { station: self.start_station + before + s, offset: (p - f.point).dot(right_normal(f.heading)), point: f.point })
    }

    /// The alignment drawn as a polyline with bulges: lines and arcs exactly, spirals as chords no
    /// further than `tol` from the curve.
    pub fn polyline(&self, tol: f64) -> Vec<PolyPoint> {
        let tol = if tol.is_finite() && tol > 0.0 { tol } else { 0.001 };
        let mut out: Vec<PolyPoint> = Vec::new();
        for e in &self.elements {
            if out.last().is_none_or(|l| !l.p.near(e.start(), JOIN_TOLERANCE * 2.0)) {
                out.push(PolyPoint { p: e.start(), bulge: 0.0 });
            }
            match e {
                Element::Line { b, .. } => out.push(PolyPoint { p: *b, bulge: 0.0 }),
                Element::Arc { start, end, center, ccw } => push_arc(&mut out, *start, *end, *center, *ccw),
                Element::Spiral { length, k0, k1, .. } => {
                    let kmax = k0.abs().max(k1.abs()).max(1e-12);
                    let n = ((length / (8.0 * tol / kmax).sqrt()).ceil() as usize).clamp(2, 4000);
                    out.extend((1..=n).map(|i| PolyPoint { p: e.frame_at(length * i as f64 / n as f64).point, bulge: 0.0 }));
                }
            }
        }
        out
    }

    /// Stations at every multiple of `interval`, plus the start and the end.
    pub fn station_marks(&self, interval: f64) -> Result<Vec<f64>> {
        let interval = finite("the station interval", interval)?;
        if interval <= 0.0 {
            return Err(Error::Invalid("the station interval must be greater than zero".into()));
        }
        let (a, b) = (self.start_station, self.end_station());
        let n = ((b - a) / interval).ceil();
        if n > 200_000.0 {
            return Err(Error::TooLarge { what: "the number of stations", got: n as usize, limit: 200_000 });
        }
        let mut out = vec![a];
        let mut k = (a / interval).floor() + 1.0;
        while k * interval < b - 1e-9 {
            out.push(k * interval);
            k += 1.0;
        }
        out.push(b);
        Ok(out)
    }

    /// An alignment from the polyline of a drawing: straight segments and bulge arcs.
    pub fn from_polyline(name: impl Into<String>, start_station: f64, pts: &[PolyPoint]) -> Result<Alignment> {
        let mut elements = Vec::new();
        for w in pts.windows(2) {
            if w[0].p.near(w[1].p, 1e-9) {
                continue;
            }
            match bulge_to_arc(w[0].p, w[1].p, w[0].bulge) {
                Some((arc, ccw)) => elements.push(Element::Arc { start: w[0].p, end: w[1].p, center: arc.center, ccw }),
                None => elements.push(Element::Line { a: w[0].p, b: w[1].p }),
            }
        }
        Alignment::new(name, start_station, elements)
    }

    /// Design an alignment from its points of intersection: a straight between curves, and at
    /// each PI with a radius, a circular arc tangent to both sides, with a transition spiral at
    /// each end when the PI has one (the symmetric spiral–arc–spiral of road and rail design).
    pub fn from_pis(name: impl Into<String>, start_station: f64, pis: &[PiPoint]) -> Result<Alignment> {
        if pis.len() < 2 {
            return Err(Error::Geometry("an alignment needs at least two points".into()));
        }
        if pis.len() > MAX_ELEMENTS / 4 {
            return Err(Error::TooLarge { what: "the alignment", got: pis.len(), limit: MAX_ELEMENTS / 4 });
        }
        for p in pis {
            if !p.p.is_finite() || !p.radius.is_finite() || !p.spiral.is_finite() || p.radius < 0.0 || p.spiral < 0.0 {
                return Err(Error::Invalid("a PI has a coordinate, radius or spiral length that is not a valid number".into()));
            }
        }
        let curves: Vec<Option<Curve>> = (0..pis.len()).map(|i| curve_at(pis, i)).collect::<Result<_>>()?;
        for i in 0..pis.len() - 1 {
            let (t0, t1) = (curves[i].as_ref().map_or(0.0, |c| c.tangent), curves[i + 1].as_ref().map_or(0.0, |c| c.tangent));
            let gap = pis[i].p.dist(pis[i + 1].p);
            if t0 + t1 > gap + 1e-9 {
                return Err(Error::Geometry(format!(
                    "the curves at PI {} and PI {} overlap: their tangent lengths ({:.3} + {:.3}) exceed the {gap:.3} between the points",
                    i + 1,
                    i + 2,
                    t0,
                    t1
                )));
            }
        }
        let mut elements = Vec::new();
        let mut at = pis[0].p;
        for c in curves.iter().flatten() {
            push_line(&mut elements, at, c.ts);
            at = c.add_to(&mut elements)?;
        }
        push_line(&mut elements, at, pis[pis.len() - 1].p);
        Alignment::new(name, start_station, elements)
    }
}

fn push_line(out: &mut Vec<Element>, a: Vec2, b: Vec2) {
    if a.dist(b) > 1e-9 {
        out.push(Element::Line { a, b });
    }
}

fn push_arc(out: &mut Vec<PolyPoint>, start: Vec2, end: Vec2, center: Vec2, ccw: bool) {
    let (a0, a1) = (center.angle_to(start), center.angle_to(end));
    let sweep = if ccw { ccw_sweep(a0, a1) } else { ccw_sweep(a1, a0) };
    let sign = if ccw { 1.0 } else { -1.0 };
    let parts = if sweep > PI { 2 } else { 1 };
    let r = start.dist(center);
    let each = sweep / parts as f64;
    for i in 0..parts {
        if let Some(l) = out.last_mut() {
            l.bulge = (sign * each / 4.0).tan();
        }
        let p = if i + 1 == parts { end } else { Vec2::polar(center, r, a0 + sign * each * (i + 1) as f64) };
        out.push(PolyPoint { p, bulge: 0.0 });
    }
}

fn right_normal(heading: f64) -> Vec2 {
    Vec2::new(heading.sin(), -heading.cos())
}

fn check_element(name: &str, i: usize, e: &Element, tol: f64) -> Result<()> {
    let bad = |why: &str| Error::Geometry(format!("alignment \"{name}\": element {} {why}", i + 1));
    match e {
        Element::Line { a, b } => {
            if !a.is_finite() || !b.is_finite() {
                return Err(bad("has a coordinate that is not a finite number"));
            }
        }
        Element::Arc { start, end, center, .. } => {
            if !start.is_finite() || !end.is_finite() || !center.is_finite() {
                return Err(bad("has a coordinate that is not a finite number"));
            }
            let (r0, r1) = (start.dist(*center), end.dist(*center));
            if r0 <= 0.0 || (r0 - r1).abs() > tol.max(1e-9 * r0) {
                return Err(bad(&format!("is not a circular arc: its ends are {r0:.4} and {r1:.4} from its centre")));
            }
        }
        Element::Spiral { start, heading, k0, k1, length } => {
            if !start.is_finite() || !heading.is_finite() || !k0.is_finite() || !k1.is_finite() || !length.is_finite() {
                return Err(bad("has a value that is not a finite number"));
            }
            if *length <= 0.0 {
                return Err(bad("is a spiral with no length"));
            }
        }
    }
    if e.length().is_nan() || e.length() <= 0.0 {
        return Err(bad("has no length"));
    }
    Ok(())
}

/// The geometry of one designed curve (spiral–arc–spiral), laid out along its tangents.
struct Curve {
    ts: Vec2,
    heading: f64,
    /// +1 turning left, -1 right.
    sign: f64,
    radius: f64,
    spiral: f64,
    arc_sweep: f64,
    /// The tangent length from the PI to the start of the curve.
    tangent: f64,
    st: Vec2,
}

fn curve_at(pis: &[PiPoint], i: usize) -> Result<Option<Curve>> {
    let Some((prev, next)) = i.checked_sub(1).and_then(|p| pis.get(p).zip(pis.get(i + 1))) else { return Ok(None) };
    let pi = pis[i];
    if pi.radius <= 0.0 {
        return Ok(None);
    }
    let (d1, d2) = ((pi.p - prev.p), (next.p - pi.p));
    if d1.len() < 1e-9 || d2.len() < 1e-9 {
        return Err(Error::Geometry(format!("PI {} coincides with a neighbour", i + 1)));
    }
    let (u1, u2) = (d1.normalized(), d2.normalized());
    let defl = u1.cross(u2).atan2(u1.dot(u2));
    if defl.abs() < 1e-9 {
        return Ok(None);
    }
    if defl.abs() > PI - 1e-6 {
        return Err(Error::Geometry(format!("PI {} turns back on itself; no curve fits", i + 1)));
    }
    let (r, ls) = (pi.radius, pi.spiral);
    let theta_s = ls / (2.0 * r);
    let arc_sweep = defl.abs() - 2.0 * theta_s;
    if arc_sweep < -1e-9 {
        return Err(Error::Geometry(format!(
            "the spirals at PI {} (2 x {ls:.3}) are too long for a {:.4} rad deflection at radius {r:.3}",
            i + 1,
            defl.abs()
        )));
    }
    let (p, k) = if ls > 0.0 {
        let (xs, ys) = spiral_offset(0.0, 0.0, 1.0 / r, ls, ls);
        (ys - r * (1.0 - theta_s.cos()), xs - r * theta_s.sin())
    } else {
        (0.0, 0.0)
    };
    let tangent = (r + p) * (defl.abs() / 2.0).tan() + k;
    Ok(Some(Curve {
        ts: pi.p - u1 * tangent,
        heading: u1.angle(),
        sign: defl.signum(),
        radius: r,
        spiral: ls,
        arc_sweep: arc_sweep.max(0.0),
        tangent,
        st: pi.p + u2 * tangent,
    }))
}

impl Curve {
    /// Add the spirals and the arc, returning where the curve ends (the start of the next straight).
    fn add_to(&self, out: &mut Vec<Element>) -> Result<Vec2> {
        let k = self.sign / self.radius;
        let mut at = self.ts;
        let mut heading = self.heading;
        if self.spiral > 0.0 {
            let s = Element::Spiral { start: at, heading, k0: 0.0, k1: k, length: self.spiral };
            let f = s.frame_at(self.spiral);
            (at, heading) = (f.point, f.heading);
            out.push(s);
        }
        if self.arc_sweep > 1e-12 {
            let center = at + Vec2::new(-heading.sin(), heading.cos()) * (1.0 / k);
            let end = center + (at - center).rotate(self.sign * self.arc_sweep);
            out.push(Element::Arc { start: at, end, center, ccw: self.sign > 0.0 });
            at = end;
            heading += self.sign * self.arc_sweep;
        }
        if self.spiral > 0.0 {
            let s = Element::Spiral { start: at, heading, k0: k, k1: 0.0, length: self.spiral };
            let end = s.frame_at(self.spiral).point;
            if end.dist(self.st) > 1e-6 * (1.0 + self.tangent) {
                return Err(Error::Geometry("the transition curve does not end on its tangent (inconsistent curve data)".into()));
            }
            out.push(s);
            return Ok(end);
        }
        Ok(at)
    }
}

/// The turning of `θ` normalised for display: kept for callers that print deflections.
pub fn deflection(a: f64, b: f64) -> f64 {
    let d = norm_angle(b - a);
    if d > PI { d - TAU } else { d }
}

#[cfg(test)]
mod tests;
