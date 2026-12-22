//! A small drawing painted the way the drawing area paints, for the Options dialog: the same
//! background, grid, crosshair, marker and grips, so what is set there is what is got here.

use super::cursor::{crosshair_lines, draw_snap_marker};
use super::draw::{dashed_rect, selection_area_fill};
use super::grid::grid_dot;
use super::{CadApp, Color32, Rect, Shape, SnapHit, Stroke, Tokens, Vec2, pos2, snap, vec2};
use crate::theme::{GridStyle, canvas_prefs};

/// Which part of the drawing area the sample is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    /// Background, grid and crosshair over a plan.
    Area,
    /// An object snap marker on a corner, inside the aperture.
    Snap,
    /// A selected object with its grips, and the pick box.
    Selection,
    /// A window and a crossing selection.
    Effects,
}

/// Paint the sample in `rect`.
pub(crate) fn preview(app: &CadApp, p: &egui::Painter, rect: Rect, subject: Subject) {
    let p = &p.with_clip_rect(rect.intersect(p.clip_rect()));
    let t = Tokens::get();
    let s = &app.session.settings;
    p.rect_filled(rect, 6.0, t.canvas);
    grid(p, rect, i64::from(s.gridmajor.max(1)), &t);
    let c = rect.center();
    let ink = Stroke::new(1.6, t.canvas_ink);
    let wall = Rect::from_center_size(c - vec2(rect.width() * 0.2, 0.0), vec2(rect.width() * 0.36, rect.height() * 0.62));
    let part = Rect::from_center_size(c + vec2(rect.width() * 0.22, 0.0), vec2(rect.width() * 0.2, rect.height() * 0.5));
    plan(p, wall, ink);
    match subject {
        Subject::Area => {
            p.circle_stroke(part.center(), part.height() * 0.46, ink);
            p.circle_stroke(part.center(), part.height() * 0.2, ink);
            crosshair(app, p, rect, c + vec2(rect.width() * 0.05, rect.height() * 0.08), &t);
        }
        Subject::Snap => {
            let at = part.center();
            p.line_segment([pos2(at.x, at.y), pos2(rect.right(), at.y - rect.height() * 0.3)], ink);
            p.line_segment([pos2(at.x, at.y), pos2(rect.right(), at.y + rect.height() * 0.38)], ink);
            let aperture = s.aperture as f32;
            p.rect_stroke(Rect::from_center_size(at, vec2(aperture, aperture) * 2.0), 0.0, Stroke::new(1.0, t.crosshair), egui::StrokeKind::Middle);
            draw_snap_marker(p, at, &SnapHit { point: Vec2::ZERO, mode: snap::mode::END, name: "Endpoint", viewport: None, deferred: None });
        }
        Subject::Selection => {
            p.rect_stroke(part, 0.0, Stroke::new(2.4, t.selection), egui::StrokeKind::Middle);
            if s.grips > 0 {
                let side = s.gripsize as f32 * 2.0;
                let ring = Stroke::new(1.0, Color32::from_rgb(0x10, 0x30, 0x80));
                for at in [part.left_top(), part.right_top(), part.left_bottom(), part.right_bottom(), part.center()] {
                    p.rect(Rect::from_center_size(at, vec2(side, side)), 0.0, t.grip, ring, egui::StrokeKind::Middle);
                }
            }
            crosshair(app, p, rect, c + vec2(rect.width() * 0.05, rect.height() * 0.08), &t);
        }
        Subject::Effects => {
            p.rect_stroke(part, 0.0, ink, egui::StrokeKind::Middle);
            let window = wall.expand(10.0);
            if let Some(fill) = selection_area_fill(s, false) {
                p.rect_filled(window, 0.0, fill);
            }
            p.rect_stroke(window, 0.0, Stroke::new(1.0, t.window_stroke), egui::StrokeKind::Middle);
            let crossing = part.translate(vec2(part.width() * 0.45, -part.height() * 0.25));
            if let Some(fill) = selection_area_fill(s, true) {
                p.rect_filled(crossing, 0.0, fill);
            }
            p.extend(dashed_rect(rect, crossing, Stroke::new(1.0, t.crossing_stroke), 5.0, 4.0));
        }
    }
}

/// The crosshair and its pick box as they follow the pointer.
fn crosshair(app: &CadApp, p: &egui::Painter, rect: Rect, at: egui::Pos2, t: &Tokens) {
    crosshair_lines(app, p, rect, at, true, t.crosshair);
}

fn grid(p: &egui::Painter, rect: Rect, major: i64, t: &Tokens) {
    let dots = canvas_prefs().grid_style == GridStyle::Dots;
    let step = if dots { 14.0 } else { 12.0 };
    let origin = rect.left_bottom();
    let (cols, rows) = ((rect.width() / step) as i64, (rect.height() / step) as i64);
    let mut shapes = Vec::new();
    if dots {
        for i in 0..=cols {
            for j in 0..=rows {
                let at = origin + vec2(i as f32 * step, -(j as f32) * step);
                grid_dot(&mut shapes, at, i % major == 0 && j % major == 0, t);
            }
        }
    } else {
        let stroke = |i: i64| Stroke::new(1.0, if i % major == 0 { t.grid_major } else { t.grid_minor });
        for i in 0..=cols {
            let x = origin.x + i as f32 * step;
            shapes.push(Shape::line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke(i)));
        }
        for j in 0..=rows {
            let y = origin.y - j as f32 * step;
            shapes.push(Shape::line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke(j)));
        }
    }
    p.extend(shapes);
}

/// Two rooms with a door between them.
fn plan(p: &egui::Painter, r: Rect, ink: Stroke) {
    p.rect_stroke(r, 0.0, ink, egui::StrokeKind::Middle);
    let x = r.left() + r.width() * 0.58;
    let door = r.height() * 0.34;
    let hinge = pos2(x, r.bottom() - door);
    p.line_segment([pos2(x, r.top()), hinge], ink);
    let thin = Stroke::new(1.0, ink.color);
    p.line_segment([hinge, hinge + vec2(door, 0.0)], thin);
    let arc = (0..=16).map(|i| {
        let a = f32::from(i as u8) / 16.0 * std::f32::consts::FRAC_PI_2;
        hinge + vec2(a.cos(), a.sin()) * door
    });
    p.line(arc.collect(), thin);
}
