// SPDX-License-Identifier: MIT OR Apache-2.0
//! R2000 has inline TV strings, a data size in the header and a mandatory
//! dictionary handle. The outer frame does not contain a handle stream size.

use super::{Decoded, Format, ObjectData, ObjectRef, Stream, Version, XValue, class, decode};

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

fn modeler(code: u8, payload: &Stream, extra_handle: bool) -> Decoded {
    let mut fields = Stream::default();
    fields.bytes(&[1, 42]);
    fields.bits(0b10010, 5); // no XDATA or preview, model space
    fields.bits(0b101, 3); // no reactors, implicit previous and next
    fields.bits(0b1101, 4); // by layer, line type scale 1
    fields.bits(0b000010, 6); // line type, plot style, visible
    fields.bytes(&[29]);
    fields.0.extend(&payload.0);
    let mut body = Stream::default();
    body.small(code);
    let data_bits = 10 + 32 + fields.0.len();
    body.bytes(&(data_bits as u32).to_le_bytes());
    body.0.extend(fields.0);
    body.bytes(&[0, 0x51, 7]); // null dictionary and layer
    if extra_handle {
        body.bytes(&[0x51, 8]);
    }
    let frame = body.finish(None);
    decode(&frame, ObjectRef { handle: 42, offset: 0 }, &[], Format { version: Version::R2000, codepage: 0 }).unwrap()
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
        let Decoded::Entity(super::Entity::Modeler { common, kind, text }) = decoded else { panic!("missing {name}") };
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
