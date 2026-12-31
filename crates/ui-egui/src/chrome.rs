//! Window chrome: the title bar (with the drawing tabs), tool bar, status bar and the Start page.

use egui::{Rect, pos2, vec2};
use serde_json::json;

use crate::CadApp;
use crate::icons;
use crate::theme::Tokens;

pub mod annoscale;
pub mod modes;
pub mod ribbon;
pub mod ribbon_more;
pub mod status;

/// Height of the macOS integrated title row (#161). AppKit draws the traffic lights itself,
/// centred in the standard 28 pt title-bar band at the top of the window; moving them would take
/// AppKit calls (`unsafe`, which the workspace forbids). So the title row is that band, and what
/// it holds is centred on the same line as the lights.
#[cfg(test)]
const MAC_TITLE_BAR: f32 = 28.0;
/// The traffic lights as AppKit lays them out: button diameter, centre-to-centre pitch and the
/// first button's left edge (8–10 pt depending on the macOS version; the larger value keeps the
/// gap after them from shrinking).
#[cfg(test)]
const MAC_LIGHT: f32 = 12.0;
#[cfg(test)]
const MAC_LIGHT_PITCH: f32 = 20.0;
#[cfg(test)]
const MAC_LIGHTS_LEFT: f32 = 10.0;
/// Where title-row content may start to the right of the traffic lights: the end of the three
/// lights plus the same gap the lights keep from the top of the window.
const MAC_CONTENT_LEFT: f32 = nodalia_theme::titlebar::MAC_LIGHTS;

/// Whether Home (the Start page) is what the window shows.
pub(crate) fn on_home(app: &CadApp) -> bool {
    app.session.docs.is_empty() || app.ui.start_tab
}

/// The engineering suite's title bar (`nodalia_theme::engineering::title_bar`). It holds what Torno
/// and Vortia hold in the same places: Home (the Start page), the File menu, save/undo/redo, the
/// drawing tabs, the command search (Forja's command line), the menu with Preferences, Keyboard
/// Shortcuts and About, and the window controls.
pub fn title(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let height = nodalia_theme::engineering::layout::TITLE_BAR;
    egui::Panel::top("cc_title").exact_size(height).frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        let row = ui.max_rect();
        title_bar(app, ui, row);
    });
}

/// The Tool Bar: the mode selector and, beside it, the ribbon, each in an island as tall as the
/// other. Torno has the same row in the same place. Home has no drawing to act on, so it carries none.
pub fn toolbar(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.ui.show_toolbar || on_home(app) {
        return;
    }
    use nodalia_theme::engineering::{self as eng, layout::GAP, mode};
    egui::Panel::top("cc_toolbar").exact_size(ribbon::ISLAND_HEIGHT + GAP).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| {
        let row = ui.max_rect();
        let row = Rect::from_min_max(row.min + vec2(GAP, GAP), pos2(row.right() - GAP, row.bottom()));
        let look = eng::Look::new(crate::theme::ndl_palette());
        let entries = modes::entries();
        let current = modes::current(&app.ui).id;
        let selected = modes::MODES.iter().position(|m| m.id == current).unwrap_or_default();
        let at = Rect::from_min_size(row.min, vec2(mode::WIDTH, row.height()));
        let selector = mode::Selector { label: crate::i18n::t("Mode"), modes: &entries, selected };
        if let Some(i) = mode::island(ui, &look, at, &selector) {
            modes::open(&mut app.ui, i);
        }
        let mut picked = None;
        let row = row.with_min_x(at.right() + GAP);
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).id_salt("forja_ribbon_island"), |ui| {
            eng::island(&look).show(ui, |ui| {
                let inner = vec2(row.width() - ribbon::ISLAND_PAD.0, ribbon::HEIGHT);
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                picked = ribbon::show(app, ui);
            });
        });
        if let Some(command) = picked {
            app.start(command);
        }
    });
}

/// Ids of the two menus the title bar opens.
fn file_menu_id() -> egui::Id {
    egui::Id::unique("forja_title_file_menu")
}
fn app_menu_id() -> egui::Id {
    egui::Id::unique("forja_title_app_menu")
}

/// The menu (hamburger) entries, in NDL's order: Preferences, Keyboard Shortcuts, updates and About,
/// each with its icon.
pub(crate) const APP_MENU: &[(&str, &str, &str)] = &[
    ("options", "Preferences", "settings"),
    ("ui.shortcuts", "Keyboard Shortcuts...", "keyboard"),
    #[cfg(not(target_arch = "wasm32"))]
    ("ui.updates.check", "Check for Updates…", "refresh"),
    ("ui.dialog.about", "About Forja", "info"),
];

