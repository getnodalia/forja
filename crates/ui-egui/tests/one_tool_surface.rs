//! The ribbon and the Tool Sets palette offer the same tools: only the one the person chose is
//! shown, never both.

use egui::vec2;
use egui_kittest::Harness;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services};
use serde_json::json;

fn harness() -> Harness<'static, CadApp> {
    let app = CadApp::new(Session::new(), Services::default());
    let mut harness = Harness::builder().with_size(vec2(1280.0, 760.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(5);
    harness
}

fn shown(h: &Harness<'_, CadApp>) -> (bool, bool) {
    (h.state().ui.show_toolbar, h.state().ui.show_toolsets)
}

#[test]
fn starts_with_the_ribbon_alone() {
    assert_eq!(shown(&harness()), (true, false));
}

#[test]
fn choosing_the_palette_hides_the_ribbon_and_back() {
    let mut h = harness();
    h.state_mut().run("ui.toggle.toolsets", json!({"on": true})).ok();
    h.run_steps(3);
    assert_eq!(shown(&h), (false, true), "the palette replaces the ribbon");

    h.state_mut().run("ui.toggle.toolbar", json!({"on": true})).ok();
    h.run_steps(3);
    assert_eq!(shown(&h), (true, false), "the ribbon replaces the palette");
}
