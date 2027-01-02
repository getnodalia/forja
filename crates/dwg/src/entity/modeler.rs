// SPDX-License-Identifier: MIT OR Apache-2.0
//! Text and inline binary modeler data (Open Design specification, 20.4.41).
//! Preserve the payload without evaluating geometry or running history.

use super::{Common, Entity};
use crate::bits::Bits;
use crate::error::{Error, Result};
use crate::object::{Handles, type_name};
use crate::version::Version;

const UNSUPPORTED: Error = Error::Invalid("unsupported modeler data");
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINES: usize = 65_536;
const MAX_BLOCKS: usize = 4096;

pub(super) fn read(f: &mut Bits<'_>) -> Result<String> {
    // Nonempty, the observed second flag, version one. Later files can
    // have a binary body, a history reference or a separate data store.
    if f.since(Version::R2004) || f.bit()? || !f.bit()? || f.bs()? != 1 {
        return Err(UNSUPPORTED);
    }
    let text = blocks(f)?;
    display(f)?;
    Ok(text)
}

// A display point, no stored wires or silhouettes and no second body.
fn display(f: &mut Bits<'_>) -> Result<[f64; 3]> {
    if !f.bit()? || !f.bit()? {
        return Err(UNSUPPORTED);
    }
    let point = f.bd3()?;
    if !point.into_iter().all(f64::is_finite) || f.bl()? != 4 || !f.bit()? || f.bl()? != 0 || f.bl()? != 0 || !f.bit()? {
        return Err(UNSUPPORTED);
    }
    Ok(point)
}

// From R2013 the solid payload lives in AcDb:AcDsPrototype_1b.
// The entity retains its display point, revision GUID and history link.
pub(crate) fn stored_modeler(code: u16, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Entity> {
    if !matches!(code, 37 | 38) || !f.no_more_texts() {
        return Err(UNSUPPORTED);
    }
    let point = display(f)?;
    if f.bl()? != 0 || !f.bit()? {
        return Err(UNSUPPORTED);
    }
    let (a, b, c) = (f.bl()?, f.bs()?, f.bs()?);
    let hi = f.bits(16)?;
    let lo = f.bits(32)?;
    let tail = f.bits(16)?;
    let revision = format!("{{{a:08x}-{b:04x}-{c:04x}-{hi:04x}-{lo:08x}{tail:04x}}}");
    let history = if code == 38 { Some(handles.next()?.ok_or(UNSUPPORTED)?) } else { None };
    if f.bl()? != 0 || f.remaining() != 0 || !handles.at_end() || history == Some(common.handle) {
        return Err(UNSUPPORTED);
    }
    Ok(Entity::StoredModeler { common, kind: type_name(code).ok_or(UNSUPPORTED)?, point, revision, history })
}

/// An inline binary modeler payload. Only the envelope has been decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct BinaryModeler {
    /// The original DWG entity properties, including its handle.
    pub common: Common,
    /// REGION or 3DSOLID.
    pub kind: &'static str,
    /// The exact SAB bytes, including the header and end record.
    pub sab: Vec<u8>,
    /// Display point following the binary data.
    pub point: [f64; 3],
    /// The shape history reference on later solids.
    pub history: Option<u64>,
}

pub(crate) fn binary_modeler(code: u16, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<BinaryModeler> {
    let revision = match f.version() {
        Version::R2004 => 20_800,
        Version::R2007 => 21_200,
        Version::R2010 => 21_500,
        _ => return Err(UNSUPPORTED),
    };
    if !matches!(code, 37 | 38) || f.bit()? || f.bit()? || f.bs()? != 2 || !f.no_more_texts() {
        return Err(UNSUPPORTED);
    }
    let history = if code == 38 && f.since(Version::R2007) { Some(handles.next()?.ok_or(UNSUPPORTED)?) } else { None };
    if !handles.at_end() || history == Some(common.handle) {
        return Err(UNSUPPORTED);
    }
    let mut header = f.clone();
    if header.bytes(15)? != b"ACIS BinaryFile" || header.rl()? != revision || header.rl()? != 0 {
        return Err(UNSUPPORTED);
    }
    let (size, point) = boundary(f)?;
    let sab = f.bytes(size)?;
    Ok(BinaryModeler { common, kind: type_name(code).ok_or(UNSUPPORTED)?, sab, point, history })
}

// SAB is byte-oriented but can start between DWG bytes. Work backwards
// from the frame, never treating a marker inside opaque data as a delimiter.
// The tested trailer is 24 bits plus 64 per full coordinate and, from
// R2007, a two-bit zero. Check all candidate ends before copying the body.
fn boundary(f: &Bits<'_>) -> Result<(usize, [f64; 3])> {
    const END: &[u8] = b"\x11\x0e\x03End\x0e\x02of\x0e\x04ACIS\x0d\x04data";
    let late = f.since(Version::R2007);
    let mut found = None;
    for raw in 0..=3 {
        let trailer = 24 + 64 * raw + if late { 2 } else { 0 };
        let Some(bits) = f.remaining().checked_sub(trailer) else { continue };
        let n = bits / 8;
        if !bits.is_multiple_of(8) || !(23 + END.len()..=MAX_BYTES).contains(&n) {
            continue;
        }
        let mut tail = f.clone();
        tail.skip_bytes(n - END.len())?;
        if tail.bytes(END.len())? != END {
            continue;
        }
        let Ok(point) = display(&mut tail) else { continue };
        if (late && tail.bl() != Ok(0)) || tail.remaining() != 0 {
            continue;
        }
        if found.replace((n, point)).is_some() {
            return Err(UNSUPPORTED);
        }
    }
    found.ok_or(UNSUPPORTED)
}

fn blocks(f: &mut Bits<'_>) -> Result<String> {
    let mut bytes = Vec::new();
    for _ in 0..=MAX_BLOCKS {
        let n = f.bl()?;
        if n == 0 {
            return lines(bytes);
        }
        let size = f.count(n, 8, "modeler block")?;
        if size > MAX_BYTES.saturating_sub(bytes.len()) {
            return Err(Error::TooLarge("modeler data"));
        }
        bytes.extend(f.bytes(size)?);
    }
    Err(Error::TooLarge("modeler blocks"))
}

// A line may cross a block boundary, including between CR and LF. Keep
// spaces verbatim. Each supported line fits one DXF group after escaping.
fn lines(bytes: Vec<u8>) -> Result<String> {
    let text = String::from_utf8(bytes).map_err(|_| UNSUPPORTED)?;
    let body = text.strip_suffix("\r\n").ok_or(UNSUPPORTED)?;
    for (i, line) in body.split("\r\n").enumerate() {
        if i >= MAX_LINES || line.is_empty() || line.len() > 255 || !line.bytes().all(|b| (32..=126).contains(&b)) {
            return Err(UNSUPPORTED);
        }
        if line.len() + line.bytes().filter(|&b| b == b'^').count() > 255 {
            return Err(UNSUPPORTED);
        }
    }
    Ok(text)
}
