// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container of the 2007 format, its own: a header with the places of a map of pages and a map
//! of sections, and named sections cut into compressed pages, all in Reed-Solomon blocks.
//!
//! The blocks carry their data as it is, followed by parity, so it is read without the parity.
//! Damage is found by the checksums under it, and is reported, not repaired.

use std::collections::BTreeMap;

use crate::crc::{Crc64, crc64};
use crate::error::{Error, Result};
use crate::lz21;
use crate::pages::{Damage, MAX_PAGE, MAX_RATIO, le_u64};

/// Where the pages start, after the header.
const FIRST_PAGE: usize = 0x480;
const HEADER_AT: usize = 0x80;
const HEADER_LEN: usize = 0x110;
/// Data bytes in a block of 255: of the header and the maps, and of sections.
const SYSTEM_DATA: usize = 239;
const SECTION_DATA: usize = 251;

#[derive(Clone, Copy, Debug)]
struct PageRef {
    number: u64,
    start: usize,
    /// Its size, and the bytes it takes compressed.
    size: usize,
    length: usize,
    checksum: u64,
}

#[derive(Clone, Debug)]
struct Section {
    size: usize,
    interleaved: bool,
    encrypted: bool,
    pages: Vec<PageRef>,
}

/// The maps of a file's pages and sections.
#[derive(Clone, Debug)]
pub(crate) struct Pages<'a> {
    data: &'a [u8],
    /// Where each page starts, by number.
    pages: BTreeMap<u64, usize>,
    sections: BTreeMap<String, Section>,
}

fn size_at(data: &[u8], at: usize) -> Result<usize> {
    usize::try_from(le_u64(data, at)?).map_err(|_| Error::TooLarge("a page field"))
}

/// The first `length` bytes of the data of `blocks` blocks at `at`, whose bytes take turns.
fn interleaved(data: &[u8], at: usize, blocks: usize, per_block: usize, length: usize) -> Result<Vec<u8>> {
    const WHAT: &str = "a page";
    let end = blocks.checked_mul(255).and_then(|n| n.checked_add(at)).ok_or(Error::Truncated(WHAT))?;
    let raw = data.get(at..end).ok_or(Error::Truncated(WHAT))?;
    if length > blocks * per_block {
        return Err(Error::Invalid(WHAT));
    }
    (0..length).map(|i| raw.get(i / per_block + (i % per_block) * blocks).copied().ok_or(Error::Truncated(WHAT))).collect()
}

/// The checksum of a section's page (specification, 5.4.1), which takes each eight bytes in an
/// order of its own.
fn checksum(data: &[u8]) -> u32 {
    let seed = (data.len() as u64).wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
    let (mut a, mut b) = (seed as u32 & 0xFFFF, (seed >> 16) as u32 & 0xFFFF);
    for chunk in data.chunks(0x15B0) {
        for part in chunk.chunks(8) {
            let order: &[usize] = match part.len() {
                8 => &[6, 7, 4, 5, 2, 3, 0, 1],
                4..=7 => &[2, 3, 0, 1, 4, 5, 6],
                _ => &[0, 1, 2],
            };
            for x in order.iter().filter_map(|i| part.get(*i)) {
                a = a.wrapping_add(u32::from(*x));
                b = b.wrapping_add(a);
            }
        }
        a %= 0xFFF1;
        b %= 0xFFF1;
    }
    (b << 16) | a
}

