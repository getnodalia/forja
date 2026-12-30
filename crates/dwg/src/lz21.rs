// SPDX-License-Identifier: MIT OR Apache-2.0
//! The compression of the 2007 format, a variant of LZ77 (specification, 5.10).

use crate::error::{Error, Result};

const WHAT: Error = Error::Invalid("compressed data");

/// Literals are not in order: how a run of 1 to 31 is put together, as `(start, length)` of its
/// pieces. The specification's table says which pieces but not that those of 2, 3 and 16 bytes are
/// out of order themselves; the page checksums of real files do.
#[rustfmt::skip]
const PIECES: [&[(u8, u8)]; 31] = [
    &[(0, 1)],
    &[(1, 1), (0, 1)],
    &[(2, 1), (1, 1), (0, 1)],
    &[(0, 4)],
    &[(4, 1), (0, 4)],
    &[(5, 1), (1, 4), (0, 1)],
    &[(6, 1), (5, 1), (1, 4), (0, 1)],
    &[(0, 8)],
    &[(8, 1), (0, 8)],
    &[(9, 1), (1, 8), (0, 1)],
    &[(10, 1), (9, 1), (1, 8), (0, 1)],
    &[(8, 4), (0, 8)],
    &[(12, 1), (8, 4), (0, 8)],
    &[(13, 1), (9, 4), (1, 8), (0, 1)],
    &[(14, 1), (13, 1), (9, 4), (1, 8), (0, 1)],
    &[(8, 8), (0, 8)],
    &[(9, 8), (8, 1), (0, 8)],
    &[(17, 1), (9, 8), (1, 8), (0, 1)],
    &[(18, 1), (17, 1), (16, 1), (8, 8), (0, 8)],
    &[(16, 4), (8, 8), (0, 8)],
    &[(20, 1), (16, 4), (8, 8), (0, 8)],
    &[(21, 1), (20, 1), (16, 4), (8, 8), (0, 8)],
    &[(22, 1), (21, 1), (20, 1), (16, 4), (8, 8), (0, 8)],
    &[(16, 8), (8, 8), (0, 8)],
    &[(17, 8), (16, 1), (8, 8), (0, 8)],
    &[(25, 1), (17, 8), (16, 1), (8, 8), (0, 8)],
    &[(26, 1), (25, 1), (17, 8), (16, 1), (8, 8), (0, 8)],
    &[(24, 4), (16, 8), (8, 8), (0, 8)],
    &[(28, 1), (24, 4), (16, 8), (8, 8), (0, 8)],
    &[(29, 1), (28, 1), (24, 4), (16, 8), (8, 8), (0, 8)],
    &[(30, 1), (26, 4), (18, 8), (10, 8), (2, 8), (1, 1), (0, 1)],
];
/// The same for each whole 32 bytes of a longer run.
const WHOLE: &[(u8, u8)] = &[(24, 8), (16, 8), (8, 8), (0, 8)];

struct Input<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Input<'a> {
    fn byte(&mut self) -> Result<usize> {
        let b = *self.data.get(self.at).ok_or(Error::Truncated("compressed data"))?;
        self.at += 1;
        Ok(usize::from(b))
    }

    fn done(&self) -> bool {
        self.at >= self.data.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).ok_or(WHAT)?;
        let run = self.data.get(self.at..end).ok_or(Error::Truncated("compressed data"))?;
        self.at = end;
        Ok(run)
    }

    /// The length of a run of literals, from the instruction before it.
    fn literals(&mut self, op: usize) -> Result<usize> {
        let mut length = op + 8;
        if length == 0x17 {
            let n = self.byte()?;
            length += n;
            if n == 0xFF {
                loop {
                    let n = self.byte()? | self.byte()? << 8;
                    length = length.saturating_add(n);
                    if n != 0xFFFF {
                        break;
                    }
                }
            }
        }
        Ok(length)
    }

    /// A copy's distance and length. `op` becomes the byte that also says what is next.
    fn copy(&mut self, op: &mut usize) -> Result<(usize, usize)> {
        let first = *op;
        Ok(match first >> 4 {
            0 => {
                let low = self.byte()?;
                *op = self.byte()?;
                (((*op & 0x78) << 5) + 1 + low, (first & 0xF) + 0x13 + ((*op >> 3) & 0x10))
            }
            1 => {
                let low = self.byte()?;
                *op = self.byte()?;
                (((*op & 0xF8) << 5) + 1 + low, (first & 0xF) + 3)
            }
            2 => {
                let distance = self.byte()? | self.byte()? << 8;
                if first & 8 == 0 {
                    *op = self.byte()?;
                    (distance, (first & 7) + (*op & 0xF8))
                } else {
                    let middle = self.byte()? << 3;
                    *op = self.byte()?;
                    (distance + 1, (first & 7) + middle + ((*op & 0xF8) << 8) + 0x100)
                }
            }
            n => {
                *op = self.byte()?;
                (((*op & 0xF8) << 1) + (first & 0xF) + 1, n)
            }
        })
    }
}

