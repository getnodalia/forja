// SPDX-License-Identifier: MIT OR Apache-2.0
//! The bit-level reader DWG objects are written with: most-significant bit first, with the
//! variable-length codes the format builds on (BS, BL, BD, DD, handles, modular numbers).

use crate::error::{Error, Result};
use crate::proxy::Packed;
use crate::version::Version;

/// A cursor over a byte slice, counted in bits. Reads past the end fail with
/// [`Error::Truncated`]; a reader built with [`Bits::limited`] stops earlier.
#[derive(Clone)]
pub struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    end: usize,
    codepage: u16,
    version: Version,
    /// Where the texts are, in bits, when they are apart from the data (2007 and later).
    strings: Option<Span>,
    /// Where the handles are, when the header variables have them apart.
    handles: Option<Span>,
}

/// A run of bits being read apart from the data.
#[derive(Clone, Copy)]
struct Span {
    pos: usize,
    end: usize,
}

/// Longest text stream an object may declare, in bits.
const MAX_STRINGS: usize = 1 << 31;

/// A colour as the file has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Color {
    /// Colour index: 0 by block, 256 by layer. With `rgb`, whatever index the file gives.
    pub index: u16,
    /// The true colour (0xRRGGBB), which wins over the index.
    pub rgb: Option<u32>,
    /// The names of the colour and its colour book.
    pub names: Option<Box<[String; 2]>>,
}

impl Color {
    /// A colour from the long later versions have: the top byte says what the rest is.
    fn from_long(index: u16, v: u32) -> Color {
        let (index, rgb) = match v >> 24 {
            0xC0 => (256, None),
            0xC1 => (0, None),
            0xC2 => (index, Some(v & 0xFF_FFFF)),
            0xC3 => ((v & 0xFF) as u16, None),
            0xC8 => (257, None), // none
            _ => (index, None),
        };
        Color { index, rgb, names: None }
    }
}

