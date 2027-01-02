// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container of the 2004 format, which 2010 and later keep: an encrypted header that points at
//! a map of pages and a map of sections, and named sections cut into compressed pages.

use std::collections::BTreeMap;

use crate::crc::crc32;
use crate::error::{Error, Result};
use crate::lz;

/// Where the pages start.
const FIRST_PAGE: u64 = 0x100;
/// The encrypted part of the header.
const HEADER_AT: usize = 0x80;
const HEADER_LEN: usize = 0x6C;
/// Page types.
const PAGE_MAP: u32 = 0x4163_0E3B;
const SECTION_MAP: u32 = 0x4163_003B;
const DATA_PAGE: u32 = 0x4163_043B;
/// Largest page of a section, and largest map, once decompressed.
pub(crate) const MAX_PAGE: usize = 1 << 24;
/// A byte of compressed data can't stand for more than this many.
pub(crate) const MAX_RATIO: usize = 256;

fn le_u32(data: &[u8], at: usize) -> Result<u32> {
    let b = data.get(at..at.checked_add(4).ok_or(Error::Invalid("offset"))?).ok_or(Error::Truncated("a page field"))?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn le_u64(data: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from(le_u32(data, at)?) | (u64::from(le_u32(data, at.saturating_add(4))?) << 32))
}

/// The checksum of pages (specification, 4.2).
fn checksum(seed: u32, data: &[u8]) -> u32 {
    let (mut a, mut b) = (seed & 0xFFFF, seed >> 16);
    for chunk in data.chunks(0x15B0) {
        for &x in chunk {
            a += u32::from(x);
            b = b.wrapping_add(a);
        }
        a %= 0xFFF1;
        b %= 0xFFF1;
    }
    (b << 16) | a
}

/// Undo the header's encryption: an exclusive or with a fixed sequence.
fn decrypt(data: &[u8]) -> Vec<u8> {
    let mut seed = 1u32;
    data.iter()
        .map(|b| {
            seed = seed.wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
            b ^ (seed >> 16) as u8
        })
        .collect()
}

/// A page of a section.
#[derive(Clone, Copy, Debug)]
struct PageRef {
    number: u32,
    start: u64,
}

#[derive(Clone, Debug)]
struct Section {
    size: u64,
    page_size: usize,
    compressed: bool,
    encrypted: bool,
    pages: Vec<PageRef>,
}

/// The maps of a file's pages and sections.
#[derive(Clone, Debug)]
pub(crate) struct Pages<'a> {
    data: &'a [u8],
    /// Where each page starts, by number.
    pages: BTreeMap<u32, u64>,
    sections: BTreeMap<String, Section>,
}

/// How to take a page that can't be read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Damage {
    /// The whole section fails.
    Fail,
    /// The page is left as zeros: what is in it fails later, by its own checksum.
    Zeros,
}

impl<'a> Pages<'a> {
    pub(crate) fn modeler_store(&self) -> Result<Vec<u8>> {
        let name = "AcDb:AcDsPrototype_1b";
        if self.sections.get(name).is_some_and(|s| s.size > 64 * 1024 * 1024) {
            return Err(Error::TooLarge("modeler store"));
        }
        self.section(name, Damage::Fail)?.ok_or(Error::Invalid("missing modeler store"))
    }

