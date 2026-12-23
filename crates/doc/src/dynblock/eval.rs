//! Evaluating a dynamic block: what its actions do to its objects and to the parameters in their
//! selections when the parameters have other values than the block's own.
//!
//! Each parameter's value is split in two: where the actions of other parameters carry it, and
//! its *own* change (how much longer, how far turned, where moved to). Actions run once every
//! parameter they follow has been carried, so a parameter inside another action's selection
//! changes from where that action left it, whatever order the block lists them in.
//!
//! What each action does was compared with references AutoCAD 2025 saved (rotate, flip, scale
//! and array; the numbers are in the tests of `crates/io`).

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};

use forja_geom::{Mat3, Vec2, Vec3};

use super::{Action, ActionKind, DynamicBlock, Parameter, ParameterKind, Val};
use crate::{Block, Entity, EntityKind, Handle};

/// Most copies one array action makes of an object, and most objects one reference gets from its
/// array actions: a tiny spacing in a hostile file would otherwise ask for millions.
const MAX_ARRAY: usize = 10_000;

/// Most points of a stretch frame whose objects' points are tested against it one by one. A frame
/// is two corners or a short polygon; testing every point of every object against every edge of a
/// longer one would grow with their product, so the action's own vertex lists are used instead.
const MAX_FRAME_POINTS: usize = 1000;

/// One thing an action does to an object.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Op {
    /// Moves the listed vertices of a line or polyline, or the whole object.
    Shift(Option<Vec<i32>>, Vec2),
    /// Turns, scales or mirrors the object.
    Map(Mat3),
    /// Repeats the object, moved by each of these.
    Array(Vec<Vec2>),
}

/// A parameter's own change, apart from what other parameters' actions do to it.
#[derive(Clone, Debug, PartialEq)]
enum Own {
    Text(String),
    /// A distance: how far its base and end points move along it.
    Along(f64, f64),
    /// An angle, or an angle and a distance, from a base point that may move too.
    Turn {
        shift: Vec3,
        longer: f64,
        turn: f64,
    },
    /// How far each point moves.
    Ends(Vec3, Vec3),
    Flipped(bool),
}

/// The angle of `v`.
pub(super) fn angle(v: Vec3) -> f64 {
    v.y.atan2(v.x)
}

fn unit(v: Vec3) -> Vec3 {
    let len = v.len();
    if len > 1e-12 { v * (1.0 / len) } else { Vec3::new(1.0, 0.0, 0.0) }
}

/// `v` turned by `a` about z.
pub(super) fn turned(v: Vec3, a: f64) -> Vec3 {
    let q = v.xy().rotate(a);
    Vec3::new(q.x, q.y, v.z)
}

/// The change that takes parameter `kind` from `from` to `to`.
fn own(kind: &ParameterKind, from: &Val, to: &Val) -> Option<Own> {
    Some(match (kind, from, to) {
        (_, _, Val::Text(t)) => Own::Text(t.clone()),
        (_, Val::Point(a), Val::Point(b)) => Own::Ends(*b - *a, Vec3::ZERO),
        (ParameterKind::Linear { .. }, Val::Points(b0, e0), Val::Points(b1, e1)) => {
            let u = unit(*e0 - *b0);
            Own::Along((*b1 - *b0).dot(u), (*e1 - *e0).dot(u))
        }
        (ParameterKind::Rotation { .. } | ParameterKind::Polar { .. }, Val::Points(b0, e0), Val::Points(b1, e1)) => {
            let (v0, v1) = (*e0 - *b0, *e1 - *b1);
            Own::Turn { shift: *b1 - *b0, longer: v1.len() - v0.len(), turn: angle(v1) - angle(v0) }
        }
        (_, Val::Points(b0, e0), Val::Points(b1, e1)) => Own::Ends(*b1 - *b0, *e1 - *e0),
        (_, Val::Flip(..), Val::Flip(_, _, f)) => Own::Flipped(*f),
        _ => return None,
    })
}

