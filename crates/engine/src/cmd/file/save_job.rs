// SPDX-License-Identifier: MIT OR Apache-2.0
//! A save in three steps: take what is saved ([`prepare`], needs the session), write it
//! ([`Job::write`], the slow part, needs no session) and mark the drawing saved ([`finish`]).
//! QSAVE and SAVEAS run the three in a row ([`run`]). An interface runs the middle one on a worker
//! thread ([`Session::save_in_background`]), so a drawing that takes seconds to write leaves the window alive: a DWG of
//! 347,000 objects takes eight.
//!
//! What is saved is the drawing as it was when the save started. Changes made while it is written
//! stay unsaved changes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use forja_doc::{Drawing, HVal};
use serde_json::{Value, json};

use super::super::{bad, str_param};
use super::{
    SaveAs, Version, drawing_version, drops_unknown, file_name, is_drawing_file, is_dxf, is_dxf_file, new_folder, not_saved_as, report_fonts,
    report_new_folder, report_not_saved, report_sat_text_dropped, save_options, store, write_bytes,
};
use crate::{Result, Session};

/// The save asked for: which command, to which file, how.
#[derive(Clone, Debug)]
pub(super) struct Asked {
    cmd: &'static str,
    path: String,
    opts: SaveAs,
}

impl Asked {
    /// QSAVE of the active drawing: `{path?}`, by default its own file, as binary as it was.
    pub(super) fn qsave(s: &Session, p: &Value) -> Result<Self> {
        let st = s.state()?;
        let path = match str_param(p, "path") {
            Some(p) => p.to_string(),
            None => st.path.clone().ok_or_else(|| bad("qsave", "drawing has no file name yet; use saveas {path}"))?,
        };
        let opts = SaveAs { binary: st.binary_dxf && is_dxf(&path), ..SaveAs::default() };
        Ok(Self { cmd: "qsave", path, opts })
    }

    /// SAVEAS: `{path, version?, binary?, portableFonts?}`.
    pub(super) fn saveas(p: &Value) -> Result<Self> {
        let path = str_param(p, "path").ok_or_else(|| bad("saveas", "`path` is required"))?.to_string();
        Ok(Self { cmd: "saveas", path, opts: save_options("saveas", p)? })
    }
}

/// A save ready to be written: the drawing as it is now, and what the file won't keep of it.
#[derive(Clone)]
struct Job {
    asked: Asked,
    uid: u64,
    doc: Arc<Drawing>,
    version: Version,
    lost: BTreeMap<String, usize>,
    folder: Option<String>,
}

/// A save being written on a worker thread.
pub struct Running {
    job: Job,
    thread: std::thread::JoinHandle<Result<usize>>,
}

/// A save written in the background that has ended.
#[derive(Debug)]
pub struct Ended {
    /// The drawing saved ([`crate::DocState::uid`]); it may have been closed meanwhile.
    pub uid: u64,
    pub path: String,
    pub result: Result<Value>,
}

/// Take what `asked` saves of the active drawing.
fn prepare(s: &Session, asked: Asked) -> Result<Job> {
    if s.doc()?.refedit.is_some() {
        return Err(bad(asked.cmd, "A block reference is being edited in place: finish with REFCLOSE (Save or Discard) before saving."));
    }
    let st = s.state()?;
    // A drawing file is the drawing outside the Block Editor; an image is what is shown.
    let doc = if is_drawing_file(&asked.path) { st.drawing().clone() } else { st.doc.clone() };
    // What the file will hold depends on the version it is saved as (the data store from 2013).
    // QSAVE takes no `version` and keeps the drawing's own; SAVEAS writes the one asked for.
    let version = asked.opts.version.unwrap_or_else(|| drawing_version(s, &asked.path));
    let lost = if drops_unknown(&asked.path) {
        not_saved_as(&st.doc, version)
    } else if is_dxf_file(&asked.path) && version >= Version::R2013 {
        forja_doc::foreign::sat_text_dropped(&doc)
    } else {
        BTreeMap::new()
    };
    let folder = new_folder(&asked.path);
    Ok(Job { uid: st.uid, asked, doc, version, lost, folder })
}

impl Job {
    /// Write the file; returns its size. The slow part, on any thread.
    fn write(&self) -> Result<usize> {
        let bytes = write_bytes(&self.doc, self.asked.cmd, &self.asked.path, &self.asked.opts)?;
        store(&self.asked.path, &bytes)?;
        Ok(bytes.len())
    }
}

