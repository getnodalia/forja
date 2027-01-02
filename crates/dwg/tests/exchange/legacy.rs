// SPDX-License-Identifier: MIT OR Apache-2.0
//! R2000 has inline TV strings, a data size in the header and a mandatory
//! dictionary handle. The outer frame does not contain a handle stream size.

use super::{Class, Decoded, Entity, Format, ObjectData, ObjectRef, Stream, Version, XValue, class, decode};

fn legacy(payload: &Stream, kind: &str, handles: &[u8]) -> Decoded {
    let mut body = Stream::default();
    body.bits(0, 2);
    body.bytes(&500u16.to_le_bytes());
    let data_bits = 18 + 32 + 16 + 4 + payload.0.len();
    body.bytes(&(data_bits as u32).to_le_bytes());
    body.bytes(&[1, 42]);
    body.bits(0b1010, 4);
    body.0.extend(&payload.0);
    body.bytes(&[0x51, 7, 0]);
    for &h in handles {
        body.bytes(&[0x51, h]);
    }
    let frame = body.finish(None);
    decode(&frame, ObjectRef { handle: 42, offset: 0 }, &[class(500, kind)], Format { version: Version::R2000, codepage: 0 }).unwrap()
}

fn groups(payload: &Stream, kind: &str, handles: &[u8]) -> Vec<(u16, XValue)> {
    let Decoded::Object(o) = legacy(payload, kind, handles) else { panic!("missing {kind}") };
    let ObjectData::Record(record) = o.data else { panic!("wrong record") };
    record.groups
}

fn tv(s: &mut Stream, value: &str) {
    s.small(value.len() as u8 + 1);
    s.bytes(value.as_bytes());
    s.bytes(&[0]);
}

fn minus_one(s: &mut Stream) {
    s.bits(0, 2);
    s.bytes(&u32::MAX.to_le_bytes());
}

#[test]
fn visibility_grip_has_distinct_expression_and_element_versions() {
    let grip = |revision| {
        let mut s = Stream::default();
        minus_one(&mut s);
        s.small(29);
        s.small(65);
        s.bits(0, 2);
        s.bytes(&(-9999i16).to_le_bytes());
        s.small(7);
        tv(&mut s, "Visibility");
        for n in [25, revision, 0, 1, 0] {
            s.small(n);
        }
        s.bits(0b1010100, 7);
        s.small(0);
        s
    };
    let name = "BLOCKVISIBILITYGRIP";
    let g = groups(&grip(104), name, &[]);
    assert_eq!(g[2..4], [(98, XValue::Int(29)), (99, XValue::Int(65))]);
    assert_eq!(g[5..8], [(300, XValue::Text("Visibility".into())), (98, XValue::Int(25)), (99, XValue::Int(104))]);
    assert_eq!(legacy(&grip(65), name, &[]), Decoded::Skipped(500));
}

#[test]
fn revision_one_network_has_no_parameter_lists() {
    let mut s = Stream::default();
    for n in [1, 0, 0, 0, 0, 0, 6, 0, 0] {
        s.small(n);
    }
    let name = "ACDBASSOCNETWORK";
    let g = groups(&s, name, &[0, 0]);
    assert_eq!(g[g.len() - 3], (90, XValue::Int(6)));
    assert_eq!(legacy(&s, name, &[0]), Decoded::Skipped(500));
    s.small(0);
    assert_eq!(legacy(&s, name, &[0, 0]), Decoded::Skipped(500));
}

#[test]
fn data_table_preserves_reals_and_object_links_in_column_order() {
    let table = |value| {
        let mut s = Stream::default();
        for n in [2, 2, 2] {
            s.small(n);
        }
        tv(&mut s, "Table");
        s.small(2);
        tv(&mut s, "Width");
        s.real(value);
        s.real(-2.5);
        s.small(6);
        tv(&mut s, "Objects");
        s
    };
    let name = "DATATABLE";
    let s = table(4.5);
    let g = groups(&s, name, &[11, 12]);
    assert_eq!(g[7..9], [(40, XValue::Real(4.5)), (40, XValue::Real(-2.5))]);
    assert_eq!(g[11..], [(360, XValue::Handle(11)), (360, XValue::Handle(12))]);
    for links in [&[11][..], &[11, 0], &[11, 12, 13]] {
        assert_eq!(legacy(&s, name, links), Decoded::Skipped(500));
    }
    assert_eq!(legacy(&table(f64::NAN), name, &[11, 12]), Decoded::Skipped(500));
}