/// Value `from` with change `own` made to it.
fn with(from: &Val, own: &Own) -> Val {
    match (from, own) {
        (_, Own::Text(t)) => Val::Text(t.clone()),
        (Val::Point(a), Own::Ends(v, _)) => Val::Point(*a + *v),
        (Val::Points(b, e), Own::Along(tb, te)) => {
            let u = unit(*e - *b);
            Val::Points(*b + u * *tb, *e + u * *te)
        }
        (Val::Points(b, e), Own::Turn { shift, longer, turn }) => {
            let v = *e - *b;
            let b = *b + *shift;
            Val::Points(b, b + turned(unit(v) * (v.len() + longer).max(0.0), *turn))
        }
        (Val::Points(b, e), Own::Ends(vb, ve)) => Val::Points(*b + *vb, *e + *ve),
        (Val::Flip(b, e, _), Own::Flipped(f)) => Val::Flip(*b, *e, *f),
        (v, _) => v.clone(),
    }
}

/// The parameter an action follows and its value before and after its own change.
struct Change<'a> {
    kind: &'a ParameterKind,
    old: &'a Val,
    new: &'a Val,
}

/// The x or y of the change of one connection's point (`EndXDelta`, `XDelta`…).
fn delta(c: &Change, connection: &str) -> f64 {
    let name = connection.to_ascii_lowercase();
    let pick = |v: Vec3| if name.contains('x') { v.x } else { v.y };
    match (c.old, c.new) {
        (Val::Point(a), Val::Point(b)) => pick(*b - *a),
        (Val::Points(ab, ae), Val::Points(bb, be)) => {
            if name.starts_with("base") || name.starts_with("updatedbase") {
                pick(*bb - *ab)
            } else {
                pick(*be - *ae)
            }
        }
        _ => 0.0,
    }
}

/// `new / old`, or 1 when either is too small to scale by.
fn ratio(new: f64, old: f64) -> f64 {
    let r = new / old;
    if old.abs() > 1e-12 && r.is_finite() && r.abs() > 1e-12 { r } else { 1.0 }
}

/// How many times an array repeats along `dist` every `spacing`: as many whole spacings as fit,
/// and always the object itself (measured on AutoCAD's own references: 100.59 at 25 gives 4).
fn repeats(dist: f64, spacing: f64) -> usize {
    let n = (dist.abs() / spacing.abs() + 1e-9).floor();
    if spacing.abs() < 1e-12 || !n.is_finite() || n < 1.0 { 1 } else { (n.min(MAX_ARRAY as f64)) as usize }
}

/// Where an array action's copies go: columns and rows along x and y for horizontal and vertical
/// distances, along the parameter for a single distance.
fn array_offsets(c: &Change, rows: f64, columns: f64) -> Vec<Vec2> {
    let Val::Points(b, e) = c.new else { return vec![Vec2::ZERO] };
    let d = (*e - *b).xy();
    let (nx, ny, step_x, step_y) = if matches!(c.kind, ParameterKind::Xy { .. }) {
        let step = |d: f64, s: f64| if d < 0.0 { -s.abs() } else { s.abs() };
        (repeats(d.x, columns), repeats(d.y, rows), Vec2::new(step(d.x, columns), 0.0), Vec2::new(0.0, step(d.y, rows)))
    } else {
        let u = unit(*e - *b).xy();
        (repeats(d.len(), columns), 1, u * columns.abs(), Vec2::ZERO)
    };
    let mut out = Vec::new();
    for r in 0..ny {
        for k in 0..nx {
            if out.len() >= MAX_ARRAY {
                return out;
            }
            out.push(step_x * k as f64 + step_y * r as f64);
        }
    }
    out
}

