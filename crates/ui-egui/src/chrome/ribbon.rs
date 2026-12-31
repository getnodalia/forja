//! The ribbon: tabs over groups of tools, in one row under the title bar. The mode says which tabs
//! ([`super::modes`]). A group that does not fit hands its last tools to its own menu, then folds
//! into one button, then goes to the » menu (`engineering::ribbon_fit`), so no tool is ever cut.

use egui::{Sense, vec2};
use nodalia_theme::engineering::{self as eng, layout, ribbon_fit};

use super::ribbon_more::{self, Family, Slot};
use crate::CadApp;
use crate::icons::{self, Icon};
use crate::palettes::{DRAFTING, MODELING};
use nodalia_theme::engineering::SplitTool;

type Tool = (Icon, &'static str, &'static str);

/// Where each tab is in [`TABS`].
pub mod tab {
    pub const HOME: usize = 0;
    pub const INSERT: usize = 1;
    pub const PARAMETRIC: usize = 2;
    pub const VIEW: usize = 3;
    pub const OUTPUT: usize = 4;
    pub const MODELING: usize = 5;
    pub const ANNOTATE: usize = 6;
    pub const BUILDING: usize = 7;
    pub const TERRAIN: usize = 8;
    pub const ALIGNMENT: usize = 9;
    pub const PIPES: usize = 10;
}

/// Ribbon tab names, in a fixed order that saved sessions and scripts count on; which of them show,
/// and in what order, is the mode's ([`super::modes`]). Each is a key into the catalogs too.
pub const TABS: &[&str] =
    &["Home", "Insert", "Parametric", "View", "Output", "Modeling", "Annotate", "Building", "Terrain", "Roads", "Pipe Networks"];

/// The tab the ribbon adds, and goes to, while the Block Editor is open: the one after [`TABS`].
pub const BLOCK_EDITOR: &str = "Block Editor";
const BLOCK: usize = TABS.len();

/// The island around the ribbon: its inner margin (`engineering::island` pads 8 sideways and 6 up
/// and down) added to the ribbon's own width and height.
pub const ISLAND_PAD: (f32, f32) = (16.0, 12.0);

/// Total height of the island that holds the ribbon, which is the mode selector's too.
pub const ISLAND_HEIGHT: f32 = layout::RIBBON_TALL;

/// Total height of the ribbon in its island: the tab row, its rule, the tools and their captions.
pub const HEIGHT: f32 = ISLAND_HEIGHT - ISLAND_PAD.1;

/// The room the \u{bb} button takes at the end of the row.
const MORE_WIDTH: f32 = 28.0;
/// The arrow a split tool draws beside its label.
const ARROW: f32 = 12.0;
/// The room a group takes besides its tools: its divider and the gaps around it.
const GROUP_REST: f32 = 11.0;

const HOME_DRAW: &[Tool] = &[
    (Icon::Line, "line", "Line"),
    (Icon::Polyline, "pline", "Polyline"),
    (Icon::Circle, "circle", "Circle"),
    (Icon::Rectangle, "rectang", "Rectangle"),
    (Icon::Arc, "arc", "Arc"),
    (Icon::Hatch, "hatch", "Hatch"),
    (Icon::Ellipse, "ellipse", "Ellipse"),
    (Icon::Spline, "spline", "Spline"),
    (Icon::Point, "point.multiple", "Point"),
    (Icon::XLine, "xline", "Construction Line"),
    (Icon::RevCloud, "revcloud", "Revision Cloud"),
];
const HOME_MODIFY: &[Tool] = &[
    (Icon::Move, "move", "Move"),
    (Icon::Copy, "copy", "Copy"),
    (Icon::Mirror, "mirror", "Mirror"),
    (Icon::Offset, "offset", "Offset"),
    (Icon::ArrayRect, "arrayrect", "Array"),
    (Icon::Fillet, "fillet", "Fillet"),
    (Icon::Trim, "trim", "Trim"),
    (Icon::Rotate, "rotate", "Rotate"),
    (Icon::Scale, "scale", "Scale"),
    (Icon::Stretch, "stretch", "Stretch"),
    (Icon::Erase, "erase", "Erase"),
    (Icon::Explode, "explode", "Explode"),
    (Icon::Break, "break", "Break"),
    (Icon::Join, "join", "Join"),
    (Icon::Lengthen, "lengthen", "Lengthen"),
];
const HOME_ANNOTATE: &[Tool] = &[(Icon::MText, "mtext", "Text"), (Icon::DimLinear, "dimlinear", "Dimension"), (Icon::MLeader, "mleader", "Leader")];
const HOME_LAYERS: &[Tool] = &[(Icon::Layers, "ui.dialog.layers", "Layers"), (Icon::MatchProp, "matchprop", "Match")];
const HOME_BLOCK: &[Tool] = &[(Icon::Insert, "insert", "Insert"), (Icon::BlockCreate, "block", "Create")];

