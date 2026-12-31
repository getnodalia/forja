//! The Layers palette: the drawing's layers with their colour, how many objects each holds and
//! whether it shows. A click makes a layer current, a double click renames it, and the buttons that
//! are not always there (freeze, lock) appear under the pointer or while they are on.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Rect, Sense, Stroke, pos2, vec2};
use forja_color::Color;
use nodalia_theme::engineering::menu;
use serde_json::{Value, json};

use super::{INDENT, title_button};
use crate::CadApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

const ROW: f32 = 28.0;
/// Each of the buttons at the end of a row.
const CELL: f32 = 22.0;

/// The layer being renamed in the palette and its new name so far.
type Renaming = Option<(String, String)>;

fn renaming_id() -> egui::Id {
    egui::Id::unique("palette-layer-rename")
}

/// The objects on each layer (its name in lower case), counted once per drawing revision.
fn counts(ui: &egui::Ui, app: &CadApp) -> Arc<HashMap<String, usize>> {
    type Kept = ((u64, u64), Arc<HashMap<String, usize>>);
    let Ok(st) = app.session.state() else { return Arc::default() };
    let key = (st.uid, st.revision);
    let id = egui::Id::unique("palette-layer-counts");
    if let Some((kept, counts)) = ui.data(|d| d.get_temp::<Kept>(id))
        && kept == key
    {
        return counts;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let entities = match &st.space {
        forja_doc::Space::Paper(name) => st.doc.layout(name).map(|l| &l.entities),
        forja_doc::Space::Model => Some(&st.doc.model),
    };
    for e in entities.into_iter().flat_map(|list| list.iter()) {
        if let Some(n) = counts.get_mut(e.common.layer.as_str()) {
            *n += 1;
        } else {
            counts.insert(e.common.layer.clone(), 1);
        }
    }
    let mut lower: HashMap<String, usize> = HashMap::new();
    for (name, n) in counts {
        *lower.entry(name.to_lowercase()).or_default() += n;
    }
    let counts = Arc::new(lower);
    ui.data_mut(|d| d.insert_temp::<Kept>(id, (key, counts.clone())));
    counts
}

/// The title's buttons: a new layer, and the menu with the layer tools and the saved states.
pub(crate) fn layers_actions(app: &mut CadApp, ui: &mut egui::Ui) {
    if app.session.doc().is_err() {
        return;
    }
    if title_button(ui, "plus", "New Layer").clicked() {
        let mut n = 1;
        while app.session.doc().is_ok_and(|d| d.layer(&format!("Layer{n}")).is_some()) {
            n += 1;
        }
        let name = format!("Layer{n}");
        if app.run("layer.new", json!({ "name": name })).is_ok() {
            ui.data_mut(|d| d.insert_temp::<Renaming>(renaming_id(), Some((name.clone(), name))));
        }
    }
    let look = crate::menus::look().with_drafting();
    let more = title_button(ui, "more-horizontal", "Layer Tools");
    let mut command = None;
    menu::popup(egui::Popup::from_toggle_button_response(&more), &look).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(240.0);
        for (icon, id, name) in [
            (Icon::LayerProps, "ui.dialog.layers", "Layer Properties"),
            (Icon::MakeCurrent, "laymcur", "Make Object's Layer Current"),
            (Icon::LayerMatch, "laymch", "Match Layer"),
            (Icon::LayerPrev, "layerp", "Previous Layer"),
            (Icon::LayerIso, "layiso", "Isolate"),
            (Icon::LayerOff, "layoff", "Turn Off Layer"),
            (Icon::LayerFreeze, "layfrz", "Freeze Layer"),
            (Icon::LayerLock, "laylck", "Lock Layer"),
            (Icon::Unlock, "layulk", "Unlock Layer"),
        ] {
            if menu::item(ui, &look, &menu::Item::new(crate::i18n::t(name)).icon(crate::ndl_icons::tool_name(icon))).clicked() {
                command = Some(id);
                ui.close();
            }
        }
        menu::separator(ui, &look);
        menu::heading(ui, &look, crate::tl!("Layer States"));
        states(app, ui, &look);
    });
    match command {
        Some(id) if id.starts_with("ui.") => app.start(id),
        Some(id) => {
            let _ = app.run(id, json!({}));
        }
        None => {}
    }
}

