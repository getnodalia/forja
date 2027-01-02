// SPDX-License-Identifier: MIT OR Apache-2.0
//! File references, data tables and associative objects in synthetic DWG frames.

use super::{Decoded, Entity, Stream, XValue};
use forja_dwg::entity::UnderlayKind;

fn numbers(values: &[u8]) -> Stream {
    let mut s = Stream::default();
    for &v in values {
        s.small(v);
    }
    s
}

fn reference(angle: f64, scale: f64, clips: u8) -> Stream {
    let mut s = Stream::default();
    s.bits(0b101001, 6);
    for v in [10., -4., 0., angle, scale, 90., 80.] {
        s.real(v);
    }
    s.bytes(&[11, 75, 25]);
    s.small(clips);
    s
}

#[test]
fn dgn_definition_and_transformed_reference() {
    let path = "../drawings/floor.dgn";
    let name = "DGNDEFINITION";
    let empty = Stream::default();
    let g = empty.groups(name, &[path, "Default"], &[]);
    assert_eq!(g[1..], [(1, XValue::Text(path.into())), (2, XValue::Text("Default".into()))]);
    assert_eq!(empty.decode(name, &[path, ""], &[]), Decoded::Skipped(500));
    let s = reference(std::f64::consts::FRAC_PI_4, 100., 0);
    let name = "DGNUNDERLAY";
    let Decoded::Entity(Entity::Underlay(u)) = s.decode(name, &[], &[13]) else { panic!("missing DGN") };
    assert_eq!(u.kind, UnderlayKind::Dgn);
    assert_eq!((u.definition, u.insertion, u.scale), (13, [10., -4., 0.], [100., 90., 80.]));
    assert_eq!(u.rotation, std::f64::consts::FRAC_PI_4);
    assert_eq!((u.flags, u.contrast, u.fade), (11, 75, 25));
    assert_eq!(s.decode(name, &[], &[]), Decoded::Skipped(500));
}

#[test]
fn ambiguous_underlay_placement_needs_the_bridge() {
    for s in [reference(f64::NAN, 1., 0), reference(0., 0., 0), reference(0., 1., 2), reference(0., f64::INFINITY, 0)] {
        for name in ["DGNUNDERLAY", "PDFUNDERLAY"] {
            assert_eq!(s.decode(name, &[], &[13]), Decoded::Skipped(500));
        }
    }
}

#[test]
fn data_table_is_column_major_with_separate_strings() {
    let name = "DATATABLE";
    let mut s = numbers(&[2, 2, 2, 3, 1, 7]);
    s.bits(0, 2);
    s.bytes(&(-12i32).to_le_bytes());
    let texts = ["Mapping", "Name", "A", "B", "Index"];
    let groups = s.groups(name, &texts, &[]);
    assert_eq!(groups[4], (1, XValue::Text("Mapping".into())));
    assert_eq!(groups[8], (3, XValue::Text("B".into())));
    assert_eq!(groups[10], (2, XValue::Text("Index".into())));
    assert_eq!(groups[11..], [(93, XValue::Int(7)), (93, XValue::Int(-12))]);
    assert_eq!(s.decode(name, &texts[..4], &[]), Decoded::Skipped(500));
    assert_eq!(s.decode(name, &texts, &[1]), Decoded::Skipped(500));
}

#[test]
fn data_table_rejects_unknown_columns_and_excessive_dimensions() {
    let name = "DATATABLE";
    let mut large = numbers(&[2, 1]);
    large.bits(0, 2);
    large.bytes(&u32::MAX.to_le_bytes());
    large.small(1);
    for s in [large, numbers(&[2, 1, 1, 8, 1]), numbers(&[2, 1, 2, 1, 7])] {
        assert_eq!(s.decode(name, &["", "Field"], &[]), Decoded::Skipped(500));
    }
}

