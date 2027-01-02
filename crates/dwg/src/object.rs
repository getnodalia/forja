// SPDX-License-Identifier: MIT OR Apache-2.0
//! Objects: the frame every object has, the type table, the data and handles
//! common to all entities and to all table records, and which decoder reads which type. The
//! entities themselves are in [`crate::entity`], the table records in [`crate::table`].

use crate::bits::Bits;
use crate::crc::{SECTION_SEED, crc16};
use crate::error::{Error, Result};
use crate::file::{Class, ObjectRef};
use crate::objects::{Object, Table};
use crate::version::Version;
use crate::xdata::{self, XData};

pub use crate::entity::*;
pub use crate::table::*;

/// Largest object body accepted, in bytes.
const MAX_OBJECT_BYTES: usize = 1 << 26;
/// Most extended-data blocks or reactors one object may declare.
const MAX_LISTED: u32 = 1 << 20;

/// The DXF-style name of a fixed object type code, if the format defines one.
pub fn type_name(code: u16) -> Option<&'static str> {
    Some(match code {
        1 => "TEXT",
        2 => "ATTRIB",
        3 => "ATTDEF",
        4 => "BLOCK",
        5 => "ENDBLK",
        6 => "SEQEND",
        7 => "INSERT",
        8 => "MINSERT",
        10 => "VERTEX_2D",
        11 => "VERTEX_3D",
        12 => "VERTEX_MESH",
        13 => "VERTEX_PFACE",
        14 => "VERTEX_PFACE_FACE",
        15 => "POLYLINE_2D",
        16 => "POLYLINE_3D",
        17 => "ARC",
        18 => "CIRCLE",
        19 => "LINE",
        20 => "DIMENSION_ORDINATE",
        21 => "DIMENSION_LINEAR",
        22 => "DIMENSION_ALIGNED",
        23 => "DIMENSION_ANG_3PT",
        24 => "DIMENSION_ANG_2LN",
        25 => "DIMENSION_RADIUS",
        26 => "DIMENSION_DIAMETER",
        27 => "POINT",
        28 => "3DFACE",
        29 => "POLYLINE_PFACE",
        30 => "POLYLINE_MESH",
        31 => "SOLID",
        32 => "TRACE",
        33 => "SHAPE",
        34 => "VIEWPORT",
        35 => "ELLIPSE",
        36 => "SPLINE",
        37 => "REGION",
        38 => "3DSOLID",
        39 => "BODY",
        40 => "RAY",
        41 => "XLINE",
        42 => "DICTIONARY",
        44 => "MTEXT",
        45 => "LEADER",
        46 => "TOLERANCE",
        47 => "MLINE",
        48 => "BLOCK_CONTROL",
        49 => "BLOCK_HEADER",
        50 => "LAYER_CONTROL",
        51 => "LAYER",
        52 => "STYLE_CONTROL",
        53 => "STYLE",
        56 => "LTYPE_CONTROL",
        57 => "LTYPE",
        60 => "VIEW_CONTROL",
        61 => "VIEW",
        62 => "UCS_CONTROL",
        63 => "UCS",
        64 => "VPORT_CONTROL",
        65 => "VPORT",
        66 => "APPID_CONTROL",
        67 => "APPID",
        68 => "DIMSTYLE_CONTROL",
        69 => "DIMSTYLE",
        70 => "VP_ENT_HDR_CONTROL",
        71 => "VP_ENT_HDR",
        72 => "GROUP",
        73 => "MLINESTYLE",
        74 => "OLE2FRAME",
        76 => "LONG_TRANSACTION",
        77 => "LWPOLYLINE",
        78 => "HATCH",
        79 => "XRECORD",
        80 => "ACDBPLACEHOLDER",
        81 => "VBA_PROJECT",
        82 => "LAYOUT",
        _ => return None,
    })
}

/// True for the fixed type codes that are entities (drawn things) rather than table records or
/// other objects.
pub fn is_entity_code(code: u16) -> bool {
    matches!(code, 1..=8 | 10..=41 | 43..=47 | 77 | 78)
}

