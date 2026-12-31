//! What Home draws beyond the shared Engineering page: the template gallery and the thumbnails of
//! templates and recent drawings. A thumbnail is the drawing itself, rasterised by Forja's own
//! renderer on the canvas colour of the current theme, so a card shows what it will open.
//!
//! Thumbnails are made off the window thread (the web build has none and makes them in place),
//! at most [`MAX_JOBS`] at a time, and are dropped when the theme changes because the ink
//! colours follow the canvas.

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use egui::{Color32, ColorImage, Context, Sense, TextureHandle, TextureId, Ui, vec2};
use forja_color::Rgb;
use forja_doc::{Drawing, Space};
use forja_engine::templates::{self, Builtin};
use forja_render::raster::{RasterOptions, View};
use nodalia_theme::engineering::{self as eng, Look};

use crate::theme::{Tokens, ndl_color};

/// A thumbnail's size in pixels: twice the area a card shows it in, so it stays sharp on a
/// high-density screen.
const THUMB: (u32, u32) = (336, 208);
/// A gallery card.
const CARD: egui::Vec2 = egui::Vec2::new(178.0, 156.0);
/// How many thumbnails are made at the same time.
#[cfg(not(target_arch = "wasm32"))]
const MAX_JOBS: usize = 2;
/// A drawing file larger than this gets no thumbnail: reading it would take longer than it is worth.
#[cfg(not(target_arch = "wasm32"))]
const MAX_FILE: u64 = 24 * 1024 * 1024;

enum Item {
    #[cfg(not(target_arch = "wasm32"))]
    Pending(std::sync::mpsc::Receiver<Option<ColorImage>>),
    Ready(TextureHandle),
    /// Nothing to show (empty or unreadable drawing): the card keeps its icon.
    Missing,
}

/// The thumbnails Home has made, by what they show.
#[derive(Default)]
pub struct Thumbs {
    ground: Option<Rgb>,
    items: HashMap<String, Item>,
}

impl Thumbs {
    /// Forget what was drawn on another background (the theme changed).
    fn follow(&mut self, ground: Rgb) {
        if self.ground != Some(ground) {
            self.ground = Some(ground);
            self.items.clear();
        }
    }

    /// The thumbnail of a built-in template, once it is ready.
    pub fn template(&mut self, ctx: &Context, template: &'static Builtin) -> Option<TextureId> {
        let ground = canvas_ground();
        self.follow(ground);
        let key = format!("template:{}", template.id);
        self.get(ctx, key, move || render(&(template.build)(), ground))
    }

    /// The thumbnail of a drawing file, once it is ready. Never on the web build, which has no
    /// files to read here.
    pub fn file(&mut self, ctx: &Context, path: &str) -> Option<TextureId> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (ctx, path);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ground = canvas_ground();
            self.follow(ground);
            // The modification time is part of the key: a drawing saved since gets a new picture.
            let meta = std::fs::metadata(path).ok()?;
            let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            let key = format!("file:{path}:{stamp}");
            let (path, size) = (path.to_string(), meta.len());
            self.get(ctx, key, move || {
                if size > MAX_FILE {
                    return None;
                }
                let bytes = std::fs::read(&path).ok()?;
                render(&forja_io::read(&bytes, Path::new(&path)).ok()?, ground)
            })
        }
    }

    fn get(&mut self, ctx: &Context, key: String, job: impl FnOnce() -> Option<ColorImage> + Send + 'static) -> Option<TextureId> {
        match self.items.get_mut(&key) {
            Some(Item::Ready(texture)) => return Some(texture.id()),
            Some(Item::Missing) => return None,
            #[cfg(not(target_arch = "wasm32"))]
            Some(Item::Pending(rx)) => {
                match rx.try_recv() {
                    Ok(image) => {
                        let item = image.map_or(Item::Missing, |image| Item::Ready(ctx.load_texture(&key, image, egui::TextureOptions::LINEAR)));
                        let id = if let Item::Ready(t) = &item { Some(t.id()) } else { None };
                        self.items.insert(key, item);
                        return id;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.items.insert(key, Item::Missing);
                    }
                }
                return None;
            }
            None => {}
        }
        #[cfg(target_arch = "wasm32")]
        {
            let item = job().map_or(Item::Missing, |image| Item::Ready(ctx.load_texture(&key, image, egui::TextureOptions::LINEAR)));
            let id = if let Item::Ready(t) = &item { Some(t.id()) } else { None };
            self.items.insert(key, item);
            id
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let running = self.items.values().filter(|i| matches!(i, Item::Pending(_))).count();
            if running >= MAX_JOBS {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
                return None;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let wake = ctx.clone();
            let spawned = std::thread::Builder::new().name("forja-thumb".into()).spawn(move || {
                // A panic in a hostile drawing drops the sender: the card keeps its icon.
                let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).ok().flatten();
                let _ = tx.send(image);
                wake.request_repaint();
            });
            self.items.insert(key, if spawned.is_ok() { Item::Pending(rx) } else { Item::Missing });
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            None
        }
    }
}

