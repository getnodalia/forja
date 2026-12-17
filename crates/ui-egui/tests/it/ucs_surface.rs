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
