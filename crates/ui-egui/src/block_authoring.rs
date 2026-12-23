//! Making a dynamic block in the Block Editor: the Block Authoring palette (BAUTHORPALETTE) with
//! the parameters and actions to add, those the block has and what the picked one is set to, and
//! the Visibility States and Lookup Table dialogs ([`states`], [`lookup`]).
//!
//! A thin view: it reads [`forja_engine::blockedit::BlockElements`] and changes the block with the
//! commands anyone can type or script (`bparameter.*`, `baction.*`, `block.element.set`,
//! `block.element.delete`, `bvstate`, `blookuptable`).

use egui::{RichText, Sense, vec2};
use forja_engine::blockedit::{BlockElements, ElementParameter};
use forja_engine::doc::dynblock::author::grip_choices;
use forja_engine::doc::dynblock::{Action, ActionKind, ParameterKind, ValueSet};
use serde_json::{Value, json};

use crate::CadApp;
use crate::canvas::blockelements;
use crate::docking::Panel;
use crate::icons::{self, Icon};
use crate::palettes::{edit_field, pick_menu, prop_row, value_box};
use crate::theme::Tokens;

pub mod lookup;
pub mod states;

type Tool = (Icon, &'static str, &'static str);

/// What BPARAMETER adds, in AutoCAD's order.
pub const PARAMETERS: &[Tool] = &[
    (Icon::Point, "bparameter.point", "Point"),
    (Icon::DimLinear, "bparameter.linear", "Linear"),
    (Icon::DimAligned, "bparameter.polar", "Polar"),
    (Icon::DimOrdinate, "bparameter.xy", "XY"),
    (Icon::DimAngular, "bparameter.rotation", "Rotation"),
    (Icon::Mirror, "bparameter.flip", "Flip"),
    (Icon::LayerOff, "bparameter.visibility", "Visibility"),
    (Icon::Table, "bparameter.lookup", "Lookup"),
];

/// What BACTION adds.
pub const ACTIONS: &[Tool] = &[
    (Icon::Move, "baction.move", "Move"),
    (Icon::Scale, "baction.scale", "Scale"),
    (Icon::Stretch, "baction.stretch", "Stretch"),
    (Icon::Rotate, "baction.rotate", "Rotate"),
    (Icon::Mirror, "baction.flip", "Flip"),
    (Icon::ArrayRect, "baction.array", "Array"),
    (Icon::Table, "baction.lookup", "Lookup"),
];

/// The dialogs' state while they are open.
#[derive(Default)]
pub struct State {
    pub states: states::State,
    pub lookup: lookup::State,
}

/// The icon of the tool that adds a parameter of this kind.
pub(crate) fn parameter_icon(kind: &ParameterKind) -> Icon {
    match kind {
        ParameterKind::Linear { .. } => Icon::DimLinear,
        ParameterKind::Polar { .. } => Icon::DimAligned,
        ParameterKind::Xy { .. } => Icon::DimOrdinate,
        ParameterKind::Rotation { .. } => Icon::DimAngular,
        ParameterKind::Flip { .. } => Icon::Mirror,
        ParameterKind::Visibility { .. } => Icon::LayerOff,
        ParameterKind::Lookup { .. } => Icon::Table,
        ParameterKind::Alignment { .. } => Icon::AlignLeaders,
        ParameterKind::Point { .. } | ParameterKind::BasePoint { .. } | ParameterKind::Other { .. } => Icon::Point,
    }
}

/// The icon of the tool that adds an action of this kind.
pub(crate) fn action_icon(kind: &ActionKind) -> Icon {
    match kind {
        ActionKind::Stretch { .. } | ActionKind::PolarStretch => Icon::Stretch,
        ActionKind::Lookup { .. } => Icon::Table,
        ActionKind::Move { .. } => Icon::Move,
        ActionKind::Scale { .. } => Icon::Scale,
        ActionKind::Rotate { .. } => Icon::Rotate,
        ActionKind::Flip => Icon::Mirror,
        ActionKind::Array { .. } => Icon::ArrayRect,
        ActionKind::Other { .. } => Icon::Gear,
    }
}

/// Whether action `a` follows parameter `node`.
fn follows(a: &Action, node: i32) -> bool {
    a.connections.iter().any(|(n, _)| *n == node) || matches!(&a.kind, ActionKind::Lookup { columns, .. } if columns.iter().any(|c| c.node == node))
}

