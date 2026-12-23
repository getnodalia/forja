//! Saving a drawing that takes long to write. In a test binary of its own: the file formats are
//! installed once per process.

#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, set_io};
use forja_engine::doc::{Common, EntityKind, RawTag, Space, Unknown};
use forja_ui_egui::closing::Choice;
use forja_ui_egui::{CadApp, Services, save_loss};
use serde_json::json;

/// A drawing that takes a while to write: Save returns at once and drawing goes on, what is
/// drawn meanwhile stays unsaved, and closing waits for the file.
#[test]
fn a_slow_save_leaves_the_window_free_and_closing_waits_for_it() {
    const SLOW: Duration = Duration::from_millis(900);
    set_io(IoHooks {
        read: |_, _| Err("not read here".into()),
        write: |_, _| {
            std::thread::sleep(SLOW);
            Ok(b"0\nEOF\n".to_vec())
        },
        plot: None,
    });
    let dir = std::env::temp_dir().join(format!("forja-slow-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Slow.dxf");
    let mut app = CadApp::new(Session::new(), Services::default());
    app.session.cmdline("circle 4,4 1").unwrap();
    app.session.docs[0].path = Some(path.to_string_lossy().into_owned());

    let t = Instant::now();
    app.start("qsave");
    assert!(t.elapsed() < SLOW, "Save must not wait for the file");
    assert!(app.saving() && !path.exists());
    app.start("qsave");
    assert!(t.elapsed() < SLOW, "the same drawing is not written twice");
    while app.saving() && t.elapsed() < Duration::from_secs(20) {
        app.finish_saving();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(path.exists() && !app.session.docs[0].is_dirty());

    // Drawing on while it is written, then closing with Save: the last circle is saved too.
    app.session.cmdline("circle 8,8 1").unwrap();
    app.start("qsave");
    assert!(app.saving());
    app.session.cmdline("circle 9,9 1").unwrap();
    app.request_close(None);
    assert_eq!(app.close_prompt(), Some("Slow.dxf"), "the last circle is not in the file");
    app.answer_close(Choice::Save);
    assert!(app.closing.is_none() && app.session.docs.is_empty() && !app.saving());

    // A programmatic save answers once the file is there.
    app.session.new_drawing(false);
    let other = dir.join("Now.dxf");
    app.run("saveas", json!({ "path": other.to_string_lossy() })).unwrap();
    assert!(other.exists());

    // A save that loses content is written in the background too, once the person agreed.
    let lossy = dir.join("Lossy.dwg");
    app.session.docs[0].path = Some(lossy.to_string_lossy().into_owned());
    let mline = EntityKind::Unknown(Unknown { dxf_type: "MLINE".into(), tags: vec![RawTag { code: 8, value: "0".into() }] });
    app.session.doc_mut().unwrap().add(&Space::Model, Common::default(), mline).unwrap();
    app.start("qsave");
    let t = Instant::now();
    app.answer_save_loss(save_loss::Choice::SaveAnyway);
    assert!(t.elapsed() < SLOW && app.saving(), "agreeing to the loss must not wait for the file");
    app.settle_saves(None).unwrap();
    assert!(lossy.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
