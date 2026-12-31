// SPDX-License-Identifier: MIT OR Apache-2.0
//! The page: what it lists and what a click does.

use egui::{Context, Painter, Rect, TextureHandle, TextureId, Ui};
use forja_engine::templates::{self, Builtin};
use nodalia_theme::engineering::Look;
use nodalia_theme::engineering::home::{self as page, Document, File, Nav, Start};
use nodalia_theme::icons;
use serde_json::json;

use super::{Thumbs, template_text};
use crate::CadApp;
use crate::chrome::modes;
use crate::theme::ndl_color;

/// How many recent drawings Home shows, each with its thumbnail.
const RECENT_SHOWN: usize = 8;

/// What Home keeps between frames.
#[derive(Default)]
pub struct Home {
    pub(super) thumbs: Thumbs,
    /// The frame Home was last shown in: one that does not follow it is Home opening again.
    shown: Option<u64>,
    /// The other apps of the suite. `None` keeps Home to Forja, as in tests.
    #[cfg(not(target_arch = "wasm32"))]
    suite: Option<nodalia_suite::others::Others>,
}

impl Home {
    /// List the other installed apps of the suite and their files, and tell them of Forja's.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_suite(&mut self, suite: nodalia_suite::others::Others) {
        self.suite = Some(suite);
    }

    /// A drawing was opened or saved: the other apps list it on their Home.
    pub(crate) fn note(&self, path: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.suite.is_some() {
            nodalia_suite::others::Others::note("forja", path.into(), now());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = path;
    }

    /// Once each frame Home is on screen.
    fn begin(&mut self, ctx: &Context) {
        let frame = ctx.cumulative_frame_nr();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(suite) = &mut self.suite {
            if self.shown.is_some_and(|last| last + 1 < frame) {
                suite.ask_again();
            }
            let wake = ctx.clone();
            suite.poll(move || wake.request_repaint());
        }
        self.shown = Some(frame);
    }
}

/// Seconds since 1970.
#[cfg(not(target_arch = "wasm32"))]
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A time a file has, as people say it, by the clock of this computer.
fn when(secs: u64, now: chrono::DateTime<chrono::Local>) -> String {
    let Some(at) = i64::try_from(secs).ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0)) else { return String::new() };
    let at = at.with_timezone(&now.timezone());
    let time = at.format("%H:%M").to_string();
    match (now.date_naive() - at.date_naive()).num_days() {
        0 => crate::tf!("Today, {time}", time = time),
        1 => crate::tf!("Yesterday, {time}", time = time),
        _ => at.format("%Y-%m-%d").to_string(),
    }
}

/// When a file last changed (empty when that can't be read).
fn modified(path: &str, now: chrono::DateTime<chrono::Local>) -> String {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| when(d.as_secs(), now))
        .unwrap_or_default()
}

/// The folder of `path`, short: the person's own folder is `~`.
fn folder(path: &std::path::Path) -> String {
    let Some(dir) = path.parent() else { return String::new() };
    let own = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(std::path::PathBuf::from);
    match own.as_deref().filter(|own| !own.as_os_str().is_empty()).and_then(|own| dir.strip_prefix(own).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => dir.display().to_string(),
    }
}

fn greeting(hour: u32) -> &'static str {
    match hour {
        5..12 => crate::tl!("Good morning"),
        12..20 => crate::tl!("Good afternoon"),
        _ => crate::tl!("Good evening"),
    }
}

/// The icon of another app of the suite.
#[cfg(not(target_arch = "wasm32"))]
fn app_icon(ctx: &Context, id: &str) -> Option<TextureId> {
    use nodalia_app_icon::{Style, apps};
    let art = match id {
        "torno" => &apps::TORNO,
        "vortia" => &apps::VORTIA,
        "abaco" => &apps::ABACO,
        "circuito" => &apps::CIRCUITO,
        "codigo" => &apps::CODIGO,
        _ => return None,
    };
    nodalia_app_icon::texture(ctx, art, Style::Face, 20.0).map(|icon| icon.id())
}