/// The transform (or repetition) a rotate, scale, flip or array action makes for the changes of
/// the parameters it follows, by graph id.
fn whole(a: &Action, changes: &HashMap<i32, Change>) -> Vec<Op> {
    // The parameter the action's own value comes from, and the one its base point follows.
    let value = |prefix: &str| a.connections.iter().filter(|(_, n)| n.to_ascii_lowercase().starts_with(prefix)).find_map(|(n, _)| changes.get(n));
    let base_of = |c: &Change| match c.new {
        Val::Points(b, _) | Val::Flip(b, _, _) => b.xy(),
        Val::Point(p) => p.xy(),
        Val::Text(_) => Vec2::ZERO,
    };
    let shift = |c: &Change| (delta(c, "BaseX") != 0.0 || delta(c, "BaseY") != 0.0).then(|| Vec2::new(delta(c, "BaseX"), delta(c, "BaseY")));
    let mut out = Vec::new();
    match &a.kind {
        ActionKind::Rotate { .. } => {
            let Some(c) = value("angle") else { return out };
            let base = value("updatedbase").map_or_else(|| base_of(c), base_of);
            if let (Val::Points(b0, e0), Val::Points(b1, e1)) = (c.old, c.new) {
                let turn = angle(*e1 - *b1) - angle(*e0 - *b0);
                if turn != 0.0 {
                    out.push(Op::Map(Mat3::rotate_about(base, turn)));
                }
            }
        }
        ActionKind::Scale { .. } => {
            let (one, x, y) = (value("scale"), value("xscale"), value("yscale"));
            let Some(c) = one.or(x).or(y) else { return out };
            let base = value("updatedbase").map_or_else(|| base_of(c), base_of);
            let (sx, sy) = match (c.kind, c.old, c.new) {
                (ParameterKind::Xy { .. }, Val::Points(b0, e0), Val::Points(b1, e1)) => {
                    let (v0, v1) = (*e0 - *b0, *e1 - *b1);
                    (if x.is_some() { ratio(v1.x, v0.x) } else { 1.0 }, if y.is_some() { ratio(v1.y, v0.y) } else { 1.0 })
                }
                (_, Val::Points(b0, e0), Val::Points(b1, e1)) => {
                    let s = ratio((*e1 - *b1).len(), (*e0 - *b0).len());
                    (s, s)
                }
                _ => (1.0, 1.0),
            };
            if sx != 1.0 || sy != 1.0 {
                out.push(Op::Map(Mat3::translate(base).then_before(Mat3::scale(sx, sy)).then_before(Mat3::translate(-base))));
            }
        }
        ActionKind::Flip => {
            if let Some((Val::Flip(_, _, was), Val::Flip(b, e, is))) = value("flip").map(|c| (c.old, c.new))
                && was != is
            {
                out.push(Op::Map(Mat3::mirror(b.xy(), e.xy())));
            }
        }
        ActionKind::Array { row_offset, column_offset } => {
            let Some(c) = value("end").or_else(|| value("updatedend")) else { return out };
            if let Some(v) = shift(c) {
                out.push(Op::Shift(None, v));
            }
            let at = array_offsets(c, *row_offset, *column_offset);
            if at.len() > 1 {
                out.push(Op::Array(at));
            }
        }
        _ => {}
    }
    out
}

/// How far a move or stretch action moves its objects: the changes its two connections follow, in
/// x and y, by its distance multiplier and angle offset.
fn shift(a: &Action, multiplier: f64, angle_offset: f64, changes: &HashMap<i32, Change>) -> Option<Vec2> {
    let comp = |i: usize| a.connections.get(i).and_then(|(n, name)| changes.get(n).map(|c| delta(c, name))).unwrap_or(0.0);
    // A zero multiplier would move nothing. AutoCAD 2024 moves such an action by the
    // parameter's change and leaves its angle offset out (measured on a stretch action written
    // with multiplier 0, angle offset 1 and group 280 = 1).
    let (mult, angle) = if multiplier == 0.0 { (1.0, 0.0) } else { (multiplier, angle_offset) };
    let v = Vec2::new(comp(0), comp(1)).rotate(angle) * mult;
    (v.is_finite() && v != Vec2::ZERO).then_some(v)
}

/// Whether Forja evaluates actions of this kind. One with a base point of its own is not: no
/// drawing says yet which of its points that is.
pub(super) fn supported(kind: &ActionKind) -> bool {
    !matches!(
        kind,
        ActionKind::PolarStretch | ActionKind::Other { .. } | ActionKind::Rotate { own_base: true } | ActionKind::Scale { own_base: true }
    )
}

/// Whether an action Forja can't evaluate follows parameter `node`: changing it would leave that
/// action undone, so its value stays as it is.
pub(super) fn blocked(m: &DynamicBlock, node: i32) -> bool {
    m.actions.iter().any(|a| !supported(&a.kind) && a.connections.iter().any(|(n, _)| *n == node))
}

