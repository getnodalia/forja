// SPDX-License-Identifier: MIT OR Apache-2.0
//! Embedded table with a merged title, a formatted numeric cell and an
//! optional block. All three streams and the outer object frame are real.

use super::{Decoded, Entity, Format, ObjectData, ObjectRef, Stream, Version, XValue, class, decode};

const TEXTS: &[&str] = &["", "", "A", "B", "", "", "ÁREA", "", "", "", "%pr2", "35.00%", ""];
const LINKS: &[u8] = &[17, 0, 18, 0, 19];

fn numbers(s: &mut Stream, values: &[u8]) {
    for &n in values {
        s.small(n);
    }
}

fn table(version: Version, block: bool, width: f64, title_bytes: u8, merges: &[[u8; 4]]) -> Stream {
    let mut s = Stream::default();
    s.real(2.5);
    s.real(8.0);
    s.bits(2, 2);
    s.bits(0b11101010010, 11);
    s.bytes(&[0]);
    s.small(0);
    if version == Version::R2010 {
        s.0.push(true);
    } else {
        s.small(0);
    }
    s.small(2);
    for v in [width, 5.0] {
        numbers(&mut s, &[0, 0, 3, 0, 0]);
        s.real(v);
    }
    numbers(&mut s, &[2, 2]);
    // Text is inline as UTF-16 bytes. Its display string is in the text stream.
    numbers(&mut s, &[0, 0, 0, 0, 1, 1, 4, 4, title_bytes]);
    for unit in "Área".encode_utf16() {
        s.bytes(&unit.to_le_bytes());
    }
    numbers(&mut s, &[0, 0, 1, 128, 0, 4, 0]);
    s.real(0.0);
    s.real(1.0);
    s.small(5);
    s.small(0);
    s.bits(0, 2);
    s.bytes(&0xC100_0000u32.to_le_bytes());
    s.bytes(&[0]);
    s.real(0.75);
    numbers(&mut s, &[1, 0, 0, 1, 3]);
    s.real(4.0);
    s.real(1.0);
    s.small(1);
    for _ in 0..11 {
        s.real(0.0);
    }
    numbers(&mut s, &[0, 0, 0, 0, 0, 1, 0, 0, 0]);
    numbers(&mut s, &[0, 0, 2, 0, 1]);
    s.real(2.0);
    // Second row. Keep the double as well as its displayed percentage.
    numbers(&mut s, &[2, 0, 0, 0, 0, 1, 1, 4, 2]);
    s.real(35.0);
    numbers(&mut s, &[32, 0, 0, 1, 0, 0, 0]);
    numbers(&mut s, &[0, 0, 0, 0]);
    if block {
        numbers(&mut s, &[1, 4, 0, 0]);
    } else {
        s.small(0);
    }
    numbers(&mut s, &[1, 0, 0, 0, 0, 0, 2, 0, 3]);
    s.real(1.0);
    numbers(&mut s, &[0, 4, 0, merges.len() as u8]);
    for merge in merges {
        numbers(&mut s, merge);
    }
    s.small(22);
    s.bits(0b011010, 6);
    numbers(&mut s, &[0, 1]);
    s.bits(0b101010, 6);
    numbers(&mut s, &[0, 1]);
    s
}

fn read(s: &Stream, version: Version, texts: &[&str], links: &[u8]) -> Decoded {
    let class = class(500, "ACAD_TABLE");
    let frame = s.versioned_frame(&class, 42, texts, links, version);
    decode(&frame, ObjectRef { handle: 42, offset: 0 }, &[class], Format { version, codepage: 0 }).unwrap()
}

#[test]
fn modern_table_has_editable_cells_and_retains_the_original_values() {
    for version in [Version::R2010, Version::R2013, Version::R2018] {
        let s = table(version, false, 3.0, 8, &[[0, 0, 0, 1]]);
        let decoded = read(&s, version, TEXTS, LINKS);
        let Decoded::Entity(Entity::Table { block, groups, content: Some(record), .. }) = decoded else { panic!("missing table") };
        assert_eq!(block, 17);
        assert!(groups.contains(&(342, XValue::Handle(19))));
        assert!(groups.contains(&(175, XValue::Int(2))));
        assert!(groups.contains(&(173, XValue::Int(1))));
        assert!(groups.contains(&(140, XValue::Real(0.75))));
        assert!(groups.contains(&(142, XValue::Real(3.0))));
        assert!(groups.contains(&(1, XValue::Text("Área".into()))));
        assert!(groups.contains(&(302, XValue::Text("35.00%".into()))));
        assert_eq!(groups.iter().filter(|(c, _)| *c == 171).count(), 4);
        assert_eq!(record.kind, "TABLECONTENT");
        assert!(record.groups.contains(&(302, XValue::Text("ÁREA".into()))));
        assert!(record.groups.contains(&(140, XValue::Real(35.0))));
        assert!(record.groups.contains(&(340, XValue::Handle(18))));
    }
}

#[test]
fn embedded_block_cells_have_their_own_link() {
    let v = Version::R2018;
    let s = table(v, true, 3.0, 8, &[]);
    let decoded = read(&s, v, TEXTS, &[17, 0, 18, 0, 21, 19]);
    let Decoded::Entity(Entity::Table { groups, .. }) = decoded else { panic!("missing table") };
    assert!(groups.contains(&(340, XValue::Handle(21))));
    assert!(groups.contains(&(171, XValue::Int(2))));
    assert_eq!(read(&s, v, TEXTS, &[17, 0, 18, 0, 0, 19]), Decoded::Skipped(500));
    assert_eq!(read(&s, v, TEXTS, LINKS), Decoded::Skipped(500));
}