/// Whether parameter `node` does nothing until it gets an action, which AutoCAD marks with a
/// warning. A visibility parameter works alone.
pub(crate) fn needs_action(all: &BlockElements, node: i32) -> bool {
    use ParameterKind as K;
    let alone = |k: &K| matches!(k, K::Visibility { .. } | K::Alignment { .. } | K::BasePoint { .. } | K::Other { .. });
    all.parameters.iter().any(|e| e.parameter.node == node && !alone(&e.parameter.kind)) && !all.actions.iter().any(|a| follows(a, node))
}

/// BAUTHORPALETTE and its Window menu item open the palette, BAUTHORPALETTECLOSE closes it;
/// BVSTATE and BLOOKUPTABLE typed or from a menu open their dialogs. JSON calls run the commands.
pub fn route(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    match id {
        "bauthorpalette" => return Some(crate::docking::command(app, false, &json!({ "operation": "open", "panel": Panel::BlockAuthoring.id() }))),
        "bauthorpaletteclose" => {
            // Closing a palette that is closed already is no error.
            if !app.ui.docking.layout.contains(&Panel::BlockAuthoring) {
                return Some(Ok(json!({ "docking": app.ui.docking })));
            }
            return Some(crate::docking::command(app, false, &json!({ "operation": "close", "panel": Panel::BlockAuthoring.id() })));
        }
        _ => {}
    }
    if !params.is_null() {
        return None;
    }
    let editing = blockelements::elements(app)?;
    match id {
        // -BVSTATE asks on the command line.
        "bvstate" => Some(states::open(app, &editing)),
        "blookuptable" => Some(lookup::open(app, &editing, None)),
        _ => None,
    }
}

/// What a click in the palette asks for.
enum Act {
    Start(&'static str),
    Pick(i32),
    Run(&'static str, Value),
    Lookup(i32),
    Unread(String),
}

/// The palette.
pub fn section(app: &mut CadApp, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let Some(all) = blockelements::elements(app) else {
        closed(app, ui);
        return;
    };
    let mut act = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    title(ui, crate::tl!("Parameters"));
    tools(ui, PARAMETERS, "Parameter", &mut act);
    title(ui, crate::tl!("Actions"));
    // An action needs a parameter to follow.
    ui.add_enabled_ui(!all.parameters.is_empty(), |ui| tools(ui, ACTIONS, "Action", &mut act));
    title(ui, crate::tl!("In This Block"));
    let selected = app.canvas.block.selected;
    contents(ui, &all, selected, &mut act);
    if let Some(e) = all.parameters.iter().find(|e| Some(e.parameter.node) == selected) {
        title(ui, crate::tl!("Properties"));
        parameter_rows(ui, e, &mut act);
        delete(ui, e.parameter.node, &mut act);
    } else if let Some(a) = all.actions.iter().find(|a| Some(a.node) == selected) {
        title(ui, crate::tl!("Properties"));
        let picked = app.session.selection();
        action_rows(ui, &all, a, &picked, &mut act);
        delete(ui, a.node, &mut act);
    }
    ui.add_space(8.0);
    match act {
        Some(Act::Start(id)) => crate::menus::activate(app, id),
        Some(Act::Pick(n)) => app.canvas.block.selected = (selected != Some(n)).then_some(n),
        Some(Act::Run(id, params)) => {
            if let Err(e) = app.run(id, params) {
                app.session.echo(e);
            }
        }
        Some(Act::Lookup(n)) => {
            let _ = lookup::open(app, &all, Some(n));
        }
        Some(Act::Unread(text)) => app.session.echo(crate::tf!("Not a number or distance: {text}", text = text.trim())),
        None => {}
    }
}

/// The palette with the Block Editor closed.
fn closed(app: &mut CadApp, ui: &mut egui::Ui) {
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
        let text = crate::tl!("Open a block in the Block Editor to add parameters and actions to it.");
        ui.label(RichText::new(text).color(Tokens::get().text_dim));
        ui.add_space(6.0);
        if ui.button(crate::tl!("Block Editor")).clicked() {
            crate::menus::activate(app, "bedit");
        }
    });
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(text).strong());
    });
    ui.add_space(2.0);
}

