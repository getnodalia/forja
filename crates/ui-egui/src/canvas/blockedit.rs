//! The Block Editor on the canvas (BEDIT): a tint over the drawing area so the editor can't be
//! mistaken for the drawing, the block's base point marked at the origin, and a bar with the
//! block's name and Save Block, Save Block As and Close Block Editor.

use egui::{Rect, RichText, Stroke, vec2};
use forja_engine::geom::Vec2;
use serde_json::json;

use super::Xf;
use crate::CadApp;
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

fn id() -> egui::Id {
    egui::Id::unique("forja-block-editor-bar")
}

/// The block the Block Editor is editing in the drawing shown, and whether it has unsaved changes.
fn editing(app: &CadApp) -> Option<(String, bool)> {
    let st = app.session.state().ok()?;
    st.block_editor().map(|n| (n.to_string(), st.block_unsaved()))
}

/// Tint the drawing area while the Block Editor is open (under the drawing).
pub(super) fn wash(app: &CadApp, p: &egui::Painter, rect: Rect) {
    if editing(app).is_some() {
        p.rect_filled(rect, 0.0, Tokens::get().accent.gamma_multiply(0.12));
    }
}

/// The base point marker and the Block Editor bar (over the drawing).
pub(super) fn paint(app: &mut CadApp, ctx: &egui::Context, p: &egui::Painter, xf: &Xf, rect: Rect) {
    let Some((name, unsaved)) = editing(app) else { return };
    let t = Tokens::get();
    // The base point: the origin of the editor's coordinates.
    let o = xf.to_screen(Vec2::ZERO);
    if rect.expand(16.0).contains(o) {
        let st = Stroke::new(1.5, t.accent);
        p.circle_stroke(o, 6.0, st);
        p.line_segment([o - vec2(12.0, 0.0), o + vec2(12.0, 0.0)], st);
        p.line_segment([o - vec2(0.0, 12.0), o + vec2(0.0, 12.0)], st);
    }
    super::blockelements::paint(app, p, xf);
    let elements = super::blockelements::elements(app).unwrap_or_default();
    let dim = app.session.doc().is_ok_and(|d| d.header.i64("BVMODE", 0) == 1);
    let mut action: Option<Act> = None;
    egui::Area::new(id()).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_TOP).fixed_pos(rect.center_top() + vec2(0.0, 8.0)).show(
        ctx,
        |ui| {
            egui::Frame::new().fill(t.cmd_bg).stroke(Stroke::new(1.0, t.accent)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::tl!("Block Editor")).color(t.accent).strong());
                    ui.label(RichText::new(&name).color(t.text));
                    if unsaved {
                        ui.label(RichText::new("●").color(t.warn)).on_hover_text(crate::tl!("Unsaved changes"));
                    }
                    ui.separator();
                    if let Some(state) = &elements.state {
                        states(ui, state, &elements.states, dim, &mut action);
                        ui.separator();
                    }
                    if ui.add_enabled(unsaved, egui::Button::new(crate::tl!("Save Block"))).clicked() {
                        action = Some(Act::Run("bsave", json!({})));
                    }
                    // The drawing itself has no block to save under another name.
                    let current = name == forja_engine::blockedit::CURRENT_DRAWING;
                    if ui.add_enabled(!current, egui::Button::new(crate::tl!("Save Block As"))).clicked() {
                        action = Some(Act::Start("bsaveas"));
                    }
                    if ui.button(crate::tl!("Close Block Editor")).clicked() {
                        action = Some(Act::Start("bclose"));
                    }
                });
            });
        },
    );
    match action {
        // Prompting commands start like a menu item.
        Some(Act::Start(id)) => app.start(id),
        Some(Act::Run(id, params)) => {
            if let Err(e) = app.run(id, params) {
                app.session.echo(e);
            }
        }
        None => {}
    }
}

/// What a control on the bar asks for.
enum Act {
    Start(&'static str),
    Run(&'static str, serde_json::Value),
}

/// The visibility state shown, to change it, and whether what it hides is seen dimmed.
fn states(ui: &mut egui::Ui, current: &str, all: &[String], dim: bool, action: &mut Option<Act>) {
    let label = ui.label(crate::tl!("Visibility state:"));
    let combo = crate::ndl_widgets::combo("block-editor-state").selected_text(current).show_ui(ui, |ui| {
        for s in all {
            if ui.selectable_label(s == current, s).clicked() && s != current {
                *action = Some(Act::Run("bvstate", json!({ "action": "set", "name": s })));
            }
        }
    });
    combo.response.labelled_by(label.id);
    let mut on = dim;
    if ui.check(&mut on, crate::tl!("Show Hidden Dimmed")).clicked() {
        *action = Some(Act::Run("setvar", json!({ "name": "BVMODE", "value": i32::from(on) })));
    }
}
