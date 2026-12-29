//! The Options dialog. It reads the engine's settings and the interface state, and changes them
//! only through the OPTIONS JSON form (`app.run("options", …)`), so the dialog, scripts and the
//! control channel share one path. Changes apply at once.
//!
//! The pages are the engineering suite's: what changes how something looks is picked from
//! pictures, and the pages about the drawing area open with a sample that the drawing area's own
//! code paints. The open page is part of the dialog name (`"options:selection"`), so `ui.set` can
//! show any of them.

mod pictures;

use egui::{Color32, DragValue, RichText, Stroke, Ui, vec2};
use serde_json::{Map, Value, json};

use super::{CommandClick, IdleClick};
use crate::CadApp;
use crate::animation::AnimationPref;
use crate::canvas::{Subject, preview};
use crate::theme::{GridStrength, GridStyle, ThemePref, Tokens};
use nodalia_theme::engineering::preferences::pictures as pics;
use nodalia_theme::engineering::preferences::{self as prefs, Card, Cx};
use nodalia_theme::{Accent, Mode};

/// The pages: (id in the dialog name, label, icon).
pub(super) const TABS: &[(&str, &str, &str)] = &[
    ("display", "Display", "appearance"),
    ("preferences", "User Preferences", "user"),
    ("mouse", "Mouse", "select"),
    ("profiles", "Profiles", "users"),
    // The browser build has no assistant: no keychain and no sockets.
    #[cfg(not(target_arch = "wasm32"))]
    ("assistant", "Assistant", "sparkle"),
    ("canvas", "Drawing Area", "grid"),
    ("drafting", "Drafting", "osnap"),
    ("selection", "Selection", "select-objects"),
    ("effects", "Visual Effects", "marquee"),
    ("files", "Open and Save", "save"),
];

/// The sidebar group a page sits in, as Circuito and Ábaco group theirs: how the app looks and
/// behaves, then what the drawing work needs.
fn group(id: &str) -> &'static str {
    match id {
        "display" | "preferences" | "mouse" | "profiles" | "assistant" => crate::tl!("Interface"),
        _ => crate::tl!("Design"),
    }
}

/// The sentence under the title of a page.
fn about(id: &str) -> &'static str {
    match id {
        "display" => crate::tl!("The colours, the size and the movement of the whole window."),
        "preferences" => crate::tl!("The language and the limits that suit you."),
        "mouse" => crate::tl!("What the wheel and the right button do over the drawing."),
        "profiles" => crate::tl!("Your settings, kept for your account and ready to copy."),
        "assistant" => crate::tl!("Who answers in the chat, and whether your own agents may draw here."),
        "canvas" => crate::tl!("The colours, the grid and the cursor of the drawing. The sample follows the settings."),
        "drafting" => crate::tl!("How points are found and marked while you draw."),
        "selection" => crate::tl!("How objects are picked and how the picked ones look."),
        "effects" => crate::tl!("The areas you drag to select, and what lights up under the cursor."),
        _ => crate::tl!("The format of new drawings, automatic saves and backup copies."),
    }
}

/// What a page works with: the app as it is, and what the page asks to change.
struct Page<'a> {
    app: &'a CadApp,
    /// The OPTIONS JSON call that makes the changes.
    changes: Map<String, Value>,
    /// Commands to run with `{"on": …}`: what shows on the drawing is not an OPTIONS setting.
    toggles: Vec<(&'static str, bool)>,
    /// A command to start interactively.
    start: Option<&'static str>,
}

