// SPDX-License-Identifier: MIT OR Apache-2.0
//! Synthetic R2018 records. Every rejection has a valid outer frame and CRC.
use super::{Decoded, Stream, XValue};

fn long(s: &mut Stream, n: i32) {
    s.bits(0, 2);
    s.bytes(&n.to_le_bytes());
}

fn expression(value_type: i16) -> Stream {
    let mut s = Stream::default();
    long(&mut s, -1);
    s.small(33);
    long(&mut s, 329);
    s.bits(0, 2);
    s.bytes(&value_type.to_le_bytes());
    s
}

fn element() -> Stream {
    let mut s = expression(-9999);
    s.small(7);
    s.small(33);
    long(&mut s, 329);
    s.small(0);
    s
}

fn graph(target: u8, second_id: u8, next: i32) -> Stream {
    let mut s = Stream::default();
    for n in [7, 7, 2] {
        s.small(n);
    }
    // Two nodes with nonconsecutive expression IDs and one directed edge.
    for (slot, id, links) in [(0, 2, [-1, -1, 0, 0]), (1, second_id, [0, 0, -1, -1])] {
        for n in [slot, 32, id] {
            s.small(n);
        }
        for link in links {
            long(&mut s, link);
        }
    }
    for n in [1, 0, 0, 1, 0, target] {
        s.small(n);
    }
    for link in [-1, next, -1, -1, -1] {
        long(&mut s, link);
    }
    s
}

#[test]
fn graph_preserves_sparse_ids_and_rejects_bad_links() {
    let name = "ACAD_EVALUATION_GRAPH";
    let s = graph(1, 7, -1);
    let g = s.groups(name, &[], &[41, 42]);
    assert!(g.windows(2).any(|p| p == [(95, XValue::Int(7)), (360, XValue::Handle(42))]));
    for bad in [graph(2, 7, -1), graph(1, 2, -1), graph(1, 7, 1)] {
        assert_eq!(bad.decode(name, &[], &[41, 42]), Decoded::Skipped(500));
    }
    for links in [&[41u8][..], &[41, 0], &[41, 42, 43]] {
        assert_eq!(s.decode(name, &[], links), Decoded::Skipped(500));
    }
    let mut huge = Stream::default();
    huge.small(1);
    huge.small(1);
    long(&mut huge, i32::MAX);
    assert_eq!(huge.decode(name, &[], &[]), Decoded::Skipped(500));
}

#[test]
fn representation_needs_a_non_null_block() {
    let mut s = Stream::default();
    s.small(1);
    let name = "ACDB_BLOCKREPRESENTATION_DATA";
    assert!(s.groups(name, &[], &[21]).contains(&(340, XValue::Handle(21))));
    assert_eq!(s.decode(name, &[], &[0]), Decoded::Skipped(500));
    let marker = "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION";
    assert_eq!(s.groups(marker, &[], &[0]).last(), Some(&(70, XValue::Int(1))));
    assert_eq!(s.decode(marker, &[], &[0, 1]), Decoded::Skipped(500));
}

#[test]
fn grip_expression_distinguishes_sentinels_from_distances() {
    let name = "BLOCKGRIPLOCATIONCOMPONENT";
    for (v, want) in [(f64::MAX / 10., 1.797_693_134_862_314e99), (f64::MIN_POSITIVE * 10., 0.), (1e101, 1e101), (-2.75, -2.75)] {
        let mut s = expression(40);
        s.real(v);
        s.small(3);
        s.small(1);
        let g = s.groups(name, &["UpdatedX"], &[]);
        assert!(g.contains(&(140, XValue::Real(want))));
        assert_eq!(s.decode(name, &[], &[]), Decoded::Skipped(500));
    }
    let mut s = expression(70);
    s.small(1);
    s.small(3);
    s.small(1);
    let g = s.groups(name, &["Flip"], &[]);
    assert!(g.windows(2).any(|p| p == [(70, XValue::Int(70)), (70, XValue::Int(1))]));
    let mut s = expression(40);
    s.real(f64::INFINITY);
    s.small(3);
    s.small(1);
    assert_eq!(s.decode(name, &["X"], &[]), Decoded::Skipped(500));
}

fn one_point() -> Stream {
    let mut s = element();
    s.bits(0b10, 2);
    s.real(2.5);
    s.bits(0b1010, 4);
    s
}

