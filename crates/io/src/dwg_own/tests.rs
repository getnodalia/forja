//! The same file through both readers: the drawings that come out have to be equal, but for the
//! differences [`alike`] names (each explained in the reader's README).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use forja_doc::foreign::ForeignExtra;
use forja_doc::*;
use forja_geom::Vec3;

use super::DwgReader;
use crate::tests::{extension_sample, gradient_sample, intl_sample, sample};
use crate::{SaveOptions, Version, read_bridge, read_dwg, write_with};

const VERSIONS: [Version; 6] = [Version::R2000, Version::R2004, Version::R2007, Version::R2010, Version::R2013, Version::R2018];

/// Header variables the bridge drops: the own reader has them.
const DROPPED: &[&str] = &[
    "CMATERIAL",
    "CSHADOW",
    "DIMALTMZF",
    "DIMALTMZS",
    "DIMARCSYM",
    "DIMFXLON",
    "DIMLTEX1",
    "DIMLTEX2",
    "DIMLTYPE",
    "DIMMZF",
    "DIMMZS",
    "DIMTXSTY",
    "DIMTXTDIRECTION",
    "DRAGVS",
    "FACETRES",
    "FINGERPRINTGUID",
    "HALOGAP",
    "HYPERLINKBASE",
    "INTERFEREOBJVS",
    "INTERFEREVPVS",
    "INTERSECTIONCOLOR",
    "INTERSECTIONDISPLAY",
    "ISOLINES",
    "OBSCOLOR",
    "OBSLTYPE",
    "PELLIPSE",
    "PUCSBASE",
    "PUCSORGBACK",
    "PUCSORGBOTTOM",
    "PUCSORGFRONT",
    "PUCSORGLEFT",
    "PUCSORGRIGHT",
    "PUCSORGTOP",
    "PUCSORTHOREF",
    "TDUSRTIMER",
    "TEXTQLTY",
    "TSTACKALIGN",
    "TSTACKSIZE",
    "UCSORGBACK",
    "UCSORGBOTTOM",
    "UCSORGFRONT",
    "UCSORGLEFT",
    "UCSORGRIGHT",
    "UCSORGTOP",
    "UCSORTHOREF",
    "UNITMODE",
    "VERSIONGUID",
];

/// Header variables the bridge makes up, or gives another value than the file has.
const MADE_UP: &[&str] = &["ACADMAINTVER", "OSMODE", "TDUCREATE", "TDUUPDATE", "HANDSEED", "CMLSTYLE", "DIMBLK", "DIMASSOC"];

/// Reactors out of a record's groups: the bridge gives an object the dictionary it is in as one.
fn without_reactors(tags: &[RawTag]) -> Vec<RawTag> {
    let mut inside = false;
    let mut out = Vec::new();
    for t in tags {
        inside |= t.code == 102 && t.value == "{ACAD_REACTORS";
        if !inside {
            out.push(t.clone());
        }
        inside &= !(t.code == 102 && t.value == "}");
    }
    out
}

/// Both drawings without what is known to differ. Everything else is compared field by field.
fn alike(mut own: Drawing, mut bridge: Drawing) -> (Drawing, Drawing) {
    for name in DROPPED.iter().filter(|name| bridge.header.get(name).is_none()) {
        own.header.vars.remove(*name);
    }
    for d in [&mut own, &mut bridge] {
        for name in MADE_UP {
            d.header.vars.remove(*name);
        }
        d.handseed = 0;
        // Told in each reader's own words.
        d.read_notes.clear();
        for s in &mut d.dim_styles {
            // DIMFXL is not in a 2000 file, for which the bridge gives 0.
            s.fixed_ext_length = 0.0;
        }
        // The two spell the standard text style of a table style differently; names match whatever
        // the case.
        for s in &mut d.table_styles {
            for c in &mut s.cell_styles {
                c.text_style.make_ascii_uppercase();
            }
        }
        let foreign = Arc::make_mut(&mut d.foreign);
        for o in &mut foreign.objects {
            o.tags = without_reactors(&o.tags);
        }
        // The bridge drops the material of a layer.
        foreign.records.retain(|(table, _), x| {
            // The bridge drops some reactors of dimension styles.
            if table == "DIMSTYLE" {
                x.reactors.clear();
            }
            if table == "LAYER" {
                x.props.retain(|t| t.code != 347);
            }
            *x != ForeignExtra::default()
        });
    }
    (own, bridge)
}

/// Fail on the first field of the drawing that differs, showing where.
fn assert_alike(what: &str, bytes: &[u8]) {
    let (own, reader) = read_dwg(bytes).unwrap();
    assert_eq!(reader, DwgReader::Own, "{what}");
    let (bridge, _) = read_bridge(bytes).unwrap();
    let (own, bridge) = alike(own, bridge);
    if own != bridge {
        let (a, b) = (format!("{own:#?}"), format!("{bridge:#?}"));
        let at = a.lines().zip(b.lines()).position(|(a, b)| a != b).unwrap_or(0);
        let part = |s: &str| s.lines().skip(at.saturating_sub(12)).take(24).collect::<Vec<_>>().join("\n");
        panic!("{what} differs at line {at}\n--- own\n{}\n--- bridge\n{}", part(&a), part(&b));
    }
}

fn dwg(d: &Drawing, version: Version) -> Vec<u8> {
    write_with(d, "x.dwg", &SaveOptions { version: Some(version), ..SaveOptions::default() }).unwrap()
}

