//! Application panel identities and persistence around the shared docking renderer.
//! Document contents remain owned by their existing view implementations.

use nodalia_ui::docking::{
    Action, Column, DockArea, DockCommand, DockContent, DockHeights, DockOperation, DockStyle, FloatSpace, Group, Layout, Location, Node,
    PanelLimits, Permissions, Placement, Side, Sides, Target, UiDock, Zone,
};
use nodalia_ui::layout::{SplitAxis, SplitSize};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Panel {
    Canvas,
    ToolSets,
    QuickCalc,
    Layers,
    Properties,
    #[serde(rename = "externalReferences")]
    ExternalRefs,
    Blocks,
    BlockAuthoring,
}

impl Panel {
    pub const ALL: &[Self] = &[Self::Canvas, Self::ToolSets, Self::Layers, Self::Blocks, Self::Properties, Self::ExternalRefs];
    pub fn id(self) -> &'static str {
        match self {
            Self::Canvas => "canvas",
            Self::ToolSets => "toolSets",
            Self::QuickCalc => "quickCalc",
            Self::Layers => "layers",
            Self::Properties => "properties",
            Self::ExternalRefs => "externalReferences",
            Self::Blocks => "blocks",
            Self::BlockAuthoring => "blockAuthoring",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Canvas => "Drawing",
            Self::ToolSets => "Tool Sets",
            Self::QuickCalc => "QuickCalc",
            Self::Layers => "Layers",
            Self::Properties => "Properties",
            Self::ExternalRefs => "External References",
            Self::Blocks => "Blocks",
            Self::BlockAuthoring => "Block Authoring",
        }
    }
    /// The icon a palette shows in a column collapsed to icons.
    pub fn icon(self) -> Option<crate::icons::Icon> {
        use crate::icons::Icon;
        match self {
            Self::Canvas => None,
            Self::ToolSets => Some(Icon::Switcher),
            Self::QuickCalc => Some(Icon::Table),
            Self::Layers => Some(Icon::Layers),
            Self::Properties => Some(Icon::Properties),
            Self::ExternalRefs => Some(Icon::Attach),
            Self::Blocks => Some(Icon::Blocks),
            Self::BlockAuthoring => Some(Icon::BlockEdit),
        }
    }
    /// Palettes outside the default arrangement, opened on request (QUICKCALC).
    pub const ON_DEMAND: &[Self] = &[Self::QuickCalc, Self::BlockAuthoring];
}

/// The drawing view never moves, floats, closes or takes tabs; palettes dock beside it.
pub fn permissions(panel: &Panel) -> Permissions {
    if *panel == Panel::Canvas { Permissions { accepts_splits: true, ..Permissions::PROTECTED } } else { Permissions::default() }
}

fn tabs(panel: Panel) -> Node<Panel> {
    Node::Tabs { panels: vec![panel], active: 0 }
}

fn split(axis: SplitAxis, size: SplitSize, first: Node<Panel>, second: Node<Panel>) -> Node<Panel> {
    Node::Split { axis, size, first: Box::new(first), second: Box::new(second) }
}

/// The saved panel arrangement: nodalia-ui's workspace over Forja's panels.
pub type Workspace = nodalia_ui::docking::Workspace<Panel>;

/// The panel layout's shape version, saved beside it. Layouts saved without it, or with an
/// older one, are from before Layers and Blocks moved to the left and give way to the default.
pub const LAYOUT_VERSION: u32 = 3;

/// Width of the left dock's Tool Sets column.
pub const TOOL_SETS_WIDTH: f32 = 220.0;
/// Width of the palettes' columns: Layers and Blocks on the left, Properties on the right.
pub const PALETTES_WIDTH: f32 = 264.0;
/// Layers' body height above Blocks in a dock column.
const LAYERS_HEIGHT: f32 = 280.0;

fn column(width: f32, groups: &[Panel]) -> Column<Panel> {
    Column::new(groups.iter().map(|panel| Group::new(vec![*panel], 0)).collect(), width)
}

