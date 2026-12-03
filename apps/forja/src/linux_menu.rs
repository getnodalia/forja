//! The Linux desktop's global menu: Forja's menus handed to the shared `nodalia-global-menu`
//! exporter, which puts them in the desktop's top bar (Nodalia's). The menus are the in-window
//! bar's (`menus::tree`); this file only maps them and hands the chosen commands back.
//!
//! A window on Wayland has no global id, so only a registrar that pairs a menu with its window by
//! process can show it: Nodalix's. With any other registrar, none, or one that goes away, the
//! menus stay in (or come back to) the window. Keys stay with the window: the shortcuts run as
//! they do without a global menu.

use forja_ui_egui::menus::{self, Entry};
use forja_ui_egui::{CadApp, i18n};
use nodalia_global_menu::{Action, Entry as Item, GlobalMenu as Exporter, Menu};
use zbus::blocking::Connection;

const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const NODALIX_MENU: &str = "space.unmade.GlobalMenu";
/// How often the menus' labels and enablement are read again.
const REFRESH_MS: f64 = 250.0;

/// A command's label and enablement for the exported menu.
type ItemFn<'a> = &'a dyn Fn(&str, &str, bool) -> (String, bool);

/// `entries` as the exporter's items; `item` translates a command's label and enablement.
fn items_of(entries: &[Entry], item: ItemFn<'_>, title: &dyn Fn(&str) -> String) -> Vec<Item> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Sub { label, children } => Item::Submenu(Menu::new(title(label), items_of(children, item, title))),
            Entry::Item { label, id, enabled, .. } => {
                let (label, enabled) = item(label, id, *enabled);
                Item::Action(Action::new(id.clone(), label).enabled(enabled))
            }
        })
        .collect()
}

/// `tree` as the exporter's menus. A menu or submenu with nothing in it is left out by the exporter.
fn menus_of(tree: &[(String, Vec<Entry>)], item: ItemFn<'_>, title: &dyn Fn(&str) -> String) -> Vec<Menu> {
    tree.iter().map(|(name, entries)| Menu::new(title(name), items_of(entries, item, title))).collect()
}

/// The menus for `app` now: translated labels and enablement. While a text field has the
/// keyboard the Edit commands it takes stay enabled, as in the macOS menu bar.
fn current_menus(app: &CadApp, ctx: &egui::Context) -> Vec<Menu> {
    let language = app.language();
    let typing = menus::text_field_window(ctx).is_some();
    let title = |label: &str| i18n::tr_menu(language, label).to_string();
    let item = |label: &str, id: &str, enabled: bool| (i18n::tr(language, label).to_string(), enabled || (typing && menus::edits_text(id)));
    menus_of(&menus::tree(app), &item, &title)
}

/// The exported menus, kept in step with the app from its frames.
pub struct GlobalMenu {
    exporter: Exporter,
    last_refresh: f64,
}

impl GlobalMenu {
    /// Runs the commands chosen in the top bar, tells the window whether to draw its own menus,
    /// and every [`REFRESH_MS`] sends the desktop the menus as they are now.
    pub fn poll(&mut self, app: &mut CadApp, ctx: &egui::Context) {
        for command in self.exporter.take() {
            menus::activate_native(app, ctx, &command);
            ctx.request_repaint();
        }
        let accepted = self.exporter.shown();
        app.global_menu = accepted;
        let now = forja_ui_egui::now_ms();
        if !accepted || now - self.last_refresh < REFRESH_MS {
            return;
        }
        self.last_refresh = now;
        // The shell hears of it only when something changed.
        self.exporter.update(&current_menus(app, ctx));
    }
}

/// Whether the registrar on the bus is Nodalix's, the one registrar that finds a Wayland
/// window's menu by its process.
fn nodalix_registrar(conn: &Connection) -> bool {
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else { return false };
    let owner = |name: &str| zbus::names::BusName::try_from(name).ok().and_then(|n| dbus.get_name_owner(n).ok()).map(|o| o.to_string());
    matches!((owner(REGISTRAR), owner(NODALIX_MENU)), (Some(r), Some(n)) if r == n)
}