#[test]
fn persistent_identifiers_keep_both_lists_and_trailing_flag() {
    let name = "ACDBASSOCPERSSUBENTMANAGER";
    let mut s = numbers(&[2, 3, 0, 2, 8, 0, 2, 3, 8, 1, 8, 0]);
    assert_eq!(s.decode(name, &[], &[]), Decoded::Skipped(500));
    s.0.push(false);
    let groups = s.groups(name, &[], &[]);
    assert_eq!(groups[9..], [(90, XValue::Int(8)), (90, XValue::Int(1)), (90, XValue::Int(8)), (90, XValue::Int(0)), (290, XValue::Int(0))]);
    assert_eq!(s.decode(name, &[], &[3]), Decoded::Skipped(500));
    let plain = "ACDBPERSSUBENTMANAGER";
    let s = numbers(&[2, 0, 2, 8, 0, 2, 3, 8]);
    assert_eq!(s.groups(plain, &[], &[]).last(), Some(&(90, XValue::Int(8))));
    for s in [numbers(&[2, 0, 2, 8, 0, 3, 3, 8]), numbers(&[2, 0, 2, 8, 1, 0])] {
        assert_eq!(s.decode(plain, &[], &[]), Decoded::Skipped(500));
    }
}

#[test]
fn association_network_distinguishes_owned_and_referenced_actions() {
    let name = "ACDBASSOCNETWORK";
    let mut s = numbers(&[2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 2]);
    s.0.extend([true, false]);
    s.small(0);
    let g = s.groups(name, &[], &[3, 0, 6, 8]);
    assert_eq!(g[g.len() - 3..], [(360, XValue::Handle(6)), (330, XValue::Handle(8)), (90, XValue::Int(0))]);
    assert_eq!(s.decode(name, &[], &[3, 0, 6]), Decoded::Skipped(500));
    assert_eq!(s.decode(name, &[], &[3, 0, 6, 8, 9]), Decoded::Skipped(500));
}

#[test]
fn associative_dependencies_keep_the_chain_without_evaluating_it() {
    let mut s = numbers(&[2, 0]);
    s.0.extend([true, false, true, true]);
    s.small(0);
    s.0.push(false);
    s.small(1);
    let name = "ACDBASSOCDEPENDENCY";
    let g = s.groups(name, &[], &[12, 3, 9, 0]);
    assert_eq!(g[8..11], [(330, XValue::Handle(12)), (290, XValue::Int(0)), (330, XValue::Handle(3))]);
    assert_eq!(s.decode(name, &[], &[12, 3, 9]), Decoded::Skipped(500));
    let mut a = numbers(&[2, 0, 1, 1, 1]);
    a.0.push(true);
    a.bits(0b10101010, 8);
    let groups = a.groups("ACDBASSOCACTION", &[], &[5, 6, 7]);
    assert_eq!(groups[8], (360, XValue::Handle(7)));
}

fn table_style() -> Stream {
    let mut s = Stream::default();
    s.bytes(&[0]);
    s.small(0);
    s.small(4);
    for id in 0..=3 {
        if id > 0 {
            s.small(id);
        }
        // Cell format and background colour.
        for n in [0, 1, 0, 0, 0, 0] {
            s.small(n);
        }
        s.bytes(&[0]);
        for _ in 0..5 {
            s.small(0);
        }
        s.bits(0b1010, 4);
        s.small(2);
        s.small(0);
        s.small(0);
        s.bytes(&[0]);
        s.real(2.5);
        for n in [0, 0, id, 0] {
            s.small(n);
        }
        if id == 0 {
            s.small(3);
        }
    }
    s
}