/// Tool Sets, then Layers above Blocks, in the left dock; the drawing; Properties in the right dock.
pub fn default_workspace() -> Workspace {
    let left = vec![column(TOOL_SETS_WIDTH, &[Panel::ToolSets]), column(PALETTES_WIDTH, &[Panel::Layers, Panel::Blocks])];
    Workspace::new(Layout {
        root: Some(split(
            SplitAxis::Horizontal,
            SplitSize::FixedFirst(TOOL_SETS_WIDTH + PALETTES_WIDTH),
            Node::Dock { side: Side::Start, columns: left },
            split(
                SplitAxis::Horizontal,
                SplitSize::FixedSecond(PALETTES_WIDTH),
                tabs(Panel::Canvas),
                Node::Dock { side: Side::End, columns: vec![column(PALETTES_WIDTH, &[Panel::Properties])] },
            ),
        )),
        floating: Vec::new(),
    })
}

/// The dock a panel belongs in: the tools, the layers and the blocks on the left, what describes
/// the selection and the rest on the right.
fn home_side(panel: Panel) -> (Side, f32) {
    match panel {
        Panel::ToolSets => (Side::Start, TOOL_SETS_WIDTH),
        Panel::Layers | Panel::Blocks => (Side::Start, PALETTES_WIDTH),
        _ => (Side::End, PALETTES_WIDTH),
    }
}

/// The panels of every dock group on `side`: columns from the window edge inwards, groups from
/// top to bottom.
fn dock_groups(layout: &Layout<Panel>, side: Side) -> Vec<Vec<Vec<Panel>>> {
    let mut nodes: Vec<&Node<Panel>> = layout.root.iter().collect();
    let mut seen = 0usize;
    while let Some(node) = nodes.pop() {
        seen = seen.saturating_add(1);
        if seen > 4 * nodalia_ui::docking::MAX_PANELS {
            break;
        }
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { side: s, columns } if *s == side => {
                return columns.iter().map(|column| column.groups.iter().map(|group| group.panels.clone()).collect()).collect();
            }
            _ => {}
        }
    }
    Vec::new()
}

fn docked(layout: &Layout<Panel>, panel: Panel) -> bool {
    [Side::Start, Side::End].into_iter().any(|side| dock_groups(layout, side).iter().flatten().flatten().any(|p| *p == panel))
}

/// The docked neighbour a panel with no recorded place opens beside, as a new group above
/// (`false`) or below (`true`) it: Layers above Blocks, External References, QuickCalc and Block
/// Authoring below Properties. Tool Sets has none: it opens in a column of its own.
fn home_anchor(layout: &Layout<Panel>, panel: Panel) -> Option<(Panel, bool)> {
    let neighbours: &[(Panel, bool)] = match panel {
        Panel::Canvas | Panel::ToolSets => &[],
        Panel::Layers => &[(Panel::Blocks, false)],
        Panel::Blocks => &[(Panel::Layers, true)],
        Panel::Properties => &[(Panel::ExternalRefs, false), (Panel::QuickCalc, false), (Panel::BlockAuthoring, false)],
        Panel::ExternalRefs => &[(Panel::Properties, true)],
        Panel::QuickCalc => &[(Panel::ExternalRefs, true), (Panel::Properties, true)],
        Panel::BlockAuthoring => &[(Panel::QuickCalc, true), (Panel::ExternalRefs, true), (Panel::Properties, true)],
    };
    if let Some(found) = neighbours.iter().copied().find(|(neighbour, _)| docked(layout, *neighbour)) {
        return Some(found);
    }
    let (side, _) = home_side(panel);
    let columns = dock_groups(layout, side);
    let column = columns.first()?;
    if panel == Panel::ToolSets {
        column.first().and_then(|group| group.first()).map(|anchor| (*anchor, false))
    } else {
        column.last().and_then(|group| group.first()).map(|anchor| (*anchor, true))
    }
}