#[test]
fn both_readers_give_the_same_drawing_in_every_version() {
    let samples = [("sample", sample()), ("languages", intl_sample()), ("gradients", gradient_sample().0), ("empty", Drawing::new_metric())];
    for version in VERSIONS {
        for (name, d) in &samples {
            assert_alike(&format!("{name}, {version:?}"), &dwg(d, version));
        }
    }
}

/// `n` dimensions, each with a block of its own.
fn dimensions(n: usize) -> Drawing {
    let mut d = sample();
    let dim = d.model.iter().find_map(|e| if let EntityKind::Dimension(x) = &e.kind { Some(x.clone()) } else { None }).unwrap();
    for i in 1..n {
        let mut x = dim.clone();
        x.p14 = Vec3::new(10.0 + i as f64, 0.0, 0.0);
        d.add(&Space::Model, Common::default(), EntityKind::Dimension(x)).unwrap();
    }
    d
}

#[test]
fn anonymous_blocks_have_names_of_their_own() {
    for version in VERSIONS {
        let bytes = dwg(&dimensions(4), version);
        // The file calls them all the same.
        let own = forja_dwg::read(&bytes).unwrap();
        assert!(own.blocks.values().filter(|b| b.anonymous && b.name.eq_ignore_ascii_case("*D")).count() >= 4);
        let names = super::names::Names::new(&own);
        let all: BTreeSet<String> = own.blocks.keys().map(|h| names.block(Some(*h)).to_ascii_uppercase()).collect();
        assert_eq!(all.len(), own.blocks.len(), "{all:?}");

        let (d, reader) = read_dwg(&bytes).unwrap();
        assert_eq!(reader, DwgReader::Own);
        let used: BTreeSet<String> =
            d.model.iter().filter_map(|e| if let EntityKind::Dimension(x) = &e.kind { x.block.clone() } else { None }).collect();
        assert_eq!(used.len(), 4, "{used:?}");
        assert!(used.iter().all(|name| d.block(name).is_some_and(|b| !b.entities.is_empty())));
        assert_alike(&format!("dimensions, {version:?}"), &bytes);
    }
}

#[test]
fn a_paper_space_takes_the_number_its_block_entity_has() {
    let mut d = forja_dwg::read(&dwg(&sample(), Version::R2010)).unwrap();
    // A second paper space, as its block record names it and as its BLOCK entity does.
    let sheet = d.blocks.values().find(|b| b.name.eq_ignore_ascii_case("*Paper_Space")).unwrap().clone();
    let (record, begin) = (0xF000, 0xF001);
    d.blocks.insert(record, forja_dwg::table::Block { handle: record, begin: Some(begin), ..sheet });
    d.begin_names.insert(begin, "*Paper_Space38".into());
    let names = |d: &forja_dwg::Drawing| super::names::Names::new(d).block(Some(record)).to_string();
    assert_eq!(names(&d), "*Paper_Space38");
    // A name that is not a numbered paper space is not taken.
    d.begin_names.insert(begin, "Detail7".into());
    assert_eq!(names(&d), "*Paper_Space1");
}

/// Which reader opened it, and that it is the bridge's drawing when that one did.
fn fell_back(bytes: &[u8]) -> String {
    let (d, reader) = read_dwg(bytes).unwrap();
    assert!(d == read_bridge(bytes).unwrap().0);
    match reader {
        DwgReader::Bridge(why) => why,
        DwgReader::Own => panic!("read with the own reader"),
    }
}

#[test]
fn what_the_own_reader_leaves_out_sends_the_file_to_the_bridge() {
    for version in VERSIONS {
        // This fixture includes table features beyond the inline layout.
        let why = fell_back(&dwg(&extension_sample(), version));
        assert!(why.starts_with("does not read ") && why.contains("ACAD_TABLE"), "{why}");
    }
}

#[test]
fn associative_dimensions_are_read() {
    let mut d = extension_sample();
    let table = d.model.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).unwrap().handle;
    d.remove_entity(table).unwrap();
    for version in VERSIONS {
        let bytes = dwg(&d, version);
        let (own, reader) = read_dwg(&bytes).unwrap();
        assert_eq!(reader, DwgReader::Own, "{version:?}");
        // Two dimensions, each tied at two points; one point to where two objects cross.
        let tied: Vec<&DimAssoc> =
            own.model.iter().flat_map(|e| if let EntityKind::Dimension(x) = &e.kind { x.assoc.as_slice() } else { &[] }).collect();
        assert_eq!(tied.len(), 4, "{version:?}: {tied:?}");
        assert!(tied.iter().any(|a| matches!(a.snap, AssocSnap::Intersection { .. })), "{version:?}: {tied:?}");
        assert_alike(&format!("associative dimensions, {version:?}"), &bytes);
    }
}

/// A drawing with a multileader of each kind of content.
fn multileaders() -> Drawing {
    let mut d = sample();
    let text = MText {
        insert: Vec3::new(12.0, 5.0, 0.0),
        height: 2.5,
        width: 20.0,
        attach: 1,
        rotation: 0.0,
        contents: "Note".into(),
        style: "Standard".into(),
        line_spacing: 1.0,
        line_spacing_exact: false,
        columns: None,
    };
    let note = MLeader {
        leaders: vec![vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 4.0, 0.0)], vec![Vec3::new(1.0, -3.0, 0.0)]],
        landing: Vec3::new(10.0, 5.0, 0.0),
        dogleg: 2.0,
        text: Some(text),
        style: "Standard".into(),
        arrow_size: 2.5,
        spline: false,
        block: None,
    };
    let block = d.blocks.values().find(|b| !b.name.starts_with('*')).unwrap().name.clone();
    let symbol = MLeader {
        leaders: vec![vec![Vec3::new(20.0, 0.0, 0.0)]],
        text: None,
        spline: true,
        block: Some(Insert {
            block,
            insert: Vec3::new(30.0, 8.0, 0.0),
            scale: Vec3::new(2.0, 2.0, 2.0),
            rotation: 0.5,
            attribs: Vec::new(),
            cols: 1,
            rows: 1,
            col_spacing: 0.0,
            row_spacing: 0.0,
            clip: None,
        }),
        ..note.clone()
    };
    for m in [note, symbol] {
        d.add(&Space::Model, Default::default(), EntityKind::MLeader(m)).unwrap();
    }
    d
}

