//! Image editing survives save and reopen: an inverted clip boundary (IMAGECLIP), and the
//! drawing's IMAGEFRAME, IMAGEQUALITY and WIPEOUTFRAME (RASTERVARIABLES and WIPEOUTVARIABLES).

use forja_doc::{Common, Drawing, EntityKind, Image, Space, Wipeout};
use forja_geom::{Vec2, Vec3};
use forja_io::{SaveOptions, Version};
use forja_render::IMAGE_QUALITY;
use nodalia_dxf::{Tag, records, sections};

fn image(clip: &[(f64, f64)], inverted: bool) -> Image {
    Image {
        insert: Vec3::new(5.0, 5.0, 0.0),
        u: Vec3::new(2.0, 0.0, 0.0),
        v: Vec3::new(0.0, 2.0, 0.0),
        size: Vec2::new(8.0, 6.0),
        path: "a.png".into(),
        name: "a".into(),
        clip: clip.iter().map(|(x, y)| Vec2::new(*x, *y)).collect(),
        clipping: true,
        clip_inverted: inverted,
        ..Image::default()
    }
}

fn drawing(i: Image) -> Drawing {
    let mut d = Drawing::default();
    d.add(&Space::Model, Common::default(), EntityKind::Image(i)).unwrap();
    d
}

fn read_image(d: &Drawing) -> Image {
    d.model.iter().find_map(|e| if let EntityKind::Image(i) = &e.kind { Some(i.clone()) } else { None }).unwrap()
}

fn save(d: &Drawing, name: &str, version: Version) -> Vec<u8> {
    forja_io::write_with(d, name, &SaveOptions { version: Some(version), ..SaveOptions::default() }).unwrap()
}

/// The groups of the first record of this kind in a DXF.
fn record(dxf: &[u8], section: &str, kind: &str) -> Option<Vec<Tag>> {
    let tags = nodalia_dxf::parse(dxf).unwrap();
    let s = sections(&tags).into_iter().find(|s| s.name == section).unwrap();
    records(&s.tags).into_iter().find(|(k, _)| k == kind).map(|(_, t)| t)
}

fn val(tags: &[Tag], code: i32) -> Option<i64> {
    tags.iter().find(|t| t.code == code).map(Tag::i64)
}

const RECTANGLE: &[(f64, f64)] = &[(1.5, 0.5), (4.5, 3.5)];
const TRIANGLE: &[(f64, f64)] = &[(1.0, 1.0), (5.0, 1.0), (3.0, 4.0), (1.0, 1.0)];

#[test]
fn an_inverted_boundary_is_group_290_where_the_format_has_it() {
    for clip in [RECTANGLE, TRIANGLE] {
        let i = image(clip, true);
        let dxf = save(&drawing(i.clone()), "x.dxf", Version::R2010);
        let tags = record(&dxf, "ENTITIES", "IMAGE").unwrap();
        assert_eq!((val(&tags, 290), val(&tags, 91)), (Some(1), Some(clip.len() as i64)));
        assert_eq!(read_image(&forja_io::read(&dxf, "x.dxf").unwrap()), i);
        // An ordinary boundary has no such group in any version.
        for version in [Version::R2000, Version::R2010] {
            let dxf = save(&drawing(image(clip, false)), "x.dxf", version);
            assert_eq!(val(&record(&dxf, "ENTITIES", "IMAGE").unwrap(), 290), None);
            assert_eq!(read_image(&forja_io::read(&dxf, "x.dxf").unwrap()), image(clip, false));
        }
    }
}

#[test]
fn an_older_dxf_gets_a_boundary_that_shows_the_same() {
    for clip in [RECTANGLE, TRIANGLE] {
        let i = image(clip, true);
        let dxf = save(&drawing(i.clone()), "x.dxf", Version::R2000);
        let mut tags = record(&dxf, "ENTITIES", "IMAGE").unwrap();
        assert_eq!((val(&tags, 290), val(&tags, 71)), (None, Some(2)));
        assert_eq!(read_image(&forja_io::read(&dxf, "x.dxf").unwrap()), i, "Forja gets its own boundary back");
        // What another program reads: a polygon around the image with the hole cut out of it.
        tags.retain(|t| t.code < 1000);
        let seen: Vec<Vec2> =
            tags.iter().filter(|t| t.code == 14).zip(tags.iter().filter(|t| t.code == 24)).map(|(x, y)| Vec2::new(x.f64(), y.f64())).collect();
        let inside = |p: Vec2| {
            let edges = seen.iter().zip(seen.iter().cycle().skip(1));
            edges.filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x).count() % 2 == 1
        };
        assert!(!inside(Vec2::new(3.0, 2.0)), "the hole");
        assert!([(0.0, 0.0), (7.0, 0.0), (7.0, 5.0), (0.0, 5.0), (3.0, 4.6)].iter().all(|(x, y)| inside(Vec2::new(*x, *y))), "the rest");
    }
}