const FILE: &[Tool] =
    &[(Icon::Import, "import", "Import"), (Icon::Attach, "attach", "Attach"), (Icon::Export, "export", "Export"), (Icon::Share, "share", "Share")];
const NAVIGATE: &[Tool] = &[
    (Icon::ZoomExtents, "zoom.extents", "Zoom Extents"),
    (Icon::ZoomWindow, "zoom.window", "Zoom Window"),
    (Icon::Pan, "pan", "Pan"),
    (Icon::Orbit, "3dorbit", "Orbit"),
];
const INQUIRY: &[Tool] = &[(Icon::Measure, "dist", "Measure Distance"), (Icon::Area, "area", "Area"), (Icon::List, "list", "List")];
const PANELS: &[Tool] = &[
    (Icon::Properties, "ui.toggle.palettes", "Properties"),
    (Icon::Layers, "ui.dialog.layers", "Layers"),
    (Icon::Blocks, "ui.dialog.blocks", "Blocks"),
];
const PRINT: &[Tool] = &[
    (Icon::Plot, "plot", "Print"),
    (Icon::Preview, "preview", "Plot Preview"),
    (Icon::PageSetup, "pagesetup", "Page Setup Manager"),
    (Icon::Publish, "publish", "Batch Publish"),
];

const STRUCTURE: &[Tool] = &[
    (Icon::Drafting("wall"), "wall", "Wall"),
    (Icon::Drafting("slab"), "slab", "Slab"),
    (Icon::Drafting("column"), "column", "Column"),
    (Icon::Drafting("beam"), "beam", "Beam"),
    (Icon::Drafting("door"), "opening", "Opening"),
];
const QUANTITIES: &[Tool] = &[(Icon::Drafting("takeoff"), "qto", "Takeoff"), (Icon::Drafting("budget"), "budget", "Budget")];
const BUILDING_FILES: &[Tool] =
    &[(Icon::Drafting("building-import"), "ifcin", "Import IFC"), (Icon::Drafting("building-export"), "ifcout", "Export IFC")];
const SURVEY: &[Tool] = &[
    (Icon::Drafting("survey-points"), "ptsin", "Import Points"),
    (Icon::Drafting("terrain-import"), "landxmlin", "Import LandXML"),
    (Icon::Drafting("terrain-export"), "landxmlout", "Export LandXML"),
];
const SURFACE: &[Tool] = &[
    (Icon::Drafting("surface"), "surfcreate", "Create Surface"),
    (Icon::Drafting("contours"), "surfcontour", "Contours"),
    (Icon::Drafting("surface-elevation"), "surfelev", "Elevation"),
    (Icon::Drafting("earthwork"), "surfvolume", "Volume"),
];
const ALIGNMENT: &[Tool] = &[
    (Icon::Drafting("alignment"), "alignpi", "By Points"),
    (Icon::Drafting("alignment-polyline"), "alignpoly", "From Polyline"),
    (Icon::Drafting("stations"), "alignstations", "Stations"),
    (Icon::Drafting("station-offset"), "alignlocate", "Station and Offset"),
    (Icon::Drafting("design-check"), "designcheck", "Check"),
];
const PROFILE: &[Tool] =
    &[(Icon::Drafting("profile"), "profileset", "Define Profile"), (Icon::Drafting("profile-elevation"), "profileelev", "Elevation")];