#[test]
fn local_breaks_keep_each_path_and_reject_missing_or_nested_links() {
    let mut s = Stream::default();
    s.small(0);
    s.small(2);
    for _ in 0..2 {
        s.bits(0b101010, 6);
        minus_one(&mut s);
        s.bits(0b101010101010, 12);
        s.small(1);
        s.small(2);
        s.bits(0b1010, 4);
    }
    let name = "BREAKDATA";
    let g = groups(&s, name, &[15, 0, 0, 43, 0, 0, 44]);
    let references: Vec<_> = g.iter().filter(|(c, _)| *c == 331).cloned().collect();
    assert_eq!(references, [(331, XValue::Handle(43)), (331, XValue::Handle(44))]);
    assert_eq!(g[2], (330, XValue::Handle(15)));
    for links in [&[15, 0, 0, 43, 0, 0][..], &[15, 0, 0, 43, 0, 0, 0], &[15, 1, 0, 43, 0, 0, 44]] {
        assert_eq!(legacy(&s, name, links), Decoded::Skipped(500));
    }
}

#[test]
fn inline_pdf_definition_does_not_enable_legacy_dgn() {
    let mut s = Stream::default();
    tv(&mut s, "sheet.pdf");
    tv(&mut s, "1");
    assert_eq!(groups(&s, "PDFDEFINITION", &[])[1], (1, XValue::Text("sheet.pdf".into())));
    assert_eq!(legacy(&s, "DGNDEFINITION", &[]), Decoded::Skipped(500));
}

#[test]
fn scale_action_reads_interleaved_names_and_emits_ids_first() {
    let mut s = Stream::default();
    minus_one(&mut s);
    s.small(33);
    s.bits(0, 2);
    s.bytes(&329u32.to_le_bytes());
    s.bits(0, 2);
    s.bytes(&(-9999i16).to_le_bytes());
    s.small(10);
    tv(&mut s, "Scale");
    for n in [25, 104, 0] {
        s.small(n);
    }
    s.bits(0b1010101010, 10); // action point and empty selection
    s.bits(0b101010, 6);
    for (id, name) in [(1, "X"), (2, "Y")] {
        s.small(id);
        tv(&mut s, name);
    }
    s.bits(0b0101010, 7);
    for (id, name) in [(3, "Width"), (4, "Height"), (5, "Depth")] {
        s.small(id);
        tv(&mut s, name);
    }
    s.bytes(&[0]);
    let g = groups(&s, "BLOCKSCALEACTION", &[]);
    let tail = &g[g.len() - 6..];
    assert_eq!(tail[..3], [(94, XValue::Int(3)), (95, XValue::Int(4)), (96, XValue::Int(5))]);
    assert_eq!(tail[3..], [(303, XValue::Text("Width".into())), (304, XValue::Text("Height".into())), (305, XValue::Text("Depth".into()))]);
}

fn entity(version: Version, code: u16, payload: &Stream, handles: &[u8], classes: &[Class]) -> Decoded {
    let mut fields = Stream::default();
    fields.bytes(&[1, 42]);
    fields.bits(0b10010, 5); // no XDATA or preview, model space
    fields.bits(0b101, 3); // no reactors, implicit neighbours (R2000) or no dictionary (R2004)
    fields.bits(0b1101, 4); // by layer, line type scale 1
    fields.bits(0b000010, 6); // line type, plot style, visible
    fields.bytes(&[29]);
    fields.0.extend(&payload.0);
    let mut body = Stream::default();
    body.bits(0, 2);
    body.bytes(&code.to_le_bytes());
    let data_bits = 18 + 32 + fields.0.len();
    body.bytes(&(data_bits as u32).to_le_bytes());
    body.0.extend(fields.0);
    if version == Version::R2000 {
        body.bytes(&[0]); // null dictionary
    }
    body.bytes(&[0x51, 7]); // layer
    for &h in handles {
        body.bytes(&[0x51, h]);
    }
    let frame = body.finish(None);
    decode(&frame, ObjectRef { handle: 42, offset: 0 }, classes, Format { version, codepage: 0 }).unwrap()
}

fn modeler(code: u8, payload: &Stream, extra_handle: bool) -> Decoded {
    entity(Version::R2000, code.into(), payload, if extra_handle { &[8] } else { &[] }, &[])
}

