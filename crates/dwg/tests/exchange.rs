// SPDX-License-Identifier: MIT OR Apache-2.0
//! Synthetic DWG objects. Include the frame, split text stream, handles and CRC so
//! a truncated payload exercises dispatch and the decision to defer to the bridge.

use forja_dwg::crc::{SECTION_SEED, crc16};
use forja_dwg::entity::Entity;
use forja_dwg::file::{Class, ObjectRef};
use forja_dwg::object::{Decoded, Format, decode};
use forja_dwg::objects::{ObjectData, XValue};
use forja_dwg::version::Version;

#[derive(Default, Clone)]
struct Stream(Vec<bool>);

impl Stream {
    fn bits(&mut self, value: u32, n: u32) {
        self.0.extend((0..n).rev().map(|i| (value >> i) & 1 != 0));
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.bits(byte.into(), 8);
        }
    }

    fn small(&mut self, value: u8) {
        self.bits(1, 2);
        self.bits(value.into(), 8);
    }

    fn real(&mut self, value: f64) {
        self.bits(0, 2);
        self.bytes(&value.to_le_bytes());
    }

    fn text(&mut self, value: &str) {
        self.bits(0, 2);
        self.bytes(&(value.encode_utf16().count() as u16).to_le_bytes());
        for unit in value.encode_utf16() {
            self.bytes(&unit.to_le_bytes());
        }
    }

    fn decode(&self, name: &str, texts: &[&str], handles: &[u8]) -> Decoded {
        let class = class(500, name);
        let frame = self.frame(&class, 42, texts, handles);
        decode(&frame, ObjectRef { handle: 42, offset: 0 }, &[class], Format { version: Version::R2018, codepage: 0 }).unwrap()
    }

    fn frame(&self, class: &Class, handle: u8, texts: &[&str], handles: &[u8]) -> Vec<u8> {
        self.versioned_frame(class, handle, texts, handles, Version::R2018)
    }

    fn versioned_frame(&self, class: &Class, handle: u8, texts: &[&str], handles: &[u8], version: Version) -> Vec<u8> {
        let entity = class.is_entity;
        let mut body = Stream::default();
        if version >= Version::R2010 {
            if class.number < 256 {
                body.bits(0, 2);
                body.bytes(&[class.number as u8]);
            } else {
                body.small((class.number - 0x1f0) as u8);
            }
        }
        body.bytes(&[1, handle]);
        body.bits(2, 2); // no extended data
        if entity {
            body.bits(0b010, 3); // no picture, model space
        }
        body.bits(0b101, 3); // no reactors or extension dictionary
        if version >= Version::R2013 {
            body.0.push(matches!(class.number, 37 | 38)); // external modeler data
        }
        if entity {
            body.bits(0b1101, 4); // by layer, line type scale 1
            body.bits(0, 14); // line type, plot style, material and shadows
            if version >= Version::R2010 {
                body.bits(0, 3); // visual styles
            }
            body.bits(2, 2);
            body.bytes(&[29]);
        }
        body.0.extend(&self.0);
        let start = body.0.len();
        for t in texts {
            body.text(t);
        }
        if !texts.is_empty() {
            body.bytes(&((body.0.len() - start) as u16).to_le_bytes());
        }
        body.0.push(!texts.is_empty());
        let data_bits = if version == Version::R2007 {
            let fields = std::mem::take(&mut body.0);
            body.bits(0, 2);
            body.bytes(&class.number.to_le_bytes());
            body.bytes(&((50 + fields.len()) as u32).to_le_bytes());
            body.0.extend(fields);
            None
        } else {
            Some(body.0.len())
        };
        body.bytes(&[0x51, 7]); // layer or owner
        for &h in handles {
            body.bytes(&[0x51, h]);
        }
        body.finish(data_bits)
    }

    fn finish(mut self, data_bits: Option<usize>) -> Vec<u8> {
        let bytes = self.0.len().div_ceil(8);
        let mut frame = (bytes as u16).to_le_bytes().to_vec();
        if let Some(bits) = data_bits {
            frame.push((8 * bytes - bits) as u8);
        }
        self.0.resize(8 * bytes, false);
        frame.extend(self.0.as_chunks::<8>().0.iter().map(|c| c.iter().fold(0u8, |n, &bit| (n << 1) | u8::from(bit))));
        frame.extend(crc16(&frame, SECTION_SEED).to_le_bytes());
        frame
    }

    fn groups(&self, name: &str, texts: &[&str], handles: &[u8]) -> Vec<(u16, XValue)> {
        let Decoded::Object(o) = self.decode(name, texts, handles) else { panic!("missing {name}") };
        let ObjectData::Record(record) = o.data else { panic!("wrong record") };
        assert_eq!(record.kind, name);
        record.groups
    }
}

fn class(number: u16, name: &str) -> Class {
    let entity = matches!(name, "MESH" | "PDFUNDERLAY" | "DGNUNDERLAY" | "ACAD_TABLE" | "REGION" | "3DSOLID");
    Class {
        number,
        proxy_flags: 0,
        application: String::new(),
        cpp_name: String::new(),
        dxf_name: name.into(),
        instances: 1,
        missing: false,
        is_entity: entity,
    }
}

fn triangle(last: u8, size: u8, overrides: u8) -> Stream {
    let mut s = Stream::default();
    s.small(2);
    s.0.push(true);
    s.small(1);
    s.small(3);
    s.bits(0b101010_011010_100110, 18); // (0,0,0), (1,0,0), (0,1,0)
    for v in [4, size, 0, 1, last, 1, 0, 1, 1] {
        s.small(v);
    }
    s.real(-1.);
    s.small(overrides);
    s
}