/// A row of the palette: an icon and a name that light up under the cursor. `name` is what
/// assistive technology reads.
fn row(ui: &mut egui::Ui, icon: Icon, text: &str, name: &str, width: f32, selected: Option<bool>, warn: bool) -> egui::Response {
    let t = Tokens::get();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let on = selected == Some(true);
    if on || (resp.hovered() && ui.is_enabled()) {
        ui.painter().rect_filled(rect, crate::theme::ROW_RADIUS, if on { t.tab_active } else { t.control_hover.gamma_multiply(0.6) });
    }
    let square = egui::Rect::from_center_size(egui::pos2(rect.left() + 15.0, rect.center().y), vec2(20.0, 20.0));
    icons::paint_tool(ui.painter(), square, icon, !ui.is_enabled());
    let color = if ui.is_enabled() { t.text } else { t.text_faint };
    let room = rect.right() - square.right() - 8.0 - if warn { 20.0 } else { 0.0 };
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), crate::theme::body(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(10.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(square.right() + 6.0, rect.center().y - galley.size().y / 2.0), galley, color);
    if warn {
        blockelements::warning(ui.painter(), egui::pos2(rect.right() - 12.0, rect.center().y), t.warn);
    }
    icons::describe_control(ui, &resp, name, selected, false);
    resp
}

/// The tools of one section, two in a row. `group` tells "Move" the action from other Moves.
fn tools(ui: &mut egui::Ui, all: &'static [Tool], group: &str, act: &mut Option<Act>) {
    let group = crate::i18n::t(group);
    for pair in all.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(4.0);
            let width = ((ui.available_width() - 12.0) / 2.0).max(60.0);
            for (icon, id, label) in pair {
                let label = crate::i18n::t(label);
                if row(ui, *icon, label, &format!("{group}: {label}"), width, None, false).clicked() {
                    *act = Some(Act::Start(id));
                }
            }
        });
    }
}

/// The names a parameter's properties have on a reference, or its own.
fn parameter_title(e: &ElementParameter) -> String {
    match &e.parameter.kind {
        ParameterKind::Xy { x_label, y_label, .. } => format!("{x_label}, {y_label}"),
        k => k.label().filter(|l| !l.is_empty()).unwrap_or(&e.parameter.element).to_string(),
    }
}

/// The block's parameters, each with the actions that follow it under it.
fn contents(ui: &mut egui::Ui, all: &BlockElements, selected: Option<i32>, act: &mut Option<Act>) {
    if all.parameters.is_empty() && all.actions.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            let text = crate::tl!("This block has no parameters yet. Add one, then the action that follows it.");
            ui.label(RichText::new(text).color(Tokens::get().text_dim));
        });
        return;
    }
    let mut line = |ui: &mut egui::Ui, indent: f32, icon: Icon, text: &str, node: i32, warn: bool| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(4.0 + indent);
            let width = ui.available_width() - 8.0;
            let r = row(ui, icon, text, text, width, Some(selected == Some(node)), warn);
            let r = if warn { r.on_hover_text(crate::tl!("No action follows this parameter yet.")) } else { r };
            if r.clicked() {
                *act = Some(Act::Pick(node));
            }
        });
    };
    let mut shown = Vec::new();
    for e in &all.parameters {
        let node = e.parameter.node;
        line(ui, 0.0, parameter_icon(&e.parameter.kind), &parameter_title(e), node, needs_action(all, node));
        // One that follows several parameters is listed once, under the first.
        for a in all.actions.iter().filter(|a| follows(a, node)) {
            if !shown.contains(&a.node) {
                shown.push(a.node);
                line(ui, 20.0, action_icon(&a.kind), &a.name, a.node, false);
            }
        }
    }
    for a in all.actions.iter().filter(|a| !shown.contains(&a.node)) {
        line(ui, 0.0, action_icon(&a.kind), &a.name, a.node, false);
    }
}

/// Changes `key` of parameter or action `node`.
fn set(node: i32, key: &str, value: Value) -> Option<Act> {
    let mut p = serde_json::Map::new();
    p.insert("node".into(), node.into());
    p.insert(key.into(), value);
    Some(Act::Run("block.element.set", Value::Object(p)))
}

/// A text row.
fn text(ui: &mut egui::Ui, node: i32, key: &str, label: &str, value: &str, act: &mut Option<Act>) {
    prop_row(ui, label, |ui| {
        if let Some(v) = edit_field(ui, egui::Id::unique(("block-element", node, key)), value.to_string()) {
            *act = set(node, key, json!(v));
        }
    });
}

/// A yes or no row.
fn yes_no(ui: &mut egui::Ui, node: i32, key: &str, label: &str, value: bool, act: &mut Option<Act>) {
    let shown = |b: bool| if b { crate::tl!("Yes") } else { crate::tl!("No") }.to_string();
    prop_row(ui, label, |ui| {
        if let Some(v) = pick_menu(ui, &shown(value), [shown(true), shown(false)]) {
            *act = set(node, key, json!(v == shown(true)));
        }
    });
}