fn title_bar(app: &mut CadApp, ui: &mut egui::Ui, row: Rect) {
    use nodalia_theme::engineering::{self as eng, Document, TitleAction, TitleBar, TitleLabels};
    let look = eng::Look::new(crate::theme::ndl_palette());
    let docs: Vec<(String, bool)> =
        if app.ui.show_file_tabs { app.session.docs.iter().map(|d| (d.title.clone(), d.is_dirty())).collect() } else { Vec::new() };
    let documents: Vec<Document> = docs.iter().map(|(name, modified)| Document { name, modified: *modified }).collect();
    let active = (!app.ui.start_tab && !documents.is_empty()).then_some(app.session.active);
    // Controls at the left (the desktop's choice on Linux) lead the bar instead of ending it.
    let side = crate::ndl_window_chrome::side();
    let controls_left = app.ndl_window_chrome && side == nodalia_theme::titlebar::Side::Left;
    let controls_width = if app.ndl_window_chrome && !controls_left { crate::ndl_window_chrome::CONTROLS_WIDTH } else { 0.0 };
    let leading_width = if app.integrated_titlebar {
        MAC_CONTENT_LEFT - 8.0
    } else if controls_left {
        crate::ndl_window_chrome::CONTROLS_WIDTH
    } else {
        0.0
    };
    let app_icon = crate::about::icon(ui.ctx(), 24.0);
    let bar = TitleBar {
        app: "Forja",
        icon: app_icon.as_ref().map(egui::TextureHandle::id),
        documents: &documents,
        active,
        labels: TitleLabels {
            home: crate::tl!("Start"),
            file: crate::tl!("File"),
            save: crate::tl!("Save"),
            undo: crate::tl!("Undo"),
            redo: crate::tl!("Redo"),
            new_document: crate::tl!("New Drawing"),
            close_document: crate::tl!("Close"),
            search: crate::tl!("Type a command"),
            menu: crate::tl!("Menu"),
        },
        // Home has no drawing to save or undo.
        quick_access: if on_home(app) { &[] } else { &[TitleAction::Save, TitleAction::Undo, TitleAction::Redo] },
        controls_width,
        leading_width,
    };
    let moves_window = app.integrated_titlebar || app.ndl_window_chrome;
    let out = ui
        .scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
            let background = |ui: &mut egui::Ui, rect: Rect| {
                // The platform's window move (AppKit's drag loop on macOS) and double-click action.
                if moves_window {
                    nodalia_window::title_bar::empty_area(ui, rect.with_max_x(rect.right() - controls_width))
                } else {
                    ui.interact(rect, ui.scope_id().with("title_empty"), Sense::hover())
                }
            };
            #[cfg(not(target_arch = "wasm32"))]
            return eng::title_bar_trailing(ui, &look, &bar, background, |ui| crate::assistant::button(app, ui));
            #[cfg(target_arch = "wasm32")]
            eng::title_bar_with(ui, &look, &bar, background)
        })
        .inner;
    if app.ndl_window_chrome {
        crate::ndl_window_chrome::controls(ui, if controls_left || nodalia_caption::WANTED { row } else { out.controls }, side);
    }
    let anchor = |x: f32| pos2(x, row.bottom() - 4.0);
    match out.action {
        Some(TitleAction::Home) => app.ui.start_tab = true,
        Some(TitleAction::File) => {
            let x = ui.ctx().pointer_interact_pos().map_or(row.left(), |p| p.x - 20.0);
            ui.data_mut(|d| d.insert_temp(file_menu_id().with("at"), anchor(x)));
            egui::Popup::toggle_id(ui.ctx(), file_menu_id());
        }
        Some(TitleAction::Menu) => {
            let x = ui.ctx().pointer_interact_pos().map_or(row.right(), |p| p.x);
            ui.data_mut(|d| d.insert_temp(app_menu_id().with("at"), anchor(x)));
            egui::Popup::toggle_id(ui.ctx(), app_menu_id());
        }
        Some(TitleAction::Save) => app.start("qsave"),
        Some(TitleAction::Undo) => app.start("u"),
        Some(TitleAction::Redo) => app.start("redo"),
        Some(TitleAction::NewDocument) => {
            app.start("new");
            app.ui.start_tab = false;
        }
        Some(TitleAction::Document(i)) => {
            let _ = app.run("document.switch", json!({ "index": i }));
            app.ui.start_tab = false;
        }
        Some(TitleAction::CloseDocument(i)) => app.request_close(Some(i)),
        Some(TitleAction::Search) => app.cmd.expanded = true,
        None => {}
    }
    title_menus(app, ui);
}

