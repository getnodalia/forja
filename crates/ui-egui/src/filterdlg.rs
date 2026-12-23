// SPDX-License-Identifier: MIT OR Apache-2.0
//! FILTER: the window that builds a selection filter condition by condition, groups them with AND,
//! OR, XOR and NOT, and keeps filters under a name. Apply makes it the current filter and starts
//! `filter.apply`, which asks for the objects.
//!
//! The list is the engine's own criteria as a tree, so what the window makes is what a script
//! would write; the engine checks it.

use egui::{RichText, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::quick::{OPERATORS, pretty, value_field};
use crate::theme::Tokens;

/// The dialog's name in `ui.dialog`.
pub const DIALOG: &str = "filter";

/// How deep groups are read and made (the engine takes 32).
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    All,
    Any,
    Xor,
    Not,
}

impl Join {
    /// The button that makes the group and the group's row in the list.
    const EACH: [(Join, &'static str, &'static str); 4] = [
        (Join::All, "AND", "AND: all of these"),
        (Join::Any, "OR", "OR: any of these"),
        (Join::Xor, "XOR", "XOR: exactly one of these two"),
        (Join::Not, "NOT", "NOT: none of these"),
    ];
    fn row(self) -> &'static str {
        Self::EACH.iter().find(|e| e.0 == self).map_or("", |e| e.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Test { property: String, operator: String, value: Value },
    Group(Join, Vec<Row>),
}

/// Where a row is: its index in the list, then in each group on the way.
type Path = Vec<usize>;

impl Row {
    /// Read criteria; what it does not understand is left out.
    fn from_json(v: &Value, depth: usize) -> Option<Row> {
        if depth > MAX_DEPTH {
            return None;
        }
        let list = |v: &Value| -> Vec<Row> { v.as_array().into_iter().flatten().filter_map(|c| Row::from_json(c, depth + 1)).collect() };
        if v.is_array() {
            return Some(Row::Group(Join::All, list(v)));
        }
        if let Some(property) = v.get("property").and_then(Value::as_str) {
            return Some(Row::Test {
                property: property.into(),
                operator: v.get("operator").and_then(Value::as_str).unwrap_or("=").into(),
                value: v.get("value")?.clone(),
            });
        }
        for (key, join) in [("all", Join::All), ("any", Join::Any), ("xor", Join::Xor)] {
            if let Some(l) = v.get(key) {
                return Some(Row::Group(join, list(l)));
            }
        }
        let inner = v.get("not")?;
        // "None of these" is written as the opposite of "any of these".
        Some(Row::Group(
            Join::Not,
            match inner.get("any") {
                Some(l) => list(l),
                None => Row::from_json(inner, depth + 1).into_iter().collect(),
            },
        ))
    }

    fn to_json(&self) -> Value {
        let list = |l: &[Row]| Value::Array(l.iter().map(Row::to_json).collect());
        match self {
            Row::Test { property, operator, value } => json!({ "property": property, "operator": operator, "value": value }),
            Row::Group(Join::All, l) => json!({ "all": list(l) }),
            Row::Group(Join::Any, l) => json!({ "any": list(l) }),
            Row::Group(Join::Xor, l) => json!({ "xor": list(l) }),
            Row::Group(Join::Not, l) => match l.as_slice() {
                [one] => json!({ "not": one.to_json() }),
                l => json!({ "not": { "any": list(l) } }),
            },
        }
    }
}

/// The list as the criteria the engine takes; the rows at the top all have to be met.
fn criteria(rows: &[Row]) -> Value {
    Value::Array(rows.iter().map(Row::to_json).collect())
}

fn rows_of(criteria: &Value) -> Vec<Row> {
    match Row::from_json(criteria, 0) {
        Some(Row::Group(Join::All, l)) => l,
        Some(r) => vec![r],
        None => Vec::new(),
    }
}

/// The list a row is in and its index there.
fn place<'a>(rows: &'a mut Vec<Row>, path: &[usize]) -> Option<(&'a mut Vec<Row>, usize)> {
    let (last, groups) = path.split_last()?;
    let mut list = rows;
    for i in groups {
        list = match list.get_mut(*i)? {
            Row::Group(_, l) => l,
            Row::Test { .. } => return None,
        };
    }
    (*last < list.len()).then_some((list, *last))
}