/// An object's header: who it is and what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The object's handle.
    pub handle: u64,
    /// The type code (fixed codes below 500, class numbers from 500).
    pub code: u16,
    /// Where the object's data ends and its handle stream begins, in bits from the start of the
    /// object body.
    pub data_bits: usize,
}

/// An object's bytes with its checksum verified, and how many bits of handles they end with when
/// the frame says so (2010 and later).
pub fn body(data: &[u8], at: ObjectRef, version: Version) -> Result<(&[u8], Option<u64>)> {
    let mut head = Bits::new(data.get(at.offset..).ok_or(Error::Truncated("an object"))?);
    let size = usize::try_from(head.ms()?).map_err(|_| Error::TooLarge("object"))?;
    if size > MAX_OBJECT_BYTES {
        return Err(Error::TooLarge("object"));
    }
    let handle_bits = if version >= Version::R2010 { Some(head.mc_unsigned()?) } else { None };
    let start = at.offset + head.pos() / 8;
    let end = start.checked_add(size).ok_or(Error::Invalid("object size"))?;
    let body = data.get(start..end).ok_or(Error::Truncated("an object"))?;
    let stored = data.get(end..end + 2).ok_or(Error::Truncated("an object checksum"))?;
    if crc16(data.get(at.offset..end).ok_or(Error::Truncated("an object"))?, SECTION_SEED) != u16::from_le_bytes([stored[0], stored[1]]) {
        return Err(Error::Checksum("an object"));
    }
    Ok((body, handle_bits))
}

/// Read an object's header from its body, leaving the reader at its data with the texts set apart
/// when the version has them so.
pub fn header(body: &[u8], handle_bits: Option<u64>, expected: u64, format: Format) -> Result<(Header, Bits<'_>)> {
    const SIZE: Error = Error::Invalid("object data size");
    let mut bits = Bits::new(body).with_codepage(format.codepage).with_version(format.version);
    let code = bits.object_type()?;
    let all = body.len().saturating_mul(8);
    let data_bits = match handle_bits {
        Some(n) => usize::try_from(n).ok().and_then(|n| all.checked_sub(n)).ok_or(SIZE)?,
        None => bits.rl()? as usize,
    };
    let (_, handle) = bits.handle()?;
    if handle != expected {
        return Err(Error::Invalid("object handle does not match the object map"));
    }
    if data_bits > all || data_bits < bits.pos() {
        return Err(SIZE);
    }
    Ok((Header { handle, code, data_bits }, bits))
}

/// How a file writes its objects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    /// The version of the format.
    pub version: Version,
    /// The code page of its text, before 2007.
    pub codepage: u16,
}

/// What reading one object gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Decoded {
    /// A supported entity.
    Entity(Entity),
    /// A binary modeler envelope, kept separate until DXF conversion is supported.
    BinaryModeler(Box<BinaryModeler>),
    /// A part of another entity: a polyline's vertex or an insert's attribute.
    Part(Part),
    /// An entity that only marks the start or end of something (BLOCK, ENDBLK, SEQEND).
    Marker(u16, Box<Common>, Option<String>),
    /// A layer table entry.
    Layer(Layer),
    /// A block table entry.
    Block(Block),
    /// A line type table entry.
    Linetype(Linetype),
    /// A text style table entry.
    TextStyle(TextStyle),
    /// A dimension style table entry.
    DimStyle(DimStyle),
    /// A registered application's name.
    AppId(AppId),
    /// A viewport configuration tile.
    Vport(Vport),
    /// A named view.
    View(View),
    /// A named coordinate system.
    Ucs(Ucs),
    /// An object that is neither drawn nor in a table.
    Object(Object),
    /// A symbol table: the order of its records.
    Table(Table),
    /// An entity or object this reader does not decode yet (its type code).
    Skipped(u16),
}

/// Resolve a handle read from the handle stream against the owning object's handle.
fn resolve(code: u8, value: u64, own: u64) -> u64 {
    match code {
        6 => own.wrapping_add(1),
        8 => own.wrapping_sub(1),
        0xA => own.wrapping_add(value),
        0xC => own.wrapping_sub(value),
        _ => value,
    }
}