#[test]
fn a_boundary_changed_by_another_program_is_taken_as_it_is() {
    let dxf = save(&drawing(image(RECTANGLE, true)), "x.dxf", Version::R2000);
    // Another program moved a corner of the outline around the image and kept our note.
    let text = String::from_utf8(dxf).unwrap();
    let moved = text.replacen("\r\n 14\r\n-0.5\r\n", "\r\n 14\r\n-0.25\r\n", 1);
    assert!(moved != text);
    let i = read_image(&forja_io::read(moved.as_bytes(), "x.dxf").unwrap());
    assert!(!i.clip_inverted && i.clip.len() > 5, "{i:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_inverted_boundary_survives_dwg() {
    for clip in [RECTANGLE, TRIANGLE] {
        for version in [Version::R2000, Version::R2018] {
            let i = image(clip, true);
            let dwg = save(&drawing(i.clone()), "x.dwg", version);
            assert_eq!(read_image(&forja_io::read(&dwg, "x.dwg").unwrap()), i, "{version:?}");
        }
    }
}

#[test]
fn frame_and_quality_are_kept_with_and_without_images() {
    let settings = |d: &Drawing| (d.header.i64("IMAGEFRAME", 1), d.header.i64(IMAGE_QUALITY, 1), d.header.i64("WIPEOUTFRAME", 1));
    for with_image in [true, false] {
        for (frame, quality) in [(0, 1), (1, 0), (2, 1), (2, 0)] {
            let mut d = if with_image { drawing(image(RECTANGLE, false)) } else { Drawing::default() };
            d.header.set_i64("IMAGEFRAME", frame);
            d.header.set_i64(IMAGE_QUALITY, quality);
            d.header.set_i64("WIPEOUTFRAME", frame);
            for name in ["x.dxf", "x.dwg"] {
                let bytes = save(&d, name, Version::R2010);
                let back = forja_io::read(&bytes, name).unwrap();
                assert_eq!(settings(&back), (frame, quality, frame), "{name}, image {with_image}");
            }
        }
    }
    // Nothing set, nothing written.
    let dxf = save(&Drawing::default(), "x.dxf", Version::R2010);
    for kind in ["RASTERVARIABLES", "WIPEOUTVARIABLES"] {
        assert!(record(&dxf, "OBJECTS", kind).is_none(), "{kind}");
    }
}

#[test]
fn frame_values_as_other_programs_write_them() {
    // Group 70: 0 none, 1 above and 2 below the image (both shown and plotted), 3 not plotted.
    let mut d = drawing(image(RECTANGLE, false));
    d.header.set_i64("IMAGEFRAME", 2);
    let dxf = String::from_utf8(save(&d, "x.dxf", Version::R2010)).unwrap();
    let tags = record(dxf.as_bytes(), "OBJECTS", "RASTERVARIABLES").unwrap();
    assert_eq!(val(&tags, 70), Some(3));
    let at = dxf.rfind("AcDbRasterVariables").unwrap();
    for (written, want) in [(0, 0), (1, 1), (2, 1), (3, 2), (9, 1), (-1, 1)] {
        let text = format!("{}{}", &dxf[..at], dxf[at..].replacen(" 70\r\n3\r\n", &format!(" 70\r\n{written}\r\n"), 1));
        assert!(written == 3 || text != dxf);
        let back = forja_io::read(text.as_bytes(), "x.dxf").unwrap();
        assert_eq!(back.header.i64("IMAGEFRAME", 1), want, "{written}");
    }
}

#[test]
fn a_changed_wipeout_frame_replaces_the_one_the_file_had() {
    let mut d = Drawing::default();
    d.add(
        &Space::Model,
        Common::default(),
        EntityKind::Wipeout(Wipeout { boundary: [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)].map(|(x, y)| Vec2::new(x, y)).to_vec() }),
    )
    .unwrap();
    d.header.set_i64("WIPEOUTFRAME", 0);
    let mut d = forja_io::read(&save(&d, "x.dxf", Version::R2010), "x.dxf").unwrap();
    assert_eq!(d.header.i64("WIPEOUTFRAME", 1), 0);
    d.header.set_i64("WIPEOUTFRAME", 2);
    let dxf = save(&d, "x.dxf", Version::R2010);
    assert_eq!(forja_io::read(&dxf, "x.dxf").unwrap().header.i64("WIPEOUTFRAME", 1), 2);
    let text = String::from_utf8(dxf).unwrap();
    assert_eq!(text.matches("ACAD_WIPEOUT_VARS").count(), 1, "one dictionary entry");
    assert_eq!(text.matches("AcDbWipeoutVariables").count(), 2, "one class and one object");
}