/// Put `new` into the selected group, after the selected condition, or at the end; returns where.
fn insert(rows: &mut Vec<Row>, at: Option<&Path>, new: Row) -> Path {
    if let Some(path) = at
        && let Some((list, i)) = place(rows, path)
    {
        if let Some(Row::Group(_, inner)) = list.get_mut(i) {
            inner.push(new);
            return path.iter().copied().chain([inner.len() - 1]).collect();
        }
        list.insert(i + 1, new);
        let mut p = path.clone();
        if let Some(l) = p.last_mut() {
            *l = i + 1;
        }
        return p;
    }
    rows.push(new);
    vec![rows.len() - 1]
}

/// Put the selected condition in a group of its own, or change the selected group's operator.
fn group(rows: &mut Vec<Row>, path: &Path, join: Join) {
    let Some((list, i)) = place(rows, path) else { return };
    match list.get_mut(i) {
        Some(Row::Group(j, _)) => *j = join,
        Some(row) if path.len() < MAX_DEPTH => *row = Row::Group(join, vec![row.clone()]),
        _ => {}
    }
}

/// Replace the selected group with what it holds.
fn ungroup(rows: &mut Vec<Row>, path: &Path) {
    let Some((list, i)) = place(rows, path) else { return };
    if let Some(Row::Group(_, inner)) = list.get(i).cloned() {
        list.splice(i..=i, inner);
    }
}

/// Every row in the order shown, with where it is.
fn flat<'a>(rows: &'a [Row], at: &Path, out: &mut Vec<(Path, &'a Row)>) {
    for (i, r) in rows.iter().enumerate() {
        let path: Path = at.iter().copied().chain([i]).collect();
        out.push((path.clone(), r));
        if let Row::Group(_, inner) = r {
            flat(inner, &path, out);
        }
    }
}

fn shown(row: &Row) -> String {
    match row {
        Row::Group(j, _) => crate::i18n::t(j.row()).to_string(),
        Row::Test { property, operator, value } => {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            let text = if ["type", "color"].contains(&property.as_str()) { crate::i18n::t(&text).to_string() } else { text };
            // A long text is told by its start; the list keeps all of it.
            let short: String = text.chars().take(60).collect();
            let more = if short.len() < text.len() { "…" } else { "" };
            format!("{} {operator} {short}{more}", crate::i18n::t(&pretty(property)))
        }
    }
}

#[derive(Clone, Debug)]
struct State {
    rows: Vec<Row>,
    at: Option<Path>,
    property: String,
    operator: String,
    value: String,
    /// The named filters, and the one chosen or being saved.
    names: Vec<(String, Value)>,
    name: String,
    message: String,
    /// The object types and properties in the drawing.
    types: Vec<String>,
    properties: Vec<String>,
}

fn strings(v: &Value, list: &str, key: Option<&str>) -> Vec<String> {
    let items = v.get(list).and_then(Value::as_array).into_iter().flatten();
    items.filter_map(|x| key.map_or(Some(x), |k| x.get(k))?.as_str().map(str::to_string)).collect()
}

impl State {
    fn new(app: &mut CadApp) -> State {
        let info = app.session.execute("qselect.info", &json!({ "applyTo": "drawing" })).unwrap_or_default();
        let mut properties = strings(&info, "properties", None);
        if properties.is_empty() {
            properties = ["type", "layer", "color", "linetype"].map(String::from).to_vec();
        }
        let mut st = State {
            rows: Vec::new(),
            at: None,
            property: "type".into(),
            operator: "=".into(),
            value: String::new(),
            names: Vec::new(),
            name: String::new(),
            message: String::new(),
            types: strings(&info, "types", Some("type")),
            properties,
        };
        if let Some(c) = st.read_names(app) {
            st.rows = rows_of(&c);
        }
        st
    }

