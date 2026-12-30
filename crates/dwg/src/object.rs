// SPDX-License-Identifier: MIT OR Apache-2.0
//! Objects of a 2000-format file: the frame every object has, the type table, the data and handles
//! common to all entities and to all table records, and which decoder reads which type. The
//! entities themselves are in [`crate::entity`], the table records in [`crate::table`].

use crate::bits::Bits;
use crate::crc::{SECTION_SEED, crc16};
use crate::error::{Error, Result};
use crate::file::{Class, ObjectRef};
use crate::objects::Object;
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

/// The bytes of an object, after the size and with the checksum verified.
pub fn body(data: &[u8], at: ObjectRef) -> Result<&[u8]> {
    let mut head = Bits::new(data.get(at.offset..).ok_or(Error::Truncated("an object"))?);
    let size = usize::try_from(head.ms()?).map_err(|_| Error::TooLarge("object"))?;
    if size > MAX_OBJECT_BYTES {
        return Err(Error::TooLarge("object"));
    }
    let start = at.offset + head.pos() / 8;
    let end = start.checked_add(size).ok_or(Error::Invalid("object size"))?;
    let body = data.get(start..end).ok_or(Error::Truncated("an object"))?;
    let stored = data.get(end..end + 2).ok_or(Error::Truncated("an object checksum"))?;
    if crc16(data.get(at.offset..end).ok_or(Error::Truncated("an object"))?, SECTION_SEED) != u16::from_le_bytes([stored[0], stored[1]]) {
        return Err(Error::Checksum("an object"));
    }
    Ok(body)
}

/// Read an object's header from its body.
pub fn header(body: &[u8], expected: u64, codepage: u16) -> Result<(Header, Bits<'_>)> {
    let mut bits = Bits::new(body).with_codepage(codepage);
    let code = bits.bs()?;
    let data_bits = bits.rl()? as usize;
    let (_, handle) = bits.handle()?;
    if handle != expected {
        return Err(Error::Invalid("object handle does not match the object map"));
    }
    if data_bits > body.len().saturating_mul(8) {
        return Err(Error::Invalid("object data size"));
    }
    Ok((Header { handle, code, data_bits }, bits))
}

/// What reading one object gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Decoded {
    /// A supported entity.
    Entity(Entity),
    /// A part of another entity: a polyline's vertex or an insert's attribute.
    Part(Part),
    /// An object that only marks the start or end of something (BLOCK, ENDBLK, SEQEND).
    Marker(u16),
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

impl Handles<'_> {
    /// The next handle, resolved against the object; `None` for a null one.
    pub(crate) fn next(&mut self) -> Result<Option<u64>> {
        let (code, value) = self.bits.handle()?;
        Ok(Some(resolve(code, value, self.own)).filter(|h| *h != 0))
    }

    /// The next handle, or `None` when it is null or the stream ends early.
    pub(crate) fn optional(&mut self) -> Option<u64> {
        self.next().ok().flatten()
    }

    fn skip(&mut self, n: u32) -> Result<()> {
        for _ in 0..n {
            self.bits.handle()?;
        }
        Ok(())
    }

    /// The next `n` handles. Each takes at least a byte, so a lying count fails first.
    pub(crate) fn list(&mut self, n: usize) -> Result<Vec<Option<u64>>> {
        let n = self.bits.count(u32::try_from(n).unwrap_or(u32::MAX), 8, "handle list")?;
        (0..n).map(|_| self.next()).collect()
    }
}

fn reactor_count(bits: &mut Bits<'_>) -> Result<u32> {
    let reactors = bits.bl()?;
    if reactors > MAX_LISTED {
        return Err(Error::TooLarge("reactor list"));
    }
    Ok(reactors)
}

