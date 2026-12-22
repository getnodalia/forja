//! Drawing the plot stamp ([`forja_doc::PlotStamp`]) on a plotted sheet. PDF, PNG and SVG plots
//! and the print preview all take their stamp from here, so they agree on where it goes.

use forja_doc::{Common, Drawing, EntityKind, PlotStamp, Space, StampCorner, Text, TextStyle};
use forja_geom::{Bounds2, Vec2};
use tiny_skia::Pixmap;

use crate::raster::{RasterOptions, View};
use crate::{DisplayList, Kind, NO_LAYER, Options, Sheet};

/// Line spacing of a two-line stamp, in text heights.
const LINE_STEP: f64 = 1.6;
/// Font of the stamp's text style in the scratch drawing it is laid out in.
const STYLE: &str = "PlotStamp";

/// The stamp on `sheet`, in paper units from the sheet's lower-left corner. `None` when there is
/// nothing to write. Lines longer than the sheet side they run along are cut to fit.
pub fn stamp_list(stamp: &PlotStamp, lines: &[String], sheet: &Sheet) -> Option<DisplayList> {
    let stamp = stamp.clone().sane();
    let unit = sheet.unit_mm;
    let paper = Bounds2::new(Vec2::ZERO, sheet.size);
    let area = if stamp.from_paper_border { paper } else { sheet.printable };
    let offset = Vec2::new(stamp.offset[0], stamp.offset[1]) / unit;
    let room = if stamp.vertical { area.height() - offset.y.max(0.0) } else { area.width() - offset.x.max(0.0) };
    let lines: Vec<String> = lines.iter().map(|l| fitted(&stamp, l, unit, room)).filter(|l| !l.is_empty()).collect();
    let probe = layout(&stamp, &lines, unit, Vec2::ZERO);
    let b = probe.bounds;
    if b.is_empty() || !b.min.is_finite() || !b.max.is_finite() {
        return None;
    }
    let left = matches!(stamp.location, StampCorner::TopLeft | StampCorner::BottomLeft);
    let bottom = matches!(stamp.location, StampCorner::BottomLeft | StampCorner::BottomRight);
    let to = Vec2::new(
        if left { area.min.x + offset.x - b.min.x } else { area.max.x - offset.x - b.max.x },
        if bottom { area.min.y + offset.y - b.min.y } else { area.max.y - offset.y - b.max.y },
    );
    Some(layout(&stamp, &lines, unit, to))
}

/// The text's lines, the first one starting at `at`.
fn layout(stamp: &PlotStamp, lines: &[String], unit: f64, at: Vec2) -> DisplayList {
    let mut d = Drawing::new_metric();
    d.text_styles.push(TextStyle { name: STYLE.into(), font: stamp.font.clone(), ..TextStyle::default() });
    let height = stamp.height / unit;
    let quarter = std::f64::consts::FRAC_PI_2;
    let rotation = if stamp.vertical { quarter } else { 0.0 } + if stamp.upside_down { 2.0 * quarter } else { 0.0 };
    for (i, line) in lines.iter().enumerate() {
        let insert = at + Vec2::new(0.0, -(i as f64) * LINE_STEP * height).rotate(rotation);
        let text = Text {
            insert: insert.to3(0.0),
            align_pt: None,
            height,
            // `%%` starts a special character in a text object (`%%%` is a percent sign); the
            // stamp writes what it is given.
            value: line.replace('%', "%%%"),
            rotation,
            width_factor: 1.0,
            oblique: 0.0,
            style: STYLE.into(),
            halign: forja_doc::HAlign::Left,
            valign: forja_doc::VAlign::Baseline,
        };
        let _ = d.add(&Space::Model, Common::default(), EntityKind::Text(text));
    }
    // Chord tolerance: about 0.02 mm on paper.
    crate::build_plot(&d, &Space::Model, &Options { tolerance: (0.02 / unit).max(1e-9), ..Options::default() })
}

/// `line` cut to the characters that fit in `room` paper units.
fn fitted(stamp: &PlotStamp, line: &str, unit: f64, room: f64) -> String {
    let upright = PlotStamp { vertical: false, upside_down: false, ..stamp.clone() };
    let width = |s: &str| {
        let b = layout(&upright, &[s.to_string()], unit, Vec2::ZERO).bounds;
        if b.is_empty() { 0.0 } else { b.max.x }
    };
    let chars: Vec<char> = line.chars().collect();
    let cut = |n: usize| chars.iter().take(n).collect::<String>();
    if width(line) <= room {
        return line.to_string();
    }
    // The longest prefix that fits.
    let (mut fits, mut too_long) = (0, chars.len());
    while fits + 1 < too_long {
        let mid = usize::midpoint(fits, too_long);
        if width(&cut(mid)) <= room { fits = mid } else { too_long = mid }
    }
    cut(fits).trim_end().to_string()
}

