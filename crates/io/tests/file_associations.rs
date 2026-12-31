//! The files Forja opens are the files its installers say it opens: the Linux MIME package and
//! desktop entry, the macOS document types and the Windows registrations name the same
//! extensions, and each of them really opens.

use std::path::Path;

use forja_doc::{Common, Drawing, EntityKind, Format, Line, Space};
use forja_geom::Vec3;
use forja_io::{read, write};

/// What a double-click in the file manager is meant to open, with the MIME type the desktop
/// entry declares for it.
const ASSOCIATED: &[(&str, &str)] = &[("dxf", "image/vnd.dxf"), ("dwg", "image/vnd.dwg"), ("for", "application/x-forja")];

fn packaging(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging").join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

#[test]
fn every_installer_names_every_associated_extension() {
    let mime = packaging("linux/dev.danielmiguelt.Forja.mime.xml");
    let plist = packaging("macos/Info.plist.in");
    let wix = packaging("windows/forja.wxs");
    for (ext, _) in ASSOCIATED {
        assert!(mime.contains(&format!("pattern=\"*.{ext}\"")), "mime.xml: .{ext}");
        assert!(plist.contains(&format!("<string>{ext}</string>")), "Info.plist.in: .{ext}");
        assert!(wix.contains(&format!("Name=\".{ext}\"")) || wix.contains(&format!("\\.{ext}\\")), "forja.wxs: .{ext}");
    }
}

#[test]
fn the_desktop_entry_lists_the_mime_type_of_every_associated_extension() {
    let desktop = packaging("linux/dev.danielmiguelt.Forja.desktop");
    let line = desktop.lines().find_map(|l| l.strip_prefix("MimeType=")).expect("MimeType=");
    for (ext, mime) in ASSOCIATED {
        assert!(line.split(';').any(|m| m == *mime), ".{ext}: {mime}");
    }
}

#[test]
fn every_associated_extension_is_one_forja_reads_and_writes() {
    for (ext, _) in ASSOCIATED {
        let name = format!("drawing.{ext}");
        let format = Format::from_path(&name).unwrap_or_else(|| panic!("{name}"));
        // `.for` is another name for a DWG drawing.
        assert_eq!(format.extension(), if *ext == "for" { "dwg" } else { *ext });
        assert!(Format::READ.contains(&format) && Format::WRITE.contains(&format), ".{ext}");
        // Whatever the case the file manager hands over.
        assert_eq!(Format::from_path(name.to_uppercase()), Some(format));
    }
}

#[test]
#[cfg(not(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))))]
fn every_associated_format_opens_again_with_its_line() {
    let mut d = Drawing::new_metric();
    let line = EntityKind::Line(Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(30.0, 40.0, 0.0) });
    d.add(&Space::Model, Common::default(), line).unwrap();
    for (ext, _) in ASSOCIATED {
        let name = format!("drawing.{ext}");
        let bytes = write(&d, &name).unwrap_or_else(|e| panic!(".{ext}: {e}"));
        let again = read(&bytes, &name).unwrap_or_else(|e| panic!(".{ext}: {e}"));
        let lines: Vec<_> = again.model.iter().filter_map(|e| if let EntityKind::Line(l) = &e.kind { Some(l.b) } else { None }).collect();
        assert_eq!(lines.len(), 1, ".{ext}");
        assert!((lines[0].x - 30.0).abs() < 1e-9 && (lines[0].y - 40.0).abs() < 1e-9, ".{ext}: {:?}", lines[0]);
    }
}
