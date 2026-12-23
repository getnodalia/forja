//! The ribbon: tabs (Home, Insert, Parametric, View, Output, Modeling) over groups of tools, in
//! one row under the title bar. It draws from the same tool tables as the Tool Sets palette, so
//! a command is in the same group in both places.

use egui::{Sense, Stroke, vec2};
use nodalia_theme::engineering::{self as eng, layout};

use super::ribbon_more::{self, Family, Slot};
use crate::CadApp;
use crate::icons::{self, Icon};
use crate::palettes::{DRAFTING, MODELING};
use nodalia_theme::engineering::SplitTool;

type Tool = (Icon, &'static str, &'static str);

/// Ribbon tab names, in order. Each is a key into the Spanish catalog too.
pub const TABS: &[&str] = &["Home", "Insert", "Parametric", "View", "Output", "Modeling"];

/// The tab the ribbon adds, and goes to, while the Block Editor is open: the one after [`TABS`].
pub const BLOCK_EDITOR: &str = "Block Editor";
const BLOCK: usize = TABS.len();

/// Height of the ribbon body under the tab row: tools, the group caption and padding.
pub const BODY_H: f32 = layout::TOOL.y + 26.0;

/// Total height of the ribbon: the tab row, its rule, and the body.
pub const HEIGHT: f32 = layout::RIBBON_TABS + 4.0 + BODY_H;

/// The island around the ribbon: its inner margin (`engineering::island` pads 8 sideways and 6 up
/// and down) added to the ribbon's own width and height.
pub const ISLAND_PAD: (f32, f32) = (16.0, 12.0);

/// Total height of the island that holds the ribbon.
pub const ISLAND_HEIGHT: f32 = HEIGHT + ISLAND_PAD.1;

const LAYERS: &[Tool] = &[
    (Icon::Layers, "ui.dialog.layers", "Layers"),
    (Icon::Properties, "ui.toggle.palettes", "Properties"),
    (Icon::MatchProp, "matchprop", "Match Properties"),
];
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

/// The Block Editor tab, after AutoCAD's: save, what makes the block dynamic, and close.
const BLOCK_SAVE: &[Tool] = &[(Icon::Save, "bsave", "Save Block")];
const BLOCK_SAVE_SMALL: &[Tool] = &[(Icon::SaveAs, "bsaveas", "Save Block As"), (Icon::BlockEdit, "bedit", "Block Editor")];
const BLOCK_VISIBILITY: &[Tool] = &[(Icon::LayerProps, "bvstate", "Visibility States")];
const BLOCK_VISIBILITY_SMALL: &[Tool] = &[(Icon::Bulb, "bvshow", "Make Visible"), (Icon::BulbOff, "bvhide", "Make Invisible")];
const BLOCK_MANAGE: &[Tool] = &[(Icon::Blocks, "bauthorpalette", "Authoring Palette")];
const BLOCK_MANAGE_SMALL: &[Tool] = &[(Icon::Table, "blookuptable", "Lookup Table"), (Icon::Parameters, "bgripset", "Parameter Grips")];
const BLOCK_CLOSE: &[Tool] = &[(Icon::Close, "bclose", "Close Block Editor")];

/// A group: its caption, its large tools and its small ones.
type Group = (&'static str, &'static [Tool], &'static [Tool]);

fn drafting(name: &str) -> Option<&'static Group> {
    DRAFTING.iter().find(|g| g.0 == name)
}

fn modeling_groups() -> Vec<Group> {
    MODELING.iter().map(|g| (g.0, g.1, g.2)).collect()
}

/// The groups of one tab.
fn groups(tab: usize) -> Vec<Group> {
    let draft = |names: &[&str]| -> Vec<Group> { names.iter().filter_map(|n| drafting(n).copied()).collect() };
    match tab {
        0 => {
            let mut g = draft(&["Draw", "Modify", "Text", "Dimension"]);
            g.push(("Layers", LAYERS, &[]));
            g
        }
        1 => {
            let mut g = draft(&["Block", "Hatch", "Table"]);
            g.push(("Import", FILE, &[]));
            g
        }
        2 => draft(&["Parametric", "Leader"]),
        3 => vec![("Navigate", NAVIGATE, &[]), ("Inquiry", INQUIRY, &[]), ("Panels", PANELS, &[])],
        4 => vec![("Print", PRINT, &[]), ("Export", FILE, &[])],
        BLOCK => vec![
            ("Block", BLOCK_SAVE, BLOCK_SAVE_SMALL),
            ("Parameters", crate::block_authoring::PARAMETERS, &[]),
            ("Actions", crate::block_authoring::ACTIONS, &[]),
            ("Visibility", BLOCK_VISIBILITY, BLOCK_VISIBILITY_SMALL),
            ("Manage", BLOCK_MANAGE, BLOCK_MANAGE_SMALL),
            ("Close", BLOCK_CLOSE, &[]),
        ],
        _ => modeling_groups(),
    }
}

fn small_button(ui: &mut egui::Ui, look: &eng::Look, tool: &Tool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, layout::ROW_RADIUS, egui::Color32::from_rgba_unmultiplied(128, 128, 128, 40));
    }
    let _ = look;
    icons::paint_tool(ui.painter(), rect.shrink(2.0), tool.0, false);
    let label = crate::i18n::t(tool.2);
    icons::describe_control(ui, &resp, label, None, false);
    resp.on_hover_text(label)
}

