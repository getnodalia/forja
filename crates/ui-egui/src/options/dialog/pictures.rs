//! The drawings on the cards of the Options dialog, on the shared sheet of 120 by 64 units.

use egui::Color32;
use nodalia_theme::engineering::preferences::pictures::Sheet;

use crate::theme::{GridStrength, Tokens};

/// A plan on the background `bg`, with the ink the drawing area would take on it.
pub(super) fn background(bg: Color32) -> impl Fn(&Sheet) {
    move |p| {
        let t = Tokens::DARK.with_model_background(bg);
        p.rect(0.0, 0.0, 120.0, 64.0, 3.0, bg);
        for i in 1..10 {
            p.line((i as f32 * 12.0, 1.0), (i as f32 * 12.0, 63.0), 0.6, t.grid_major);
        }
        for i in 1..6 {
            p.line((1.0, i as f32 * 12.0 - 4.0), (119.0, i as f32 * 12.0 - 4.0), 0.6, t.grid_major);
        }
        p.path(&[(28.0, 14.0), (92.0, 14.0), (92.0, 50.0), (28.0, 50.0), (28.0, 14.0)], 1.6, t.canvas_ink);
        p.path(&[(64.0, 14.0), (64.0, 34.0)], 1.6, t.canvas_ink);
        p.path(&[(64.0, 34.0), (80.0, 34.0)], 1.0, t.canvas_ink);
    }
}

pub(super) fn motion_system(p: &Sheet) {
    p.frame(30.0, 10.0, 60.0, 36.0, 4.0, 2.0, p.faint());
    p.rect(52.0, 48.0, 16.0, 5.0, 1.0, p.faint());
    for (x, ink) in [(44.0, p.soft()), (54.0, p.faint()), (66.0, p.accent())] {
        p.dot(x, 28.0, 6.0, ink);
    }
}

fn wheel(p: &Sheet, zoom_in: bool) {
    // The mouse, with the wheel turning up.
    p.rect(20.0, 10.0, 28.0, 44.0, 14.0, p.soft());
    p.rect(32.0, 18.0, 4.0, 12.0, 2.0, p.accent());
    p.path(&[(56.0, 40.0), (56.0, 24.0)], 2.0, p.accent());
    p.shape(&[(51.0, 25.0), (61.0, 25.0), (56.0, 17.0)], p.accent());
    let r = if zoom_in { 17.0 } else { 7.0 };
    p.frame(88.0 - r, 32.0 - r, 2.0 * r, 2.0 * r, 1.0, if zoom_in { 2.4 } else { 1.4 }, p.ink());
    if !zoom_in {
        p.frame(71.0, 15.0, 34.0, 34.0, 1.0, 0.8, p.faint());
    }
}

pub(super) fn wheel_in(p: &Sheet) {
    wheel(p, true);
}

pub(super) fn wheel_out(p: &Sheet) {
    wheel(p, false);
}

pub(super) fn enter_key(p: &Sheet) {
    p.rect(42.0, 12.0, 36.0, 40.0, 5.0, p.soft());
    p.path(&[(67.0, 22.0), (67.0, 34.0), (54.0, 34.0)], 2.4, p.accent());
    p.shape(&[(55.0, 28.5), (55.0, 39.5), (48.0, 34.0)], p.accent());
}

fn menu(p: &Sheet, x: f32, w: f32) {
    p.rect(x, 9.0, w, 46.0, 4.0, p.soft());
    for i in 0..4 {
        let y = 14.0 + i as f32 * 10.0;
        if i == 1 {
            p.rect(x + 3.0, y - 2.0, w - 6.0, 9.0, 2.0, p.accent());
        }
        let ink = if i == 1 { nodalia_theme::for_egui::color(p.look().palette.text_on_accent) } else { p.ink() };
        p.rect(x + 7.0, y + 1.0, (w - 14.0) * [0.9, 0.6, 0.75, 0.5][i], 3.0, 1.5, ink);
    }
}

pub(super) fn shortcut_menu(p: &Sheet) {
    menu(p, 38.0, 46.0);
}

pub(super) fn menu_or_enter(p: &Sheet) {
    menu(p, 14.0, 42.0);
    p.line((64.0, 14.0), (64.0, 50.0), 1.0, p.faint());
    p.path(&[(100.0, 22.0), (100.0, 34.0), (84.0, 34.0)], 2.4, p.accent());
    p.shape(&[(85.0, 28.5), (85.0, 39.5), (78.0, 34.0)], p.accent());
}

/// A circle drawn again beside the first.
pub(super) fn repeat(p: &Sheet) {
    p.ring(40.0, 32.0, 14.0, 2.0, p.faint());
    p.ring(80.0, 32.0, 14.0, 2.4, p.accent());
    p.path(&[(54.0, 10.0), (66.0, 10.0)], 2.0, p.ink());
    p.shape(&[(65.0, 5.5), (65.0, 14.5), (72.0, 10.0)], p.ink());
}

/// The crosshair `percent` of the height of the drawing area.
pub(super) fn crosshair(percent: f64) -> impl Fn(&Sheet) {
    move |p| {
        let full = percent >= 100.0;
        let (w, h) = if full { (60.0, 32.0) } else { ((percent as f32) * 0.6 + 5.0, (percent as f32) * 0.6 + 5.0) };
        cross(p, w, h.min(32.0), 1.4);
    }
}