#[test]
fn multileaders_are_read() {
    // R2000 and R2004 files get a LEADER and an MTEXT instead.
    for version in [Version::R2007, Version::R2010, Version::R2013, Version::R2018] {
        let bytes = dwg(&multileaders(), version);
        assert_alike(&format!("multileaders, {version:?}"), &bytes);
        let (d, _) = read_dwg(&bytes).unwrap();
        assert_eq!(d.model.iter().filter(|e| matches!(e.kind, EntityKind::MLeader(_))).count(), 2, "{version:?}");
    }
}

#[test]
fn a_damaged_object_sends_the_file_to_the_bridge() {
    let good = dwg(&sample(), Version::R2000);
    // Every byte in turn, until one is in an object: its checksum no longer matches.
    let bytes = (0..good.len())
        .rev()
        .step_by(97)
        .map(|at| {
            let mut bytes = good.clone();
            bytes[at] ^= 0x10;
            bytes
        })
        .find(|b| forja_dwg::read(b).is_ok_and(|d| !d.damaged.is_empty()) && read_bridge(b).is_ok())
        .unwrap();
    let why = fell_back(&bytes);
    assert!(why.contains("damaged object"), "{why}");
}

#[test]
fn a_version_the_own_reader_does_not_know_is_left_to_the_bridge() {
    let mut bytes = dwg(&sample(), Version::R2000);
    bytes[..6].copy_from_slice(b"AC1014");
    let why = super::read(&bytes).unwrap_err();
    assert!(why.contains("AC1014"), "{why}");
    // What the person is told is what the bridge says of the file.
    let told = |r: crate::Result<Drawing>| r.map(|_| ()).map_err(|e| e.to_string());
    assert_eq!(told(read_dwg(&bytes).map(|r| r.0)), told(read_bridge(&bytes).map(|r| r.0)));
}

#[test]
fn kinds_neither_reader_gives_are_told_and_do_not_matter() {
    let mut d = forja_dwg::read(&dwg(&sample(), Version::R2010)).unwrap();
    assert_eq!((super::why_not(&d), super::left_out(&d)), (None, None));
    d.skipped.insert(71, 2); // VP_ENT_HDR, which saving writes anew
    assert_eq!((super::why_not(&d), super::left_out(&d)), (None, None));
    let class = |number: u16, name: &str| forja_dwg::file::Class { number, dxf_name: name.into(), ..d.classes[0].clone() };
    d.classes.extend([class(900, "TABLETEMPLATE"), class(901, "ACAD_EVALUATION_GRAPH")]);
    d.skipped.insert(900, 3);
    assert_eq!(super::why_not(&d), None);
    let note = super::left_out(&d).unwrap();
    assert!(note.contains("3 objects") && note.contains("TABLETEMPLATE × 3"), "{note}");
    // One the bridge does give Forja.
    d.skipped.insert(901, 1);
    assert_eq!(super::why_not(&d).as_deref(), Some("does not read ACAD_EVALUATION_GRAPH"));
}

/// The sample with a proxy object and a proxy entity, as the bridge writes it.
fn with_proxies(version: &str) -> Vec<u8> {
    let object = "  0\nACAD_PROXY_OBJECT\n  5\nF001\n330\nC\n100\nAcDbProxyObject\n 90\n499\n 91\n500\n 95\n23\n 70\n0\n 93\n24\n310\nABCDEF\n330\nC\n 94\n0\n";
    let entity = "  0\nACAD_PROXY_ENTITY\n  5\nF002\n100\nAcDbEntity\n  8\n0\n100\nAcDbProxyEntity\n 90\n498\n 91\n501\n 95\n23\n 70\n0\n 92\n4\n310\n01020304\n 93\n16\n310\nBEEF\n 94\n0\n";
    with_records(version, object, entity)
}

/// The sample with more records, as the bridge writes it: `object` in the last section, which is
/// OBJECTS, and `entity` first in model space.
fn with_records(version: &str, object: &str, entity: &str) -> Vec<u8> {
    let mut dxf = crate::write_dxf(&sample()).replace("\r\n", "\n");
    let at = dxf.rfind("  0\nENDSEC").unwrap();
    dxf.insert_str(at, object);
    let at = dxf.find("  2\nENTITIES\n").unwrap() + "  2\nENTITIES\n".len();
    dxf.insert_str(at, entity);
    nodalia_dwg::dxf_to_dwg_as(dxf.as_bytes(), version).unwrap()
}

