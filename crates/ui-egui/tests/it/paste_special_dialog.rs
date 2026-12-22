//! Edit > Paste Special... and Ctrl+V with text copied in another program.

use egui::{Event, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::doc::EntityKind;
use forja_engine::geom::Vec2;
use forja_engine::{Input, Session};
use forja_ui_egui::{CadApp, Services, dialogs, menus, theme};
use serde_json::json;

fn harness() -> Harness<'static, CadApp> {
    let app = CadApp::new(Session::default(), Services::default());
    let mut h = Harness::builder().with_size(vec2(1000.0, 900.0)).with_context_setup(|ctx| theme::install_fonts(ctx, "en")).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            menus::shortcuts(app, ui.ctx());
            dialogs::show(app, ui.ctx());
        },
        app,
    );
    h.run_steps(2);
    h
}

fn paste(h: &mut Harness<'static, CadApp>, text: &str) {
    h.event(Event::Paste(text.into()));
    h.run_steps(3);
}

fn place(h: &mut Harness<'static, CadApp>) -> EntityKind {
    let s = &mut h.state_mut().session;
    assert!(s.prompt_text().contains("insertion point"), "{}", s.prompt_text());
    s.input(Input::Point(Vec2::new(1.0, 1.0))).unwrap();
    s.doc().unwrap().model.iter().last().unwrap().kind.clone()
}

#[test]
fn the_window_offers_what_the_clipboard_holds() {
    let mut h = harness();
    menus::activate(h.state_mut(), "pastespec");
    h.run_steps(3);
    assert!(h.query_by_label_contains("holds nothing").is_some());
    paste(&mut h, "a\tb\nc\td");
    assert!(h.state().session.running.is_none(), "the window reads the text; nothing is pasted yet");
    h.get_by_label("Table");
    assert!(h.query_by_label("Drawing objects").is_none());
    h.get_by_label("Multiline text").click();
    h.run_steps(3);
    h.get_by_label("  OK  ").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog, None);
    assert!(matches!(place(&mut h), EntityKind::MText(m) if m.contents == "a\tb\\Pc\td"));
    // The proposal, untouched, is the table.
    menus::activate(h.state_mut(), "pastespec");
    h.run_steps(3);
    h.get_by_label("  OK  ").click();
    h.run_steps(3);
    assert!(matches!(place(&mut h), EntityKind::Table(_)));
}

#[test]
fn text_from_another_program_pastes_as_text_or_a_table() {
    let mut h = harness();
    paste(&mut h, "Check level\nwith survey");
    assert!(matches!(place(&mut h), EntityKind::MText(m) if m.contents == "Check level\\Pwith survey"));
    paste(&mut h, "a\t1\nb\t2\n");
    assert!(matches!(place(&mut h), EntityKind::Table(t) if t.cells.len() == 2));
    // A command that is asking gets it as its answer.
    menus::activate(h.state_mut(), "line");
    paste(&mut h, "3,4\r\n5,6");
    assert_eq!(h.state().session.running.as_ref().map(|r| r.id.as_str()), Some("line"));
    assert_eq!(h.state().cmd.buffer, "3,4");
}

#[test]
fn copy_link_copies_a_picture_of_the_view() {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("line", json!({ "points": [[0, 0], [10, 5]] })).unwrap();
    let ctx = egui::Context::default();
    let pictures = |app: &mut CadApp| {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.logic(ui.ctx()));
        out.textures_delta.clear();
        out.platform_output.commands.iter().filter(|c| matches!(c, egui::OutputCommand::CopyImage(_))).count()
    };
    assert_eq!(pictures(&mut app), 0);
    menus::activate(&mut app, "copylink");
    assert_eq!((pictures(&mut app), pictures(&mut app)), (1, 0), "once");
}
