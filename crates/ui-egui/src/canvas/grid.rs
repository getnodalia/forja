use super::{Bounds2, CadApp, Shape, Stroke, Tokens, Vec2, Xf};
use crate::theme::{GridStrength, GridStyle};

/// Grid spacing adapted to the zoom: multiply the unit until lines are at least `min_px` apart.
fn adaptive(unit: f64, scale: f64, min_px: f64) -> f64 {
    let mut u = unit.max(1e-12);
    let mut guard = 0;
    while u * scale < min_px && guard < 40 {
        u *= 5.0;
        guard += 1;
    }
    u
}

/// Index ranges of the grid lines inside `wb` for line spacing `minor`, or `None` when there would be
/// 2000 lines or more along an axis. The span is computed with checked arithmetic: a huge view
/// saturates the float-to-integer casts at the i64 limits, and subtracting those would overflow.
fn grid_index_ranges(wb: &Bounds2, minor: f64) -> Option<((i64, i64), (i64, i64))> {
    let range = |lo: f64, hi: f64| {
        let a = (lo / minor).floor() as i64;
        let b = (hi / minor).ceil() as i64;
        b.checked_sub(a).filter(|n| *n < 2000).map(|_| (a, b))
    };
    Some((range(wb.min.x, wb.max.x)?, range(wb.min.y, wb.max.y)?))
}

/// The grid's origin and rotation in the world: SNAPBASE and SNAPANG read in the current UCS.
fn grid_frame(app: &CadApp) -> (Vec2, f64) {
    app.session.doc().map(|d| forja_engine::snap::grid_frame_in(d, &app.session.ucs())).unwrap_or((Vec2::ZERO, 0.0))
}

/// The box, in the frame at `origin` turned `angle`, that holds the world box `wb`.
fn frame_bounds(wb: &Bounds2, origin: Vec2, angle: f64) -> Bounds2 {
    let corners = [wb.min, Vec2::new(wb.max.x, wb.min.y), wb.max, Vec2::new(wb.min.x, wb.max.y)];
    let mut b = Bounds2::EMPTY;
    for c in corners {
        let q = (c - origin).rotate(-angle);
        b = b.union(&Bounds2::new(q, q));
    }
    b
}

pub(super) fn draw_grid(app: &CadApp, p: &egui::Painter, xf: &Xf) {
    let t = Tokens::get();
    let s = app.session.drafting_settings();
    let wb = xf.world_bounds();
    if s.gridmode && s.isodraft {
        draw_iso_grid(app, p, xf);
    } else if s.gridmode {
        let major_n = f64::from(s.gridmajor.max(1));
        let unit = if s.gridunit.x == 0.0 { s.snapunit.x } else { s.gridunit.x };
        let dots = crate::theme::canvas_prefs().grid_style == GridStyle::Dots;
        // Dots need more room between them than lines to read as a grid.
        let minor = adaptive(unit, xf.scale, if dots { 12.0 } else { 8.0 });
        let major = minor * major_n;
        let mut lines = Vec::new();
        // The grid follows SNAPBASE and SNAPANG in the current UCS: lines are laid out in that frame
        // and turned into the world for drawing.
        let (origin, angle) = grid_frame(app);
        let fb = frame_bounds(&wb, origin, angle);
        let to_world = |q: Vec2| origin + q.rotate(angle);
        let ranges = grid_index_ranges(&fb, minor);
        if let (true, Some(((x0, x1), (y0, y1)))) = (dots, ranges) {
            let on_major = |i: i64| i.rem_euclid(i64::from(s.gridmajor.max(1))) == 0;
            for i in x0..=x1 {
                for j in y0..=y1 {
                    let at = xf.to_screen(to_world(Vec2::new(i as f64 * minor, j as f64 * minor)));
                    grid_dot(&mut lines, at, on_major(i) && on_major(j), &t);
                }
            }
        } else if let Some(((x0, x1), (y0, y1))) = ranges {
            for i in x0..=x1 {
                let x = i as f64 * minor;
                let is_major = (x / major).round() * major - x == 0.0 || ((x / major) - (x / major).round()).abs() < 1e-6;
                lines.push(Shape::line_segment(
                    [xf.to_screen(to_world(Vec2::new(x, fb.min.y))), xf.to_screen(to_world(Vec2::new(x, fb.max.y)))],
                    Stroke::new(1.0, if is_major { t.grid_major } else { t.grid_minor }),
                ));
            }
            for j in y0..=y1 {
                let y = j as f64 * minor;
                let is_major = ((y / major) - (y / major).round()).abs() < 1e-6;
                lines.push(Shape::line_segment(
                    [xf.to_screen(to_world(Vec2::new(fb.min.x, y))), xf.to_screen(to_world(Vec2::new(fb.max.x, y)))],
                    Stroke::new(1.0, if is_major { t.grid_major } else { t.grid_minor }),
                ));
            }
        }
        p.extend(lines);
    }
    // Axes through the origin.
    if (wb.min.y..=wb.max.y).contains(&0.0) {
        p.line_segment([xf.to_screen(Vec2::new(wb.min.x, 0.0)), xf.to_screen(Vec2::new(wb.max.x, 0.0))], Stroke::new(1.0, t.axis_x));
    }
    if (wb.min.x..=wb.max.x).contains(&0.0) {
        p.line_segment([xf.to_screen(Vec2::new(0.0, wb.min.y)), xf.to_screen(Vec2::new(0.0, wb.max.y))], Stroke::new(1.0, t.axis_y));
    }
}