/// Read the data every entity starts with and the handles its handle stream starts with. `bits`
/// is just after the object handle and ends at the entity's own fields; the handles returned are
/// at those that belong to the entity itself.
///
/// The handle stream runs: owner (only when the entity is not in model or paper space), reactors,
/// the extended dictionary, the previous and next entity (unless the entity has no links), then the
/// layer, and the line type and plot style when those are set explicitly.
fn read_common<'a>(bits: &mut Bits<'a>, h: &Header) -> Result<(Common, Handles<'a>)> {
    let xdata = xdata::read(bits)?;
    if bits.bit()? {
        // A cached picture of the entity: skip its bytes.
        let n = bits.rl()? as usize;
        bits.skip_bytes(n)?;
    }
    let entmode = bits.bb()?;
    let reactors = reactor_count(bits)?;
    let no_links = bits.bit()?;
    let color = bits.bs()?;
    let ltype_scale = bits.bd()?;
    let ltype_flags = bits.bb()?;
    let plot_flags = bits.bb()?;
    let invisible = bits.bs()? & 1 == 1;
    let lineweight = bits.rc()?;

    let mut stream = bits.clone();
    stream.seek(h.data_bits)?;
    let mut handles = Handles { bits: stream, own: h.handle };
    let owner = if entmode == 0 { handles.next()? } else { None };
    handles.skip(reactors)?;
    let dictionary = handles.next()?;
    let (previous, next) = if no_links { (h.handle.checked_sub(1), h.handle.checked_add(1)) } else { (handles.next()?, handles.next()?) };
    let layer = handles.next()?;
    let linetype = match ltype_flags {
        0 => EntityLinetype::ByLayer,
        1 => EntityLinetype::ByBlock,
        2 => EntityLinetype::Continuous,
        _ => handles.next()?.map_or(EntityLinetype::ByLayer, EntityLinetype::Record),
    };
    if plot_flags == 3 {
        handles.skip(1)?;
    }
    let common = Common {
        handle: h.handle,
        layer,
        owner,
        paper_space: entmode == 1,
        color,
        linetype,
        ltype_scale,
        invisible,
        lineweight,
        previous,
        next,
        dictionary,
        xdata,
    };
    Ok((common, handles))
}

/// What every table record starts with.
pub(crate) struct Record<'a> {
    /// The record's handle.
    pub(crate) handle: u64,
    /// Its name.
    pub(crate) name: String,
    /// Its extended data.
    pub(crate) xdata: Vec<XData>,
    /// Handle of its extension dictionary.
    pub(crate) dictionary: Option<u64>,
    /// The record's own handles: after the table, the reactors, the extended dictionary and the
    /// external reference's block.
    pub(crate) handles: Handles<'a>,
}

/// Read the data every table record starts with, leaving `bits` at the record's own fields.
fn read_record<'a>(bits: &mut Bits<'a>, h: &Header) -> Result<Record<'a>> {
    let xdata = xdata::read(bits)?;
    let reactors = reactor_count(bits)?;
    let name = bits.string()?;
    bits.bit()?; // the "64" flag: set when something refers to the record
    bits.bs()?; // external reference index
    bits.bit()?; // depends on an external reference
    let mut stream = bits.clone();
    stream.seek(h.data_bits)?;
    let mut handles = Handles { bits: stream, own: h.handle };
    handles.skip(reactors.saturating_add(1))?;
    let dictionary = handles.next()?;
    handles.skip(1)?;
    Ok(Record { handle: h.handle, name, xdata, dictionary, handles })
}

/// Decode one object. Types this reader does not know are reported as [`Decoded::Skipped`].
pub fn decode(data: &[u8], at: ObjectRef, classes: &[Class], codepage: u16) -> Result<Decoded> {
    let body = body(data, at)?;
    let (h, mut bits) = header(body, at.handle, codepage)?;
    // Class numbers are given in order from 500.
    let class = h.code.checked_sub(500).and_then(|i| classes.get(usize::from(i))).filter(|c| c.number == h.code);
    let kind = class.map(|c| c.dxf_name.as_str()).or_else(|| type_name(h.code)).unwrap_or_default();
    match h.code {
        4..=6 => return Ok(Decoded::Marker(h.code)),
        49 | 51 | 53 | 57 | 61 | 63 | 65 | 67 | 69 => {
            let r = read_record(&mut bits, &h)?;
            return crate::table::read(h.code, r, &mut bits);
        }
        _ => {}
    }
    if crate::entity::is_part(h.code) {
        let (common, mut handles) = read_common(&mut bits, &h)?;
        return crate::entity::read_part(h.code, &mut bits, common, &mut handles).map(Decoded::Part);
    }
    if crate::objects::is_read(kind) {
        let xdata = xdata::read(&mut bits)?;
        let reactors = reactor_count(&mut bits)?;
        let mut stream = bits.clone();
        stream.seek(h.data_bits)?;
        let mut handles = Handles { bits: stream, own: h.handle };
        let owner = handles.next()?;
        handles.skip(reactors)?;
        let dictionary = handles.next()?;
        let data = crate::objects::read(kind, &mut bits, &mut handles)?;
        return Ok(Decoded::Object(Object { handle: h.handle, owner, dictionary, xdata, data }));
    }
    if !crate::entity::is_read(kind) {
        return Ok(Decoded::Skipped(h.code));
    }
    let (common, mut handles) = read_common(&mut bits, &h)?;
    crate::entity::read(kind, &mut bits, common, &mut handles).map(Decoded::Entity)
}