/// The handles that follow an object's data.
pub(crate) struct Handles<'a> {
    bits: Bits<'a>,
    own: u64,
}

impl<'a> Handles<'a> {
    /// The handles that follow the data `bits` reads.
    pub(crate) fn of(bits: &Bits<'a>, body: &'a [u8], h: &Header) -> Result<Handles<'a>> {
        let mut stream = Bits::new(body).with_version(bits.version());
        stream.seek(h.data_bits)?;
        Ok(Handles { bits: stream, own: h.handle })
    }

    /// No handles.
    #[cfg(test)]
    pub(crate) fn none() -> Handles<'static> {
        Handles { bits: Bits::new(&[]), own: 0 }
    }

    /// The next handle, resolved against the object; `None` for a null one.
    pub(crate) fn next(&mut self) -> Result<Option<u64>> {
        let (code, value) = self.bits.handle()?;
        Ok(Some(resolve(code, value, self.own)).filter(|h| *h != 0))
    }

    /// Only the bits that pad the last byte may remain.
    pub(crate) fn at_end(&self) -> bool {
        self.bits.remaining() < 8
    }

    /// Every handle left, each with the code that says what kind of reference it is.
    pub(crate) fn rest(&mut self) -> Vec<(u8, u64)> {
        // Each takes at least a byte, and what follows the last is less than one.
        std::iter::from_fn(|| (self.bits.remaining() >= 8).then(|| self.bits.handle().ok()).flatten())
            .map(|(code, value)| (code, resolve(code, value, self.own)))
            .collect()
    }

    /// The next handle, or `None` when it is null or the stream ends early.
    pub(crate) fn optional(&mut self) -> Option<u64> {
        self.next().ok().flatten()
    }

    /// The next `n` handles that are not null.
    pub(crate) fn some(&mut self, n: u32) -> Result<Vec<u64>> {
        Ok(self.list(usize::try_from(n).unwrap_or(usize::MAX))?.into_iter().flatten().collect())
    }

    /// The next `n` handles. Each takes at least a byte, so a lying count fails first.
    pub(crate) fn list(&mut self, n: usize) -> Result<Vec<Option<u64>>> {
        let n = self.bits.count(u32::try_from(n).unwrap_or(u32::MAX), 8, "handle list")?;
        (0..n).map(|_| self.next()).collect()
    }
}

pub(crate) fn reactor_count(bits: &mut Bits<'_>) -> Result<u32> {
    let reactors = bits.bl()?;
    if reactors > MAX_LISTED {
        return Err(Error::TooLarge("reactor list"));
    }
    Ok(reactors)
}

/// What every object says about itself after its reactors: true when it has an extension
/// dictionary. The 2000 format always gives the dictionary's handle, null when there is none.
pub(crate) fn has_dictionary(bits: &mut Bits<'_>) -> Result<bool> {
    Ok(storage_flags(bits)?.0)
}

fn storage_flags(bits: &mut Bits<'_>) -> Result<(bool, bool)> {
    let missing = bits.since(Version::R2004) && bits.bit()?;
    let stored = bits.since(Version::R2013) && bits.bit()?;
    Ok((!missing, stored))
}

/// Read the data every entity starts with and the handles its handle stream starts with. `bits`
/// is just after the object handle and ends at the entity's own fields; the handles returned are
/// at those that belong to the entity itself.
///
/// The handle stream runs: owner (only when the entity is not in model or paper space), reactors,
/// the extended dictionary, the previous and next entity (2000 only, unless the entity has no
/// links), the colour's record, then the layer, and the line type, material, plot style and visual
/// styles that are set explicitly.
pub(crate) fn read_common<'a>(bits: &mut Bits<'a>, body: &'a [u8], h: &Header) -> Result<(Common, Handles<'a>)> {
    let (common, handles, _) = common_with_storage(bits, body, h)?;
    Ok((common, handles))
}