#[test]
fn shapes_are_read() {
    let shape = "  0\nSHAPE\n  5\nF001\n100\nAcDbEntity\n  8\n0\n100\nAcDbShape\n 39\n2.5\n 10\n1.0\n 20\n2.0\n 30\n3.0\n 40\n4.0\n  2\nTRACK1\n 50\n30.0\n 41\n0.5\n 51\n15.0\n210\n0.0\n220\n1.0\n230\n0.0\n";
    for version in ["AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"] {
        let bytes = with_records(version, "", shape);
        let file = forja_dwg::read(&bytes).unwrap();
        assert_eq!(super::why_not(&file), None, "{version}");
        let read = file.entities.iter().find_map(|e| match e {
            forja_dwg::entity::Entity::Shape(s) => Some(s),
            _ => None,
        });
        let read = read.unwrap();
        assert_eq!((read.insertion, read.scale, read.width, read.thickness), ([1.0, 2.0, 3.0], 4.0, 0.5, 2.5), "{version}");
        assert_eq!(read.extrusion, [0.0, 1.0, 0.0], "{version}");
        assert_alike(&format!("shape, {version}"), &bytes);
    }
}

/// An OLE2FRAME of `n` bytes which start as the object does: a mark and the four corners.
fn ole_frame(n: usize) -> String {
    let mut data = vec![0x80, 0x55];
    for corner in [[10.0, 20.0, 0.0], [30.0, 20.0, 0.0], [30.0, 5.0, 0.0], [10.0, 5.0, 0.0f64]] {
        data.extend(corner.iter().flat_map(|v| v.to_le_bytes()));
    }
    data.resize(n, 7);
    let chunks: String = data.chunks(127).map(|c| format!("310\n{}\n", c.iter().map(|b| format!("{b:02X}")).collect::<String>())).collect();
    let groups = " 70\n2\n 10\n10.0\n 20\n20.0\n 30\n0.0\n 11\n30.0\n 21\n5.0\n 31\n0.0\n 71\n2\n 72\n1\n 73\n1\n";
    format!("  0\nOLE2FRAME\n  5\nF001\n100\nAcDbEntity\n  8\n0\n100\nAcDbOle2Frame\n{groups} 90\n{n}\n{chunks}  1\nOLE\n")
}

#[test]
fn ole_frames_are_read() {
    for version in ["AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"] {
        // With all four corners, and too short for them.
        for n in [300, 98, 97] {
            let bytes = with_records(version, "", &ole_frame(n));
            let file = forja_dwg::read(&bytes).unwrap();
            assert_eq!(super::why_not(&file), None, "{version}, {n}");
            let read = file.entities.iter().find_map(|e| match e {
                forja_dwg::entity::Entity::Ole2Frame(o) => Some(o),
                _ => None,
            });
            let read = read.unwrap();
            assert_eq!((read.kind, read.mode, read.data.len()), (2, 1, n), "{version}, {n}");
            assert_alike(&format!("OLE frame of {n} bytes, {version}"), &bytes);
        }
    }
}

#[test]
fn proxy_objects_and_entities_are_read() {
    // The bridge writes proxies into these versions only.
    for version in ["AC1027", "AC1032"] {
        let bytes = with_proxies(version);
        let file = forja_dwg::read(&bytes).unwrap();
        assert_eq!(super::why_not(&file), None, "{version}");
        let object = file.objects.values().find_map(|o| match &o.data {
            forja_dwg::objects::ObjectData::Proxy(p) => Some(p),
            _ => None,
        });
        let object = object.unwrap();
        assert_eq!((object.class, object.data.bits, object.data.bytes.as_slice()), (500, 24, [0xAB, 0xCD, 0xEF].as_slice()), "{version}");
        let entity = file.entities.iter().find_map(|e| match e {
            forja_dwg::entity::Entity::Proxy(p) => Some(p),
            _ => None,
        });
        let entity = entity.unwrap();
        assert_eq!((entity.proxy.class, entity.graphics.as_slice()), (501, [1, 2, 3, 4].as_slice()), "{version}");
        assert_eq!((entity.proxy.data.bits, entity.proxy.data.bytes.as_slice()), (16, [0xBE, 0xEF].as_slice()), "{version}");
        assert_alike(&format!("proxies, {version}"), &bytes);
        // The class name the file keeps beside the data is not part of it.
        assert_eq!((object.text.bits, entity.proxy.text.bits), (0, 0), "{version}");
        let dxf = crate::write_dxf(&read_dwg(&bytes).unwrap().0).replace("\r\n", "\n");
        assert!(dxf.contains("161\n16\n310\nBEEF\n 94\n"), "{version}");
    }
}

#[test]
fn line_types_are_listed_by_handle_and_a_shape_with_no_style_has_the_standard_one() {
    let mut drawing = sample();
    for name in ["FIRST", "SECOND"] {
        drawing.linetypes.push(Linetype { name: name.into(), description: String::new(), pattern: Vec::new() });
    }
    let mut file = forja_dwg::read(&dwg(&drawing, Version::R2010)).unwrap();
    let names = |d: &Drawing| d.linetypes.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    let listed = names(&crate::read_own(&file).unwrap());
    // A control that has them the other way round, and a shape that names no style.
    file.tables.get_mut(&56).unwrap().entries.reverse();
    let shape =
        forja_dwg::table::Dash { length: 1.0, flags: 4, shape: 135, text: String::new(), offset: [0.0; 2], scale: 1.0, rotation: 0.0, style: None };
    file.linetypes.values_mut().find(|l| l.name == "SECOND").unwrap().dashes = vec![shape];
    let d = crate::read_own(&file).unwrap();
    assert_eq!(names(&d), listed);
    let dash = d.linetypes.iter().find(|l| l.name == "SECOND").and_then(|l| l.pattern.first()).unwrap();
    assert!(dash.style.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("Standard")), "{dash:?}");
}