#[test]
fn point_puts_the_grip_before_its_property_links() {
    let mut s = one_point();
    for n in [1, 6, 1, 6, 6] {
        s.small(n);
    }
    s.bits(0b011010, 6);
    let name = "BLOCKPOINTPARAMETER";
    let texts = ["Origin", "MoveX", "MoveY", "Posición", "Medida"];
    let groups = s.groups(name, &texts, &[]);
    assert!(groups.windows(4).any(|p| p == [(93, XValue::Int(6)), (170, XValue::Int(1)), (91, XValue::Int(6)), (301, XValue::Text("MoveX".into()))]));
    assert!(groups.contains(&(303, XValue::Text("Posición".into()))));
    assert_eq!(s.decode(name, &texts[..4], &[]), Decoded::Skipped(500));
    while s.0.pop().is_some() {
        assert_eq!(s.decode(name, &texts, &[]), Decoded::Skipped(500));
    }
}

#[test]
fn visibility_membership_and_nested_parameters_are_checked() {
    let mut s = one_point();
    for n in [0, 0, 2] {
        s.small(n);
    }
    s.bits(0b10, 2);
    for n in [2, 1, 1] {
        s.small(n);
    }
    let name = "BLOCKVISIBILITYPARAMETER";
    let texts = ["View", "Level", "Visibility", "Upper"];
    let mut nested = s.clone();
    s.small(0);
    nested.small(1);
    let g = s.groups(name, &texts, &[20, 21, 21]);
    assert!(g.contains(&(332, XValue::Handle(21))));
    for handles in [&[20u8, 21, 22][..], &[20, 20, 20], &[20, 21]] {
        assert_eq!(s.decode(name, &texts, handles), Decoded::Skipped(500));
    }
    assert_eq!(nested.decode(name, &texts, &[20, 21, 21]), Decoded::Skipped(500));
    assert!(nested.groups(name, &texts, &[20, 21, 21, 23]).contains(&(333, XValue::Handle(23))));
}

fn action(count: u8) -> Stream {
    let mut s = element();
    s.real(4.5);
    s.bits(0b1010, 4);
    s.small(count);
    s.small(0);
    s
}

#[test]
fn move_preserves_selection_order_and_anchor() {
    let mut s = action(2);
    s.small(1);
    s.small(1);
    s.bits(0b0110, 4);
    s.bytes(&[0]);
    let name = "BLOCKMOVEACTION";
    let texts = ["Move", "X", "Y"];
    let g = s.groups(name, &texts, &[4, 3]);
    assert!(g.windows(3).any(|p| p == [(330, XValue::Handle(4)), (330, XValue::Handle(3)), (1010, XValue::Real(4.5))]));
    assert_eq!(s.decode(name, &texts, &[4]), Decoded::Skipped(500));
}

#[test]
fn lookup_keeps_cell_text_and_rejects_oversized_or_truncated_tables() {
    let name = "BLOCKLOOKUPACTION";
    let texts = ["Table", "M8 ", "M10", "Custom", "Size"];
    let mut s = action(0);
    for n in [2, 1, 8, 1, 0] {
        s.small(n);
    }
    s.bits(0b111, 3);
    let g = s.groups(name, &texts, &[]);
    assert!(g.windows(2).any(|p| p == [(302, XValue::Text("M8 ".into())), (302, XValue::Text("M10".into()))]));
    assert_eq!(s.decode(name, &texts[..4], &[]), Decoded::Skipped(500));
    let mut huge = action(0);
    long(&mut huge, 32767);
    long(&mut huge, 32767);
    assert_eq!(huge.decode(name, &texts, &[]), Decoded::Skipped(500));
}

#[test]
fn linear_parameter_keeps_grip_slots_before_connections_and_range() {
    let mut s = element();
    s.bits(0b10, 2);
    s.bits(0b101010, 6);
    s.real(8.);
    s.bits(0b1010, 4);
    // Four properties, only the third connected. Then the four slot IDs.
    for n in [0, 0, 1, 6, 0, 0, 6, 0, 0, 0] {
        s.small(n);
    }
    s.real(-2.);
    s.small(1);
    s.bits(0b101010, 6);
    let mut listed = s.clone();
    s.small(0);
    listed.small(1);
    let texts = ["Width", "EndX", "Length", "Horizontal"];
    let name = "BLOCKLINEARPARAMETER";
    let g = s.groups(name, &texts, &[]);
    assert!(g.windows(3).any(|p| p == [(170, XValue::Int(4)), (91, XValue::Int(0)), (91, XValue::Int(6))]));
    assert!(g.contains(&(303, XValue::Text("EndX".into()))));
    assert!(g.contains(&(140, XValue::Real(-2.))));
    assert_eq!(listed.decode(name, &texts, &[]), Decoded::Skipped(500));
}

