//! The AI assistant in the window: the suite's shared chat (`nodalia-assistant`, from
//! nodalia-design `packages/assistant`) working through Forja's agent tools (`forja-agent`).
//!
//! The component draws the title-bar button, the panel and the Preferences page, keeps the
//! person's provider, model and key, and runs the loop with the model. `forja-agent` is what the
//! model can do to a drawing. This file puts them in the window, and answers the person's own
//! agents over MCP when they allowed it in Preferences: both work on the same drawing, on screen.
//!
//! Desktop only: a browser build has no keychain and no sockets.

use std::sync::Arc;

use forja_agent::Cad;
use nodalia_assistant::{Assistant, Host, Lang};
use nodalia_theme::component::WINDOW_GAP;
use nodalia_theme::engineering::{Look, home_look};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// The page of the Options dialog that holds the assistant's choices.
pub const OPTIONS: &str = "options:assistant";
/// The title bar's button, as tall as the bar's own.
const BUTTON: f32 = 30.0;

/// The window's assistant. It is made on the first frame after [`CadApp::enable_assistant`]:
/// making one reads the person's saved choices and asks the keychain, which tests, snapshots and
/// other hosts must not do.
#[derive(Default)]
pub struct Runtime {
    wanted: bool,
    assistant: Option<Assistant>,
}

/// What tells the drawing in front, and its content, from another.
type Mark = (usize, Option<(u64, u64)>);

impl CadApp {
    /// Turn on the assistant (the desktop host does).
    pub fn enable_assistant(&mut self) {
        self.assistant_rt.wanted = true;
    }

    /// Use this assistant instead of one with the person's saved choices.
    pub fn set_assistant(&mut self, assistant: Assistant) {
        self.assistant_rt.assistant = Some(assistant);
    }

    /// The assistant, once there is one.
    pub fn assistant(&mut self) -> Option<&mut Assistant> {
        self.assistant_rt.assistant.as_mut()
    }

    /// Takes the assistant out while the Options dialog draws with the rest of the app borrowed.
    pub(crate) fn take_assistant(&mut self) -> Option<Assistant> {
        let lang = lang(self);
        let mut assistant = self.assistant_rt.assistant.take()?;
        assistant.lang = lang;
        Some(assistant)
    }

    /// Puts back what [`Self::take_assistant`] took.
    pub(crate) fn put_assistant(&mut self, assistant: Option<Assistant>) {
        self.assistant_rt.assistant = assistant;
    }

    /// Whether the window offers the chat: the person did not turn it off, and a drawing is in
    /// front for it to work on.
    fn assistant_offered(&self) -> bool {
        self.drawing_in_front() && self.assistant_rt.assistant.as_ref().is_some_and(|a| a.settings.enabled)
    }

    fn drawing_in_front(&self) -> bool {
        !self.session.docs.is_empty() && !self.ui.start_tab
    }

    fn agent_mark(&self) -> Mark {
        (self.session.docs.len(), self.session.state().ok().map(|s| (s.uid, s.revision)))
    }

    /// Runs `f` on the session as an agent works on it, then shows what it changed.
    pub(crate) fn with_agent<R>(&mut self, f: impl FnOnce(&mut dyn Host) -> R) -> R {
        let before = self.agent_mark();
        let lang = lang(self);
        let result = f(&mut Cad::new(&mut self.session, lang));
        let after = self.agent_mark();
        if after != before {
            self.show_agents_work(before.0 != after.0);
        }
        result
    }

    /// Brings a drawing the agent started to the front, and what it drew into view.
    fn show_agents_work(&mut self, new_drawing: bool) {
        if new_drawing {
            self.ui.start_tab = false;
        }
        let Ok(st) = self.session.state() else { return };
        let drawn = st.doc.extents(&st.space);
        if drawn.is_empty() {
            return;
        }
        let (width, height) = self.session.viewport_px;
        let view = st.view();
        let half = forja_geom::Vec2::new(view.height * width / height.max(1.0) / 2.0, view.height / 2.0);
        let inside = drawn.min.x >= view.center.x - half.x
            && drawn.max.x <= view.center.x + half.x
            && drawn.min.y >= view.center.y - half.y
            && drawn.max.y <= view.center.y + half.y;
        if !inside {
            self.canvas.zoom_pending = true;
        }
    }