#[test]
fn a_line_break_in_a_tolerance_is_a_paragraph_break() {
    let tolerance = "  0\nTOLERANCE\n  5\nF001\n100\nAcDbEntity\n  8\n0\n100\nAcDbFcf\n  3\nStandard\n 10\n1.0\n 20\n2.0\n 30\n0.0\n  1\n25^JAQ^M^J7\n 11\n1.0\n 21\n0.0\n 31\n0.0\n";
    for version in ["AC1015", "AC1032"] {
        assert_alike(&format!("tolerance, {version}"), &with_records(version, "", tolerance));
    }
}

#[test]
fn render_settings_are_read() {
    let objects = concat!(
        "  0\nMENTALRAYRENDERSETTINGS\n  5\nF001\n330\nC\n100\nAcDbRenderSettings\n 90\n2\n  1\nMedium\n290\n1\n290\n0\n290\n1\n290\n1\n  1\n\n  1\nFive levels\n 90\n3\n100\nAcDbMentalRayRenderSettings\n 90\n2\n 90\n0\n 90\n1\n 70\n2\n 40\n3.0\n 40\n3.0\n 40\n0.05\n 40\n0.05\n 40\n0.05\n 40\n0.05\n 70\n0\n290\n0\n290\n1\n 90\n5\n 90\n5\n 90\n5\n290\n0\n 90\n500\n290\n0\n 40\n1.0\n 90\n10000\n 90\n5\n 90\n5\n 90\n5\n290\n0\n 90\n200\n290\n0\n290\n0\n290\n0\n 40\n0.1\n 40\n1.0\n 40\n1500.0\n 70\n0\n 70\n0\n 40\n10.0\n 70\n0\n 70\n0\n290\n0\n  1\n\n 90\n128\n 70\n0\n 90\n1048\n290\n0\n 40\n1.0\n",
        "  0\nRAPIDRTRENDERSETTINGS\n  5\nF002\n330\nC\n100\nAcDbRenderSettings\n 90\n2\n  1\nMedium\n290\n1\n290\n0\n290\n1\n290\n1\n  1\n\n  1\nFive levels\n 90\n3\n100\nAcDbRapidRTRenderSettings\n 90\n3\n 70\n0\n 90\n5\n 90\n1\n 70\n1\n 70\n2\n 40\n3.0\n 40\n3.0\n290\n1\n"
    );
    for version in ["AC1021", "AC1032"] {
        let bytes = with_records(version, objects, "");
        assert_alike(&format!("render settings, {version}"), &bytes);
        let read = forja_dwg::read(&bytes).unwrap();
        let mut kinds: Vec<_> = read
            .objects
            .values()
            .filter_map(|o| match &o.data {
                forja_dwg::objects::ObjectData::Record(r) if r.kind.ends_with("RENDERSETTINGS") => Some(r.kind),
                _ => None,
            })
            .collect();
        kinds.sort_unstable();
        assert_eq!(kinds, ["MENTALRAYRENDERSETTINGS", "RAPIDRTRENDERSETTINGS"], "{version}");
    }
}

/// A visual style as a drawing older than 2010 has it when a newer program saved it: what is
/// off (face modifiers 0) has no sign in the file, and the record beside it says to give one.
#[test]
fn a_kept_visual_style_has_what_is_off_negative() {
    use forja_dwg::objects::{ObjectData, XValue};
    for (modifiers, values) in [(0, [-0.6, -30.0]), (1, [0.6, -30.0]), (2, [-0.6, 30.0])] {
        let style = concat!(
            "  0\nVISUALSTYLE\n  5\nF001\n102\n{ACAD_XDICTIONARY\n360\nF002\n102\n}\n330\nC\n100\nAcDbVisualStyle\n  2\nDim\n 70\n11\n 71\n2\n 72\n2\n 73\n0\n 90\n@\n 74\n1\n 91\n4\n 40\n0.6\n 41\n30.0\n 63\n7\n 64\n7\n 65\n257\n 75\n1\n 42\n1.75\n 92\n8\n 66\n7\n 43\n1.0\n 76\n1\n 77\n6\n 78\n2\n 67\n7\n 79\n5\n170\n0\n171\n0\n290\n0\n174\n0\n175\n1\n 93\n1\n 44\n0.0\n173\n0\n 45\n0.0\n291\n1\n",
            "  0\nDICTIONARY\n  5\nF002\n330\nF001\n100\nAcDbDictionary\n280\n1\n281\n1\n  3\nACAD_XREC_ROUNDTRIP\n360\nF003\n",
            "  0\nXRECORD\n  5\nF003\n330\nF002\n100\nAcDbXrecord\n280\n1\n102\nRTVSPropertyOp0\n 70\n1\n"
        )
        .replace('@', &modifiers.to_string());
        for version in ["AC1015", "AC1021"] {
            let bytes = with_records(version, &style, "");
            assert_alike(&format!("visual style {modifiers}, {version}"), &bytes);
            // Nothing refers to the style, so name it for Forja to keep it.
            let mut file = forja_dwg::read(&bytes).unwrap();
            let named = file.objects.values().find(|o| matches!(&o.data, ObjectData::Record(r) if r.kind == "VISUALSTYLE")).unwrap().handle;
            let root = file.objects.values_mut().find(|o| matches!(&o.data, ObjectData::Dictionary(x) if x.get("ACAD_GROUP").is_some())).unwrap();
            let owner = root.handle;
            if let ObjectData::Dictionary(x) = &mut root.data {
                x.entries.push(("ACME_STYLE".into(), Some(named)));
            }
            if let Some(style) = file.objects.get_mut(&named) {
                style.owner = Some(owner);
                // As AutoCAD writes them: the bridge, which wrote this file, stores the sign.
                if let ObjectData::Record(r) = &mut style.data {
                    for (code, v) in &mut r.groups {
                        match (*code, v) {
                            (40, XValue::Real(x)) => *x = 0.6,
                            (41, XValue::Real(x)) => *x = 30.0,
                            _ => {}
                        }
                    }
                }
            }
            let d = crate::read_own(&file).unwrap();
            let found = d.foreign.objects.iter().filter(|o| o.kind == "VISUALSTYLE").flat_map(|o| &o.tags).filter(|t| t.code == 40 || t.code == 41);
            assert_eq!(found.map(|t| t.value.parse::<f64>().unwrap()).collect::<Vec<_>>(), values, "{modifiers} {version}");
        }
    }
}