#[test]
fn stretch_window_keeps_both_coordinates_and_target_indices() {
    let mut s = action(1);
    s.small(1);
    s.small(1);
    s.small(2);
    for v in [2.5f64, -1.5, 6., 4.] {
        s.bytes(&v.to_le_bytes());
    }
    for n in [1, 2, 0, 3, 0] {
        s.small(n);
    }
    s.bits(0b0110, 4);
    s.bytes(&[0]);
    let name = "BLOCKSTRETCHACTION";
    let labels = ["Stretch", "X", "Y"];
    let g = s.groups(name, &labels, &[12, 12]);
    assert!(g.contains(&(1021, XValue::Real(-1.5))));
    assert!(g.windows(4).any(|p| p == [(331, XValue::Handle(12)), (74, XValue::Int(2)), (94, XValue::Int(0)), (94, XValue::Int(3))]));
    assert_eq!(s.decode(name, &labels, &[12]), Decoded::Skipped(500));
}

#[test]
fn rotation_action_places_property_links_before_base_point() {
    let mut s = action(1);
    s.real(5.5);
    s.bits(0b1010, 4);
    s.small(3);
    s.small(3);
    s.0.push(true);
    s.bits(0b101010, 6);
    s.small(3);
    let texts = ["Rotate", "X", "Y", "Angle"];
    let g = s.groups("BLOCKROTATEACTION", &texts, &[24]);
    assert!(g.windows(2).any(|p| p == [(302, XValue::Text("Y".into())), (1011, XValue::Real(5.5))]));
    assert_eq!(g.last(), Some(&(303, XValue::Text("Angle".into()))));
}

#[test]
fn older_grip_revisions_keep_the_value_optional_only_where_observed() {
    let name = "BLOCKGRIPLOCATIONCOMPONENT";
    for (major, minor, typed, valid) in [(27, 25, false, true), (31, 125, true, true), (31, 125, false, false), (31, 126, true, false)] {
        let mut s = Stream::default();
        long(&mut s, -1);
        s.small(major);
        s.small(minor);
        if typed {
            s.small(40);
            s.real(0.25);
        } else {
            s.bits(0, 2);
            s.bytes(&(-9999i16).to_le_bytes());
        }
        s.small(96);
        s.small(80);
        if valid {
            let groups = s.groups(name, &["UpdatedEndX"], &[]);
            assert_eq!(groups.contains(&(140, XValue::Real(0.25))), typed);
            assert!(groups.contains(&(91, XValue::Int(80))));
        } else {
            assert_eq!(s.decode(name, &["UpdatedEndX"], &[]), Decoded::Skipped(500));
        }
    }
}

#[test]
fn polar_parameter_keeps_separate_length_and_angle_ranges() {
    let mut s = element();
    s.bits(0b10, 2);
    s.bits(0b101010_010110, 12);
    for v in [0, 0, 0, 0, 5, 2, 0, 0, 0] {
        s.small(v);
    }
    s.real(2.5);
    s.small(1);
    s.bits(0b10101010, 8);
    s.small(3);
    s.bits(2, 2);
    s.real(std::f64::consts::TAU);
    s.bits(0b1010, 4);
    let g = s.groups("BLOCKPOLARPARAMETER", &["Polar", "Length", "", "Angle", ""], &[]);
    assert!(g.contains(&(307, XValue::Text("Angle".into()))));
    assert!(g.contains(&(146, XValue::Real(std::f64::consts::TAU))));
    let mut grip = element();
    grip.small(3);
    grip.small(4);
    grip.bits(0b1010101, 7);
    long(&mut grip, -1);
    let g = grip.groups("BLOCKPOLARGRIP", &["End Grip"], &[]);
    assert_eq!(g.last(), Some(&(100, XValue::Text("AcDbBlockPolarGrip".into()))));
}

#[test]
fn polar_stretch_keeps_rotation_targets_apart_from_vertices() {
    let mut s = action(1);
    for _ in 0..6 {
        s.small(1);
    }
    s.small(2);
    for v in [2.5f64, -1.5, 6., 4.] {
        s.bytes(&v.to_le_bytes());
    }
    for v in [1, 1, 1, 2, 0] {
        s.small(v);
    }
    s.bits(0b011010, 6);
    let labels = ["Polar Stretch", "X", "Y", "Base", "End", "UpdatedBase", "UpdatedEnd"];
    let kind = "BLOCKPOLARSTRETCHACTION";
    let g = s.groups(kind, &labels, &[12, 15, 12]);
    assert!(g.contains(&(331, XValue::Handle(15))));
    assert!(g.windows(3).any(|p| p == [(332, XValue::Handle(12)), (75, XValue::Int(1)), (76, XValue::Int(2))]));
    assert_eq!(s.decode(kind, &labels, &[12, 15]), Decoded::Skipped(500));
    s.0.push(false);
    assert_eq!(s.decode(kind, &labels, &[12, 15, 12]), Decoded::Skipped(500));
}
