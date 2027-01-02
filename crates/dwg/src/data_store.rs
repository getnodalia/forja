// SPDX-License-Identifier: MIT OR Apache-2.0
//! R2013+ AcDb:AcDsPrototype_1b (Open Design specification, chapter 24).
//! Only the active segment and data indexes have authority. There may be
//! stale copies of the same handles and payloads elsewhere in the section.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{Error, Result};

const INVALID: Error = Error::Invalid("modeler store");
const HEADER: usize = 48;
const MAX_ENTRIES: usize = 1 << 18;

fn bytes(data: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    data.get(at..at.checked_add(n).ok_or(INVALID)?).ok_or(INVALID)
}

fn word(data: &[u8], at: usize) -> Result<usize> {
    let v = u32::from_le_bytes(bytes(data, at, 4)?.try_into().map_err(|_| INVALID)?);
    usize::try_from(v).map_err(|_| INVALID)
}

fn wide(data: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(bytes(data, at, 8)?.try_into().map_err(|_| INVALID)?))
}

fn entries(data: &[u8], at: usize, count: usize) -> Result<&[u8]> {
    if count > MAX_ENTRIES {
        return Err(Error::TooLarge("modeler index"));
    }
    bytes(data, at, count * 12)
}

fn segment<'a>(data: &'a [u8], at: usize, kind: &[u8]) -> Result<&'a [u8]> {
    let head = bytes(data, at, HEADER)?;
    let size = word(head, 16)?;
    if !head.starts_with(b"\xac\xd5") || bytes(head, 2, 6)? != kind || size == 0 || !size.is_multiple_of(64) {
        return Err(INVALID);
    }
    bytes(data, at, size)
}

struct Index<'a> {
    data: &'a [u8],
    slots: &'a [u8],
}

impl<'a> Index<'a> {
    fn new(data: &'a [u8]) -> Result<Self> {
        if !data.starts_with(b"jard") || wide(data, 52)? != data.len() as u64 {
            return Err(INVALID);
        }
        let offset = usize::try_from(wide(data, 24)?).map_err(|_| INVALID)?;
        let seg = segment(data, offset, b"segidx")?;
        let slots = entries(seg, HEADER, word(data, 32)?)?;
        Ok(Self { data, slots })
    }

    fn get(&self, id: usize, kind: &[u8]) -> Result<&'a [u8]> {
        let slot = bytes(self.slots, id.checked_mul(12).ok_or(INVALID)?, 12)?;
        let offset = usize::try_from(wide(slot, 0)?).map_err(|_| INVALID)?;
        let seg = segment(self.data, offset, kind)?;
        if word(seg, 8)? != id || seg.len() != word(slot, 8)? {
            return Err(INVALID);
        }
        Ok(seg)
    }
}

// Each verified descriptor has a 64-bit entity handle and a local
// offset relative to the object data area, separate from the headers.
fn record(seg: &[u8], offset: usize) -> Result<(u64, usize, &[u8])> {
    let start = word(seg, 36)?.checked_mul(16).ok_or(INVALID)?;
    let headers = seg.get(HEADER..start).ok_or(INVALID)?;
    let desc = bytes(headers, offset, 20)?;
    if !offset.is_multiple_of(20) || word(desc, 0)? != 20 || word(desc, 4)? != 1 {
        return Err(INVALID);
    }
    let handle = wide(desc, 8)?;
    let pos = start.checked_add(word(desc, 16)?).ok_or(INVALID)?;
    let data = seg.get(pos..).ok_or(INVALID)?;
    let n = word(data, 0)?;
    if n > 0x40000 {
        return Err(Error::TooLarge("external modeler blob"));
    }
    Ok((handle, pos, bytes(data, 4, n)?))
}