const CORRIDOR: &[Tool] = &[
    (Icon::Drafting("superelevation"), "superelevation", "Superelevation"),
    (Icon::Drafting("corridor"), "corridor", "Corridor"),
    (Icon::Drafting("section-views"), "corridorsections", "Section Views"),
];
const PIPES: &[Tool] = &[
    (Icon::Drafting("pipe-network"), "pipenet", "Create Network"),
    (Icon::Drafting("pipe-analyze"), "pipeanalyze", "Analyze"),
    (Icon::Drafting("pipe-size"), "pipesize", "Size Pipes"),
    (Icon::Drafting("pipe-profile"), "pipeprofile", "Profile View"),
];

/// The Block Editor tab, after AutoCAD's: save, what makes the block dynamic, and close.
const BLOCK_SAVE: &[Tool] =
    &[(Icon::Save, "bsave", "Save Block"), (Icon::SaveAs, "bsaveas", "Save Block As"), (Icon::BlockEdit, "bedit", "Block Editor")];
const BLOCK_VISIBILITY: &[Tool] =
    &[(Icon::LayerProps, "bvstate", "Visibility States"), (Icon::Bulb, "bvshow", "Make Visible"), (Icon::BulbOff, "bvhide", "Make Invisible")];
const BLOCK_MANAGE: &[Tool] = &[
    (Icon::Blocks, "bauthorpalette", "Authoring Palette"),
    (Icon::Table, "blookuptable", "Lookup Table"),
    (Icon::Parameters, "bgripset", "Parameter Grips"),
];
const BLOCK_CLOSE: &[Tool] = &[(Icon::Close, "bclose", "Close Block Editor")];

/// A group: its caption and its tools, the ones to keep longest first.
struct Group {
    name: &'static str,
    tools: Vec<&'static Tool>,
}

fn group(name: &'static str, tools: &'static [Tool]) -> Group {
    Group { name, tools: tools.iter().collect() }
}

/// The groups of one tab.
fn groups(index: usize) -> Vec<Group> {
    let draft = |names: &[&str]| -> Vec<Group> {
        let of = |n: &&str| DRAFTING.iter().find(|g| g.0 == *n).map(|g| Group { name: g.0, tools: g.1.iter().chain(g.2).collect() });
        names.iter().filter_map(of).collect()
    };
    match index {
        tab::HOME => vec![
            group("Draw", HOME_DRAW),
            group("Modify", HOME_MODIFY),
            group("Annotate", HOME_ANNOTATE),
            group("Layers", HOME_LAYERS),
            group("Block", HOME_BLOCK),
        ],
        tab::INSERT => {
            let mut g = draft(&["Block", "Hatch", "Table"]);
            g.push(group("Import", FILE));
            g
        }
        tab::PARAMETRIC => draft(&["Parametric"]),
        tab::VIEW => vec![group("Navigate", NAVIGATE), group("Inquiry", INQUIRY), group("Panels", PANELS)],
        tab::OUTPUT => vec![group("Print", PRINT), group("Export", FILE)],
        tab::ANNOTATE => draft(&["Text", "Dimension", "Leader", "Table"]),
        tab::BUILDING => vec![group("Structure", STRUCTURE), group("Quantities", QUANTITIES), group("Exchange", BUILDING_FILES)],
        tab::TERRAIN => vec![group("Survey", SURVEY), group("Surface", SURFACE)],
        tab::ALIGNMENT => vec![group("Alignment", ALIGNMENT), group("Profile", PROFILE), group("Corridor", CORRIDOR)],
        tab::PIPES => vec![group("Pipe Network", PIPES)],
        BLOCK => vec![
            group("Block", BLOCK_SAVE),
            group("Parameters", crate::block_authoring::PARAMETERS),
            group("Actions", crate::block_authoring::ACTIONS),
            group("Visibility", BLOCK_VISIBILITY),
            group("Manage", BLOCK_MANAGE),
            group("Close", BLOCK_CLOSE),
        ],
        _ => MODELING.iter().map(|g| Group { name: g.0, tools: g.1.iter().chain(g.2).collect() }).collect(),
    }
}