fn cross(p: &Sheet, w: f32, h: f32, width: f32) {
    let ink = p.accent();
    let gap = 3.5;
    p.line((60.0 - w, 32.0), (60.0 - gap, 32.0), width, ink);
    p.line((60.0 + gap, 32.0), (60.0 + w, 32.0), width, ink);
    p.line((60.0, 32.0 - h), (60.0, 32.0 - gap), width, ink);
    p.line((60.0, 32.0 + gap), (60.0, 32.0 + h), width, ink);
    p.frame(60.0 - gap, 32.0 - gap, 2.0 * gap, 2.0 * gap, 0.0, width, ink);
}

pub(super) fn crosshair_width(points: f32) -> impl Fn(&Sheet) {
    move |p| cross(p, 24.0, 24.0, points * 1.2)
}

pub(super) fn grid_lines(p: &Sheet) {
    lines(p, |major| if major { p.ink() } else { p.faint() });
}

fn lines(p: &Sheet, ink: impl Fn(bool) -> Color32) {
    for major in [false, true] {
        for i in (0..13).filter(|i| (i % 4 == 2) == major) {
            p.line((i as f32 * 10.0, 0.0), (i as f32 * 10.0, 64.0), 0.7, ink(major));
        }
        for i in (0..7).filter(|i| (i % 4 == 3) == major) {
            p.line((0.0, 2.0 + i as f32 * 10.0), (120.0, 2.0 + i as f32 * 10.0), 0.7, ink(major));
        }
    }
}

pub(super) fn grid_dots(p: &Sheet) {
    for i in 0..12 {
        for j in 0..7 {
            let major = i % 4 == 1 && j % 4 == 3;
            let (r, ink) = if major { (1.8, p.accent()) } else { (1.0, p.ink()) };
            p.dot(5.0 + i as f32 * 10.0, 2.0 + j as f32 * 10.0, r, ink);
        }
    }
}

/// The drawing area's own grid colours, so the difference is the one it will show.
pub(super) fn grid_strength(strength: GridStrength) -> impl Fn(&Sheet) {
    move |p| {
        let t = Tokens::of(crate::theme::active());
        p.rect(0.0, 0.0, 120.0, 64.0, 3.0, t.canvas);
        lines(p, |major| strength.apply(t.canvas, if major { t.grid_major } else { t.grid_minor }));
        p.path(&[(34.0, 16.0), (86.0, 16.0), (86.0, 48.0), (34.0, 48.0), (34.0, 16.0)], 1.6, t.canvas_ink);
    }
}

pub(super) fn view_cube(p: &Sheet) {
    p.shape(&[(42.0, 22.0), (60.0, 12.0), (78.0, 22.0), (60.0, 32.0)], p.soft());
    p.shape(&[(42.0, 22.0), (60.0, 32.0), (60.0, 53.0), (42.0, 43.0)], p.accent());
    p.shape(&[(78.0, 22.0), (60.0, 32.0), (60.0, 53.0), (78.0, 43.0)], p.faint());
}

pub(super) fn ucs_icon(p: &Sheet) {
    p.path(&[(46.0, 14.0), (46.0, 50.0), (82.0, 50.0)], 2.4, p.accent());
    p.shape(&[(41.0, 16.0), (51.0, 16.0), (46.0, 8.0)], p.accent());
    p.shape(&[(80.0, 45.0), (80.0, 55.0), (88.0, 50.0)], p.accent());
    p.text(56.0, 14.0, 10.0, "Y", p.ink());
    p.text(82.0, 38.0, 10.0, "X", p.ink());
}

pub(super) fn command_line(p: &Sheet) {
    p.rect(12.0, 34.0, 96.0, 16.0, 4.0, p.soft());
    p.path(&[(19.0, 38.5), (23.0, 42.0), (19.0, 45.5)], 1.8, p.accent());
    p.rect(29.0, 40.5, 36.0, 3.0, 1.5, p.ink());
    p.rect(19.0, 16.0, 50.0, 3.0, 1.5, p.faint());
    p.rect(19.0, 25.0, 34.0, 3.0, 1.5, p.faint());
}

fn ruler(p: &Sheet, parts: usize, half: usize, unit: &str) {
    p.rect(12.0, 20.0, 96.0, 26.0, 3.0, p.soft());
    for i in 0..=(2 * parts) {
        let x = 18.0 + i as f32 * 84.0 / (2 * parts) as f32;
        let (len, ink) = if i % parts == 0 {
            (13.0, p.accent())
        } else if i % half == 0 {
            (9.0, p.ink())
        } else {
            (5.0, p.ink())
        };
        p.line((x, 20.0), (x, 20.0 + len), 1.2, ink);
    }
    p.text(26.0, 39.0, 8.5, unit, p.ink());
}

pub(super) fn imperial(p: &Sheet) {
    ruler(p, 8, 4, "in");
}

pub(super) fn metric(p: &Sheet) {
    ruler(p, 10, 5, "mm");
}
