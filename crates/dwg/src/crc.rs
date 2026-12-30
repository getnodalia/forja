// SPDX-License-Identifier: MIT OR Apache-2.0
//! The 16-bit checksum DWG uses for its file header and sections: the reflected polynomial
//! `0xA001` (CRC-16/ARC family) with a seed that depends on what is being summed; and the 32-bit
//! one of the 2004 format's header, and the two 64-bit ones of the 2007 format's.

/// Seed for section, class and object checksums.
pub const SECTION_SEED: u16 = 0xC0C1;

/// Checksum of `data`, starting from `seed`.
pub fn crc16(data: &[u8], seed: u16) -> u16 {
    let mut crc = seed;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc
}

/// The usual 32-bit checksum (CRC-32 of zlib and PNG) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// The two 64-bit checksums of the 2007 format, which differ in polynomial, bit order and seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crc64 {
    /// ECMA-182, inverted: the file header.
    Normal,
    /// The page and section maps.
    Mirrored,
}

/// The 64-bit checksum of `data` with a file seed of zero (specification, 5.12).
pub fn crc64(data: &[u8], kind: Crc64) -> u64 {
    let len = data.len() as u64;
    let seed = len.wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
    let mut crc = match kind {
        Crc64::Normal => !seed.wrapping_mul((1 << 32) + 0x0003_43FD).wrapping_add(len.wrapping_add(0x0026_9EC3)),
        Crc64::Mirrored => !(seed | seed.wrapping_mul(0x0003_43FD << 32).wrapping_add(0x0026_9EC3 << 32)),
    };
    for part in data.chunks(8) {
        // Eight bytes go in pairs from the last; what is left over in an order of its own.
        let order: &[usize] = match part.len() {
            8 => &[6, 7, 4, 5, 2, 3, 0, 1],
            4..=7 => &[2, 3, 0, 1, 4, 5, 6],
            _ => &[0, 1, 2],
        };
        for b in order.iter().filter_map(|i| part.get(*i)) {
            match kind {
                Crc64::Normal => {
                    crc ^= u64::from(*b) << 56;
                    for _ in 0..8 {
                        crc = if crc >> 63 == 1 { (crc << 1) ^ 0x42F0_E1EB_A9EA_3693 } else { crc << 1 };
                    }
                }
                Crc64::Mirrored => {
                    crc ^= u64::from(*b);
                    for _ in 0..8 {
                        crc = if crc & 1 == 1 { (crc >> 1) ^ 0x95AC_9329_AC4B_C9B5 } else { crc >> 1 };
                    }
                }
            }
        }
    }
    if kind == Crc64::Normal { !crc } else { crc }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_check_value() {
        // CRC-16/ARC of "123456789" is 0xBB3D (seed 0): a published reference value.
        assert_eq!(crc16(b"123456789", 0), 0xBB3D);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn seed_changes_the_sum() {
        assert_ne!(crc16(b"abc", 0), crc16(b"abc", SECTION_SEED));
        assert_eq!(crc16(b"", SECTION_SEED), SECTION_SEED);
    }
}
