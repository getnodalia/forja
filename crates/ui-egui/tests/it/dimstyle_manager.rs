//! The Dimension Style Manager: DIMSTYLE typed or from a menu opens it; New, Modify, Override,
//! Set Current, Rename, Delete and Compare work through the same commands scripts use.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_ui_egui::managers::dimstyle::{DimStyleDlg, EditMode, Page, Tab};
use forja_ui_egui::{CadApp, Services, dialogs, menus, theme};
use serde_json::json;

fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1100.0, 800.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            theme::apply(ui.ctx(), egui::Theme::Dark, false);
            dialogs::show(app, ui.ctx());
        },
        app,
    );
    h.run_steps(3);
    h
}

fn opened() -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.cmdline("dimstyle");
    app
}

fn click(h: &mut Harness<'_, CadApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn dlg<'a>(h: &'a mut Harness<'_, CadApp>) -> &'a mut DimStyleDlg {
    h.state_mut().dimstyle_dlg.as_mut().expect("the manager")
}

fn decimals(h: &Harness<'_, CadApp>, name: &str) -> u8 {
    h.state().session.doc().unwrap().dim_style(name).unwrap().decimals
}

#[test]
fn typed_and_menu_dimstyle_open_the_manager_but_json_does_not() {
    let mut app = CadApp::new(Session::new(), Services::default());
    for typed in ["dimstyle", "DIMSTYLE", "d", "ddim", "_dimstyle", "_D"] {
        app.ui.dialog = None;
        app.cmdline(typed);
        assert_eq!(app.ui.dialog.as_deref(), Some("dimstyle"), "{typed}");
    }
    for cmd in ["dimstyle", "dimstyle.dimension"] {
        app.ui.dialog = None;
        menus::activate(&mut app, cmd);
        assert_eq!(app.ui.dialog.as_deref(), Some("dimstyle"), "menu {cmd}");
    }
    app.ui.dialog = None;
    app.run("dimstyle", json!({ "name": "Standard", "current": true })).unwrap();
    assert_eq!(app.ui.dialog, None);
}

#[test]
fn new_style_is_created_from_the_edited_draft() {
    let mut h = harness(opened());
    click(&mut h, "New…");
    match &mut dlg(&mut h).page {
        Page::New { name, .. } => *name = "Plans".into(),
        other => panic!("{other:?}"),
    }
    h.run_steps(2);
    click(&mut h, "Continue");
    match &mut dlg(&mut h).page {
        Page::Edit(e) => {
            assert_eq!(e.mode, EditMode::New);
            e.draft.decimals = 1;
        }
        other => panic!("{other:?}"),
    }
    h.run_steps(2);
    click(&mut h, "OK");
    assert_eq!(decimals(&h, "Plans"), 1);
    assert_eq!(h.state().session.doc().unwrap().header.str("DIMSTYLE", ""), "Standard", "creating does not switch");
    assert_eq!(dlg(&mut h).selected, "Plans");
    assert!(matches!(dlg(&mut h).page, Page::Styles));
    click(&mut h, "Set Current");
    assert_eq!(h.state().session.doc().unwrap().header.str("DIMSTYLE", ""), "Plans");
}

#[test]
fn modify_changes_the_style_and_cancel_does_not() {
    let mut h = harness(opened());
    let before = decimals(&h, "Standard");
    click(&mut h, "Modify…");
    if let Page::Edit(e) = &mut dlg(&mut h).page {
        e.draft.decimals = 1;
    }
    h.run_steps(2);
    click(&mut h, "Cancel");
    assert_eq!(decimals(&h, "Standard"), before);
    click(&mut h, "Modify…");
    if let Page::Edit(e) = &mut dlg(&mut h).page {
        e.draft.decimals = 1;
    }
    h.run_steps(2);
    click(&mut h, "OK");
    assert_eq!(decimals(&h, "Standard"), 1);
}

#[test]
fn override_keeps_the_style_and_sets_the_variables() {
    let mut h = harness(opened());
    let before = decimals(&h, "Standard");
    click(&mut h, "Override…");
    if let Page::Edit(e) = &mut dlg(&mut h).page {
        assert_eq!(e.mode, EditMode::Override);
        e.draft.decimals = 1;
    }
    h.run_steps(2);
    click(&mut h, "OK");
    assert_eq!(decimals(&h, "Standard"), before);
    assert_eq!(h.state().session.doc().unwrap().dim_overrides().get("decimals"), Some(&json!(1)));
}

#[test]
fn every_tab_draws_and_compare_lists_what_differs() {
    let mut app = opened();
    app.run("dimstyle", json!({ "name": "Coarse", "current": false, "DIMDEC": 1 })).unwrap();
    let mut h = harness(app);
    click(&mut h, "Modify…");
    for tab in Tab::ALL {
        click(&mut h, tab.label());
        assert!(matches!(&dlg(&mut h).page, Page::Edit(e) if e.tab == tab), "{tab:?}");
    }
    click(&mut h, "Cancel");
    click(&mut h, "Compare…");
    if let Page::Compare { first, second } = &mut dlg(&mut h).page {
        *first = "Standard".into();
        *second = "Coarse".into();
    }
    h.run_steps(2);
    h.get_by_label("DIMDEC");
}

#[test]
fn a_style_in_use_cannot_be_deleted_and_says_why() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.run("dimstyle", json!({ "name": "Used" })).unwrap();
    app.run("dimlinear", json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 2] })).unwrap();
    app.run("dimstyle.current", json!({ "name": "Standard" })).unwrap();
    app.cmdline("dimstyle");
    let mut h = harness(app);
    dlg(&mut h).selected = "Used".into();
    h.run_steps(2);
    click(&mut h, "Delete");
    assert!(h.state().session.doc().unwrap().dim_style("Used").is_some());
    assert!(dlg(&mut h).message.as_deref().is_some_and(|m| !m.is_empty()));
}
