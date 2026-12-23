//! Saving drawings without freezing the window. A save the person asks for (Save, Save As, typed
//! QSAVE) that takes more than a moment is written on a worker thread
//! ([`forja_engine::cmd::file::save_job`]); a card names the file while it is written, and drawing
//! goes on meanwhile. Closing a drawing or the app waits for it. Programmatic saves (the control
//! channel, MCP, scripts, LISP) answer once the file is written, as they always did.

use forja_engine::cmd::file::save_job;
use serde_json::Value;

use crate::CadApp;

impl CadApp {
    /// Run a save the person asked for: `run` executes the command.
    pub(crate) fn save_for_user<T>(&mut self, run: impl FnOnce(&mut forja_engine::Session) -> T) -> T {
        self.session.save_in_background = true;
        let r = run(&mut self.session);
        self.session.save_in_background = false;
        r
    }

    /// QSAVE as the person asked for it. Asking again for what is already being written does nothing.
    pub(crate) fn user_save(&mut self) -> Result<Value, String> {
        if save_job::already_saving(&self.session) {
            return Ok(Value::Null);
        }
        let r = self.save_for_user(|s| s.start("qsave")).map(|()| Value::Null).map_err(|e| e.to_string());
        if let Err(e) = &r {
            self.session.echo(e.clone());
        }
        r
    }

    /// Whether a drawing is being written.
    pub fn saving(&self) -> bool {
        save_job::writing(&self.session).next().is_some()
    }

    /// Report the background saves that failed. Called every frame.
    pub fn finish_saving(&mut self) {
        for ended in save_job::poll(&mut self.session) {
            if let Err(e) = ended.result {
                self.save_failed(e.to_string());
            }
        }
    }

    /// Wait for the drawings being written. The error of the save of the drawing `uid`, if it failed.
    pub fn settle_saves(&mut self, uid: Option<u64>) -> Result<(), String> {
        save_job::settle(&mut self.session);
        let mut own = Ok(());
        for ended in save_job::poll(&mut self.session) {
            if let Err(e) = ended.result {
                if Some(ended.uid) == uid {
                    own = Err(e.to_string());
                } else {
                    self.save_failed(e.to_string());
                }
            }
        }
        own
    }

    fn save_failed(&mut self, e: String) {
        self.session.echo(e.clone());
        self.set_status(e);
    }
}

/// The card that names the file being written, over the drawing, above the command line.
pub fn show(app: &CadApp, ctx: &egui::Context) {
    let mut files = save_job::writing(&app.session);
    let Some(path) = files.next() else { return };
    let name = std::path::Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy());
    crate::opening::card(ctx, "cc_saving", egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -132.0), crate::tf!("Saving {name}...", name = name));
}
