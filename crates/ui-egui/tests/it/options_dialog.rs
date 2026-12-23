//! OPTIONS: the dialog opens only when typed or chosen from the menu; the JSON form reads and sets
//! the preferences; the user profile survives a restart (`profile_json` → `load_profile`).

use egui::Color32;
use forja_engine::Session;
use forja_ui_egui::theme::Tokens;
use forja_ui_egui::{CadApp, Services, menus, options};
use serde_json::{Value, json};

fn app() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn painted_text(shapes: &[egui::epaint::ClippedShape]) -> String {
    fn collect(shape: &egui::Shape, text: &mut String) {
        match shape {
            egui::Shape::Text(s) => {
                text.push_str(s.galley.text());
                text.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, text)),
            _ => {}
        }
    }
    let mut text = String::new();
    shapes.iter().for_each(|s| collect(&s.shape, &mut text));
    text
}

/// Two frames (windows fade in), returning the painted text of the last.
fn render(app: &mut CadApp, ctx: &egui::Context) -> String {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))), ..Default::default() };
    let mut text = String::new();
    for _ in 0..2 {
        app.logic(ctx);
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        text = painted_text(&output.shapes);
        output.textures_delta.clear();
    }
    text
}

#[test]
fn typed_and_menu_open_the_dialog_json_never_does() {
    let mut a = app();
    menus::activate(&mut a, "options");
    assert_eq!(a.ui.dialog.as_deref(), Some("options"));
    for typed in ["OPTIONS", "op", "Preferences"] {
        a.ui.dialog = None;
        a.cmdline(typed);
        assert_eq!(a.ui.dialog.as_deref(), Some("options"), "{typed}");
    }
    a.ui.dialog = None;
    let all = a.run("options", json!({})).unwrap();
    assert!(a.ui.dialog.is_none(), "JSON calls never open dialogs");
    for key in ["theme", "saveFormat", "systemCursor", "modelBackground", "paperBackground", "snapMarkerSize", "OSMODE", "PICKBOX", "CURSORSIZE"] {
        assert!(all.get(key).is_some(), "{key} is reported");
    }
    a.cmdline(r#"options {"PICKBOX": 4}"#);
    assert!(a.ui.dialog.is_none());
    assert_eq!(a.session.settings.pickbox, 4.0);
    // Tools ▸ Options… is in the menu.
    let tools = menus::tree(&a).into_iter().find(|(m, _)| m == "Tools").map(|(_, e)| e).unwrap_or_default();
    assert!(tools.iter().any(|e| matches!(e, menus::Entry::Item { id, .. } if id == "options")));
}

#[test]
fn json_form_sets_interface_and_engine_preferences_all_or_nothing() {
    let mut a = app();
    let r = a
        .run(
            "options",
            json!({"theme": "light", "modelBackground": "#FFFFFF", "snapMarkerSize": 15, "systemCursor": true, "GRIPSIZE": 8, "PICKADD": 0}),
        )
        .unwrap();
    assert_eq!(r["theme"], "light");
    assert_eq!(r["modelBackground"], "#ffffff");
    assert_eq!(r["snapMarkerSize"], json!(15.0));
    assert_eq!(r["GRIPSIZE"], json!(8.0));
    assert_eq!(r["PICKADD"], json!(0));
    assert!(a.ui.system_cursor);

    // A bad interface value or engine name changes nothing.
    let before = a.run("options", json!({})).unwrap();
    for bad in [
        json!({"theme": "sepia", "PICKBOX": 9}),
        json!({"modelBackground": "#12345", "PICKBOX": 9}),
        json!({"modelBackground": 7}),
        json!({"snapMarkerSize": 400}),
        json!({"snapMarkerSize": f64::NAN}),
        json!({"historyLines": 99}),
        json!({"saveFormat": "dxf", "LUNITS": 4}),
        json!({"systemCursor": false, "PICKBOX": "big"}),
        json!("options"),
    ] {
        assert!(a.run("options", bad.clone()).is_err(), "{bad}");
        assert_eq!(a.run("options", json!({})).unwrap(), before, "{bad} changed nothing");
    }

    // null puts a colour back to the default; reset restores everything but the language.
    a.run("options", json!({"modelBackground": null, "interfaceLanguage": "uk"})).unwrap();
    assert_eq!(a.options.model_background, None);
    let r = a.run("options", json!({"reset": true})).unwrap();
    assert_eq!((r["theme"].clone(), r["GRIPSIZE"].clone(), r["snapMarkerSize"].clone()), (json!("dark"), json!(5.0), json!(11.0)));
    assert_eq!(r["interfaceLanguage"], "uk");
}

#[test]
fn forja_opens_on_the_start_page_unless_preferences_ask_for_a_drawing() {
    let mut a = app();
    assert!(a.ui.start_on_home, "the Start page is the default");
    assert_eq!(a.run("options", json!({})).unwrap()["startOnHome"], json!(true));
    let r = a.run("options", json!({"startOnHome": false})).unwrap();
    assert_eq!(r["startOnHome"], json!(false));
    // The choice is kept with the other interface preferences and read back at the next start.
    let mut b = app();
    b.load_prefs(&a.prefs_json());
    assert!(!b.ui.start_on_home);
    // A prefs file from before this setting leaves the default.
    let mut c = app();
    c.load_prefs(r#"{"theme":"light"}"#);
    assert!(c.ui.start_on_home);
    for bad in [
        json!({"startOnHome": "no"}),
        json!({"startOnHome": 0}),
        json!({"loadingBanner": "off"}),
        json!({"loadingBanner": null}),
        json!({"loadingBannerStay": 4}),
        json!({"loadingBannerStay": -1}),
    ] {
        assert!(a.run("options", bad.clone()).is_err(), "{bad}");
    }
    assert!(!a.ui.start_on_home, "a refused value changes nothing");
    // Reset goes back to the Start page.
    assert_eq!(a.run("options", json!({"reset": true})).unwrap()["startOnHome"], json!(true));
}

#[test]
fn profile_survives_a_restart_and_keeps_the_prefs_format() {
    let mut a = app();
    let prefs = a.prefs_json();
    a.run(
        "options",
        json!({"OSMODE": 7, "ORTHOMODE": 1, "AUTOSNAP": 37, "POLARANG": 45, "SNAPMODE": 1, "SNAPUNIT": [2, 2], "GRIDUNIT": [5, 5],
               "DYNMODE": 0, "DYNPIFORMAT": 1, "DYNPICOORDS": 1, "PICKBOX": 6, "APERTURE": 14, "GRIPSIZE": 9, "CURSORSIZE": 100,
               "PICKFIRST": 0, "PICKADD": 0, "QPMODE": 1, "systemCursor": true, "modelBackground": "#000000",
               "paperBackground": "#f0f0e8", "snapMarkerSize": 21}),
    )
    .unwrap();
    assert_eq!(a.prefs_json(), prefs, "the interface prefs keep their own key and format");
    let saved = a.profile_json();

    let mut b = app();
    b.load_profile(&saved);
    let (ra, rb) = (a.run("options", json!({})).unwrap(), b.run("options", json!({})).unwrap());
    assert_eq!(ra, rb);
    assert_eq!(rb["POLARANG"], json!(45.0));
    assert!(!b.session.settings.polarmode, "AUTOSNAP 37 is polar tracking off");
    assert!(b.ui.system_cursor);
}

#[test]
fn hostile_saved_profiles_are_ignored() {
    let defaults = app().run("options", json!({})).unwrap();
    for bad in [
        "".to_string(),
        "not json".into(),
        "[]".into(),
        r#"{"sysvars": "PICKBOX"}"#.into(),
        r#"{"sysvars": {"PICKBOX": "x", "LUNITS": 4, "FONTALT": "evil.ttf"}, "modelBackground": "red", "snapMarkerSize": -1}"#.into(),
        format!(r#"{{"sysvars": {{"PICKBOX": 5}}, "pad": "{}"}}"#, "x".repeat(options::MAX_PROFILE_BYTES)),
    ] {
        let mut b = app();
        b.load_profile(&bad);
        assert_eq!(b.run("options", json!({})).unwrap(), defaults, "{}", bad.get(..60).unwrap_or(&bad));
    }
}

#[test]
fn model_background_reaches_the_drawing_area_tokens() {
    let mut a = app();
    let ctx = egui::Context::default();
    let frame = |a: &mut CadApp| {
        let mut out = ctx.run_ui(Default::default(), |ui| a.ui(ui));
        out.textures_delta.clear();
    };
    frame(&mut a);
    assert_eq!(Tokens::get().canvas, Tokens::DARK.canvas);
    a.run("options", json!({"modelBackground": "#ffffff", "paperBackground": "#202020"})).unwrap();
    frame(&mut a);
    let t = Tokens::get();
    assert_eq!(t.canvas, Color32::WHITE);
    assert_eq!(t.paper, Color32::from_gray(0x20));
    assert!(forja_ui_egui::theme::luminance(t.crosshair) < 0.5, "a dark crosshair on a white background");
    assert_ne!(t.grid_minor, Tokens::DARK.grid_minor);
    assert_eq!(t.chrome, Tokens::DARK.chrome, "the interface keeps its theme");
    a.run("options", json!({"reset": true})).unwrap();
    frame(&mut a);
    assert_eq!(Tokens::get(), Tokens::DARK);
}

#[test]
fn every_tab_renders() {
    let mut a = app();
    let ctx = egui::Context::default();
    for (tab, label) in [
        ("display", "Interface scale"),
        ("canvas", "Model background"),
        ("mouse", "Mouse wheel zoom speed"),
        ("effects", "Indicate selection area"),
        ("files", "Save new drawings as"),
        ("drafting", "Object snap aperture"),
        ("selection", "Pickbox size"),
        ("preferences", "Interface language"),
        ("profiles", "Reset to Defaults"),
    ] {
        a.ui.dialog = Some(format!("options:{tab}"));
        let text = render(&mut a, &ctx);
        assert!(text.contains(label), "{tab}: {text}");
        assert!(text.contains("User Preferences"), "the tab row shows");
    }
    // Unknown tabs show the first one.
    a.ui.dialog = Some("options:nope".into());
    assert!(render(&mut a, &ctx).contains("Interface scale"));
    assert_eq!(options::PROFILE_KEY, "forja.profile");
    let _: Value = serde_json::from_str(&a.profile_json()).unwrap();
}

#[test]
fn selection_highlight_settings_set_save_and_show_in_the_selection_tab() {
    let mut a = app();
    let r = a.run("options", json!({"selectionColor": "#FF8000", "SELECTIONEFFECT": 0, "SELECTIONPREVIEW": 1, "PREVIEWEFFECT": 1})).unwrap();
    assert_eq!((r["selectionColor"].clone(), r["SELECTIONEFFECT"].clone(), r["PREVIEWEFFECT"].clone()), (json!("#ff8000"), json!(0), json!(1)));
    // The colour reaches the drawing area's palette.
    forja_ui_egui::theme::set_canvas(a.options.canvas());
    assert_eq!(Tokens::get().selection, Color32::from_rgb(0xff, 0x80, 0x00));
    for bad in [json!({"selectionColor": "orange"}), json!({"SELECTIONEFFECT": 3}), json!({"SELECTIONPREVIEW": 9})] {
        assert!(a.run("options", bad.clone()).is_err(), "{bad}");
    }

    let mut b = app();
    b.load_profile(&a.profile_json());
    assert_eq!(b.options.selection_color, Some(Color32::from_rgb(0xff, 0x80, 0x00)));
    assert_eq!((b.session.settings.selectioneffect, b.session.settings.selectionpreview, b.session.settings.previeweffect), (0, 1, 1));
    a.run("options", json!({"selectionColor": null})).unwrap();
    assert_eq!(a.options.selection_color, None);
    forja_ui_egui::theme::set_canvas(forja_ui_egui::theme::Canvas::default());

    // The Selection page has what AutoCAD's tab has.
    let ctx = egui::Context::default();
    a.cmdline("options");
    a.ui.dialog = Some("options:selection".into());
    let text = render(&mut a, &ctx);
    for label in ["Selection modes", "Pickbox size", "Select using two clicks only", "Object grouping"] {
        assert!(text.contains(label), "{label} missing from:\n{text}");
    }
    // The rest is further down the page: the search brings it up.
    for (query, labels) in [
        ("effect", &["Selection effect color"][..]),
        ("grip", &["Grips", "Show grips", "Grip size", "Object selection limit for display of grips"][..]),
    ] {
        search(&mut a, &ctx, query);
        let text = render(&mut a, &ctx);
        for label in labels {
            assert!(text.contains(label), "{label} missing from:\n{text}");
        }
    }
    // HIGHLIGHT, SELECTIONEFFECT and PREVIEWEFFECT are typed, not offered (as in AutoCAD), so
    // the highlight can't be switched off or changed by accident.
    for label in ["Highlight selected objects", "Preview effect", "Dashed"] {
        assert!(!text.contains(label), "{label} offered");
    }
    // AutoCAD's Visual Effect Settings are a page: the selection area, the preview and its filter.
    for (query, labels) in [
        ("area", &["Selection Area Effect", "Indicate selection area", "Selection area opacity"][..]),
        ("color", &["Window selection color", "Crossing selection color"][..]),
        ("command is", &["Selection preview", "When a command is active", "When no command is active"][..]),
        ("hatch", &["Selection Preview Filter", "Hatches"][..]),
        ("locked", &["Objects on locked layers"][..]),
    ] {
        search(&mut a, &ctx, query);
        let text = render(&mut a, &ctx);
        for label in labels {
            assert!(text.contains(label), "{label} missing from:\n{text}");
        }
    }
}

/// Type `query` in the search field of the dialog.
fn search(app: &mut CadApp, ctx: &egui::Context, query: &str) {
    use nodalia_theme::engineering::preferences::State;
    let id = egui::Id::NULL.with("forja_options_state");
    ctx.data_mut(|d| d.get_temp_mut_or_default::<State>(id).query = query.to_owned());
    render(app, ctx);
}

/// The painted texts with their place and what they are clipped to, once the dialog has settled.
fn placed_text(app: &mut CadApp, ctx: &egui::Context) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn collect(shape: &egui::Shape, clip: egui::Rect, texts: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match shape {
            egui::Shape::Text(s) => texts.push((s.galley.text().to_owned(), s.galley.rect.translate(s.pos.to_vec2()), clip)),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, clip, texts)),
            _ => {}
        }
    }
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0))), ..Default::default() };
    let mut texts = Vec::new();
    for _ in 0..4 {
        app.logic(ctx);
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        output.textures_delta.clear();
        texts.clear();
        output.shapes.iter().for_each(|s| collect(&s.shape, s.clip_rect, &mut texts));
    }
    texts
}