#[test]
fn subdivision_mesh_retains_topology_and_creases() {
    let s = triangle(2, 3, 0);
    let Decoded::Entity(Entity::Mesh { common, mesh }) = s.decode("MESH", &[], &[]) else { panic!("missing mesh") };
    assert_eq!(common.layer, Some(7));
    assert!(mesh.blend);
    assert_eq!(mesh.level, 1);
    assert_eq!(mesh.vertices, [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    assert_eq!(mesh.faces, [3, 0, 1, 2]);
    assert_eq!(mesh.edges, [[0, 1]]);
    assert_eq!(mesh.creases, [-1.]);
}

#[test]
fn incomplete_or_unknown_meshes_still_require_the_bridge() {
    let mut s = triangle(2, 3, 0);
    assert_eq!(s.decode("MESH", &["extra"], &[]), Decoded::Skipped(500));
    assert_eq!(s.decode("MESH", &[], &[12]), Decoded::Skipped(500));
    while s.0.pop().is_some() {
        assert_eq!(s.decode("MESH", &[], &[]), Decoded::Skipped(500));
    }
    let mut huge = Stream::default();
    huge.small(2);
    huge.bits(0b01000, 5);
    huge.bytes(&u32::MAX.to_le_bytes());
    for bad in [huge, triangle(3, 3, 0), triangle(2, 4, 0), triangle(2, 2, 0), triangle(2, 3, 1)] {
        assert_eq!(bad.decode("MESH", &[], &[]), Decoded::Skipped(500));
    }
}

#[test]
fn pdf_link_keeps_its_page_and_placement() {
    let mut s = Stream::default();
    let groups = s.groups("PDFDEFINITION", &["plantas/plano.pdf", "2"], &[]);
    assert_eq!(groups[1..], [(1, XValue::Text("plantas/plano.pdf".into())), (2, XValue::Text("2".into()))]);
    assert_eq!(s.decode("PDFDEFINITION", &["a.pdf"], &[]), Decoded::Skipped(500));
    s.bits(0b101001, 6);
    s.real(3.5);
    s.bits(0b0110_1001_0101, 12);
    s.bytes(&[3, 100, 0]);
    s.bits(2, 2);
    let Decoded::Entity(Entity::Underlay(u)) = s.decode("PDFUNDERLAY", &[], &[13]) else { panic!("missing underlay") };
    assert_eq!((u.definition, u.insertion), (13, [3.5, 1., 0.]));
    assert_eq!(s.decode("PDFUNDERLAY", &[], &[]), Decoded::Skipped(500));
    s.0.push(false);
    assert_eq!(s.decode("PDFUNDERLAY", &[], &[13]), Decoded::Skipped(500));
}

#[test]
fn text_context_keeps_scale_and_both_points() {
    let mut s = Stream::default();
    let name = "ACDB_TEXTOBJECTCONTEXTDATA_CLASS";
    s.small(4);
    s.0.push(true);
    s.small(0);
    s.real(std::f64::consts::FRAC_PI_2);
    for v in [12.5f64, -7., 8., 4.] {
        s.bytes(&v.to_le_bytes())
    }
    let groups = s.groups(name, &[], &[18]);
    assert!(groups.contains(&(340, XValue::Handle(18))));
    assert!(groups.contains(&(50, XValue::Real(90.))));
    assert!(groups.contains(&(20, XValue::Real(-7.))));
    assert!(groups.contains(&(21, XValue::Real(4.))));
    assert_eq!(s.decode(name, &[], &[]), Decoded::Skipped(500));
}

fn geo(last: u8) -> Stream {
    let mut s = Stream::default();
    s.small(3);
    s.small(1);
    s.bits(0b101010_101010, 12);
    for _ in 0..2 {
        s.real(0.0254);
        s.small(1);
    }
    s.bits(0b101001, 6);
    s.bytes(&0f64.to_le_bytes());
    s.bytes(&1f64.to_le_bytes());
    s.small(1);
    s.bits(0b010_1010, 7);
    s.small(3);
    for v in [0f64, 0., 10., 20., 1., 0., 11., 20., 0., 1., 10., 21.] {
        s.bytes(&v.to_le_bytes())
    }
    for v in [1, 0, 1, last] {
        s.small(v);
    }
    s
}

#[test]
fn geodata_preserves_the_projection_and_checks_face_indices() {
    let prefix = "A".repeat(249);
    let definition = format!("{prefix}🌍\nX");
    let texts = [definition.as_str(), "GeoRSS", "", "", ""];
    let groups = geo(2).groups("GEODATA", &texts, &[31]);
    for g in [
        (330, XValue::Handle(31)),
        (303, XValue::Text(prefix)),
        (301, XValue::Text("🌍\nX".into())),
        (40, XValue::Real(0.0254)),
        (24, XValue::Real(21.)),
        (99, XValue::Int(2)),
    ] {
        assert!(groups.contains(&g), "{g:?}");
    }
    assert_eq!(geo(3).decode("GEODATA", &texts, &[31]), Decoded::Skipped(500));
    assert_eq!(geo(2).decode("GEODATA", &texts, &[31, 32]), Decoded::Skipped(500));
}

#[path = "exchange/dynamic.rs"]
mod dynamic;

#[path = "exchange/linked.rs"]
mod linked;

#[path = "exchange/legacy.rs"]
mod legacy;

#[path = "exchange/table_content.rs"]
mod table_content;
