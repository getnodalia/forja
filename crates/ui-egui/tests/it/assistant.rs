//! The AI assistant in the window: its button, its panel, its page in Options, and the tools the
//! control channel offers other agents. No provider is reached: the tools run as a model would
//! call them.

use std::sync::Arc;

use egui::accesskit::Role;
use forja_engine::Session;
use forja_ui_egui::control::{ControlRequest, Outcome, handle};
use forja_ui_egui::{CadApp, Services, menus};
use nodalia_assistant::{Assistant, Settings};
use serde_json::{Value, json};

fn app(session: Session) -> CadApp {
    let mut app = CadApp::new(session, Services::default());
    app.set_assistant(Assistant::with_settings(Settings::default(), Arc::new(|| {})));
    app
}

/// One frame, and the names of the buttons on screen.
fn frame(app: &mut CadApp, ctx: &egui::Context) -> Vec<String> {
    ctx.enable_accesskit();
    let size = egui::vec2(1400.0, 900.0);
    let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
    let mut out = ctx.run_ui(raw, |ui| {
        app.logic(ui.ctx());
        app.ui(ui);
    });
    out.textures_delta.clear();
    let update = out.platform_output.accesskit_update.expect("an accessibility tree");
    update.nodes.iter().filter(|(_, n)| n.role() == Role::Button).filter_map(|(_, n)| n.label().map(str::to_string)).collect()
}

fn call(app: &mut CadApp, method: &str, params: Value) -> Value {
    let (req, _reply) = ControlRequest::new(method, params);
    match handle(app, &egui::Context::default(), &req) {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } => Value::Null,
    }
}

fn has(buttons: &[String], name: &str) -> bool {
    buttons.iter().any(|b| b == name)
}

fn canvas_width(app: &mut CadApp) -> f64 {
    let v = call(app, "ui.inspect", json!({}));
    v["result"]["canvasRect"][2].as_f64().expect("a canvas rect")
}

#[test]
fn the_button_is_there_with_a_drawing_and_not_on_home_or_when_turned_off() {
    let ctx = egui::Context::default();
    let mut app = app(Session::new());
    assert!(has(&frame(&mut app, &ctx), "Assistant"));
    app.ui.start_tab = true;
    assert!(!has(&frame(&mut app, &ctx), "Assistant"));
    app.ui.start_tab = false;
    app.assistant().expect("an assistant").settings.enabled = false;
    assert!(!has(&frame(&mut app, &ctx), "Assistant"));
    // Without a host that turns it on there is none.
    let mut plain = CadApp::new(Session::new(), Services::default());
    assert!(!has(&frame(&mut plain, &ctx), "Assistant"));
}

#[test]
fn the_chat_takes_its_width_from_the_drawing_and_gives_it_back() {
    let ctx = egui::Context::default();
    let mut app = app(Session::new());
    let measure = |app: &mut CadApp| {
        frame(app, &ctx);
        frame(app, &ctx);
        canvas_width(app)
    };
    let before = measure(&mut app);
    assert_eq!(app.run("ui.assistant", json!({"open": true})), Ok(json!({"open": true})));
    let with_chat = measure(&mut app);
    let taken = f64::from(nodalia_assistant::ui::PANEL_WIDTH);
    assert!(before - with_chat >= taken, "{before} → {with_chat}");
    assert_eq!(app.run("ui.assistant", Value::Null), Ok(json!({"open": false})));
    assert!((measure(&mut app) - before).abs() < 1.0);
}

#[test]
fn the_command_says_why_the_chat_cannot_open() {
    let mut home = app(Session::empty());
    assert!(home.run("ui.assistant", Value::Null).is_err_and(|e| e.contains("open a drawing")));
    let mut off = app(Session::new());
    off.assistant().expect("an assistant").settings.enabled = false;
    assert!(off.run("ui.assistant", json!({"open": true})).is_err_and(|e| e.contains("turned off")));
    // From the menu it shows where to turn it on.
    assert!(off.run("ui.assistant", Value::Null).is_ok());
    assert_eq!(off.ui.dialog.as_deref(), Some("options:assistant"));
    assert!(menus::is_ui_command("ui.assistant"));
}

#[test]
fn an_agent_draws_in_the_open_window_and_one_undo_takes_it_back() {
    let ctx = egui::Context::default();
    let mut app = app(Session::empty());
    app.ui.start_tab = true;
    let tools = call(&mut app, "agent.tools", json!({}));
    let names: Vec<&str> = tools["result"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
    for name in ["set_up_drawing", "draw", "view_drawing", "make_sheet", "review_drawing", "run_command"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    // Starting a drawing from Home brings it to the front.
    let new = call(&mut app, "agent.call", json!({"tool": "new_drawing", "input": {"units": "mm"}}));
    assert_eq!(new["ok"], true, "{new}");
    assert!(!app.ui.start_tab);
    frame(&mut app, &ctx);
    let undo = app.session.state().expect("a drawing").undo.len();
    let far = json!({"tool": "draw", "input": {"items": [
        {"type": "rectangle", "p1": [90000, 90000], "p2": [91000, 90500]},
        {"type": "circle", "center": [90500, 90250], "radius": 100},
    ]}});
    let drawn = call(&mut app, "agent.call", far);
    assert_eq!(drawn["ok"], true, "{drawn}");
    assert_eq!(app.session.state().expect("a drawing").undo.len(), undo + 1);
    // What it drew is in view without the person looking for it.
    frame(&mut app, &ctx);
    // The command line covers the bottom of the drawing area, so the middle is a little above it.
    let view = app.session.state().expect("a drawing").view();
    let off = (view.center.y - 90250.0).abs() / view.height;
    assert!((view.center.x - 90500.0).abs() < 1.0 && off < 0.1 && view.height < 1500.0, "{view:?}");
    let picture = call(&mut app, "agent.call", json!({"tool": "view_drawing"}));
    assert_eq!(picture["result"]["images"][0]["mediaType"], "image/png", "{picture}");
    app.run("undo", Value::Null).expect("undo");
    assert_eq!(app.session.state().expect("a drawing").doc.entity_count(), 0);
}

#[test]
fn a_bad_call_is_refused_and_changes_nothing() {
    let mut app = app(Session::new());
    let revision = app.session.state().expect("a drawing").revision;
    for params in [json!({}), json!({"tool": "open"}), json!({"tool": "draw", "input": 3}), json!({"tool": "draw", "input": {"items": "x"}})] {
        let r = call(&mut app, "agent.call", params.clone());
        assert_eq!(r["ok"], false, "{params}: {r}");
    }
    assert_eq!(app.session.state().expect("a drawing").revision, revision);
}