fn sat(blocks: &[&[u8]], wires: u8) -> Stream {
    let mut s = Stream::default();
    s.bits(1, 2);
    s.small(1);
    for block in blocks {
        s.bits(0, 2);
        s.bytes(&(block.len() as u32).to_le_bytes());
        s.bytes(block);
    }
    s.small(0);
    s.bits(0b11101010, 8); // wireframe, point at origin
    s.small(4);
    s.bits(1, 1);
    s.small(wires);
    s.small(0);
    s.bits(1, 1);
    s
}

#[test]
fn modeler_lines_cross_blocks_and_keep_spaces() {
    let s = sat(&[b"first  \r", b"\n x", b"^z\r\n"], 0);
    for (code, name) in [(37, "REGION"), (38, "3DSOLID"), (39, "BODY")] {
        let decoded = modeler(code, &s, false);
        let Decoded::Entity(super::Entity::Modeler { common, kind, text, history: None }) = decoded else { panic!("missing {name}") };
        assert_eq!((common.handle, common.layer, kind), (42, Some(7), name));
        assert_eq!(text, "first  \r\n x^z\r\n");
    }
}

#[test]
fn incomplete_or_unsupported_sat_cannot_select_native_reading() {
    let mut excessive = Stream::default();
    excessive.bits(1, 2);
    excessive.small(1);
    excessive.bits(0, 2);
    excessive.bytes(&u32::MAX.to_le_bytes());
    let good = sat(&[b"line\r\n"], 0);
    let mut truncated = good.clone();
    truncated.0.pop();
    let mut binary = good.clone();
    binary.0[10] = true;
    binary.0[11] = false;
    let mut long = vec![b'^'; 128];
    long.extend(b"\r\n");
    for payload in [excessive, truncated, binary, sat(&[], 0)] {
        assert_eq!(modeler(38, &payload, false), Decoded::Skipped(38));
    }
    for payload in [sat(&[b"line"], 0), sat(&[b"NUL\0\r\n"], 0), sat(&[&long], 0), sat(&[b"x\r\n"], 1)] {
        assert_eq!(modeler(38, &payload, false), Decoded::Skipped(38));
    }
    assert_eq!(modeler(38, &good, true), Decoded::Skipped(38));
}

fn inline_table(cols: u8, width: f64, span: u8, block: bool) -> Stream {
    let mut s = Stream::default();
    s.bits(0b101010, 6);
    s.bits(0b11101010010, 11); // unit scale, zero rotation, +Z, no attributes
    s.small(22);
    s.bits(0b011010, 6);
    s.small(cols);
    s.small(1);
    for v in [width, 8.0, 2.5] {
        s.real(v);
    }
    for i in 0..2 {
        s.small(if block && i == 1 { 2 } else { 1 });
        s.bytes(&[0]);
        s.0.push(i == 1 && span > 1);
        s.0.push(false);
        s.small(if i == 0 { span } else { 1 });
        s.small(1);
        s.bits(2, 2);
        if i == 0 {
            tv(&mut s, "Schedule");
            s.bits(1, 1);
            s.bits(0, 2);
            s.bytes(&0x0004_4461u32.to_le_bytes());
            s.bytes(&[0]);
            s.small(5);
            s.real(0.75);
            s.small(0);
            s.bits(0, 2);
            s.bytes(&0xC300_003Fu32.to_le_bytes());
            s.bytes(&[0]);
            s.small(40);
            s.small(0);
        } else {
            if block {
                s.real(1.5);
                s.0.push(false);
            } else {
                s.small(0);
            }
            s.0.push(false);
        }
    }
    s.bits(1, 1);
    s.bits(0, 2);
    s.bytes(&0x0070_0018u32.to_le_bytes());
    for v in [0.1, 0.2, 0.5, 0.4, 0.3] {
        s.real(v);
    }
    s.bits(0, 3);
    s
}