fn common_with_storage<'a>(bits: &mut Bits<'a>, body: &'a [u8], h: &Header) -> Result<(Common, Handles<'a>, bool)> {
    let xdata = xdata::read(bits)?;
    if bits.bit()? {
        // A cached picture of the entity: skip its bytes.
        let n = if bits.since(Version::R2010) { bits.bll()? } else { u64::from(bits.rl()?) };
        bits.skip_bytes(usize::try_from(n).map_err(|_| Error::TooLarge("entity picture"))?)?;
    }
    let mut handles = Handles::of(bits, body, h)?;
    let (common, stored) = read_common_from_mode(bits, &mut handles, xdata)?;
    Ok((common, handles, stored))
}

/// The part of the common data from the entity's mode on, which an attribute's own MTEXT has too.
pub(crate) fn read_common_from_mode(bits: &mut Bits<'_>, handles: &mut Handles<'_>, xdata: Vec<XData>) -> Result<(Common, bool)> {
    let handle = handles.own;
    let entmode = bits.bb()?;
    let reactors = reactor_count(bits)?;
    let (has_dictionary, stored) = storage_flags(bits)?;
    let no_links = !bits.since(Version::R2004) && bits.bit()?;
    let color = entity_color(bits)?;
    let ltype_scale = bits.bd()?;
    let ltype_flags = bits.bb()?;
    let plot_flags = bits.bb()?;
    let (mut material, mut shadows) = (false, 0);
    let mut visual_styles = 0;
    if bits.since(Version::R2007) {
        material = bits.bb()? == 3;
        shadows = bits.rc()?;
    }
    if bits.since(Version::R2010) {
        for _ in 0..3 {
            visual_styles += u32::from(bits.bit()?);
        }
    }
    let invisible = bits.bs()? & 1 == 1;
    let lineweight = bits.rc()?;

    let owner = if entmode == 0 { handles.next()? } else { None };
    let reactors = handles.some(reactors)?;
    let dictionary = if has_dictionary { handles.next()? } else { None };
    // Later versions list a block's entities in the block, and [`crate::read`] fills these in.
    let (previous, next) = match (bits.since(Version::R2004), no_links) {
        (true, _) => (None, None),
        (false, true) => (handle.checked_sub(1), handle.checked_add(1)),
        (false, false) => (handles.next()?, handles.next()?),
    };
    let color_record = if color.record { handles.next()? } else { None };
    let layer = handles.next()?;
    let linetype = match ltype_flags {
        0 => EntityLinetype::ByLayer,
        1 => EntityLinetype::ByBlock,
        2 => EntityLinetype::Continuous,
        _ => handles.next()?.map_or(EntityLinetype::ByLayer, EntityLinetype::Record),
    };
    let material = if material { handles.next()? } else { None };
    let plot_style = match plot_flags {
        0 => PlotStyle::ByLayer,
        1 => PlotStyle::ByBlock,
        2 => PlotStyle::Default,
        _ => handles.next()?.map_or(PlotStyle::Default, PlotStyle::Record),
    };
    handles.some(visual_styles)?;
    let common = Common {
        handle,
        layer,
        owner,
        paper_space: entmode == 1,
        color: color.index,
        true_color: color.rgb,
        color_record,
        transparency: color.transparency,
        linetype,
        ltype_scale,
        invisible,
        lineweight,
        plot_style,
        material,
        shadows,
        reactors,
        previous,
        next,
        dictionary,
        xdata,
    };
    Ok((common, stored))
}

/// An entity's colour.
struct EntityColor {
    index: u16,
    rgb: Option<u32>,
    transparency: Option<u32>,
    /// It comes from a colour book: its record's handle is with the others.
    record: bool,
}

/// An entity's colour (ENC): the index with flags in the high bits that say what follows.
fn entity_color(bits: &mut Bits<'_>) -> Result<EntityColor> {
    let v = bits.bs()?;
    if !bits.since(Version::R2004) {
        return Ok(EntityColor { index: v, rgb: None, transparency: None, record: false });
    }
    let record = v & 0x4000 != 0;
    // A colour from a book is only its record's handle.
    let rgb = if v & 0x8000 != 0 && !record { Some(bits.bl()? & 0xFF_FFFF) } else { None };
    let transparency = if v & 0x2000 != 0 { Some(bits.bl()?) } else { None };
    Ok(EntityColor { index: v & 0x1FFF, rgb, transparency, record })
}

