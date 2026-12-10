//! A save that loses something is reported by SAVEVERIFIED, whatever the reason: here the writer
//! leaves the last line out of the file, as a faulty writer or a full disk could.

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, set_io, set_verifier};
use forja_engine::doc::{Drawing, EntityKind};
use serde_json::json;

fn install() {
    set_io(IoHooks {
        read: |b, name| forja_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| {
            let mut copy = d.clone();
            if let Some(h) = copy.model.iter().filter(|e| matches!(e.kind, EntityKind::Line(_))).map(|e| e.handle).last() {
                copy.model.remove(h);
            }
            forja_io::write(&copy, name).map_err(|e| e.to_string())
        },
        plot: None,
    });
    set_verifier(forja_io::roundtrip::compare_json);
}

fn session() -> Session {
    let mut s = Session::empty();
    s.open_drawing(Drawing::new_metric(), "plan.dxf", None);
    s.execute("line", &json!({ "points": [[0, 0], [10, 5]] })).unwrap();
    s.execute("line", &json!({ "points": [[0, 1], [10, 6]] })).unwrap();
    s
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("forja-verified-loss-{}-{name}", std::process::id()))
}

#[test]
fn a_file_that_lost_an_entity_is_not_verified_and_says_which() {
    install();
    let mut s = session();
    let path = temp("lost.dxf");
    let r = s.execute("saveverified", &json!({ "path": path.to_string_lossy() })).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(r["verified"], false, "{r}");
    assert_eq!(r["lost"], 1, "{r}");
    assert!(r["list"].to_string().contains("LINE"), "{r}");
}

#[test]
fn strict_turns_a_loss_into_an_error_that_names_it() {
    install();
    let mut s = session();
    let path = temp("strict.dxf");
    let err = s.execute("saveverified", &json!({ "path": path.to_string_lossy(), "strict": true })).unwrap_err().to_string();
    let _ = std::fs::remove_file(&path);
    assert!(err.contains("LINE") && err.to_lowercase().contains("lost"), "{err}");
}