/// A dot of the grid: a small square, cheaper than a circle when there are thousands.
pub(super) fn grid_dot(shapes: &mut Vec<Shape>, at: egui::Pos2, major: bool, t: &Tokens) {
    // Lines cover many more pixels than dots, so a dot takes a stronger ink to look alike.
    let ink = GridStrength::Strong.apply(t.canvas, if major { t.grid_major } else { t.grid_minor });
    let side = if major { 2.6 } else { 1.6 };
    shapes.push(Shape::rect_filled(egui::Rect::from_center_size(at, egui::vec2(side, side)), 0.0, ink));
}

/// The isometric grid (SNAPSTYL 1): lines at 30°, 90° and 150° through the snap lattice, GRIDUNIT
/// Y apart along the axes, coarsened while they would crowd closer than 8 pixels.
fn draw_iso_grid(app: &CadApp, p: &egui::Painter, xf: &Xf) {
    use forja_engine::snap::iso;
    let t = Tokens::get();
    let s = app.session.drafting_settings();
    let mut d = s.gridunit.y.max(1e-12);
    for _ in 0..40 {
        if d * 0.866 * xf.scale >= 8.0 {
            break;
        }
        d *= 5.0;
    }
    let (origin, angle) = grid_frame(app);
    let lines = iso::grid_lines(xf.world_bounds(), d, origin, angle, s.gridmajor);
    p.extend(
        lines.into_iter().map(|l| {
            Shape::line_segment([xf.to_screen(l.a), xf.to_screen(l.b)], Stroke::new(1.0, if l.major { t.grid_major } else { t.grid_minor }))
        }),
    );
}

#[cfg(test)]
mod grid_range_tests {
    use forja_geom::{Bounds2, Vec2};

    #[test]
    fn grid_index_ranges_survive_extreme_views() {
        let huge = Bounds2::new(Vec2::new(-1e300, -1e300), Vec2::new(1e300, 1e300));
        assert_eq!(super::grid_index_ranges(&huge, 1.0), None);
        let normal = Bounds2::new(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 10.0));
        assert_eq!(super::grid_index_ranges(&normal, 1.0), Some(((-5, 5), (0, 10))));
    }

    #[test]
    fn a_turned_frame_holds_the_whole_view() {
        let view = Bounds2::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 4.0));
        let b = super::frame_bounds(&view, Vec2::new(1.0, 1.0), std::f64::consts::FRAC_PI_2);
        // Turned a quarter, the view's y extent becomes the frame's x extent, and x runs backwards.
        assert!((b.min.x + 1.0).abs() < 1e-9 && (b.max.x - 3.0).abs() < 1e-9, "{b:?}");
        assert!((b.min.y + 9.0).abs() < 1e-9 && (b.max.y - 1.0).abs() < 1e-9, "{b:?}");
        let same = super::frame_bounds(&view, Vec2::ZERO, 0.0);
        assert_eq!((same.min, same.max), (view.min, view.max));
    }
}
