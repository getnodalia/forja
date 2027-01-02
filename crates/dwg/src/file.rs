// SPDX-License-Identifier: MIT OR Apache-2.0
//! The file containers: the 2000 format's (`AC1015`), with its section locators, and what is in
//! the sections of every version: the header variables, the classes and the object map. How later
//! versions keep their sections is in [`crate::pages`] and, for 2007, [`crate::pages21`].

use crate::bits::Bits;
use crate::crc::{SECTION_SEED, crc16};
use crate::error::{Error, Result};
use crate::pages::{Damage, Pages};
use crate::pages21;
use crate::version::Version;

use std::borrow::Cow;

/// The 16 bytes that end the file header.
const HEADER_END_SENTINEL: [u8; 16] = [0x95, 0xA0, 0x4E, 0x28, 0x99, 0x82, 0x1A, 0xE5, 0x5E, 0x41, 0xE0, 0x5F, 0x9D, 0x3A, 0x4D, 0x00];
/// Start and end sentinels of the header-variables section.
const VARS_START: [u8; 16] = [0xCF, 0x7B, 0x1F, 0x23, 0xFD, 0xDE, 0x38, 0xA9, 0x5F, 0x7C, 0x68, 0xB8, 0x4E, 0x6D, 0x33, 0x5F];
const VARS_END: [u8; 16] = [0x30, 0x84, 0xE0, 0xDC, 0x02, 0x21, 0xC7, 0x56, 0xA0, 0x83, 0x97, 0x47, 0xB1, 0x92, 0xCC, 0xA0];
/// Start and end sentinels of the class section.
const CLASSES_START: [u8; 16] = [0x8D, 0xA1, 0xC4, 0xB8, 0xC4, 0xA9, 0xF8, 0xC5, 0xC0, 0xDC, 0xF4, 0x5F, 0xE7, 0xCF, 0xB6, 0x8A];
const CLASSES_END: [u8; 16] = [0x72, 0x5E, 0x3B, 0x47, 0x3B, 0x56, 0x07, 0x3A, 0x3F, 0x23, 0x0B, 0xA0, 0x18, 0x30, 0x49, 0x75];

/// Most section locators a file header may declare.
const MAX_LOCATORS: usize = 16;
/// Most objects one drawing may hold (the object map is bounded by the file size too).
pub const MAX_OBJECTS: usize = 8_000_000;
/// Largest class table.
const MAX_CLASSES: usize = 100_000;

/// Which part of the file a locator points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    /// The header variables.
    Header,
    /// The class definitions.
    Classes,
    /// The object map (handle → file offset).
    ObjectMap,
    /// Anything else, by record number.
    Other(u8),
}

/// One entry of the file header's section table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locator {
    /// What the section holds.
    pub kind: SectionKind,
    /// Where it starts.
    pub offset: usize,
    /// How long it is.
    pub size: usize,
}

/// A class defined by the file (custom entities and objects use class numbers from 500).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    /// The class number objects refer to.
    pub number: u16,
    /// The proxy flags.
    pub proxy_flags: u16,
    /// The application that defines it.
    pub application: String,
    /// The C++ class name.
    pub cpp_name: String,
    /// The DXF record name.
    pub dxf_name: String,
    /// How many objects of the class the file has (0 in files before 2004, which don't say).
    pub instances: u32,
    /// True when the program that wrote the file did not have the class's application.
    pub missing: bool,
    /// True when the class is an entity (item class id 0x1F2), false for an object (0x1F3).
    pub is_entity: bool,
}

/// Where an object starts, by handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectRef {
    /// The object's handle.
    pub handle: u64,
    /// Byte offset of the object in the file.
    pub offset: usize,
}

/// The parsed container of a 2000-format file.
#[derive(Clone, Debug)]
pub struct Container {
    /// The code page number from the header.
    pub codepage: u16,
    /// The section table.
    pub sections: Vec<Locator>,
    /// The class definitions.
    pub classes: Vec<Class>,
    /// Where the header variables are: the bytes between the section's size and its checksum.
    pub variables: std::ops::Range<usize>,
    /// The measurement system ($MEASUREMENT: 0 imperial, 1 metric), when the file says it.
    pub measurement: Option<u16>,
    /// Every object in the drawing, in the order the map lists them.
    pub objects: Vec<ObjectRef>,
}