/// Whether `id` does something: a tool whose command does not exist, or is only a placeholder that
/// says so, has no place in the ribbon.
fn runs(id: &str) -> bool {
    id.starts_with("ui.") || forja_engine::cmd::find_command(id).is_some_and(|c| !c.params.starts_with("not available yet"))
}

/// Whether every tool of the tab runs.
pub(super) fn all_run(index: usize) -> bool {
    groups(index).iter().flat_map(|g| &g.tools).all(|t| runs(t.1))
}

/// The tools of the tables that do not run yet. Worked out once: it is the same for every drawing.
fn waiting() -> &'static std::collections::HashSet<&'static str> {
    static WAITING: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
        std::sync::LazyLock::new(|| (0..=TABS.len()).flat_map(groups).flat_map(|g| g.tools).map(|t| t.1).filter(|id| !runs(id)).collect());
    &WAITING
}

fn slot_tool(slot: &Slot) -> &Tool {
    match slot {
        Slot::Plain(t) | Slot::Split(t, _) => t,
    }
}

/// The width of a tool in the row, as `engineering` draws it: the cell, or its label when longer.
fn slot_width(ui: &egui::Ui, look: &eng::Look, slot: &Slot) -> f32 {
    let label = crate::i18n::t(slot_tool(slot).2).to_owned();
    let label = ui.painter().layout_no_wrap(label, look.tool_label(), egui::Color32::PLACEHOLDER).size().x;
    let arrow = if matches!(slot, Slot::Split(..)) { ARROW } else { 0.0 };
    look.tool().x.max(label + 14.0 + arrow)
}

/// A tool as a row of a menu.
fn tool_row(ui: &mut egui::Ui, look: &eng::Look, tool: &Tool, chosen: &mut Option<String>) {
    use nodalia_theme::engineering::menu;
    let label = crate::i18n::t(tool.2);
    let item = menu::Item::new(label).icon(crate::ndl_icons::tool_name(tool.0));
    if menu::item(ui, look, &item).clicked() {
        *chosen = Some(tool.1.to_string());
        ui.close();
    }
}

/// What a group's menu lists: the tools that are not in the row, then the rest of the group's menu.
fn group_menu(ui: &mut egui::Ui, look: &eng::Look, app: &CadApp, name: &str, out: &[Slot], chosen: &mut Option<String>) {
    ui.set_min_width(eng::menu::metric::MIN_WIDTH);
    let room = ui.ctx().content_rect().height() * 0.6;
    egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
        for slot in out {
            tool_row(ui, look, slot_tool(slot), chosen);
        }
        if ribbon_more::PANELS.iter().any(|p| p.group == name) {
            let entries = ribbon_more::panel_entries(&crate::menus::tree(app), name);
            if !out.is_empty() && !entries.is_empty() {
                eng::menu::separator(ui, look);
            }
            for e in &entries {
                crate::menus::entry_ui(ui, e, chosen);
            }
        }
    });
}

/// The menu of a split tool: the tool itself first, then its variants, each with the icon of the
/// tool that runs it when the tables have one.
fn variants(ui: &mut egui::Ui, look: &eng::Look, lead: &Tool, family: &Family, chosen: &mut Option<String>) {
    use nodalia_theme::engineering::menu;
    let ids = std::iter::once(lead.1).chain(family.also.iter().copied());
    let rows: Vec<(&str, String, Option<&str>)> = ids
        .filter_map(|id| {
            let spec = forja_engine::find_command(id)?;
            let label = if id == lead.1 && lead.2 != spec.label { lead.2 } else { spec.menu.last().copied().unwrap_or(spec.label) };
            let icon = ribbon_more::icon_name_of(id);
            Some((id, crate::i18n::t(label).to_string(), icon))
        })
        .collect();
    let gutter = rows.iter().any(|r| r.2.is_some());
    ui.set_min_width(menu::metric::MIN_WIDTH);
    for (id, label, icon) in &rows {
        let mut item = menu::Item::new(label);
        match icon {
            Some(icon) => item = item.icon(icon),
            None if gutter => item = item.gutter(),
            None => {}
        }
        if menu::item(ui, look, &item).clicked() {
            *chosen = Some((*id).to_string());
            ui.close();
        }
    }
}

