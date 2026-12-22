//! File > Plot Stamp... edits the stamp plots put on their sheets, and the Plot dialog turns it on
//! and opens its settings.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_doc::{PlotStamp, StampCorner};
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services, dialogs, menus};

fn opened(command: &str) -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    menus::activate(&mut app, command);
    let mut h = Harness::builder().with_size(vec2(1000.0, 900.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            dialogs::show(app, ui.ctx());
        },
        app,
    );
    h.run_steps(3);
    h
}

fn click(h: &mut Harness<'static, CadApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// The window's own close button has the same name as the dialog's Close, which comes after it.
fn close(h: &mut Harness<'static, CadApp>) {
    h.get_all_by_label("Close").last().expect("a Close button").click();
    h.run_steps(3);
}

fn stamp(h: &Harness<'static, CadApp>) -> PlotStamp {
    h.state().session.settings.plot_stamp.clone()
}

#[test]
fn the_dialog_changes_the_stamp_and_restores_it() {
    let mut h = opened("plotstamp");
    assert_eq!(h.state().ui.dialog.as_deref(), Some("plotstamp"));
    for label in ["Stamp every plot", "Login name", "Drawing name", "Vertical stamp", "Offset from the paper border"] {
        click(&mut h, label);
    }
    let st = stamp(&h);
    assert_eq!((st.on, st.login_name, st.drawing_name, st.vertical, st.from_paper_border), (true, true, false, true, true));

    // A user field commits on Enter and can be emptied again.
    let field = |h: &mut Harness<'static, CadApp>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "User field 1").focus();
        h.run_steps(2);
    };
    field(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "User field 1").type_text("Rev B");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(stamp(&h).user1, "Rev B");
    field(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(stamp(&h).user1, "");

    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Location").click();
    h.run_steps(3);
    click(&mut h, "Top right");
    assert_eq!(stamp(&h).location, StampCorner::TopRight);

    click(&mut h, "Reset to Defaults");
    assert_eq!(stamp(&h), PlotStamp { on: true, ..PlotStamp::default() }, "the switch is not a default to restore");
    close(&mut h);
    assert_eq!(h.state().ui.dialog, None);
}

#[test]
fn the_plot_dialog_turns_the_stamp_on_and_comes_back_from_its_settings() {
    let mut h = opened("plot");
    click(&mut h, "Plot stamp on");
    assert!(stamp(&h).on);
    click(&mut h, "Plot Stamp Settings...");
    assert_eq!(h.state().ui.dialog.as_deref(), Some("plotstamp"));
    close(&mut h);
    assert_eq!(h.state().ui.dialog.as_deref(), Some("plot"));
    // Opened on its own again, closing it doesn't open Plot.
    menus::activate(h.state_mut(), "plotstamp");
    h.run_steps(3);
    close(&mut h);
    assert_eq!(h.state().ui.dialog, None);
}