    pub(crate) fn parse(data: &'a [u8]) -> Result<Pages<'a>> {
        const WHAT: &str = "the file header";
        let mut head = decrypt(data.get(HEADER_AT..HEADER_AT + HEADER_LEN).ok_or(Error::Truncated(WHAT))?);
        if !head.starts_with(b"AcFssFcAJMB") {
            return Err(Error::Invalid(WHAT));
        }
        // The checksum covers its own four bytes as zeros.
        let stored = le_u32(&head, 0x68)?;
        if let Some(own) = head.get_mut(0x68..0x6C) {
            own.fill(0);
        }
        if crc32(&head) != stored {
            return Err(Error::Checksum(WHAT));
        }
        let map = system_page(data, FIRST_PAGE.saturating_add(le_u64(&head, 0x54)?), PAGE_MAP)?;
        let pages = read_page_map(&map)?;
        let at = pages.get(&le_u32(&head, 0x5C)?).ok_or(Error::Invalid("no section map"))?;
        let sections = read_section_map(&system_page(data, *at, SECTION_MAP)?)?;
        Ok(Pages { data, pages, sections })
    }

    /// The contents of the section with this name, if the file has it.
    pub(crate) fn section(&self, name: &str, damage: Damage) -> Result<Option<Vec<u8>>> {
        let Some(s) = self.sections.get(name) else { return Ok(None) };
        if s.encrypted {
            return Err(Error::Encrypted);
        }
        // Pages of zeros are left out of the file, so a section can be larger than its pages; how
        // much larger is bounded by what the file could hold if all of it were this section.
        let size = usize::try_from(s.size).map_err(|_| Error::TooLarge("section"))?;
        if size > self.data.len().saturating_mul(MAX_RATIO) {
            return Err(Error::TooLarge("section"));
        }
        let mut out: Vec<u8> = Vec::new();
        // No two pages share bytes, so together they are no longer than the file.
        let mut budget = self.data.len();
        for page in &s.pages {
            let start = usize::try_from(page.start).map_err(|_| Error::TooLarge("section"))?;
            if start < out.len() || start >= size {
                return Err(Error::Invalid("section page order"));
            }
            out.resize(start, 0);
            let room = s.page_size.min(size - start);
            match self.page(*page, s, &mut budget) {
                Ok(mut bytes) => {
                    bytes.truncate(room);
                    out.extend_from_slice(&bytes);
                }
                Err(_) if damage == Damage::Zeros => out.resize(start + room, 0),
                Err(e) => return Err(e),
            }
        }
        out.resize(size, 0);
        Ok(Some(out))
    }

    fn page(&self, page: PageRef, section: &Section, budget: &mut usize) -> Result<Vec<u8>> {
        const WHAT: &str = "section page";
        let at = *self.pages.get(&page.number).ok_or(Error::Invalid("section page number"))?;
        let from = usize::try_from(at).map_err(|_| Error::Truncated(WHAT))?;
        let end = from.checked_add(32).ok_or(Error::Truncated(WHAT))?;
        let raw = self.data.get(from..end).ok_or(Error::Truncated(WHAT))?;
        // Each word is masked with the page's own address (its low 32 bits).
        let mask = (0x4164_536B ^ at as u32).to_le_bytes();
        let mut head: Vec<u8> = raw.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect();
        let (kind, length) = (le_u32(&head, 0)?, le_u32(&head, 8)? as usize);
        let (head_sum, data_sum) = (le_u32(&head, 24)?, le_u32(&head, 28)?);
        if kind != DATA_PAGE {
            return Err(Error::Invalid(WHAT));
        }
        if let Some(own) = head.get_mut(24..28) {
            own.fill(0);
        }
        if checksum(data_sum, &head) != head_sum {
            return Err(Error::Checksum("a section page header"));
        }
        let body = self.data.get(end..end.checked_add(length).ok_or(Error::Truncated(WHAT))?).ok_or(Error::Truncated(WHAT))?;
        *budget = budget.checked_sub(length).ok_or(Error::TooLarge(WHAT))?;
        if checksum(0, body) != data_sum {
            return Err(Error::Checksum("a section page"));
        }
        if section.compressed { lz::decompress(body, section.page_size) } else { Ok(body.to_vec()) }
    }
}

/// Read one of the two maps, each a compressed page of its own.
fn system_page(data: &[u8], at: u64, kind: u32) -> Result<Vec<u8>> {
    const WHAT: &str = "a system page";
    let at = usize::try_from(at).map_err(|_| Error::Truncated(WHAT))?;
    let body_at = at.checked_add(20).ok_or(Error::Truncated(WHAT))?;
    let mut head = data.get(at..body_at).ok_or(Error::Truncated(WHAT))?.to_vec();
    let (size, length, stored) = (le_u32(&head, 4)? as usize, le_u32(&head, 8)? as usize, le_u32(&head, 16)?);
    if le_u32(&head, 0)? != kind {
        return Err(Error::Invalid(WHAT));
    }
    let body = data.get(body_at..body_at.checked_add(length).ok_or(Error::Truncated(WHAT))?).ok_or(Error::Truncated(WHAT))?;
    if let Some(own) = head.get_mut(16..20) {
        own.fill(0);
    }
    if checksum(checksum(0, &head), body) != stored {
        return Err(Error::Checksum(WHAT));
    }
    if size > MAX_PAGE {
        return Err(Error::TooLarge(WHAT));
    }
    lz::decompress(body, size)
}

fn read_page_map(map: &[u8]) -> Result<BTreeMap<u32, u64>> {
    let mut pages = BTreeMap::new();
    let (mut at, mut address) = (0usize, FIRST_PAGE);
    while at + 8 <= map.len() {
        let (number, size) = (le_u32(map, at)?, le_u32(map, at + 4)?);
        // A negative number is a gap, with four more words.
        if number & 0x8000_0000 != 0 {
            at += 16;
        } else {
            pages.insert(number, address);
        }
        at += 8;
        address = address.checked_add(u64::from(size)).ok_or(Error::Invalid("page map"))?;
    }
    Ok(pages)
}

fn read_section_map(map: &[u8]) -> Result<BTreeMap<String, Section>> {
    let count = le_u32(map, 0)?;
    let mut sections = BTreeMap::new();
    let mut at = 20usize;
    // Every section takes 96 bytes, so the map's own size ends the loop.
    for _ in 0..count {
        let size = le_u64(map, at)?;
        let (pages, page_size) = (le_u32(map, at + 8)?, le_u32(map, at + 12)? as usize);
        let (compressed, encrypted) = (le_u32(map, at + 20)? == 2, le_u32(map, at + 28)? == 1);
        let name = map.get(at + 32..at + 96).ok_or(Error::Truncated("section map"))?;
        let name: String = name.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect();
        if page_size > MAX_PAGE {
            return Err(Error::TooLarge("section page"));
        }
        at += 96;
        let mut list = Vec::new();
        for _ in 0..pages {
            list.push(PageRef { number: le_u32(map, at)?, start: le_u64(map, at + 8)? });
            at += 16;
        }
        sections.insert(name, Section { size, page_size, compressed, encrypted, pages: list });
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_is_masked_with_the_published_sequence() {
        // Two parts of the sequence the specification prints.
        let key = decrypt(&[0; HEADER_LEN]);
        assert_eq!(key[..8], [0x29, 0x23, 0xBE, 0x84, 0xE1, 0x6C, 0xD6, 0xAE]);
        assert_eq!(key[88..92], [0x6B, 0xC4, 0x30, 0xB7]);
    }

    #[test]
    fn gaps_take_room_in_the_page_map() {
        let words = [1u32, 0x40, 0xFFFF_FFFF, 0x20, 0, 0, 0, 0, 2, 0x60];
        let map: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(read_page_map(&map).unwrap(), BTreeMap::from([(1, 0x100), (2, 0x160)]));
    }

    /// `data` compressed as one run of literals.
    fn literal(data: &[u8]) -> Vec<u8> {
        // Runs count from four; those over 18 add 255 for every zero byte, then the last byte.
        let mut out = Vec::new();
        match data.len() - 3 {
            n @ 1..=15 => out.push(n as u8),
            n => {
                out.push(0);
                out.extend(vec![0; (n - 16) / 255]);
                out.push(((n - 16) % 255 + 1) as u8);
            }
        }
        out.extend_from_slice(data);
        out.push(0x11);
        out
    }

    fn system(kind: u32, words: &[u32]) -> Vec<u8> {
        let plain: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let body = literal(&plain);
        let mut head: Vec<u8> = [kind, plain.len() as u32, body.len() as u32, 2, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        let sum = checksum(checksum(0, &head), &body);
        head[16..20].copy_from_slice(&sum.to_le_bytes());
        head.extend(body);
        head
    }

    /// A file with one data page, `body`, and these two maps, all with good checksums. The data
    /// page is number 1, the section map 2.
    fn file(body: &[u8], section_map: &[u32], page_map: impl Fn(u32, u32) -> Vec<u32>) -> Vec<u8> {
        let mut out = vec![0u8; FIRST_PAGE as usize];
        let mut head = [DATA_PAGE, 0, body.len() as u32, 0, 0, 0, 0, checksum(0, body)];
        let bytes = |h: &[u32; 8]| h.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        head[6] = checksum(head[7], &bytes(&head));
        out.extend(bytes(&head.map(|w| w ^ 0x4164_536B ^ FIRST_PAGE as u32)));
        out.extend(body);
        let sections = system(SECTION_MAP, section_map);
        let map_at = out.len() + sections.len();
        let first = (out.len() - FIRST_PAGE as usize) as u32;
        let pages = system(PAGE_MAP, &page_map(first, sections.len() as u32));
        out.extend(sections);
        out.extend(pages);
        let mut head = vec![0u8; HEADER_LEN];
        head[..11].copy_from_slice(b"AcFssFcAJMB");
        head[0x54..0x5C].copy_from_slice(&(map_at as u64 - FIRST_PAGE).to_le_bytes());
        head[0x5C..0x60].copy_from_slice(&2u32.to_le_bytes());
        let sum = crc32(&head);
        head[0x68..0x6C].copy_from_slice(&sum.to_le_bytes());
        // The mask is its own inverse.
        out[HEADER_AT..HEADER_AT + HEADER_LEN].copy_from_slice(&decrypt(&head));
        out
    }

    /// A section map with one section, `S`, whose pages are `(number, start)`.
    fn section_map(size: u32, page_size: u32, pages: &[(u32, u32)]) -> Vec<u32> {
        let mut words = vec![1, 2, page_size, 0, 1, size, 0, pages.len() as u32, page_size, 1, 2, 1, 0];
        words.push(u32::from(b'S'));
        words.extend([0; 15]);
        for (number, start) in pages {
            words.extend([*number, 0, *start, 0]);
        }
        words
    }

    fn maps(first: u32, second: u32) -> Vec<u32> {
        vec![1, first, 2, second]
    }

    #[test]
    fn a_section_is_put_together_from_its_pages() {
        let file = file(&literal(b"section data"), &section_map(40, 32, &[(1, 0)]), maps);
        let pages = Pages::parse(&file).unwrap();
        let mut want = b"section data".to_vec();
        want.resize(40, 0);
        assert_eq!(pages.section("S", Damage::Fail).unwrap(), Some(want));
        assert_eq!(pages.section("other", Damage::Fail).unwrap(), None);
    }

    #[test]
    fn hostile_maps_with_good_checksums_are_bounded() {
        let body = literal(&[7; 64]);
        let read = |map: &[u32], damage| {
            let file = file(&body, map, maps);
            Pages::parse(&file).and_then(|p| p.section("S", damage))
        };
        // Far more than the file could hold.
        assert_eq!(read(&section_map(u32::MAX, 64, &[(1, 0)]), Damage::Zeros), Err(Error::TooLarge("section")));
        // Out of order, past the end, and the same page over and over.
        assert!(read(&section_map(128, 64, &[(1, 64), (1, 0)]), Damage::Zeros).is_err());
        assert!(read(&section_map(64, 64, &[(1, 64)]), Damage::Zeros).is_err());
        let again: Vec<(u32, u32)> = (0..200).map(|i| (1, i * 64)).collect();
        assert_eq!(read(&section_map(200 * 64, 64, &again), Damage::Fail), Err(Error::TooLarge("section page")));
        // More pages than the map lists, and a page the file does not have.
        let mut short = section_map(64, 64, &[(1, 0)]);
        short[7] = u32::MAX;
        assert!(read(&short, Damage::Zeros).is_err());
        assert!(read(&section_map(64, 64, &[(9, 0)]), Damage::Fail).is_err());
        // Any words at all: an error, or no more than the file could hold.
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..20_000 {
            let mut map = section_map(256, 64, &[(1, 0), (1, 64), (1, 128)]);
            let mut words = maps(100, 200);
            for _ in 0..1 + next() % 4 {
                let value = [0, 1, 64, 0x7FFF_FFFF, 0x8000_0000, u32::MAX, next() as u32, next() as u32 % 512][next() as usize % 8];
                let (i, j) = (next() as usize % map.len(), next() as usize % words.len());
                if next() % 4 == 0 { words[j] = value } else { map[i] = value }
            }
            let file = file(&body, &map, |a, b| if words == maps(100, 200) { maps(a, b) } else { words.clone() });
            if let Ok(pages) = Pages::parse(&file)
                && let Ok(Some(out)) = pages.section("S", Damage::Zeros)
            {
                assert!(out.len() <= file.len() * MAX_RATIO);
            }
        }
    }
}