/// The File menu (the menu bar's first menu) and the app menu, opened from the title bar.
fn title_menus(app: &mut CadApp, ui: &mut egui::Ui) {
    let mut clicked = None;
    let ctx = ui.ctx().clone();
    let at = |id: egui::Id| ctx.data(|d| d.get_temp::<egui::Pos2>(id.with("at"))).unwrap_or_default();
    let file = crate::menus::tree(app).into_iter().find(|(name, _)| name == "File");
    let look = crate::menus::look();
    let popup = |id: egui::Id| {
        nodalia_theme::engineering::menu::popup(
            egui::Popup::new(id, ctx.clone(), at(id), ui.layer_id()).kind(egui::PopupKind::Menu).open_memory(None),
            &look,
        )
    };
    popup(file_menu_id()).show(|ui| {
        ui.set_min_width(nodalia_theme::engineering::menu::metric::MIN_WIDTH);
        for e in file.iter().flat_map(|(_, entries)| entries) {
            crate::menus::entry_ui(ui, e, &mut clicked);
        }
    });
    popup(app_menu_id()).show(|ui| {
        ui.set_min_width(nodalia_theme::engineering::menu::metric::MIN_WIDTH);
        for (id, label, icon) in APP_MENU {
            let label_text = crate::i18n::t(label);
            let response = nodalia_theme::engineering::menu::item(ui, &look, &nodalia_theme::engineering::menu::Item::new(label_text).icon(icon));
            crate::control::record_widget(ui, &response, label, "button", None);
            if response.clicked() {
                clicked = Some((*id).to_string());
                ui.close();
            }
        }
    });
    if let Some(id) = clicked {
        crate::menus::activate(app, &id);
    }
}

/// A tab's name as NDL draws it. The current tab's name is meant to be in a heavier weight, but
/// egui's interface font has a single weight, so for now it is told apart by its colour and the
/// accent bar under it.
pub fn tab_label(p: &egui::Painter, pos: egui::Pos2, galley: std::sync::Arc<egui::Galley>, color: egui::Color32, _active: bool) {
    p.galley(pos, galley, color);
}