    /// Read the named filters again; returns the current filter.
    fn read_names(&mut self, app: &mut CadApp) -> Option<Value> {
        let l = app.session.execute("filter.list", &json!({})).unwrap_or_default();
        let named = l.get("filters").and_then(Value::as_array).into_iter().flatten();
        self.names = named.filter_map(|f| Some((f.get("name")?.as_str()?.to_string(), f.get("criteria")?.clone()))).collect();
        if let Some(problem) = l.get("problem").and_then(Value::as_str) {
            self.message = problem.to_string();
        }
        l.get("current").filter(|c| !c.is_null()).cloned()
    }

    fn condition(&self) -> Row {
        Row::Test { property: self.property.clone(), operator: self.operator.clone(), value: json!(self.value.trim()) }
    }

    /// Select a row; a condition comes to the fields, to change it with Replace.
    fn choose(&mut self, path: Path) {
        if let Some((list, i)) = place(&mut self.rows, &path)
            && let Some(Row::Test { property, operator, value }) = list.get(i)
        {
            (self.property, self.operator) = (property.clone(), operator.clone());
            self.value = value.as_str().map_or_else(|| value.to_string(), str::to_string);
        }
        self.at = Some(path);
    }

    fn selected_is_group(&self) -> Option<bool> {
        let mut all = Vec::new();
        flat(&self.rows, &Vec::new(), &mut all);
        all.into_iter().find(|(p, _)| Some(p) == self.at.as_ref()).map(|(_, r)| matches!(r, Row::Group(..)))
    }
}

pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::unique("filter_state");
    let mut st: State = ctx.data_mut(|d| d.get_temp(id)).unwrap_or_else(|| State::new(app));
    let mut done = false;
    crate::ndl_window::Window::new(crate::tl!("Object Selection Filters"))
        .id(egui::Id::unique("Object Selection Filters"))
        .open(open)
        .resizable(false)
        .default_width(460.0)
        .show(ctx, |ui| {
            list(ui, &mut st);
            ui.separator();
            fields(ui, app, &mut st);
            ui.separator();
            named(ui, app, &mut st);
            if !st.message.is_empty() {
                ui.label(RichText::new(&st.message).color(Tokens::get().warn));
            }
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!st.rows.is_empty(), egui::Button::new(crate::tl!("Apply"))).clicked() {
                    match app.session.execute("filter.set", &json!({ "criteria": criteria(&st.rows) })) {
                        Ok(_) => done = true,
                        Err(e) => st.message = e.to_string(),
                    }
                }
                if ui.button(crate::tl!("Cancel")).clicked() {
                    app.ui.dialog = None;
                }
            });
        });
    if done || !*open || app.ui.dialog.as_deref() != Some(DIALOG) {
        ctx.data_mut(|d| d.remove::<State>(id));
        *open = false;
    } else {
        ctx.data_mut(|d| d.insert_temp(id, st));
    }
    if done {
        app.start("filter.apply");
    }
}

/// The conditions, and what is done to the selected one.
fn list(ui: &mut egui::Ui, st: &mut State) {
    let mut chosen = None;
    egui::Frame::NONE.fill(Tokens::get().chrome_dark).corner_radius(6).inner_margin(6).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(170.0).min_scrolled_height(170.0).auto_shrink([false, false]).show(ui, |ui| {
            let mut all = Vec::new();
            flat(&st.rows, &Vec::new(), &mut all);
            if all.is_empty() {
                ui.label(RichText::new(crate::tl!("Add conditions to the list. An object has to meet all of them.")).color(Tokens::get().text_dim));
            }
            for (path, row) in all {
                ui.push_id(path.clone(), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(18.0 * (path.len().saturating_sub(1)) as f32);
                        let text = RichText::new(shown(row));
                        let text = if matches!(row, Row::Group(..)) { text.strong() } else { text };
                        if ui.selectable_label(st.at.as_ref() == Some(&path), text).clicked() {
                            chosen = Some(path);
                        }
                    });
                });
            }
        });
    });
    if let Some(p) = chosen {
        st.choose(p);
    }
    let is_group = st.selected_is_group();
    ui.horizontal(|ui| {
        for (join, label, _) in Join::EACH {
            let b = ui.add_enabled(is_group.is_some(), egui::Button::new(crate::i18n::t(label)));
            if b.clicked()
                && let Some(p) = &st.at
            {
                group(&mut st.rows, p, join);
            }
        }
        if ui.add_enabled(is_group == Some(true), egui::Button::new(crate::tl!("Ungroup"))).clicked()
            && let Some(p) = st.at.take()
        {
            ungroup(&mut st.rows, &p);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!st.rows.is_empty(), egui::Button::new(crate::tl!("Clear List"))).clicked() {
                st.rows.clear();
                st.at = None;
            }
            if ui.add_enabled(is_group.is_some(), egui::Button::new(crate::tl!("Delete"))).clicked()
                && let Some(p) = st.at.take()
                && let Some((l, i)) = place(&mut st.rows, &p)
            {
                l.remove(i);
            }
        });
    });
}