fn slot_tool(slot: &Slot) -> &Tool {
    match slot {
        Slot::Plain(t) | Slot::Split(t, _) => t,
    }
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
    let look = eng::Look::new(crate::theme::ndl_palette()).with_drafting();
    let editing = follow_block_editor(app);
    let names: Vec<&str> = TABS.iter().chain(editing.then_some(&BLOCK_EDITOR)).map(|n| crate::i18n::t(n)).collect();
    let selected = app.ui.ribbon_tab.min(names.len() - 1);
    if let Some(i) = eng::ribbon_tabs(ui, &look, &names, Some(selected), |_| {}) {
        app.ui.ribbon_tab = i;
    }
    let mut picked = None;
    // What was chosen from a menu (a variant or a panel row): its id is not one of the tables'.
    let from_menu = std::cell::RefCell::new(None::<String>);
    let hidden = app.ui.hidden_tools.clone();
    let shown: &CadApp = app;
    egui::ScrollArea::horizontal().id_salt("forja_ribbon").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
        ui,
        |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (name, large, small) in groups(shown.ui.ribbon_tab.min(names.len() - 1)) {
                    // A tool hidden in the Tool Sets palette is hidden here too.
                    let large: Vec<&Tool> = large.iter().filter(|t| !hidden.iter().any(|h| h == t.1)).collect();
                    let small: Vec<&Tool> = small.iter().filter(|t| !hidden.iter().any(|h| h == t.1)).collect();
                    // A family's variants live in its tool's menu: they are not buttons of their own.
                    let all: Vec<&Tool> = large.iter().chain(&small).copied().collect();
                    let (large, small): (Vec<Slot>, Vec<Slot>) = {
                        let slots = ribbon_more::slots(&all);
                        let in_large = |slot: &Slot| large.iter().any(|t| t.1 == slot_tool(slot).1);
                        let (a, b): (Vec<Slot>, Vec<Slot>) = slots.into_iter().partition(in_large);
                        (a, b)
                    };
                    let has_panel = ribbon_more::PANELS.iter().any(|p| p.group == name);
                    let title = crate::i18n::t(name);
                    let tools = |ui: &mut egui::Ui| {
                        for slot in &large {
                            let tool = slot_tool(slot);
                            let icon_name = crate::ndl_icons::tool_name(tool.0);
                            let label = crate::i18n::t(tool.2);
                            match slot {
                                Slot::Plain(_) => {
                                    let button = match crate::ndl_icons::volumetric_name(tool.0) {
                                        Some(solid) => eng::ribbon_tool_3d(ui, &look, solid, label, false),
                                        None => eng::ribbon_tool(ui, &look, icon_name, label, false),
                                    };
                                    if button.on_hover_text(label).clicked() {
                                        picked = Some(tool.1);
                                    }
                                }
                                Slot::Split(_, family) => {
                                    let more = format!("{label} ▾");
                                    let spec = SplitTool { icon: icon_name, text: label, menu_label: &more, active: false };
                                    let out =
                                        eng::ribbon_split_tool(ui, &look, &spec, |ui| variants(ui, &look, tool, family, &mut from_menu.borrow_mut()));
                                    if out.run.on_hover_text(label).clicked() {
                                        picked = Some(tool.1);
                                    }
                                }
                            }
                        }
                        if !small.is_empty() {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                let columns = small.len().div_ceil(2);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                    for column in small.chunks(2).take(columns) {
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                            for slot in column {
                                                let tool = slot_tool(slot);
                                                match slot {
                                                    Slot::Plain(_) => {
                                                        if small_button(ui, &look, tool).clicked() {
                                                            picked = Some(tool.1);
                                                        }
                                                    }
                                                    Slot::Split(_, family) => {
                                                        let icon_name = crate::ndl_icons::tool_name(tool.0);
                                                        let label = crate::i18n::t(tool.2);
                                                        let more = format!("{label} ▾");
                                                        let spec = SplitTool { icon: icon_name, text: label, menu_label: &more, active: false };
                                                        let out = eng::ribbon_small_split_tool(ui, &look, &spec, |ui| {
                                                            variants(ui, &look, tool, family, &mut from_menu.borrow_mut())
                                                        });
                                                        if out.run.on_hover_text(label).clicked() {
                                                            picked = Some(tool.1);
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    }
                                });
                            });
                        }
                    };
                    if has_panel {
                        eng::ribbon_group_more(ui, &look, title, &format!("{title} ▾"), tools, |ui| {
                            let tree = crate::menus::tree(shown);
                            let entries = ribbon_more::panel_entries(&tree, name);
                            ui.set_min_width(eng::menu::metric::MIN_WIDTH);
                            let room = ui.ctx().content_rect().height() * 0.6;
                            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                                for e in &entries {
                                    crate::menus::entry_ui(ui, e, &mut from_menu.borrow_mut());
                                }
                            });
                        });
                    } else {
                        eng::ribbon_group(ui, &look, title, tools);
                    }
                }
            });
        },
    );
    if let Some(id) = from_menu.into_inner() {
        crate::menus::activate(app, &id);
    }
    let _ = Stroke::NONE;
    picked
}