/// The status message on Home, where there is no status bar: a strip that lasts as long as it does.
pub fn home_message(app: &CadApp, ui: &mut egui::Ui) {
    let Some((message, left)) = live_message(app) else { return };
    ui.ctx().request_repaint_after(left);
    let t = Tokens::get();
    let frame = egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(12, 4));
    egui::Panel::bottom("cc_home_message").frame(frame).show(ui, |ui| {
        let text = egui::RichText::new(message).font(crate::theme::body()).color(t.warn);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// The status message still on show, and how long it has left.
fn live_message(app: &CadApp) -> Option<(&str, std::time::Duration)> {
    let (message, at) = app.status.as_ref()?;
    let left = 5000.0 - (crate::now_ms() - at);
    (left > 0.0).then(|| (message.as_str(), std::time::Duration::try_from_secs_f64(left / 1000.0).unwrap_or_default()))
}

/// The cursor's coordinates for the status bar: world point `c` read in the current UCS.
pub(crate) fn coordinate_text(app: &CadApp, c: forja_geom::Vec2) -> String {
    let c = app.session.ucs().from_world(c);
    let (lu, lp) = app.session.doc().map(|d| (d.header.i64("LUNITS", 2), d.header.i64("LUPREC", 4))).unwrap_or((2, 4));
    format!(
        "{}, {}, {}",
        forja_engine::units::format_distance(c.x, lu, lp),
        forja_engine::units::format_distance(c.y, lu, lp),
        forja_engine::units::format_distance(0.0, lu, lp)
    )
}

#[cfg(test)]
mod coordinate_tests {
    use super::*;
    use crate::Services;
    use forja_engine::Session;

    /// The readout follows the UCS: a point 5 along the rotated X axis reads as 5,0.
    #[test]
    fn the_readout_is_in_the_current_ucs() {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("ui.sample", json!({})).unwrap();
        let world = coordinate_text(&app, forja_geom::Vec2::new(3.0, 4.0));
        app.run("ucs", json!({"option": "origin", "at": [1, 1]})).unwrap();
        app.run("ucs", json!({"option": "z", "angle": 90})).unwrap();
        let in_ucs = coordinate_text(&app, forja_geom::Vec2::new(1.0, 6.0));
        assert_ne!(world, in_ucs);
        assert!(in_ucs.starts_with("5.0000, 0.0000") || in_ucs.starts_with("5, 0"), "{in_ucs}");
    }
}

/// How many recent drawings Home makes thumbnails for.
const RECENT_SHOWN: usize = 12;

/// The Start page (no drawing open, or the Start tab): the Engineering suite's Home, the same
/// view Torno and Vortia show (`nodalia_theme::engineering::home_look`, nodalia-design's
/// `docs/suites/engineering.md`).
pub fn start_page(app: &mut CadApp, ui: &mut egui::Ui) {
    use nodalia_theme::engineering::{self as eng, RecentDocument, StartCard};
    use nodalia_theme::office::{self, Entry, Nav};
    let look = eng::Look::new(crate::theme::ndl_palette());
    let home = eng::home_look(&look);
    let has_docs = !app.session.docs.is_empty();
    let nav = Nav {
        back: if has_docs { crate::tl!("Back to drawing") } else { "" },
        top: vec![Entry::item("home", crate::tl!("Home"), "home")],
        bottom: vec![Entry::item("open", crate::tl!("Open..."), "folder"), Entry::item("options", crate::tl!("Preferences"), "settings")],
        selected: Some("home"),
    };
    let cards = [
        StartCard { icon: "line", name: crate::tl!("Drawing (inches)"), detail: crate::tl!("Imperial units") },
        StartCard { icon: "dimension", name: crate::tl!("Drawing (mm)"), detail: crate::tl!("Metric units") },
        StartCard { icon: "layout", name: crate::tl!("Sample drawing"), detail: crate::tl!("A bracket with its layouts") },
    ];
    let names: Vec<(String, String, String)> = app
        .ui
        .recent_files
        .iter()
        .map(|path| {
            let dir = std::path::Path::new(path).parent().map(|d| d.display().to_string()).unwrap_or_default();
            (crate::menus::file_name(path).to_string(), dir, modified(path))
        })
        .collect();
    let ctx = ui.ctx().clone();
    let shots: Vec<Option<egui::TextureId>> = app.ui.recent_files.iter().take(RECENT_SHOWN).map(|path| app.home_thumbs.file(&ctx, path)).collect();
    let recents: Vec<RecentDocument> = names
        .iter()
        .zip(shots.iter().chain(std::iter::repeat(&None)))
        .map(|((name, folder, when), thumbnail)| RecentDocument { name, folder, when, icon: "line", thumbnail: *thumbnail })
        .collect();
    let icon = crate::about::icon(ui.ctx(), 52.0);
    let version = crate::tf!("Version {version}", version = env!("CARGO_PKG_VERSION"));
    let (mut card, mut recent, mut template) = (None, None, None);
    let picked = office::file_view(ui, &home, &nav, |ui| {
        eng::home_header(ui, &look, icon.as_ref().map(egui::TextureHandle::id), "Forja", &version);
        office::section(ui, &home, crate::tl!("New"), |ui| card = eng::start_cards(ui, &look, &cards));
        office::section(ui, &home, crate::tl!("Templates"), |ui| template = crate::home::template_gallery(ui, &look, &mut app.home_thumbs));
        office::section(ui, &home, crate::tl!("Recent"), |ui| {
            recent = eng::recent_documents(ui, &look, &recents, crate::tl!("There is nothing here yet. To get started, create or open a drawing."));
        });
    });
    if let Some(path) = recent.and_then(|i| app.ui.recent_files.get(i).cloned()) {
        app.open_path(std::path::Path::new(&path));
    }
    if let Some(t) = template {
        let _ = app.run("new", json!({ "template": format!("{}{}", forja_engine::templates::PREFIX, t.id) }));
        app.ui.start_tab = false;
    }
    match card {
        Some(0) => {
            app.start("new");
            app.ui.start_tab = false;
        }
        Some(1) => {
            let _ = app.run("new", json!({ "metric": true }));
            app.ui.start_tab = false;
        }
        Some(2) => app.start("ui.sample"),
        _ => {}
    }
    match picked.as_deref() {
        Some(office::BACK) => app.ui.start_tab = false,
        Some("open") => app.start("ui.open"),
        Some("options") => app.start("options"),
        _ => {}
    }
}

/// When a recent file last changed, in UTC like the recovery window ("" when it can't be read).
fn modified(path: &str) -> String {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| format!("{} UTC", crate::autosave::utc(d.as_secs())))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_title_content_clears_the_traffic_lights() {
        // The lights are centred in the row, and content keeps the same gap after them.
        let margin = (MAC_TITLE_BAR - MAC_LIGHT) / 2.0;
        let lights_end = MAC_LIGHTS_LEFT + 2.0 * MAC_LIGHT_PITCH + MAC_LIGHT;
        assert!(MAC_CONTENT_LEFT >= lights_end + margin);
    }
}
