//! QVLAYOUT: previews of model space and the layouts along the bottom; a click goes there.
//! QVLAYOUTCLOSE puts them away.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services};
use serde_json::json;

fn drawing() -> CadApp {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("line", json!({ "points": [[0, 0], [100, 50]] })).unwrap();
    app.run("layout.new", json!({ "name": "Sheet A" })).unwrap();
    app.ui.in_window_menu = false;
    app
}

fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder().with_size(vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

#[test]
fn qvlayout_shows_a_preview_of_every_space_and_a_click_goes_there() {
    let mut app = drawing();
    assert!(app.cmdline("QVLAYOUT").is_none());
    let mut h = harness(app);
    h.get_by_label("Preview: Model");
    h.get_by_label("Preview: Layout1");
    h.get_by_label("Preview: Sheet A").click();
    h.run_steps(4);
    assert_eq!(h.state().session.layout_space().tab_name(), "Sheet A");
    h.get_by_label("Preview: Model").click();
    h.run_steps(4);
    assert_eq!(h.state().session.layout_space().tab_name(), "Model");
}

#[test]
fn the_close_button_and_qvlayoutclose_put_the_previews_away() {
    let mut app = drawing();
    app.cmdline("qvlayout");
    let mut h = harness(app);
    h.get_by_label("Close Quick View").click();
    h.run_steps(4);
    assert!(h.query_by_label("Preview: Model").is_none());
    h.state_mut().cmdline("qvlayout");
    h.run_steps(4);
    h.get_by_label("Preview: Model");
    h.state_mut().cmdline("qvlayoutclose");
    h.run_steps(4);
    assert!(h.query_by_label("Preview: Model").is_none());
}
