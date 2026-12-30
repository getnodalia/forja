//! The Dimension Style Manager (DIMSTYLE): the styles with a preview of each, New, Modify,
//! Override, Set Current, Rename, Delete and Compare. It changes the drawing only through the
//! `dimstyle` commands, so every change is one undo step and scriptable.

mod fields;
mod preview;

use egui::{RichText, vec2};
use forja_doc::{DIMVARS, DimStyle};
use serde_json::{Map, Value, json};

pub use fields::Tab;

use crate::CadApp;
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

/// What the manager shows.
#[derive(Clone, Debug, Default)]
pub struct DimStyleDlg {
    /// The style picked in the list.
    pub selected: String,
    pub page: Page,
    /// The last refusal, shown until the next action.
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub enum Page {
    #[default]
    Styles,
    New {
        name: String,
        base: String,
        annotative: bool,
    },
    Edit(Box<Edit>),
    Compare {
        first: String,
        second: String,
    },
    Rename {
        name: String,
    },
}

/// A style being edited.
#[derive(Clone, Debug)]
pub struct Edit {
    pub mode: EditMode,
    pub name: String,
    pub draft: DimStyle,
    /// The style as the page opened it: only what changed is sent.
    original: DimStyle,
    pub tab: Tab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    New,
    Modify,
    Override,
}

impl DimStyleDlg {
    /// Open on the current style.
    pub fn new(app: &CadApp) -> Self {
        let selected = app.session.doc().map(|d| d.header.str("DIMSTYLE", "Standard")).unwrap_or_else(|_| "Standard".into());
        DimStyleDlg { selected, ..Default::default() }
    }
}

/// The page's content size: every page has the same, so the window never resizes.
const WIDTH: f32 = 730.0;
const HEIGHT: f32 = 430.0;

pub(super) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    if app.session.doc().is_err() {
        super::no_drawing(ctx, "Dimension Style Manager", open);
        return;
    }
    let mut dlg = app.dimstyle_dlg.take().unwrap_or_else(|| DimStyleDlg::new(app));
    let mut window_open = true;
    crate::ndl_window::Window::new(crate::tl!("Dimension Style Manager"))
        .id(egui::Id::unique("Dimension Style Manager"))
        .open(&mut window_open)
        .collapsible(false)
        .resizable(false)
        .default_size(vec2(WIDTH, HEIGHT))
        .show(ctx, |ui| {
            // A fixed box below the title, so moving between pages never resizes the window.
            ui.allocate_ui_with_layout(vec2(WIDTH, HEIGHT), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_size(vec2(WIDTH, HEIGHT));
                ui.set_max_size(vec2(WIDTH, HEIGHT));
                let page = std::mem::take(&mut dlg.page);
                dlg.page = match page {
                    Page::Styles => styles_page(app, ui, &mut dlg, open),
                    Page::New { name, base, annotative } => new_page(app, ui, name, base, annotative),
                    Page::Edit(edit) => edit_page(app, ui, &mut dlg, edit),
                    Page::Compare { first, second } => compare_page(app, ui, first, second),
                    Page::Rename { name } => rename_page(app, ui, &mut dlg, name),
                };
            });
        });
    if !window_open {
        *open = false;
    }
    app.dimstyle_dlg = (*open).then_some(dlg);
}

fn names(app: &CadApp) -> Vec<String> {
    app.session.doc().map(|d| d.dim_styles.iter().map(|s| s.name.clone()).collect()).unwrap_or_default()
}

fn current_name(app: &CadApp) -> String {
    app.session.doc().map(|d| d.header.str("DIMSTYLE", "Standard")).unwrap_or_default()
}

fn style(app: &CadApp, name: &str) -> DimStyle {
    app.session.doc().ok().and_then(|d| d.dim_style(name).cloned()).unwrap_or_default()
}

fn overrides(app: &CadApp) -> Map<String, Value> {
    app.session.doc().map(|d| d.dim_overrides()).unwrap_or_default()
}

fn show_preview(app: &CadApp, ui: &mut egui::Ui, style: &DimStyle, size: egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, crate::tl!("Preview")));
    let text_styles = app.session.doc().map(|d| d.text_styles.as_slice()).unwrap_or_default();
    preview::paint(ui, rect, style, text_styles);
}