/// The condition being written.
fn fields(ui: &mut egui::Ui, app: &mut CadApp, st: &mut State) {
    egui::Grid::new("filter_grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let label = ui.label(crate::tl!("Property:"));
        let r = crate::ndl_widgets::combo("filter_property").width(220.0).selected_text(crate::i18n::t(&pretty(&st.property))).show_ui(ui, |ui| {
            for p in &st.properties {
                ui.selectable_value(&mut st.property, p.clone(), crate::i18n::t(&pretty(p)));
            }
        });
        r.response.labelled_by(label.id);
        ui.end_row();
        let label = ui.label(crate::tl!("Operator:"));
        let op = OPERATORS.iter().find(|o| o.0 == st.operator).map_or(st.operator.as_str(), |o| o.1);
        let r = crate::ndl_widgets::combo("filter_operator").width(220.0).selected_text(crate::i18n::t(op)).show_ui(ui, |ui| {
            for (o, l) in OPERATORS {
                ui.selectable_value(&mut st.operator, (*o).to_string(), crate::i18n::t(l));
            }
        });
        r.response.labelled_by(label.id);
        ui.end_row();
        let label = ui.label(crate::tl!("Value:"));
        value_field(ui, app, &st.property, &st.types, &mut st.value, label.id);
        ui.end_row();
    });
    let ready = !st.value.trim().is_empty();
    let selected = st.selected_is_group();
    let picked = !app.session.selection().is_empty();
    ui.horizontal(|ui| {
        if ui.add_enabled(ready, egui::Button::new(crate::tl!("Add to List"))).clicked() {
            // The next condition goes beside this one, not into it.
            let into = st.at.clone();
            let row = st.condition();
            let new = insert(&mut st.rows, into.as_ref(), row);
            st.at = if selected == Some(true) { into } else { Some(new) };
        }
        if ui.add_enabled(ready && selected == Some(false), egui::Button::new(crate::tl!("Replace"))).clicked() {
            let row = st.condition();
            if let Some(slot) = st.at.as_ref().and_then(|p| place(&mut st.rows, p)).and_then(|(l, i)| l.get_mut(i)) {
                *slot = row;
            }
        }
        let b = ui.add_enabled(picked, egui::Button::new(crate::tl!("Add Selected Object")));
        if b.on_disabled_hover_text(crate::tl!("Select an object first")).clicked() {
            match app.session.execute("filter.from", &json!({})) {
                Ok(v) => st.rows.extend(rows_of(v.get("criteria").unwrap_or(&Value::Null))),
                Err(e) => st.message = e.to_string(),
            }
        }
    });
}

