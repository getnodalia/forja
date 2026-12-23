//! What makes a block dynamic, drawn in the Block Editor: its parameters as dimensions with their
//! labels, its actions as chips where they were placed and its grips where a reference shows them.
//! A click on a label or a chip picks that parameter or action in the Block Authoring palette.
//! With BVMODE 1 what the visibility state hides is seen dimmed.

use std::sync::Arc;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2 as Offset, pos2, vec2};
use forja_engine::blockedit::BlockElements;
use forja_engine::doc::Handle;
use forja_engine::doc::dynblock::author::BlockGrip;
use forja_engine::doc::dynblock::{Action, ActionKind, GripPart, GripShape, ParameterKind};
use forja_engine::geom::Vec2;
use forja_render::DisplayList;

use super::{Look, Xf, draw_highlight};
use crate::CadApp;
use crate::block_authoring::{action_icon, needs_action, parameter_icon};
use crate::theme::Tokens;

/// Most objects drawn dimmed.
const MAX_DIMMED: usize = 20_000;
/// The side of an action's chip, in points.
const CHIP: f32 = 24.0;

/// What the Block Editor's canvas and palette show, worked out once per drawing revision.
#[derive(Clone, Default)]
pub struct Cache {
    key: (u64, u64),
    elements: Option<Arc<BlockElements>>,
    dimmed: Vec<Handle>,
    /// The dimmed objects' display list and the zoom band it was made for.
    list: Option<(i64, Arc<DisplayList>)>,
    /// Where each label and chip was drawn last, topmost last.
    hits: Vec<(i32, Rect)>,
    /// The parameter or action picked, by its node.
    pub selected: Option<i32>,
}

/// The parameters, actions and grips of the block in the Block Editor; `None` with it closed.
pub(crate) fn elements(app: &mut CadApp) -> Option<Arc<BlockElements>> {
    let st = app.session.state().ok()?;
    let key = (st.uid, st.revision);
    if app.canvas.block.key != key {
        let elements = st.block_author_elements().map(Arc::new);
        let dimmed = st.dimmed_objects();
        let was = std::mem::take(&mut app.canvas.block);
        // What is picked stays picked while it exists.
        let exists = |n: &i32| {
            elements.as_ref().is_some_and(|e| e.parameters.iter().any(|p| p.parameter.node == *n) || e.actions.iter().any(|a| a.node == *n))
        };
        let selected = was.selected.filter(|n| was.key.0 == key.0 && exists(n));
        app.canvas.block = Cache { key, dimmed, selected, elements, ..Cache::default() };
    }
    app.canvas.block.elements.clone()
}

/// The parameter or action whose label or chip is at `at`.
pub(super) fn hit(app: &CadApp, at: Option<Pos2>) -> Option<i32> {
    let at = at?;
    app.canvas.block.hits.iter().rev().find(|(_, r)| r.contains(at)).map(|(n, _)| *n)
}

/// Draws one element: where, in which colours.
struct Pen<'a> {
    p: &'a Painter,
    xf: &'a Xf,
    line: Stroke,
    ink: Color32,
    back: Color32,
}