pub(crate) fn read(data: &[u8], mut owners: BTreeSet<u64>) -> Result<BTreeMap<u64, Vec<u8>>> {
    let index = Index::new(data)?;
    let dir = index.get(word(data, 40)?, b"datidx")?;
    let mut bodies = BTreeMap::new();
    let mut budget = data.len();
    let mut ranges = Vec::new();
    for row in entries(dir, HEADER + 8, word(dir, HEADER)?)?.as_chunks::<12>().0 {
        let id = word(row, 0)?;
        if id == 0 {
            continue;
        }
        let schema = word(row, 8)?;
        let (handle, pos, body) = record(index.get(id, b"_data_")?, word(row, 4)?)?;
        // record() already checked the complete length in this segment.
        ranges.push((id, pos, pos + 4 + body.len()));
        if schema == 0 && body.starts_with(b"\x89PNG\r\n\x1a\n") {
            continue; // Cached thumbnails are independent of geometry.
        }
        if schema != 5 || handle == 0 || !owners.remove(&handle) {
            return Err(INVALID);
        }
        if !(body.starts_with(b"ACIS BinaryFile") || body.starts_with(b"ASM BinaryFile4"))
            || !body.ends_with(b"\x11\x0e\x03End\x0e\x02of\x0e\x03ASM\x0d\x04data")
        {
            return Err(INVALID);
        }
        budget = budget.checked_sub(body.len()).ok_or(INVALID)?;
        bodies.insert(handle, body.to_vec());
    }
    ranges.sort_unstable();
    for pair in ranges.windows(2) {
        if let [(left, _, end), (right, start, _)] = pair
            && left == right
            && end > start
        {
            return Err(INVALID);
        }
    }
    if !owners.is_empty() {
        return Err(Error::Invalid("missing modeler body"));
    }
    Ok(bodies)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &mut [u8], i: usize, n: u32) {
        v[i..i + 4].copy_from_slice(&n.to_le_bytes());
    }

    fn sample() -> (Vec<u8>, Vec<u8>) {
        let mut v = vec![0; 640];
        v[..4].copy_from_slice(b"jard");
        set(&mut v, 24, 128);
        set(&mut v, 32, 4);
        set(&mut v, 40, 2);
        set(&mut v, 52, 640);
        for (i, kind) in [b"segidx", b"datidx", b"_data_"].iter().enumerate() {
            let id = i + 1;
            let at = id * 128;
            let len = if id == 3 { 256 } else { 128 };
            v[at..at + 2].copy_from_slice(b"\xac\xd5");
            v[at + 2..at + 8].copy_from_slice(*kind);
            set(&mut v, at + 8, id as u32);
            set(&mut v, at + 16, len);
            set(&mut v, 176 + 12 * id, at as u32);
            set(&mut v, 184 + 12 * id, len);
        }
        set(&mut v, 304, 1);
        set(&mut v, 312, 3);
        set(&mut v, 320, 5);
        set(&mut v, 420, 6);
        set(&mut v, 432, 20);
        set(&mut v, 436, 1);
        set(&mut v, 440, 42);
        let body = b"ACIS BinaryFile\x00\xff\x11\x0e\x03End\x0e\x02of\x0e\x03ASM\x0d\x04data";
        set(&mut v, 480, body.len() as u32);
        v[484..484 + body.len()].copy_from_slice(body);
        (v, body.to_vec())
    }

    #[test]
    fn only_indexed_records_belong_to_entities() {
        let (mut v, body) = sample();
        v.copy_within(432..452, 452);
        set(&mut v, 460, 43);
        assert_eq!(read(&v, [42].into()).unwrap(), [(42, body)].into());
        assert!(read(&v, [43].into()).is_err());
        assert!(read(&v, [42, 43].into()).is_err());
        set(&mut v, 304, 2);
        v.copy_within(312..324, 324);
        assert!(read(&v, [42].into()).is_err());
        set(&mut v, 328, 20);
        assert!(read(&v, [42, 43].into()).is_err()); // overlapping bodies
    }

    #[test]
    fn invalid_directories_descriptors_and_bodies_defer() {
        let (v, body) = sample();
        for n in 0..v.len() {
            assert!(read(&v[..n], [42].into()).is_err());
        }
        for (at, value) in [
            (24, u32::MAX),
            (32, u32::MAX),
            (40, u32::MAX),
            (212, 640),
            (220, 64),
            (304, u32::MAX),
            (312, 0),
            (316, 1),
            (320, 6),
            (420, u32::MAX),
            (432, 19),
            (436, 0),
            (440, 0),
            (448, u32::MAX),
            (480, u32::MAX),
            (480, 200),
            (484, 0),
            (480 + body.len(), 0),
        ] {
            let mut bad = v.clone();
            set(&mut bad, at, value);
            assert!(read(&bad, [42].into()).is_err(), "offset {at}");
        }
    }
}