/// The document's properties. Those it does not have are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Title.
    pub title: String,
    /// Subject.
    pub subject: String,
    /// Author.
    pub author: String,
    /// Key words.
    pub keywords: String,
    /// Comments.
    pub comments: String,
    /// Who saved it last.
    pub last_saved_by: String,
    /// Revision number.
    pub revision: String,
    /// What the relative links in the drawing are relative to.
    pub hyperlink_base: String,
    /// Properties of the person's own: names and values.
    pub custom: Vec<(String, String)>,
}

/// What a drawing's file holds, whichever version its container is of: everything
/// [`crate::read_contents`] needs.
#[derive(Clone, Debug)]
pub struct Contents<'a> {
    /// The version of the format.
    pub version: Version,
    /// The code page number from the header.
    pub codepage: u16,
    /// The maintenance version of the program that wrote the file.
    pub maintenance: u8,
    /// The class definitions.
    pub classes: Vec<Class>,
    /// The header variables, between the section's size and its checksum.
    pub variables: Cow<'a, [u8]>,
    /// The measurement system ($MEASUREMENT: 0 imperial, 1 metric), when the file says it.
    pub measurement: Option<u16>,
    /// What the document's properties say, from 2004 on.
    pub summary: Summary,
    /// Every object in the drawing, in the order the map lists them.
    pub objects: Vec<ObjectRef>,
    /// What the objects' offsets are in.
    pub data: Cow<'a, [u8]>,
}

/// The sections of a file since 2004.
enum Sections<'a> {
    R2007(pages21::Pages<'a>),
    Later(Pages<'a>),
}

impl Sections<'_> {
    fn section(&self, name: &str, damage: Damage) -> Result<Option<Vec<u8>>> {
        match self {
            Sections::R2007(p) => p.section(name, damage),
            Sections::Later(p) => p.section(name, damage),
        }
    }
}