impl Pen<'_> {
    /// `text` centred at `at` over a plate that keeps the drawing from showing through.
    fn label(&self, at: Pos2, text: &str, warn: Option<Color32>) -> Rect {
        let galley = self.p.layout_no_wrap(text.to_string(), crate::theme::body(), self.ink);
        let mark = if warn.is_some() { 16.0 } else { 0.0 };
        let plate = Rect::from_center_size(at, galley.size() + vec2(10.0 + mark, 4.0));
        self.p.rect_filled(plate, crate::theme::ROW_RADIUS, self.back);
        self.p.galley(pos2(plate.left() + 5.0 + mark, plate.top() + 2.0), galley, self.ink);
        if let Some(c) = warn {
            warning(self.p, pos2(plate.left() + 11.0, plate.center().y), c);
        }
        plate
    }

    /// A dimension from `a` to `b`, its line parallel to them through `through`, with extension
    /// lines and arrows.
    fn span(&self, a: Pos2, b: Pos2, through: Pos2) {
        let d = b - a;
        if d.length() < 1e-3 {
            return;
        }
        let u = d / d.length();
        let n = vec2(-u.y, u.x);
        let off = n * (through - a).dot(n);
        let (from, to) = (a + off, b + off);
        for (p, q) in [(a, from), (b, to)] {
            if (q - p).length() > 1.0 {
                self.p.line_segment([p, q + off.normalized() * 4.0], self.line);
            }
        }
        self.p.line_segment([from, to], self.line);
        self.arrow(from, -u);
        self.arrow(to, u);
    }

    /// An arrowhead with its tip at `tip`, pointing along `u`.
    fn arrow(&self, tip: Pos2, u: Offset) {
        let n = vec2(-u.y, u.x);
        let pts = vec![tip, tip - u * 9.0 + n * 3.0, tip - u * 9.0 - n * 3.0];
        self.p.add(Shape::convex_polygon(pts, self.line.color, Stroke::NONE));
    }

    /// The angle a rotation turns by, from the direction of `zero` counterclockwise to `end`.
    fn turn(&self, c: Vec2, zero: Vec2, end: Vec2) {
        let (start, r) = ((zero - c).angle(), (end - c).len());
        let sweep = ((end - c).angle() - start).rem_euclid(std::f64::consts::TAU);
        self.p.line_segment([self.xf.to_screen(c), self.xf.to_screen(c + Vec2::from_angle(start) * r)], self.line);
        self.p.line_segment([self.xf.to_screen(c), self.xf.to_screen(end)], self.line);
        // With no angle of its own the whole circle it turns through.
        let sweep = if sweep < 1e-6 { std::f64::consts::TAU } else { sweep };
        const STEPS: u32 = 48;
        let pts: Vec<Pos2> =
            (0..=STEPS).map(|i| self.xf.to_screen(c + Vec2::from_angle(start + sweep * f64::from(i) / f64::from(STEPS)) * r)).collect();
        if let [.., before, tip] = pts[..]
            && (tip - before).length() > 1e-3
        {
            self.arrow(tip, (tip - before).normalized());
        }
        self.p.add(Shape::line(pts, self.line));
    }

    /// A parameter that is one point: a mark there, joined to its label.
    fn mark(&self, at: Pos2, label: Pos2) {
        if (label - at).length() > 14.0 {
            self.p.line_segment([at, label], self.line);
        }
        for d in [vec2(5.0, 5.0), vec2(5.0, -5.0)] {
            self.p.line_segment([at - d, at + d], self.line);
        }
    }
}

/// A warning mark centred at `c`: the parameter does nothing yet.
pub(crate) fn warning(p: &Painter, c: Pos2, color: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(0.0, -6.0), c + vec2(6.5, 5.5), c + vec2(-6.5, 5.5)], color, Stroke::NONE));
    // The bang reads on the light theme's dark mark as on the bright one.
    let ink = if egui::Rgba::from(color).intensity() > 0.3 { Color32::from_rgb(0x20, 0x18, 0x08) } else { Color32::WHITE };
    p.line_segment([c + vec2(0.0, -2.0), c + vec2(0.0, 1.6)], Stroke::new(1.5, ink));
    p.circle_filled(c + vec2(0.0, 3.8), 0.9, ink);
}

/// Draw everything that makes the block dynamic over the drawing.
pub(super) fn paint(app: &mut CadApp, p: &Painter, xf: &Xf) {
    let Some(all) = elements(app) else { return };
    dim(app, p, xf);
    let t = Tokens::get();
    let selected = app.canvas.block.selected;
    let mut hits = Vec::with_capacity(all.parameters.len() + all.actions.len());
    for e in &all.parameters {
        let node = e.parameter.node;
        let on = selected == Some(node);
        let ink = if on { t.accent } else { t.canvas_ink };
        let pen = Pen { p, xf, line: Stroke::new(if on { 2.0 } else { 1.0 }, ink), ink, back: t.canvas.gamma_multiply(0.92) };
        let warn = needs_action(&all, node).then_some(t.canvas_warn());
        let label = e.label_at.map(|v| v.xy());
        hits.extend(parameter(&pen, &e.parameter.kind, label, warn).into_iter().map(|r| (node, r)));
    }
    let gs = app.session.settings.gripsize as f32;
    for g in &all.grips {
        grip(p, xf, &all, g, gs, t.grip_dyn);
    }
    for a in &all.actions {
        let on = selected == Some(a.node);
        if on {
            frame(p, xf, a, t.accent);
        }
        hits.push((a.node, chip(p, xf, a, on)));
    }
    app.canvas.block.hits = hits;
}