impl<'a> Pages<'a> {
    pub(crate) fn parse(data: &'a [u8]) -> Result<Pages<'a>> {
        let head = read_header(data)?;
        let at = |i: usize| size_at(&head, i);
        let sum = |i: usize| le_u64(&head, i);
        let map = system_page(data, at(0x38)?, [at(0x50)?, at(0x58)?, at(0x18)?], sum(0x80)?)?;
        let pages = read_page_map(&map)?;
        let place = *pages.get(&sum(0xC0)?).ok_or(Error::Invalid("no section map"))?;
        let map = system_page(data, place, [at(0xB0)?, at(0xC8)?, at(0xD8)?], sum(0xA8)?)?;
        Ok(Pages { data, pages, sections: read_section_map(&map)? })
    }

    /// The contents of the section with this name, if the file has it.
    pub(crate) fn section(&self, name: &str, damage: Damage) -> Result<Option<Vec<u8>>> {
        let Some(s) = self.sections.get(name) else { return Ok(None) };
        if s.encrypted {
            return Err(Error::Encrypted);
        }
        // Pages of zeros are left out of the file, as in the 2004 format.
        if s.size > self.data.len().saturating_mul(MAX_RATIO) {
            return Err(Error::TooLarge("section"));
        }
        let mut out: Vec<u8> = Vec::new();
        // No two pages share bytes, so together they are no longer than the file.
        let mut budget = self.data.len();
        for page in &s.pages {
            if page.start < out.len() || page.size == 0 || page.size > s.size.saturating_sub(page.start) {
                return Err(Error::Invalid("section page order"));
            }
            out.resize(page.start, 0);
            budget = budget.checked_sub(page.length).ok_or(Error::TooLarge("section page"))?;
            match self.page(page, s.interleaved) {
                Ok(bytes) => out.extend_from_slice(&bytes),
                Err(_) if damage == Damage::Zeros => out.resize(page.start + page.size, 0),
                Err(e) => return Err(e),
            }
        }
        out.resize(s.size, 0);
        Ok(Some(out))
    }

    fn page(&self, page: &PageRef, turns: bool) -> Result<Vec<u8>> {
        const WHAT: &str = "section page";
        let offset = *self.pages.get(&page.number).ok_or(Error::Invalid("section page number"))?;
        let at = offset.checked_add(FIRST_PAGE).ok_or(Error::Truncated(WHAT))?;
        let packed = if turns {
            // Padded to eight bytes before it is cut into blocks.
            let blocks = page.length.checked_next_multiple_of(8).ok_or(Error::TooLarge(WHAT))?.div_ceil(SECTION_DATA);
            interleaved(self.data, at, blocks, SECTION_DATA, page.length)?
        } else {
            let end = at.checked_add(page.length).ok_or(Error::Truncated(WHAT))?;
            self.data.get(at..end).ok_or(Error::Truncated(WHAT))?.to_vec()
        };
        let plain = unpack(packed, page.size)?;
        if u64::from(checksum(&plain)) != page.checksum {
            return Err(Error::Checksum("a section page"));
        }
        Ok(plain)
    }
}

/// What a page holds: compressed only if that made it shorter.
fn unpack(packed: Vec<u8>, size: usize) -> Result<Vec<u8>> {
    if size > MAX_PAGE {
        return Err(Error::TooLarge("a page"));
    }
    match packed.len().cmp(&size) {
        std::cmp::Ordering::Less => lz21::decompress(&packed, size),
        std::cmp::Ordering::Equal => Ok(packed),
        std::cmp::Ordering::Greater => Err(Error::Invalid("a page")),
    }
}

fn read_header(data: &[u8]) -> Result<Vec<u8>> {
    const WHAT: &str = "the file header";
    let block = interleaved(data, HEADER_AT, 3, SYSTEM_DATA, 3 * SYSTEM_DATA)?;
    let word = le_u64(&block, 24)?;
    // A negative length says it is not compressed.
    let length = word as u32 as i32;
    let end = usize::try_from(length.unsigned_abs()).ok().and_then(|n| n.checked_add(32)).ok_or(Error::Invalid(WHAT))?;
    let packed = block.get(32..end).ok_or(Error::Invalid(WHAT))?;
    if crc64(packed, Crc64::Normal) != le_u64(&block, 16)? {
        return Err(Error::Checksum(WHAT));
    }
    let head = if length < 0 { packed.to_vec() } else { lz21::decompress(packed, HEADER_LEN)? };
    // The last eight bytes are the checksum, which covers itself as zeros.
    let mut covered = head.clone();
    covered.get_mut(HEADER_LEN - 8..HEADER_LEN).ok_or(Error::Truncated(WHAT))?.fill(0);
    if crc64(&covered, Crc64::Normal) != le_u64(&head, HEADER_LEN - 8)? {
        return Err(Error::Checksum(WHAT));
    }
    Ok(head)
}

/// One of the two maps, a page of its own: its bytes in the file, its size and how many times it
/// is repeated.
fn system_page(data: &[u8], offset: usize, [length, size, repeats]: [usize; 3], sum: u64) -> Result<Vec<u8>> {
    const WHAT: &str = "a system page";
    let at = offset.checked_add(FIRST_PAGE).ok_or(Error::Truncated(WHAT))?;
    let all = length.checked_next_multiple_of(8).and_then(|n| n.checked_mul(repeats)).ok_or(Error::TooLarge(WHAT))?;
    let packed = interleaved(data, at, all.div_ceil(SYSTEM_DATA), SYSTEM_DATA, length)?;
    let plain = unpack(packed, size)?;
    if crc64(&plain, Crc64::Mirrored) != sum {
        return Err(Error::Checksum(WHAT));
    }
    Ok(plain)
}

fn read_page_map(map: &[u8]) -> Result<BTreeMap<u64, usize>> {
    let mut pages = BTreeMap::new();
    let (mut at, mut offset) = (0usize, 0usize);
    while at + 16 <= map.len() {
        // A negative number is a gap.
        let number = (le_u64(map, at + 8)? as i64).unsigned_abs();
        pages.insert(number, offset);
        offset = offset.checked_add(size_at(map, at)?).ok_or(Error::Invalid("page map"))?;
        at += 16;
    }
    Ok(pages)
}

fn read_section_map(map: &[u8]) -> Result<BTreeMap<String, Section>> {
    let mut sections = BTreeMap::new();
    let mut at = 0usize;
    // Every section takes 64 bytes and every page 56, so the map's own size ends the loops.
    while at + 64 <= map.len() {
        let size = size_at(map, at)?;
        let encrypted = le_u64(map, at + 16)? == 1;
        // In bytes, with the final zero.
        let name_len = size_at(map, at + 32)?;
        let encoding = le_u64(map, at + 48)?;
        let count = le_u64(map, at + 56)?;
        at += 64;
        let end = at.checked_add(name_len).ok_or(Error::Truncated("section map"))?;
        let name = map.get(at..end).ok_or(Error::Truncated("section map"))?;
        let name: Vec<u16> = name.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
        at = end;
        let mut pages = Vec::new();
        for _ in 0..count {
            pages.push(PageRef {
                start: size_at(map, at)?,
                number: le_u64(map, at + 16)?,
                size: size_at(map, at + 24)?,
                length: size_at(map, at + 32)?,
                checksum: le_u64(map, at + 40)?,
            });
            at += 56;
        }
        sections.insert(String::from_utf16_lossy(&name), Section { size, interleaved: encoding == 4, encrypted, pages });
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `data` in blocks whose bytes take turns, with no parity.
    fn blocks(data: &[u8], per_block: usize, count: usize) -> Vec<u8> {
        let mut out = vec![0; count * 255];
        for (i, b) in data.iter().enumerate() {
            out[i / per_block + (i % per_block) * count] = *b;
        }
        out
    }

    fn bytes(words: &[u64]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// A file with one page of a section, `body`, as number 1 and these two maps, all with good
    /// checksums. The section map is number 2.
    fn file(body: &[u8], section_map: &[u8], page_map: impl Fn(u64, u64) -> Vec<u64>) -> Vec<u8> {
        let mut out = vec![0u8; FIRST_PAGE];
        out.extend(blocks(body, SECTION_DATA, body.len().next_multiple_of(8).div_ceil(SECTION_DATA)));
        let first = (out.len() - FIRST_PAGE) as u64;
        let sections = blocks(section_map, SYSTEM_DATA, section_map.len().next_multiple_of(8).div_ceil(SYSTEM_DATA));
        let map = bytes(&page_map(first, sections.len() as u64));
        out.extend(&sections);
        let map_at = (out.len() - FIRST_PAGE) as u64;
        out.extend(blocks(&map, SYSTEM_DATA, map.len().div_ceil(SYSTEM_DATA)));
        let mut head = vec![0u64; HEADER_LEN / 8];
        let mut set = |at: usize, v: u64| head[at / 8] = v;
        set(0x18, 1);
        set(0x38, map_at);
        set(0x50, map.len() as u64);
        set(0x58, map.len() as u64);
        set(0x80, crc64(&map, Crc64::Mirrored));
        set(0xA8, crc64(section_map, Crc64::Mirrored));
        set(0xB0, section_map.len() as u64);
        set(0xC0, 2);
        set(0xC8, section_map.len() as u64);
        set(0xD8, 1);
        let sum = crc64(&bytes(&head), Crc64::Normal);
        head[HEADER_LEN / 8 - 1] = sum;
        let head = bytes(&head);
        let mut block = bytes(&[0, 0, crc64(&head, Crc64::Normal)]);
        block.extend((-(HEADER_LEN as i32)).to_le_bytes());
        block.extend([0; 4]);
        block.extend(&head);
        out[HEADER_AT..HEADER_AT + 765].copy_from_slice(&blocks(&block, SYSTEM_DATA, 3));
        out
    }

    /// A section map with one section, `S`, whose pages of the 64 bytes `[7; 64]` are `(number, start)`.
    fn section_map(size: u64, pages: &[(u64, u64)]) -> Vec<u64> {
        let mut words = vec![size, 64, 0, 0, 8, 0, 4, pages.len() as u64, u64::from(b'S')];
        for (number, start) in pages {
            words.extend([*start, 64, *number, 64, 64, u64::from(checksum(&[7; 64])), 0]);
        }
        words
    }

    fn maps(first: u64, second: u64) -> Vec<u64> {
        vec![first, 1, second, 2]
    }

    #[test]
    fn a_section_is_put_together_from_its_pages() {
        let file = file(&[7; 64], &bytes(&section_map(80, &[(1, 8)])), maps);
        let pages = Pages::parse(&file).unwrap();
        let want = [vec![0; 8], vec![7; 64], vec![0; 8]].concat();
        assert_eq!(pages.section("S", Damage::Fail).unwrap(), Some(want));
        assert_eq!(pages.section("other", Damage::Fail).unwrap(), None);
    }

    #[test]
    fn damage_is_found() {
        let good = file(&[7; 64], &bytes(&section_map(64, &[(1, 0)])), maps);
        let mut bad = good.clone();
        bad[FIRST_PAGE + 3] ^= 1;
        let pages = Pages::parse(&bad).unwrap();
        assert_eq!(pages.section("S", Damage::Fail), Err(Error::Checksum("a section page")));
        assert_eq!(pages.section("S", Damage::Zeros).unwrap(), Some(vec![0; 64]));
        // The header, and the section map after the page's one block.
        for (at, what) in [(HEADER_AT + 3 * 40, "the file header"), (FIRST_PAGE + 255, "a system page")] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert_eq!(Pages::parse(&bad).unwrap_err(), Error::Checksum(what));
        }
    }

    #[test]
    fn hostile_maps_with_good_checksums_are_bounded() {
        let read = |map: &[u64], damage| {
            let file = file(&[7; 64], &bytes(map), maps);
            Pages::parse(&file).and_then(|p| p.section("S", damage))
        };
        assert_eq!(read(&section_map(u64::MAX, &[(1, 0)]), Damage::Zeros), Err(Error::TooLarge("section")));
        assert!(read(&section_map(128, &[(1, 64), (1, 0)]), Damage::Zeros).is_err());
        assert!(read(&section_map(64, &[(1, 64)]), Damage::Zeros).is_err());
        assert!(read(&section_map(64, &[(9, 0)]), Damage::Fail).is_err());
        let again: Vec<(u64, u64)> = (0..2000).map(|i| (1, i * 64)).collect();
        let mut map = section_map(2000 * 64, &again);
        for page in map[9..].chunks_mut(7) {
            page[4] = 63 * 64; // more bytes than any page has
        }
        assert!(read(&map, Damage::Zeros).is_err());
        let mut short = section_map(64, &[(1, 0)]);
        short[7] = u64::MAX;
        assert!(read(&short, Damage::Zeros).is_err());
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..10_000 {
            let mut map = section_map(256, &[(1, 0), (1, 64), (1, 128)]);
            let mut words = maps(255, 510);
            let mut other_pages = false;
            for _ in 0..1 + next() % 4 {
                let value = [0, 1, 64, u64::MAX, i64::MIN as u64, 1 << 40, next(), next() % 512][next() as usize % 8];
                let (i, j) = (next() as usize % map.len(), next() as usize % words.len());
                if next().is_multiple_of(4) {
                    words[j] = value;
                    other_pages = true;
                } else {
                    map[i] = value;
                }
            }
            let file = file(&[7; 64], &bytes(&map), |a, b| if other_pages { words.clone() } else { maps(a, b) });
            if let Ok(pages) = Pages::parse(&file)
                && let Ok(Some(out)) = pages.section("S", Damage::Zeros)
            {
                assert!(out.len() <= file.len() * MAX_RATIO);
            }
        }
    }
}