#[test]
fn a_dictionary_entry_with_no_name_and_no_object_is_left_out() {
    use forja_dwg::objects::ObjectData;
    let mut file = forja_dwg::read(&dwg(&sample(), Version::R2010)).unwrap();
    let plain = crate::read_own(&file).unwrap();
    for o in file.objects.values_mut() {
        if let ObjectData::Dictionary(x) = &mut o.data {
            x.entries.insert(0, (String::new(), None));
        }
    }
    assert!(crate::read_own(&file).unwrap() == plain);
}

#[test]
fn a_colour_from_a_book_is_the_one_its_record_has() {
    use forja_color::{Color, Rgb};
    use forja_dwg::entity::Entity;
    use forja_dwg::objects::{Object, ObjectData, XValue};
    let mut file = forja_dwg::read(&dwg(&sample(), Version::R2010)).unwrap();
    let line = file.entities.iter_mut().find_map(|e| if let Entity::Line { common, .. } = e { Some(common) } else { None }).unwrap();
    (line.color, line.true_color, line.color_record) = (0, None, Some(0xF000));
    let handle = Handle(line.handle);
    let groups =
        vec![(100, XValue::Text("AcDbColor".into())), (62, XValue::Int(0)), (420, XValue::Int(0xCC0605)), (430, XValue::Text("RAL$RAL 3020".into()))];
    let data = ObjectData::Record(forja_dwg::records::Record { kind: "DBCOLOR", groups });
    let any = file.objects.values().next().unwrap().clone();
    file.objects.insert(0xF000, Object { handle: 0xF000, data, ..any });
    let d = crate::read_own(&file).unwrap();
    assert_eq!(d.entity(handle).unwrap().common.color, Color::True(Rgb(0xCC, 0x06, 0x05)));
    assert!(crate::write_dxf(&d).contains("RAL$RAL 3020"));
}

#[test]
fn a_caret_and_control_characters_in_a_text_stay() {
    let mut d = Drawing::new_metric();
    for contents in ["^C", "A ^ B", "\t \n ^", "\\S+0.1^-0.1; ^J"] {
        let text = sample().model.iter().find_map(|e| if let EntityKind::MText(x) = &e.kind { Some(x.clone()) } else { None }).unwrap();
        d.add(&Space::Model, Common::default(), EntityKind::MText(MText { contents: contents.into(), ..text })).unwrap();
    }
    for version in VERSIONS {
        assert_alike(&format!("{version:?}"), &dwg(&d, version));
    }
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dwg")) {
            out.push(p);
        }
    }
    out.sort();
}

/// Real drawings, in the folder `FORJA_DWG_FILES` names: which reader opens each, why, and how
/// long each reader takes. Those the own reader opens are compared with the bridge's drawing;
/// for those that differ, both are written to the folder `FORJA_DWG_DIFF` names.
#[test]
#[ignore = "needs a folder of drawings in FORJA_DWG_FILES"]
fn real_files() {
    let Some(dir) = std::env::var_os("FORJA_DWG_FILES") else { return };
    let mut all = Vec::new();
    files(Path::new(&dir), &mut all);
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let (mut own_files, mut opened) = (0, 0);
    for f in &all {
        let bytes = std::fs::read(f).unwrap();
        let time = |f: &dyn Fn() -> bool| {
            let best = (0..3)
                .map(|_| {
                    let t = Instant::now();
                    f();
                    t.elapsed()
                })
                .min()
                .unwrap();
            best.as_secs_f64() * 1000.0
        };
        let Ok((d, reader)) = read_dwg(&bytes) else {
            println!("{}: neither reader", f.display());
            continue;
        };
        opened += 1;
        let own = time(&|| forja_dwg::read(&bytes).is_ok_and(|d| crate::read_own(&d).is_ok()));
        let bridge = time(&|| read_bridge(&bytes).is_ok());
        println!("{}: {} bytes, {reader:?}, own {own:.1} ms, bridge {bridge:.1} ms", f.display(), bytes.len());
        match reader {
            DwgReader::Own => own_files += 1,
            DwgReader::Bridge(why) => {
                *reasons.entry(why).or_default() += 1;
                continue;
            }
        }
        let (mut a, mut b) = alike(d, read_bridge(&bytes).unwrap().0);
        // In files where the current style is metric, the bridge gives the values of a metric
        // style to one that has imperial ones.
        for i in 0..a.dim_styles.len().min(b.dim_styles.len()) {
            if a.dim_styles[i].name == "Standard" && a.dim_styles[i] != b.dim_styles[i] {
                println!("    the dimension style Standard differs");
                a.dim_styles.remove(i);
                b.dim_styles.remove(i);
                break;
            }
        }
        if a != b {
            println!("    differs");
            if let Some(out) = std::env::var_os("FORJA_DWG_DIFF") {
                let name = f.file_name().unwrap().to_string_lossy();
                std::fs::write(Path::new(&out).join(format!("{name}.own")), format!("{a:#?}")).unwrap();
                std::fs::write(Path::new(&out).join(format!("{name}.bridge")), format!("{b:#?}")).unwrap();
            }
        }
    }
    println!("{own_files} of {opened} with the own reader");
    for (why, n) in &reasons {
        println!("{n}  {why}");
    }
}