/// A number, or `None` for text that isn't one.
fn read(text: &str) -> Option<f64> {
    forja_engine::units::parse_distance(text.trim())
}

/// The shortest text of `v` that reads back as it, without a rounding tail.
fn short(v: f64) -> String {
    let v = (v * 1e8).round() / 1e8;
    // No "-0".
    (v + 0.0).to_string()
}

/// A number row.
fn number(ui: &mut egui::Ui, node: i32, key: &str, label: &str, value: f64, act: &mut Option<Act>) {
    prop_row(ui, label, |ui| {
        if let Some(v) = edit_field(ui, egui::Id::unique(("block-element", node, key)), short(value)) {
            *act = read(&v).map_or(Some(Act::Unread(v)), |n| set(node, key, json!(n)));
        }
    });
}

/// How a distance or angle is limited, as `block.element.set` takes it.
fn values_json(v: &ValueSet) -> Value {
    if v.is_list() {
        return json!({ "list": v.list });
    }
    let has = |on: bool, n: f64| on.then_some(n);
    json!({ "min": has(v.has_minimum(), v.minimum), "max": has(v.has_maximum(), v.maximum), "increment": has(v.has_increment(), v.increment) })
}

/// The rows of a value set: any value, in steps, or from a list, and their limits.
fn values(ui: &mut egui::Ui, node: i32, key: &str, label: &str, v: &ValueSet, act: &mut Option<Act>) {
    let (none, steps, list) = (crate::tl!("None"), crate::tl!("Increment"), crate::tl!("List"));
    let now = if v.is_list() {
        list
    } else if v.has_increment() {
        steps
    } else {
        none
    };
    prop_row(ui, label, |ui| {
        let Some(kind) = pick_menu(ui, now, [none, steps, list].map(str::to_string)) else { return };
        let mut to = json!({ "min": v.has_minimum().then_some(v.minimum), "max": v.has_maximum().then_some(v.maximum) });
        if kind == steps {
            to["increment"] = json!(if v.increment > 0.0 { v.increment } else { 1.0 });
        } else if kind == list {
            to = json!({ "list": v.list });
        }
        *act = set(node, key, to);
    });
    let id = |what: &str| egui::Id::unique(("block-element", node, key, what));
    if v.is_list() {
        prop_row(ui, "Values", |ui| {
            let all: Vec<String> = v.list.iter().map(|n| short(*n)).collect();
            if let Some(typed) = edit_field(ui, id("list"), all.join("; ")) {
                let read: Option<Vec<f64>> = typed.split(';').filter(|p| !p.trim().is_empty()).map(read).collect();
                *act = read.map_or(Some(Act::Unread(typed)), |l| set(node, key, json!({ "list": l })));
            }
        });
        return;
    }
    let mut limit = |name: &str, label: &str, on: bool, value: f64| {
        prop_row(ui, label, |ui| {
            let Some(typed) = edit_field(ui, id(name), if on { short(value) } else { String::new() }) else { return };
            let mut to = values_json(v);
            // Emptying the field takes the limit away.
            to[name] = Value::Null;
            if !typed.trim().is_empty() {
                let Some(n) = read(&typed) else {
                    *act = Some(Act::Unread(typed));
                    return;
                };
                to[name] = json!(n);
            }
            *act = set(node, key, to);
        });
    };
    if v.has_increment() {
        limit("increment", "Increment", true, v.increment);
    }
    limit("min", "Minimum", v.has_minimum(), v.minimum);
    limit("max", "Maximum", v.has_maximum(), v.maximum);
}