/// The colour a model-space drawing is shown on in the current theme.
fn canvas_ground() -> Rgb {
    let c = Tokens::get().canvas;
    Rgb(c.r(), c.g(), c.b())
}

/// The model space of `d` fitted into a thumbnail, or `None` when there is nothing to draw.
fn render(d: &Drawing, ground: Rgb) -> Option<ColorImage> {
    let space = Space::Model;
    let bounds = d.extents(&space);
    if bounds.is_empty() {
        return None;
    }
    let view = View::fit(&bounds, THUMB.0, THUMB.1, 0.1);
    // Two pixels in drawing units: finer detail than that can't be seen, and a dense drawing
    // would take long to build with it.
    let px = 1.0 / view.scale.max(1e-12);
    let opts = forja_render::Options { tolerance: px * 0.5, min_dash: px * 2.0, ..Default::default() };
    let list = forja_render::build(d, &space, &opts);
    let pixmap = forja_render::raster::render(&list, &view, &RasterOptions { background: ground, hairline: 1.6, px_per_mm: 0.0, antialias: true })?;
    Some(ColorImage::from_rgba_premultiplied([pixmap.width() as usize, pixmap.height() as usize], pixmap.data()))
}

/// The translated name and detail of a built-in template.
pub fn template_text(id: &str) -> (&'static str, &'static str) {
    match id {
        "mechanical-a3" => (crate::tl!("Mechanical, A3"), crate::tl!("ISO sheet in mm with a title block")),
        "architecture" => (crate::tl!("Architecture plan"), crate::tl!("Metric, structural grid and layers")),
        "civil-site" => (crate::tl!("Civil site plan"), crate::tl!("Metres, survey grid and C-layers")),
        "electrical-a3" => (crate::tl!("Electrical, A3"), crate::tl!("Single-line sheet with symbols")),
        _ => ("", ""),
    }
}

