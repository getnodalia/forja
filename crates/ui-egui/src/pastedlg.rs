// SPDX-License-Identifier: MIT OR Apache-2.0
//! PASTESPEC: the window that asks what the clipboard is pasted as. The system clipboard is read
//! when it opens (and again with Ctrl+V while it is open), so text copied in another program is
//! offered too.

use egui::RichText;
use serde_json::{Value, json};

use crate::CadApp;
use crate::clipboard::{self, Newest};
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

/// The dialog's name in `ui.dialog`.
pub const DIALOG: &str = "pastespec";

/// The engine's format, its command-line keyword, what the window calls it and what it makes.
const FORMATS: [(&str, &str, &str, &str); 4] = [
    ("objects", "Objects", "Drawing objects", "Pastes the copied objects as they are."),
    ("block", "Block", "Block", "Pastes the copied objects as one block reference."),
    ("table", "Table", "Table", "Pastes the copied cells as a table you can edit."),
    ("text", "TExt", "Multiline text", "Pastes the copied text as multiline text."),
];

#[derive(Clone, Default)]
struct State {
    asked: bool,
    choice: Option<String>,
}

/// Start PASTESPEC with the format chosen: it asks for the insertion point.
pub(crate) fn place(app: &mut CadApp, format: &str) {
    let Some(keyword) = FORMATS.iter().find(|f| f.0 == format).map(|f| f.1) else { return };
    app.cmd.buffer.clear();
    let started = app.session.start("pastespec").map(|_| ()).and_then(|()| app.session.cmdline(keyword).map(|_| ()));
    if let Err(e) = started {
        app.session.echo(e.to_string());
    }
}

/// What the clipboard can be pasted as.
pub(crate) fn formats(app: &mut CadApp) -> Vec<String> {
    let v = app.session.execute("pastespec.formats", &json!({})).unwrap_or_default();
    v.get("formats").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect()
}

/// The format text is pasted as when nobody chooses: a table for cells, or multiline text.
pub(crate) fn text_format(app: &mut CadApp) -> Option<String> {
    formats(app).into_iter().find(|f| f == "table" || f == "text")
}

pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::unique("pastespec_state");
    let mut st: State = ctx.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    if !st.asked {
        st.asked = true;
        // A field with the keyboard would take the text.
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
    let pasted: Vec<String> =
        ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }).collect());
    for text in pasted {
        // The newest copy is what the window proposes.
        st.choice = (clipboard::take(app, ctx, &text) == Newest::Text).then(|| text_format(app)).flatten();
    }
    let have = formats(app);
    if !st.choice.as_ref().is_some_and(|c| have.contains(c)) {
        st.choice = have.first().cloned();
    }
    let mut paste = false;
    let mut cancel = false;
    crate::ndl_window::Window::new(crate::tl!("Paste Special"))
        .id(egui::Id::unique("Paste Special"))
        .open(open)
        .resizable(false)
        .default_width(380.0)
        .show(ctx, |ui| {
            let dim = Tokens::get().text_dim;
            if have.is_empty() {
                ui.label(RichText::new(crate::tl!("The clipboard holds nothing that can be pasted into a drawing.")).color(dim));
            } else {
                ui.label(crate::tl!("Paste as:"));
            }
            for (format, _, name, what) in FORMATS.iter().filter(|f| have.iter().any(|h| h == f.0)) {
                if ui.choice(st.choice.as_deref() == Some(*format), crate::i18n::t(name)).clicked() {
                    st.choice = Some((*format).to_string());
                }
                ui.indent(*format, |ui| ui.label(RichText::new(crate::i18n::t(what)).color(dim)));
            }
            ui.separator();
            // One row: on its own the layout would take all the height the window ever had.
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    paste = ui.add_enabled(!have.is_empty(), egui::Button::new(crate::tl!("  OK  "))).clicked();
                    cancel = ui.button(crate::tl!("Cancel")).clicked();
                });
            });
        });
    if paste || cancel {
        *open = false;
    }
    if *open {
        ctx.data_mut(|d| d.insert_temp(id, st));
        return;
    }
    ctx.data_mut(|d| d.remove::<State>(id));
    if paste && let Some(f) = st.choice {
        place(app, &f);
    }
}