/// Picking another section leaves the window, and so its title, close control and sidebar, where
/// they were, and every section fits the width it has.
#[test]
fn every_section_keeps_the_window_where_it_was() {
    for language in ["en", "es"] {
        let mut a = app();
        let ctx = egui::Context::default();
        a.run("options", json!({ "interfaceLanguage": language })).unwrap();
        let mut first = None;
        for tab in ["display", "preferences", "mouse", "profiles", "canvas", "drafting", "selection", "effects", "files"] {
            a.ui.dialog = Some(format!("options:{tab}"));
            let texts = placed_text(&mut a, &ctx);
            let search = forja_ui_egui::i18n::tr(language, "Search settings");
            let at = texts.iter().rev().find(|(text, ..)| *text == search).map(|(_, rect, _)| rect.min).unwrap();
            assert_eq!(*first.get_or_insert(at), at, "{language} {tab}: the window moved");
            // The section's title is the first text of the scrolled column.
            let label = match tab {
                "display" => "Display",
                "preferences" => "User Preferences",
                "profiles" => "Profiles",
                "files" => "Open and Save",
                "drafting" => "Drafting",
                "mouse" => "Mouse",
                "canvas" => "Drawing Area",
                "effects" => "Visual Effects",
                _ => "Selection",
            };
            let label = forja_ui_egui::i18n::tr(language, label);
            let column =
                texts.iter().filter(|(text, rect, _)| *text == label && rect.left() > at.x + 200.0).map(|(.., clip)| *clip).next_back().unwrap();
            for (text, rect, clip) in &texts {
                if *clip == column {
                    assert!(rect.right() <= column.right(), "{language} {tab}: {text:?} runs past the column: {rect:?} in {column:?}");
                }
            }
        }
    }
}