/// Show the Options dialog (`name` is `"options"` or `"options:<page>"`).
pub fn dialog(app: &mut CadApp, ctx: &egui::Context, name: &str, open: &mut bool) {
    let tab = name.strip_prefix("options:").and_then(|t| TABS.iter().find(|(id, ..)| *id == t)).map_or("display", |(id, ..)| *id);
    #[cfg(not(target_arch = "wasm32"))]
    let mut assistant = app.take_assistant();
    let mut page = Page { app, changes: Map::new(), toggles: Vec::new(), start: None };
    let mut next_tab = None;
    let mut close = false;
    let look = crate::menus::look();
    let room = ctx.content_rect().size();
    // One size for every page: only a small window makes it smaller.
    let width = (room.x - 80.0).clamp(560.0, 940.0);
    let height = (room.y - 210.0).clamp(280.0, 600.0);
    let frame = nodalia_theme::engineering::island(&look)
        .inner_margin(16)
        .stroke(Stroke::new(1.0, nodalia_theme::for_egui::color(look.palette.border_subtle)));
    let heading = nodalia_theme::engineering::about_look(&look);
    let response = crate::modal::instant(ctx, egui::Id::unique("cc_options")).frame(frame).show(ctx, |ui| {
        ui.set_width(width.min(room.x - 40.0));
        close = nodalia_theme::about::heading(ui, &heading, crate::tl!("Options"), egui::Id::NULL.with("forja.options.close")).closed;
        ui.add_space(6.0);
        let pages: Vec<prefs::Page> =
            TABS.iter().map(|(id, label, icon)| prefs::Page::new(id, crate::i18n::t(label), group(id)).icon(icon).about(about(id))).collect();
        let mut state = ui.data(|d| d.get_temp::<prefs::State>(egui::Id::NULL.with("forja_options_state"))).unwrap_or_default();
        if state.query.is_empty() {
            state.page = tab.to_owned();
        }
        let before = state.page.clone();
        let labels = prefs::Labels { search: crate::tl!("Search settings"), no_match: crate::tl!("No setting matches") };
        ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
            prefs::show(ui, &look, &pages, &mut state, &labels, |ui, cx, id| match id {
                "preferences" => page.preferences(ui, cx),
                "mouse" => page.mouse(ui, cx),
                "profiles" => page.profiles(ui, cx),
                "canvas" => page.canvas(ui, cx),
                "drafting" => page.drafting(ui, cx),
                "selection" => page.selection(ui, cx),
                "effects" => page.effects(ui, cx),
                "files" => page.files(ui, cx),
                #[cfg(not(target_arch = "wasm32"))]
                "assistant" => crate::assistant::preferences(assistant.as_mut(), ui, cx),
                _ => page.display(ui, cx),
            });
        });
        if state.page != before {
            next_tab = TABS.iter().find(|(id, ..)| *id == state.page).map(|(id, ..)| *id);
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with("forja_options_state"), state));
        ui.add_space(6.0);
        ui.label(RichText::new(crate::tl!("Changes apply at once and are kept for next time.")).small().color(Tokens::get().text_faint));
    });
    let Page { changes, toggles, start, .. } = page;
    #[cfg(not(target_arch = "wasm32"))]
    app.put_assistant(assistant);
    if close || response.should_close() {
        *open = false;
    }
    if let Some(t) = next_tab {
        app.ui.dialog = Some(format!("options:{t}"));
    }
    if !changes.is_empty() {
        let _ = app.run("options", Value::Object(changes));
    }
    for (id, on) in toggles {
        let _ = app.run(id, json!({ "on": on }));
    }
    if let Some(id) = start {
        app.start(id);
    }
}

// --- Rows ---------------------------------------------------------------------------------------

/// Name `response` by the label of its row, for a screen reader: the shared row draws its label
/// after the control, so the control cannot point at it.
fn named(response: egui::Response, label: &str) -> egui::Response {
    response.ctx.accesskit_node_builder(response.id, |node| node.set_label(label));
    response
}

/// A number, dragged or typed.
fn number<N: egui::emath::Numeric>(
    ui: &mut Ui,
    cx: &Cx,
    (label, hint): (&str, &str),
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    suffix: &str,
) -> bool {
    let field = |ui: &mut Ui| named(ui.add(DragValue::new(value).range(range).suffix(suffix)), label).changed();
    cx.row(ui, label.trim_end_matches(':'), hint, field).unwrap_or(false)
}

/// A size: a slider and its value.
fn size<N: egui::emath::Numeric>(
    ui: &mut Ui,
    cx: &Cx,
    (label, hint): (&str, &str),
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    suffix: &str,
) -> bool {
    let controls = |ui: &mut Ui| {
        // From the right edge: the value, then the slider before it.
        let field = named(ui.add(DragValue::new(value).range(range.clone()).max_decimals(0).suffix(suffix)), label).changed();
        ui.spacing_mut().slider_width = 180.0;
        let slider = named(crate::ndl_widgets::slider(ui, value, range, true), label).changed();
        field || slider
    };
    cx.row(ui, label.trim_end_matches(':'), hint, controls).unwrap_or(false)
}

/// A colour: the well, its hex value and a button back to the default. `Some(None)` is the default.
fn colour(ui: &mut Ui, cx: &Cx, (label, hint): (&str, &str), current: Option<Color32>, default: Color32) -> Option<Option<Color32>> {
    cx.row(ui, label, hint, |ui| {
        let shown = current.unwrap_or(default);
        let mut picked = None;
        if ui.add_enabled(current.is_some(), egui::Button::new(crate::tl!("Default"))).clicked() {
            picked = Some(None);
        }
        ui.monospace(super::hex(shown));
        let mut rgb = [shown.r(), shown.g(), shown.b()];
        if named(ui.color_edit_button_srgb(&mut rgb), label).changed() {
            picked = Some(Some(Color32::from_rgb(rgb[0], rgb[1], rgb[2])));
        }
        picked
    })
    .flatten()
}

/// The place of `value` in `values`; past the end when it is none of them, so no card is marked.
fn position<T: PartialEq>(values: &[T], value: &T) -> usize {
    values.iter().position(|v| v == value).unwrap_or(values.len())
}

