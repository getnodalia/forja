//! The status bar's annotation scale list (model space): it shows the current annotation scale
//! (CANNOSCALE) and sets it from the drawing's scale list through `setvar`; its last entry starts
//! SCALELISTEDIT.

use nodalia_theme::engineering::menu;
use serde_json::json;

use crate::CadApp;
use crate::theme::Tokens;

/// Draw the annotation scale list ending at `right` (model space only); returns its left edge,
/// or `right` when nothing is drawn.
pub fn status(app: &mut CadApp, ui: &mut egui::Ui, right: f32, cy: f32) -> f32 {
    if !matches!(app.session.layout_space(), forja_doc::Space::Model) {
        return right;
    }
    let Ok(d) = app.session.doc() else { return right };
    let current = d.current_anno_scale().name;
    let names: Vec<String> = d.scales.iter().map(|s| s.name.clone()).collect();
    let resp = super::status::list_chip(ui, "anno_scale", &current, Tokens::get().text, right, cy);
    crate::icons::describe_control(ui, &resp, "Annotation scale", None, false);
    let resp = resp.on_hover_text(crate::tl!("Annotation scale"));
    let mut pick: Option<String> = None;
    let mut edit = false;
    let look = crate::menus::look();
    menu::popup(egui::Popup::from_toggle_button_response(&resp), &look).show(|ui| {
        ui.set_min_width(menu::metric::MIN_WIDTH);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for n in &names {
                if menu::item(ui, &look, &menu::Item::new(n).checked(n.eq_ignore_ascii_case(&current))).clicked() {
                    pick = Some(n.clone());
                    ui.close();
                }
            }
        });
        menu::separator(ui, &look);
        if menu::item(ui, &look, &menu::Item::new(crate::i18n::t("Scale List...")).gutter()).clicked() {
            edit = true;
            ui.close();
        }
    });
    if let Some(n) = pick {
        let res = app.run("setvar", json!({ "name": "CANNOSCALE", "value": n }));
        app.canvas.list = None;
        if let Err(e) = res {
            app.status = Some((e, crate::now_ms()));
        }
    }
    if edit {
        app.start("scalelistedit");
    }
    resp.rect.left() - 6.0
}