/// The filters kept under a name.
fn named(ui: &mut egui::Ui, app: &mut CadApp, st: &mut State) {
    let mut run = None;
    egui::Grid::new("filter_named").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let label = ui.label(crate::tl!("Named filters:"));
        let known = st.names.iter().any(|(n, _)| *n == st.name);
        let shown = if known { st.name.clone() } else { crate::tl!("*Unnamed").to_string() };
        let mut load = None;
        let r = ui
            .add_enabled_ui(!st.names.is_empty(), |ui| {
                crate::ndl_widgets::combo("filter_names").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                    for (n, c) in &st.names {
                        if ui.selectable_label(*n == st.name, n).clicked() {
                            load = Some((n.clone(), rows_of(c)));
                        }
                    }
                })
            })
            .inner;
        r.response.labelled_by(label.id);
        if let Some((name, rows)) = load {
            (st.name, st.rows, st.at) = (name, rows, None);
        }
        ui.end_row();
        let label = ui.label(crate::tl!("Save as:"));
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut st.name).frame(crate::theme::field()).char_limit(255).desired_width(190.0);
            ui.add(edit).labelled_by(label.id);
            if ui.add_enabled(!st.rows.is_empty() && !st.name.trim().is_empty(), egui::Button::new(crate::tl!("Save"))).clicked() {
                run = Some(("filter.save", json!({ "name": st.name, "criteria": criteria(&st.rows) })));
            }
            if ui.add_enabled(known, egui::Button::new(crate::tl!("Delete Filter"))).clicked() {
                run = Some(("filter.delete", json!({ "name": st.name })));
            }
        });
        ui.end_row();
    });
    if let Some((command, p)) = run {
        st.message.clear();
        st.name = st.name.trim().to_string();
        if let Err(e) = app.session.execute(command, &p) {
            st.message = e.to_string();
        } else if command == "filter.delete" {
            st.name.clear();
        }
        st.read_names(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(p: &str) -> Row {
        Row::Test { property: p.into(), operator: "=".into(), value: json!("1") }
    }

    #[test]
    fn criteria_come_back_as_they_were() {
        let c = json!([
            { "property": "layer", "operator": "=", "value": "0" },
            { "any": [{ "property": "radius", "operator": ">", "value": 2.5 }, { "xor": [{ "property": "a", "operator": "=", "value": true }, { "all": [{ "property": "b", "operator": "*", "value": "x*" }] }] }] },
            { "not": { "property": "type", "operator": "=", "value": "Line" } },
            { "not": { "any": [{ "property": "x", "operator": "=", "value": 1 }, { "property": "y", "operator": "=", "value": 2 }] } },
            { "not": { "all": [{ "property": "x", "operator": "=", "value": 1 }, { "property": "y", "operator": "=", "value": 2 }] } },
        ]);
        assert_eq!(criteria(&rows_of(&c)), c);
        assert_eq!(rows_of(&json!("nonsense")), []);
        assert_eq!(rows_of(&json!({ "property": "layer" })), [], "a condition without a value");
        let deep = (0..5000).fold(json!({ "property": "a", "value": 1 }), |c, _| json!({ "not": c }));
        let _ = rows_of(&deep);
        std::mem::forget(deep);
    }

    #[test]
    fn rows_go_into_the_selected_group_or_after_the_selected_condition() {
        let mut rows = Vec::new();
        let a = insert(&mut rows, None, test("a"));
        let b = insert(&mut rows, Some(&a), test("b"));
        assert_eq!((a.clone(), b), (vec![0], vec![1]));
        assert_eq!(insert(&mut rows, Some(&a), test("c")), [1], "after a, before b");
        group(&mut rows, &a, Join::Any);
        assert_eq!(insert(&mut rows, Some(&a), test("d")), [0, 1]);
        assert_eq!(rows[0], Row::Group(Join::Any, vec![test("a"), test("d")]));
        group(&mut rows, &a, Join::Not);
        assert_eq!(rows[0], Row::Group(Join::Not, vec![test("a"), test("d")]), "a group changes its operator");
        ungroup(&mut rows, &a);
        assert_eq!(rows, [test("a"), test("d"), test("c"), test("b")]);
        // A path that is no longer there changes nothing.
        group(&mut rows, &vec![9, 9], Join::All);
        ungroup(&mut rows, &vec![1, 0]);
        assert_eq!(rows.len(), 4);
        for _ in 0..100 {
            group(&mut rows, &vec![0; 31], Join::All);
            group(&mut rows, &vec![0], Join::All);
        }
    }
}