#[test]
fn legacy_tables_keep_merges_overrides_and_block_cells_in_dxf_order() {
    let classes = [class(500, "ACAD_TABLE")];
    for version in [Version::R2000, Version::R2004] {
        let s = inline_table(2, 6.0, 2, false);
        let decoded = entity(version, 500, &s, &[17, 18, 0, 0], &classes);
        let Decoded::Entity(Entity::Table { block, groups: g, .. }) = decoded else { panic!("missing table") };
        assert_eq!(block, 17);
        assert_eq!(g[4..6], [(342, XValue::Handle(18)), (343, XValue::Handle(17))]);
        let heights: Vec<_> = g.iter().filter(|(c, _)| *c == 140).map(|(_, v)| v.clone()).collect();
        assert_eq!(heights, [0.3, 0.5, 0.4, 0.75].map(XValue::Real));
        assert_eq!(g[21..24], [(141, XValue::Real(2.5)), (142, XValue::Real(6.0)), (142, XValue::Real(8.0))]);
        assert!(g.contains(&(175, XValue::Int(2))));
        assert!(g.contains(&(173, XValue::Int(1))));
        assert!(g.contains(&(1, XValue::Text("Schedule".into()))));
        assert!(g.windows(2).any(|p| p == [(279, XValue::Int(40)), (69, XValue::Int(63))]));
        let s = inline_table(2, 6.0, 1, true);
        let decoded = entity(version, 500, &s, &[17, 18, 0, 21], &classes);
        let Decoded::Entity(Entity::Table { groups, .. }) = decoded else { panic!("missing block cell") };
        assert_eq!(groups[groups.len() - 3..], [(340, XValue::Handle(21)), (144, XValue::Real(1.5)), (179, XValue::Int(0))]);
    }
}

#[test]
fn bad_table_extents_fields_and_unconsumed_streams_defer() {
    let decode = |s: &Stream, handles: &[u8]| entity(Version::R2000, 500, s, handles, &[class(500, "ACAD_TABLE")]);
    let good = inline_table(2, 6.0, 2, false);
    let links = [17, 18, 0, 0];
    for bad in [&links[..3], &[17, 18, 0, 0, 0], &[17, 18, 9, 0], &[17, 0, 0, 0], &[0, 18, 0, 0]] {
        assert_eq!(decode(&good, bad), Decoded::Skipped(500));
    }
    for (cols, width, span) in [(0, 1.0, 1), (255, 1.0, 1), (2, f64::NAN, 1), (2, 0.0, 1), (2, 1.0, 3)] {
        assert_eq!(decode(&inline_table(cols, width, span, false), &links), Decoded::Skipped(500));
    }
    let mut bad = good.clone();
    bad.0.pop();
    assert_eq!(decode(&bad, &links), Decoded::Skipped(500));
    bad.0.push(true);
    assert_eq!(decode(&bad, &links), Decoded::Skipped(500));
    let mut extra = good;
    extra.0.push(false);
    assert_eq!(decode(&extra, &links), Decoded::Skipped(500));
}

fn content_object(point_bytes: u8, date_bytes: u8, columns: u8) -> Stream {
    let mut s = Stream::default();
    tv(&mut s, "Schedule");
    tv(&mut s, "");
    s.small(1);
    tv(&mut s, "A");
    for n in [0, 0, 3, 0, 0] {
        s.small(n);
    }
    s.real(3.0);
    for n in [1, columns, 0] {
        s.small(n);
    }
    tv(&mut s, "Note");
    s.small(0);
    s.small(1);
    tv(&mut s, "checksum");
    s.small(2);
    s.real(45.0);
    for n in [0, 3, 1, 32, point_bytes] {
        s.small(n);
    }
    for v in [2.5f64, -3.0, 4.0] {
        s.bytes(&v.to_le_bytes());
    }
    for n in [0, 0, 1, 8, date_bytes] {
        s.small(n);
    }
    s.bytes(&[0x5a; 8]);
    for n in [0, 0, 4, 0, 0, 1, 0, 0, 0, 0, 0, 2, 0, 3] {
        s.small(n);
    }
    s.real(1.0);
    for n in [0, 4, 0, 0] {
        s.small(n);
    }
    s
}

#[test]
fn separate_table_content_preserves_multiple_items_and_custom_data() {
    let s = content_object(24, 8, 1);
    let name = "TABLECONTENT";
    let g = groups(&s, name, &[23, 24]);
    assert!(g.contains(&(300, XValue::Text("checksum".into()))));
    assert!(g.contains(&(140, XValue::Real(45.0))));
    assert!(g.contains(&(21, XValue::Real(-3.0))));
    assert!(g.contains(&(310, XValue::Binary(vec![0x5a; 8]))));
    assert!(g.contains(&(340, XValue::Handle(23))));
    assert_eq!(g.last(), Some(&(340, XValue::Handle(24))));
    for bad in [content_object(23, 8, 1), content_object(24, 255, 1), content_object(24, 8, 2)] {
        assert_eq!(legacy(&bad, name, &[23, 24]), Decoded::Skipped(500));
    }
    assert_eq!(legacy(&s, name, &[23, 0]), Decoded::Skipped(500));
    assert_eq!(legacy(&s, name, &[23, 24, 25]), Decoded::Skipped(500));
}