impl<'a> Bits<'a> {
    /// A reader over all of `data`, starting at the first bit.
    pub fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0, end: data.len().saturating_mul(8), codepage: 0, version: Version::R2000, strings: None, handles: None }
    }

    /// The same reader, decoding [`Bits::string`] from the file's code page.
    pub fn with_codepage(mut self, codepage: u16) -> Self {
        self.codepage = codepage;
        self
    }

    /// The same reader, for data of this version.
    pub fn with_version(mut self, version: Version) -> Self {
        self.version = version;
        self
    }

    /// The version the data is of.
    pub fn version(&self) -> Version {
        self.version
    }

    /// True for data of `version` or later.
    pub(crate) fn since(&self, version: Version) -> bool {
        self.version >= version
    }

    /// Stop at bit `end` of the data.
    pub(crate) fn end_at(&mut self, end: usize) {
        self.end = end.min(self.end);
    }

    /// Take the texts out of the data, which ends at bit `end` of it: the last bit says whether
    /// there are any, and before it comes how many bits they take. What is left of the data ends
    /// where they start.
    pub(crate) fn split_strings(&mut self, end: usize) -> Result<()> {
        const WHAT: Error = Error::Invalid("text stream");
        let mut tail = self.clone();
        let flag = end.checked_sub(1).ok_or(WHAT)?;
        tail.seek(flag)?;
        self.end_at(flag);
        if !tail.bit()? {
            return Ok(());
        }
        let mut at = flag.checked_sub(16).ok_or(WHAT)?;
        tail.seek(at)?;
        let mut size = usize::from(tail.rs()?);
        if size & 0x8000 != 0 {
            at = at.checked_sub(16).ok_or(WHAT)?;
            tail.seek(at)?;
            size = (size & 0x7FFF) | (usize::from(tail.rs()?) << 15);
        }
        if size > MAX_STRINGS {
            return Err(WHAT);
        }
        let start = at.checked_sub(size).filter(|s| *s >= self.pos).ok_or(WHAT)?;
        self.strings = Some(Span { pos: start, end: at });
        self.end_at(start);
        Ok(())
    }

    /// Read the handles [`Bits::link`] gives from bit `start` on.
    pub(crate) fn split_handles(&mut self, start: usize) {
        self.handles = Some(Span { pos: start, end: self.data.len().saturating_mul(8) });
    }

    /// A handle that is with the others when they are apart from the data.
    pub(crate) fn link(&mut self) -> Result<u64> {
        let Some(span) = self.handles else { return Ok(self.handle()?.1) };
        let mut apart = Bits { pos: span.pos, end: span.end, ..self.clone() };
        let v = apart.handle()?.1;
        self.handles = Some(Span { pos: apart.pos, ..span });
        Ok(v)
    }

    /// The code page [`Bits::string`] decodes from.
    pub fn codepage(&self) -> u16 {
        self.codepage
    }

    /// Current position in bits.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Bits left before the end.
    pub fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }

    /// Move to an absolute bit position (at most the end).
    pub fn seek(&mut self, bit: usize) -> Result<()> {
        if bit > self.end {
            return Err(Error::Truncated("a seek"));
        }
        self.pos = bit;
        Ok(())
    }

    /// Skip to the next byte boundary.
    pub fn align(&mut self) {
        self.pos = self.pos.div_ceil(8).saturating_mul(8).min(self.end);
    }

    /// One bit (B).
    pub fn bit(&mut self) -> Result<bool> {
        if self.pos >= self.end {
            return Err(Error::Truncated("a bit"));
        }
        let byte = self.data.get(self.pos / 8).copied().ok_or(Error::Truncated("a bit"))?;
        let v = (byte >> (7 - (self.pos % 8))) & 1 == 1;
        self.pos += 1;
        Ok(v)
    }

    /// `n` bits (at most 32) as an unsigned number, first bit most significant.
    pub fn bits(&mut self, n: u32) -> Result<u32> {
        if n > 32 {
            return Err(Error::Invalid("more than 32 bits asked at once"));
        }
        if self.remaining() < n as usize {
            return Err(Error::Truncated("some bits"));
        }
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | u32::from(self.bit()?);
        }
        Ok(v)
    }

    /// A raw byte (RC), not necessarily aligned.
    pub fn rc(&mut self) -> Result<u8> {
        Ok(self.bits(8)? as u8)
    }

    /// `n` raw bytes.
    pub fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        if self.remaining() / 8 < n {
            return Err(Error::Truncated("some bytes"));
        }
        (0..n).map(|_| self.rc()).collect()
    }

    /// Skip `n` raw bytes.
    pub fn skip_bytes(&mut self, n: usize) -> Result<()> {
        if self.remaining() / 8 < n {
            return Err(Error::Truncated("some bytes"));
        }
        self.pos += n * 8;
        Ok(())
    }

    /// A raw little-endian short (RS).
    pub fn rs(&mut self) -> Result<u16> {
        let lo = u16::from(self.rc()?);
        let hi = u16::from(self.rc()?);
        Ok(lo | (hi << 8))
    }

    /// A raw little-endian long (RL).
    pub fn rl(&mut self) -> Result<u32> {
        let lo = u32::from(self.rs()?);
        let hi = u32::from(self.rs()?);
        Ok(lo | (hi << 16))
    }

    /// A raw little-endian double (RD).
    pub fn rd(&mut self) -> Result<f64> {
        let mut b = [0u8; 8];
        for x in &mut b {
            *x = self.rc()?;
        }
        Ok(f64::from_le_bytes(b))
    }

    /// Two bits (BB).
    pub fn bb(&mut self) -> Result<u8> {
        Ok(self.bits(2)? as u8)
    }

    /// A bit-short (BS): 16 bits, 8 bits, 0 or 256 by a two-bit tag.
    pub fn bs(&mut self) -> Result<u16> {
        match self.bb()? {
            0 => self.rs(),
            1 => Ok(u16::from(self.rc()?)),
            2 => Ok(0),
            _ => Ok(256),
        }
    }

    /// A bit-long (BL): 32 bits, 8 bits or 0 by a two-bit tag.
    pub fn bl(&mut self) -> Result<u32> {
        match self.bb()? {
            0 => self.rl(),
            1 => Ok(u32::from(self.rc()?)),
            2 => Ok(0),
            _ => Err(Error::Invalid("bit-long tag 3")),
        }
    }

    /// A bit-double (BD): a full double, 1.0 or 0.0 by a two-bit tag.
    pub fn bd(&mut self) -> Result<f64> {
        match self.bb()? {
            0 => self.rd(),
            1 => Ok(1.0),
            2 => Ok(0.0),
            _ => Err(Error::Invalid("bit-double tag 3")),
        }
    }

    /// Three bit-doubles (3BD).
    pub fn bd3(&mut self) -> Result<[f64; 3]> {
        Ok([self.bd()?, self.bd()?, self.bd()?])
    }

    /// A bit-double with default (DD): the default, a patched default or a full double.
    pub fn dd(&mut self, default: f64) -> Result<f64> {
        let mut b = default.to_le_bytes();
        match self.bb()? {
            0 => return Ok(default),
            1 => {
                for i in 0..4 {
                    *b.get_mut(i).ok_or(Error::Invalid("double byte"))? = self.rc()?;
                }
            }
            2 => {
                for i in [4usize, 5, 0, 1, 2, 3] {
                    *b.get_mut(i).ok_or(Error::Invalid("double byte"))? = self.rc()?;
                }
            }
            _ => return self.rd(),
        }
        Ok(f64::from_le_bytes(b))
    }

    /// A bit-thickness (BT): 0.0 when the flag bit is set, otherwise a bit-double.
    pub fn bt(&mut self) -> Result<f64> {
        if self.bit()? { Ok(0.0) } else { self.bd() }
    }

    /// A bit-extrusion (BE): the default normal (0, 0, 1) when the flag bit is set.
    pub fn be(&mut self) -> Result<[f64; 3]> {
        if self.bit()? { Ok([0.0, 0.0, 1.0]) } else { self.bd3() }
    }

    /// A handle (H): its code and its value (up to 8 bytes, big endian).
    pub fn handle(&mut self) -> Result<(u8, u64)> {
        let code = self.bits(4)? as u8;
        let n = self.bits(4)?;
        if n > 8 {
            return Err(Error::Invalid("handle longer than 8 bytes"));
        }
        let mut v = 0u64;
        for _ in 0..n {
            v = (v << 8) | u64::from(self.rc()?);
        }
        Ok((code, v))
    }

    /// An unsigned modular char (MC): 7 bits per byte, low bytes first, high bit continues.
    pub fn mc_unsigned(&mut self) -> Result<u64> {
        let mut v = 0u64;
        for i in 0..10u32 {
            let b = self.rc()?;
            v |= u64::from(b & 0x7F).checked_shl(7 * i).ok_or(Error::Invalid("modular char too long"))?;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(Error::Invalid("modular char too long"))
    }

    /// A signed modular char (MC): like the unsigned one, but bit 6 of the last byte is the sign.
    pub fn mc_signed(&mut self) -> Result<i64> {
        let mut v = 0i64;
        for i in 0..9u32 {
            let b = self.rc()?;
            if b & 0x80 == 0 {
                v |= i64::from(b & 0x3F) << (7 * i);
                return Ok(if b & 0x40 != 0 { -v } else { v });
            }
            v |= i64::from(b & 0x7F) << (7 * i);
        }
        Err(Error::Invalid("modular char too long"))
    }

    /// A modular short (MS): 15 bits per 16-bit word, the top bit of a word continues.
    pub fn ms(&mut self) -> Result<u64> {
        let mut v = 0u64;
        for i in 0..4u32 {
            let w = self.rs()?;
            v |= u64::from(w & 0x7FFF) << (15 * i);
            if w & 0x8000 == 0 {
                return Ok(v);
            }
        }
        Err(Error::Invalid("modular short too long"))
    }

    /// A text value (TV) in the 2000 format: a bit-short length then that many code-page bytes.
    /// The result is the raw bytes without the trailing zero.
    pub fn text(&mut self) -> Result<Vec<u8>> {
        let n = usize::from(self.bs()?);
        let mut b = self.bytes(n)?;
        while b.last() == Some(&0) {
            b.pop();
        }
        Ok(b)
    }

    /// `n` UTF-16 characters, up to the first zero.
    pub(crate) fn wide(&mut self, n: usize) -> Result<String> {
        if self.remaining() / 16 < n {
            return Err(Error::Truncated("some text"));
        }
        let mut units = Vec::with_capacity(n);
        for _ in 0..n {
            units.push(self.rs()?);
        }
        Ok(crate::codepage::decode_wide(units.split(|u| *u == 0).next().unwrap_or_default()))
    }

    /// A text value (TV), decoded from the file's code page or, from 2007 on, read as UTF-16 where
    /// the texts are.
    pub fn string(&mut self) -> Result<String> {
        if self.since(Version::R2007) {
            // Without a text stream every text is empty.
            let Some(span) = self.strings else { return Ok(String::new()) };
            let mut apart = Bits { pos: span.pos, end: span.end, ..self.clone() };
            let n = usize::from(apart.bs()?);
            let text = apart.wide(n)?;
            self.strings = Some(Span { pos: apart.pos, ..span });
            return Ok(text);
        }
        Ok(crate::codepage::decode(&self.text()?, self.codepage))
    }

    /// A text among the data as its size in bytes, a long, then its bytes: in the code page or,
    /// from 2007 on, in UTF-16. Below 256 bytes the size reads as a TV's length does.
    pub(crate) fn sized_string(&mut self) -> Result<String> {
        let size = usize::try_from(self.bl()?).map_err(|_| Error::TooLarge("text"))?;
        if self.since(Version::R2007) && !size.is_multiple_of(2) {
            return Err(Error::Invalid("incomplete UTF-16 value"));
        }
        let bytes = self.bytes(size)?;
        if !self.since(Version::R2007) {
            return Ok(crate::codepage::decode(bytes.split(|b| *b == 0).next().unwrap_or_default(), self.codepage));
        }
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
        Ok(crate::codepage::decode_wide(units.split(|u| *u == 0).next().unwrap_or_default()))
    }

    /// A colour (CMC): an index or, from 2004 on, an index, a long and its names.
    pub fn cmc(&mut self) -> Result<Color> {
        let index = self.bs()?;
        if !self.since(Version::R2004) {
            return Ok(Color { index, rgb: None, names: None });
        }
        self.color_after(index)
    }

    /// A colour written as later versions do, which some objects have in every version (TC).
    pub(crate) fn color_in_full(&mut self) -> Result<Color> {
        let index = self.bs()?;
        self.color_after(index)
    }

    /// A colour (CMC) as the long later versions have for it.
    pub(crate) fn long_color(&mut self) -> Result<u32> {
        if !self.since(Version::R2004) {
            return Ok(match self.bs()? {
                0 => 0xC100_0000,
                256 => 0xC000_0000,
                n => 0xC300_0000 | u32::from(n),
            });
        }
        self.bs()?;
        let v = self.bl()?;
        if self.rc()? & 3 != 0 {
            return Err(Error::Invalid("colour with a name"));
        }
        Ok(v)
    }

    /// What follows a colour's index: a long and its names.
    fn color_after(&mut self, index: u16) -> Result<Color> {
        let mut color = Color::from_long(index, self.bl()?);
        let names = self.rc()?;
        if names & 3 != 0 {
            let color_name = if names & 1 != 0 { self.string()? } else { String::new() };
            let book = if names & 2 != 0 { self.string()? } else { String::new() };
            color.names = Some(Box::new([color_name, book]));
        }
        Ok(color)
    }

    /// An object's type: a bit-short or, from 2010 on, a byte or two after a tag.
    pub(crate) fn object_type(&mut self) -> Result<u16> {
        if !self.since(Version::R2010) {
            return self.bs();
        }
        match self.bb()? {
            0 => Ok(u16::from(self.rc()?)),
            1 => Ok(u16::from(self.rc()?) + 0x1F0),
            _ => self.rs(),
        }
    }

    /// A bit-long-long (BLL): how many bytes in three bits, then those bytes, low ones first.
    pub(crate) fn bll(&mut self) -> Result<u64> {
        let n = self.bits(3)?;
        (0..n).try_fold(0u64, |v, i| Ok(v | (u64::from(self.rc()?) << (8 * i))))
    }

    /// Two raw doubles (2RD).
    pub fn rd2(&mut self) -> Result<[f64; 2]> {
        Ok([self.rd()?, self.rd()?])
    }

    /// Two bit-doubles (2BD).
    pub fn bd2(&mut self) -> Result<[f64; 2]> {
        Ok([self.bd()?, self.bd()?])
    }

    /// Three bit-doubles with defaults (3DD).
    pub fn dd3(&mut self, default: [f64; 3]) -> Result<[f64; 3]> {
        Ok([self.dd(default[0])?, self.dd(default[1])?, self.dd(default[2])?])
    }

    /// Check a declared count of items that take at least `min_bits` each against the data left,
    /// so a count that lies fails before anything is read or allocated for it.
    pub fn count(&self, n: u32, min_bits: usize, what: &'static str) -> Result<usize> {
        let n = n as usize;
        if n > self.remaining() / min_bits.max(1) {
            return Err(Error::TooLarge(what));
        }
        Ok(n)
    }

    /// True when every text that is apart from the data was read.
    pub(crate) fn no_more_texts(&self) -> bool {
        self.strings.is_none_or(|s| s.pos >= s.end)
    }

    /// The same for a count of texts, wherever they are.
    pub(crate) fn count_texts(&self, n: u32, what: &'static str) -> Result<usize> {
        match self.strings {
            Some(s) => Bits { pos: s.pos, end: s.end, ..self.clone() }.count(n, 2, what),
            None if self.since(Version::R2007) && n > 0 => Err(Error::TooLarge(what)),
            None => self.count(n, 2, what),
        }
    }

    /// Read `n` items (a count already checked with [`Bits::count`]).
    pub fn list<T>(&mut self, n: usize, mut item: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut out = Vec::with_capacity(n.min(1024));
        for _ in 0..n {
            out.push(item(self)?);
        }
        Ok(out)
    }

    /// Everything left to read, as it is: the data, then the texts when they are apart.
    pub(crate) fn rest(&mut self) -> Result<(Packed, Packed)> {
        fn pack(bits: &mut Bits<'_>) -> Result<Packed> {
            let n = bits.remaining();
            let mut bytes = Vec::with_capacity(n.div_ceil(8));
            while bits.remaining() > 0 {
                let take = bits.remaining().min(8) as u32;
                bytes.push((bits.bits(take)? << (8 - take)) as u8);
            }
            Ok(Packed { bits: u32::try_from(n).map_err(|_| Error::TooLarge("object data"))?, bytes })
        }
        let text = match self.strings {
            Some(s) => {
                let mut apart = Bits { pos: s.pos, end: s.end, strings: None, handles: None, ..self.clone() };
                self.strings = Some(Span { pos: s.end, end: s.end });
                pack(&mut apart)?
            }
            None => Packed::default(),
        };
        Ok((pack(self)?, text))
    }

    /// A reader over the same data that stops `bits` after the current position.
    pub fn limited(&self, bits: usize) -> Bits<'a> {
        Bits { end: self.pos.saturating_add(bits).min(self.end), strings: None, handles: None, ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bits_most_significant_first() {
        let mut b = Bits::new(&[0b1010_0000]);
        assert!(b.bit().unwrap());
        assert!(!b.bit().unwrap());
        assert_eq!(b.bits(2).unwrap(), 0b10);
        assert_eq!(b.pos(), 4);
    }

    /// Bytes from a string of 0 and 1 (spaces ignored), padded with zero bits.
    fn pack(bits: &str) -> Vec<u8> {
        let b: Vec<u8> = bits.bytes().filter(|c| *c == b'0' || *c == b'1').map(|c| c - b'0').collect();
        b.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |a, (i, x)| a | (x << (7 - i)))).collect()
    }

    #[test]
    fn short_codes() {
        // BS tag 10 -> 0, tag 11 -> 256, tag 01 -> a byte, tag 00 -> a short.
        assert_eq!(Bits::new(&[0b1000_0000]).bs().unwrap(), 0);
        assert_eq!(Bits::new(&[0b1100_0000]).bs().unwrap(), 256);
        assert_eq!(Bits::new(&[0b0100_0000, 0b1100_0000]).bs().unwrap(), 0b0000_0011);
        // tag 00 then the short 0x1234 little endian: bytes 0x34, 0x12 unaligned by two bits.
        assert_eq!(Bits::new(&pack("00 00110100 00010010")).bs().unwrap(), 0x1234);
    }

    #[test]
    fn long_and_double_codes() {
        assert_eq!(Bits::new(&[0b1000_0000]).bl().unwrap(), 0);
        assert!(Bits::new(&[0b1100_0000]).bl().is_err());
        assert_eq!(Bits::new(&[0b0100_0000]).bd().unwrap(), 1.0);
        assert_eq!(Bits::new(&[0b1000_0000]).bd().unwrap(), 0.0);
        assert!(Bits::new(&[0b1100_0000]).bd().is_err());
    }

    #[test]
    fn default_double_patches() {
        // tag 00: the default itself.
        assert_eq!(Bits::new(&[0]).dd(2.5).unwrap(), 2.5);
        // tag 11: a full double after the tag.
        let mut text = String::from("11");
        for byte in 7.25f64.to_le_bytes() {
            text.push_str(&format!("{byte:08b}"));
        }
        assert_eq!(Bits::new(&pack(&text)).dd(0.0).unwrap(), 7.25);
        // tag 01: the first four bytes of the default are replaced.
        let mut patched = String::from("01");
        for byte in 1.0f32.to_le_bytes() {
            patched.push_str(&format!("{byte:08b}"));
        }
        let default = f64::from_le_bytes([0, 0, 0, 0, 0x11, 0x22, 0x33, 0x44]);
        let got = Bits::new(&pack(&patched)).dd(default).unwrap();
        assert_eq!(&got.to_le_bytes()[..4], &1.0f32.to_le_bytes());
        assert_eq!(&got.to_le_bytes()[4..], &[0x11, 0x22, 0x33, 0x44]);
    }

    #[test]
    fn handles_and_modular_numbers() {
        // code 5, two bytes: 0x0102.
        assert_eq!(Bits::new(&[0x52, 0x01, 0x02]).handle().unwrap(), (5, 0x0102));
        assert!(Bits::new(&[0x59, 0, 0, 0, 0, 0, 0, 0, 0, 0]).handle().is_err());
        assert_eq!(Bits::new(&[0x85, 0x01]).mc_unsigned().unwrap(), 5 + 128);
        assert_eq!(Bits::new(&[0x45]).mc_signed().unwrap(), -5);
        assert_eq!(Bits::new(&[0x05]).mc_signed().unwrap(), 5);
        assert_eq!(Bits::new(&[0x01, 0x00]).ms().unwrap(), 1);
        assert_eq!(Bits::new(&[0x01, 0x80, 0x01, 0x00]).ms().unwrap(), 1 + (1 << 15));
    }

    #[test]
    fn hostile_input_ends_in_errors() {
        assert!(Bits::new(&[]).bit().is_err());
        assert!(Bits::new(&[0xFF; 3]).bits(33).is_err());
        assert!(Bits::new(&[0xFF; 20]).mc_unsigned().is_err());
        assert!(Bits::new(&[0xFF; 20]).ms().is_err());
        assert!(Bits::new(&[0xFF; 4]).bytes(usize::MAX).is_err());
        let mut b = Bits::new(&[1, 2]);
        assert!(b.seek(17).is_err());
        let lim = Bits::new(&[1, 2, 3]).limited(8);
        assert_eq!(lim.remaining(), 8);
    }
}
