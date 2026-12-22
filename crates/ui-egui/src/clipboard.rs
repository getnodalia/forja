//! The system clipboard: Cut/Copy/Paste key presses, and the drawing clipboard mirrored as DXF
//! text so it can be pasted into another Forja window.
//!
//! egui turns Cmd/Ctrl+C, X and V into `Copy`, `Cut` and `Paste(text)` events instead of key
//! presses, so the clipboard shortcuts are read from those. A `Paste` arrives only when the system
//! clipboard holds text; every copy therefore puts its DXF text there.

use std::hash::{DefaultHasher, Hash, Hasher};

use forja_engine::cmd::clipboard;

use crate::CadApp;

/// egui memory: the clipboard copy last mirrored, and the hash of the text it became.
fn serial_id() -> egui::Id {
    egui::Id::unique("cc_clipboard_serial")
}
fn text_id() -> egui::Id {
    egui::Id::unique("cc_clipboard_text")
}

/// Line endings normalised (pasted text arrives with `\n`), so our own text is recognised.
fn hash(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.replace("\r\n", "\n").hash(&mut h);
    h.finish()
}

/// What a pasted text shows to be the newest copy on the system clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Newest {
    /// The drawing clipboard: this Forja's last copy, or another's, which is the clipboard now.
    Objects,
    /// Text copied in another program, kept in the session for PASTESPEC.
    Text,
    /// Text that may be older than the last copy, which could not be put on the system clipboard.
    Unknown,
}

/// Take the system clipboard's text: DXF from another Forja becomes the clipboard, and any other
/// text is kept for PASTESPEC.
pub(crate) fn take(app: &mut CadApp, ctx: &egui::Context, text: &str) -> Newest {
    let h = hash(text);
    let ours = ctx.data(|d| d.get_temp::<u64>(text_id()));
    if ours == Some(h) {
        app.session.clipboard_text = None;
        return Newest::Objects;
    }
    if clipboard::load_system_text(&mut app.session, text) {
        ctx.data_mut(|d| d.insert_temp(text_id(), h));
        app.session.clipboard_text = None;
        return Newest::Objects;
    }
    app.session.clipboard_text = Some(text.to_string()).filter(|t| !t.trim().is_empty());
    match &app.session.clipboard_text {
        None => Newest::Unknown,
        Some(_) if ours.is_some() || app.session.clipboard.is_empty() => Newest::Text,
        Some(_) => Newest::Unknown,
    }
}

/// Put a new copy (COPYCLIP, CUTCLIP, COPYBASE from anywhere) on the system clipboard, once.
pub fn mirror(app: &CadApp, ctx: &egui::Context) {
    let Some(src) = &app.session.clipboard_source else { return };
    if src.uid.is_none() || ctx.data(|d| d.get_temp::<u64>(serial_id())) == Some(src.serial) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(serial_id(), src.serial));
    match clipboard::system_text(&app.session) {
        Some(text) => {
            ctx.data_mut(|d| d.insert_temp(text_id(), hash(&text)));
            ctx.copy_text(text);
        }
        None => ctx.data_mut(|d| d.remove::<u64>(text_id())),
    }
}

/// The longest answer pasted into the command line.
const MAX_ANSWER: usize = 4096;

/// The commands the Cut/Copy/Paste events of this frame ask for. Pasted DXF text that isn't our
/// own last copy (another Forja's) becomes the clipboard first; text from another program goes to
/// the command that is asking, or into the drawing as a table or multiline text.
pub fn shortcut_commands(app: &mut CadApp, ctx: &egui::Context) -> Vec<&'static str> {
    let (events, shift) = ctx.input(|i| {
        let ev: Vec<egui::Event> =
            i.events.iter().filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_))).cloned().collect();
        (ev, i.modifiers.shift)
    });
    let mut out = Vec::new();
    for e in events {
        match e {
            egui::Event::Copy => out.push(if shift { "copybase" } else { "copyclip" }),
            egui::Event::Cut => out.push("cutclip"),
            // The Paste Special window reads it.
            egui::Event::Paste(_) if app.ui.dialog.as_deref() == Some(crate::pastedlg::DIALOG) => {}
            egui::Event::Paste(text) => {
                let newest = take(app, ctx, &text);
                if shift {
                    out.push("pasteblock");
                } else if newest != Newest::Text {
                    out.push("pasteclip");
                } else if app.session.prompting() {
                    // A command that asks for something takes the text as its answer, to look over
                    // before Enter.
                    let line = text.trim().lines().next().unwrap_or_default();
                    app.cmd.buffer.extend(line.chars().filter(|c| !c.is_control()).take(MAX_ANSWER));
                } else if let Some(format) = crate::pastedlg::text_format(app) {
                    crate::pastedlg::place(app, &format);
                }
            }
            _ => {}
        }
    }
    out
}