const END_SAB: &[u8] = b"\x11\x0e\x03End\x0e\x02of\x0e\x04ACIS\x0d\x04data";

fn sab(revision: u32) -> Vec<u8> {
    let mut bytes = b"ACIS BinaryFile".to_vec();
    bytes.extend(revision.to_le_bytes());
    bytes.extend([0; 4]);
    // A marker inside the payload must not truncate it.
    bytes.extend(END_SAB);
    bytes.extend([0xff, 0x00, 0x80, 0x01]);
    bytes.extend(END_SAB);
    bytes
}

fn binary_payload(data: &[u8], late: bool, point: &[f64]) -> Stream {
    let mut s = Stream::default();
    s.bits(0, 2);
    s.small(2);
    s.bytes(data);
    s.bits(3, 2);
    for &v in point {
        s.real(v);
    }
    for _ in point.len()..3 {
        s.bits(2, 2);
    }
    s.small(4);
    s.bits(0b110101, 6);
    if late {
        s.bits(2, 2);
    }
    s
}

fn binary(version: Version, code: u16, payload: &Stream, handles: &[u8]) -> Decoded {
    if version == Version::R2004 {
        return entity(version, code, payload, handles, &[]);
    }
    let kind = if code == 37 { "REGION" } else { "3DSOLID" };
    let frame = payload.versioned_frame(&class(code, kind), 42, &[], handles, version);
    decode(&frame, ObjectRef { handle: 42, offset: 0 }, &[], Format { version, codepage: 0 }).unwrap()
}

#[test]
fn inline_binary_bodies_preserve_unaligned_bytes_and_display_points() {
    for (v, revision) in [(Version::R2004, 20_800), (Version::R2007, 21_200), (Version::R2010, 21_500)] {
        let bytes = sab(revision);
        let late = v >= Version::R2007;
        for n in 0..=3 {
            let coords = &[2.5, -1.0, 4.0][..n];
            let payload = binary_payload(&bytes, late, coords);
            let mut expected = [0.0; 3];
            expected[..n].copy_from_slice(coords);
            for code in [37, 38] {
                let history = (late && code == 38).then_some(8u8);
                let decoded = binary(v, code, &payload, history.as_slice());
                let Decoded::BinaryModeler(body) = decoded else { panic!("missing {v:?} binary body") };
                assert_eq!(body.common.handle, 42);
                assert_eq!(body.common.layer, Some(7));
                assert_eq!(body.sab, bytes);
                assert_eq!(body.point, expected);
                assert_eq!(body.history, history.map(u64::from));
            }
        }
    }
}

#[test]
fn stored_bodies_require_complete_revision_and_history() {
    let mut s = Stream::default();
    s.bits(0b11101010, 8);
    s.small(4);
    s.bits(0b110101, 6);
    s.bits(2, 2);
    s.bits(1, 1);
    s.bits(0, 2);
    s.bytes(&0x1234_5678u32.to_le_bytes());
    for v in [0xABCDu16, 0xEDCB] {
        s.bits(0, 2);
        s.bytes(&v.to_le_bytes());
    }
    s.bytes(&[1, 2, 3, 4, 5, 6, 7, 8]);
    s.bits(2, 2);
    for v in [Version::R2013, Version::R2018] {
        for code in [37, 38] {
            let link = (code == 38).then_some(8u8);
            let d = binary(v, code, &s, link.as_slice());
            let Decoded::Entity(Entity::StoredModeler { common, revision, history, .. }) = d else { panic!("missing stored body") };
            assert_eq!(common.handle, 42);
            assert_eq!(revision, "{12345678-abcd-edcb-0102-030405060708}");
            assert_eq!(history, link.map(u64::from));
        }
        let mut short = s.clone();
        short.0.pop();
        assert_eq!(binary(v, 38, &short, &[8]), Decoded::Skipped(38));
        assert_eq!(binary(v, 37, &s, &[8]), Decoded::Skipped(37));
        for links in [&[][..], &[42], &[8, 9]] {
            assert_eq!(binary(v, 38, &s, links), Decoded::Skipped(38));
        }
    }
}

