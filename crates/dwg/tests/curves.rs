// SPDX-License-Identifier: MIT OR Apache-2.0
//! Independent, unaligned R2000 object fixtures. No CAD bridge is required.
use forja_dwg::crc::{SECTION_SEED, crc16};
use forja_dwg::file::ObjectRef;
use forja_dwg::object::{Decoded, Entity, decode};

const RECORD: ObjectRef = ObjectRef { handle: 17, offset: 0 };
const ARC: [f64; 12] = [3.25, -2.0, 4.0, 0.0, 3.5, 0.0, 1.0, 0.0, 0.0, 0.375, 5.2, 0.5];

fn fixture(code: u8, values: &[f64]) -> Vec<u8> {
    let mut bits = format!("01{code:08b}{:032b}0000000100010001", 0);
    // No extended data or preview, model space, no reactors or links,
    // ByLayer colour, unit scale, implicit line/plot style, visible.
    bits.push_str("10010101110100001000011001");
    for &value in values {
        match value {
            0.0 => bits.push_str("10"),
            1.0 => bits.push_str("01"),
            _ => {
                bits.push_str("00");
                for b in value.to_le_bytes() {
                    bits.push_str(&format!("{b:08b}"));
                }
            }
        }
    }
    let count = bits.len() as u32;
    for (i, b) in count.to_le_bytes().iter().enumerate() {
        bits.replace_range(10 + 8 * i..18 + 8 * i, &format!("{b:08b}"));
    }
    // Empty dictionary handle and explicit layer 7.
    bits.push_str("000000000101000100000111");
    let mut bytes = (bits.len().div_ceil(8) as u16).to_le_bytes().to_vec();
    for chunk in bits.as_bytes().chunks(8) {
        bytes.push(chunk.iter().fold(0u8, |v, b| (v << 1) | (b - b'0')) << (8 - chunk.len()));
    }
    bytes.extend(crc16(&bytes, SECTION_SEED).to_le_bytes());
    bytes
}

#[test]
fn tilted_ellipse_keeps_world_coordinates_and_wrapped_interval() {
    let result = decode(&fixture(35, &ARC), RECORD, &[]);
    let Ok(Decoded::Entity(Entity::Ellipse { common, center, major_axis, extrusion, ratio, start, end })) = result else {
        panic!("expected ellipse, got {result:?}");
    };
    assert_eq!((common.handle, common.layer), (17, Some(7)));
    assert_eq!(center, [3.25, -2.0, 4.0]);
    assert_eq!(major_axis, [0.0, 3.5, 0.0]);
    assert_eq!(extrusion, [1.0, 0.0, 0.0]);
    assert_eq!((ratio, start, end), (0.375, 5.2, 0.5));
}

#[test]
fn construction_entities_preserve_kind_and_vector_magnitude() {
    for code in [40, 41] {
        let v = decode(&fixture(code, &ARC[..6]), RECORD, &[]);
        let Ok(Decoded::Entity(entity)) = v else { panic!("expected construction entity, got {v:?}") };
        assert_eq!(entity.common().layer, Some(7));
        match (code, entity) {
            (40, Entity::Ray { origin, direction, .. }) | (41, Entity::XLine { origin, direction, .. }) => {
                assert_eq!(origin, [3.25, -2.0, 4.0]);
                assert_eq!(direction, [0.0, 3.5, 0.0]);
            }
            other => panic!("wrong kind: {other:?}"),
        }
    }
}

#[test]
fn short_geometry_never_borrows_bits_from_handles() {
    for (code, n) in [(35, 12), (40, 6), (41, 6)] {
        for cut in 0..n {
            assert!(decode(&fixture(code, &ARC[..cut]), RECORD, &[]).is_err());
        }
        let bytes = fixture(code, &ARC[..n]);
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut], RECORD, &[]).is_err());
        }
    }
}

#[test]
fn degenerate_or_non_finite_data_is_reported() {
    for (field, bad) in [(0, f64::NAN), (4, 0.0), (6, 0.0), (9, -0.5), (9, 1.01), (9, 0.0), (11, f64::INFINITY)] {
        let mut v = ARC;
        v[field] = bad;
        assert!(decode(&fixture(35, &v), RECORD, &[]).is_err());
    }
    for code in [40, 41] {
        assert!(decode(&fixture(code, &[0.0; 6]), RECORD, &[]).is_err());
    }
}

#[test]
fn full_turn_and_equal_axes_survive_decoding() {
    let mut fields = ARC;
    fields[9..].copy_from_slice(&[1.0, 0.0, std::f64::consts::TAU]);
    let Ok(Decoded::Entity(Entity::Ellipse { ratio, start, end, .. })) = decode(&fixture(35, &fields), RECORD, &[]) else {
        panic!("expected full ellipse");
    };
    assert_eq!((ratio, start, end), (1.0, 0.0, std::f64::consts::TAU));
}
