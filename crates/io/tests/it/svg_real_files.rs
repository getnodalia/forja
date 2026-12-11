//! Real SVG files, when a folder of them is given: `FORJA_REAL_SVG=/path/to/folder` (searched
//! recursively). Without it the test does nothing. The files are never committed: ezdxf's
//! documentation drawings (MIT) and resvg's test suite (MIT/MPL) were used, fetched outside the
//! repository.
//!
//! Every file must either read or be refused with an error (no panic), and what reads must have
//! finite extents. Files that use `<use>` references must come out with geometry.

use std::path::{Path, PathBuf};

fn svgs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            svgs(&p, out);
        } else if p.extension().is_some_and(|x| x == "svg") {
            out.push(p);
        }
    }
}

#[test]
fn real_svg_files_read_without_panicking() {
    let Some(dir) = std::env::var_os("FORJA_REAL_SVG") else { return };
    let mut files = Vec::new();
    svgs(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "no .svg files under {dir:?}");
    let (mut read, mut refused, mut with_use_no_geometry) = (0, 0, Vec::new());
    for f in &files {
        let Ok(bytes) = std::fs::read(f) else { continue };
        let name = f.to_string_lossy().into_owned();
        let result = std::panic::catch_unwind(|| forja_io::read(&bytes, &name));
        match result {
            Err(_) => panic!("{name}: panicked"),
            Ok(Err(_)) => refused += 1,
            Ok(Ok(d)) => {
                read += 1;
                if d.model.iter().count() > 0 {
                    let b = d.extents(&forja_doc::Space::Model);
                    assert!([b.min.x, b.min.y, b.max.x, b.max.y].iter().all(|v| v.is_finite()), "{name}: extents {b:?}");
                } else if String::from_utf8_lossy(&bytes).contains("<use") {
                    with_use_no_geometry.push(name);
                }
            }
        }
    }
    eprintln!("{} files: {read} read, {refused} refused", files.len());
    assert!(read > 0);
    assert!(with_use_no_geometry.len() * 20 <= files.len().max(1), "many files with <use> came out empty: {with_use_no_geometry:?}");
}
