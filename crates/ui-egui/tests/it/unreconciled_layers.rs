//! Layers added since the layer baseline are marked in the Layers palette and the Layer Properties
//! Manager until they are accepted.

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services, menus, theme};
use serde_json::json;

const MARK: &str = "Unreconciled new layer (click to reconcile)";

/// Layer Walls in the baseline, and Doors and Roof added after it.
fn app() -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("layer.new", json!({ "name": "Walls" })).unwrap();
    app.run("layer.reconcile", json!({})).unwrap();
    app.run("layer.new", json!({ "name": "Doors" })).unwrap();
    app.run("layer.new", json!({ "name": "Roof" })).unwrap();
    app
}

fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder().with_size(vec2(1500.0, 950.0)).with_context_setup(|ctx| theme::install_fonts(ctx, "en")).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn new_layers(h: &Harness<'static, CadApp>) -> Vec<String> {
    let mut v: Vec<String> = forja_engine::cmd::unreconciled_layers(h.state().session.doc().unwrap()).into_iter().collect();
    v.sort();
    v
}

fn marks(h: &Harness<'static, CadApp>) -> usize {
    h.query_all_by_role_and_label(Role::Button, MARK).count()
}

#[test]
fn the_palette_marks_new_layers_and_a_click_accepts_one() {
    let mut app = app();
    app.ui.show_layer_list = true;
    let mut h = harness(app);
    assert_eq!((marks(&h), new_layers(&h)), (2, vec!["Doors".to_string(), "Roof".into()]));
    h.query_all_by_role_and_label(Role::Button, MARK).next().unwrap().click();
    h.run_steps(3);
    assert_eq!((marks(&h), new_layers(&h)), (1, vec!["Roof".to_string()]));
}

#[test]
fn the_manager_marks_filters_and_accepts_new_layers() {
    let mut app = app();
    app.ui.show_layer_list = false;
    menus::activate(&mut app, "ui.dialog.layers");
    let mut h = harness(app);
    assert_eq!(marks(&h), 2);
    h.get_by_label_contains("Layers displayed: 5 of 5");
    h.get_by_label("Unreconciled New Layers").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Layers displayed: 2 of 5").is_some());
    for left in [1, 0] {
        h.query_all_by_role_and_label(Role::Button, MARK).next().unwrap().click();
        h.run_steps(3);
        assert_eq!((marks(&h), new_layers(&h).len()), (left, left));
    }
    // With none left the filter goes, and every layer is listed again.
    assert!(h.query_by_label("Unreconciled New Layers").is_none());
    assert!(h.query_by_label_contains("Layers displayed: 5 of 5").is_some());
}

#[test]
fn a_drawing_without_a_baseline_has_no_marks() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("layer.new", json!({ "name": "Walls" })).unwrap();
    app.ui.show_layer_list = true;
    let h = harness(app);
    assert_eq!((marks(&h), new_layers(&h).len()), (0, 0));
}
