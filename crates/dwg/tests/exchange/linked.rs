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
