//! Edit > Filter... builds a filter condition by condition and applies it to the objects picked.

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::{CadApp, Services, dialogs, menus, theme};
use serde_json::json;

fn drawing() -> CadApp {
    let mut app = CadApp::new(Session::default(), Services::default());
    let _ = app.run("layer.new", json!({ "name": "Walls" }));
    for (a, b) in [(0, 10), (0, 20)] {
        app.run("line", json!({ "points": [[a, 0], [b, 0]] })).unwrap();
    }
    app.run("circle", json!({ "center": [0, 0], "radius": 2 })).unwrap();
    app.run("circle", json!({ "center": [9, 9], "radius": 5 })).unwrap();
    app.session.set_selection(Vec::new());
    app
}

fn opened(app: CadApp, command: &str) -> Harness<'static, CadApp> {
    let mut app = app;
    menus::activate(&mut app, command);
    let mut h = Harness::builder().with_size(vec2(1000.0, 900.0)).with_context_setup(|ctx| theme::install_fonts(ctx, "en")).build_ui_state(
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
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(3);
}

fn pick(h: &mut Harness<'static, CadApp>, combo: &str, choice: &str) {
    h.get_by_role_and_label(Role::ComboBox, combo).click();
    h.run_steps(3);
    h.get_all_by_label(choice).last().expect("the choice").scroll_to_me();
    h.run_steps(3);
    h.get_all_by_label(choice).last().expect("the choice").click();
    h.run_steps(3);
}

fn value(h: &mut Harness<'static, CadApp>, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "Value:").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Value:").type_text(text);
    h.run_steps(2);
}

fn current(h: &mut Harness<'static, CadApp>) -> serde_json::Value {
    h.state_mut().session.execute("filter.list", &json!({})).unwrap()["current"].clone()
}

#[test]
fn conditions_are_grouped_and_applied_to_the_objects_picked() {
    let mut h = opened(drawing(), "filter");
    assert_eq!(h.state().ui.dialog.as_deref(), Some("filter"));
    value(&mut h, "Line");
    click(&mut h, "Add to List");
    // The new condition is selected: make it a group and add beside it.
    h.get_by_label("Type = Line").click();
    h.run_steps(3);
    click(&mut h, "OR");
    pick(&mut h, "Property:", "Radius");
    pick(&mut h, "Operator:", ">= Greater or equal");
    value(&mut h, "5");
    click(&mut h, "Add to List");
    click(&mut h, "Apply");
    assert_eq!(h.state().ui.dialog, None, "{:?}", h.state().session.log);
    let want = json!([{ "any": [
        { "property": "type", "operator": "=", "value": "Line" },
        { "property": "radius", "operator": ">=", "value": "5" },
    ] }]);
    assert_eq!(current(&mut h), want);
    // The command asks for the objects; everything is offered and one circle is left out.
    let s = &mut h.state_mut().session;
    assert!(s.prompt_text().contains("Select objects"), "{}", s.prompt_text());
    s.cmdline("all").unwrap();
    s.cmdline("").unwrap();
    assert_eq!(s.selection().len(), 3);
    // Opened again, it shows the current filter.
    menus::activate(h.state_mut(), "filter");
    h.run_steps(3);
    h.get_by_label("OR: any of these");
    h.get_by_label("Radius >= 5");
    click(&mut h, "Clear List");
    click(&mut h, "Cancel");
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(current(&mut h), want, "Cancel keeps the filter");
}

#[test]
fn a_group_the_engine_refuses_keeps_the_window_open() {
    let mut h = opened(drawing(), "filter");
    value(&mut h, "Line");
    click(&mut h, "Add to List");
    click(&mut h, "XOR");
    click(&mut h, "Apply");
    assert_eq!(h.state().ui.dialog.as_deref(), Some("filter"));
    assert!(h.query_by_label_contains("xor joins exactly two").is_some());
    assert!(current(&mut h).is_null());
}

#[test]
fn quick_select_finds_layer_0() {
    let mut app = drawing();
    app.session.execute("selectall", &json!({})).unwrap();
    app.session.set_selection(Vec::new());
    let mut h = opened(app, "qselect");
    h.get_by_label("Layer").click();
    h.run_steps(3);
    value(&mut h, "0");
    h.get_by_role_and_label(Role::Button, "  OK  ").click();
    h.run_steps(3);
    assert_eq!(h.state().session.selection().len(), 4, "a layer called 0 is a name, not a number");
}