/// Mark the drawing saved under the file just written, and report what the file could not keep.
///
/// If writing failed the drawing keeps its unsaved changes, file name and title. On the web a
/// started download counts as saved: the browser owns the file from there (we can't see whether the
/// user keeps it), and the name stays so a later QSAVE downloads the drawing again under it. An
/// image or PDF export (SVG, PNG, PDF) only stores the file: the drawing keeps its name, title and
/// unsaved changes, so closing still asks.
fn finish(s: &mut Session, job: &Job, written: Result<usize>) -> Result<Value> {
    let bytes = written?;
    let Job { asked: Asked { cmd, path, opts }, uid, doc, version, lost, folder } = job;
    let mut r = json!({ "path": path, "bytes": bytes });
    if cfg!(target_arch = "wasm32") {
        // On the web the result also names the file the browser downloaded.
        r["download"] = json!(file_name(path));
    }
    let drawing_file = is_drawing_file(path);
    if drawing_file && let Some(st) = s.docs.iter_mut().find(|st| st.uid == *uid) {
        st.saved = doc.clone();
        st.path = Some(path.clone());
        st.title = file_name(path);
        st.binary_dxf = opts.binary;
        // A BEgin group still open when the drawing is saved ends there.
        st.end_undo_group();
        // The version goes into the drawing's `$ACADVER`, so later saves (QSAVE) write it again.
        if let Some(v) = opts.version
            && st.drawing().header.get("ACADVER").and_then(HVal::as_str) != Some(v.code())
        {
            let unchanged = Arc::ptr_eq(st.drawing(), doc);
            Arc::make_mut(st.drawing_arc_mut()).header.set_str("ACADVER", v.code());
            if unchanged {
                st.saved = st.drawing().clone();
            }
        }
    }
    if *cmd == "saveas" && drawing_file {
        r["version"] = json!(version.year());
        r["binary"] = json!(opts.binary);
        r["portableFonts"] = json!(opts.portable_fonts);
    }
    report_new_folder(s, &mut r, folder.clone());
    if drops_unknown(path) {
        report_not_saved(s, &mut r, lost);
    } else {
        report_sat_text_dropped(s, &mut r, lost);
    }
    if drawing_file {
        report_fonts(s, &mut r, *uid, doc);
    }
    Ok(r)
}

/// How long a background save is waited for before the interface goes on: a small drawing is written
/// before the next frame, and then nothing needs to say that it is being saved.
const PATIENCE: Duration = Duration::from_millis(120);

/// Save the active drawing: now, or on a worker thread when the interface asked for that
/// ([`Session::save_in_background`]) and it takes longer than [`PATIENCE`]. Its result is then
/// `{path, saving: true}`, and the outcome comes from [`poll`].
pub(super) fn run(s: &mut Session, asked: Asked) -> Result<Value> {
    // An older save still being written must not land on top of this one.
    settle(s);
    let job = prepare(s, asked)?;
    if !s.save_in_background {
        let written = job.write();
        return finish(s, &job, written);
    }
    start(s, job, PATIENCE)
}

/// Write `job` on a worker thread, waiting up to `patience` for it. The web has no threads: there
/// it is written before this returns.
fn start(s: &mut Session, job: Job, patience: Duration) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let work = job.clone();
        if let Ok(thread) = std::thread::Builder::new().name("forja-save".into()).spawn(move || work.write()) {
            let started = std::time::Instant::now();
            while !thread.is_finished() && started.elapsed() < patience {
                std::thread::sleep(Duration::from_millis(2));
            }
            if thread.is_finished() {
                let written = joined(&job, thread);
                return finish(s, &job, written);
            }
            let path = job.asked.path.clone();
            s.saves.push(Running { job, thread });
            return Ok(json!({ "path": path, "saving": true }));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = patience;
    // No thread to write on: write here.
    let written = job.write();
    finish(s, &job, written)
}

fn joined(job: &Job, thread: std::thread::JoinHandle<Result<usize>>) -> Result<usize> {
    thread.join().unwrap_or_else(|_| Err(bad("save", format!("{}: the drawing could not be written", job.asked.path))))
}

fn join(s: &mut Session, run: Running) {
    let Running { job, thread } = run;
    let written = joined(&job, thread);
    let result = finish(s, &job, written);
    s.saves_ended.push(Ended { uid: job.uid, path: job.asked.path, result });
}

/// The saves that have ended since the last call, their drawings marked saved.
pub fn poll(s: &mut Session) -> Vec<Ended> {
    while let Some(i) = s.saves.iter().position(|r| r.thread.is_finished()) {
        let run = s.saves.remove(i);
        join(s, run);
    }
    std::mem::take(&mut s.saves_ended)
}

/// Wait until no save is being written. [`poll`] still reports each one.
pub fn settle(s: &mut Session) {
    while !s.saves.is_empty() {
        let run = s.saves.remove(0);
        join(s, run);
    }
}

/// The files being written.
pub fn writing(s: &Session) -> impl Iterator<Item = &str> {
    s.saves.iter().map(|r| r.job.asked.path.as_str())
}