/// The drawing's saved layer states (a click restores one) and the field that saves the layers as
/// they are now.
fn states(app: &mut CadApp, ui: &mut egui::Ui, look: &nodalia_theme::engineering::Look) {
    let t = Tokens::get();
    let names: Vec<String> = app.session.doc().map(|d| d.layer_states.iter().map(|st| st.name.clone()).collect()).unwrap_or_default();
    let mut run: Option<(&str, String)> = None;
    if names.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(menu::metric::ROW_PAD);
            ui.label(egui::RichText::new(crate::tl!("No saved states yet.")).font(crate::theme::body()).color(t.text_dim));
        });
    }
    egui::ScrollArea::vertical().id_salt("palette-layer-states").max_height(150.0).show(ui, |ui| {
        for name in &names {
            let row = menu::item(ui, look, &menu::Item::new(name)).on_hover_text(crate::tl!("Restore these layer settings"));
            let erase = Rect::from_center_size(pos2(row.rect.right() - 14.0, row.rect.center().y), vec2(20.0, 20.0));
            let resp = ui.interact(erase, ui.scope_id().with(("erase", name)), Sense::click());
            if row.hovered() || resp.hovered() {
                super::flat_icon(ui.painter(), erase.shrink(3.0), "close", if resp.hovered() { t.text } else { t.text_dim });
            }
            icons::describe_control(ui, &resp, "Delete", None, false);
            if resp.clicked() {
                run = Some(("layerstate.delete", name.clone()));
            } else if row.clicked() {
                run = Some(("layerstate.restore", name.clone()));
                ui.close();
            }
        }
    });
    let id = ui.scope_id().with("layer_state_name");
    let mut typed: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let edit = ui.add(
        egui::TextEdit::singleline(&mut typed).frame(crate::theme::field()).hint_text(crate::tl!("Save the layers as…")).desired_width(f32::INFINITY),
    );
    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.trim().is_empty() {
        run = Some(("layerstate.save", typed.trim().to_string()));
        typed.clear();
        ui.close();
    }
    ui.data_mut(|d| d.insert_temp(id, typed));
    if let Some((command, name)) = run {
        let _ = app.run(command, json!({ "name": name }));
    }
}

/// One layer as the palette shows it.
struct Row {
    name: String,
    on: bool,
    frozen: bool,
    locked: bool,
    color: Color,
}

/// The palette's body: a row per layer.
pub(crate) fn layers_section(app: &mut CadApp, ui: &mut egui::Ui) {
    let Ok(d) = app.session.doc() else { return };
    let current = d.header.str("CLAYER", "0");
    let rows: Vec<Row> =
        d.layers.iter().map(|l| Row { name: l.name.clone(), on: l.on, frozen: l.frozen, locked: l.locked, color: l.color }).collect();
    let unreconciled = forja_engine::cmd::unreconciled_layers(d);
    let counts = counts(ui, app);
    let mut renaming: Renaming = ui.data(|d| d.get_temp(renaming_id())).unwrap_or_default();
    let mut run: Option<(&str, Value)> = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(6.0);
    for row in &rows {
        let is_current = row.name.eq_ignore_ascii_case(&current);
        if renaming.as_ref().is_some_and(|(name, _)| name.eq_ignore_ascii_case(&row.name)) {
            rename_row(ui, &mut renaming, &mut run);
            continue;
        }
        let n = counts.get(&row.name.to_lowercase()).copied().unwrap_or(0);
        layer_row(app, ui, row, is_current, n, unreconciled.contains(&row.name), &mut run, &mut renaming);
    }
    ui.add_space(6.0);
    ui.data_mut(|d| d.insert_temp(renaming_id(), renaming));
    if let Some((command, params)) = run {
        let _ = app.run(command, params);
    }
}

fn rename_row(ui: &mut egui::Ui, renaming: &mut Renaming, run: &mut Option<(&str, Value)>) {
    let Some((name, buf)) = renaming.as_mut() else { return };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let field = Rect::from_min_max(pos2(rect.left() + INDENT + 8.0, rect.top() + 2.0), pos2(rect.right() - INDENT, rect.bottom() - 2.0));
    let edit = ui.put(field, egui::TextEdit::singleline(buf).frame(crate::theme::field()).font(crate::theme::body()).id_salt("rename_layer"));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, crate::tl!("Name")));
    if !edit.has_focus() && !edit.lost_focus() {
        edit.request_focus();
        return;
    }
    if edit.lost_focus() {
        let new = buf.trim();
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !new.is_empty() && new != name {
            *run = Some(("layer.set", json!({ "name": name, "newName": new })));
        }
        *renaming = None;
    }
}

