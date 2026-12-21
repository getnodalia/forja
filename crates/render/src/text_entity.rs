use super::{Bounds2, Builder, Color, Ctx, Drawing, Ink, Rgb, Vec2, ink};

/// The text style of an entity (Standard defaults when missing).
pub(crate) fn text_style(d: &Drawing, name: &str) -> forja_doc::TextStyle {
    d.text_style(name).cloned().unwrap_or_default()
}

/// The font a text style draws with: its font file (TrueType, or an SHX font found by name),
/// its big font and its vertical flag.
pub fn style_font(ts: &forja_doc::TextStyle) -> forja_fonts::TextFont {
    forja_fonts::TextFont::resolve_style(&ts.font, &ts.big_font, ts.vertical)
}

/// Shape a TEXT / ATTRIB / ATTDEF with its style's font and generation flags.
pub fn place_text_entity(d: &Drawing, t: &forja_doc::Text, value: &str) -> (forja_fonts::Shaped, Bounds2) {
    let ts = text_style(d, &t.style);
    let font = style_font(&ts);
    let (h, v) = align(t.halign, t.valign);
    let p = forja_fonts::TextParams {
        insert: t.insert.xy(),
        align_pt: t.align_pt.map(|p| p.xy()),
        height: t.height,
        rotation: t.rotation,
        width_factor: t.width_factor,
        oblique: t.oblique,
        h,
        v,
        backwards: ts.backwards,
        upside_down: ts.upside_down,
    };
    forja_fonts::place(&font, value, &p)
}

/// Lay out an MTEXT with its style's font.
pub fn layout_mtext_entity(d: &Drawing, t: &forja_doc::MText) -> forja_fonts::MTextLayout {
    let ts = text_style(d, &t.style);
    let params = forja_fonts::MTextParams {
        insert: t.insert.xy(),
        height: t.height,
        width: t.width,
        attach: t.attach,
        rotation: t.rotation,
        line_spacing: t.line_spacing,
        line_spacing_exact: t.line_spacing_exact,
        font: style_font(&ts),
        width_factor: ts.width_factor,
        oblique: ts.oblique,
        columns: t.columns.as_ref().map(|c| forja_fonts::MTextColumnSpec {
            dynamic: c.kind == forja_doc::MTextColumnType::Dynamic,
            count: usize::from(c.count.max(1)),
            gutter: c.gutter,
            height: c.height,
            heights: if c.kind == forja_doc::MTextColumnType::Dynamic && !c.auto_height { c.heights.clone() } else { Vec::new() },
            reversed: c.flow_reversed,
        }),
    };
    forja_fonts::layout_mtext_with(&t.contents, &params)
}

fn mtext_color(c: Option<forja_fonts::MTextColor>, rgb: Ink) -> Ink {
    match c {
        Some(forja_fonts::MTextColor::Aci(i)) => {
            u8::try_from(i).ok().filter(|i| *i > 0).map(|i| ink(Color::Index(i), Color::Index(7), Color::Index(7))).unwrap_or(rgb)
        }
        Some(forja_fonts::MTextColor::Rgb(v)) => {
            Ink { rgb: Rgb(((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8), aci7: false, aci: 0 }
        }
        None => rgb,
    }
}

pub(crate) fn mtext(b: &mut Builder, ctx: &Ctx, t: &forja_doc::MText, rgb: Ink, lw: f32) {
    let l = layout_mtext_entity(ctx.d, t);
    if quick_text(ctx.d) {
        text_as_box(b, ctx, rgb, lw, t.rotation, l.pieces.iter().map(|p| &p.shaped));
        return;
    }
    for p in &l.pieces {
        b.shaped(ctx, mtext_color(p.color, rgb), lw, &p.shaped);
    }
}

/// QTEXT: text is drawn as its box (QTEXTMODE, saved in the drawing).
pub(crate) fn quick_text(d: &Drawing) -> bool {
    d.header.i64("QTEXTMODE", 0) != 0
}

/// A placed text, or its box when QTEXT is on. `rot` is the direction of its baseline.
pub(crate) fn text_or_box(b: &mut Builder, ctx: &Ctx, rgb: Ink, lw: f32, rot: f64, sh: &forja_fonts::Shaped) {
    if quick_text(ctx.d) {
        text_as_box(b, ctx, rgb, lw, rot, std::iter::once(sh));
    } else {
        b.shaped(ctx, rgb, lw, sh);
    }
}

/// The outline of the box round `pieces` together, turned by `rot`; nothing for a blank text.
pub(crate) fn text_as_box<'a>(b: &mut Builder, ctx: &Ctx, rgb: Ink, lw: f32, rot: f64, pieces: impl Iterator<Item = &'a forja_fonts::Shaped>) {
    let points = pieces.flat_map(|sh| sh.strokes.iter().flatten().chain(sh.glyphs.iter().flatten().flatten()).copied());
    if let Some([p0, p1, p2, p3]) = turned_box(points, rot, 0.0) {
        b.polyline(ctx, rgb, lw, &[p0, p1, p2, p3, p0]);
    }
}

/// The corners of the box round `points` along direction `rot`, widened by `gap` on every side;
/// `None` when it has no width.
pub(crate) fn turned_box(points: impl Iterator<Item = Vec2>, rot: f64, gap: f64) -> Option<[Vec2; 4]> {
    let (x, y) = (Vec2::from_angle(rot), Vec2::from_angle(rot).perp());
    let (s0, u0, s1, u1) = points
        .map(|p| (p.dot(x), p.dot(y)))
        .fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |(s0, u0, s1, u1), (s, u)| {
            (s0.min(s), u0.min(u), s1.max(s), u1.max(u))
        });
    if !(s1 - s0 > 0.0 && (s0 + s1 + u0 + u1).is_finite()) {
        return None;
    }
    let at = |s: f64, u: f64| x * s + y * u;
    Some([at(s0 - gap, u0 - gap), at(s1 + gap, u0 - gap), at(s1 + gap, u1 + gap), at(s0 - gap, u1 + gap)])
}

/// The direction a TEXT runs in: from its insertion to its alignment point for Aligned and Fit.
pub(crate) fn text_direction(t: &forja_doc::Text) -> f64 {
    match (t.halign, t.align_pt) {
        (forja_doc::HAlign::Aligned | forja_doc::HAlign::Fit, Some(p)) if p.xy().dist(t.insert.xy()) > 1e-12 => t.insert.xy().angle_to(p.xy()),
        _ => t.rotation,
    }
}

/// A TEXT's justification as the fonts' alignment (used where text is placed outside a build).
pub fn text_align(h: forja_doc::HAlign, v: forja_doc::VAlign) -> (forja_fonts::Align, forja_fonts::VAlign) {
    align(h, v)
}

fn align(h: forja_doc::HAlign, v: forja_doc::VAlign) -> (forja_fonts::Align, forja_fonts::VAlign) {
    use forja_fonts::{Align as A, VAlign as V};
    let ha = match h {
        forja_doc::HAlign::Left => A::Left,
        forja_doc::HAlign::Center => A::Center,
        forja_doc::HAlign::Right => A::Right,
        forja_doc::HAlign::Aligned => A::Aligned,
        forja_doc::HAlign::Middle => A::Middle,
        forja_doc::HAlign::Fit => A::Fit,
    };
    let va = match v {
        forja_doc::VAlign::Baseline => V::Baseline,
        forja_doc::VAlign::Bottom => V::Bottom,
        forja_doc::VAlign::Middle => V::Middle,
        forja_doc::VAlign::Top => V::Top,
    };
    (ha, va)
}
