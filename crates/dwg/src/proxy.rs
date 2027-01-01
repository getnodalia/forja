// SPDX-License-Identifier: MIT OR Apache-2.0
//! Proxy objects and entities (specification, 20.4.90), and the objects of applications built on
//! AutoCAD, which a program without the application keeps the same way: their data as it is, bit
//! by bit, and the handles they refer to.

use crate::bits::Bits;
use crate::entity::Common;
use crate::error::{Error, Result};
use crate::file::Class;
use crate::object::{Decoded, Handles, Header, read_common};
use crate::objects::{Object, ObjectData, XValue};
use crate::records::Record;
use crate::version::Version;
use crate::xdata;

/// A run of bits kept as it was, first bit most significant, the last byte padded with zeros.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packed {
    /// How many bits.
    pub bits: u32,
    /// The bytes that hold them.
    pub bytes: Vec<u8>,
}

/// What a proxy keeps of the object it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    /// The class of the object it stands for.
    pub class: u32,
    /// The format of its data: the version number, and the maintenance version from bit 16. `None`
    /// for the file's own: the object is stored as itself, not as a proxy.
    pub format: Option<u32>,
    /// True when the data came from a DXF file.
    pub from_dxf: bool,
    /// The object's data.
    pub data: Packed,
    /// Its texts, which 2007 and later keep apart.
    pub text: Packed,
    /// The objects it refers to: the kind of reference (the code of the handle) and the handle,
    /// zero for none.
    pub references: Vec<(u8, u64)>,
}

/// A proxy entity.
#[derive(Clone, Debug, PartialEq)]
pub struct ProxyEntity {
    /// The properties every entity has.
    pub common: Common,
    /// The pictures that stand for it, as the file has them.
    pub graphics: Vec<u8>,
    /// What it keeps of the object.
    pub proxy: Proxy,
}

/// The type codes of stored proxies.
const PROXY_ENTITY: u16 = 498;
const PROXY_OBJECT: u16 = 499;

/// Families of classes of applications built on AutoCAD (architecture, building services, civil
/// and mechanical engineering): a program without the application has them as proxies.
const FAMILIES: &[&str] = &["AEC_", "AECB_", "AECC_", "AECS_", "ABST_DISP", "ACAM", "ACIM", "ACGREF", "ACRF", "AC_AM_", "AM_", "AMDT", "AMG", "ACM"];

/// The same for single classes.
const CLASSES: &[&str] =
    &["ACCMCONTEXT", "AMCONTEXTMGR", "AMIMASTER", "AecDbPropertySet", "BINRECORD", "CAMSSTRUCTBTNSTATE", "MAPIAMMOUDLE", "STDPART2D"];

/// Objects of the mechanical toolset of which nothing but the class is read.
const BARE: &[(&str, &str)] = &[("ACMECOMMANDHISTORY", "AcMeCommandHistory"), ("ACMESCOPE", "AcMeScope"), ("ACMESTATEMGR", "AcMeStateMgr")];

fn of_an_application(name: &str) -> bool {
    // The other `ACME` classes are not known.
    CLASSES.contains(&name) || (!name.starts_with("ACME") && FAMILIES.iter().any(|f| name.starts_with(f)))
}

/// The object as a proxy or a bare record, when it is one of these; `None` for any other.
pub(crate) fn decode<'a>(class: Option<&Class>, bits: &mut Bits<'a>, body: &'a [u8], h: &Header) -> Result<Option<Decoded>> {
    let stored = matches!(h.code, PROXY_ENTITY | PROXY_OBJECT);
    let name = class.map_or("", |c| c.dxf_name.as_str());
    let bare = BARE.iter().find(|(kind, _)| *kind == name);
    if !stored && bare.is_none() && !of_an_application(name) {
        return Ok(None);
    }
    let entity = h.code == PROXY_ENTITY || (!stored && class.is_some_and(|c| c.is_entity));
    if entity {
        let graphics = graphics(bits.clone())?;
        let (common, mut handles) = read_common(bits, body, h)?;
        let proxy = read(class, stored, bits, &mut handles)?;
        return Ok(Some(Decoded::Entity(crate::entity::Entity::Proxy(Box::new(ProxyEntity { common, graphics, proxy })))));
    }
    let xdata = xdata::read(bits)?;
    let reactors = crate::object::reactor_count(bits)?;
    let has_dictionary = crate::object::has_dictionary(bits)?;
    let mut handles = Handles::of(bits, body, h)?;
    let owner = handles.next()?;
    let reactors = handles.some(reactors)?;
    let dictionary = if has_dictionary { handles.next()? } else { None };
    let data = match bare {
        Some((kind, marker)) => ObjectData::Record(Record { kind, groups: vec![(100, XValue::Text((*marker).to_string()))] }),
        None => ObjectData::Proxy(Box::new(read(class, stored, bits, &mut handles)?)),
    };
    Ok(Some(Decoded::Object(Object { handle: h.handle, owner, reactors, dictionary, xdata, data })))
}