    /// Runs `f` with the assistant and its hands on the session. The assistant lives in the app
    /// and its host borrows the app, so it is taken out for the duration.
    fn with_assistant<R>(&mut self, f: impl FnOnce(&mut Assistant, &mut dyn Host) -> R) -> Option<R> {
        let lang = lang(self);
        let mut assistant = self.assistant_rt.assistant.take()?;
        assistant.lang = lang;
        let result = self.with_agent(|host| f(&mut assistant, host));
        self.assistant_rt.assistant = Some(assistant);
        Some(result)
    }
}

/// The language the component speaks: Spanish when the interface is Spanish, English otherwise.
fn lang(app: &CadApp) -> Lang {
    Lang::from_code(app.language())
}

fn look() -> nodalia_theme::office::Look {
    home_look(&Look::new(crate::theme::ndl_palette()))
}

/// Once a frame: makes the assistant when it is wanted, runs the model's pending tool calls,
/// moves its answer along and answers the person's own agents.
pub fn tick(app: &mut CadApp, ctx: &egui::Context) {
    if app.assistant_rt.wanted && app.assistant_rt.assistant.is_none() {
        let waker = ctx.clone();
        let assistant = Assistant::for_app("forja", Arc::new(move || crate::request_paint_while_hidden(&waker)));
        app.assistant_rt.assistant = Some(assistant.reachable_as("forja", env!("CARGO_PKG_VERSION")));
    }
    if app.with_assistant(|a, host| a.poll(host)).unwrap_or(false) {
        crate::request_paint_while_hidden(ctx);
    }
}

/// The title bar's button, which opens and closes the chat.
pub fn button(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.assistant_offered() {
        return;
    }
    let lang = lang(app);
    let Some(a) = app.assistant() else { return };
    a.lang = lang;
    let label = a.lang.t("Assistant");
    let r = nodalia_assistant::ui::button_sized(ui, &look(), a, BUTTON);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
}

/// The chat, an island on the right edge beside the drawing and its docked panels.
pub fn panel(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.assistant_offered() || !app.assistant().is_some_and(|a| a.open) {
        return;
    }
    let gap = WINDOW_GAP as i8;
    let mut open_preferences = false;
    egui::Panel::right("assistant_panel")
        .exact_size(nodalia_assistant::ui::PANEL_WIDTH + WINDOW_GAP)
        .show_separator_line(false)
        // The drawing's own frame leaves the gap at the left.
        .frame(egui::Frame::NONE.fill(Tokens::get().chrome).inner_margin(egui::Margin { left: 0, right: gap, top: gap, bottom: gap }))
        .show(ui, |ui| {
            if let Some(outcome) = app.with_assistant(|a, host| nodalia_assistant::ui::panel(ui, &look(), a, host)) {
                open_preferences = outcome.open_preferences;
            }
        });
    if open_preferences {
        app.ui.dialog = Some(OPTIONS.into());
    }
}

/// The Assistant page of the Options dialog.
pub fn preferences(assistant: Option<&mut Assistant>, ui: &mut egui::Ui, cx: &nodalia_theme::engineering::preferences::Cx) {
    let words = format!("{} {}", crate::tl!("AI provider, model and API key"), crate::tl!("Your own agents over MCP"));
    cx.section(ui, crate::tl!("Assistant"), |ui| {
        cx.block(ui, &words, |ui| match assistant {
            Some(a) => nodalia_assistant::ui::preferences_page(ui, &look(), a, "Forja"),
            None => {
                ui.label(crate::tl!("The assistant is not available here."));
            }
        });
    });
}

/// `ui.assistant {open?}`: opens or closes the chat; without `open`, the other way round. Turned
/// off in Preferences, it shows the page that turns it on.
pub fn command(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    if !app.drawing_in_front() {
        return Err("open a drawing first: the assistant works on the one in front".into());
    }
    let Some(a) = app.assistant() else { return Err("the assistant is not available here".into()) };
    if !a.settings.enabled {
        if params.is_null() {
            app.ui.dialog = Some(OPTIONS.into());
            return Ok(json!({"open": false}));
        }
        return Err("the assistant is turned off in Preferences".into());
    }
    a.open = params.get("open").and_then(Value::as_bool).unwrap_or(!a.open);
    Ok(json!({"open": a.open}))
}