/// Go to the Block Editor's tab when it opens and back to the one before when it closes. Returns
/// whether it is open.
fn follow_block_editor(app: &mut CadApp) -> bool {
    let editing = app.session.state().is_ok_and(|st| st.block_editor().is_some());
    if editing && app.ribbon_before.is_none() {
        app.ribbon_before = Some(app.ui.ribbon_tab.min(BLOCK - 1));
        app.ui.ribbon_tab = BLOCK;
    } else if !editing {
        let before = app.ribbon_before.take().unwrap_or_default();
        if app.ui.ribbon_tab >= BLOCK {
            app.ui.ribbon_tab = before;
        }
    }
    editing
}

/// Draw the ribbon into `ui`. Returns the command the person picked, if any.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui) -> Option<&'static str> {
    let look = eng::Look::new(crate::theme::ndl_palette()).with_drafting().with_tall_ribbon();
    let editing = follow_block_editor(app);
    let mode = super::modes::current(&app.ui);
    let mut tabs: Vec<usize> = mode.tabs.to_vec();
    if editing {
        tabs.push(BLOCK);
    }
    let names: Vec<&str> = tabs.iter().map(|i| crate::i18n::t(super::modes::tab_name(mode, *i))).collect();
    // A saved session can name a tab no offered mode has.
    if !tabs.contains(&app.ui.ribbon_tab) {
        app.ui.ribbon_tab = tabs.first().copied().unwrap_or_default();
    }
    let selected = tabs.iter().position(|i| *i == app.ui.ribbon_tab);
    if let Some(i) = eng::ribbon_tabs(ui, &look, &names, selected, |_| {}).and_then(|i| tabs.get(i)) {
        app.ui.ribbon_tab = *i;
    }
    let mut picked = None;
    // What was chosen from a menu (a variant or a panel row): its id is not one of the tables'.
    let from_menu = std::cell::RefCell::new(None::<String>);
    let hidden = app.ui.hidden_tools.clone();
    let running = app.session.running.as_ref().map(|r| r.id.clone());
    let shown: &CadApp = app;
    // A family's variants live in its tool's menu, and a tool hidden in the Tool Sets is hidden here.
    let groups: Vec<(&'static str, Vec<Slot>)> = groups(shown.ui.ribbon_tab)
        .into_iter()
        .map(|g| {
            let tools: Vec<&Tool> = g.tools.into_iter().filter(|t| !waiting().contains(t.1) && !hidden.iter().any(|h| h == t.1)).collect();
            (g.name, ribbon_more::slots(&tools))
        })
        .filter(|(_, slots)| !slots.is_empty())
        .collect();
    let sizes: Vec<ribbon_fit::Group> = groups
        .iter()
        .map(|(_, slots)| {
            let button = |s: &Slot| {
                let width = slot_width(ui, &look, s);
                ribbon_fit::Button { width, min_width: width }
            };
            ribbon_fit::Group { buttons: slots.iter().map(button).collect(), pinned: false }
        })
        .collect();
    // The arithmetic counts a smaller gap after each group than its divider takes.
    let room = ui.available_width() - (GROUP_REST - ribbon_fit::GROUP_GAP) * sizes.len() as f32;
    let plans = ribbon_fit::fit(&sizes, room);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for ((name, slots), plan) in groups.iter().zip(&plans) {
            let title = crate::i18n::t(name);
            let more = format!("{title} ▾");
            match plan.form {
                ribbon_fit::Form::Menu => {}
                ribbon_fit::Form::Folded => {
                    let icon = slots.first().map_or("", |s| crate::ndl_icons::tool_name(slot_tool(s).0));
                    let button = eng::ribbon_tool(ui, &look, icon, title, false);
                    eng::menu::popup(egui::Popup::menu(&button), &look)
                        .show(|ui| group_menu(ui, &look, shown, name, slots, &mut from_menu.borrow_mut()));
                    ui.add_space(GROUP_REST - 4.0);
                }
                ribbon_fit::Form::Buttons => {
                    let (row, out) = slots.split_at(plan.shown.min(slots.len()));
                    let tools = |ui: &mut egui::Ui| {
                        for slot in row {
                            if tool_button(ui, &look, slot, running.as_deref(), &from_menu) {
                                picked = Some(slot_tool(slot).1);
                            }
                        }
                    };
                    if !out.is_empty() || ribbon_more::PANELS.iter().any(|p| p.group == *name) {
                        eng::ribbon_group_more(ui, &look, title, &more, tools, |ui| {
                            group_menu(ui, &look, shown, name, out, &mut from_menu.borrow_mut())
                        });
                    } else {
                        eng::ribbon_group(ui, &look, title, tools);
                    }
                }
            }
        }
        let left: Vec<&(&'static str, Vec<Slot>)> =
            groups.iter().zip(&plans).filter(|(_, p)| p.form == ribbon_fit::Form::Menu).map(|(g, _)| g).collect();
        if !left.is_empty() {
            more_button(ui, &look, &left, &from_menu);
        }
    });
    if let Some(id) = from_menu.into_inner() {
        crate::menus::activate(app, &id);
    }
    picked
}

