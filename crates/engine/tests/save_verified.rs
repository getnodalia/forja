//! SAVEVERIFIED saves the drawing, reads the file back from disk and compares it with what is in
//! memory, so "saved" means "saved without losing anything" and not just "bytes were written".

use forja_engine::Session;
use forja_engine::cmd::file::{IoHooks, SaveAs, set_io, set_verifier, set_write_as};
use forja_engine::doc::Drawing;
use serde_json::json;

fn install() {
    set_io(IoHooks {
        read: |b, name| forja_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| forja_io::write(d, name).map_err(|e| e.to_string()),
        plot: None,
    });
    set_write_as(|d, name, o: &SaveAs| {
        forja_io::write_with(d, name, &forja_io::SaveOptions { version: o.version, binary: o.binary }).map_err(|e| e.to_string())
    });
    set_verifier(forja_io::roundtrip::compare_json);
}

fn drawing() -> Session {
    let mut s = Session::empty();
    s.open_drawing(Drawing::new_metric(), "plan.dxf", None);
    for (cmd, p) in [
        ("line", json!({ "points": [[0, 0], [10, 5]] })),
        ("circle", json!({ "center": [3, 3], "radius": 2 })),
        ("wall", json!({ "path": [[0, 0], [5, 0], [5, 4]], "thickness": 0.2, "height": 3.0 })),
    ] {
        s.execute(cmd, &p).unwrap();
    }
    s
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("forja-verified-{}-{name}", std::process::id()))
}

#[test]
fn a_drawing_that_comes_back_whole_is_verified() {
    install();
    let mut s = drawing();
    let path = temp("whole.dxf");
    let r = s.execute("saveverified", &json!({ "path": path.to_string_lossy() })).unwrap();
    let on_disk = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_file(&path);
    assert_eq!(r["verified"], true, "{r}");
    assert_eq!(r["differences"], json!(0));
    assert_eq!(r["bytes"].as_u64(), Some(on_disk), "the report is about the file on disk");
    assert!(r["entities"].as_u64().unwrap_or(0) >= 3, "{r}");
}

#[test]
fn strict_passes_when_nothing_is_lost_and_the_next_run_keeps_the_name() {
    install();
    let mut s = drawing();
    let path = temp("strict.dxf");
    let r = s.execute("saveverified", &json!({ "path": path.to_string_lossy(), "strict": true })).unwrap();
    assert_eq!(r["verified"], true, "{r}");
    // Without a path it saves where the drawing now lives, and verifies that file again.
    s.execute("circle", &json!({ "center": [8, 8], "radius": 1 })).unwrap();
    let again = s.execute("saveverified", &json!({})).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(again["verified"], true, "{again}");
    assert_eq!(again["path"], r["path"]);
    assert!(again["entities"].as_u64() > r["entities"].as_u64());
}

#[test]
fn only_drawing_files_can_be_verified() {
    install();
    let mut s = drawing();
    let path = temp("shot.png");
    let err = s.execute("saveverified", &json!({ "path": path.to_string_lossy() })).unwrap_err().to_string();
    let _ = std::fs::remove_file(&path);
    assert!(err.contains("DXF") || err.contains("DWG"), "{err}");
}

#[test]
fn a_drawing_without_a_file_name_asks_for_one() {
    install();
    let mut s = Session::empty();
    s.open_drawing(Drawing::new_metric(), "Drawing1.dxf", None);
    assert!(s.execute("saveverified", &json!({})).is_err());
}