/// Run a command, keeping its refusal to show.
fn run(app: &mut CadApp, dlg: &mut DimStyleDlg, id: &str, params: Value) -> bool {
    match app.run(id, params) {
        Ok(_) => {
            dlg.message = None;
            true
        }
        Err(e) => {
            dlg.message = Some(e);
            false
        }
    }
}

fn edit(mode: EditMode, name: String, draft: DimStyle) -> Page {
    Page::Edit(Box::new(Edit { mode, name, original: draft.clone(), draft, tab: Tab::default() }))
}

fn styles_page(app: &mut CadApp, ui: &mut egui::Ui, dlg: &mut DimStyleDlg, open: &mut bool) -> Page {
    let t = Tokens::get();
    let styles = names(app);
    let current = current_name(app);
    if !styles.iter().any(|n| n.eq_ignore_ascii_case(&dlg.selected)) {
        dlg.selected.clone_from(&current);
    }
    let over = overrides(app);
    let mut next = Page::Styles;
    let is_current = dlg.selected.eq_ignore_ascii_case(&current);
    ui.label(RichText::new(crate::tf!("Current style: {current}", current = crate::i18n::keyword(&current))).color(t.text_dim));
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(170.0);
            ui.label(RichText::new(crate::tl!("Styles")).strong());
            egui::ScrollArea::vertical().id_salt("dimstyles").max_height(310.0).auto_shrink([false, false]).show(ui, |ui| {
                for name in &styles {
                    let mut label = RichText::new(crate::i18n::keyword(name));
                    if name.eq_ignore_ascii_case(&current) {
                        label = label.strong();
                    }
                    if ui.selectable_label(name.eq_ignore_ascii_case(&dlg.selected), label).clicked() {
                        dlg.selected.clone_from(name);
                        dlg.message = None;
                    }
                }
            });
        });
        ui.vertical(|ui| {
            let mut shown = style(app, &dlg.selected);
            if is_current {
                shown = shown.with_overrides(&over);
            }
            ui.label(RichText::new(crate::tf!("Preview of: {name}", name = crate::i18n::keyword(&dlg.selected))).strong());
            show_preview(app, ui, &shown, vec2(370.0, 300.0));
            if is_current && !over.is_empty() {
                let vars: Vec<&str> = DIMVARS.iter().filter(|(_, f)| over.contains_key(*f)).map(|(v, _)| *v).collect();
                ui.label(RichText::new(crate::tf!("Overrides: {list}", list = vars.join(", "))).color(t.text_dim));
            }
        });
        ui.vertical(|ui| {
            ui.set_width(165.0);
            let width = vec2(165.0, 26.0);
            let button = |ui: &mut egui::Ui, enabled: bool, label: &str| ui.add_enabled(enabled, egui::Button::new(label).min_size(width)).clicked();
            if button(ui, !is_current, crate::tl!("Set Current")) {
                let name = dlg.selected.clone();
                run(app, dlg, "dimstyle.current", json!({ "name": name }));
            }
            if button(ui, true, crate::tl!("New…")) {
                next = Page::New { name: String::new(), base: dlg.selected.clone(), annotative: style(app, &dlg.selected).annotative };
            }
            if button(ui, true, crate::tl!("Modify…")) {
                next = edit(EditMode::Modify, dlg.selected.clone(), style(app, &dlg.selected));
            }
            if button(ui, is_current, crate::tl!("Override…")) {
                next = edit(EditMode::Override, current.clone(), style(app, &current).with_overrides(&over));
            }
            if button(ui, true, crate::tl!("Compare…")) {
                let second = styles.iter().find(|n| !n.eq_ignore_ascii_case(&dlg.selected)).unwrap_or(&dlg.selected).clone();
                next = Page::Compare { first: dlg.selected.clone(), second };
            }
            if button(ui, !dlg.selected.eq_ignore_ascii_case("Standard"), crate::tl!("Rename…")) {
                next = Page::Rename { name: dlg.selected.clone() };
            }
            if button(ui, !dlg.selected.eq_ignore_ascii_case("Standard") && !is_current, crate::tl!("Delete")) {
                let name = dlg.selected.clone();
                run(app, dlg, "dimstyle.delete", json!({ "name": name }));
            }
        });
    });
    if let Some(m) = &dlg.message {
        ui.label(RichText::new(m).color(t.grip_hot));
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
        if ui.button(crate::tl!("Close")).clicked() {
            *open = false;
        }
    });
    next
}