/// The actions that open a panel with no recorded place in its dock: a new group beside its
/// docked neighbour, else a new dock on its side at its default width.
fn home(layout: &Layout<Panel>, panel: Panel) -> Vec<Action<Panel>> {
    if let Some((anchor, below)) = home_anchor(layout, panel) {
        return vec![Action::OpenAt { panel, anchor, placement: Placement::Group { below, height: None } }];
    }
    let (side, width) = home_side(panel);
    vec![Action::Open { panel, anchor: None }, Action::MovePanel { panel, to: Target::NewDock { side } }, Action::ResizeColumn { panel, width }]
}

/// nodalia-ui's checks plus the drawing view's: a saved or hand-edited file cannot hide, float,
/// group, collapse or dock it, or restore a palette over it.
pub fn validate(workspace: &Workspace) -> Result<(), String> {
    workspace.validate().map_err(|error| error.to_string())?;
    if !workspace.layout.contains(&Panel::Canvas) {
        return Err("The panel layout must contain its document view".into());
    }
    if workspace.layout.floating.iter().any(|window| window.contains(&Panel::Canvas)) {
        return Err("The document view cannot float".into());
    }
    let mut nodes: Vec<_> = workspace.layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => {
                nodes.push(first);
                nodes.push(second);
            }
            Node::Tabs { panels, .. } if panels.contains(&Panel::Canvas) && panels.len() != 1 => {
                return Err("The document view cannot share a tab group".into());
            }
            Node::Stack { entries } if entries.iter().any(|entry| entry.panel == Panel::Canvas) => {
                return Err("The document view cannot be collapsed".into());
            }
            Node::Dock { columns, .. } if columns.iter().flat_map(|column| &column.groups).any(|group| group.panels.contains(&Panel::Canvas)) => {
                return Err("The document view cannot be in a dock".into());
            }
            _ => {}
        }
    }
    let over_canvas = |location: &Location<Panel>| {
        location.anchor == Some(Panel::Canvas) && matches!(location.placement, Placement::Tab { .. } | Placement::Split(Zone::Center))
    };
    if workspace.hidden.iter().any(|(_, location)| over_canvas(location)) {
        return Err("A hidden panel cannot restore over the document view".into());
    }
    Ok(())
}

/// Show a panel and select it at its recorded place, keeping the drawing view's rules. A panel
/// with no recorded place opens in its dock ([`home`]); one whose recorded place is gone joins
/// its docked neighbour's group.
pub fn reveal_panel(workspace: &mut Workspace, panel: Panel) -> Result<(), String> {
    let mut next = workspace.clone();
    if next.layout.contains(&panel) || next.hidden.iter().any(|(id, _)| *id == panel) {
        let fallback = home_anchor(&next.layout, panel).map(|(anchor, _)| anchor);
        next.set_visible(panel, true, fallback, permissions).map_err(|error| error.to_string())?;
    } else {
        next.apply_all(home(&next.layout, panel).into_iter().chain([Action::Activate { panel }]), permissions).map_err(|error| error.to_string())?;
    }
    validate(&next)?;
    *workspace = next;
    Ok(())
}

/// Show or hide a panel for the Tool Sets and palette switches. Showing a panel whose recorded
/// anchor is shown restores it there without changing which tab is selected or which accordion
/// entries are open. Otherwise it goes through [`reveal_panel`], which regroups it with hidden
/// panels it was beside, and selects it.
fn set_visible(workspace: &mut Workspace, panel: Panel, visible: bool) -> Result<(), String> {
    if workspace.layout.contains(&panel) == visible {
        return Ok(());
    }
    if !visible {
        return workspace.set_visible(panel, false, None, permissions).map_err(|error| error.to_string());
    }
    let mut next = workspace.clone();
    let location = next.hidden.iter().find(|(id, _)| *id == panel).map(|(_, location)| location.clone());
    // A direct restore against a hidden anchor would open a window of its own.
    let direct = location.filter(|location| location.anchor.is_none_or(|anchor| next.layout.contains(&anchor)));
    if direct.is_some_and(|location| next.layout.restore(panel, &location).is_ok()) {
        next.hidden.retain(|(id, _)| *id != panel);
        validate(&next)?;
        *workspace = next;
        return Ok(());
    }
    reveal_panel(workspace, panel)
}

