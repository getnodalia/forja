// SPDX-License-Identifier: MIT OR Apache-2.0
//! R2000 text modeler data (Open Design specification, 20.4.41).
//! Preserve the bytes as DXF text. No solid kernel or geometry evaluation.

use crate::bits::Bits;
use crate::error::{Error, Result};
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
    // The sample has a display point but no stored wires or silhouettes.
    // Refuse a second modeler body as well.
    if !f.bit()? || !f.bit()? || !f.bd3()?.into_iter().all(f64::is_finite) {
        return Err(UNSUPPORTED);
    }
    if f.bl()? != 4 || !f.bit()? || f.bl()? != 0 || f.bl()? != 0 || !f.bit()? {
        return Err(UNSUPPORTED);
    }
    Ok(text)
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
