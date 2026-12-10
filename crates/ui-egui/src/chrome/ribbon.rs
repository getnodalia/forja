//! The ribbon: tabs (Home, Insert, Parametric, View, Output, Modeling) over groups of tools, in
//! one row under the title bar. It draws from the same tool tables as the Tool Sets palette, so
//! a command is in the same group in both places.

use egui::{Sense, Stroke, vec2};
use nodalia_theme::engineering::{self as eng, layout};

use crate::CadApp;
use crate::icons::{self, Icon};
use crate::palettes::{DRAFTING, MODELING};

type Tool = (Icon, &'static str, &'static str);

/// Ribbon tab names, in order. Each is a key into the Spanish catalog too.
pub const TABS: &[&str] = &["Home", "Insert", "Parametric", "View", "Output", "Modeling"];

/// Height of the ribbon body under the tab row: tools, the group caption and padding.
pub const BODY_H: f32 = layout::TOOL.y + 26.0;

/// Total height of the ribbon: the tab row, its rule, and the body.
pub const HEIGHT: f32 = layout::RIBBON_TABS + 4.0 + BODY_H;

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
        _ => modeling_groups(),
    }
}

fn small_button(ui: &mut egui::Ui, look: &eng::Look, tool: &Tool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, layout::ROW_RADIUS, egui::Color32::from_rgba_unmultiplied(128, 128, 128, 40));
    }
    let _ = look;
    icons::paint(ui.painter(), rect.shrink(4.0), tool.0, false);
    let label = crate::i18n::t(tool.2);
    icons::describe_control(ui, &resp, label, None, false);
    resp.on_hover_text(label)
}

/// Draw the ribbon into `ui`. Returns the command the person picked, if any.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui) -> Option<&'static str> {
    let look = eng::Look::new(crate::theme::ndl_palette());
    let names: Vec<&str> = TABS.iter().map(|n| crate::i18n::t(n)).collect();
    let selected = app.ui.ribbon_tab.min(TABS.len() - 1);
    if let Some(i) = eng::ribbon_tabs(ui, &look, &names, Some(selected), |_| {}) {
        app.ui.ribbon_tab = i;
    }
    let mut picked = None;
    egui::ScrollArea::horizontal().id_salt("forja_ribbon").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
        ui,
        |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let hidden = app.ui.hidden_tools.clone();
                for (name, large, small) in groups(app.ui.ribbon_tab.min(TABS.len() - 1)) {
                    // A tool hidden in the Tool Sets palette is hidden here too.
                    let large: Vec<&Tool> = large.iter().filter(|t| !hidden.iter().any(|h| h == t.1)).collect();
                    let small: Vec<&Tool> = small.iter().filter(|t| !hidden.iter().any(|h| h == t.1)).collect();
                    eng::ribbon_group(ui, &look, crate::i18n::t(name), |ui| {
                        for tool in large {
                            let (icon_name, _) = crate::ndl_icons::name(tool.0);
                            let label = crate::i18n::t(tool.2);
                            if eng::ribbon_tool(ui, &look, icon_name, label, false).on_hover_text(label).clicked() {
                                picked = Some(tool.1);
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
                                            for tool in column {
                                                if small_button(ui, &look, tool).clicked() {
                                                    picked = Some(tool.1);
                                                }
                                            }
                                        });
                                    }
                                });
                            });
                        }
                    });
                }
            });
        },
    );
    let _ = Stroke::NONE;
    picked
}