#[test]
fn drawing_area_settings_are_checked_reach_the_drawing_and_survive_a_restart() {
    use forja_ui_egui::theme::{self, GridStrength, GridStyle};
    let mut a = app();
    let r = a
        .run(
            "options",
            json!({"crosshairColor": "#00FF00", "crosshairWidth": 2, "snapColor": "#ff00ff", "gripColor": "#123456", "snapNames": false,
                   "gridStyle": "dots", "gridStrength": "strong", "wheelReversed": true}),
        )
        .unwrap();
    assert_eq!((r["crosshairColor"].clone(), r["gridStyle"].clone(), r["wheelReversed"].clone()), (json!("#00ff00"), json!("dots"), json!(true)));

    let before = a.run("options", json!({})).unwrap();
    for bad in [
        json!({"crosshairWidth": 0}),
        json!({"crosshairWidth": f64::NAN, "PICKBOX": 9}),
        json!({"gridStyle": "crosses"}),
        json!({"gridStrength": 2}),
        json!({"snapColor": "pink"}),
        json!({"snapNames": 1}),
        json!({"wheelReversed": "yes"}),
    ] {
        assert!(a.run("options", bad.clone()).is_err(), "{bad}");
        assert_eq!(a.run("options", json!({})).unwrap(), before, "{bad} changed nothing");
    }

    let mut b = app();
    b.load_profile(&a.profile_json());
    assert_eq!(b.options, a.options);
    assert_eq!((b.options.grid_style, b.options.grid_strength), (GridStyle::Dots, GridStrength::Strong));

    let plain = Tokens::get();
    theme::set_canvas(b.options.canvas());
    let t = Tokens::get();
    assert_eq!((t.crosshair, t.snap, t.grip), (Color32::GREEN, Color32::from_rgb(255, 0, 255), Color32::from_rgb(0x12, 0x34, 0x56)));
    let away = |c: Color32| (theme::luminance(c) - theme::luminance(t.canvas)).abs();
    assert!(away(t.grid_major) > away(plain.grid_major), "a strong grid stands out more");
    theme::set_canvas(theme::Canvas::default());

    let r = b.run("options", json!({"reset": true})).unwrap();
    assert_eq!((r["crosshairWidth"].clone(), r["gridStrength"].clone(), r["snapNames"].clone()), (json!(1.0), json!("normal"), json!(true)));
}
