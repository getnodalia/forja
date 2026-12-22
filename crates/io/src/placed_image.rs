//! Where a raster image goes on a vector page, and which of its pixels are needed there: shared
//! by the PDF and SVG writers.

use std::sync::Arc;

use forja_doc::Raster;
use forja_geom::{Bounds2, Vec2};
use forja_render::{DImage, clip};

/// A raster image in the page's own coordinates.
pub(crate) struct PlacedImage {
    /// The pixels to paint, with the image's brightness, contrast and transparency setting
    /// applied. Only the part of the picture that can show.
    pub pixels: Arc<Raster>,
    /// Where the top-left corner of the first pixel is.
    pub origin: Vec2,
    /// One pixel to the right and one pixel down.
    pub right: Vec2,
    pub down: Vec2,
    /// Closed outlines the image is cut to, all of them, by the even-odd rule.
    pub clips: Vec<Vec<Vec2>>,
}

/// Place `img` on a page: `to_page` maps world points to it, and only `area` of it shows
/// (`None`: all of it). `None` when nothing of the image shows.
///
/// The pixels that can't be seen are left out, so a sheet with a corner of a large orthophoto
/// doesn't carry all of it, and the corner's coordinates stay small enough for `f32`.
pub(crate) fn place(img: &DImage, to_page: impl Fn(Vec2) -> Vec2, area: Option<&Bounds2>) -> Option<PlacedImage> {
    let corners = img.corners().map(&to_page);
    let [top_left, top_right, _, bottom_left] = corners;
    let (w, h) = (f64::from(img.raster.width()), f64::from(img.raster.height()));
    let placed = DImage { origin: top_left, right: (top_right - top_left) * w.recip(), down: (bottom_left - top_left) * h.recip(), ..img.clone() };
    let clips: Vec<Vec<Vec2>> = img.clips.iter().map(|c| c.iter().map(|q| to_page(*q)).collect()).collect();
    if corners.iter().chain(clips.iter().flatten()).any(|q| !q.is_finite()) || clips.iter().any(|c| c.len() < 3) {
        return None;
    }
    // What shows, in the pixel grid.
    let mut shown = Bounds2::new(Vec2::ZERO, Vec2::new(w, h));
    let on_page = area.map(|a| clip::clip_polygon(&corners, a));
    for outline in clips.iter().chain(&on_page) {
        let grid = outline.iter().map(|q| placed.pixel_of(*q)).collect::<Option<Vec<_>>>()?;
        shown = shown.intersection(&Bounds2::from_points(grid));
    }
    placed.pixel_of(top_left)?;
    if shown.is_empty() || !(shown.min.is_finite() && shown.max.is_finite()) {
        return None;
    }
    // One pixel more around it: neighbours blend into each other where the picture is enlarged.
    let span = |from: f64, to: f64, size: u32| (((from.floor() - 1.0).max(0.0)) as u32, ((to.ceil() + 1.0).min(f64::from(size))) as u32);
    let (x0, x1) = span(shown.min.x, shown.max.x, img.raster.width());
    let (y0, y1) = span(shown.min.y, shown.max.y, img.raster.height());
    let raster = if (x0, y0, x1, y1) == (0, 0, img.raster.width(), img.raster.height()) {
        img.raster.clone()
    } else {
        Arc::new(crop(&img.raster, x0, y0, x1, y1)?)
    };
    let part = DImage { origin: placed.at(f64::from(x0), f64::from(y0)), raster, ..placed };
    Some(PlacedImage { pixels: part.pixels(), origin: part.origin, right: part.right, down: part.down, clips })
}

/// Columns `x0..x1` of rows `y0..y1`.
fn crop(r: &Raster, x0: u32, y0: u32, x1: u32, y1: u32) -> Option<Raster> {
    let (width, height) = (x1.checked_sub(x0)?, y1.checked_sub(y0)?);
    let stride = usize::try_from(r.width()).ok()?.checked_mul(4)?;
    let (from, to) = (usize::try_from(x0).ok()?.checked_mul(4)?, usize::try_from(x1).ok()?.checked_mul(4)?);
    let mut out = Vec::new();
    for row in r.rgba().chunks_exact(stride).skip(usize::try_from(y0).ok()?).take(usize::try_from(height).ok()?) {
        out.extend_from_slice(row.get(from..to)?);
    }
    Raster::new(width, height, out)
}