/// Draw a parameter; returns where its labels are.
fn parameter(pen: &Pen, kind: &ParameterKind, label: Option<Vec2>, warn: Option<Color32>) -> Vec<Rect> {
    use ParameterKind as K;
    let xf = pen.xf;
    let mid = |a: Vec2, b: Vec2| (a + b) * 0.5;
    match kind {
        K::Linear { base, end, label: name, .. } | K::Polar { base, end, label: name, .. } => {
            let (a, b) = (base.xy(), end.xy());
            let at = xf.to_screen(label.unwrap_or_else(|| mid(a, b)));
            pen.span(xf.to_screen(a), xf.to_screen(b), at);
            vec![pen.label(at, name, warn)]
        }
        K::Xy { base, end, x_label, y_label, .. } => {
            let (a, b) = (base.xy(), end.xy());
            // The horizontal distance outside the bottom of the box and the vertical one beside it.
            let (sa, sb) = (xf.to_screen(a), xf.to_screen(b));
            let corner = xf.to_screen(Vec2::new(b.x, a.y));
            let centre = sa + (sb - sa) * 0.5;
            let away = |from: Pos2, to: Pos2| {
                let m = from + (to - from) * 0.5;
                let d = m - centre;
                m + if d.length() > 1e-3 { d.normalized() * 26.0 } else { vec2(0.0, 26.0) }
            };
            let (x_at, y_at) = (away(sa, corner), away(corner, sb));
            pen.span(sa, corner, x_at);
            pen.span(corner, sb, y_at);
            vec![pen.label(x_at, x_label, warn), pen.label(y_at, y_label, None)]
        }
        K::Rotation { base, end, zero, label: name, .. } => {
            pen.turn(base.xy(), zero.xy(), end.xy());
            vec![pen.label(xf.to_screen(label.unwrap_or_else(|| end.xy())), name, warn)]
        }
        K::Flip { base, end, label: name, .. } => {
            let (a, b) = (xf.to_screen(base.xy()), xf.to_screen(end.xy()));
            let mut dashes = Vec::new();
            Shape::dashed_line_many(&[a, b], pen.line, 8.0, 4.0, &mut dashes);
            pen.p.extend(dashes);
            vec![pen.label(xf.to_screen(label.unwrap_or_else(|| mid(base.xy(), end.xy()))), name, warn)]
        }
        K::Point { at, label: name, .. } | K::Visibility { at, label: name, .. } | K::Lookup { at, label: name, .. } => {
            let mark = xf.to_screen(at.xy());
            // A label on the mark itself goes beside it.
            let mut on = xf.to_screen(label.unwrap_or_else(|| at.xy()));
            if (on - mark).length() < 14.0 {
                on = mark + vec2(0.0, -22.0);
            }
            pen.mark(mark, on);
            let icon = parameter_icon(kind);
            let r = pen.label(on + vec2(10.0, 0.0), name, warn);
            let side = Rect::from_center_size(pos2(r.left() - 11.0, r.center().y), vec2(18.0, 18.0));
            pen.p.rect_filled(side.expand(2.0), crate::theme::ROW_RADIUS, pen.back);
            crate::icons::paint_tool(pen.p, side, icon, false);
            vec![r.union(side)]
        }
        K::Alignment { base, end } => {
            pen.p.line_segment([xf.to_screen(base.xy()), xf.to_screen(end.xy())], pen.line);
            vec![]
        }
        K::BasePoint { at } => {
            pen.p.circle_stroke(xf.to_screen(at.xy()), 7.0, pen.line);
            vec![]
        }
        K::Other { .. } => vec![],
    }
}