/// Whether this session runs Nodalix's top bar, which shows a Wayland window's menus. `main`
/// asks before the window exists: on such a session Forja uses Wayland rather than XWayland, so
/// its menus can go to the bar.
pub fn nodalix_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && Connection::session().is_ok_and(|conn| nodalix_registrar(&conn))
}

/// Whether Forja's window is a Wayland one: winit picks Wayland when the session has it, unless
/// told otherwise (and `main` chooses X11 on its own where the menus can't go to a bar).
fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var("WINIT_UNIX_BACKEND").map_or(true, |b| b != "x11")
}

/// Export the menus and register them with the desktop's registrar, now and whenever a registrar
/// appears. `None` (the menus stay in the window) off Wayland, without a session bus, or when
/// `enabled` is false (`FORJA_NO_NATIVE_MENU`).
pub fn install(app: &CadApp, ctx: &egui::Context, enabled: bool) -> Option<GlobalMenu> {
    if !enabled || !on_wayland() {
        return None;
    }
    let wake = ctx.clone();
    let exporter = Exporter::start(&current_menus(app, ctx), move || wake.request_repaint());
    match &exporter {
        Some(_) => log::info!("global menu: exported"),
        None => log::info!("global menu: no session bus; the menus stay in the window"),
    }
    exporter.map(|exporter| GlobalMenu { exporter, last_refresh: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, id: &str, enabled: bool) -> Entry {
        Entry::Item { label: label.into(), id: id.into(), shortcut: None, enabled }
    }

    fn tree() -> Vec<(String, Vec<Entry>)> {
        vec![
            (
                "File".into(),
                vec![
                    item("New_Doc", "new", true),
                    Entry::Sub { label: "Recent".into(), children: vec![item("a", "open", true), item("Soon", "soon", false)] },
                ],
            ),
            ("Void".into(), Vec::new()),
        ]
    }

    #[test]
    fn menus_keep_their_structure_labels_and_enabled_states() {
        let out = menus_of(&tree(), &|label, _, enabled| (label.to_string(), enabled), &|l| l.to_string());
        assert_eq!(out.len(), 2, "empty ones are dropped by the exporter, not here");
        let file = &out[0].entries;
        assert!(matches!(file.first(), Some(Item::Action(a)) if a.id == "new" && a.label == "New_Doc" && a.enabled));
        let Some(Item::Submenu(recent)) = file.get(1) else { panic!("Recent is a submenu") };
        assert_eq!(recent.title, "Recent");
        assert!(matches!(recent.entries.get(1), Some(Item::Action(a)) if a.id == "soon" && !a.enabled));
    }

    #[test]
    fn translation_hooks_apply_to_titles_and_labels() {
        let out = menus_of(&tree(), &|label, _, enabled| (format!("t:{label}"), enabled), &|l| format!("T:{l}"));
        assert_eq!(out[0].title, "T:File");
        assert!(matches!(out[0].entries.first(), Some(Item::Action(a)) if a.label == "t:New_Doc"));
    }

    #[test]
    fn the_app_menus_export_with_civil_and_open_recent() {
        let mut app = CadApp::new(forja_engine::Session::empty(), forja_ui_egui::Services::default());
        app.ui.recent_files.push("/tmp/plan.dxf".into());
        let ctx = egui::Context::default();
        let out = current_menus(&app, &ctx);
        let top: Vec<&str> = out.iter().map(|m| m.title.as_str()).collect();
        for menu in ["File", "Draw", "Civil", "Help"] {
            assert!(top.contains(&menu), "{menu} is exported: {top:?}");
        }
        fn has_recent(entries: &[Item]) -> bool {
            entries.iter().any(|e| match e {
                Item::Action(a) => a.label == "plan.dxf" && a.id == "ui.recent.0",
                Item::Submenu(m) => has_recent(&m.entries),
                Item::Separator => false,
            })
        }
        assert!(out.iter().any(|m| has_recent(&m.entries)), "File ▸ Open Recent lists the recent file");
    }
}