#[test]
fn binary_modeler_data_keeps_the_whole_drawing_on_the_bridge() {
    use forja_dwg::entity::{BinaryModeler, Entity as DwgEntity};

    let mut source = Drawing::new_metric();
    let line = Line { a: Vec3::ZERO, b: Vec3::new(1.0, 0.0, 0.0) };
    source.add(&Space::Model, Common::default(), EntityKind::Line(line)).unwrap();
    let mut file = super::read(&dwg(&source, Version::R2000)).unwrap();
    let i = file.entities.iter().position(|e| matches!(e, DwgEntity::Line { .. })).unwrap();
    let common = file.entities.remove(i).common().clone();
    file.binary_modelers.push(BinaryModeler { common, kind: "REGION", sab: vec![0, 255], point: [0.0; 3], history: None });
    assert!(super::why_not(&file).unwrap().contains("binary modeler data in REGION"));
    assert!(super::left_out(&file).unwrap().contains("REGION × 1"));
    file.binary_modelers.clear();
    assert_eq!(super::why_not(&file), None);
}

#[test]
fn r2000_modeler_lines_survive_an_edit_and_both_dxf_encodings() {
    use forja_dwg::entity::Entity as DwgEntity;

    let mut source = Drawing::new_metric();
    let line = Line { a: Vec3::ZERO, b: Vec3::new(1.0, 0.0, 0.0) };
    source.add(&Space::Model, Common::default(), EntityKind::Line(line.clone())).unwrap();
    let mut file = super::read(&dwg(&source, Version::R2000)).unwrap();
    let entity = file.entities.iter_mut().find(|e| matches!(e, DwgEntity::Line { .. })).unwrap();
    let common = entity.common().clone();
    *entity = DwgEntity::Modeler { common, kind: "3DSOLID", text: "header  \r\nA^B\r\n".into(), history: None };
    let mut d = crate::read_own(&file).unwrap();
    d.add(&Space::Model, Common::default(), EntityKind::Line(line)).unwrap();
    for binary in [false, true] {
        let bytes = write_with(&d, "model.dxf", &SaveOptions { version: Some(Version::R2000), binary }).unwrap();
        let back = crate::read_dxf(&bytes).unwrap();
        assert!(back.model.iter().any(|e| matches!(&e.kind, EntityKind::Line(_))));
        let solid = back.model.iter().find_map(|e| match &e.kind {
            EntityKind::Unknown(u) if u.dxf_type == "3DSOLID" => Some(u),
            _ => None,
        });
        let lines: Vec<_> = solid.unwrap().tags.iter().filter(|t| t.code == 1).map(|t| t.value.as_str()).collect();
        assert_eq!(lines, ["header  ", "A^ B"]);
    }
}

#[test]
fn table_edits_keep_the_percentage_height_and_merged_title_in_both_dxf_encodings() {
    use forja_dwg::entity::Entity as DwgEntity;
    use forja_dwg::objects::XValue::{Handle, Int, Real, Text};

    let mut source = Drawing::new_metric();
    let line = Line { a: Vec3::ZERO, b: Vec3::new(1.0, 0.0, 0.0) };
    source.add(&Space::Model, Common::default(), EntityKind::Line(line)).unwrap();
    let mut file = super::read(&dwg(&source, Version::R2000)).unwrap();
    let block = *file.blocks.keys().next().unwrap();
    let index = file.entities.iter().position(|e| matches!(e, DwgEntity::Line { .. })).unwrap();
    let common = file.entities[index].common().clone();
    let groups = vec![
        (10, Real(5.0)),
        (20, Real(7.0)),
        (30, Real(0.0)),
        (100, Text("AcDbTable".into())),
        (343, Handle(block)),
        (91, Int(2)),
        (92, Int(2)),
        (141, Real(2.5)),
        (141, Real(1.0)),
        (142, Real(6.0)),
        (142, Real(8.0)),
        (171, Int(1)),
        (175, Int(2)),
        (176, Int(1)),
        (1, Text("Schedule".into())),
        (140, Real(0.75)),
        (171, Int(1)),
        (173, Int(1)),
        (175, Int(1)),
        (176, Int(1)),
        (1, Text(String::new())),
        (171, Int(1)),
        (140, Real(0.25)),
        (301, Text("CELL_VALUE".into())),
        (93, Int(4)),
        (90, Int(2)),
        (140, Real(35.0)),
        (94, Int(32)),
        (302, Text("35.00%".into())),
        (304, Text("ACVALUE_END".into())),
        (171, Int(1)),
        (1, Text("Notes".into())),
    ];
    file.entities[index] = DwgEntity::Table { common, block, groups, content: None };
    let mut d = crate::read_own(&file).unwrap();
    let handle = d.model.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).unwrap().handle;
    d.modify_entity(handle, |e| {
        let EntityKind::Table(t) = &mut e.kind else { panic!("missing table") };
        assert_eq!(t.cells[0][0].text, "Schedule");
        t.cells[0][0].text = "Revised".into();
    })
    .unwrap();
    for binary in [false, true] {
        let bytes = write_with(&d, "table.dxf", &SaveOptions { version: Some(Version::R2000), binary }).unwrap();
        let back = crate::read_dxf(&bytes).unwrap();
        let entity = back.model.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).unwrap();
        let EntityKind::Table(t) = &entity.kind else { panic!("missing table") };
        assert_eq!(t.insert, Vec3::new(5.0, 7.0, 0.0));
        assert_eq!(t.col_widths, [6.0, 8.0]);
        assert_eq!(t.row_heights, [2.5, 1.0]);
        assert_eq!(t.cells[1][0].text, "35.00%");
        assert_eq!(t.cells[1][0].text_height, Some(0.25));
        assert_eq!(t.cells[0][0].text, "Revised");
        assert_eq!(t.cells[0][0].text_height, Some(0.75));
        assert_eq!(t.cells[0][0].merged, Some((1, 2)));
        assert!(t.title);
    }
    for (code, reason) in [(342, "missing ACAD_TABLE style"), (340, "ACAD_TABLE block cell")] {
        let DwgEntity::Table { groups, .. } = &mut file.entities[index] else { panic!("missing table") };
        groups.insert(0, (code, Handle(0xFFFF)));
        assert!(super::linked::tables(&file).unwrap().starts_with(reason));
    }
    file.blocks.remove(&block);
    assert!(super::linked::tables(&file).unwrap().starts_with("missing ACAD_TABLE block"));
}

