//! Making a dynamic block with the mouse: the Block Editor's ribbon tab, the Block Authoring
//! palette, what the canvas draws, and the Visibility States and Lookup Table dialogs.

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use forja_engine::Session;
use forja_engine::geom::Vec2;
use forja_ui_egui::chrome::ribbon;
use forja_ui_egui::docking::Panel;
use forja_ui_egui::{CadApp, Services, menus, theme};
use serde_json::{Value, json};

/// The Block Editor open on block Bar, a line and a circle, with a distance, a list of states and
/// a lookup when `made`.
fn editing(made: bool) -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    let mut run = |id: &str, p: Value| app.run(id, p).unwrap_or_else(|e| panic!("{id}: {e}"));
    let l = run("line", json!({ "points": [[0, 0], [10, 0]] }))["handles"][0].clone();
    let c = run("circle", json!({ "center": [10, 0], "radius": 1 }))["handle"].clone();
    run("block", json!({ "name": "Bar", "base": [0, 0], "handles": [l, c], "keep": "delete" }));
    run("bedit", json!({ "name": "Bar" }));
    if made {
        run("bparameter.linear", json!({ "base": [0, 0], "end": [10, 0], "labelAt": [5, -3], "label": "Length" }));
        run("bparameter.visibility", json!({ "at": [0, 5], "label": "Shown" }));
        run("bvstate", json!({ "action": "new", "name": "Bare" }));
        run("bparameter.lookup", json!({ "at": [0, 8], "label": "Size" }));
    }
    app.session.set_selection(Vec::new());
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

/// The palette open and as tall as its column.
fn palette(mut app: CadApp) -> Harness<'static, CadApp> {
    for panel in ["layers", "properties", "externalReferences"] {
        let _ = app.run("ui.dock", json!({ "operation": "close", "panel": panel }));
    }
    menus::activate(&mut app, "bauthorpalette");
    harness(app)
}

fn click(h: &mut Harness<'static, CadApp>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(3);
}

/// A press and release of the primary button at `at`, long enough after the last one not to be a
/// double-click.
fn press(h: &mut Harness<'static, CadApp>, at: egui::Pos2) {
    h.run_steps(30);
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.run_steps(2);
    }
}

fn elements(h: &mut Harness<'static, CadApp>) -> Value {
    h.state_mut().run("block.elements", json!({})).unwrap()
}

fn write(h: &mut Harness<'static, CadApp>, label: &str, text: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, label);
    field.scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

#[test]
fn the_ribbon_goes_to_the_block_editor_tab_and_back() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.ribbon_tab = 3;
    app.run("line", json!({ "points": [[0, 0], [1, 0]] })).unwrap();
    let mut h = harness(app);
    assert_eq!(h.state().ui.ribbon_tab, 3);
    h.state_mut().run("bedit", json!({ "name": "New", "create": true })).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().ui.ribbon_tab, ribbon::TABS.len());
    assert!(h.query_by_role_and_label(Role::Button, "Linear").is_some());
    // Another tab can be used while the editor is open.
    h.state_mut().ui.ribbon_tab = 0;
    h.run_steps(3);
    assert_eq!(h.state().ui.ribbon_tab, 0);
    h.state_mut().ui.ribbon_tab = ribbon::TABS.len();
    h.state_mut().run("bclose", json!({ "save": false })).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().ui.ribbon_tab, 3);
    assert!(h.query_by_role_and_label(Role::Button, "Linear").is_none());
}

#[test]
fn a_block_editor_tab_left_in_the_settings_is_not_shown_without_the_editor() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.ribbon_tab = ribbon::TABS.len();
    assert_eq!(harness(app).state().ui.ribbon_tab, 0);
}

#[test]
fn the_palette_opens_adds_and_closes() {
    let mut h = palette(editing(false));
    assert!(h.state().ui.docking.layout.contains(&Panel::BlockAuthoring));
    // An action needs a parameter first.
    assert!(h.get_by_role_and_label(Role::Button, "Action: Move").accesskit_node().is_disabled());
    click(&mut h, "Parameter: Linear");
    // It asks on the drawing, its type known.
    assert_ne!(h.state().session.prompt_text(), "Command:");
    for p in ["0,0", "10,0", "5,-3", "1"] {
        h.state_mut().session.cmdline(p).unwrap();
    }
    h.run_steps(3);
    assert_eq!(elements(&mut h)["parameters"][0]["kind"]["type"], "linear");
    assert!(!h.get_by_role_and_label(Role::Button, "Action: Move").accesskit_node().is_disabled());
    for _ in 0..2 {
        h.state_mut().run("bauthorpaletteclose", Value::Null).unwrap();
        h.run_steps(3);
        assert!(!h.state().ui.docking.layout.contains(&Panel::BlockAuthoring));
    }
}