/// What was clicked.
enum Go {
    /// A new drawing in the mode with this id.
    New(&'static str),
    Sample,
    Template(&'static Builtin),
    Recent(usize),
    #[cfg(not(target_arch = "wasm32"))]
    SuiteFile(usize),
}

/// Home (no drawing open, or the Start tab).
pub fn show(app: &mut CadApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let look = Look::new(crate::theme::ndl_palette());
    app.home.begin(&ctx);

    let item = |id, label, icon| Nav::Item { id, label, icon, count: "" };
    let mut nav = Vec::new();
    if !app.session.docs.is_empty() {
        nav.push(item("back", crate::tl!("Back to drawing"), "arrow-left"));
    }
    nav.push(item("home", crate::tl!("Home"), "home"));
    nav.push(item("open", crate::tl!("Open..."), "folder"));
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(found) = app.home.suite.as_ref().map(|s| s.found()).filter(|f| !f.apps.is_empty()) {
        nav.push(Nav::Heading(crate::tl!("Engineering")));
        nav.extend(found.apps.iter().map(|(other, _)| Nav::App { id: other.id, name: other.name, icon: app_icon(&ctx, other.id) }));
    }
    let foot = [
        item("options", crate::tl!("Preferences"), "settings"),
        item("shortcuts", crate::tl!("Keyboard Shortcuts..."), "keyboard"),
        item("about", crate::tl!("About Forja"), "info"),
    ];

    let (mut go, mut inches, mut rows) = (None, !app.session.settings.measureinit, app.ui.recent_rows);
    let picked = page::show(
        ui,
        &look,
        &nav,
        &foot,
        Some("home"),
        |_, _| {},
        |ui| {
            let now = chrono::Local::now();
            page::greeting(ui, &look, greeting(chrono::Timelike::hour(&now)), crate::tl!("Start a drawing or pick up where you left off."));
            go = starts(ui, &look, &mut inches);
            go = recents(app, ui, &look, &mut rows, now).or(go.take());
            go = gallery(app, ui, &look).or(go.take());
            #[cfg(not(target_arch = "wasm32"))]
            {
                go = suite_files(app, ui, &look, now).or(go.take());
            }
        },
    );
    // The switch is the setting Preferences has for new drawings.
    if inches == app.session.settings.measureinit {
        let _ = app.run("options", json!({ "MEASUREINIT": u8::from(!inches) }));
    }
    app.ui.recent_rows = rows;
    match go {
        Some(Go::New(mode)) => {
            let _ = app.run("new", json!({ "metric": !inches }));
            modes::open(&mut app.ui, mode);
            app.ui.start_tab = false;
        }
        Some(Go::Sample) => app.start("ui.sample"),
        Some(Go::Template(t)) => {
            let _ = app.run("new", json!({ "template": format!("{}{}", templates::PREFIX, t.id) }));
            app.ui.start_tab = false;
        }
        Some(Go::Recent(i)) => {
            if let Some(path) = app.ui.recent_files.get(i).cloned() {
                app.open_path(std::path::Path::new(&path));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some(Go::SuiteFile(i)) => {
            if let Some(Err(e)) = app.home.suite.as_ref().map(|s| s.open_file(i)) {
                app.set_status(e);
            }
        }
        None => {}
    }
    match picked.as_deref() {
        Some("back") => app.ui.start_tab = false,
        Some("open") => app.start("ui.open"),
        Some("options") => app.start("options"),
        Some("shortcuts") => app.start("ui.shortcuts"),
        Some("about") => app.start("ui.dialog.about"),
        #[cfg(not(target_arch = "wasm32"))]
        Some(id) => {
            let opened = app.home.suite.as_ref().and_then(|s| Some(s.open(s.found().apps.iter().position(|(a, _)| a.id == id)?)));
            if let Some(Err(e)) = opened {
                app.set_status(e);
            }
        }
        _ => {}
    }
}

/// The work a new drawing opens on, one card for each mode, and the sample.
fn starts(ui: &mut Ui, look: &Look, inches: &mut bool) -> Option<Go> {
    let (ink, accent) = (ndl_color(look.palette.text_primary), ndl_color(look.palette.accent_default));
    let art = |name: &'static str| {
        move |p: &Painter, at: Rect| {
            if let Some(drawing) = icons::suite::get(name) {
                icons::suite::paint_color_drawing(p, at, drawing, ink, accent);
            }
        }
    };
    let arts: Vec<_> = modes::offered().iter().map(|m| m.icon).chain(["module-drawing"]).map(art).collect();
    let words = modes::offered().iter().map(|m| (crate::i18n::t(m.name), crate::i18n::t(m.line)));
    let words = words.chain([(crate::tl!("Sample drawing"), crate::tl!("A bracket with its layouts"))]);
    let list: Vec<Start> = arts.iter().zip(words).map(|(art, (name, detail))| Start { art, name, detail }).collect();
    let mut units = None;
    let picked = page::section(
        ui,
        look,
        crate::tl!("New"),
        |ui| {
            let choices = [("mm", "mm"), ("in", "in")];
            units = page::switch(ui, look, if *inches { "in" } else { "mm" }, &choices, |_, _| {});
        },
        |ui| page::starts(ui, look, &list, |_, _| {}),
    );
    if let Some(units) = units {
        *inches = units == "in";
    }
    picked.map(|i| modes::offered().get(i).map_or(Go::Sample, |mode| Go::New(mode.id)))
}

/// The drawings opened last. Nothing at all before there is one: the page starts with what can be
/// done, not with an empty place.
fn recents(app: &mut CadApp, ui: &mut Ui, look: &Look, rows: &mut bool, now: chrono::DateTime<chrono::Local>) -> Option<Go> {
    if app.ui.recent_files.is_empty() {
        return None;
    }
    let ctx = ui.ctx().clone();
    let paths: Vec<String> = app.ui.recent_files.iter().take(RECENT_SHOWN).cloned().collect();
    let faces: Vec<(String, String, String)> =
        paths.iter().map(|p| (crate::menus::file_name(p), folder(std::path::Path::new(p)), modified(p, now))).collect();
    let mut view = None;
    let own = crate::about::icon(&ctx, 20.0).as_ref().map(TextureHandle::id);
    let picked = page::section(
        ui,
        look,
        crate::tl!("Recent"),
        |ui| {
            let choices = [("grid", crate::tl!("Grid")), ("list", crate::tl!("List"))];
            view = page::switch(ui, look, if *rows { "list" } else { "grid" }, &choices, |_, _| {});
        },
        |ui| {
            if *rows {
                let list: Vec<File> = faces.iter().map(|(name, place, when)| File { app: own, name, place, when, note: "" }).collect();
                return page::files(ui, look, &list, |_, _| {});
            }
            let details: Vec<String> =
                faces.iter().map(|(_, place, when)| if when.is_empty() { place.clone() } else { format!("{when} \u{b7} {place}") }).collect();
            let list: Vec<Document> = paths
                .iter()
                .zip(&faces)
                .zip(&details)
                .map(|((path, (name, ..)), detail)| Document { name, detail, picture: app.home.thumbs.file(&ctx, path), icon: "line", app: own })
                .collect();
            page::documents(ui, look, &list, |_, _| {})
        },
    );
    if let Some(view) = view {
        *rows = view == "list";
    }
    picked.map(Go::Recent)
}

/// The built-in templates, each with the drawing it opens.
fn gallery(app: &mut CadApp, ui: &mut Ui, look: &Look) -> Option<Go> {
    let ctx = ui.ctx().clone();
    let list: Vec<Document> = templates::BUILTIN
        .iter()
        .map(|t| {
            let (name, detail) = template_text(t.id);
            Document { name, detail, picture: app.home.thumbs.template(&ctx, t), icon: t.icon, app: None }
        })
        .collect();
    let picked = page::section(ui, look, crate::tl!("Templates"), |_| {}, |ui| page::documents(ui, look, &list, |_, _| {}));
    picked.and_then(|i| templates::BUILTIN.get(i)).map(Go::Template)
}

/// What the other apps of the suite opened last.
#[cfg(not(target_arch = "wasm32"))]
fn suite_files(app: &CadApp, ui: &mut Ui, look: &Look, now: chrono::DateTime<chrono::Local>) -> Option<Go> {
    let files = &app.home.suite.as_ref()?.found().files;
    if files.is_empty() {
        return None;
    }
    let ctx = ui.ctx().clone();
    let faces: Vec<(String, String, String)> =
        files.iter().map(|f| (f.path.file_name().unwrap_or_default().to_string_lossy().into_owned(), folder(&f.path), when(f.at, now))).collect();
    let list: Vec<File> = files
        .iter()
        .zip(&faces)
        .map(|(f, (name, place, when))| File { app: app_icon(&ctx, f.app.id), name, place, when, note: f.app.name })
        .collect();
    page::section(ui, look, crate::tl!("From the Engineering suite"), |_| {}, |ui| page::files(ui, look, &list, |_, _| {})).map(Go::SuiteFile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn times_are_said_as_people_say_them() {
        let now = chrono::Local.with_ymd_and_hms(2026, 12, 31, 0, 30, 0).unwrap();
        let ago = |minutes: i64| when(u64::try_from(now.timestamp() - minutes * 60).unwrap(), now);
        assert_eq!(ago(20), "Today, 00:10");
        assert_eq!(ago(40), "Yesterday, 23:50");
        assert_eq!(ago(60 * 24 * 3), "2026-12-28");
        assert_eq!(when(u64::MAX, now), "");
    }

    #[test]
    fn the_greeting_follows_the_hour() {
        assert_eq!(
            [4, 5, 11, 12, 19, 20].map(greeting),
            ["Good evening", "Good morning", "Good morning", "Good afternoon", "Good afternoon", "Good evening"]
        );
    }

    #[test]
    fn every_start_and_every_app_has_its_drawing() {
        for name in modes::offered().iter().map(|m| m.icon).chain(["module-drawing"]) {
            assert!(icons::suite::get(name).is_some(), "{name}");
        }
        let ctx = Context::default();
        for other in nodalia_suite::ENGINEERING.iter().filter(|a| a.id != "forja") {
            assert!(app_icon(&ctx, other.id).is_some(), "{}", other.name);
        }
    }
}