/// `ui.dock` params: `{action}` or `{operation, …}` in nodalia-ui's shared grammar.
fn apply_command(workspace: &mut Workspace, params: &Value) -> Result<(), String> {
    validate(workspace)?;
    let operation = if let Some(action) = params.get("action") {
        UiDock::Action { action: serde_json::from_value(action.clone()).map_err(|error| error.to_string())? }
    } else {
        UiDock::Operation(serde_json::from_value(params.clone()).map_err(|error| error.to_string())?)
    };
    let mut next = workspace.clone();
    match operation {
        UiDock::Operation(DockOperation::Open { panel } | DockOperation::Activate { panel }) if !next.layout.contains(&panel) => {
            reveal_panel(&mut next, panel)?;
        }
        operation => {
            // Every ui.dock operation carries its own rect, so the float space is never consulted.
            let space = FloatSpace::new(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
            DockCommand::UiDock(operation).apply(&mut next, false, &space, permissions).map_err(|error| error.to_string())?;
        }
    }
    validate(&next)?;
    *workspace = next;
    Ok(())
}

/// The palettes the palettes switch shows and hides together.
const PALETTES: [Panel; 3] = [Panel::Layers, Panel::Blocks, Panel::Properties];

fn sync(workspace: &mut Workspace, app: &crate::CadApp) -> Result<(), String> {
    set_visible(workspace, Panel::ToolSets, app.ui.show_toolsets)?;
    if !app.ui.show_palettes {
        set_visible(workspace, Panel::Layers, false)?;
        set_visible(workspace, Panel::Blocks, false)?;
        set_visible(workspace, Panel::Properties, false)?;
    } else if !PALETTES.iter().any(|panel| workspace.layout.contains(panel)) {
        // Reopen the palettes that closed last before the ones recorded beside them.
        set_visible(workspace, Panel::Properties, true)?;
        set_visible(workspace, Panel::Blocks, true)?;
        set_visible(workspace, Panel::Layers, true)?;
    }
    Ok(())
}

/// Shows or hides the Tool Sets palette. The ribbon and the palette are two ways to reach the same
/// tools, so [`crate::CadApp::keep_one_tool_surface`] uses this to leave only the chosen one.
pub fn set_tool_sets(app: &mut crate::CadApp, on: bool) {
    let mut workspace = app.ui.docking.clone();
    if sync(&mut workspace, app).and_then(|()| set_visible(&mut workspace, Panel::ToolSets, on)).is_ok() {
        publish_visibility(app, &workspace);
        app.ui.docking = workspace;
    }
}

fn publish_visibility(app: &mut crate::CadApp, workspace: &Workspace) {
    app.ui.show_toolsets = workspace.layout.contains(&Panel::ToolSets);
    app.ui.show_palettes = PALETTES.iter().any(|panel| workspace.layout.contains(panel));
}

pub fn command(app: &mut crate::CadApp, reset: bool, params: &Value) -> Result<Value, String> {
    let mut workspace = app.ui.docking.clone();
    if reset {
        workspace = default_workspace();
    } else {
        sync(&mut workspace, app)?;
        apply_command(&mut workspace, params)?;
        // An opened panel's floating window comes to the front, in its own OS window too.
        if matches!(params.get("operation").and_then(Value::as_str), Some("open" | "activate")) {
            app.raise_panel = params.get("panel").and_then(|panel| serde_json::from_value(panel.clone()).ok());
        }
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    Ok(json!({"docking": app.ui.docking}))
}

/// Validate and repair the stored workspace, sync it with the app, and render the dock panels; a failed restore falls back to the default layout with a status message.
pub fn show(app: &mut crate::CadApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get();
    let mut workspace = app.ui.docking.clone();
    if let Err(error) = validate(&workspace).and_then(|()| sync(&mut workspace, app)) {
        app.set_status(format!("Panel layout could not be restored: {error}"));
        workspace = default_workspace();
        let _ = sync(&mut workspace, app);
    }
    // Bodies can dispatch commands (including the drawing's typed command line).
    // Keep the canonical workspace accessible while rendering an immutable snapshot.
    app.ui.docking = workspace.clone();
    let mut style = DockStyle::from_ui(ui);
    style.min_pane = 96.0;
    // Nodalia islands: each group is a panel-coloured surface on the window frame, 8 pt apart and
    // with rounded corners, painted under the dock ([`islands`]); no outlines. The dock's own
    // fills stay clear, so the bar above each column is no rectangle of its own and tabs are
    // text with an accent underline ([`underline_active_tabs`]), as in every Nodalia app.
    style.background = egui::Color32::TRANSPARENT;
    style.tab_background = egui::Color32::TRANSPARENT;
    style.active_background = egui::Color32::TRANSPARENT;
    style.tab_height = nodalia_theme::engineering::layout::PANEL_HEADER;
    style.column_bar_height = COLUMN_BAR;
    style.text = t.text;
    style.inactive_text = t.text_dim;
    style.border = egui::Stroke::NONE;
    style.gap = nodalia_theme::component::WINDOW_GAP;
    style.accent = t.accent;
    style.font = nodalia_theme::engineering::panel_title();
    // AutoCAD's palettes dock only in the left and right dock columns: a window edge without a
    // dock makes one, and neither the drawing nor the top and bottom edges take a drop.
    // Floating title bars only move windows.
    style.side_edge_zones = false;
    style.new_dock_zones = true;
    style.drop_edges = Sides::NONE;
    style.title_bar_docks = false;
    let mut area = DockArea::new(egui::Id::unique("forja-docking")).input_blocked(native_input_blocked(app, ui.ctx()));
    if let Some(panel) = app.raise_panel.take() {
        area = area.raise_panel(panel);
    }
    let mut bodies = Vec::new();
    let floor = ui.available_rect_before_wrap().max.y;
    let docked = Some((ui.layer_id(), floor));
    let under = ui.painter().add(egui::Shape::Noop);
    let mut output = area.show_content(ui, &workspace.layout, &style, &mut Panels { app, bodies: &mut bodies, docked });
    ui.painter().set(under, islands(ui, &bodies, floor, style.tab_height, style.column_bar_height, t.panel));
    rest_fold_arrows(ui, &workspace.layout, &bodies, floor, t.panel);
    underline_active_tabs(ui, &workspace.layout, &bodies, t.accent);
    headers(app, ui, &bodies, floor, style.tab_height);
    // Keys typed in a floating panel's own OS window run the main window's shortcuts and
    // command line; files dropped on one open like files dropped on the main window.
    app.forward_native_input(ui.ctx(), std::mem::take(&mut output.forwarded_events), output.forwarded_modifiers);
    #[cfg(not(target_arch = "wasm32"))]
    for files in std::mem::take(&mut output.window_files) {
        for file in files.dropped {
            let path = file.path();
            if !path.as_os_str().is_empty() {
                app.open_path(path);
            }
        }
    }
    // Existing panel close buttons and commands still own their visibility switches.
    let rendered = workspace;
    let mut workspace = app.ui.docking.clone();
    let _ = sync(&mut workspace, app);
    let stale = workspace != rendered;
    if stale {
        nodalia_ui::docking::cancel_drag::<Panel>(ui.ctx(), egui::Id::unique("forja-docking"));
    }
    publish_visibility(app, &workspace);
    app.ui.docking = workspace;
    if stale {
        return;
    }
    for action in output.actions {
        if let Err(error) =
            serde_json::to_value(action).map_err(|error| error.to_string()).and_then(|action| command(app, false, &json!({"action": action})))
        {
            app.set_status(format!("Panel move was not applied: {error}"));
        }
    }
}

/// Whether the floating panels' own OS windows ignore input: while a modal dialog is up, since
/// egui's `Modal` blocks only the main window. egui's modal layer is last frame's; the app's
/// state covers the frame a modal opens in.
pub fn native_input_blocked(app: &crate::CadApp, ctx: &egui::Context) -> bool {
    app.shows_modal() || ctx.memory(|memory| memory.top_modal_layer()).is_some()
}

/// The panels' contents, names, size limits and icons for the dock area.
pub struct Panels<'a> {
    pub app: &'a mut crate::CadApp,
    /// Where each panel body was drawn this frame, and on which layer, for [`round_islands`].
    pub bodies: &'a mut Vec<(Panel, egui::LayerId, egui::Rect)>,
    /// The layer of the docked panels and the bottom of the dock, for [`above_gap`].
    pub docked: Option<(egui::LayerId, f32)>,
}

/// The dock stacks the groups of a column with no space between them. A docked group that ends
/// above the dock's floor has another below it (or room for one), so it gives up a gap at its
/// bottom: the same gap that separates the columns.
fn above_gap(body: egui::Rect, floor: f32) -> egui::Rect {
    if body.max.y >= floor - 1.0 {
        return body;
    }
    let bottom = (body.max.y - nodalia_theme::component::WINDOW_GAP).max(body.min.y);
    egui::Rect::from_min_max(body.min, egui::pos2(body.max.x, bottom))
}

/// The docked islands: one rounded panel-coloured surface per group, its body plus, except for
/// the drawing, the tab strip above it. The top group of a dock column also takes the column bar
/// above its strip (the bar that moves and collapses the column), so the side islands start
/// level with the drawing instead of a bar's height below it. Painted under the dock, whose own
/// fills are clear. Floating windows (other layers) keep their own frames.
fn islands(
    ui: &egui::Ui,
    bodies: &[(Panel, egui::LayerId, egui::Rect)],
    floor: f32,
    tab_height: f32,
    column_bar: f32,
    fill: egui::Color32,
) -> egui::Shape {
    let radius = nodalia_theme::component::PANEL_RADIUS;
    let groups: Vec<(Panel, egui::Rect)> = bodies
        .iter()
        .filter(|(panel, layer, _)| *layer == ui.layer_id() && *panel != Panel::Canvas)
        .map(|(panel, _, body)| (*panel, egui::Rect::from_min_max(egui::pos2(body.min.x, body.min.y - tab_height), above_gap(*body, floor).max)))
        .collect();
    let shapes = groups
        .iter()
        .map(|(panel, island)| {
            let mut island = *island;
            if column_top(&groups, *panel, island, column_bar) {
                island.min.y -= column_bar;
            }
            let r = radius.min(island.width() / 2.0).min(island.height() / 2.0).max(0.0);
            egui::Shape::rect_filled(island, r, fill)
        })
        .collect();
    egui::Shape::Vec(shapes)
}

/// Whether `island` is the top group of its dock column: no other docked group sits above it in
/// the same column (within a column bar and a gap of its top).
fn column_top(groups: &[(Panel, egui::Rect)], panel: Panel, island: egui::Rect, column_bar: f32) -> bool {
    let reach = column_bar + nodalia_theme::component::WINDOW_GAP + 1.0;
    !groups.iter().any(|(other, r)| {
        *other != panel
            && r.max.y <= island.min.y + 0.5
            && r.max.y >= island.min.y - reach
            && r.min.x < island.max.x - 1.0
            && r.max.x > island.min.x + 1.0
    })
}

/// The height of the bar above a dock column, which moves and collapses it.
const COLUMN_BAR: f32 = 10.0;

/// How far around the top of a column the pointer brings its fold arrow out.
const FOLD_REACH: f32 = 24.0;

/// The arrow that folds a column to icons sits in the island's rounded corner, so it shows only
/// while the pointer is by the column's top or the arrow has the keyboard: at rest the island's own
/// surface goes over it. It keeps its place and its click either way.
fn rest_fold_arrows(ui: &egui::Ui, layout: &Layout<Panel>, bodies: &[(Panel, egui::LayerId, egui::Rect)], floor: f32, fill: egui::Color32) {
    let area = egui::Id::unique("forja-docking");
    let pointer = ui.input(|i| i.pointer.hover_pos());
    for panel in [Side::Start, Side::End].into_iter().flat_map(|side| dock_groups(layout, side)).flatten().flatten() {
        let Some(arrow) = ui.ctx().read_response(area.with(("column-collapse", Some(panel)))) else { continue };
        // An open column has a body under its arrow; a folded one is all arrow and icons.
        let Some((_, _, body)) = bodies.iter().find(|(p, layer, b)| {
            *layer == ui.layer_id() && *p != Panel::Canvas && b.x_range().contains(arrow.rect.center().x) && b.min.y > arrow.rect.min.y
        }) else {
            continue;
        };
        let top = egui::Rect::from_min_max(egui::pos2(body.min.x, arrow.rect.min.y), egui::pos2(body.max.x, arrow.rect.max.y + FOLD_REACH));
        if arrow.has_focus() || pointer.is_some_and(|at| top.contains(at)) {
            continue;
        }
        let island = egui::Rect::from_min_max(top.min, above_gap(*body, floor).max);
        ui.painter().with_clip_rect(arrow.rect).rect_filled(island, nodalia_theme::component::PANEL_RADIUS, fill);
    }
}

/// The rule under each docked panel's title, and the panel's own buttons at the title's right end.
fn headers(app: &mut crate::CadApp, ui: &mut egui::Ui, bodies: &[(Panel, egui::LayerId, egui::Rect)], floor: f32, tab_height: f32) {
    let t = crate::theme::Tokens::get();
    for (panel, layer, body) in bodies {
        if *layer != ui.layer_id() || *panel == Panel::Canvas || above_gap(*body, floor).height() < 1.0 {
            continue;
        }
        ui.painter().hline(body.x_range(), body.min.y, egui::Stroke::new(1.0, t.border));
        let strip = egui::Rect::from_min_max(egui::pos2(body.min.x, body.min.y - tab_height), egui::pos2(body.max.x - 8.0, body.min.y));
        let mut row = ui.new_child(
            egui::UiBuilder::new().id_salt(("panel-actions", panel.id())).max_rect(strip).layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 2.0;
        match panel {
            Panel::Layers => crate::palettes::layers_actions(app, &mut row),
            Panel::Blocks => crate::blocks_palette::actions(&mut row),
            Panel::Properties => crate::palettes::properties_actions(app, &mut row),
            _ => {}
        }
    }
}

/// Whether `panel` is alone in its group: its title is then a title, not a tab to choose.
fn alone(layout: &Layout<Panel>, panel: Panel) -> bool {
    [Side::Start, Side::End].into_iter().any(|side| dock_groups(layout, side).iter().flatten().any(|group| group.as_slice() == [panel]))
}

/// The accent underline under the active tab of each group with more than one: the panel whose
/// body was drawn. The tab's place is the dock's response for it this frame.
fn underline_active_tabs(ui: &egui::Ui, layout: &Layout<Panel>, bodies: &[(Panel, egui::LayerId, egui::Rect)], accent: egui::Color32) {
    let area = egui::Id::unique("forja-docking");
    for (panel, layer, _) in bodies {
        if *layer != ui.layer_id() || *panel == Panel::Canvas || alone(layout, *panel) {
            continue;
        }
        let Some(tab) = ui.ctx().read_response(area.with(("tab", *panel))) else { continue };
        let line = egui::Rect::from_min_max(
            egui::pos2(tab.rect.left() + 8.0, tab.rect.bottom() - 3.0),
            egui::pos2(tab.rect.right() - 8.0, tab.rect.bottom() - 1.0),
        );
        if line.width() > 0.0 {
            ui.painter().rect_filled(line, 1.0, accent);
        }
    }
}

impl DockContent<Panel> for Panels<'_> {
    fn body(&mut self, ui: &mut egui::Ui, panel: &Panel) {
        self.bodies.push((*panel, ui.layer_id(), ui.max_rect()));
        if let Some((layer, floor)) = self.docked
            && layer == ui.layer_id()
            && *panel != Panel::Canvas
        {
            let inner = above_gap(ui.max_rect(), floor);
            ui.set_clip_rect(ui.clip_rect().intersect(egui::Rect::everything_above(inner.max.y)));
            ui.set_max_height(inner.height());
        }
        let app = &mut *self.app;
        match panel {
            Panel::Canvas => {
                crate::canvas::show(app, ui);
            }
            Panel::ToolSets => crate::palettes::toolsets(app, ui),
            Panel::QuickCalc => crate::palettes::quickcalc::show(app, ui),
            Panel::Layers => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-layers")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::palettes::layers_section(app, ui));
            }
            Panel::Properties => {
                egui::ScrollArea::vertical().id_salt("dock-properties").auto_shrink([false, false]).show(ui, |ui| {
                    crate::shortcut_menus::palette(app, ui, crate::palettes::properties_section, crate::shortcut_menus::properties_entries)
                });
            }
            Panel::ExternalRefs => {
                egui::ScrollArea::both().id_salt("dock-xrefs").auto_shrink([false, false]).show(ui, |ui| crate::xrefs::section(app, ui));
            }
            Panel::Blocks => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-blocks")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::blocks_palette::section(app, ui));
            }
            Panel::BlockAuthoring => {
                egui::ScrollArea::vertical()
                    .id_salt("dock-block-authoring")
                    .auto_shrink([false, false])
                    .show(ui, |ui| crate::block_authoring::section(app, ui));
            }
        }
    }
    fn logical_label(&self, panel: &Panel) -> String {
        crate::i18n::t(panel.label()).into()
    }
    fn permissions(&self, panel: &Panel) -> Permissions {
        permissions(panel)
    }
    fn limits(&self, panel: &Panel) -> PanelLimits {
        panel_limits(panel)
    }
    fn dock_heights(&self, panel: &Panel) -> Option<DockHeights> {
        // Layers keeps its list's height above Blocks, which takes the rest of the column.
        (*panel == Panel::Layers).then(|| DockHeights::new(LAYERS_HEIGHT))
    }
    fn paint_icon(&mut self, painter: &egui::Painter, rect: egui::Rect, panel: &Panel, _color: egui::Color32) -> bool {
        let Some(icon) = panel.icon() else { return false };
        crate::icons::paint(painter, rect, icon, false);
        true
    }
}