/// The indices of `points` inside stretch frame `frame`, or `None` when none is: an object the
/// action selects that lies outside its frame moves whole.
fn inside(frame: &[Vec2], points: impl Iterator<Item = Vec2>) -> Option<Vec<i32>> {
    let idx: Vec<i32> = points.enumerate().filter(|(_, p)| in_frame(frame, *p)).filter_map(|(i, _)| i32::try_from(i).ok()).collect();
    (!idx.is_empty()).then_some(idx)
}

/// The distance from `p` to the segment `a`-`b`, however short (`Line::dist` takes one shorter than
/// `EPS` for its first point). It is measured from `a`, so a short segment far from the origin keeps
/// the digits rounding there would drop.
fn segment_dist(a: Vec2, b: Vec2, p: Vec2) -> f64 {
    let d = b - a;
    let w = p - a;
    let l2 = d.len2();
    let t = if l2 > 0.0 { (w.dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (w - d * t).len()
}

/// Whether point `p` lies inside a stretch frame (two corners, or a polygon). A point on its edge is
/// inside, for a polygon as for two corners: within a billionth of the edge's length of it.
fn in_frame(frame: &[Vec2], p: Vec2) -> bool {
    match frame {
        [a, b] => p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y),
        f if f.len() >= 3 => {
            let mut inside = false;
            let mut j = f.len() - 1;
            for i in 0..f.len() {
                let (Some(pi), Some(pj)) = (f.get(i), f.get(j)) else { break };
                if segment_dist(*pj, *pi, p) <= 1e-9 * pi.dist(*pj) {
                    return true;
                }
                if (pi.y > p.y) != (pj.y > p.y) && p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x {
                    inside = !inside;
                }
                j = i;
            }
            inside
        }
        _ => true,
    }
}

/// The points of a line or polyline of the dynamic block that a stretch moves: those inside the
/// frame where the dynamic block has them, all of them when none is (`None`), as AutoCAD 2024
/// moves them. It doesn't go by the vertex lists the action stores, which a block from another
/// program can get wrong. A polyline's vertices are in its own plane: in the block's when its
/// extrusion is exactly along z (a mirrored one is read flipped into it). Any tilt, however small,
/// moves them by as much as the elevation times the tilt, so a tilted one keeps the stored list.
fn stretched_points(def: &Block, h: Handle, frame: &[Vec2], stored: Option<&Vec<i32>>) -> Option<Vec<i32>> {
    match def.entities.get(h).and_then(|e| framed(e, frame)) {
        Some(points) => points,
        None => stored.cloned(),
    }
}

/// The points of `e` inside `frame` (see [`stretched_points`]; `Some(None)` when none is), or
/// `None` for an object that can't be tested.
fn framed(e: &Entity, frame: &[Vec2]) -> Option<Option<Vec<i32>>> {
    if !(2..=MAX_FRAME_POINTS).contains(&frame.len()) {
        return None;
    }
    let n = e.common.extrusion;
    match &e.kind {
        EntityKind::Line(l) => Some(inside(frame, [l.a.xy(), l.b.xy()].into_iter())),
        EntityKind::LwPolyline(pl) if n.x == 0.0 && n.y == 0.0 => Some(inside(frame, pl.vertices.iter().map(|v| v.p))),
        _ => None,
    }
}

/// The points of `e` a stretch action with `frame` lists: those inside it, or all of them when it
/// moves whole.
pub(super) fn stretched(e: &Entity, frame: &[Vec2]) -> Vec<i32> {
    let points = match &e.kind {
        EntityKind::Line(_) => 2,
        EntityKind::LwPolyline(pl) => i32::try_from(pl.vertices.len()).unwrap_or(i32::MAX),
        _ => 1,
    };
    framed(e, frame).flatten().unwrap_or_else(|| (0..points).collect())
}

/// Parameter value `v` carried by `op`. A stretch moves the points that are in its frame where the
/// dynamic block has them (`home`): AutoCAD evaluates the actions from the block itself, so a
/// point another action has moved out of the frame still follows.
fn carried(v: &Val, home: Option<&Val>, op: &Op, frame: &[Vec2]) -> Val {
    let each = |p: Vec3, at: Vec3| match op {
        Op::Shift(_, d) if frame.is_empty() || in_frame(frame, at.xy()) => p + d.to3(0.0),
        Op::Shift(..) | Op::Array(_) => p,
        Op::Map(m) => m.apply(p.xy()).to3(p.z),
    };
    match (v, home) {
        (Val::Point(p), Some(Val::Point(h))) => Val::Point(each(*p, *h)),
        (Val::Point(p), _) => Val::Point(each(*p, *p)),
        (Val::Points(b, e), Some(Val::Points(hb, he))) => Val::Points(each(*b, *hb), each(*e, *he)),
        (Val::Points(b, e), _) => Val::Points(each(*b, *b), each(*e, *e)),
        (Val::Flip(b, e, f), Some(Val::Flip(hb, he, _))) => Val::Flip(each(*b, *hb), each(*e, *he), *f),
        (Val::Flip(b, e, f), _) => Val::Flip(each(*b, *b), each(*e, *e), *f),
        (Val::Text(_), _) => v.clone(),
    }
}

/// The order the actions run in: one that changes a parameter before those that follow it, else as
/// the block lists them (also for parameters that carry each other in a ring).
fn order(m: &DynamicBlock) -> Vec<usize> {
    let param_of: HashMap<Handle, i32> = m.parameters.iter().map(|p| (p.handle, p.node)).collect();
    // For each action: the parameters it carries; for each parameter: the actions following it.
    let carries: Vec<BTreeSet<i32>> = m.actions.iter().map(|a| a.selection.iter().filter_map(|h| param_of.get(h)).copied().collect()).collect();
    let mut followers: HashMap<i32, BTreeSet<usize>> = HashMap::new();
    for (i, a) in m.actions.iter().enumerate() {
        for (n, _) in &a.connections {
            followers.entry(*n).or_default().insert(i);
        }
    }
    // Pairs are bounded: a hostile block could otherwise list every parameter in every action.
    let mut budget = 200_000usize;
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); m.actions.len()];
    let mut waiting = vec![0usize; m.actions.len()];
    for (i, nodes) in carries.iter().enumerate() {
        for j in nodes.iter().filter_map(|n| followers.get(n)).flatten() {
            if *j == i || budget == 0 {
                continue;
            }
            budget -= 1;
            if let (Some(l), Some(w)) = (after.get_mut(i), waiting.get_mut(*j)) {
                l.push(*j);
                *w += 1;
            }
        }
    }
    let mut ready: BinaryHeap<std::cmp::Reverse<usize>> =
        (0..m.actions.len()).filter(|i| waiting.get(*i) == Some(&0)).map(std::cmp::Reverse).collect();
    let mut out = Vec::new();
    while let Some(std::cmp::Reverse(i)) = ready.pop() {
        out.push(i);
        for j in after.get(i).into_iter().flatten() {
            if let Some(w) = waiting.get_mut(*j) {
                *w -= 1;
                if *w == 0 {
                    ready.push(std::cmp::Reverse(*j));
                }
            }
        }
    }
    let done: HashSet<usize> = out.iter().copied().collect();
    out.extend((0..m.actions.len()).filter(|i| !done.contains(i)));
    out
}