/// What ties a table record to the rest of the drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// Handle of the table it is in.
    pub owner: Option<u64>,
    /// Handles of the objects to tell when it changes.
    pub reactors: Vec<u64>,
    /// Handle of its extension dictionary.
    pub dictionary: Option<u64>,
    /// Its extended data.
    pub xdata: Vec<XData>,
}

/// What every table record starts with.
pub(crate) struct Record<'a> {
    /// The record's handle.
    pub(crate) handle: u64,
    /// Its name.
    pub(crate) name: String,
    /// Its extended data.
    pub(crate) xdata: Vec<XData>,
    /// Handle of the table, the reactors and the extension dictionary.
    pub(crate) links: Links,
    /// The record's own handles: after the table, the reactors, the extended dictionary and the
    /// external reference's block.
    pub(crate) handles: Handles<'a>,
}

/// Read the data every table record starts with, leaving `bits` at the record's own fields.
fn read_record<'a>(bits: &mut Bits<'a>, body: &'a [u8], h: &Header) -> Result<Record<'a>> {
    let xdata = xdata::read(bits)?;
    let reactors = reactor_count(bits)?;
    let has_dictionary = has_dictionary(bits)?;
    let name = bits.string()?;
    // Whether something refers to the record, and which external reference it comes from. Later
    // versions only have the second.
    let flags = !bits.since(Version::R2007);
    if flags {
        bits.bit()?;
    }
    bits.bs()?;
    if flags {
        bits.bit()?;
    }
    let mut handles = Handles::of(bits, body, h)?;
    let (owner, reactors) = (handles.next()?, handles.some(reactors)?);
    let dictionary = if has_dictionary { handles.next()? } else { None };
    handles.next()?;
    let links = Links { owner, reactors, dictionary, xdata: xdata.clone() };
    Ok(Record { handle: h.handle, name, xdata, links, handles })
}

/// Decode one object. Types this reader does not know are reported as [`Decoded::Skipped`].
pub fn decode(data: &[u8], at: ObjectRef, classes: &[Class], format: Format) -> Result<Decoded> {
    decode_linked(data, at, classes, format).map(|(decoded, _)| decoded)
}

/// Links outside the DXF groups that need the drawing's object map.
pub(crate) enum Attachment {
    Symbol(Links),
    Template(u64),
    DeferredHistory(u64),
}

/// [`decode`], including links checked or stored at drawing scope.
pub(crate) fn decode_linked(data: &[u8], at: ObjectRef, classes: &[Class], format: Format) -> Result<(Decoded, Option<Attachment>)> {
    let (body, handle_bits) = body(data, at, format.version)?;
    let (h, mut bits) = header(body, handle_bits, at.handle, format)?;
    // Class numbers are given in order from 500.
    let class = h.code.checked_sub(500).and_then(|i| classes.get(usize::from(i))).filter(|c| c.number == h.code);
    let kind = class.map(|c| c.dxf_name.as_str()).or_else(|| type_name(h.code)).unwrap_or_default();
    if format.version >= Version::R2007 {
        bits.split_strings(h.data_bits)?;
    } else {
        bits.end_at(h.data_bits);
    }
    if let Some(found) = crate::proxy::decode(class, &mut bits, body, &h)? {
        return Ok((found, None));
    }
    decode_data(kind, &mut bits, body, &h)
}

