// SPDX-License-Identifier: MIT OR Apache-2.0
//! COPYLINK: a picture of the current view on the system clipboard, on white, for a report or a
//! slide. It is a picture: it does not follow the drawing afterwards.

use std::sync::Arc;

use forja_color::Rgb;
use forja_doc::{Drawing, Space};
use forja_geom::{Bounds2, Mat3, Vec2};
use forja_render::raster::{RasterOptions, View};

use crate::CadApp;

/// Pixels per point of the view, so the picture stays sharp in print, and its longest side.
const SHARP: f64 = 2.0;
const MAX_SIDE: f64 = 4096.0;

/// The view seen in the drawing area, `size` points large.
struct Seen {
    center: Vec2,
    height: f64,
    twist: f64,
    size: (f64, f64),
}

/// The drawing turned as the view is: the renderer looks at it straight.
fn turned(d: &Arc<Drawing>, space: &Space, seen: &Seen) -> Arc<Drawing> {
    if seen.twist == 0.0 || !matches!(space, Space::Model) {
        return d.clone();
    }
    let turn = Mat3::rotate_about(seen.center, seen.twist);
    let mut d = Drawing::clone(d);
    for h in d.model.handles() {
        d.model.modify(h, |e| e.kind.transform(&turn));
    }
    Arc::new(d)
}

fn picture(d: &Arc<Drawing>, space: &Space, seen: &Seen) -> Option<egui::ColorImage> {
    let (w, h) = seen.size;
    let ok = |v: f64| v.is_finite() && v > 0.0;
    if !(ok(w) && ok(h) && ok(seen.height) && seen.center.is_finite()) {
        return None;
    }
    let k = SHARP.min(MAX_SIDE / w.max(h));
    let (wide, tall) = ((w * k).round().max(1.0), (h * k).round().max(1.0));
    let view = View { center: seen.center, scale: tall / seen.height, width: wide as u32, height: tall as u32 };
    let px = 1.0 / view.scale;
    let window: Bounds2 = view.world_bounds();
    let opts = forja_render::Options { tolerance: px * 0.5, min_dash: px * 2.0, view: Some(window), ..Default::default() };
    let list = forja_render::build(&turned(d, space, seen), space, &opts);
    let ro = RasterOptions { background: Rgb(255, 255, 255), hairline: 2.0, ..Default::default() };
    let p = forja_render::raster::render(&list, &view, &ro)?;
    Some(egui::ColorImage::from_rgba_premultiplied([p.width() as usize, p.height() as usize], p.data()))
}

/// Put the picture COPYLINK asked for on the clipboard (it needs the egui context).
pub(crate) fn tick(app: &mut CadApp, ctx: &egui::Context) {
    if !std::mem::take(&mut app.copy_view) {
        return;
    }
    let Ok(st) = app.session.state() else { return };
    let (v, doc, space) = (st.paper_view(), st.doc.clone(), st.space.clone());
    // Inside a viewport the picture is of the layout, as the screen shows it.
    let twist = if st.mspace.is_some() { 0.0 } else { st.view().twist };
    let seen = Seen { center: v.center, height: v.height, twist, size: app.session.viewport_px };
    // A panic on a hostile drawing must not take the app down.
    let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| picture(&doc, &space, &seen))).ok().flatten();
    app.session.echo(match image {
        Some(image) => {
            let said = format!("Copied a picture of the view ({} x {}) to the clipboard.", image.width(), image.height());
            ctx.copy_image(image);
            said
        }
        None => "The view could not be drawn.".into(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_engine::Session;
    use serde_json::json;

    fn ink(img: &egui::ColorImage, x: usize, y: usize) -> bool {
        (0..9).any(|i| img[(x + i % 3 - 1, y + i / 3 - 1)] != egui::Color32::WHITE)
    }

    #[test]
    fn the_picture_is_the_view_and_turns_with_it() {
        let mut s = Session::new();
        s.execute("line", &json!({ "points": [[-100, 0], [100, 0]] })).unwrap();
        let st = s.state().unwrap();
        let mut seen = Seen { center: Vec2::ZERO, height: 20.0, twist: 0.0, size: (400.0, 200.0) };
        let img = picture(&st.doc, &st.space, &seen).unwrap();
        assert_eq!(img.size, [800, 400]);
        assert!(ink(&img, 100, 200) && !ink(&img, 400, 60), "a level line");
        seen.twist = std::f64::consts::FRAC_PI_2;
        let img = picture(&st.doc, &st.space, &seen).unwrap();
        assert!(!ink(&img, 100, 200) && ink(&img, 400, 60), "seen upright");
        assert_eq!(s.doc().unwrap().model.len(), 1);
        seen.size = (1e9, 10.0);
        assert!(picture(&s.state().unwrap().doc, &Space::Model, &seen).unwrap().width() <= 4096);
        seen.height = f64::NAN;
        assert!(picture(&s.state().unwrap().doc, &Space::Model, &seen).is_none());
    }
}