/// Draw a stamp over a rendered sheet. `scale` is pixels per paper unit and `zero` the pixel
/// position of the sheet's lower-left corner; ink only darkens what is there.
pub fn overlay(pm: &mut Pixmap, stamp: &DisplayList, scale: f64, zero: (f64, f64), px_per_mm: f32) -> Option<()> {
    let b = stamp.bounds;
    if !(scale.is_finite() && scale > 0.0) || b.is_empty() {
        return None;
    }
    let (pw, ph) = (i64::from(pm.width()), i64::from(pm.height()));
    // The pixels the stamp can touch, with room for its line width.
    let px = |v: f64, max: i64| (v.clamp(-1.0, max as f64 + 1.0) as i64).clamp(0, max);
    let (x0, x1) = (px((zero.0 + b.min.x * scale).floor() - 4.0, pw), px((zero.0 + b.max.x * scale).ceil() + 4.0, pw));
    let (y0, y1) = (px((zero.1 - b.max.y * scale).floor() - 4.0, ph), px((zero.1 - b.min.y * scale).ceil() + 4.0, ph));
    let (width, height) = (u32::try_from(x1 - x0).ok()?, u32::try_from(y1 - y0).ok()?);
    if width == 0 || height == 0 {
        return None;
    }
    let mid = ((x0 as f64 + x1 as f64) / 2.0, (y0 as f64 + y1 as f64) / 2.0);
    let center = Vec2::new((mid.0 - zero.0) / scale, (zero.1 - mid.1) / scale);
    let ro = RasterOptions { background: forja_color::Rgb(255, 255, 255), hairline: 1.0, px_per_mm, antialias: true };
    let ink = crate::raster::render(stamp, &View { center, scale, width, height }, &ro)?;
    let stride = pm.width() as usize * 4;
    let (left, top, span) = (usize::try_from(x0).ok()? * 4, usize::try_from(y0).ok()?, width as usize * 4);
    for (row, from) in pm.data_mut().chunks_exact_mut(stride).skip(top).zip(ink.data().chunks_exact(span)) {
        for (to, from) in row.iter_mut().skip(left).zip(from) {
            *to = (*to).min(*from);
        }
    }
    Some(())
}