#[test]
fn modern_tables_reject_bad_merges_sizes_values_and_streams() {
    let v = Version::R2018;
    let good = table(v, false, 3.0, 8, &[]);
    let mut short = good.clone();
    short.0.pop();
    for bad in [
        short,
        table(v, false, 0.0, 8, &[]),
        table(v, false, f64::NAN, 8, &[]),
        table(v, false, 3.0, 7, &[]),
        table(v, false, 3.0, 8, &[[0, 0, 0, 2]]),
        table(v, false, 3.0, 8, &[[0, 0, 0, 1], [0, 1, 1, 1]]),
    ] {
        assert_eq!(read(&bad, v, TEXTS, LINKS), Decoded::Skipped(500));
    }
    let mut extra = TEXTS.to_vec();
    extra.push("trailing");
    assert_eq!(read(&good, v, &extra, LINKS), Decoded::Skipped(500));
    assert_eq!(read(&good, v, &TEXTS[..12], LINKS), Decoded::Skipped(500));
    assert_eq!(read(&good, v, TEXTS, &[17, 0, 18, 0, 19, 20]), Decoded::Skipped(500));
    assert_eq!(read(&good, v, TEXTS, &[17, 0, 18, 0, 0]), Decoded::Skipped(500));
}

fn inline_2007(text_bytes: u8, fields: u8) -> Stream {
    let mut s = Stream::default();
    s.bits(0b101010, 6);
    s.bits(0b11101010010, 11);
    s.small(22);
    s.bits(0b011010, 6);
    numbers(&mut s, &[2, 1]);
    for v in [2.0, 3.0, 1.0] {
        s.real(v);
    }
    for text in [true, false] {
        s.small(1);
        s.bytes(&[0]);
        s.bits(0, 2);
        numbers(&mut s, &[1, 1]);
        s.bits(2, 2);
        s.0.push(text);
        if text {
            s.bits(0, 2);
            s.bytes(&0x0004_0020u32.to_le_bytes());
            s.bytes(&[0]);
            s.real(0.75);
            numbers(&mut s, &[fields, 6, 4, text_bytes]);
            for unit in "Área".encode_utf16() {
                s.bytes(&unit.to_le_bytes());
            }
            s.small(0);
        } else {
            numbers(&mut s, &[0, 4, 2]);
            s.real(35.0);
            s.small(32);
        }
    }
    s.bits(0, 4);
    s
}

#[test]
fn r2007_cells_keep_the_full_mask_typed_value_and_display_text() {
    let texts = &["", "ÁREA", "%pr2", "35.00%"];
    let links = &[17, 18, 0, 0];
    let v = Version::R2007;
    let s = inline_2007(8, 0);
    let decoded = read(&s, v, texts, links);
    let Decoded::Entity(Entity::Table { groups, content: None, .. }) = decoded else { panic!("missing R2007 table") };
    assert!(groups.contains(&(91, XValue::Int(0x0004_0020))));
    assert!(groups.contains(&(140, XValue::Real(0.75))));
    assert!(groups.contains(&(1, XValue::Text("Área".into()))));
    assert!(groups.contains(&(302, XValue::Text("ÁREA".into()))));
    assert!(groups.contains(&(140, XValue::Real(35.0))));
    assert!(groups.contains(&(302, XValue::Text("35.00%".into()))));
    assert_eq!(groups.iter().filter(|(c, _)| *c == 301).count(), 2);
    assert_eq!(read(&inline_2007(7, 0), v, texts, links), Decoded::Skipped(500));
    assert_eq!(read(&inline_2007(8, 1), v, texts, links), Decoded::Skipped(500));
    assert_eq!(read(&s, v, &texts[..3], links), Decoded::Skipped(500));
    assert_eq!(read(&s, v, texts, &[17, 18, 0, 9]), Decoded::Skipped(500));
}

#[test]
fn standalone_unicode_table_preserves_two_items_in_one_cell() {
    let mut s = Stream::default();
    numbers(&mut s, &[1, 0, 0, 3, 0, 0]);
    s.real(3.0);
    numbers(&mut s, &[1, 1, 0, 0, 0, 0, 2]);
    numbers(&mut s, &[1, 6, 1, 5, 0, 0, 0, 4, 0, 0]);
    numbers(&mut s, &[1, 0, 0, 0, 0, 0, 2, 0, 3]);
    s.real(1.0);
    numbers(&mut s, &[0, 4, 0, 0]);
    let texts = &["Medición", "", "A", "Tooltip", "", "5"];
    for version in [Version::R2007, Version::R2010, Version::R2013, Version::R2018] {
        let class = class(500, "TABLECONTENT");
        let parse = |links: &[u8]| {
            let frame = s.versioned_frame(&class, 42, texts, links, version);
            decode(&frame, ObjectRef { handle: 42, offset: 0 }, std::slice::from_ref(&class), Format { version, codepage: 0 }).unwrap()
        };
        let Decoded::Object(o) = parse(&[23, 24]) else { panic!("missing table content") };
        let ObjectData::Record(record) = o.data else { panic!("missing record") };
        let g = record.groups;
        assert!(g.contains(&(1, XValue::Text("Medición".into()))));
        assert!(g.contains(&(91, XValue::Int(5))));
        assert!(g.contains(&(302, XValue::Text("5".into()))));
        assert!(g.contains(&(340, XValue::Handle(23))));
        assert_eq!(g.last(), Some(&(340, XValue::Handle(24))));
        assert_eq!(parse(&[0, 24]), Decoded::Skipped(500));
        assert_eq!(parse(&[23, 24, 25]), Decoded::Skipped(500));
    }
}
