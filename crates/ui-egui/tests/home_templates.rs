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
    // Each preview that a thread finishes asks for a frame, whenever that is.
    Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_max_steps(60).build_ui_state(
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
    assert!(h.query_by_label("Drafting aids").is_none(), "no drafting toggles without a drawing");
    assert!(h.query_by_label("New layout").is_none(), "no layout actions either");

    h.state_mut().set_status("Could not open the file");
    h.step();
    h.get_by_label("Could not open the file");

    h.get_by_role_and_label(Role::Button, "Civil site plan").click();
    h.run();
    assert!(h.query_by_label("Drafting aids").is_some(), "the drawing brings its status bar");
}

/// Home shows only what works without a drawing: the menu bar and save, undo and redo come with it.
#[test]
fn home_has_no_menu_bar_or_drawing_actions() {
    let bar = |h: &Harness<'_, CadApp>| ["Dimension", "Modify", "Undo", "Redo"].map(|label| h.query_all_by_label(label).count() > 0);
    let mut h = home();
    h.state_mut().ui.in_window_menu = true;
    h.run_steps(3);
    assert_eq!(bar(&h), [false; 4]);

    h.state_mut().run("new", serde_json::json!({})).unwrap();
    h.state_mut().ui.start_tab = false;
    h.run_steps(3);
    assert_eq!(bar(&h), [true; 4]);
}

fn measurement(h: &mut Harness<'_, CadApp>) -> serde_json::Value {
    h.state_mut().run("getvar", serde_json::json!({ "name": "MEASUREMENT" })).unwrap()["value"].clone()
}

/// A card starts a drawing in its kind of work, in the units the page's switch says; the switch is
/// the setting Preferences has.
#[test]
fn home_starts_each_kind_of_work_in_the_chosen_units() {
    let mut h = home();
    h.run();
    h.get_by_role_and_label(Role::RadioButton, "mm").click();
    h.run();
    assert!(h.state().session.settings.measureinit);
    h.get_by_role_and_label(Role::Button, "Civil Works").click();
    h.run();
    let app = h.state();
    assert!(!app.ui.start_tab);
    assert_eq!(forja_ui_egui::chrome::modes::current(&app.ui).id, "civil");
    assert_eq!(measurement(&mut h), 1);

    h.state_mut().ui.start_tab = true;
    h.run();
    h.get_by_role_and_label(Role::RadioButton, "in").click();
    h.run();
    h.get_by_role_and_label(Role::Button, "Drawing").click();
    h.run();
    let app = h.state();
    assert_eq!(app.session.docs.len(), 2);
    assert_eq!(forja_ui_egui::chrome::modes::current(&app.ui).id, "drawing");
    assert_eq!(measurement(&mut h), 0);
}

/// The recent drawings are cards or rows, and the choice is kept.
#[test]
fn recent_drawings_show_as_cards_or_rows() {
    let mut h = home();
    h.state_mut().ui.recent_files = vec!["/nowhere/House.dxf".into()];
    h.run();
    h.get_by_role_and_label(Role::Button, "House.dxf");
    h.get_by_role_and_label(Role::RadioButton, "List").click();
    h.run();
    h.get_by_role_and_label(Role::Button, "House.dxf");
    let kept = h.state().prefs_json();
    let mut next = CadApp::new(Session::empty(), Services::default());
    assert!(!next.ui.recent_rows);
    next.load_prefs(&kept);
    assert!(next.ui.recent_rows);
}