/// A block's grip as a reference will show it.
fn grip(p: &Painter, xf: &Xf, all: &BlockElements, g: &BlockGrip, gs: f32, color: Color32) {
    use ParameterKind as K;
    let Some(owner) = all.parameters.iter().find(|e| e.parameter.node == g.parameter) else { return };
    let c = xf.to_screen(g.at.xy());
    let mut ahead = vec2(1.0, 0.0);
    let shape = match &owner.parameter.kind {
        K::Linear { base, end, .. } => {
            ahead = xf.to_screen(end.xy()) - xf.to_screen(base.xy());
            if g.part == GripPart::Base {
                ahead = -ahead;
            }
            GripShape::Linear
        }
        K::Rotation { .. } => GripShape::Rotation,
        K::Flip { base, end, .. } => {
            ahead = (xf.to_screen(end.xy()) - xf.to_screen(base.xy())).rot90();
            GripShape::Flip
        }
        K::Visibility { .. } | K::Lookup { .. } => GripShape::List,
        _ => GripShape::Point,
    };
    crate::dyngrips::paint_shape(p, shape, crate::dyngrips::shape_outline(shape, c, ahead, gs), color);
}

/// The frame of a stretch.
fn frame(p: &Painter, xf: &Xf, a: &Action, color: Color32) {
    let ActionKind::Stretch { frame, .. } = &a.kind else { return };
    let Some(first) = frame.first() else { return };
    let pts: Vec<Pos2> = frame.iter().chain([first]).map(|v| xf.to_screen(*v)).collect();
    let mut dashes = Vec::new();
    Shape::dashed_line_many(&pts, Stroke::new(1.5, color), 6.0, 4.0, &mut dashes);
    p.extend(dashes);
}

/// An action's chip: its tool's icon, and its name beside it while it is picked.
fn chip(p: &Painter, xf: &Xf, a: &Action, on: bool) -> Rect {
    let t = Tokens::get();
    let r = Rect::from_center_size(xf.to_screen(a.at.xy()), vec2(CHIP, CHIP));
    p.rect_filled(r, crate::theme::ROW_RADIUS, if on { t.tab_active } else { t.panel });
    if on {
        p.rect_stroke(r, crate::theme::ROW_RADIUS, Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        let galley = p.layout_no_wrap(a.name.clone(), crate::theme::body(), t.accent);
        let plate = Rect::from_min_size(pos2(r.right() + 4.0, r.center().y - galley.size().y / 2.0 - 2.0), galley.size() + vec2(10.0, 4.0));
        p.rect_filled(plate, crate::theme::ROW_RADIUS, t.canvas.gamma_multiply(0.92));
        p.galley(plate.min + vec2(5.0, 2.0), galley, t.accent);
    }
    crate::icons::paint_tool(p, r.shrink(3.0), action_icon(&a.kind), false);
    r
}

/// What the visibility state hides, drawn over in the background's colour so it looks faded.
fn dim(app: &mut CadApp, p: &Painter, xf: &Xf) {
    if app.canvas.block.dimmed.is_empty() {
        return;
    }
    let band = xf.scale.max(1e-300).log2().round() as i64;
    if app.canvas.block.list.as_ref().is_none_or(|(b, _)| *b != band) {
        let Ok(d) = app.session.doc() else { return };
        let opts = forja_render::Options { tolerance: 0.5 / xf.scale.max(1e-12), ..Default::default() };
        let of = app.canvas.block.dimmed.iter().take(MAX_DIMMED).filter_map(|h| d.entity(*h)).map(|e| e.as_ref());
        let list = Arc::new(forja_render::build_entities(d, of, &opts));
        app.canvas.block.list = Some((band, list));
    }
    if let Some((_, list)) = &app.canvas.block.list {
        let all: Vec<usize> = (0..list.prims.len()).collect();
        draw_highlight(p, xf, list, &all, Tokens::get().canvas.gamma_multiply(0.7), Look { width: 3.0, dashed: false });
    }
}