/// What the picked parameter is set to.
fn parameter_rows(ui: &mut egui::Ui, e: &ElementParameter, act: &mut Option<Act>) {
    use ParameterKind as K;
    let p = &e.parameter;
    let n = p.node;
    text(ui, n, "name", "Name", &p.element, act);
    match &p.kind {
        K::Linear { label, description, values: v, .. } => {
            text(ui, n, "label", "Label", label, act);
            text(ui, n, "description", "Description", description, act);
            values(ui, n, "values", "Distances", v, act);
        }
        K::Polar { label, description, values: v, angle_label, angles, .. } => {
            text(ui, n, "label", "Label", label, act);
            text(ui, n, "angleLabel", "Angle Label", angle_label, act);
            text(ui, n, "description", "Description", description, act);
            values(ui, n, "values", "Distances", v, act);
            values(ui, n, "angles", "Angles", angles, act);
        }
        K::Xy { x_label, y_label, x_values, y_values, .. } => {
            text(ui, n, "xLabel", "Horizontal Label", x_label, act);
            text(ui, n, "yLabel", "Vertical Label", y_label, act);
            values(ui, n, "xValues", "Horizontal Distances", x_values, act);
            values(ui, n, "yValues", "Vertical Distances", y_values, act);
        }
        K::Rotation { label, description, values: v, .. } => {
            text(ui, n, "label", "Label", label, act);
            text(ui, n, "description", "Description", description, act);
            values(ui, n, "values", "Angles", v, act);
        }
        K::Flip { label, description, states, .. } => {
            text(ui, n, "label", "Label", label, act);
            text(ui, n, "description", "Description", description, act);
            for (i, name) in ["Not Flipped State", "Flipped State"].into_iter().enumerate() {
                prop_row(ui, name, |ui| {
                    if let Some(v) = edit_field(ui, egui::Id::unique(("block-element", n, "states", i)), states[i & 1].clone()) {
                        let mut to = states.clone();
                        to[i & 1] = v;
                        *act = set(n, "states", json!(to));
                    }
                });
            }
        }
        K::Point { label, description, .. } | K::Visibility { label, description, .. } | K::Lookup { label, description, .. } => {
            text(ui, n, "label", "Label", label, act);
            text(ui, n, "description", "Description", description, act);
        }
        _ => {}
    }
    let counts = grip_choices(&p.kind);
    if counts.len() > 1 {
        let now = p.grips.iter().filter(|g| **g != 0).count();
        prop_row(ui, "Number of Grips", |ui| {
            if let Some(v) = pick_menu(ui, &now.to_string(), counts.iter().map(ToString::to_string)) {
                *act = v.parse::<usize>().ok().and_then(|v| set(n, "grips", json!(v)));
            }
        });
    }
    if !matches!(p.kind, K::Visibility { .. } | K::Lookup { .. }) {
        yes_no(ui, n, "chain", "Chain Actions", p.chain, act);
    }
    yes_no(ui, n, "showProperties", "Show Properties", p.show_properties, act);
    let button = |ui: &mut egui::Ui, label: &str| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.button(label).clicked()
        })
        .inner
    };
    match &p.kind {
        K::Visibility { .. } if button(ui, crate::tl!("Visibility States...")) => *act = Some(Act::Start("bvstate")),
        K::Lookup { .. } if button(ui, crate::tl!("Lookup Table...")) => *act = Some(Act::Lookup(n)),
        _ => {}
    }
}

/// What the picked action is set to. `picked`: the objects selected in the drawing.
fn action_rows(ui: &mut egui::Ui, all: &BlockElements, a: &Action, picked: &[forja_engine::doc::Handle], act: &mut Option<Act>) {
    let n = a.node;
    text(ui, n, "name", "Name", &a.name, act);
    let owners: Vec<String> = all.parameters.iter().filter(|e| follows(a, e.parameter.node)).map(parameter_title).collect();
    prop_row(ui, "Parameter", |ui| {
        value_box(ui, &owners.join(", "), false, false);
    });
    match &a.kind {
        ActionKind::Move { multiplier, angle_offset } | ActionKind::Stretch { multiplier, angle_offset, .. } => {
            number(ui, n, "multiplier", "Distance Multiplier", *multiplier, act);
            number(ui, n, "angleOffset", "Angle Offset", *angle_offset, act);
        }
        ActionKind::Array { row_offset, column_offset } => {
            number(ui, n, "columnOffset", "Column Offset", *column_offset, act);
            number(ui, n, "rowOffset", "Row Offset", *row_offset, act);
        }
        ActionKind::Lookup { .. } => return,
        _ => {}
    }
    prop_row(ui, "Objects", |ui| {
        value_box(ui, &a.selection.len().to_string(), false, false);
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let change = ui.add_enabled(!picked.is_empty(), egui::Button::new(crate::tl!("Use Selected Objects")));
        if change.on_hover_text(crate::tl!("The action works on the objects selected in the drawing.")).clicked() {
            *act = set(n, "handles", json!(picked.iter().map(|h| h.hex()).collect::<Vec<_>>()));
        }
    });
}

fn delete(ui: &mut egui::Ui, node: i32, act: &mut Option<Act>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        if ui.button(crate::tl!("Delete")).clicked() {
            *act = Some(Act::Run("block.element.delete", json!({ "nodes": [node] })));
        }
    });
}