/// Whether the active drawing, as it is now, is being written to its own file: saving it again
/// would write the same file twice.
pub fn already_saving(s: &Session) -> bool {
    s.state().is_ok_and(|st| {
        s.saves.iter().any(|r| r.job.uid == st.uid && Some(&r.job.asked.path) == st.path.as_ref() && Arc::ptr_eq(&r.job.doc, st.drawing()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(path: &str) -> Asked {
        Asked { cmd: "saveas", path: path.into(), opts: SaveAs::default() }
    }

    #[test]
    fn a_failed_write_keeps_the_unsaved_changes_and_a_written_one_clears_them() {
        let mut s = Session::new();
        s.cmdline("circle 4,4 1").unwrap();
        let title = s.state().unwrap().title.clone();
        let job = prepare(&s, asked("a/Owned.dxf")).unwrap();

        // The file route is unavailable or fails (the web without a download): no success, still dirty.
        assert!(finish(&mut s, &job, Err(bad("save", "no download"))).is_err());
        let st = s.state().unwrap();
        assert!(st.is_dirty(), "a save that delivered nothing must keep the unsaved state");
        assert_eq!((st.path.as_deref(), st.title.as_str()), (None, title.as_str()));

        // The file route took the bytes (written, or a download started): saved under that name.
        let r = finish(&mut s, &job, Ok(6)).unwrap();
        assert_eq!((&r["path"], &r["bytes"]), (&json!("a/Owned.dxf"), &json!(6)));
        let st = s.state().unwrap();
        assert!(!st.is_dirty());
        assert_eq!((st.path.as_deref(), st.title.as_str()), (Some("a/Owned.dxf"), "Owned.dxf"));
    }

    /// Drawing on while the file is written: what was drawn meanwhile is not in the file, so it
    /// stays unsaved; the drawing the file belongs to is the one that was saved, not the active one.
    #[test]
    fn changes_made_while_writing_stay_unsaved() {
        let mut s = Session::new();
        s.cmdline("circle 4,4 1").unwrap();
        let uid = s.state().unwrap().uid;
        let mut a = asked("a/Owned.dxf");
        a.opts.version = Some(Version::R2010);
        let job = prepare(&s, a).unwrap();
        s.cmdline("circle 8,8 1").unwrap();
        s.new_drawing(false);
        s.cmdline("circle 1,1 1").unwrap();
        finish(&mut s, &job, Ok(6)).unwrap();

        let saved = s.docs.iter().find(|d| d.uid == uid).unwrap();
        assert_eq!(saved.path.as_deref(), Some("a/Owned.dxf"));
        assert!(saved.is_dirty(), "the second circle is not in the file");
        assert_eq!((saved.saved.model.len(), saved.doc.model.len()), (1, 2));
        assert_eq!(saved.doc.header.get("ACADVER").and_then(HVal::as_str), Some(Version::R2010.code()));
        let active = s.state().unwrap();
        assert!(active.uid != uid && active.path.is_none() && active.is_dirty());
    }

    /// A background save whose drawing was closed meanwhile ends without touching another one, and
    /// is reported once.
    #[test]
    fn a_background_save_reports_how_it_ended() {
        let mut s = Session::new();
        assert!(Asked::qsave(&s, &Value::Null).is_err(), "no file name yet");
        s.cmdline("circle 4,4 1").unwrap();
        let uid = s.state().unwrap().uid;
        let nowhere = "\0/Owned.dxf";
        let job = prepare(&s, asked(nowhere)).unwrap();
        s.saves.push(Running { job, thread: std::thread::spawn(|| Err(bad("save", "disk full"))) });
        assert_eq!(writing(&s).collect::<Vec<_>>(), [nowhere]);
        assert!(!already_saving(&s), "it is not this drawing's own file");
        s.execute("close", &json!({})).unwrap();
        settle(&mut s);
        assert_eq!(writing(&s).count(), 0);
        let ended = poll(&mut s);
        assert_eq!(ended.len(), 1);
        assert_eq!((ended[0].uid, ended[0].path.as_str()), (uid, nowhere));
        assert!(ended[0].result.is_err());
        assert!(poll(&mut s).is_empty());
    }

    /// Saving again while the same drawing is written: nothing to do until it changes, and an older
    /// save never lands on top of a newer one.
    #[test]
    fn a_save_waits_for_the_one_being_written() {
        let mut s = Session::new();
        s.cmdline("circle 4,4 1").unwrap();
        // Inside a file, not a folder: the last save below fails whether or not another test of this
        // process has registered the file formats.
        let path = format!("{}/Cargo.toml/Owned.dxf", env!("CARGO_MANIFEST_DIR"));
        let job = prepare(&s, asked(&path)).unwrap();
        finish(&mut s, &job, Ok(6)).unwrap();
        let (write, written) = std::sync::mpsc::channel::<()>();
        s.saves.push(Running {
            job,
            thread: std::thread::spawn(move || {
                // Written only once the test says so, however slow the machine is.
                let _ = written.recv();
                std::thread::sleep(Duration::from_millis(60));
                Ok(6)
            }),
        });
        assert!(already_saving(&s));
        s.cmdline("circle 8,8 1").unwrap();
        assert!(!already_saving(&s), "the drawing changed since");
        assert!(poll(&mut s).is_empty(), "still being written");
        // The next save (it fails) first lets the older one end.
        write.send(()).unwrap();
        assert!(s.execute("qsave", &json!({})).is_err());
        assert_eq!(writing(&s).count(), 0);
        assert_eq!(poll(&mut s).len(), 1);
        assert!(s.state().unwrap().is_dirty());
    }
}