/// What the parameters of a dynamic block and its actions come to.
#[derive(Debug, Default)]
pub(super) struct Outcome {
    /// Every parameter's value.
    pub values: BTreeMap<i32, Val>,
    /// What happens to each of the block's objects, in order.
    pub ops: HashMap<Handle, Vec<Op>>,
}

/// Where a parameter's own change comes from while the actions run.
enum Target<'a> {
    /// The value it must end up with.
    Value(&'a Val),
    Own(&'a Own),
}

/// Run the actions of `m` from parameter values `start`, giving each parameter its own change as
/// `target` says; `home` has the values of the dynamic block itself. With `def`, also what happens
/// to its objects.
fn run<'t>(
    m: &DynamicBlock,
    start: &BTreeMap<i32, Val>,
    home: &BTreeMap<i32, Val>,
    target: &dyn Fn(i32) -> Option<Target<'t>>,
    def: Option<&Block>,
) -> (Outcome, BTreeMap<i32, Own>) {
    let kinds: HashMap<i32, &Parameter> = m.parameters.iter().map(|p| (p.node, p)).collect();
    let param_of: HashMap<Handle, i32> = m.parameters.iter().map(|p| (p.handle, p.node)).collect();
    // Each parameter as its carriers leave it, and as its own change leaves it once an action
    // follows it (from then on it is settled).
    let mut before: BTreeMap<i32, Val> = start.clone();
    let mut after: BTreeMap<i32, Val> = BTreeMap::new();
    let mut owns: BTreeMap<i32, Own> = BTreeMap::new();
    let settle = |node: i32, before: &BTreeMap<i32, Val>, after: &mut BTreeMap<i32, Val>, owns: &mut BTreeMap<i32, Own>| {
        if after.contains_key(&node) {
            return;
        }
        let (Some(p), Some(from)) = (kinds.get(&node), before.get(&node)) else { return };
        let change = match target(node) {
            Some(Target::Value(v)) => own(&p.kind, from, v),
            Some(Target::Own(o)) => Some(o.clone()),
            None => None,
        };
        after.insert(node, change.as_ref().map_or_else(|| from.clone(), |o| with(from, o)));
        if let Some(o) = change {
            owns.insert(node, o);
        }
    };
    let mut out = Outcome::default();
    for i in order(m) {
        let Some(a) = m.actions.get(i).filter(|a| supported(&a.kind) && !matches!(a.kind, ActionKind::Lookup { .. })) else { continue };
        for (n, _) in &a.connections {
            settle(*n, &before, &mut after, &mut owns);
        }
        let changes: HashMap<i32, Change> = a
            .connections
            .iter()
            .filter_map(|(n, _)| {
                let p = kinds.get(n)?;
                // A chained parameter's actions also follow what other actions did to it.
                let old = if p.chain { start.get(n) } else { before.get(n) }?;
                Some((*n, Change { kind: &p.kind, old, new: after.get(n)? }))
            })
            .collect();
        let (ops, frame, stored): (Vec<Op>, &[Vec2], &[(Handle, Vec<i32>)]) = match &a.kind {
            ActionKind::Stretch { frame, vertices, multiplier, angle_offset } => {
                (shift(a, *multiplier, *angle_offset, &changes).map(|v| Op::Shift(None, v)).into_iter().collect(), frame, vertices)
            }
            ActionKind::Move { multiplier, angle_offset } => {
                (shift(a, *multiplier, *angle_offset, &changes).map(|v| Op::Shift(None, v)).into_iter().collect(), &[], &[])
            }
            _ => (whole(a, &changes), &[], &[]),
        };
        if ops.is_empty() {
            continue;
        }
        // The action's vertex lists by handle, and each object of its selection once: a selection
        // that repeats a handle must not copy its list again and again (CWE-400).
        let stored: HashMap<Handle, &Vec<i32>> = stored.iter().rev().map(|(h, i)| (*h, i)).collect();
        let stretch = matches!(a.kind, ActionKind::Stretch { .. });
        let mut handled: HashSet<Handle> = HashSet::new();
        for h in a.selection.iter().filter(|h| handled.insert(**h)) {
            if let Some(node) = param_of.get(h) {
                if after.contains_key(node) {
                    continue;
                }
                if let Some(v) = before.get(node).cloned() {
                    let v = ops.iter().fold(v, |v, op| carried(&v, home.get(node), op, frame));
                    before.insert(*node, v);
                }
                continue;
            }
            let Some(def) = def else { continue };
            let points = if stretch { stretched_points(def, *h, frame, stored.get(h).copied()) } else { None };
            out.ops.entry(*h).or_default().extend(ops.iter().map(|op| match op {
                Op::Shift(None, v) => Op::Shift(points.clone(), *v),
                op => op.clone(),
            }));
        }
    }
    for p in &m.parameters {
        settle(p.node, &before, &mut after, &mut owns);
    }
    out.values = after;
    (out, owns)
}