/// Add a stamp to a sheet's own list, moved by `at` (the sheet's lower-left corner there).
pub fn append(list: &mut DisplayList, stamp: &DisplayList, at: Vec2) {
    for p in &stamp.prims {
        let points = stamp.points(p).iter().map(|q| *q + at);
        let to = match p.kind {
            Kind::Polyline => &mut list.verts,
            Kind::Tris => &mut list.tris,
            _ => continue,
        };
        let Ok(start) = u32::try_from(to.len()) else { return };
        to.extend(points);
        list.prims.push(crate::DPrim { start, ..*p });
        if !list.prim_layers.is_empty() {
            list.prim_layers.push(NO_LAYER);
        }
    }
    if !stamp.bounds.is_empty() {
        list.bounds.add(stamp.bounds.min + at);
        list.bounds.add(stamp.bounds.max + at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A4 landscape with 10 mm margins, in millimetres.
    fn sheet() -> Sheet {
        let page =
            forja_doc::PageSetup { width_mm: 210.0, height_mm: 297.0, landscape: true, margins_mm: [10.0; 4], ..forja_doc::PageSetup::default() };
        Sheet::from_page(&page, 1.0)
    }
    fn at(stamp: PlotStamp, text: &str) -> Bounds2 {
        stamp_list(&stamp, &[text.to_string()], &sheet()).unwrap().bounds
    }
    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn each_corner_holds_the_stamp_inside_the_printable_area() {
        for corner in StampCorner::ALL {
            for vertical in [false, true] {
                for upside_down in [false, true] {
                    let b = at(PlotStamp { location: corner, vertical, upside_down, ..PlotStamp::default() }, "HELLO");
                    let left = matches!(corner, StampCorner::TopLeft | StampCorner::BottomLeft);
                    let bottom = matches!(corner, StampCorner::BottomLeft | StampCorner::BottomRight);
                    assert!(if left { near(b.min.x, 10.0) } else { near(b.max.x, 287.0) }, "{corner:?} {vertical} {b:?}");
                    assert!(if bottom { near(b.min.y, 10.0) } else { near(b.max.y, 200.0) }, "{corner:?} {vertical} {b:?}");
                    assert_eq!(b.height() > b.width(), vertical);
                }
            }
        }
    }

    #[test]
    fn offsets_go_into_the_sheet_and_the_paper_border_ignores_the_margins() {
        let s = |location, from_paper_border| PlotStamp { location, from_paper_border, offset: [3.0, 4.0], ..PlotStamp::default() };
        let b = at(s(StampCorner::BottomLeft, false), "HELLO");
        assert!(near(b.min.x, 13.0) && near(b.min.y, 14.0), "{b:?}");
        let b = at(s(StampCorner::TopRight, true), "HELLO");
        assert!(near(b.max.x, 294.0) && near(b.max.y, 206.0), "{b:?}");
        // An inch sheet takes the same millimetres.
        let page = forja_doc::PageSetup { width_mm: 210.0, height_mm: 297.0, margins_mm: [10.0; 4], ..forja_doc::PageSetup::default() };
        let inch = stamp_list(&s(StampCorner::BottomLeft, false), &["HELLO".into()], &Sheet::from_page(&page, 25.4)).unwrap().bounds;
        assert!((inch.min.x * 25.4 - 13.0).abs() < 0.01 && (inch.height() * 25.4 - 2.5).abs() < 0.2, "{inch:?}");
    }

    #[test]
    fn text_past_the_sheet_is_cut_and_two_lines_stay_in_order() {
        let long = at(PlotStamp::default(), &"WIDE ".repeat(500));
        assert!(long.max.x <= 287.0 + 0.01 && long.width() > 260.0, "{long:?}");
        let two = stamp_list(&PlotStamp::default(), &["AAA".into(), "BBBBBBBB".into()], &sheet()).unwrap();
        let b = two.bounds;
        assert!(near(b.min.y, 10.0) && near(b.height(), 2.5 * (1.0 + LINE_STEP)), "{b:?}");
        // The first line is the upper one.
        let top: f64 = two.verts.iter().filter(|p| p.y > 12.6).map(|p| p.x).fold(0.0, f64::max);
        assert!(top < b.max.x - 3.0, "{top} {b:?}");
    }

    #[test]
    fn nothing_to_write_draws_nothing() {
        assert!(stamp_list(&PlotStamp::default(), &[], &sheet()).is_none());
        let far = PlotStamp { offset: [5000.0, 0.0], ..PlotStamp::default() };
        assert!(stamp_list(&far, &["HELLO".into()], &sheet()).is_none(), "no room left on the sheet");
    }

    #[test]
    fn the_overlay_darkens_only_the_stamp_and_never_leaves_the_image() {
        let s = stamp_list(&PlotStamp::default(), &["HELLO".into()], &sheet()).unwrap();
        let mut pm = Pixmap::new(594, 420).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        overlay(&mut pm, &s, 2.0, (0.0, 420.0), 2.0).unwrap();
        let ink = |x0: u32, x1: u32, y0: u32, y1: u32| (y0..y1).any(|y| (x0..x1).any(|x| pm.pixel(x, y).unwrap().red() < 128));
        assert!(ink(20, 60, 394, 401), "text at 10 mm from the left and the bottom");
        assert!(!ink(0, 594, 0, 385) && !ink(80, 594, 0, 420));
        for zero in [(-1e9, 420.0), (0.0, 1e300), (f64::NAN, 0.0), (590.0, 0.0)] {
            let _ = overlay(&mut pm, &s, 2.0, zero, 2.0);
        }
        assert!(overlay(&mut pm, &s, f64::NAN, (0.0, 0.0), 2.0).is_none());
    }

    #[test]
    fn appending_moves_the_stamp_with_the_sheet() {
        let s = stamp_list(&PlotStamp::default(), &["HI".into()], &sheet()).unwrap();
        let mut list = DisplayList::default();
        append(&mut list, &s, Vec2::new(-10.0, -10.0));
        assert_eq!(list.prims.len(), s.prims.len());
        assert!(near(list.bounds.min.x, 0.0) && near(list.bounds.min.y, 0.0), "{:?}", list.bounds);
        let first = list.points(&list.prims[0])[0];
        assert!((first - (s.points(&s.prims[0])[0] - Vec2::new(10.0, 10.0))).len() < 1e-9);
    }

    #[test]
    fn percent_signs_are_written_as_they_are() {
        // `%%d` in a text object is a degree sign: the stamp keeps the characters of a file name.
        let code = at(PlotStamp::default(), "50%%d");
        let plain = at(PlotStamp::default(), "50d");
        assert!(code.width() > plain.width() + 1.0, "{code:?} {plain:?}");
    }
}