/// A tool of the row, lit while its command runs. True when it is clicked.
fn tool_button(ui: &mut egui::Ui, look: &eng::Look, slot: &Slot, running: Option<&str>, from_menu: &std::cell::RefCell<Option<String>>) -> bool {
    let tool = slot_tool(slot);
    let icon = crate::ndl_icons::tool_name(tool.0);
    let label = crate::i18n::t(tool.2);
    match slot {
        Slot::Plain(_) => {
            let active = running == Some(tool.1);
            let button = match crate::ndl_icons::volumetric_name(tool.0) {
                Some(solid) => eng::ribbon_tool_3d(ui, look, solid, label, active),
                None => eng::ribbon_tool(ui, look, icon, label, active),
            };
            button.on_hover_text(label).clicked()
        }
        Slot::Split(_, family) => {
            let active = running.is_some_and(|r| r == tool.1 || family.also.contains(&r));
            let more = format!("{label} ▾");
            let spec = SplitTool { icon, text: label, menu_label: &more, active };
            let out = eng::ribbon_split_tool(ui, look, &spec, |ui| variants(ui, look, tool, family, &mut from_menu.borrow_mut()));
            out.run.on_hover_text(label).clicked()
        }
    }
}

/// The \u{bb} button: the groups the row has no room for, each under its name.
fn more_button(ui: &mut egui::Ui, look: &eng::Look, left: &[&(&'static str, Vec<Slot>)], from_menu: &std::cell::RefCell<Option<String>>) {
    let (rect, button) = ui.allocate_exact_size(vec2(MORE_WIDTH, look.tool().y), Sense::click());
    let t = crate::theme::Tokens::get();
    if button.hovered() {
        ui.painter().rect_filled(rect, layout::ROW_RADIUS, t.control_hover);
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "\u{bb}", look.tool_label(), t.text);
    icons::describe_control(ui, &button, "More tools", None, false);
    eng::menu::popup(egui::Popup::menu(&button), look).show(|ui| {
        ui.set_min_width(eng::menu::metric::MIN_WIDTH);
        for (i, (name, slots)) in left.iter().enumerate() {
            if i > 0 {
                eng::menu::separator(ui, look);
            }
            eng::menu::heading(ui, look, crate::i18n::t(name));
            for slot in slots {
                tool_row(ui, look, slot_tool(slot), &mut from_menu.borrow_mut());
            }
        }
    });
}