/// Evaluate `m` (objects of block `def`) for a reference whose parameters have `recorded` values,
/// after setting the parameters in `set` to theirs. `home` has the block's own values. Starts
/// from the block itself, or, with `from_recorded`, from what the reference already shows.
pub(super) fn evaluate(
    m: &DynamicBlock,
    def: &Block,
    home: &BTreeMap<i32, Val>,
    recorded: &BTreeMap<i32, Val>,
    set: &BTreeMap<i32, Val>,
    from_recorded: bool,
) -> Outcome {
    if from_recorded {
        return run(m, recorded, home, &|n| set.get(&n).map(Target::Value), Some(def)).0;
    }
    // The reference's own changes so far, then the new values against where its parameters were
    // carried to.
    let (_, mut owns) = run(m, home, home, &|n| recorded.get(&n).map(Target::Value), None);
    let (_, new) = run(m, home, home, &|n| set.get(&n).or_else(|| recorded.get(&n)).map(Target::Value), None);
    // A changed position is measured with the other changes in place; the parameters not set keep
    // the change they had.
    for (n, o) in new {
        if set.contains_key(&n) {
            owns.insert(n, o);
        }
    }
    run(m, home, home, &|n| owns.get(&n).map(Target::Own), Some(def)).0
}

/// Move `e` by `v`: the listed vertices of a line or polyline, else the whole object.
fn move_entity(e: &mut Entity, vertices: Option<&[i32]>, v: Vec2) {
    match (&mut e.kind, vertices) {
        (EntityKind::LwPolyline(pl), Some(idx)) => {
            for i in idx {
                if let Some(p) = usize::try_from(*i).ok().and_then(|i| pl.vertices.get_mut(i)) {
                    p.p += v;
                }
            }
        }
        (EntityKind::Line(l), Some(idx)) => {
            for i in idx {
                match i {
                    0 => l.a = l.a + v.to3(0.0),
                    1 => l.b = l.b + v.to3(0.0),
                    _ => {}
                }
            }
        }
        _ => e.kind.transform(&Mat3::translate(v)),
    }
}

