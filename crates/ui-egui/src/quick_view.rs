// SPDX-License-Identifier: MIT OR Apache-2.0
//! QVLAYOUT: previews of model space and every layout in a row along the bottom, to go from one
//! to another by picture. QVLAYOUTCLOSE, or the close button, puts them away.
//!
//! A preview is the space itself drawn by Forja's own renderer, at most one per frame so a large
//! drawing with many layouts keeps answering; it is redrawn when the drawing or the theme changes.

use std::collections::HashMap;

use egui::{Color32, Sense, TextureHandle, pos2, vec2};
use forja_color::Rgb;
use forja_doc::{Drawing, Space};
use forja_geom::Bounds2;
use forja_render::raster::{RasterOptions, View};
use serde_json::json;

use crate::theme::Tokens;
use crate::{CadApp, icons};

/// A preview's frame, in points.
const FRAME: egui::Vec2 = vec2(168.0, 104.0);
/// A preview's pixels per point, so it stays sharp on a high-density screen.
const SHARP: f32 = 2.0;
/// The most previews the strip lists.
const MAX_SPACES: usize = 256;

/// What a preview was drawn from: the drawing, its state and the ground colour.
type Key = (u64, u64, [u8; 3]);

struct Preview {
    key: Key,
    /// `None` for a space with nothing to draw.
    texture: Option<TextureHandle>,
}

/// The Quick View Layouts strip.
#[derive(Default)]
pub struct QuickView {
    pub open: bool,
    previews: HashMap<String, Preview>,
}

impl QuickView {
    pub fn close(&mut self) {
        self.open = false;
        self.previews.clear();
    }
}

/// What a space shows: a layout's whole sheet, or everything in model space.
fn extent(d: &Drawing, space: &Space) -> Bounds2 {
    match space {
        Space::Model => d.extents(space),
        Space::Paper(name) => forja_render::paper::sheet(d, name).map_or(Bounds2::EMPTY, |s| Bounds2::new(s.origin, s.origin + s.size)),
    }
}

fn render(d: &Drawing, space: &Space, ground: Color32) -> Option<egui::ColorImage> {
    let bounds = extent(d, space);
    if bounds.is_empty() || !bounds.min.is_finite() || !bounds.max.is_finite() {
        return None;
    }
    // A sheet keeps its own shape inside the frame; model space fills the frame.
    let (mut w, mut h) = (FRAME.x * SHARP, FRAME.y * SHARP);
    let (wide, tall) = (bounds.width(), bounds.height());
    if matches!(space, Space::Paper(_)) && wide > 0.0 && tall > 0.0 {
        let k = (f64::from(w) / wide).min(f64::from(h) / tall);
        (w, h) = (((wide * k) as f32).max(8.0), ((tall * k) as f32).max(8.0));
    }
    let margin = if matches!(space, Space::Model) { 0.08 } else { 0.0 };
    let view = View::fit(&bounds, w as u32, h as u32, margin);
    let px = 1.0 / view.scale.max(1e-12);
    let opts = forja_render::Options { tolerance: px * 0.5, min_dash: px * 2.0, ..Default::default() };
    let list = forja_render::build(d, space, &opts);
    let background = Rgb(ground.r(), ground.g(), ground.b());
    let pixmap = forja_render::raster::render(&list, &view, &RasterOptions { background, hairline: 1.2, px_per_mm: 0.0, antialias: true })?;
    Some(egui::ColorImage::from_rgba_premultiplied([pixmap.width() as usize, pixmap.height() as usize], pixmap.data()))
}

/// The strip itself, above the status bar.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.quick_view.open {
        return;
    }
    let t = Tokens::get();
    let Ok(st) = app.session.state() else { return };
    let (uid, revision, doc) = (st.uid, st.revision, st.doc.clone());
    let current = app.session.layout_space().tab_name().to_string();
    let mut layouts: Vec<_> = doc.layouts.iter().collect();
    layouts.sort_by_key(|l| l.tab_order);
    let spaces: Vec<Space> = std::iter::once(Space::Model).chain(layouts.iter().map(|l| Space::Paper(l.name.clone()))).take(MAX_SPACES).collect();
    let mut go: Option<String> = None;
    let mut close = false;
    // One preview is drawn per frame; the others follow on the next ones.
    let mut budget = 1;
    egui::Panel::bottom("cc_quick_view").exact_size(FRAME.y + 42.0).frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::same(8))).show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                let (br, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                icons::paint(ui.painter(), br.shrink(2.0), icons::Icon::Close, false);
                icons::describe_control(ui, &resp, "Close Quick View", None, false);
                close = resp.on_hover_text(crate::tl!("Close Quick View")).clicked();
                egui::ScrollArea::horizontal().id_salt("cc_quick_view_scroll").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for space in &spaces {
                            let name = space.tab_name().to_string();
                            let (rect, resp) = ui.allocate_exact_size(vec2(FRAME.x, FRAME.y + 22.0), Sense::click());
                            let label = format!("{}: {name}", crate::i18n::t("Preview"));
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, name == current, &label));
                            if resp.clicked() {
                                go = Some(name.clone());
                            }
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let ground = if matches!(space, Space::Model) { t.canvas } else { t.paper };
                            let key = (uid, revision, [ground.r(), ground.g(), ground.b()]);
                            let stale = app.quick_view.previews.get(&name).is_none_or(|p| p.key != key);
                            if stale {
                                if budget > 0 {
                                    budget -= 1;
                                    // A panic on a hostile drawing leaves the frame empty.
                                    let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(&doc, space, ground))).ok().flatten();
                                    let texture = image.map(|i| ui.ctx().load_texture(format!("qv:{name}"), i, egui::TextureOptions::LINEAR));
                                    app.quick_view.previews.insert(name.clone(), Preview { key, texture });
                                }
                                ui.ctx().request_repaint();
                            }
                            let frame = egui::Rect::from_min_size(rect.min, FRAME);
                            let painter = ui.painter();
                            painter.rect_filled(frame, 6.0, t.canvas);
                            if let Some(texture) = app.quick_view.previews.get(&name).and_then(|p| p.texture.as_ref()) {
                                let shown = egui::Rect::from_center_size(frame.center(), texture.size_vec2() / SHARP);
                                painter.image(texture.id(), shown, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            let edge = if name == current {
                                t.accent
                            } else if resp.hovered() {
                                t.text
                            } else {
                                t.border
                            };
                            painter.rect_stroke(
                                frame,
                                6.0,
                                egui::Stroke::new(if name == current { 2.0 } else { 1.0 }, edge),
                                egui::StrokeKind::Inside,
                            );
                            let at = pos2(frame.center().x, frame.bottom() + 11.0);
                            let colour = if name == current { t.text } else { t.text_dim };
                            painter.with_clip_rect(rect).text(at, egui::Align2::CENTER_CENTER, shown_name(&name), crate::theme::body(), colour);
                            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                    });
                });
            });
        },
    );
    if close {
        app.quick_view.close();
    }
    if let Some(name) = go {
        let _ = app.run("layout.set", json!({ "name": name }));
    }
}

fn shown_name(name: &str) -> String {
    if name == "Model" { crate::i18n::t("Model").to_string() } else { name.to_string() }
}
