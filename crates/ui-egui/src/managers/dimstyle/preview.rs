//! The manager's preview: a small part dimensioned with the style being shown, drawn with the
//! same geometry the drawing uses.

use egui::{Color32, Pos2, Rect, Stroke, pos2};
use forja_color::Color;
use forja_doc::{DimKind, DimStyle, Dimension, Drawing, TextStyle};
use forja_geom::{Vec2, Vec3};
use forja_render::{DimGeometry, LineRole};

use crate::theme::Tokens;

const PREVIEW: &str = "Preview";

fn dimension(kind: DimKind, defpt: Vec2, p13: Vec2, p14: Vec2, p15: Vec2) -> Dimension {
    let v = |p: Vec2| Vec3::new(p.x, p.y, 0.0);
    Dimension {
        kind,
        defpt: v(defpt),
        text_mid: Vec3::ZERO,
        p13: v(p13),
        p14: v(p14),
        p15: v(p15),
        p16: Vec3::ZERO,
        text: String::new(),
        style: PREVIEW.into(),
        measurement: 0.0,
        text_rotation: 0.0,
        user_text_pos: false,
        block: None,
        overrides: Default::default(),
        assoc: Vec::new(),
        marks: Default::default(),
        insertion_point: Vec3::ZERO,
    }
}

/// The sample part's outline and circle, and its dimensions, sized to the style's text.
fn sample(style: &DimStyle) -> (Vec<Vec<Vec2>>, Vec<Dimension>) {
    let u = style.text_height * style.effective_scale(1.0);
    let u = if u.is_finite() && u > 0.0 { u } else { 2.5 };
    let p = |x: f64, y: f64| Vec2::new(x * u, y * u);
    let outline = vec![p(0.0, 0.0), p(16.0, 0.0), p(16.0, 5.0), p(12.0, 10.0), p(0.0, 10.0), p(0.0, 0.0)];
    let (center, radius) = (p(5.0, 5.0), 2.5 * u);
    let circle: Vec<Vec2> = (0..=48).map(|i| center + Vec2::from_angle(f64::from(i) * forja_geom::TAU / 48.0) * radius).collect();
    let dims = vec![
        dimension(DimKind::Linear { rotation: 0.0 }, p(16.0, -3.0), p(0.0, 0.0), p(16.0, 0.0), Vec2::ZERO),
        dimension(DimKind::Linear { rotation: std::f64::consts::FRAC_PI_2 }, p(-3.5, 10.0), p(0.0, 0.0), p(0.0, 10.0), Vec2::ZERO),
        dimension(DimKind::Aligned, p(17.5, 10.0), p(16.0, 5.0), p(12.0, 10.0), Vec2::ZERO),
        dimension(DimKind::Radius, center, Vec2::ZERO, Vec2::ZERO, center + Vec2::from_angle(0.7) * radius),
    ];
    (vec![outline, circle], dims)
}

fn geometry(style: &DimStyle, text_styles: &[TextStyle]) -> (Vec<Vec<Vec2>>, Vec<DimGeometry>) {
    let mut d = Drawing::new_metric();
    d.text_styles = text_styles.to_vec();
    d.dim_styles = vec![DimStyle { name: PREVIEW.into(), ..style.clone() }];
    let (outline, dims) = sample(style);
    let geometry = dims.iter().map(|dm| forja_render::dimension_in(&d, dm)).collect();
    (outline, geometry)
}

fn color_of(c: Color, default: Color32) -> Color32 {
    match c {
        Color::ByBlock | Color::ByLayer | Color::Index(7) => default,
        other => {
            let rgb = other.resolve(Color::WHITE, Color::WHITE);
            Color32::from_rgb(rgb.0, rgb.1, rgb.2)
        }
    }
}

/// Draw the preview of `style` into `rect`.
pub fn paint(ui: &egui::Ui, rect: Rect, style: &DimStyle, text_styles: &[TextStyle]) {
    let t = Tokens::get();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, t.canvas);
    // The canvas keeps its own background in both themes, so ink is chosen against it.
    let ink = if crate::theme::luminance(t.canvas) < 0.4 { Color32::from_gray(225) } else { Color32::from_gray(30) };
    let dim_ink = ink.lerp_to_gamma(t.canvas, 0.25);
    let (outline, dims) = geometry(style, text_styles);
    let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
    let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let points = outline
        .iter()
        .flatten()
        .chain(dims.iter().flat_map(|g| g.lines.iter().chain(&g.fills).chain(&g.text).flatten()))
        .chain(dims.iter().flat_map(|g| g.text_glyphs.iter().flatten().flatten()));
    for p in points.filter(|p| p.is_finite()) {
        min = Vec2::new(min.x.min(p.x), min.y.min(p.y));
        max = Vec2::new(max.x.max(p.x), max.y.max(p.y));
    }
    let (w, h) = (max.x - min.x, max.y - min.y);
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return;
    }
    let scale = (f64::from(rect.width() - 24.0) / w).min(f64::from(rect.height() - 24.0) / h).max(0.0);
    let middle = (min + max) * 0.5;
    let map = |p: Vec2| -> Pos2 {
        let d = (p - middle) * scale;
        pos2(rect.center().x + d.x as f32, rect.center().y - d.y as f32)
    };
    let line = |pts: &[Vec2], color: Color32| {
        painter.add(egui::Shape::line(pts.iter().map(|p| map(*p)).collect(), Stroke::new(1.0, color)));
    };
    for o in &outline {
        line(o, ink);
    }
    let dim_color = color_of(style.dim_line_color, dim_ink);
    let ext_color = color_of(style.ext_line_color, dim_ink);
    let text_color = color_of(style.text_color, ink);
    for g in &dims {
        for (i, l) in g.lines.iter().enumerate() {
            let color = match g.line_roles.get(i) {
                Some(LineRole::Ext) => ext_color,
                _ => dim_color,
            };
            line(l, color);
        }
        for f in &g.fills {
            painter.add(egui::Shape::convex_polygon(f.iter().map(|p| map(*p)).collect(), dim_color, Stroke::NONE));
        }
        if g.text_fill.len() >= 3 {
            let fill = if style.text_fill == 2 { color_of(style.text_fill_color, t.canvas) } else { t.canvas };
            painter.add(egui::Shape::convex_polygon(g.text_fill.iter().map(|p| map(*p)).collect(), fill, Stroke::NONE));
        }
        for s in &g.text {
            line(s, text_color);
        }
        for glyph in &g.text_glyphs {
            let mut mesh = egui::Mesh::default();
            for tri in forja_render::triangulate_evenodd(glyph).as_chunks::<3>().0 {
                let base = mesh.vertices.len() as u32;
                for p in tri {
                    mesh.colored_vertex(map(*p), text_color);
                }
                mesh.add_triangle(base, base + 1, base + 2);
            }
            painter.add(mesh);
        }
    }
}