fn push_literals(out: &mut Vec<u8>, run: &[u8]) -> Result<()> {
    for part in run.chunks(32) {
        let pieces = if part.len() == 32 { WHOLE } else { PIECES.get(part.len() - 1).ok_or(WHAT)? };
        for (start, length) in pieces.iter() {
            let start = usize::from(*start);
            out.extend_from_slice(part.get(start..start + usize::from(*length)).ok_or(WHAT)?);
        }
    }
    Ok(())
}

/// Decompress `data`, which stands for exactly `size` bytes.
pub fn decompress(data: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut input = Input { data, at: 0 };
    let mut op = input.byte()?;
    let mut length = 0;
    if op >> 4 == 2 {
        input.take(2)?;
        length = input.byte()? & 7;
    }
    let too_large = Error::TooLarge("decompressed data");
    while !input.done() {
        if length == 0 {
            length = input.literals(op)?;
        }
        if length > size - out.len() {
            return Err(too_large);
        }
        push_literals(&mut out, input.take(length)?)?;
        if input.done() {
            break;
        }
        op = input.byte()?;
        loop {
            let (distance, count) = input.copy(&mut op)?;
            if count > size - out.len() {
                return Err(too_large);
            }
            // The copy may overlap what it writes.
            let from = out.len().checked_sub(distance).ok_or(WHAT)?;
            for i in from..from + count {
                let b = *out.get(i).ok_or(WHAT)?;
                out.push(b);
            }
            length = op & 7;
            if length != 0 || input.done() {
                break;
            }
            op = input.byte()?;
            match op >> 4 {
                0 => break,
                15 => op &= 15,
                _ => {}
            }
        }
    }
    if out.len() == size { Ok(out) } else { Err(WHAT) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_copies() {
        // A run of eight, in order; of ten, not.
        assert_eq!(decompress(b"\0abcdefgh", 8).unwrap(), b"abcdefgh");
        assert_eq!(decompress(b"\x02abcdefghij", 10).unwrap(), b"jbcdefghia");
        // Then a copy of three from two back (0x31, 0x00).
        assert_eq!(decompress(b"\0abcdefgh\x31\0", 11).unwrap(), b"abcdefghghg");
        // The same with two literals after it, which come swapped.
        assert_eq!(decompress(b"\0abcdefgh\x31\x02xy", 13).unwrap(), b"abcdefghghgyx");
    }

    #[test]
    fn every_length_keeps_every_byte() {
        for n in 1..200usize {
            let run: Vec<u8> = (0..n as u8).collect();
            let mut out = Vec::new();
            push_literals(&mut out, &run).unwrap();
            out.sort_unstable();
            assert_eq!(out, run);
        }
    }

    #[test]
    fn hostile_input_is_bounded() {
        // From before the start, a long copy past the size, less than the size and nothing at all.
        assert_eq!(decompress(b"\0abcdefgh\x3F\xF8", 11), Err(WHAT));
        assert_eq!(decompress(b"\0abcdefgh\x2F\0\0\xFF\xFF", 1000), Err(Error::TooLarge("decompressed data")));
        assert_eq!(decompress(b"\0abcdefgh", 9), Err(WHAT));
        assert_eq!(decompress(b"", 9), Err(Error::Truncated("compressed data")));
        let mut long = vec![0x0F, 0xFF];
        long.extend([0xFF; 100_000]);
        assert!(decompress(&long, 1000).is_err());
        let mut seed = 0x1234_5678_9ABC_DEFFu64;
        for _ in 0..20_000 {
            let data: Vec<u8> = (0..64)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    if seed & 0x300 == 0 { 0 } else { seed as u8 }
                })
                .collect();
            for size in [100, 500, 5000] {
                if let Ok(out) = decompress(&data, size) {
                    assert_eq!(out.len(), size);
                }
            }
        }
    }
}