#[test]
fn table_template_must_resolve_without_consuming_the_row_styles() {
    use forja_dwg::file::{Contents, ObjectRef};
    use forja_dwg::version::Version;

    let style = table_style();
    let texts = ["Example", "", "Table", "", "Title", "", "Header", "", "Data"];
    let name = "TABLESTYLE";
    let rows = [12, 0, 13, 14, 15];
    let groups = style.groups(name, &texts, &rows);
    let links: Vec<_> = groups.iter().filter(|(code, _)| *code == 7).map(|(_, v)| v.clone()).collect();
    assert_eq!(links, [XValue::Handle(15), XValue::Handle(13), XValue::Handle(14)]);
    assert_eq!(style.decode(name, &texts, &[12, 0, 13, 14, 15, 16]), Decoded::Skipped(500));

    let drawing = |kind, target: u8| {
        let classes = vec![super::class(500, name), super::class(501, kind)];
        let mut data = style.frame(&classes[0], 42, &texts, &rows);
        let offset = data.len();
        data.extend(Stream::default().frame(&classes[1], target, &[], &[]));
        forja_dwg::read_contents(&Contents {
            version: Version::R2018,
            classes,
            codepage: 0,
            maintenance: 0,
            variables: Default::default(),
            measurement: None,
            summary: Default::default(),
            objects: vec![ObjectRef { handle: 42, offset: 0 }, ObjectRef { handle: target.into(), offset }],
            data: data.into(),
        })
    };
    let d = drawing("TABLETEMPLATE", 12);
    assert!(d.damaged.is_empty());
    assert_eq!(d.skipped.get(&501), Some(&1));
    assert!(d.objects.contains_key(&42));
    for d in [drawing("TABLETEMPLATE", 11), drawing("SPATIAL_INDEX", 12)] {
        assert_eq!(d.damaged.first().map(|(h, _)| *h), Some(42));
    }
}

fn geometry(width: f64, last: f64) -> Stream {
    let mut s = numbers(&[1, 2, 2, 3]);
    s.real(width);
    s.real(2.0);
    s.small(0); // empty cell
    s.small(7);
    s.real(8.0);
    s.real(4.0);
    s.small(2);
    for x in [1.0, 3.0] {
        for v in [x, -2.0, 0.0, x + 1.0, -3.0, 0.0, 2.0, 2.0, 4.0, 3.0, last] {
            s.real(v);
        }
    }
    s
}

#[test]
fn table_geometry_keeps_empty_cells_and_repeated_content() {
    let g = geometry(1.0, 0.0).groups("TABLEGEOMETRY", &[], &[0, 17]);
    assert_eq!(g.len(), 36);
    assert_eq!(g[7..9], [(330, XValue::Handle(0)), (94, XValue::Int(0))]);
    assert_eq!(g[12..14], [(330, XValue::Handle(17)), (94, XValue::Int(2))]);
    assert_eq!(g[14..16], [(10, XValue::Real(1.0)), (20, XValue::Real(-2.0))]);
    assert_eq!(g[25], (10, XValue::Real(3.0)));
    assert_eq!(g[35], (95, XValue::Int(0)));
}

#[test]
fn table_geometry_needs_bounded_counts_dimensions_and_links() {
    let name = "TABLEGEOMETRY";
    let good = geometry(2.0, 0.0);
    for handles in [&[0][..], &[0, 17, 18]] {
        assert_eq!(good.decode(name, &[], handles), Decoded::Skipped(500));
    }
    let mut overflow = Stream::default();
    overflow.bits(0, 2);
    overflow.bytes(&u32::MAX.to_le_bytes());
    overflow.small(2);
    overflow.small(1);
    let mut truncated = good;
    truncated.0.pop();
    let bad = [overflow, numbers(&[1, 2, 1]), truncated, geometry(-1.0, 0.0), geometry(f64::NAN, 0.0), geometry(1.0, 0.5)];
    for s in bad {
        assert_eq!(s.decode(name, &[], &[0, 17]), Decoded::Skipped(500));
    }
}

fn revision(s: &mut Stream) {
    s.small(33);
    s.bits(0, 2);
    s.bytes(&329u32.to_le_bytes());
}

#[test]
fn solid_history_requires_a_graph_and_known_flags() {
    let mut s = Stream::default();
    revision(&mut s);
    s.small(1);
    let name = "ACSH_HISTORY_CLASS";
    let mut flagged = s.clone();
    s.bits(0, 2);
    flagged.bits(1, 2);
    let groups = s.groups(name, &[], &[12]);
    assert_eq!(groups[3], (360, XValue::Handle(12)));
    assert_eq!(s.decode(name, &[], &[0]), Decoded::Skipped(500));
    assert_eq!(flagged.decode(name, &[], &[12]), Decoded::Skipped(500));
}

