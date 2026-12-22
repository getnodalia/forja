//! The plot stamp (PLOTSTAMP) in PDF, PNG and SVG plots: on every sheet, in the corner asked for,
//! in the margins too when it is measured from the paper's border.

use forja_doc::{Common, Drawing, EntityKind, Line, Space};
use forja_geom::Vec3;
use serde_json::{Value, json};

const PT_PER_MM: f64 = 72.0 / 25.4;

/// A drawing with one line; its layouts are A4 landscape with 10 mm margins.
fn drawing() -> Drawing {
    let mut d = Drawing::new_metric();
    d.add(&Space::Model, Common::default(), EntityKind::Line(Line { a: Vec3::ZERO, b: Vec3::new(100.0, 50.0, 0.0) })).unwrap();
    for l in &mut d.layouts {
        l.page =
            forja_doc::PageSetup { width_mm: 210.0, height_mm: 297.0, landscape: true, margins_mm: [10.0; 4], ..forja_doc::PageSetup::default() };
    }
    d
}

fn stamp(settings: Value) -> Value {
    json!({"stamp": settings, "facts": {"drawing": "plan.dwg", "dateTime": "2026-12-22 10:00"}})
}

fn plot(d: &Drawing, space: &Space, opts: Value) -> Vec<u8> {
    forja_io::plotter::plot(d, space, &opts).unwrap()
}

/// The end points of the lines each page of an uncompressed PDF draws, in millimetres (without
/// the corners of the sheet, which its clip path visits).
fn pages(pdf: &[u8]) -> Vec<Vec<(f64, f64)>> {
    let doc = crate::pdf_read::read(pdf);
    doc.pages
        .iter()
        .map(|page| {
            let words: Vec<&str> = page.content.split_whitespace().collect();
            words
                .windows(3)
                .filter(|w| matches!(w[2], "l" | "m"))
                .filter_map(|w| Some((w[0].parse::<f64>().ok()? / PT_PER_MM, w[1].parse::<f64>().ok()? / PT_PER_MM)))
                .filter(|p| p.0 > 0.01 && p.0 < 296.99)
                .collect()
        })
        .collect()
}

fn layouts(d: &Drawing) -> Vec<String> {
    d.layouts.iter().map(|l| l.name.clone()).collect()
}

#[test]
fn every_pdf_sheet_gets_the_stamp_in_its_corner() {
    let d = drawing();
    let names = layouts(&d);
    assert!(names.len() >= 2);
    let opts = |s: Option<Value>| {
        let mut o = json!({"layouts": names, "compress": false});
        if let Some(s) = s {
            o["stamp"] = stamp(s);
        }
        o
    };
    let plain = pages(&plot(&d, &Space::Model, opts(None)));
    assert!(plain.iter().all(Vec::is_empty), "empty layouts draw nothing: {plain:?}");
    let at = |s: Value| pages(&plot(&d, &Space::Model, opts(Some(s))));
    let inside = at(json!({"on": true}));
    assert_eq!(inside.iter().filter(|p| !p.is_empty()).count(), names.len());
    for page in &inside {
        assert!(page.iter().all(|p| p.0 > 9.5 && p.1 > 9.5 && p.1 < 13.5), "{page:?}");
    }
    // From the paper's border the stamp is outside the printable area, and still drawn.
    for page in at(json!({"on": true, "fromPaperBorder": true, "location": "topRight", "offset": [2, 3]})) {
        assert!(!page.is_empty() && page.iter().all(|p| p.0 < 295.1 && p.1 > 203.0 && p.1 < 207.1), "{page:?}");
        assert!(page.iter().any(|p| p.0 > 294.0));
    }
}

#[test]
fn a_model_plot_is_stamped_outside_its_clip_and_the_scale_is_the_plotted_one() {
    let d = drawing();
    let base = json!({"compress": false, "width": 210, "height": 297, "landscape": true, "margins": [10, 10, 10, 10], "scale": 0.5, "fit": false});
    let count = |s: Value| {
        let mut o = base.clone();
        o["stamp"] = stamp(s);
        pages(&plot(&d, &Space::Model, o)).concat().iter().filter(|p| p.1 < 6.0).count()
    };
    let only = |k: &str| json!({"on": true, "drawingName": false, "layoutName": false, "dateTime": false, "fromPaperBorder": true, k: true});
    assert!(count(only("dateTime")) > 0, "drawn in the bottom margin");
    // The scale field reads 1:2, the same strokes as that text in a user field.
    let user = json!({"on": true, "drawingName": false, "layoutName": false, "dateTime": false, "fromPaperBorder": true, "user1": "1:2"});
    assert!(count(only("plotScale")) > 0);
    assert_eq!(count(only("plotScale")), count(user));
}

/// Whether the PNG has dark pixels in a rectangle given in mm from the sheet's lower-left corner.
fn inked(png: &[u8], x: (f64, f64), y: (f64, f64)) -> bool {
    let pm = tiny_skia::Pixmap::decode_png(png).unwrap();
    let k = f64::from(pm.width()) / 297.0;
    let h = f64::from(pm.height());
    ((h - y.1 * k) as u32..(h - y.0 * k) as u32).any(|r| ((x.0 * k) as u32..(x.1 * k) as u32).any(|c| pm.pixel(c, r).is_some_and(|p| p.red() < 128)))
}

#[test]
fn png_plots_show_the_stamp_where_the_pdf_does() {
    let d = drawing();
    let mut o = json!({"output": "png", "resolution": 100, "width": 210, "height": 297, "landscape": true, "margins": [10, 10, 10, 10]});
    let model = plot(&d, &Space::Model, o.clone());
    assert!(!inked(&model, (0.0, 60.0), (0.0, 6.0)));
    o["stamp"] = stamp(json!({"on": true, "fromPaperBorder": true, "offset": [3, 2]}));
    let model = plot(&d, &Space::Model, o.clone());
    assert!(inked(&model, (3.0, 60.0), (2.0, 5.0)), "in the margin a placed plot leaves blank");
    assert!(!inked(&model, (0.0, 2.5), (0.0, 6.0)));
    assert!(inked(&model, (100.0, 200.0), (60.0, 150.0)), "the drawing is still there");
    let layout = plot(&d, &Space::Paper(layouts(&d)[0].clone()), json!({"output": "png", "resolution": 100, "stamp": stamp(json!({"on": true}))}));
    assert!(inked(&layout, (10.0, 60.0), (10.0, 13.0)));
}

#[test]
fn a_layout_svg_is_stamped_and_a_model_svg_says_it_cannot_be() {
    let d = drawing();
    let layout = Space::Paper(layouts(&d)[0].clone());
    let lines = |o: Value| String::from_utf8(plot(&d, &layout, o)).unwrap().matches("<polyline").count();
    assert!(lines(json!({"output": "svg", "stamp": stamp(json!({"on": true}))})) > lines(json!({"output": "svg"})) + 10);
    let e = forja_io::plotter::plot(&d, &Space::Model, &json!({"output": "svg", "stamp": stamp(json!({"on": true}))})).unwrap_err();
    assert!(e.to_string().contains("no sheet to stamp"), "{e}");
}