/// A labelled combo of style names.
fn style_combo(ui: &mut egui::Ui, salt: &str, label: &str, value: &mut String, styles: &[String]) {
    let l = ui.label(label).id;
    let r = crate::ndl_widgets::combo(("dimstyle", salt)).width(200.0).selected_text(crate::i18n::keyword(value)).show_ui(ui, |ui| {
        for name in styles {
            if ui.selectable_label(name == value, crate::i18n::keyword(name)).clicked() {
                value.clone_from(name);
            }
        }
    });
    r.response.labelled_by(l);
}

fn name_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    let l = ui.label(label).id;
    ui.add(egui::TextEdit::singleline(value).frame(crate::theme::field()).desired_width(200.0)).labelled_by(l);
}

fn new_page(app: &mut CadApp, ui: &mut egui::Ui, mut name: String, mut base: String, mut annotative: bool) -> Page {
    let styles = names(app);
    ui.label(RichText::new(crate::tl!("New Dimension Style")).strong());
    ui.add_space(8.0);
    egui::Grid::new("dimstyle_new").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        name_field(ui, crate::tl!("New style name"), &mut name);
        ui.end_row();
        style_combo(ui, "base", crate::tl!("Start with"), &mut base, &styles);
        ui.end_row();
        ui.label("");
        ui.check(&mut annotative, crate::tl!("Annotative"));
        ui.end_row();
    });
    let trimmed = name.trim().to_string();
    let taken = styles.iter().any(|n| n.eq_ignore_ascii_case(&trimmed));
    if taken {
        ui.label(RichText::new(crate::tl!("A style with that name already exists.")).color(Tokens::get().grip_hot));
    }
    let mut next = None;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(crate::tl!("Cancel")).clicked() {
                    next = Some(Page::Styles);
                }
                if ui.add_enabled(!trimmed.is_empty() && !taken, egui::Button::new(crate::tl!("Continue"))).clicked() {
                    let mut draft = style(app, &base);
                    draft.name.clone_from(&trimmed);
                    draft.annotative = annotative;
                    next = Some(edit(EditMode::New, trimmed.clone(), draft));
                }
            });
        });
    });
    next.unwrap_or(Page::New { name, base, annotative })
}

/// The command that applies an edit, if it changes anything.
fn commit(e: &Edit) -> Option<Value> {
    let Ok(Value::Object(new)) = serde_json::to_value(&e.draft) else { return None };
    let Ok(Value::Object(old)) = serde_json::to_value(&e.original) else { return None };
    let mut p: Map<String, Value> = new
        .into_iter()
        .filter(|(k, v)| k != "name" && (e.mode == EditMode::New || old.get(k) != Some(v)))
        .filter(|(k, _)| e.mode != EditMode::Override || DIMVARS.iter().any(|(_, f)| f == k))
        .collect();
    if p.is_empty() && e.mode != EditMode::New {
        return None;
    }
    p.insert("name".into(), json!(e.name));
    match e.mode {
        EditMode::Override => p.insert("override".into(), json!(true)),
        _ => p.insert("current".into(), json!(false)),
    };
    Some(Value::Object(p))
}