fn primitive(z: f64) -> Stream {
    let mut s = Stream::default();
    s.bits(0, 2);
    s.bytes(&u32::MAX.to_le_bytes());
    revision(&mut s);
    s.bits(0, 2);
    s.bytes(&(-9999i16).to_le_bytes());
    s.small(1);
    revision(&mut s);
    for v in [1.0, 0.0, 0.0, 2.0, 0.0, 1.0, 0.0, -3.0, 0.0, 0.0, 1.0, z, 0.0, 0.0, 0.0, 1.0] {
        s.real(v);
    }
    s.small(0);
    s.bits(0, 2);
    s.bytes(&0xC000_0000u32.to_le_bytes());
    s.bytes(&[0]);
    s.small(3);
    revision(&mut s);
    s
}

fn box_node(height: f64, z: f64) -> Stream {
    let mut s = primitive(z);
    for v in [2.0, 3.0, height] {
        s.real(v);
    }
    s
}

#[test]
fn box_history_preserves_the_transform_material_and_lengths() {
    let name = "ACSH_BOX_CLASS";
    let s = box_node(5.0, 2.5);
    let groups = s.groups(name, &[], &[23]);
    assert_eq!(groups.len(), 33);
    assert!(groups.contains(&(51, XValue::Real(2.5f64.to_degrees()))));
    assert!(groups.contains(&(347, XValue::Handle(23))));
    assert_eq!(groups[30..], [(40, XValue::Real(2.0)), (41, XValue::Real(3.0)), (42, XValue::Real(5.0))]);
    assert_eq!(s.decode(name, &[], &[0]), Decoded::Skipped(500));
    for bad in [box_node(0.0, 1.0), box_node(1.0, f64::MAX), box_node(f64::NAN, 1.0)] {
        assert_eq!(bad.decode(name, &[], &[23]), Decoded::Skipped(500));
    }
}

fn extrusion(length: f64, translation: f64, bits: u32) -> Stream {
    let mut s = primitive(2.0);
    for v in [0.0, 0.0, length, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        s.real(v);
    }
    s.bits(1, 1);
    s.small(0);
    s.small(2);
    s.bits(0b10010, 5);
    s.bits(0b101010, 6);
    for x in [translation, 0.0] {
        for v in [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] {
            s.real(v);
        }
    }
    s.small(77);
    s.bits(0, 2);
    s.bytes(&bits.to_le_bytes());
    s.bytes(&[0x5a; 84]);
    s.small(0);
    s
}

#[test]
fn extrusion_keeps_exactly_the_declared_profile_and_both_matrices() {
    let name = "ACSH_EXTRUSION_CLASS";
    let s = extrusion(4.5, -12.0, 672);
    let g = s.groups(name, &[], &[23]);
    assert_eq!(g.len(), 87);
    assert_eq!(g[32], (30, XValue::Real(4.5)));
    assert_eq!(g[33..37], [(92, XValue::Int(77)), (90, XValue::Int(672)), (310, XValue::Binary(vec![0x5a; 84])), (93, XValue::Int(0))]);
    assert_eq!(g[46], (46, XValue::Real(-12.0)));
    assert_eq!(g[62], (47, XValue::Real(0.0)));
    assert_eq!(g[75], (290, XValue::Int(1)));
    assert_eq!(g[86], (100, XValue::Text("AcDbShExtrusion".into())));
    let mut short = s.clone();
    short.0.truncate(short.0.len() - 24);
    let mut extra = s.clone();
    extra.bytes(&[0xcc]);
    for bad in [short, extra, extrusion(0.0, 0.0, 672), extrusion(4.0, f64::NAN, 672), extrusion(4.0, 0.0, 673)] {
        assert_eq!(bad.decode(name, &[], &[23]), Decoded::Skipped(500));
    }
    assert_eq!(s.decode(name, &[], &[23, 24]), Decoded::Skipped(500));
}