impl<'a> Contents<'a> {
    /// Take the container of a DWG file apart.
    pub fn parse(data: &'a [u8]) -> Result<Contents<'a>> {
        Ok(Self::with_pages(data)?.0)
    }

    // Retain the section index until we know if a solid requests the data store.
    pub(crate) fn with_pages(data: &'a [u8]) -> Result<(Self, Option<Pages<'a>>)> {
        let code = crate::version(data).ok_or(Error::NotDwg)?;
        let version = Version::from_code(code).ok_or_else(|| Error::UnsupportedVersion(code.to_string()))?;
        let maintenance = data.get(0x0B).copied().unwrap_or(0);
        if version == Version::R2000 {
            let c = Container::parse(data)?;
            let variables = data.get(c.variables).ok_or(Error::Truncated("header variables"))?;
            return Ok((
                Contents {
                    version,
                    codepage: c.codepage,
                    maintenance,
                    classes: c.classes,
                    variables: Cow::Borrowed(variables),
                    measurement: c.measurement,
                    summary: Summary::default(),
                    objects: c.objects,
                    data: Cow::Borrowed(data),
                },
                None,
            ));
        }
        let codepage = le_u16(data, 0x13)?;
        // From 2010 on the sizes of two sections take a second long, except in the first files.
        let long_sizes = version >= Version::R2018 || (version >= Version::R2010 && data.get(0x0B).is_some_and(|v| *v > 3));
        let pages = if version == Version::R2007 { Sections::R2007(pages21::Pages::parse(data)?) } else { Sections::Later(Pages::parse(data)?) };
        let need = |name: &str, what: &'static str| pages.section(name, Damage::Fail)?.ok_or(Error::Invalid(what));
        let section = need("AcDb:Header", "no header variables section")?;
        let variables = check_sized(&section, long_sizes, &VARS_START, &VARS_END, "header variables")?.to_vec();
        let section = need("AcDb:Classes", "no class section")?;
        let classes = read_classes(check_sized(&section, long_sizes, &CLASSES_START, &CLASSES_END, "class section")?, version)?;
        let map = need("AcDb:Handles", "no object map")?;
        let objects = read_object_map(&map, 0)?;
        // An object on a damaged page fails by itself: its checksum is not right.
        let objects_data = pages.section("AcDb:AcDbObjects", Damage::Zeros)?.ok_or(Error::Invalid("no objects section"))?;
        let measurement = pages.section("AcDb:Template", Damage::Fail).ok().flatten().and_then(|s| template_measurement(&s, version).ok());
        let summary =
            pages.section("AcDb:SummaryInfo", Damage::Fail).ok().flatten().and_then(|s| read_summary(&s, version, codepage).ok()).unwrap_or_default();
        let contents = Contents {
            version,
            codepage,
            maintenance,
            classes,
            variables: Cow::Owned(variables),
            measurement,
            summary,
            objects,
            data: Cow::Owned(objects_data),
        };
        let later = match pages {
            Sections::Later(p) if version >= Version::R2013 => Some(p),
            _ => None,
        };
        Ok((contents, later))
    }
}

fn le_u32(data: &[u8], at: usize) -> Result<u32> {
    let b = data.get(at..at.checked_add(4).ok_or(Error::Invalid("offset"))?).ok_or(Error::Truncated("a header field"))?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn le_u16(data: &[u8], at: usize) -> Result<u16> {
    let b = data.get(at..at.checked_add(2).ok_or(Error::Invalid("offset"))?).ok_or(Error::Truncated("a header field"))?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

/// The slice `data[offset..offset+size]`, or an error saying which section is outside the file.
fn slice<'a>(data: &'a [u8], offset: usize, size: usize, what: &'static str) -> Result<&'a [u8]> {
    let end = offset.checked_add(size).ok_or(Error::Invalid(what))?;
    data.get(offset..end).ok_or(Error::Truncated(what))
}

impl Container {
    /// Parse the header, class section and object map of a 2000-format file.
    pub fn parse(data: &[u8]) -> Result<Container> {
        let codepage = le_u16(data, 0x13)?;
        let count = le_u32(data, 0x15)? as usize;
        if count > MAX_LOCATORS {
            return Err(Error::TooLarge("section table"));
        }
        let mut sections = Vec::with_capacity(count);
        let mut p = 0x19usize;
        for _ in 0..count {
            let number = *data.get(p).ok_or(Error::Truncated("a section locator"))?;
            let offset = le_u32(data, p + 1)? as usize;
            let size = le_u32(data, p + 5)? as usize;
            let kind = match number {
                0 => SectionKind::Header,
                1 => SectionKind::Classes,
                2 => SectionKind::ObjectMap,
                n => SectionKind::Other(n),
            };
            sections.push(Locator { kind, offset, size });
            p += 9;
        }
        // The header checksum is seeded with 0 and folded with a value that depends on how many
        // locators there are (published for 3 to 6).
        let stored = le_u16(data, p)?;
        let sum = crc16(data.get(..p).ok_or(Error::Truncated("the file header"))?, 0);
        let fold = match count {
            3 => 0xA598,
            4 => 0x8101,
            5 => 0x3CC4,
            6 => 0x8461,
            _ => return Err(Error::Invalid("unexpected section count")),
        };
        if sum ^ fold != stored {
            return Err(Error::Checksum("the file header"));
        }
        if data.get(p + 2..p + 18) != Some(&HEADER_END_SENTINEL[..]) {
            return Err(Error::Invalid("file header sentinel"));
        }
        let find = |kind: SectionKind| sections.iter().find(|s| s.kind == kind).copied();
        let vars = find(SectionKind::Header).ok_or(Error::Invalid("no header variables section"))?;
        let vars_len =
            check_sized(slice(data, vars.offset, vars.size, "header variables")?, false, &VARS_START, &VARS_END, "header variables")?.len();
        let variables = vars.offset + 20..vars.offset + 20 + vars_len;
        let classes_loc = find(SectionKind::Classes).ok_or(Error::Invalid("no class section"))?;
        let section = slice(data, classes_loc.offset, classes_loc.size, "class section")?;
        let classes = read_classes(check_sized(section, false, &CLASSES_START, &CLASSES_END, "class section")?, Version::R2000)?;
        let map = find(SectionKind::ObjectMap).ok_or(Error::Invalid("no object map"))?;
        let objects = read_object_map(data, map.offset)?;
        let measurement = find(SectionKind::Other(4)).and_then(|s| read_measurement(data, s).ok());
        Ok(Container { codepage, sections, classes, variables, measurement, objects })
    }
}

/// Check a section that is `start sentinel, RL size, data, CRC, end sentinel`: both sentinels and
/// the checksum. With `long_size` a second long follows the size. Returns the data between the size
/// and the checksum.
fn check_sized<'a>(whole: &'a [u8], long_size: bool, start: &[u8; 16], end: &[u8; 16], what: &'static str) -> Result<&'a [u8]> {
    if whole.get(..16) != Some(&start[..]) {
        return Err(Error::Invalid(what));
    }
    let size = le_u32(whole, 16)? as usize;
    let from = if long_size { 24 } else { 20 };
    let crc_at = size.checked_add(from).ok_or(Error::Invalid(what))?;
    let body = whole.get(from..crc_at).ok_or(Error::Truncated(what))?;
    let stored = le_u16(whole, crc_at)?;
    // The checksum covers the size field and the data.
    if crc16(whole.get(16..crc_at).ok_or(Error::Truncated(what))?, SECTION_SEED) != stored {
        return Err(Error::Checksum(what));
    }
    if whole.get(crc_at + 2..crc_at + 18) != Some(&end[..]) {
        return Err(Error::Invalid(what));
    }
    Ok(body)
}

/// The measurement system, after the template's description and its length in bytes
/// (specification, chapter 22).
fn read_measurement(data: &[u8], loc: Locator) -> Result<u16> {
    template_measurement(slice(data, loc.offset, loc.size, "template section")?, Version::R2000)
}

fn template_measurement(section: &[u8], version: Version) -> Result<u16> {
    let size = if version >= Version::R2007 { 2 } else { 1 };
    le_u16(section, 2 + usize::from(le_u16(section, 0)?) * size)
}

/// The document's properties (specification, 13): texts with their length, which counts the zero
/// that ends them.
fn read_summary(section: &[u8], version: Version, codepage: u16) -> Result<Summary> {
    let mut bits = Bits::new(section).with_version(version);
    let text = |bits: &mut Bits<'_>| {
        let n = usize::from(bits.rs()?);
        let text = if version >= Version::R2007 { bits.wide(n)? } else { crate::codepage::decode(&bits.bytes(n)?, codepage) };
        Ok::<_, Error>(text.trim_end_matches('\0').to_string())
    };
    let mut s = Summary {
        title: text(&mut bits)?,
        subject: text(&mut bits)?,
        author: text(&mut bits)?,
        keywords: text(&mut bits)?,
        comments: text(&mut bits)?,
        last_saved_by: text(&mut bits)?,
        revision: text(&mut bits)?,
        hyperlink_base: text(&mut bits)?,
        custom: Vec::new(),
    };
    bits.skip_bytes(24)?; // editing time, and when it was created and changed
    for _ in 0..bits.rs()? {
        s.custom.push((text(&mut bits)?, text(&mut bits)?));
    }
    Ok(s)
}

fn lossy(b: Vec<u8>) -> String {
    String::from_utf8_lossy(&b).into_owned()
}

/// The classes, from the data of their section.
fn read_classes(body: &[u8], version: Version) -> Result<Vec<Class>> {
    let mut bits = Bits::new(body).with_version(version);
    if version >= Version::R2007 {
        let size = bits.rl()? as usize;
        bits.split_strings(size)?;
    }
    if version >= Version::R2004 {
        bits.bs()?; // the highest class number
        bits.rc()?;
        bits.rc()?;
        bits.bit()?;
    }
    let text = |bits: &mut Bits<'_>| if version >= Version::R2007 { bits.string() } else { Ok(lossy(bits.text()?)) };
    let mut classes = Vec::new();
    // Each class takes well over a byte, so the body size bounds the loop too.
    while bits.remaining() >= 16 && classes.len() < MAX_CLASSES {
        let number = bits.bs()?;
        let proxy_flags = bits.bs()?;
        let application = text(&mut bits)?;
        let cpp_name = text(&mut bits)?;
        let dxf_name = text(&mut bits)?;
        let missing = bits.bit()?;
        let item = bits.bs()?;
        let mut instances = 0;
        if version >= Version::R2004 {
            instances = bits.bl()?;
            // The versions that made them and two unknown.
            bits.bl()?;
            bits.bl()?;
            bits.bl()?;
            bits.bl()?;
        }
        classes.push(Class { number, proxy_flags, application, cpp_name, dxf_name, instances, missing, is_entity: item == 0x1F2 });
    }
    Ok(classes)
}

/// The object map that starts at `at`.
fn read_object_map(data: &[u8], mut at: usize) -> Result<Vec<ObjectRef>> {
    let mut out = Vec::new();
    loop {
        let head = data.get(at..at.checked_add(2).ok_or(Error::Invalid("object map"))?).ok_or(Error::Truncated("object map"))?;
        let size = usize::from(u16::from_be_bytes([head[0], head[1]]));
        if size == 2 {
            return Ok(out); // The last page holds only its size and checksum.
        }
        if !(2..=2040).contains(&size) {
            return Err(Error::Invalid("object map page size"));
        }
        let page = slice(data, at, size, "object map page")?;
        let stored = slice(data, at + size, 2, "object map checksum")?;
        if crc16(page, SECTION_SEED) != u16::from_be_bytes([stored[0], stored[1]]) {
            return Err(Error::Checksum("object map page"));
        }
        let mut bits = Bits::new(page.get(2..).ok_or(Error::Truncated("object map"))?);
        // Handles and offsets are running sums within a page; each page starts again from zero.
        let (mut handle, mut offset) = (0i64, 0i64);
        while bits.remaining() >= 16 {
            let dh = bits.mc_unsigned()?;
            let dl = bits.mc_signed()?;
            handle = handle.checked_add(i64::try_from(dh).map_err(|_| Error::Invalid("handle step"))?).ok_or(Error::Invalid("handle"))?;
            offset = offset.checked_add(dl).ok_or(Error::Invalid("offset"))?;
            if out.len() >= MAX_OBJECTS {
                return Err(Error::TooLarge("object map"));
            }
            out.push(ObjectRef {
                handle: u64::try_from(handle).map_err(|_| Error::Invalid("negative handle"))?,
                offset: usize::try_from(offset).map_err(|_| Error::Invalid("negative object offset"))?,
            });
        }
        at = at.checked_add(size + 2).ok_or(Error::Invalid("object map"))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurement_comes_after_the_template_description() {
        let read = |section: &[u8]| {
            let data = [b"head", section, b"\x07\x00"].concat();
            read_measurement(&data, Locator { kind: SectionKind::Other(4), offset: 4, size: section.len() })
        };
        assert_eq!(read(b"\x00\x00\x01\x00"), Ok(1));
        assert_eq!(read(b"\x05\x00Plano\x01\x00"), Ok(1));
        assert_eq!(read(b"\x02\x00ab\x00\x00"), Ok(0));
        // A length past the end of the section, whatever comes after it.
        assert!(read(b"\x04\x00\x01\x00").is_err());
        assert!(read(b"\xFF\xFF\x01\x00").is_err());
        assert!(read(b"\x00").is_err());
        // The description has two bytes a character from 2007 on.
        let wide = b"\x02\x00a\x00b\x00\x01\x00";
        assert_eq!(template_measurement(wide, Version::R2007), Ok(1));
        assert_eq!(template_measurement(wide, Version::R2004), Ok(0x62));
    }

    #[test]
    fn the_summary_has_the_properties_of_the_document() {
        let words = ["Title", "", "Author", "", "Notes", "", "", "https://example.com", "Client", "Nodalia"];
        for version in [Version::R2004, Version::R2013] {
            let text = |s: &str| {
                let n = u16::try_from(s.len() + 1).unwrap().to_le_bytes();
                let zero = format!("{s}\0");
                let wide: Vec<u8> = zero.encode_utf16().flat_map(u16::to_le_bytes).collect();
                [&n[..], if version >= Version::R2007 { &wide } else { zero.as_bytes() }].concat()
            };
            let mut section: Vec<u8> = words[..8].iter().flat_map(|w| text(w)).collect();
            section.extend([0; 24]);
            section.extend([1, 0]);
            section.extend(words[8..].iter().flat_map(|w| text(w)));
            let s = read_summary(&section, version, 30).unwrap();
            assert_eq!((s.title.as_str(), s.author.as_str(), s.comments.as_str()), ("Title", "Author", "Notes"));
            assert_eq!(s.hyperlink_base, "https://example.com");
            assert_eq!(s.custom, [("Client".to_string(), "Nodalia".to_string())]);
            for end in 0..section.len() {
                assert!(read_summary(&section[..end], version, 30).is_err(), "{end}");
            }
        }
    }
}