#[test]
fn stored_region_is_bound_to_its_original_entity_through_edits() {
    use forja_dwg::entity::Entity as DwgEntity;

    let mut source = Drawing::new_metric();
    let line = Line { a: Vec3::ZERO, b: Vec3::new(1.0, 0.0, 0.0) };
    source.add(&Space::Model, Common::default(), EntityKind::Line(line.clone())).unwrap();
    let mut file = super::read(&dwg(&source, Version::R2018)).unwrap();
    let entity = file.entities.iter_mut().find(|e| matches!(e, DwgEntity::Line { .. })).unwrap();
    let common = entity.common().clone();
    let h = common.handle;
    let guid = "{12345678-abcd-edcb-0102-030405060708}";
    *entity = DwgEntity::StoredModeler { common, kind: "REGION", point: [0.0; 3], revision: guid.into(), history: None };
    assert!(super::why_not(&file).unwrap().contains("missing modeler body"));
    let bytes: Vec<u8> = (0..=255).collect();
    file.modeler_data.insert(h, bytes.clone());
    assert_eq!(super::why_not(&file), None);
    let mut d = crate::read_own(&file).unwrap();
    d.add(&Space::Model, Common::default(), EntityKind::Line(line)).unwrap();
    for binary in [false, true] {
        let out = write_with(&d, "region.dxf", &SaveOptions { version: Some(Version::R2018), binary }).unwrap();
        let back = crate::read_dxf(&out).unwrap();
        assert_eq!(back.foreign.data_store_entities(), [Handle(h)].into());
        let hex: String = back.foreign.data_store.iter().filter(|t| t.code == 310).map(|t| t.value.as_str()).collect();
        assert_eq!(hex.len(), bytes.len() * 2);
        for (pair, byte) in hex.as_bytes().as_chunks::<2>().0.iter().zip(&bytes) {
            assert_eq!(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap(), *byte);
        }
        let EntityKind::Unknown(region) = &back.entity(Handle(h)).unwrap().kind else { panic!("missing region") };
        assert_eq!(region.dxf_type, "REGION");
        assert!(region.tags.iter().any(|t| t.code == 2 && t.value == guid));
    }
}

#[test]
fn symbol_cells_keep_repeated_insertions_after_moving_the_table() {
    let mut d = Drawing::new_metric();
    let mut bolt = Block::new("Bolt");
    bolt.entities.push(Entity::new(Handle(0x50), EntityKind::Circle(Circle { center: Vec3::ZERO, radius: 0.25 })));
    d.blocks.insert("Bolt".into(), Arc::new(bolt));
    d.bump_handseed(Handle(0x51));
    let symbol = |x, scale| TableCell {
        block: Some(Box::new(TableBlock { name: "Bolt".into(), scale, rotation: 0.5, auto_fit: true, offset: Some(Vec3::new(x, -0.5, 0.0)) })),
        ..Default::default()
    };
    let t = Table {
        insert: Vec3::new(7.0, 8.0, 0.0),
        col_widths: vec![3.0, 3.0],
        row_heights: vec![2.0],
        cells: vec![vec![symbol(0.75, 0.25), symbol(1.25, 0.5)]],
        title: false,
        header: false,
        ..Default::default()
    };
    d.add(&Space::Model, Common::default(), EntityKind::Table(t.clone())).unwrap();
    for version in [Version::R2000, Version::R2018] {
        for binary in [false, true] {
            let out = write_with(&d, "blocks.dxf", &SaveOptions { version: Some(version), binary }).unwrap();
            let back = crate::read_dxf(&out).unwrap();
            let e = back.model.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).unwrap();
            let EntityKind::Table(mut table) = e.kind.clone() else { panic!("missing table") };
            assert_eq!(table.cells, t.cells);
            table.insert = Vec3::new(10.0, 20.0, 0.0);
            let symbols = forja_render::table_geometry(&back, &table).blocks;
            assert_eq!(symbols.len(), 2);
            assert_eq!(symbols[0].insert, Vec3::new(10.75, 19.5, 0.0));
            assert_eq!(symbols[1].insert, Vec3::new(14.25, 19.5, 0.0));
            assert_eq!(symbols[1].rotation, 0.5);
            assert_eq!(symbols[0].scale, Vec3::new(0.25, 0.25, 0.25));
            assert!(back.block(&symbols[1].block).is_some());
        }
    }
}
