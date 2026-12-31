// SPDX-License-Identifier: MIT OR Apache-2.0
//! The compression of the 2004 format's sections (specification, 4.7): runs of literal bytes and
//! copies of what was already written.

use crate::error::{Error, Result};

struct Input<'a> {
    data: &'a [u8],
    at: usize,
}

impl Input<'_> {
    fn byte(&mut self) -> Result<usize> {
        let b = self.data.get(self.at).ok_or(Error::Truncated("compressed data"))?;
        self.at += 1;
        Ok(usize::from(*b))
    }

    /// The rest of a length whose first byte was zero: each zero adds 255, the first other byte
    /// ends it. The input's own length bounds the sum.
    fn long(&mut self, start: usize) -> Result<usize> {
        let mut n = start;
        loop {
            match self.byte()? {
                0 => n = n.saturating_add(0xFF),
                b => return Ok(n.saturating_add(b)),
            }
        }
    }

    /// How many literal bytes follow; 0 when the next byte is an opcode.
    fn literals(&mut self) -> Result<usize> {
        match self.data.get(self.at).ok_or(Error::Truncated("compressed data"))? {
            0x10.. => Ok(0),
            0 => {
                self.at += 1;
                Ok(self.long(0x0F)?.saturating_add(3))
            }
            _ => Ok(self.byte()? + 3),
        }
    }

    fn copy_length(&mut self) -> Result<usize> {
        match self.byte()? {
            0 => self.long(0xFF),
            b => Ok(b),
        }
    }

    /// A distance and how many literals follow the copy.
    fn distance(&mut self) -> Result<(usize, usize)> {
        let (a, b) = (self.byte()?, self.byte()?);
        Ok(((a >> 2) | (b << 6), a & 3))
    }
}

/// Decompress `data` into at most `limit` bytes; more is an error, so a small input can't ask for
/// a large allocation.
pub fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    const WHAT: Error = Error::Invalid("compressed data");
    let mut input = Input { data, at: 0 };
    let mut out: Vec<u8> = Vec::with_capacity(limit.min(data.len().saturating_mul(4)));
    let mut literals = input.literals()?;
    loop {
        if literals > limit.saturating_sub(out.len()) {
            return Err(Error::TooLarge("decompressed data"));
        }
        let end = input.at.saturating_add(literals);
        out.extend_from_slice(input.data.get(input.at..end).ok_or(Error::Truncated("compressed data"))?);
        input.at = end;
        let op = input.byte()?;
        let (length, distance);
        (length, (distance, literals)) = match op {
            0x11 => return Ok(out),
            0x10 => {
                let n = input.copy_length()?.saturating_add(9);
                let (d, l) = input.distance()?;
                (n, (d + 0x3FFF, l))
            }
            0x12..=0x1F => {
                let (d, l) = input.distance()?;
                ((op & 0x0F) + 2, (d + 0x3FFF, l))
            }
            0x20 => (input.copy_length()?.saturating_add(0x21), input.distance()?),
            0x21..=0x3F => (op - 0x1E, input.distance()?),
            0x40.. => {
                let high = input.byte()?;
                ((op >> 4) - 1, ((high << 2) | ((op >> 2) & 3), op & 3))
            }
            _ => return Err(WHAT),
        };
        if length > limit.saturating_sub(out.len()) {
            return Err(Error::TooLarge("decompressed data"));
        }
        // Distances count from the byte before the last. The copy may overlap what it writes.
        let from = out.len().checked_sub(distance + 1).ok_or(WHAT)?;
        for i in from..from + length {
            let b = *out.get(i).ok_or(WHAT)?;
            out.push(b);
        }
        if literals == 0 {
            literals = input.literals()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_copies() {
        // Four literals, then the end.
        assert_eq!(decompress(&[0x01, b'a', b'b', b'c', b'd', 0x11, 0, 0], 100).unwrap(), b"abcd");
        // A copy of three bytes from the last one, with two literals after it.
        assert_eq!(decompress(&[0x01, b'a', b'b', b'c', b'd', 0x42, 0x00, b'x', b'y', 0x11], 100).unwrap(), b"abcddddxy");
        // Four literals, a long copy (0x21 + 0x10) of the last two bytes, no literals.
        let mut long = b"abcd".to_vec();
        long.extend(b"cd".iter().cycle().take(0x31));
        assert_eq!(decompress(&[0x01, b'a', b'b', b'c', b'd', 0x20, 0x10, 0x04, 0x00, 0x11], 100).unwrap(), long);
        // A literal run of 0x0F + 2 + 3 bytes, the specification's example.
        let mut run = vec![0x00, 0x02];
        run.extend(0..0x14);
        run.push(0x11);
        assert_eq!(decompress(&run, 100).unwrap(), (0..0x14).collect::<Vec<u8>>());
    }

    #[test]
    fn hostile_input_is_bounded() {
        // A copy from before the start.
        assert_eq!(decompress(&[0x01, 1, 2, 3, 4, 0x4C, 0xFF, 0x11], 100), Err(Error::Invalid("compressed data")));
        // A length of many megabytes from a few bytes stops at the limit.
        let mut bomb = vec![0x01, 1, 2, 3, 4, 0x20];
        bomb.extend([0u8; 100_000]);
        bomb.extend([1, 0, 0, 0x11]);
        assert_eq!(decompress(&bomb, 0x7400), Err(Error::TooLarge("decompressed data")));
        assert_eq!(decompress(&[], 100), Err(Error::Truncated("compressed data")));
        assert!(decompress(&[0x01, 1, 2, 3, 4, 0x0F, 0x11], 100).is_err());
        // Any bytes at all: an error or at most the limit.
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
            if let Ok(out) = decompress(&data, 500) {
                assert!(out.len() <= 500);
            }
        }
    }
}