fn edit_page(app: &mut CadApp, ui: &mut egui::Ui, dlg: &mut DimStyleDlg, mut e: Box<Edit>) -> Page {
    let title = match e.mode {
        EditMode::New => crate::tf!("New Dimension Style: {name}", name = e.name),
        EditMode::Modify => crate::tf!("Modify Dimension Style: {name}", name = crate::i18n::keyword(&e.name)),
        EditMode::Override => crate::tf!("Override Current Style: {name}", name = crate::i18n::keyword(&e.name)),
    };
    ui.label(RichText::new(title).strong());
    ui.horizontal_wrapped(|ui| {
        for tab in Tab::ALL {
            if ui.selectable_label(e.tab == tab, crate::i18n::t(tab.label())).clicked() {
                e.tab = tab;
            }
        }
    });
    ui.separator();
    let choices = app
        .session
        .doc()
        .map(|d| fields::Choices {
            text_styles: d.text_styles.iter().map(|s| s.name.clone()).collect(),
            linetypes: d.linetypes.iter().map(|s| s.name.clone()).collect(),
        })
        .unwrap_or_else(|_| fields::Choices { text_styles: Vec::new(), linetypes: Vec::new() });
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(420.0);
            egui::ScrollArea::vertical().id_salt(("dimstyle_fields", e.tab.label())).max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                let salt = egui::Id::unique(("dimstyle_edit", e.name.as_str(), e.mode as u8));
                fields::show(ui, salt, e.tab, &mut e.draft, &choices, e.mode == EditMode::Override);
            });
        });
        ui.vertical(|ui| {
            show_preview(app, ui, &e.draft, vec2(290.0, 250.0));
        });
    });
    if let Some(m) = &dlg.message {
        ui.label(RichText::new(m).color(Tokens::get().grip_hot));
    }
    let mut next = None;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(crate::tl!("Cancel")).clicked() {
                    dlg.message = None;
                    next = Some(Page::Styles);
                }
                if ui.button(crate::tl!("OK")).clicked() {
                    let ok = commit(&e).is_none_or(|p| run(app, dlg, "dimstyle", p));
                    if ok {
                        dlg.selected.clone_from(&e.name);
                        next = Some(Page::Styles);
                    }
                }
            });
        });
    });
    next.unwrap_or(Page::Edit(e))
}

fn compare_page(app: &mut CadApp, ui: &mut egui::Ui, mut first: String, mut second: String) -> Page {
    let styles = names(app);
    ui.label(RichText::new(crate::tl!("Compare Dimension Styles")).strong());
    ui.add_space(6.0);
    egui::Grid::new("dimstyle_compare_pick").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        style_combo(ui, "first", crate::tl!("Compare"), &mut first, &styles);
        ui.end_row();
        style_combo(ui, "second", crate::tl!("With"), &mut second, &styles);
        ui.end_row();
    });
    ui.separator();
    let result = app.run("dimstyle.compare", json!({ "first": first, "second": second }));
    let rows = result.ok().and_then(|v| v.get("differences").and_then(Value::as_array).cloned()).unwrap_or_default();
    if rows.is_empty() {
        ui.label(crate::tl!("The two styles are the same."));
    } else {
        egui::ScrollArea::vertical().id_salt("dimstyle_differences").max_height(260.0).auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("dimstyle_diff").num_columns(3).striped(true).spacing(vec2(24.0, 4.0)).show(ui, |ui| {
                ui.label(RichText::new(crate::tl!("Variable")).strong());
                ui.label(RichText::new(crate::i18n::keyword(&first)).strong());
                ui.label(RichText::new(crate::i18n::keyword(&second)).strong());
                ui.end_row();
                let text = |v: Option<&Value>| match v {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Object(o)) => {
                        o.get("value").map_or_else(|| o.get("kind").and_then(Value::as_str).unwrap_or_default().to_string(), ToString::to_string)
                    }
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                for r in &rows {
                    let variable = r.get("variable").and_then(Value::as_str).unwrap_or_default();
                    ui.label(variable);
                    ui.label(fields::display(variable, &text(r.get("first"))));
                    ui.label(fields::display(variable, &text(r.get("second"))));
                    ui.end_row();
                }
            });
        });
    }
    let mut back = false;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
        back = ui.button(crate::tl!("Close")).clicked();
    });
    if back { Page::Styles } else { Page::Compare { first, second } }
}

fn rename_page(app: &mut CadApp, ui: &mut egui::Ui, dlg: &mut DimStyleDlg, mut name: String) -> Page {
    ui.label(RichText::new(crate::tf!("Rename {name}", name = dlg.selected)).strong());
    ui.add_space(8.0);
    egui::Grid::new("dimstyle_rename").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
        name_field(ui, crate::tl!("New style name"), &mut name);
        ui.end_row();
    });
    if let Some(m) = &dlg.message {
        ui.label(RichText::new(m).color(Tokens::get().grip_hot));
    }
    let mut next = None;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(crate::tl!("Cancel")).clicked() {
                    dlg.message = None;
                    next = Some(Page::Styles);
                }
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(crate::tl!("OK"))).clicked() {
                    let (from, to) = (dlg.selected.clone(), name.trim().to_string());
                    if run(app, dlg, "dimstyle.rename", json!({ "from": from, "to": to })) {
                        dlg.selected = to;
                        next = Some(Page::Styles);
                    }
                }
            });
        });
    });
    next.unwrap_or(Page::Rename { name })
}