#[test]
fn a_parameter_picked_in_the_palette_is_changed_there() {
    let mut h = palette(editing(true));
    click(&mut h, "Length");
    write(&mut h, "Label", "Reach");
    write(&mut h, "Maximum", "25");
    let p = elements(&mut h)["parameters"][0].clone();
    assert_eq!(p["kind"]["label"], "Reach");
    assert_eq!(p["kind"]["values"], json!({ "flags": 2, "minimum": 0.0, "maximum": 25.0, "increment": 0.0, "list": [] }));
    // Emptying a limit takes it away, and text that isn't a number changes nothing.
    write(&mut h, "Minimum", "far");
    write(&mut h, "Maximum", " ");
    assert_eq!(elements(&mut h)["parameters"][0]["kind"]["values"]["flags"], 0);
    assert!(h.state().session.log.iter().any(|l| l.contains("far")));
    let count = elements(&mut h)["parameters"].as_array().unwrap().len();
    h.get_by_role_and_label(Role::Button, "Delete").scroll_to_me();
    h.run_steps(2);
    click(&mut h, "Delete");
    assert_eq!(elements(&mut h)["parameters"].as_array().unwrap().len(), count - 1);
    assert!(h.query_by_role_and_label(Role::Button, "Reach").is_none());
}

#[test]
fn a_click_on_a_label_or_an_action_in_the_drawing_picks_it() {
    let mut app = editing(true);
    let node = app.run("baction.move", json!({ "parameter": "Length", "handles": app.session.doc().unwrap().model.handles().iter().map(|h| h.hex()).collect::<Vec<_>>(), "at": [5, 3], "name": "Slide" })).unwrap()["node"].clone();
    app.run("view.set", json!({ "center": [5, 1], "height": 24 })).unwrap();
    let mut h = palette(app);
    let count = h.state().session.selection().len();
    let length = elements(&mut h)["parameters"][0]["node"].clone();
    for (y, picked) in [(3.0, &node), (-3.0, &length)] {
        let on = h.state().canvas.xf.unwrap().to_screen(Vec2::new(5.0, y));
        press(&mut h, on);
        assert_eq!(json!(h.state().canvas.block.selected), *picked);
        // Picking an element selects no objects and starts no selection window.
        assert_eq!(h.state().session.selection().len(), count);
        assert_eq!(h.state().session.prompt_text(), "Command:");
    }
}

#[test]
fn visibility_states_are_made_renamed_and_ordered_in_their_dialog() {
    let mut h = harness(editing(true));
    menus::activate(h.state_mut(), "bvstate");
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog.as_deref(), Some("bvstate"));
    let names = |h: &mut Harness<'static, CadApp>| elements(h)["states"].clone();
    let before = names(&mut h);
    assert_eq!(before[1], "Bare");
    write(&mut h, "Name:", "Full");
    click(&mut h, "New State");
    assert_eq!(names(&mut h)[2], "Full");
    assert_eq!(elements(&mut h)["state"], "Full");
    // The same name isn't taken twice.
    assert!(h.get_by_role_and_label(Role::Button, "New State").accesskit_node().is_disabled());
    write(&mut h, "Name:", "Whole");
    click(&mut h, "Rename");
    assert_eq!(names(&mut h)[2], "Whole");
    // A name being typed stays while the list is put in order, and goes with the next change.
    let typed = |h: &Harness<'static, CadApp>| h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value();
    write(&mut h, "Name:", "Later");
    click(&mut h, "Move Up");
    assert_eq!(names(&mut h), json!([before[0], "Whole", "Bare"]));
    assert_eq!(typed(&h).as_deref(), Some("Later"));
    click(&mut h, "Delete");
    assert_eq!(names(&mut h), before);
    assert_ne!(typed(&h).as_deref(), Some("Later"));
    // Its undo takes the parameter away in the end, and the dialog with it.
    for _ in 0..20 {
        if elements(&mut h)["states"].as_array().unwrap().is_empty() {
            break;
        }
        h.state_mut().session.undo().unwrap();
    }
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, None);
}

#[test]
fn a_lookup_table_is_written_in_its_dialog() {
    let mut h = harness(editing(true));
    menus::activate(h.state_mut(), "blookuptable");
    h.run_steps(3);
    // The window ends at its buttons.
    let (window, ok) = (h.get_by_role_and_label(Role::Window, "Lookup Table").rect(), h.get_by_role_and_label(Role::Button, "OK").rect());
    assert!(window.bottom() - ok.bottom() < 32.0, "{window:?} {ok:?}");
    click(&mut h, "Add Property");
    h.get_all_by_label("Length").last().expect("the property").click();
    h.run_steps(3);
    for (n, (length, name)) in [("5", "Short"), ("20", "Long")].into_iter().enumerate() {
        click(&mut h, "Add Row");
        write(&mut h, &format!("Length, row {}", n + 1), length);
        write(&mut h, &format!("Lookup, row {}", n + 1), name);
    }
    // A row left empty is not part of the table.
    click(&mut h, "Add Row");
    click(&mut h, "OK");
    assert_eq!(h.state().ui.dialog, None);
    let table = h.state_mut().run("blookuptable", json!({ "parameter": "Size" })).unwrap();
    assert_eq!(table["rows"], json!([["5", "Short"], ["20", "Long"]]));
    // It opens again as it was written.
    menus::activate(h.state_mut(), "blookuptable");
    h.run_steps(3);
    let cell = h.get_by_role_and_label(Role::TextInput, "Length, row 2");
    assert_eq!(cell.accesskit_node().value().as_deref(), Some("20"));
}

#[test]
fn the_dialogs_say_what_is_missing() {
    for (id, what) in [("bvstate", "visibility parameter"), ("blookuptable", "lookup parameter")] {
        let mut app = editing(false);
        assert!(app.run(id, Value::Null).unwrap_err().contains(what));
        assert_eq!(app.ui.dialog, None);
    }
}
