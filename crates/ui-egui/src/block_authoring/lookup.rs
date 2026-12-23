//! The Lookup Table dialog (BLOOKUPTABLE): each row gives the values of some parameters and the
//! name a reference shows for them. OK writes the whole table with one BLOOKUPTABLE.

use egui::RichText;
use forja_engine::blockedit::BlockElements;
use forja_engine::doc::dynblock::{ActionKind, ParameterKind};
use serde_json::{Value, json};

use crate::CadApp;
use crate::canvas::blockelements;
use crate::theme::Tokens;

/// The dialog's name in `ui.dialog`.
pub const DIALOG: &str = "blookuptable";

/// A column being edited: a parameter's value.
#[derive(Clone, Debug, PartialEq)]
struct Column {
    node: i32,
    property: String,
    unmatched: String,
}

#[derive(Default)]
pub struct State {
    /// The lookup parameter the table is of.
    node: i32,
    columns: Vec<Column>,
    /// What a reference shows when no row matches.
    unmatched: String,
    /// Each row: the columns' values, then the lookup's.
    rows: Vec<Vec<String>>,
    error: Option<String>,
}

/// The lookup parameters of the block, by node, with their labels.
fn tables(all: &BlockElements) -> Vec<(i32, String)> {
    let of = |e: &forja_engine::blockedit::ElementParameter| match &e.parameter.kind {
        ParameterKind::Lookup { label, .. } => Some((e.parameter.node, label.clone())),
        _ => None,
    };
    all.parameters.iter().filter_map(of).collect()
}

/// What a column can be: each value a parameter has, but a lookup's: the parameter, the value's
/// name in the table (empty for its only one) and its label.
fn choices(all: &BlockElements) -> Vec<(i32, &'static str, String)> {
    use ParameterKind as K;
    let mut out = Vec::new();
    for e in &all.parameters {
        let n = e.parameter.node;
        match &e.parameter.kind {
            K::Point { label, .. } => {
                out.push((n, "UpdatedX", format!("{label} X")));
                out.push((n, "UpdatedY", format!("{label} Y")));
            }
            K::Lookup { .. } => {}
            k => out.extend(k.label().map(|l| (n, "", l.to_string()))),
        }
    }
    out
}

/// The table of lookup `node` as it is.
fn load(all: &BlockElements, node: i32) -> State {
    let table = all.actions.iter().find_map(|a| match &a.kind {
        ActionKind::Lookup { columns, rows } => columns.iter().position(|c| c.node == node).map(|at| (columns, rows, at)),
        _ => None,
    });
    let Some((columns, rows, at)) = table else { return State { node, ..State::default() } };
    let kept = columns.iter().enumerate().filter(|(i, _)| *i != at);
    let offered = choices(all);
    // A value with no name of its own in `choices` is its parameter's only one.
    let property = |n: i32, p: &str| if offered.iter().any(|(m, q, _)| *m == n && *q == p) { p.to_string() } else { String::new() };
    State {
        node,
        columns: kept.map(|(_, c)| Column { node: c.node, property: property(c.node, &c.property), unmatched: c.unmatched.clone() }).collect(),
        unmatched: columns.get(at).map(|c| c.unmatched.clone()).unwrap_or_default(),
        rows: rows
            .iter()
            .map(|r| {
                let mut row: Vec<String> = r.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, v)| v.clone()).collect();
                row.push(r.get(at).cloned().unwrap_or_default());
                row
            })
            .collect(),
        error: None,
    }
}

pub(super) fn open(app: &mut CadApp, all: &BlockElements, node: Option<i32>) -> Result<Value, String> {
    let tables = tables(all);
    let picked = node.or(app.canvas.block.selected).filter(|n| tables.iter().any(|t| t.0 == *n));
    let Some(node) = picked.or_else(|| tables.first().map(|t| t.0)) else {
        return Err(crate::tl!("The block has no lookup parameter. Add one first.").to_string());
    };
    app.block_authoring.lookup = load(all, node);
    app.ui.dialog = Some(DIALOG.into());
    Ok(Value::Null)
}

impl State {
    /// The table as BLOOKUPTABLE takes it; rows left empty are not part of it.
    fn params(&self) -> Value {
        let columns: Vec<Value> = self
            .columns
            .iter()
            .map(|c| (c.node, c.property.as_str(), c.unmatched.as_str()))
            .chain([(self.node, "", self.unmatched.as_str())])
            .map(|(n, p, u)| json!({ "parameter": n, "property": p, "unmatched": u }))
            .collect();
        let rows: Vec<&Vec<String>> = self.rows.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
        json!({ "parameter": self.node, "columns": columns, "rows": rows })
    }
}

