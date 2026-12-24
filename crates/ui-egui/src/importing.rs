// SPDX-License-Identifier: MIT OR Apache-2.0
//! Importing large IFC files without freezing the window. IFCIN asked for from a menu reads the
//! file on a worker thread while a card names it, then draws it into the drawing it was asked for,
//! once that drawing is active and no command is running. The web build has no threads, and calls
//! with parameters (scripts, the control channel, MCP) answer when done, as they always did.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use forja_engine::cmd::{StagedIfc, ifc_scale, stage_ifc};
use serde_json::{Value, json};

use crate::CadApp;

struct Job {
    path: String,
    /// The drawing it goes into ([`forja_engine::DocState::uid`]).
    uid: u64,
    rx: Receiver<StagedIfc>,
    read: Option<StagedIfc>,
}

/// The IFC files being read or waiting to be drawn, oldest first.
#[derive(Default)]
pub struct Importing {
    jobs: Vec<Job>,
}

impl Importing {
    /// Whether any file is still being read or waits to be drawn.
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    fn label(&self) -> Option<String> {
        let first = self.jobs.first()?;
        let path = std::path::Path::new(&first.path);
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        Some(crate::tf!("Importing {name}...", name = name))
    }

    pub(crate) fn show(&self, ctx: &egui::Context) {
        let Some(label) = self.label() else { return };
        crate::opening::card(ctx, "cc_importing", egui::Align2::CENTER_CENTER, egui::vec2(0.0, 56.0), label);
    }
}

impl CadApp {
    /// IFCIN for a file picked by the person.
    pub(crate) fn import_ifc(&mut self, path: String) -> Result<Value, String> {
        let metres = ifc_scale(&self.session).map_err(|e| e.to_string())?;
        let uid = self.session.state().map(|s| s.uid).map_err(|e| e.to_string())?;
        let (tx, rx) = channel();
        let p = path.clone();
        std::thread::Builder::new()
            .name("forja-import".into())
            .spawn(move || {
                let _ = tx.send(StagedIfc::read(&p, metres));
            })
            .map_err(|e| format!("ifcin: {path}: could not start a reader thread: {e}"))?;
        self.importing.jobs.push(Job { path, uid, rx, read: None });
        Ok(Value::Null)
    }

    /// Draw the files that have been read. Called every frame.
    pub fn finish_importing(&mut self) {
        let mut lost = Vec::new();
        self.importing.jobs.retain_mut(|job| {
            if job.read.is_none() {
                match job.rx.try_recv() {
                    Ok(f) => job.read = Some(f),
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => {
                        lost.push(format!("ifcin: {}: the file could not be read", job.path));
                        return false;
                    }
                }
            }
            true
        });
        for e in lost {
            self.session.echo(e.clone());
            self.set_status(e);
        }
        let Some(job) = self.importing.jobs.first() else { return };
        if job.read.is_none() {
            return;
        }
        if !self.session.docs.iter().any(|d| d.uid == job.uid) {
            let gone = self.importing.jobs.remove(0);
            let e = format!("ifcin: {}: the drawing it was for is closed", gone.path);
            self.session.echo(e.clone());
            self.set_status(e);
            return;
        }
        if self.session.running.is_some() || self.session.state().map(|s| s.uid).ok() != Some(job.uid) {
            return;
        }
        let job = self.importing.jobs.remove(0);
        if let Some(f) = job.read {
            stage_ifc(&mut self.session, f);
        }
        if let Err(e) = self.run("ifcin", json!({ "path": job.path })) {
            self.session.echo(e.clone());
            self.set_status(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use forja_engine::Session;
    use serde_json::json;

    use crate::{CadApp, Services};

    fn wait(app: &mut CadApp) {
        let t = Instant::now();
        while app.importing.busy() && t.elapsed() < Duration::from_secs(20) {
            app.finish_importing();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A picked IFC file is read in the background and drawn when ready; a bad one is reported.
    #[test]
    fn a_picked_ifc_is_read_in_the_background_and_then_drawn() {
        let mut source = Session::new();
        source.execute("wall", &json!({ "path": [[0, 0], [5, 0]], "thickness": 0.25, "height": 3.0 })).unwrap();
        let path = std::env::temp_dir().join(format!("forja-import-{}.ifc", std::process::id()));
        source.execute("ifcout", &json!({ "path": path })).unwrap();
        let mut app = CadApp::new(Session::new(), Services::default());
        let p = path.to_string_lossy().to_string();
        app.import_ifc(p.clone()).unwrap();
        assert!(app.importing.busy());
        let before = app.session.state().unwrap().drawing().entity_count();
        wait(&mut app);
        assert!(!app.importing.busy());
        assert!(app.session.state().unwrap().drawing().entity_count() > before);

        std::fs::write(&path, "not ifc").unwrap();
        app.import_ifc(p.clone()).unwrap();
        wait(&mut app);
        let (msg, _) = app.status.clone().unwrap_or_default();
        assert!(msg.contains("ifcin"), "{msg}");
        let _ = std::fs::remove_file(&path);
    }
}