/// The pictures an entity keeps of itself, which come right after its extended data.
fn graphics(mut bits: Bits<'_>) -> Result<Vec<u8>> {
    xdata::read(&mut bits)?;
    if !bits.bit()? {
        return Ok(Vec::new());
    }
    let n = if bits.since(Version::R2010) { bits.bll()? } else { u64::from(bits.rl()?) };
    bits.bytes(usize::try_from(n).map_err(|_| Error::TooLarge("entity picture"))?)
}

/// What is left of the object: a stored proxy says what it stands for first.
fn read(class: Option<&Class>, stored: bool, bits: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<Proxy> {
    let mut proxy = Proxy {
        class: class.map_or(0, |c| u32::from(c.number)),
        format: None,
        from_dxf: false,
        data: Packed::default(),
        text: Packed::default(),
        references: Vec::new(),
    };
    if stored {
        proxy.class = bits.bl()?;
        proxy.format = Some(if bits.since(Version::R2018) {
            let version = bits.bl()?;
            (version & 0xFFFF) | (bits.bl()? << 16)
        } else {
            bits.bl()?
        });
        proxy.from_dxf = bits.bit()?;
        // From 2007 on, the class is named ahead of the texts (AutoCAD writes `cn:` and its C++
        // name, the bridge its DXF name): that is the file's, not the object's. The
        // specification does not say so; the counts of a proxy's DXF leave it out.
        if bits.since(Version::R2007) {
            bits.string()?;
        }
    }
    (proxy.data, proxy.text) = bits.rest()?;
    proxy.references = handles.rest();
    Ok(proxy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crc::{SECTION_SEED, crc16};
    use crate::file::ObjectRef;
    use crate::object::{Format, decode as object};

    /// Bits written most significant first, as objects have them.
    #[derive(Default)]
    struct Written(Vec<bool>);

    impl Written {
        fn bits(&mut self, value: u64, n: u32) {
            self.0.extend((0..n).rev().map(|i| value >> i & 1 == 1));
        }
        fn byte(&mut self, b: u8) {
            self.bits(u64::from(b), 8);
        }
        /// BS and BL as a single byte.
        fn small(&mut self, v: u8) {
            self.bits(1, 2);
            self.byte(v);
        }
        /// BS as two bytes.
        fn short(&mut self, v: u16) {
            self.bits(0, 2);
            v.to_le_bytes().into_iter().for_each(|b| self.byte(b));
        }
        fn handle(&mut self, code: u8, v: u8) {
            self.bits(u64::from(code), 4);
            self.bits(1, 4);
            self.byte(v);
        }
        fn bytes(&self) -> Vec<u8> {
            self.0.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, x)| b | u8::from(*x) << (7 - i))).collect()
        }
    }

    /// A 2000 object 0x20 of a type, owned by 0xC and referring to 0x21, with `own` as its data.
    fn written(code: u16, own: &[u8]) -> Vec<u8> {
        object_with(code, own, None)
    }

    /// The same, as 2007 writes it when there are texts.
    fn object_with(code: u16, own: &[u8], texts: Option<&[&str]>) -> Vec<u8> {
        let mut data = Written::default();
        // Extended data: none. Reactors: none.
        data.bits(2, 2);
        data.bits(2, 2);
        if texts.is_some() {
            // No extension dictionary.
            data.bits(1, 1);
        }
        own.iter().for_each(|b| data.byte(*b));
        if let Some(texts) = texts {
            // The texts, then their length in bits and the bit that says they are there.
            let start = data.0.len();
            for t in texts {
                data.small(u8::try_from(t.len()).unwrap());
                t.encode_utf16().flat_map(u16::to_le_bytes).for_each(|b| data.byte(b));
            }
            let size = u16::try_from(data.0.len() - start).unwrap();
            size.to_le_bytes().into_iter().for_each(|b| data.byte(b));
            data.bits(1, 1);
        }
        let mut start = Written::default();
        start.short(code);
        // The size in bits of all that comes before the handles, this field and the handle too.
        let size = u32::try_from(start.0.len() + 32 + 16 + data.0.len()).unwrap();
        size.to_le_bytes().into_iter().for_each(|b| start.byte(b));
        start.handle(0, 0x20);
        start.0.extend(data.0);
        // Owner, extension dictionary, one reference.
        start.handle(4, 0xC);
        if texts.is_none() {
            start.handle(3, 0);
        }
        start.handle(5, 0x21);
        let body = start.bytes();
        let mut all = u16::try_from(body.len()).unwrap().to_le_bytes().to_vec();
        all.extend(&body);
        all.extend(crc16(&all, SECTION_SEED).to_le_bytes());
        all
    }

    fn read_as(name: &str, code: u16, bytes: &[u8]) -> Result<Decoded> {
        read_in(Version::R2000, name, code, bytes)
    }

    fn read_in(version: Version, name: &str, code: u16, bytes: &[u8]) -> Result<Decoded> {
        let class = Class {
            number: 500,
            proxy_flags: 0,
            application: String::new(),
            cpp_name: String::new(),
            dxf_name: name.into(),
            instances: 1,
            missing: false,
            is_entity: false,
        };
        let classes: &[Class] = if code == 500 { std::slice::from_ref(&class) } else { &[] };
        object(bytes, ObjectRef { handle: 0x20, offset: 0 }, classes, Format { version, codepage: 30 })
    }

    fn data_of(d: Decoded) -> ObjectData {
        let Decoded::Object(o) = d else { panic!("{d:?}") };
        assert_eq!((o.handle, o.owner), (0x20, Some(0xC)));
        o.data
    }

    #[test]
    fn an_object_of_an_application_is_kept_bit_by_bit() {
        let bytes = written(500, &[0xDE, 0xAD]);
        let ObjectData::Proxy(p) = data_of(read_as("AEC_WALL_STYLE", 500, &bytes).unwrap()) else { panic!() };
        assert_eq!((p.class, p.format, p.data.bits, p.data.bytes), (500, None, 16, vec![0xDE, 0xAD]));
        assert_eq!(p.references, [(5, 0x21)]);
    }

    #[test]
    fn a_stored_proxy_says_what_it_stands_for() {
        // Class 501, format 23, not from DXF, then one byte of data.
        let mut own = Written::default();
        own.small(0xF5);
        own.small(23);
        own.bits(0, 1);
        own.byte(0x5A);
        // What pads it to whole bytes, three zeros, is then part of the data.
        let bytes = written(PROXY_OBJECT, &own.bytes());
        let ObjectData::Proxy(p) = data_of(read_as("", PROXY_OBJECT, &bytes).unwrap()) else { panic!() };
        assert_eq!((p.class, p.format, p.from_dxf), (0xF5, Some(23), false));
        assert_eq!((p.data.bits, p.data.bytes), (11, vec![0x5A, 0]));
    }

    #[test]
    fn the_class_name_ahead_of_the_texts_is_not_part_of_them() {
        let mut own = Written::default();
        own.small(0xF5);
        own.small(27);
        own.bits(0, 1);
        let text = |texts: &[&str]| {
            let bytes = object_with(PROXY_OBJECT, &own.bytes(), Some(texts));
            let ObjectData::Proxy(p) = data_of(read_in(Version::R2007, "", PROXY_OBJECT, &bytes).unwrap()) else { panic!() };
            assert_eq!(p.references, [(5, 0x21)]);
            p.text.bits
        };
        // Ten bits of length and sixteen for each letter.
        assert_eq!(text(&["cn:AcDbX"]), 0);
        assert_eq!(text(&["cn:AcDbX", "ab"]), 42);
    }

    #[test]
    fn the_three_records_of_the_mechanical_toolset_are_only_their_class() {
        let bytes = written(500, &[1, 2, 3]);
        let ObjectData::Record(r) = data_of(read_as("ACMESCOPE", 500, &bytes).unwrap()) else { panic!() };
        assert_eq!((r.kind, r.groups), ("ACMESCOPE", vec![(100, XValue::Text("AcMeScope".into()))]));
        // Another class with the same prefix is not known, and stays unread.
        assert_eq!(read_as("ACMEOTHER", 500, &bytes).unwrap(), Decoded::Skipped(500));
    }

    #[test]
    fn a_damaged_proxy_is_an_error_not_a_panic() {
        let bytes = written(PROXY_OBJECT, &[0x40, 0x7D, 0x50, 0x2B, 0x40]);
        for end in 0..bytes.len() {
            let mut cut = bytes[..end].to_vec();
            assert!(read_as("", PROXY_OBJECT, &cut).is_err());
            // And with a checksum that fits, whatever is left.
            if let Some(size) = end.checked_sub(2) {
                cut.splice(..2, u16::try_from(size).unwrap().to_le_bytes());
                cut.extend(crc16(&cut, SECTION_SEED).to_le_bytes());
                let _ = read_as("", PROXY_OBJECT, &cut);
                let _ = read_as("AEC_WALL_STYLE", 500, &cut);
            }
        }
        for at in 2..bytes.len() - 2 {
            let mut flipped = bytes[..bytes.len() - 2].to_vec();
            flipped[at] ^= 0xFF;
            flipped.extend(crc16(&flipped, SECTION_SEED).to_le_bytes());
            let _ = read_as("", PROXY_OBJECT, &flipped);
        }
    }
}