fn panel_limits(panel: &Panel) -> PanelLimits {
    let (min, max_width) = match panel {
        Panel::Canvas => (egui::vec2(300.0, 180.0), 1_000_000.0),
        Panel::QuickCalc => (egui::vec2(240.0, 160.0), 600.0),
        Panel::ToolSets => (egui::vec2(220.0, 150.0), 480.0),
        Panel::Layers | Panel::Properties | Panel::ExternalRefs => (egui::vec2(220.0, 100.0), 720.0),
        Panel::Blocks | Panel::BlockAuthoring => (egui::vec2(220.0, 160.0), 720.0),
    };
    PanelLimits { min, max: egui::vec2(max_width, 1_000_000.0) }
}

#[cfg(test)]
mod island_tests {
    use super::{Panel, column_top};
    use egui::{Rect, pos2};

    /// Layers above Properties in the right-hand column, Tool Sets alone on the left: the top
    /// group of each column takes the column bar (so it starts level with the drawing), the one
    /// below it does not.
    #[test]
    fn only_the_top_group_of_a_column_takes_its_bar() {
        let bar = 14.0;
        let layers = Rect::from_min_max(pos2(900.0, 114.0), pos2(1200.0, 400.0));
        let properties = Rect::from_min_max(pos2(900.0, 408.0), pos2(1200.0, 900.0));
        let tool_sets = Rect::from_min_max(pos2(0.0, 114.0), pos2(300.0, 900.0));
        let groups = [(Panel::Layers, layers), (Panel::Properties, properties), (Panel::ToolSets, tool_sets)];
        assert!(column_top(&groups, Panel::Layers, layers, bar));
        assert!(column_top(&groups, Panel::ToolSets, tool_sets, bar));
        assert!(!column_top(&groups, Panel::Properties, properties, bar));
    }
}