#[expect(clippy::too_many_arguments)]
fn layer_row(
    app: &mut CadApp,
    ui: &mut egui::Ui,
    row: &Row,
    current: bool,
    count: usize,
    unreconciled: bool,
    run: &mut Option<(&str, Value)>,
    renaming: &mut Renaming,
) {
    let t = Tokens::get();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, &row.name));
    let over = ui.rect_contains_pointer(rect);
    let visible = ui.is_rect_visible(rect);
    let p = ui.painter().clone();
    if visible {
        if current {
            p.rect_filled(rect, 0.0, t.cmd_keyword_hover);
            p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, ROW)), 0.0, t.accent);
        } else if over {
            p.rect_filled(rect, 0.0, t.control_hover);
        }
        let rgb = row.color.resolve(Color::Index(7), Color::Index(7));
        let dot = pos2(rect.left() + INDENT + 4.0, rect.center().y);
        p.circle(dot, 4.5, egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2), Stroke::new(1.0, t.text_faint.gamma_multiply(0.6)));
    }

    // From the right: shown, locked, frozen.
    let mut right = rect.right() - 8.0;
    let mut cell = |icon: &str, name: &str, set: bool, always: bool, key: &'static str, value: bool| {
        let r = Rect::from_min_max(pos2(right - CELL, rect.center().y - CELL / 2.0), pos2(right, rect.center().y + CELL / 2.0));
        let resp = ui.interact(r, ui.scope_id().with((key, &row.name)), Sense::click());
        if visible && (always || over || resp.has_focus()) {
            let ink = if resp.hovered() || resp.has_focus() || (set && !always) {
                t.text
            } else if set {
                t.text_dim
            } else {
                t.text_faint
            };
            super::flat_icon(&p, r.shrink(3.0), icon, ink);
        }
        icons::describe_control(ui, &resp, name, Some(set), false);
        if resp.on_hover_text(crate::i18n::t(name)).clicked() {
            *run = Some(("layer.set", json!({ "name": row.name, key: value })));
        }
        if always || over {
            right -= CELL;
        }
    };
    cell(if row.on { "view" } else { "eye-off" }, "On/Off", row.on, true, "on", !row.on);
    cell(if row.locked { "lock" } else { "unlock" }, "Lock/Unlock", row.locked, row.locked, "locked", !row.locked);
    cell("snowflake", "Freeze/Thaw", row.frozen, row.frozen, "frozen", !row.frozen);
    if unreconciled {
        // Left of the three controls, shown or not: it must not move away as the pointer reaches it.
        right = rect.right() - 8.0 - 3.0 * CELL;
        let mut mark = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("unreconciled", &row.name))
                .max_rect(Rect::from_min_max(pos2(right - 20.0, rect.center().y - 9.0), pos2(right, rect.center().y + 9.0))),
        );
        if crate::layers::unreconciled_mark(&mut mark) {
            *run = Some(("layer.reconcile", json!({ "names": [row.name] })));
        }
        right -= 22.0;
    }

    if visible {
        let ink = if row.on && !row.frozen { t.text } else { t.text_faint };
        if count > 0 {
            let at = pos2(right - 4.0, rect.center().y);
            right = p.text(at, egui::Align2::RIGHT_CENTER, count.to_string(), crate::theme::small(), t.text_dim).left();
        }
        let font = if current { nodalia_theme::engineering::panel_title() } else { crate::theme::body() };
        let left = rect.left() + INDENT + 18.0;
        let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left - 8.0).max(0.0));
        let galley = p.layout_job(job);
        p.galley(pos2(left, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    if resp.double_clicked() && row.name != "0" {
        *renaming = Some((row.name.clone(), row.name.clone()));
    } else if resp.clicked() && !current {
        *run = Some(("layer.current", json!({ "name": row.name })));
    }
    crate::shortcut_menus::attach(app, &resp, |app| crate::shortcut_menus::layer_entries(app, &row.name));
}