#[test]
fn incomplete_binary_bodies_and_wrong_links_defer() {
    let v = Version::R2007;
    let data = sab(21_200);
    let valid = binary_payload(&data, true, &[]);
    let mut extra = valid.clone();
    extra.0.push(false);
    let mut broken = data.clone();
    broken[0] = 0;
    for payload in [
        extra,
        binary_payload(&broken, true, &[]),
        binary_payload(&data[..data.len() - 1], true, &[]),
        binary_payload(&data, false, &[]),
        binary_payload(&data, true, &[f64::NAN]),
        binary_payload(&sab(21_500), true, &[]),
    ] {
        assert_eq!(binary(v, 38, &payload, &[8]), Decoded::Skipped(38));
    }
    for links in [&[][..], &[0], &[42], &[8, 9]] {
        assert_eq!(binary(v, 38, &valid, links), Decoded::Skipped(38));
    }
    assert_eq!(binary(v, 37, &valid, &[8]), Decoded::Skipped(37));
    assert_eq!(binary(Version::R2013, 38, &valid, &[8]), Decoded::Skipped(38));
}

fn linked_solid(handle: u8, target: u8, node: &Stream) -> forja_dwg::Drawing {
    use forja_dwg::file::Contents;

    let version = Version::R2010;
    let solid = binary_payload(&sab(21_500), true, &[0.5]);
    let history = class(500, "ACSH_HISTORY_CLASS");
    let mut data = solid.versioned_frame(&class(38, "3DSOLID"), handle, &[], &[target], version);
    let offset = data.len();
    data.extend(node.versioned_frame(&history, 8, &[], &[10], version));
    forja_dwg::read_contents(&Contents {
        version,
        codepage: 0,
        maintenance: 0,
        classes: vec![history],
        variables: Default::default(),
        measurement: None,
        summary: Default::default(),
        objects: vec![ObjectRef { handle: handle.into(), offset: 0 }, ObjectRef { handle: 8, offset }],
        data: data.into(),
    })
}

#[test]
fn solid_history_requires_a_matching_owner_in_the_same_drawing() {
    let mut node = Stream::default();
    node.small(33);
    node.bits(0, 2);
    node.bytes(&329u32.to_le_bytes());
    node.small(1);
    node.bits(0, 2);
    // The fixture writes 7 as the owner of the history object.
    for handle in [7, 9] {
        let drawing = linked_solid(handle, 8, &node);
        assert!(drawing.skipped.is_empty());
        assert_eq!(drawing.binary_modelers.len(), 1);
        assert_eq!(drawing.damaged.is_empty(), handle == 7);
    }
}

fn history_2010(minor: u8, value: u8, flags: u32) -> Stream {
    let mut node = Stream::default();
    node.small(29);
    node.small(minor);
    node.small(value);
    node.bits(flags, 2);
    node
}

#[test]
fn r2010_solid_history_preserves_the_graph_link_value_and_flags() {
    for value in [1, 9, 85] {
        let node = history_2010(37, value, 1);
        let drawing = linked_solid(7, 8, &node);
        assert!(drawing.skipped.is_empty());
        assert!(drawing.damaged.is_empty());
        let object = drawing.objects.get(&8).unwrap();
        assert_eq!(object.owner, Some(7));
        let ObjectData::Record(record) = &object.data else { panic!("missing history") };
        assert_eq!(record.kind, "ACSH_HISTORY_CLASS");
        assert_eq!(
            record.groups,
            [
                (100, XValue::Text("AcDbShHistory".into())),
                (90, XValue::Int(29)),
                (91, XValue::Int(37)),
                (360, XValue::Handle(10)),
                (92, XValue::Int(i64::from(value))),
                (280, XValue::Int(0)),
                (281, XValue::Int(1)),
            ]
        );
        assert!(!linked_solid(9, 8, &node).damaged.is_empty());
        assert!(!linked_solid(7, 11, &node).damaged.is_empty());
        // The layout is verified only in R2010, not this R2018 frame.
        assert_eq!(node.decode("ACSH_HISTORY_CLASS", &[], &[10]), Decoded::Skipped(500));
    }
}

#[test]
fn deferred_history_is_distinct_from_a_missing_history_link() {
    for node in [history_2010(38, 1, 1), history_2010(37, 0, 1), history_2010(37, 1, 0), history_2010(37, 1, 3)] {
        let drawing = linked_solid(7, 8, &node);
        assert_eq!(drawing.skipped.get(&500), Some(&1));
        assert!(drawing.damaged.is_empty());
        assert!(!linked_solid(9, 8, &node).damaged.is_empty());
        assert!(!linked_solid(7, 11, &node).damaged.is_empty());
    }
}
