//! The ribbon holds more tools than fit in its row: a tool with variants is a split tool (its
//! icon runs it, its arrow opens the variants) and a group's name opens a panel with the rest of
//! its menu.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services};

fn harness() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("ui.sample", serde_json::json!({})).unwrap();
    let mut h = Harness::builder().with_size(vec2(1600.0, 1000.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);
    h
}

fn running(h: &Harness<'_, CadApp>) -> Option<String> {
    h.state().session.running.as_ref().map(|r| r.id.to_string())
}

#[test]
fn the_icon_of_a_split_tool_runs_its_own_command() {
    let mut h = harness();
    h.get_by_label("Circle").click();
    h.run_steps(3);
    assert_eq!(running(&h).as_deref(), Some("circle"));
}

#[test]
fn the_arrow_opens_the_variants_and_a_variant_runs() {
    let mut h = harness();
    assert!(h.query_by_label("2 Points").is_none(), "the variants are not buttons of the row");
    h.get_by_label("Circle ▾").click();
    h.run_steps(3);
    h.get_by_label("3 Points").click();
    h.run_steps(3);
    assert_eq!(running(&h).as_deref(), Some("circle.3p"));
}

#[test]
fn a_tool_folded_into_a_family_is_not_a_second_button() {
    let h = harness();
    // Polygon is in Rectangle's menu and Extend in Trim's; Construction Line has no family.
    assert!(h.query_by_label("Polygon").is_none());
    assert!(h.query_by_label("Extend").is_none());
    assert!(h.query_by_label("Construction Line").is_some());
}

#[test]
fn the_group_name_opens_a_panel_with_the_rest_of_the_menu() {
    let mut h = harness();
    assert!(h.query_by_label("Multiline").is_none(), "the panel is shut");
    h.get_by_label("Draw ▾").click();
    h.run_steps(3);
    h.get_by_label("Multiline").click();
    h.run_steps(3);
    assert_eq!(running(&h).as_deref(), Some("mline"));
}

/// Optional evidence: the Home ribbon with a split menu and a group panel open, in both themes.
#[test]
fn ribbon_families_visuals() {
    let Some(directory) = std::env::var_os("FORJA_UI_SUITE_SHOTS").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&directory).unwrap();
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut app = CadApp::new(Session::default(), Services::default());
        app.run("ui.sample", serde_json::json!({})).unwrap();
        app.ui.theme = if theme == egui::Theme::Dark { forja_ui_egui::theme::ThemePref::Dark } else { forja_ui_egui::theme::ThemePref::Light };
        let mut h = Harness::builder().with_size(vec2(1280.0, 520.0)).with_pixels_per_point(2.0).wgpu().build_ui_state(
            move |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        let name = if theme == egui::Theme::Dark { "dark" } else { "light" };
        h.render().unwrap().save(directory.join(format!("forja-ribbon-{name}.png"))).unwrap();
        h.get_by_label("Trim ▾").click();
        h.run_steps(4);
        h.render().unwrap().save(directory.join(format!("forja-ribbon-split-{name}.png"))).unwrap();
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        h.get_by_label("Draw ▾").click();
        h.run_steps(4);
        h.render().unwrap().save(directory.join(format!("forja-ribbon-panel-{name}.png"))).unwrap();
    }
}