/// Backgrounds to pick at a glance; any other colour goes in the row below them.
const BACKGROUNDS: [Option<Color32>; 6] = [
    None,
    Some(Color32::BLACK),
    Some(Color32::from_rgb(0x3a, 0x40, 0x49)),
    Some(Color32::from_rgb(0x14, 0x30, 0x4f)),
    Some(Color32::WHITE),
    Some(Color32::from_rgb(0xfb, 0xf6, 0xe6)),
];

const SCALES: [u16; 6] = [75, 100, 125, 150, 200, 300];

impl Page<'_> {
    fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.changes.insert(key.into(), value.into());
    }

    fn set_colour(&mut self, key: &str, picked: Option<Option<Color32>>) {
        if let Some(c) = picked {
            self.set(key, c.map_or(Value::Null, |c| json!(super::hex(c))));
        }
    }

    /// A switch for a system variable that is 0 or 1.
    fn flag(&mut self, ui: &mut Ui, cx: &Cx, (label, hint): (&str, &str), key: &str, mut on: bool) {
        if cx.switch(ui, label, hint, &mut on) {
            self.set(key, i32::from(on));
        }
    }

    fn sample(&self, ui: &mut Ui, cx: &Cx, subject: Subject) {
        cx.preview(ui, 190.0, |painter, rect| preview(self.app, painter, rect, subject));
    }

    // --- Interface ------------------------------------------------------------------------------

    fn display(&mut self, ui: &mut Ui, cx: &Cx) {
        cx.section(ui, crate::tl!("Window"), |ui| {
            let values = [ThemePref::Light, ThemePref::Dark, ThemePref::System];
            let (light, dark) = (pics::theme(Mode::Light, Accent::Forja), pics::theme(Mode::Dark, Accent::Forja));
            let system = pics::theme_system(Accent::Forja);
            let cards =
                [Card::new(crate::tl!("Light"), &light), Card::new(crate::tl!("Dark"), &dark), Card::new(crate::tl!("The system's"), &system)];
            let at = position(&values, &self.app.ui.theme);
            let picked = cx.cards(ui, crate::tl!("Interface theme"), crate::tl!("The drawing keeps its own background"), &cards, at);
            if let Some(t) = picked.and_then(|i| values.get(i)) {
                self.set("theme", t.as_str());
            }

            let drawn = SCALES.map(|n| pics::interface_size(f32::from(n) / 100.0));
            let names = SCALES.map(|n| format!("{n} %"));
            let cards: Vec<Card> = names.iter().zip(&drawn).map(|(name, picture)| Card::new(name, picture)).collect();
            let now = (self.app.options.interface_scale * 100.0).round() as u16;
            let picked = cx.cards(
                ui,
                crate::tl!("Interface scale"),
                crate::tl!("Menus, palettes, dialogs and the command line"),
                &cards,
                position(&SCALES, &now),
            );
            if let Some(n) = picked.and_then(|i| SCALES.get(i)) {
                self.set("interfaceScale", f64::from(*n) / 100.0);
            }

            let values = [AnimationPref::On, AnimationPref::Off, AnimationPref::System];
            let (moves, still) = (pics::motion(true), pics::motion(false));
            let cards = [
                Card::new(crate::tl!("On"), &moves),
                Card::new(crate::tl!("Off"), &still),
                Card::new(crate::tl!("The system's"), &pictures::motion_system),
            ];
            let at = position(&values, &self.app.ui.animations);
            let picked = cx.cards(ui, crate::tl!("Animation effects"), crate::tl!("Menus that fade in and smooth scrolling"), &cards, at);
            if let Some(a) = picked.and_then(|i| values.get(i)) {
                self.set("animations", a.as_str());
            }
        });
        // The web build installs no icon to choose.
        if nodalia_app_icon::installed(ui.ctx()) {
            let language = self.app.language();
            let title = nodalia_app_icon::texts(language).title;
            cx.block(ui, title, |ui| {
                let ink = nodalia_theme::for_egui::color(cx.look().palette.text_primary);
                let font = nodalia_theme::engineering::panel_title();
                ui.add_space(18.0);
                ui.label(egui::RichText::new(title).font(font).color(ink));
                ui.add_space(6.0);
                nodalia_app_icon::preferences(ui, language);
            });
        }
        cx.section(ui, crate::tl!("Command Line"), |ui| {
            let mut lines = self.app.ui.history_lines;
            let words = (crate::tl!("Command line history"), crate::tl!("Lines of earlier commands above the one you type"));
            if number(ui, cx, words, &mut lines, 0..=crate::cmdline::MAX_LINES, "") {
                self.set("historyLines", lines);
            }
        });
    }

    /// Interface language, the largest array and what happens when Forja starts.
    fn preferences(&mut self, ui: &mut Ui, cx: &Cx) {
        let label = crate::tl!("Interface language");
        let mut lang = self.app.ui.interface_language;
        cx.row(ui, label, "", |ui| {
            let combo = crate::ndl_widgets::combo("options_language").selected_text(lang.name()).show_ui(ui, |ui| {
                for p in crate::i18n::Preference::for_picker() {
                    ui.selectable_value(&mut lang, p, p.name());
                }
            });
            named(combo.response, label);
        });
        if lang != self.app.ui.interface_language {
            self.set("interfaceLanguage", lang.code());
        }
        let label = crate::tl!("Largest array");
        let mut max = self.app.session.settings.maxarray;
        let changed = cx.row(ui, label, crate::tl!("An array that would create more objects than this is refused."), |ui| {
            let suffix = format!(" {}", crate::tl!("objects"));
            named(ui.add(DragValue::new(&mut max).range(100..=10_000_000).speed(1000.0).suffix(suffix)), label).changed()
        });
        if changed == Some(true) {
            self.set("MAXARRAY", max);
        }
        cx.section(ui, crate::tl!("Start-up"), |ui| {
            let mut home = self.app.ui.start_on_home;
            let next = crate::tl!("Takes effect the next time Forja starts");
            if cx.switch(ui, crate::tl!("Open on the Start page instead of a new drawing"), next, &mut home) {
                self.set("startOnHome", home);
            }
            // The web build has no settings folder to keep the choice in, and shows no banner.
            if cfg!(not(target_arch = "wasm32")) {
                let mut banner = nodalia_splash::preference::enabled(forja_engine::settings_dir::current().as_deref());
                if cx.switch(ui, crate::tl!("Show the loading banner while Forja opens"), next, &mut banner) {
                    self.set("loadingBanner", banner);
                }
                if banner {
                    let texts = nodalia_splash::texts(self.app.language());
                    let stay = nodalia_splash::preference::stay(forja_engine::settings_dir::current().as_deref());
                    let names = nodalia_splash::preference::STAYS.map(|s| texts.stay_option(s));
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    let picked = cx.choice(ui, texts.stay, next, &names, position(&nodalia_splash::preference::STAYS, &stay));
                    if let Some(seconds) = picked.and_then(|i| nodalia_splash::preference::STAYS.get(i)) {
                        self.set("loadingBannerStay", *seconds);
                    }
                }
            }
        });
    }

    /// The wheel, and Right-Click Customization: the time-sensitive right-click and its duration,
    /// and what a right-click does in Default, Edit and Command modes.
    fn mouse(&mut self, ui: &mut Ui, cx: &Cx) {
        let o = &self.app.options;
        cx.section(ui, crate::tl!("Wheel"), |ui| {
            let cards = [Card::new(crate::tl!("Zooms in"), &pictures::wheel_in), Card::new(crate::tl!("Zooms out"), &pictures::wheel_out)];
            let picked = cx.cards(
                ui,
                crate::tl!("Zoom direction"),
                crate::tl!("What turning the wheel away from you does"),
                &cards,
                usize::from(o.wheel_reversed),
            );
            if let Some(i) = picked {
                self.set("wheelReversed", i == 1);
            }
            let mut zoom = self.app.session.settings.zoomfactor;
            let words = (crate::tl!("Mouse wheel zoom speed"), crate::tl!("How far one step of the wheel goes"));
            if size(ui, cx, words, &mut zoom, 3..=100, "") {
                self.set("ZOOMFACTOR", zoom);
            }
            let mut shown = self.app.ui.system_cursor;
            let words = (
                crate::tl!("Keep the system cursor visible over the drawing area"),
                crate::tl!("Screen magnifiers, screen readers and recorders follow the system cursor."),
            );
            if cx.switch(ui, words.0, words.1, &mut shown) {
                self.set("systemCursor", shown);
            }
        });
        cx.section(ui, crate::tl!("Right-Click Customization"), |ui| {
            let mut timed = o.time_sensitive_right_click;
            let words = (
                crate::tl!("Turn on time-sensitive right-click"),
                crate::tl!("While a command runs, a quick click is Enter and a longer click opens the shortcut menu."),
            );
            if cx.switch(ui, words.0, words.1, &mut timed) {
                self.set("timeSensitiveRightClick", timed);
            }
            if o.time_sensitive_right_click {
                let mut ms = o.right_click_hold_ms;
                let words = (crate::tl!("Longer click duration:"), crate::tl!("How long the button is held to open the menu"));
                if number(ui, cx, words, &mut ms, super::RIGHT_CLICK_DURATIONS, " ms") {
                    self.set("rightClickDuration", ms);
                }
            } else {
                let values = CommandClick::ALL;
                let cards = [
                    Card::new(crate::tl!("ENTER"), &pictures::enter_key),
                    Card::new(crate::tl!("Shortcut Menu"), &pictures::shortcut_menu),
                    Card::new(crate::tl!("Either"), &pictures::menu_or_enter).note(crate::tl!("Menu if there are options")),
                ];
                let at = position(&values, &o.right_click_command);
                let picked = cx.cards(ui, crate::tl!("Command Mode"), crate::tl!("While a command runs:"), &cards, at);
                if let Some(c) = picked.and_then(|i| values.get(i)) {
                    self.set("rightClickCommand", c.as_str());
                }
            }
            for (title, note, key, current) in [
                (crate::tl!("Default Mode"), crate::tl!("No objects selected and no command running:"), "rightClickDefault", o.right_click_default),
                (crate::tl!("Edit Mode"), crate::tl!("Objects selected and no command running:"), "rightClickEdit", o.right_click_edit),
            ] {
                let values = IdleClick::ALL;
                let cards = [
                    Card::new(crate::tl!("Repeat last command"), &pictures::repeat),
                    Card::new(crate::tl!("Shortcut Menu"), &pictures::shortcut_menu),
                ];
                let picked = cx.cards(ui, title, note, &cards, position(&values, &current));
                if let Some(c) = picked.and_then(|i| values.get(i)) {
                    self.set(key, c.as_str());
                }
            }
        });
    }

    fn profiles(&mut self, ui: &mut Ui, cx: &Cx) {
        let kept = crate::tl!(
            "Forja keeps these preferences, object snap modes and drafting toggles for your user account and restores them when it starts."
        );
        let label = crate::tl!("Copy as JSON");
        if cx.row(ui, label, kept, |ui| ui.button(label).clicked()) == Some(true) {
            ui.ctx().copy_text(serde_json::to_string_pretty(&super::report(self.app)).unwrap_or_default());
        }
        let label = crate::tl!("Reset to Defaults");
        if cx.row(ui, label, crate::tl!("Reset keeps the interface language."), |ui| ui.button(label).clicked()) == Some(true) {
            self.set("reset", true);
        }
    }

    // --- Design ---------------------------------------------------------------------------------

    fn canvas(&mut self, ui: &mut Ui, cx: &Cx) {
        self.sample(ui, cx, Subject::Area);
        let o = &self.app.options;
        let plain = Tokens::of(crate::theme::active());
        cx.section(ui, crate::tl!("Colours"), |ui| {
            let drawn = BACKGROUNDS.map(|c| pictures::background(c.unwrap_or(plain.canvas)));
            let names = [
                crate::tl!("The theme's"),
                crate::tl!("Black"),
                crate::tl!("Graphite"),
                crate::tl!("Blueprint"),
                crate::tl!("White"),
                crate::tl!("Cream"),
            ];
            let cards: Vec<Card> = names.iter().zip(&drawn).map(|(name, picture)| Card::new(name, picture)).collect();
            let hint = crate::tl!("The grid and the crosshair adapt to it");
            let picked = cx.cards(ui, crate::tl!("Model background"), hint, &cards, position(&BACKGROUNDS, &o.model_background));
            self.set_colour("modelBackground", picked.and_then(|i| BACKGROUNDS.get(i).copied()));
            let words = (crate::tl!("Another colour"), crate::tl!("For the background of the model"));
            self.set_colour("modelBackground", colour(ui, cx, words, o.model_background, plain.canvas));
            let words = (crate::tl!("Layout paper"), crate::tl!("Only on screen; it is not plotted"));
            self.set_colour("paperBackground", colour(ui, cx, words, o.paper_background, plain.paper));
        });
        cx.section(ui, crate::tl!("Crosshair"), |ui| {
            let values = [5.0, 25.0, 100.0];
            let drawn = values.map(pictures::crosshair);
            let cards = [
                Card::new(crate::tl!("Small"), &drawn[0]),
                Card::new(crate::tl!("Medium"), &drawn[1]),
                Card::new(crate::tl!("Edge to edge"), &drawn[2]),
            ];
            let mut length = self.app.session.settings.cursorsize;
            let hint = crate::tl!("As a share of the height of the drawing area");
            let picked = cx.cards(ui, crate::tl!("Crosshair size"), hint, &cards, position(&values, &length));
            if let Some(v) = picked.and_then(|i| values.get(i)) {
                self.set("CURSORSIZE", *v);
            }
            if size(ui, cx, (crate::tl!("Exact size"), ""), &mut length, 1.0..=100.0, " %") {
                self.set("CURSORSIZE", length);
            }
            let values = [1.0_f32, 2.0, 3.0];
            let drawn = values.map(pictures::crosshair_width);
            let cards =
                [Card::new(crate::tl!("Fine"), &drawn[0]), Card::new(crate::tl!("Medium"), &drawn[1]), Card::new(crate::tl!("Thick"), &drawn[2])];
            let hint = crate::tl!("Easier to follow on a big screen");
            let picked = cx.cards(ui, crate::tl!("Crosshair weight"), hint, &cards, position(&values, &o.crosshair_width));
            if let Some(v) = picked.and_then(|i| values.get(i)) {
                self.set("crosshairWidth", *v);
            }
            let words = (crate::tl!("Crosshair colour"), crate::tl!("By default it contrasts with what is under it"));
            let plain = o.model_background.map_or(plain, |bg| plain.with_model_background(bg));
            self.set_colour("crosshairColor", colour(ui, cx, words, o.crosshair_color, plain.crosshair));
        });
        cx.section(ui, crate::tl!("Grid"), |ui| {
            let values = GridStyle::ALL;
            let cards = [Card::new(crate::tl!("Lines"), &pictures::grid_lines), Card::new(crate::tl!("Dots"), &pictures::grid_dots)];
            let hint = crate::tl!("The isometric grid is always in lines");
            let picked = cx.cards(ui, crate::tl!("Grid style"), hint, &cards, position(&values, &o.grid_style));
            if let Some(v) = picked.and_then(|i| values.get(i)) {
                self.set("gridStyle", v.as_str());
            }
            let values = GridStrength::ALL;
            let drawn = values.map(pictures::grid_strength);
            let cards =
                [Card::new(crate::tl!("Faint"), &drawn[0]), Card::new(crate::tl!("Normal"), &drawn[1]), Card::new(crate::tl!("Strong"), &drawn[2])];
            let hint = crate::tl!("How much it stands out from the background");
            let picked = cx.cards(ui, crate::tl!("Grid contrast"), hint, &cards, position(&values, &o.grid_strength));
            if let Some(v) = picked.and_then(|i| values.get(i)) {
                self.set("gridStrength", v.as_str());
            }
            let mut major = self.app.session.settings.gridmajor;
            let suffix = format!(" {}", crate::tl!("lines"));
            if number(ui, cx, (crate::tl!("Major grid line every"), ""), &mut major, 1..=100, &suffix) {
                self.set("GRIDMAJOR", major);
            }
        });
        cx.section(ui, crate::tl!("On the drawing"), |ui| {
            let st = &self.app.ui;
            let tiles = [
                (Card::new(crate::tl!("ViewCube"), &pictures::view_cube), st.show_viewcube),
                (Card::new(crate::tl!("UCS Icon"), &pictures::ucs_icon), st.show_ucs_icon),
                (Card::new(crate::tl!("Command Line"), &pictures::command_line), st.show_command_line),
            ];
            let ids =
                [("ui.toggle.viewcube", st.show_viewcube), ("ui.toggle.ucsicon", st.show_ucs_icon), ("ui.toggle.cmdline", st.show_command_line)];
            let picked = cx.tiles(ui, crate::tl!("What is shown"), crate::tl!("Click one to show it or hide it"), &tiles);
            if let Some((id, on)) = picked.and_then(|i| ids.get(i)) {
                self.toggles.push((id, !on));
            }
            let words = (crate::tl!("Show lineweights"), crate::tl!("Draws each line with its own thickness"));
            self.flag(ui, cx, words, "LWDISPLAY", self.app.session.settings.lwdisplay);
        });
    }

    fn drafting(&mut self, ui: &mut Ui, cx: &Cx) {
        self.sample(ui, cx, Subject::Snap);
        let (o, st) = (&self.app.options, &self.app.session.settings);
        let plain = Tokens::of(crate::theme::active());
        cx.section(ui, crate::tl!("Object snap markers"), |ui| {
            let mut marker = o.snap_marker_size;
            let words = (crate::tl!("Object snap marker size"), crate::tl!("The mark on a point that was found"));
            if size(ui, cx, words, &mut marker, super::SNAP_MARKER_SIZES, "") {
                self.set("snapMarkerSize", marker);
            }
            let words = (crate::tl!("Marker colour"), crate::tl!("Also of the tracking paths"));
            self.set_colour("snapColor", colour(ui, cx, words, o.snap_color, plain.snap));
            let mut names = o.snap_names;
            let words = (crate::tl!("Show the name of the point"), crate::tl!("Endpoint, Midpoint, Center… beside the marker"));
            if cx.switch(ui, words.0, words.1, &mut names) {
                self.set("snapNames", names);
            }
            let mut aperture = st.aperture;
            let words = (
                crate::tl!("Object snap aperture"),
                crate::tl!("The aperture is how near the cursor must come to a point for an object snap to find it."),
            );
            if size(ui, cx, words, &mut aperture, 1.0..=50.0, " px") {
                self.set("APERTURE", aperture);
            }
            let words = (crate::tl!("Snap to hatches"), crate::tl!("Object snaps also find the lines of a hatch"));
            self.flag(ui, cx, words, "OSNAPHATCH", st.osnaphatch);
        });
        cx.section(ui, crate::tl!("While you draw"), |ui| {
            let words = (crate::tl!("Dynamic Input"), crate::tl!("Type lengths and angles beside the cursor"));
            let mut on = st.dynmode;
            if cx.switch(ui, words.0, words.1, &mut on) {
                self.set("DYNMODE", if on { 3 } else { 0 });
            }
            let label = crate::tl!("Drafting Settings...");
            let hint = crate::tl!("Snap, grid, polar tracking and Dynamic Input:");
            if cx.row(ui, crate::tl!("More drafting aids"), hint.trim_end_matches(':'), |ui| ui.button(label).clicked()) == Some(true) {
                self.start = Some("dsettings");
            }
        });
    }

    fn selection(&mut self, ui: &mut Ui, cx: &Cx) {
        self.sample(ui, cx, Subject::Selection);
        let (o, st) = (&self.app.options, &self.app.session.settings);
        let plain = Tokens::of(crate::theme::active());
        cx.section(ui, crate::tl!("Selection modes"), |ui| {
            let mut pickbox = st.pickbox;
            let words = (crate::tl!("Pickbox size"), crate::tl!("The square that must touch an object to pick it"));
            if size(ui, cx, words, &mut pickbox, 0.0..=50.0, " px") {
                self.set("PICKBOX", pickbox);
            }
            self.flag(ui, cx, (crate::tl!("Select objects first, then choose a command"), ""), "PICKFIRST", st.pickfirst);
            let mut shift_adds = !st.pickadd;
            if cx.switch(ui, crate::tl!("Hold Shift to add to the selection"), "", &mut shift_adds) {
                self.set("PICKADD", i32::from(!shift_adds));
            }
            let mut two_clicks = !st.pickdrag;
            let words = (crate::tl!("Select using two clicks only"), crate::tl!("Define each corner of the selection window with a separate click."));
            if cx.switch(ui, words.0, words.1, &mut two_clicks) {
                self.set("PICKDRAG", if two_clicks { 0 } else { 2 });
            }
            let mut grouping = st.pickstyle & 1 != 0;
            if cx.switch(ui, crate::tl!("Object grouping"), crate::tl!("Picking one object of a group picks them all"), &mut grouping) {
                self.set("PICKSTYLE", (st.pickstyle & !1) | u8::from(grouping));
            }
            self.flag(ui, cx, (crate::tl!("Show Quick Properties for selected objects"), ""), "QPMODE", st.qpmode);
            let words = (crate::tl!("Selection effect color"), crate::tl!("The outline of the selected objects"));
            self.set_colour("selectionColor", colour(ui, cx, words, o.selection_color, plain.selection));
        });
        cx.section(ui, crate::tl!("Grips"), |ui| {
            self.flag(ui, cx, (crate::tl!("Show grips"), crate::tl!("The handles that move and stretch an object")), "GRIPS", st.grips > 0);
            let mut grip = st.gripsize;
            if size(ui, cx, (crate::tl!("Grip size"), ""), &mut grip, 1.0..=20.0, " px") {
                self.set("GRIPSIZE", grip);
            }
            self.set_colour("gripColor", colour(ui, cx, (crate::tl!("Grip colour"), ""), o.grip_color, plain.grip));
            let mut limit = st.gripobjlimit;
            let words = (crate::tl!("Object selection limit for display of grips"), crate::tl!("With more objects than this, none shows its grips"));
            if number(ui, cx, words, &mut limit, 0..=32_767, "") {
                self.set("GRIPOBJLIMIT", limit);
            }
        });
    }

    /// The selection area (window and crossing fills) and what lights up under the cursor
    /// (SELECTIONPREVIEW, PREVIEWFILTER).
    fn effects(&mut self, ui: &mut Ui, cx: &Cx) {
        self.sample(ui, cx, Subject::Effects);
        let st = &self.app.session.settings;
        cx.section(ui, crate::tl!("Selection Area Effect"), |ui| {
            self.flag(
                ui,
                cx,
                (crate::tl!("Indicate selection area"), crate::tl!("Fills the area while you drag it")),
                "SELECTIONAREA",
                st.selectionarea,
            );
            for (label, hint, key, current) in [
                (crate::tl!("Window selection color:"), crate::tl!("Picks what is wholly inside"), "WINDOWAREACOLOR", st.windowareacolor),
                (crate::tl!("Crossing selection color:"), crate::tl!("Picks everything it touches"), "CROSSINGAREACOLOR", st.crossingareacolor),
            ] {
                if let Some(aci) = palette_colour(ui, cx, (label, hint), current) {
                    self.set(key, aci);
                }
            }
            let mut opacity = st.selectionareaopacity;
            if size(ui, cx, (crate::tl!("Selection area opacity:"), ""), &mut opacity, 0..=100, " %") {
                self.set("SELECTIONAREAOPACITY", opacity);
            }
        });
        cx.section(ui, crate::tl!("Selection preview"), |ui| {
            let (mut asking, mut idle) = (st.selectionpreview & 2 != 0, st.selectionpreview & 1 != 0);
            let hint = crate::tl!("Lights up the object under the cursor");
            let a = cx.switch(ui, crate::tl!("When a command is active"), hint, &mut asking);
            let b = cx.switch(ui, crate::tl!("When no command is active"), hint, &mut idle);
            if a || b {
                self.set("SELECTIONPREVIEW", u8::from(idle) | (u8::from(asking) << 1));
            }
        });
        cx.section(ui, crate::tl!("Selection Preview Filter"), |ui| {
            for (bit, label) in [
                (1u8, crate::tl!("Objects on locked layers")),
                (2, crate::tl!("Xrefs")),
                (4, crate::tl!("Tables")),
                (32, crate::tl!("Groups")),
                (8, crate::tl!("Multiline text")),
                (16, crate::tl!("Hatches")),
            ] {
                // PREVIEWFILTER holds what is left out; the switch says what lights up.
                let mut lit = st.previewfilter & bit == 0;
                if cx.switch(ui, label, "", &mut lit) {
                    self.set("PREVIEWFILTER", if lit { st.previewfilter & !bit } else { st.previewfilter | bit });
                }
            }
        });
    }

    fn files(&mut self, ui: &mut Ui, cx: &Cx) {
        let (ui_state, st) = (&self.app.ui, &self.app.session.settings);
        cx.section(ui, crate::tl!("New drawings"), |ui| {
            let values = crate::SaveFormat::ALL;
            let names = values.map(|f| match f {
                crate::SaveFormat::Dxf => crate::tl!("DXF"),
                crate::SaveFormat::Dwg => crate::tl!("DWG"),
            });
            let hint = crate::tl!("A drawing opened from a file keeps that file's format.");
            let picked = cx.choice(ui, crate::tl!("Save new drawings as"), hint, &names, position(&values, &ui_state.save_format));
            if let Some(f) = picked.and_then(|i| values.get(i)) {
                self.set("saveFormat", f.as_str());
            }

            let label = crate::tl!("Default save version");
            let current = crate::SaveVersion::parse(&ui_state.save_version).unwrap_or_default();
            let mut version = current;
            cx.row(ui, label, crate::tl!("For drawings with no file yet"), |ui| {
                let combo = crate::ndl_widgets::combo("options_save_version").selected_text(version.year()).show_ui(ui, |ui| {
                    for v in crate::SaveVersion::ALL {
                        ui.selectable_value(&mut version, v, v.year());
                    }
                });
                named(combo.response, label);
            });
            if version != current {
                self.set("saveVersion", version.year());
            }

            let cards =
                [Card::new(crate::tl!("Imperial (inches)"), &pictures::imperial), Card::new(crate::tl!("Metric (millimetres)"), &pictures::metric)];
            let hint = crate::tl!("New and the first drawing at startup use these units unless a default template is set (QNEWTEMPLATE).");
            let picked = cx.cards(ui, crate::tl!("Units of new drawings"), hint, &cards, usize::from(st.measureinit));
            if let Some(i) = picked {
                self.set("MEASUREINIT", i);
            }
        });
        cx.section(ui, crate::tl!("Safety copies"), |ui| {
            let mut minutes = forja_engine::autosave::savetime();
            let words = (crate::tl!("Automatic save every"), crate::tl!("0 minutes turns automatic save off"));
            if number(ui, cx, words, &mut minutes, 0..=forja_engine::autosave::MAX_SAVETIME, &format!(" {}", crate::tl!("min"))) {
                self.set("SAVETIME", minutes);
            }
            self.savefile(ui, cx);
            let words = (crate::tl!("Create backup copy with each save"), crate::tl!("The file before the last save, with the .bak extension"));
            self.flag(ui, cx, words, "ISAVEBAK", forja_engine::autosave::isavebak());
        });
        #[cfg(not(target_arch = "wasm32"))]
        cx.block(ui, "Nodalia Cloud", |ui| {
            nodalia_cloud_ui::preferences(ui, "forja", self.app.language());
        });
    }

    /// The folder of automatic saves, edited as text: it changes when the field loses focus.
    fn savefile(&mut self, ui: &mut Ui, cx: &Cx) {
        let label = crate::tl!("Automatic save file location");
        let id = egui::Id::unique("cc_options_savefilepath");
        let current = forja_engine::autosave::savefilepath();
        let mut path = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| current.clone());
        let done = cx.row(ui, label, "", |ui| {
            let field = egui::TextEdit::singleline(&mut path).frame(crate::theme::field()).desired_width(330.0);
            let r = named(ui.add(field), label);
            if r.changed() {
                ui.data_mut(|d| d.insert_temp(id, path.clone()));
            }
            r.lost_focus()
        });
        if done == Some(true) {
            ui.data_mut(|d| d.remove::<String>(id));
            if path.trim() != current {
                self.set("SAVEFILEPATH", path.trim());
            }
        }
    }
}

/// A colour of the drawing palette (ACI 1–255): a swatch and its number.
fn palette_colour(ui: &mut Ui, cx: &Cx, (label, hint): (&str, &str), current: u8) -> Option<u8> {
    let mut value = current;
    let changed = cx.row(ui, label.trim_end_matches(':'), hint, |ui| {
        let changed = named(ui.add(DragValue::new(&mut value).range(1..=255).prefix(format!("{} ", crate::tl!("Color")))), label).changed();
        let c = forja_color::aci_rgb(current);
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 5.0, Color32::from_rgb(c.0, c.1, c.2));
        changed
    });
    (changed == Some(true)).then_some(value)
}