/// The template cards, in the shared cards' look but with the drawing itself on top. Returns the
/// template clicked.
pub fn template_gallery(ui: &mut Ui, look: &Look, thumbs: &mut Thumbs) -> Option<&'static Builtin> {
    let p = &look.palette;
    let ctx = ui.ctx().clone();
    let ground = Tokens::get().canvas;
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        for template in templates::BUILTIN {
            let (name, detail) = template_text(template.id);
            let (rect, resp) = ui.allocate_exact_size(CARD, Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let hovered = resp.hovered();
            let (fill, edge) = if hovered { (p.control_bg_hover, p.accent_default) } else { (p.surface_raised, p.border_subtle) };
            let painter = ui.painter();
            painter.rect(rect, eng::layout::ISLAND_RADIUS, ndl_color(fill), egui::Stroke::new(1.0, ndl_color(edge)), egui::StrokeKind::Inside);
            // The drawing, on the canvas colour, in a window inset from the card's edge.
            let window = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(CARD.x - 16.0, (CARD.x - 16.0) * THUMB.1 as f32 / THUMB.0 as f32));
            painter.rect_filled(window, 8.0, ground);
            match thumbs.template(&ctx, template) {
                Some(id) => {
                    painter.image(id, window, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    if let Some(glyph) = nodalia_theme::icons::get(template.icon) {
                        let mark = egui::Rect::from_center_size(window.center(), vec2(32.0, 32.0));
                        painter.rect_stroke(window, 8.0, egui::Stroke::new(1.0, ndl_color(p.border_subtle)), egui::StrokeKind::Inside);
                        nodalia_theme::icons::suite::paint_color_tool(painter, mark, glyph, ndl_color(p.text_secondary), ndl_color(p.accent_default));
                    }
                }
            }
            painter.rect_stroke(window, 8.0, egui::Stroke::new(1.0, ndl_color(p.border_subtle)), egui::StrokeKind::Inside);
            let width = rect.width() - 28.0;
            let name_galley = single_line(ui, name, eng::label(), ndl_color(p.text_primary), width);
            let detail_galley = single_line(ui, detail, eng::caption(), ndl_color(p.text_secondary), width);
            let top = window.bottom() + 9.0;
            let painter = ui.painter();
            painter.galley(egui::pos2(rect.left() + 14.0, top), name_galley.clone(), ndl_color(p.text_primary));
            painter.galley(egui::pos2(rect.left() + 14.0, top + name_galley.size().y + 2.0), detail_galley, ndl_color(p.text_secondary));
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                picked = Some(template);
            }
        }
    });
    picked
}

/// `text` on one line that ends in "…" when `width` is too small for it.
fn single_line(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_a_thumbnail_with_something_drawn() {
        let ground = Rgb(33, 40, 48);
        for template in templates::BUILTIN {
            let image = render(&(template.build)(), ground).unwrap_or_else(|| panic!("{} has no thumbnail", template.id));
            assert_eq!(image.size, [THUMB.0 as usize, THUMB.1 as usize]);
            let ground = Color32::from_rgb(ground.0, ground.1, ground.2);
            let ink = image.pixels.iter().filter(|c| **c != ground).count();
            assert!(ink > 400, "{}: only {ink} pixels differ from the background", template.id);
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn a_recent_drawing_gets_a_thumbnail_and_a_bad_file_gets_none() {
        let dir = std::env::temp_dir().join(format!("forja-home-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.dxf");
        let bad = dir.join("bad.dxf");
        std::fs::write(&good, forja_io::write(&(templates::BUILTIN[1].build)(), &good).unwrap()).unwrap();
        std::fs::write(&bad, b"this is not a drawing").unwrap();
        let (ctx, mut thumbs) = (Context::default(), Thumbs::default());
        let wait = |thumbs: &mut Thumbs, path: &std::path::Path| {
            let started = std::time::Instant::now();
            loop {
                if let Some(id) = thumbs.file(&ctx, &path.to_string_lossy()) {
                    return Some(id);
                }
                // A file that can't be drawn settles as missing: stop asking once it has.
                if thumbs.items.values().any(|i| matches!(i, Item::Missing)) && path == bad {
                    return None;
                }
                assert!(started.elapsed() < std::time::Duration::from_secs(20), "no answer for {}", path.display());
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        assert!(wait(&mut thumbs, &good).is_some());
        assert!(wait(&mut thumbs, &bad).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_drawing_has_no_thumbnail() {
        assert!(render(&Drawing::new_metric(), Rgb(0, 0, 0)).is_none());
    }

    #[test]
    fn every_template_has_its_text() {
        for template in templates::BUILTIN {
            let (name, detail) = template_text(template.id);
            assert!(!name.is_empty() && !detail.is_empty(), "{} has no text", template.id);
        }
    }
}