/// What the table's buttons ask for.
enum Act {
    AddRow,
    RemoveRow(usize),
    AddColumn(i32, &'static str),
    RemoveColumn(usize),
    Table(i32),
}

pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let all = blockelements::elements(app).unwrap_or_default();
    let tables = tables(&all);
    // The Block Editor closed, or the parameter was undone or deleted.
    if !tables.iter().any(|t| t.0 == app.block_authoring.lookup.node) {
        *open = false;
        return;
    }
    let mut act = None;
    let (mut ok, mut cancel) = (false, false);
    let st = &mut app.block_authoring.lookup;
    let offered = choices(&all);
    crate::ndl_window::Window::new(crate::tl!("Lookup Table"))
        .id(egui::Id::unique("Lookup Table"))
        .open(open)
        .resizable(false)
        .default_width(560.0)
        .show(ctx, |ui| {
            if tables.len() > 1 {
                ui.horizontal(|ui| {
                    let label = ui.label(crate::tl!("Lookup parameter:"));
                    let now = tables.iter().find(|t| t.0 == st.node).map(|t| t.1.clone()).unwrap_or_default();
                    let combo = crate::ndl_widgets::combo("lookup-table-of").selected_text(now).show_ui(ui, |ui| {
                        for (n, name) in &tables {
                            if ui.selectable_label(*n == st.node, name).clicked() {
                                act = Some(Act::Table(*n));
                            }
                        }
                    });
                    combo.response.labelled_by(label.id);
                });
            }
            table(ui, st, &offered, &mut act);
            ui.horizontal(|ui| {
                if ui.button(crate::tl!("Add Row")).clicked() {
                    act = Some(Act::AddRow);
                }
                let free: Vec<_> = offered.iter().filter(|(n, p, _)| !st.columns.iter().any(|c| c.node == *n && c.property == *p)).collect();
                ui.add_enabled_ui(!free.is_empty(), |ui| {
                    ui.menu_button(crate::tl!("Add Property"), |ui| {
                        for (n, p, label) in free {
                            if ui.button(label).clicked() {
                                act = Some(Act::AddColumn(*n, p));
                                ui.close();
                            }
                        }
                    });
                });
            });
            ui.horizontal(|ui| {
                let label = ui.label(crate::tl!("When no row matches:"));
                ui.add(egui::TextEdit::singleline(&mut st.unmatched).frame(crate::theme::field()).desired_width(160.0)).labelled_by(label.id);
            });
            if let Some(e) = &st.error {
                ui.label(RichText::new(e).color(Tokens::get().warn));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ok = ui.button(crate::tl!("OK")).clicked();
                    cancel = ui.button(crate::tl!("Cancel")).clicked();
                });
            });
        });
    match act {
        Some(Act::AddRow) => st.rows.push(vec![String::new(); st.columns.len() + 1]),
        Some(Act::RemoveRow(i)) if i < st.rows.len() => {
            st.rows.remove(i);
        }
        Some(Act::AddColumn(node, property)) => {
            let at = st.columns.len();
            st.columns.push(Column { node, property: property.into(), unmatched: String::new() });
            st.rows.iter_mut().for_each(|r| r.insert(at.min(r.len()), String::new()));
        }
        Some(Act::RemoveColumn(i)) if i < st.columns.len() => {
            st.columns.remove(i);
            for r in st.rows.iter_mut().filter(|r| i < r.len()) {
                r.remove(i);
            }
        }
        Some(Act::Table(n)) => *st = load(&all, n),
        _ => {}
    }
    if cancel {
        *open = false;
    }
    if ok {
        let params = app.block_authoring.lookup.params();
        match app.run("blookuptable", params) {
            Ok(_) => *open = false,
            Err(e) => app.block_authoring.lookup.error = Some(e),
        }
    }
}

/// The table: a column for each value, then the lookup's.
fn table(ui: &mut egui::Ui, st: &mut State, offered: &[(i32, &'static str, String)], act: &mut Option<Act>) {
    const WIDTH: f32 = 120.0;
    let mut titles: Vec<String> = st
        .columns
        .iter()
        .map(|c| offered.iter().find(|(n, p, _)| *n == c.node && *p == c.property).map(|o| o.2.clone()).unwrap_or_else(|| c.property.clone()))
        .collect();
    titles.push(crate::tl!("Lookup").to_string());
    egui::ScrollArea::both().id_salt("lookup-table").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("lookup-table-grid").spacing(egui::vec2(8.0, 4.0)).show(ui, |ui| {
            for (i, name) in titles.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).strong());
                    // The lookup's own column stays.
                    if i < st.columns.len() {
                        let hint = crate::tf!("Remove {name}", name = name);
                        let r = ui.small_button("×");
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
                        if r.on_hover_text(&hint).clicked() {
                            *act = Some(Act::RemoveColumn(i));
                        }
                    }
                });
            }
            ui.end_row();
            for (r, row) in st.rows.iter_mut().enumerate() {
                for (cell, name) in row.iter_mut().zip(&titles) {
                    let edit = ui.add(egui::TextEdit::singleline(cell).frame(crate::theme::field()).desired_width(WIDTH));
                    let title = crate::tf!("{name}, row {n}", name = name, n = r + 1);
                    ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label(title));
                }
                if ui.button(crate::tl!("Remove Row")).clicked() {
                    *act = Some(Act::RemoveRow(r));
                }
                ui.end_row();
            }
        });
        if st.rows.is_empty() {
            let text = crate::tl!("Add the properties the lookup sets, then a row for each choice.");
            ui.label(RichText::new(text).color(Tokens::get().text_dim));
        }
    });
}
