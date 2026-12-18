//! Evidence for the coordinate-system icon of a rotated UCS (see `canvas::widgets` for the pill).

use egui::vec2;
use egui_kittest::Harness;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services};
use serde_json::json;

fn sample() -> CadApp {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("ui.sample", json!({})).unwrap();
    app
}

/// Optional evidence: the canvas with a rotated UCS, in both themes.
#[test]
fn ucs_icon_visuals() {
    let Some(directory) = std::env::var_os("FORJA_UI_SUITE_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&directory).unwrap();
    for dark in [true, false] {
        let mut app = sample();
        app.ui.theme = if dark { forja_ui_egui::theme::ThemePref::Dark } else { forja_ui_egui::theme::ThemePref::Light };
        app.run("ucs", json!({"option": "origin", "at": [3, 2]})).unwrap();
        app.run("ucs", json!({"option": "z", "angle": 30})).unwrap();
        let mut h = Harness::builder().with_size(vec2(1280.0, 720.0)).with_pixels_per_point(2.0).wgpu().build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        h.render().unwrap().save(directory.join(format!("forja-ucs-{}.png", if dark { "dark" } else { "light" }))).unwrap();
    }
}

/// Optional evidence: the drawn grid follows a rotated UCS and SNAPANG, in both themes.
#[test]
fn ucs_grid_visuals() {
    let Some(directory) = std::env::var_os("FORJA_UI_SUITE_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&directory).unwrap();
    for dark in [true, false] {
        let mut app = sample();
        app.ui.theme = if dark { forja_ui_egui::theme::ThemePref::Dark } else { forja_ui_egui::theme::ThemePref::Light };
        app.run("setvar", json!({"name": "GRIDMODE", "value": 1})).unwrap();
        app.run("ucs", json!({"option": "origin", "at": [3, 2]})).unwrap();
        app.run("ucs", json!({"option": "z", "angle": 30})).unwrap();
        let mut h = Harness::builder().with_size(vec2(1280.0, 720.0)).with_pixels_per_point(2.0).wgpu().build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        h.render().unwrap().save(directory.join(format!("forja-ucs-grid-{}.png", if dark { "dark" } else { "light" }))).unwrap();
    }
}

#[test]
fn ucsicon_options_switch_the_icon_and_its_placement() {
    let mut app = sample();
    assert!(app.ui.show_ucs_icon && !app.ui.ucs_icon_at_origin && app.ui.ucs_icon_size == 50);
    app.run("ucsicon", json!({"option": "origin"})).unwrap();
    assert!(app.ui.ucs_icon_at_origin && app.ui.show_ucs_icon, "origin also shows the icon");
    app.run("ucsicon", json!({"option": "noorigin"})).unwrap();
    assert!(!app.ui.ucs_icon_at_origin);
    app.run("ucsicon", json!({"option": "off"})).unwrap();
    assert!(!app.ui.show_ucs_icon);
    app.run("ucsicon", json!({"option": "ON"})).unwrap();
    assert!(app.ui.show_ucs_icon);
    let r = app.run("ucsicon", json!({"size": 80})).unwrap();
    assert_eq!(app.ui.ucs_icon_size, 80);
    assert_eq!(r["size"], 80);
    assert_eq!(r["origin"], false);
    // Nothing given: the state is reported and kept.
    assert_eq!(app.run("ucsicon", json!({})).unwrap()["on"], true);
}

#[test]
fn ucsicon_refuses_what_it_cannot_do() {
    let mut app = sample();
    for bad in [json!({"option": "sideways"}), json!({"size": 4}), json!({"size": 96}), json!({"size": -1}), json!({"size": "big"})] {
        assert!(app.run("ucsicon", bad.clone()).is_err(), "{bad}");
    }
    assert_eq!(app.ui.ucs_icon_size, 50, "a refused size changes nothing");
    // The command line reaches it too.
    app.cmdline("ucsicon");
}

/// Optional evidence: the icon at the UCS origin, in a view turned to the UCS (PLAN), both themes.
#[test]
fn ucs_icon_origin_visuals() {
    let Some(directory) = std::env::var_os("FORJA_UI_SUITE_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&directory).unwrap();
    for dark in [true, false] {
        let mut app = sample();
        app.ui.theme = if dark { forja_ui_egui::theme::ThemePref::Dark } else { forja_ui_egui::theme::ThemePref::Light };
        app.run("ucs", json!({"option": "origin", "at": [3, 2]})).unwrap();
        app.run("ucs", json!({"option": "z", "angle": 30})).unwrap();
        app.run("ucsicon", json!({"option": "origin", "size": 60})).unwrap();
        let mut h = Harness::builder().with_size(vec2(1280.0, 720.0)).with_pixels_per_point(2.0).wgpu().build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        h.render().unwrap().save(directory.join(format!("forja-ucsicon-origin-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        h.state_mut().run("plan", json!({})).unwrap();
        h.run_steps(6);
        h.render().unwrap().save(directory.join(format!("forja-ucsicon-plan-{}.png", if dark { "dark" } else { "light" }))).unwrap();
    }
}