/// Decode an object from its data, with the reader after its header.
fn decode_data<'a>(kind: &str, bits: &mut Bits<'a>, body: &'a [u8], h: &Header) -> Result<(Decoded, Option<Attachment>)> {
    match h.code {
        4..=6 => {
            let (common, _) = read_common(bits, body, h)?;
            // A BLOCK has its name after what every entity has.
            let name = (h.code == 4).then(|| bits.string().ok()).flatten().filter(|name| !name.is_empty());
            return Ok((Decoded::Marker(h.code, Box::new(common), name), None));
        }
        code if crate::objects::is_control(code) => {
            let (reactors, has_dictionary) = {
                xdata::read(bits)?;
                (reactor_count(bits)?, has_dictionary(bits)?)
            };
            let mut handles = Handles::of(bits, body, h)?;
            handles.next()?;
            handles.some(reactors)?;
            let dictionary = if has_dictionary { handles.next()? } else { None };
            let entries = crate::objects::control(code, bits, &mut handles)?;
            return Ok((Decoded::Table(Table { handle: h.handle, code, dictionary, entries }), None));
        }
        49 | 51 | 53 | 57 | 61 | 63 | 65 | 67 | 69 => {
            let mut r = read_record(bits, body, h)?;
            let links = std::mem::take(&mut r.links);
            return Ok((crate::table::read(h.code, r, &links, bits)?, Some(Attachment::Symbol(links))));
        }
        _ => {}
    }
    if crate::entity::is_part(h.code) {
        let (common, mut handles) = read_common(bits, body, h)?;
        let part = crate::entity::read_part(h.code, bits, common, &mut handles)?;
        return Ok((Decoded::Part(part), None));
    }
    let record = crate::records::kind(kind);
    if record.is_some() || crate::objects::is_read(kind) {
        let xdata = xdata::read(bits)?;
        let reactors = reactor_count(bits)?;
        let has_dictionary = has_dictionary(bits)?;
        let mut handles = Handles::of(bits, body, h)?;
        let owner = handles.next()?;
        let reactors = handles.some(reactors)?;
        let dictionary = if has_dictionary { handles.next()? } else { None };
        let mut attachment = None;
        let data = match record {
            Some(kind) => match crate::records::read(kind, bits, &mut handles) {
                Some((r, template)) => {
                    attachment = template.map(Attachment::Template);
                    crate::objects::ObjectData::Record(r)
                }
                None if kind == "ACSH_HISTORY_CLASS" => return Ok((Decoded::Skipped(h.code), owner.map(Attachment::DeferredHistory))),
                None => return Ok((Decoded::Skipped(h.code), None)),
            },
            None => crate::objects::read(kind, bits, &mut handles)?,
        };
        return Ok((Decoded::Object(Object { handle: h.handle, owner, reactors, dictionary, xdata, data }), attachment));
    }
    if matches!(h.code, 37..=39) {
        let (common, mut handles, stored) = common_with_storage(bits, body, h)?;
        if stored {
            let model = crate::entity::stored_modeler(h.code, bits, common, &mut handles);
            return Ok((model.map_or(Decoded::Skipped(h.code), Decoded::Entity), None));
        }
        if bits.since(Version::R2004) {
            let model = crate::entity::binary_modeler(h.code, bits, common, &mut handles);
            return Ok((model.map_or(Decoded::Skipped(h.code), |m| Decoded::BinaryModeler(Box::new(m))), None));
        }
        let entity = crate::entity::modeler(h.code, bits, common, &handles);
        return Ok((entity.map_or(Decoded::Skipped(h.code), Decoded::Entity), None));
    }
    if kind == "ACAD_TABLE" {
        let (common, mut handles) = read_common(bits, body, h)?;
        let entity = crate::records::table_entity(bits, &mut handles, common);
        return Ok((entity.map_or(Decoded::Skipped(h.code), Decoded::Entity), None));
    }
    if kind == "MULTILEADER" {
        let (common, mut handles) = read_common(bits, body, h)?;
        return Ok(match crate::records::multileader(bits, &mut handles) {
            Some(groups) => (Decoded::Entity(Entity::MultiLeader(Box::new(MultiLeader { common, groups }))), None),
            None => (Decoded::Skipped(h.code), None),
        });
    }
    if matches!(kind, "MESH" | "PDFUNDERLAY" | "DGNUNDERLAY") {
        let (common, mut handles) = read_common(bits, body, h)?;
        let entity = crate::entity::exchange(kind, bits, common, &mut handles);
        return Ok((entity.map_or(Decoded::Skipped(h.code), Decoded::Entity), None));
    }
    if !crate::entity::is_read(kind) {
        return Ok((Decoded::Skipped(h.code), None));
    }
    let (common, mut handles) = read_common(bits, body, h)?;
    Ok((Decoded::Entity(crate::entity::read(kind, bits, common, &mut handles)?), None))
}
