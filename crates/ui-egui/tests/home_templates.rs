//! Home lists the built-in templates, a click on one opens it as an untitled drawing, and the
//! drawing's status bar waits for that drawing.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services};

fn home() -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::empty(), Services::default());
    app.ui.start_tab = true;
    Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    )
}

#[test]
fn home_names_every_template_and_a_click_opens_it() {
    let mut h = home();
    h.run();
    for name in ["Mechanical, A3", "Architecture plan", "Civil site plan", "Electrical, A3"] {
        h.get_by_role_and_label(Role::Button, name);
    }
    assert!(h.state().session.docs.is_empty());

    h.get_by_role_and_label(Role::Button, "Civil site plan").click();
    h.run();
    let app = h.state();
    assert_eq!(app.session.docs.len(), 1, "the template opened");
    assert!(!app.ui.start_tab, "and Home gave way to the drawing");
    let state = app.session.state().expect("a current drawing");
    assert!(state.doc.layers.iter().any(|l| l.name == "C-PROP"), "it has the civil layers");
}

#[test]
fn home_has_no_status_bar_but_still_shows_messages() {
    let mut h = home();
    h.run();
    assert!(h.query_by_label("Drafting Settings").is_none(), "no drafting toggles without a drawing");
    assert!(h.query_by_label("New layout").is_none(), "no layout actions either");

    h.state_mut().set_status("Could not open the file");
    h.step();
    h.get_by_label("Could not open the file");

    h.get_by_role_and_label(Role::Button, "Civil site plan").click();
    h.run();
    assert!(h.query_by_label("Drafting Settings").is_some(), "the drawing brings its status bar");
}