/// Transform `e` by `m`: a circle or arc scaled differently in x and y becomes the ellipse it is.
fn map_entity(e: &mut Entity, m: &Mat3) {
    let even = (m.a * m.a + m.b * m.b - m.c * m.c - m.d * m.d).abs() <= 1e-9 * (m.a * m.a + m.b * m.b).max(1e-12);
    let ellipse = |center: Vec3, r: f64, start: f64, end: f64| {
        let g = forja_geom::Ellipse { center: center.xy(), major: Vec2::new(r, 0.0), ratio: 1.0, start, end }.transformed(m);
        EntityKind::Ellipse(crate::Ellipse { center: g.center.to3(center.z), major: g.major.to3(0.0), ratio: g.ratio, start: g.start, end: g.end })
    };
    match &e.kind {
        EntityKind::Circle(c) if !even => e.kind = ellipse(c.center, c.radius, 0.0, forja_geom::TAU),
        EntityKind::Arc(a) if !even => e.kind = ellipse(a.center, a.radius, a.start, a.end),
        _ => e.kind.transform(m),
    }
}

/// Object `e` after `ops`: the object itself, or its copies when an array repeats it (at most
/// `room` of them).
pub(super) fn applied(e: Entity, ops: &[Op], room: usize) -> Vec<Entity> {
    let mut out = vec![e];
    for op in ops {
        match op {
            Op::Shift(idx, v) => out.iter_mut().for_each(|e| move_entity(e, idx.as_deref(), *v)),
            Op::Map(m) => out.iter_mut().for_each(|e| map_entity(e, m)),
            Op::Array(at) => {
                let mut all = Vec::new();
                'copies: for e in &out {
                    for v in at {
                        if all.len() >= room.max(1) {
                            break 'copies;
                        }
                        let mut c = e.clone();
                        move_entity(&mut c, None, *v);
                        all.push(c);
                    }
                }
                out = all;
            }
        }
    }
    out
}

/// Most objects the array actions of one reference make.
pub(super) const ROOM: usize = MAX_ARRAY;
