// SPDX-License-Identifier: MIT OR Apache-2.0
//! Extended entity data: what applications attach to objects (DXF groups 1000 to 1071).

use crate::bits::Bits;
use crate::error::{Error, Result};
use crate::version::Version;

/// Most applications one object may carry data of.
const MAX_BLOCKS: usize = 1 << 12;

/// The extended data one application attached to an object.
#[derive(Clone, Debug, PartialEq)]
pub struct XData {
    /// Handle of the application's record ([`crate::Drawing::app_ids`]).
    pub app: u64,
    /// The values, in order.
    pub items: Vec<XItem>,
}

/// One value of extended data.
#[derive(Clone, Debug, PartialEq)]
pub enum XItem {
    /// A string (group 1000).
    Text(String),
    /// The start of a list (group 1002 `{`).
    Open,
    /// The end of a list (group 1002 `}`).
    Close,
    /// A layer, by handle (group 1003).
    Layer(u64),
    /// Binary data (group 1004).
    Binary(Vec<u8>),
    /// An object's handle (group 1005).
    Handle(u64),
    /// A point, with its group (1010 to 1013).
    Point(u16, [f64; 3]),
    /// A real, with its group (1040 to 1042).
    Real(u16, f64),
    /// A 16-bit integer (group 1070).
    Short(i16),
    /// A 32-bit integer (group 1071).
    Long(i32),
}

/// Read every block of extended data, leaving `bits` after the zero size that ends them. A block
/// whose values can't be read keeps those before the damage: its size says where the next starts.
pub(crate) fn read(bits: &mut Bits<'_>) -> Result<Vec<XData>> {
    let mut out = Vec::new();
    for _ in 0..MAX_BLOCKS {
        let size = usize::from(bits.bs()?);
        if size == 0 {
            return Ok(out);
        }
        let (_, app) = bits.handle()?;
        let mut block = bits.limited(size.saturating_mul(8));
        bits.skip_bytes(size)?;
        let mut items = Vec::new();
        while block.remaining() >= 8 {
            match item(&mut block) {
                Ok(i) => items.push(i),
                Err(_) => break,
            }
        }
        out.push(XData { app, items });
    }
    Err(Error::TooLarge("extended data"))
}

/// Eight bytes, most significant first.
fn handle(b: &mut Bits<'_>) -> Result<u64> {
    (0..8).try_fold(0u64, |v, _| Ok((v << 8) | u64::from(b.rc()?)))
}

fn item(b: &mut Bits<'_>) -> Result<XItem> {
    let code = b.rc()?;
    Ok(match code {
        0 => {
            if b.since(Version::R2007) {
                let n = usize::from(b.rs()?);
                return Ok(XItem::Text(b.wide(n)?));
            }
            let n = usize::from(b.rc()?);
            // The code page is stored most significant byte first.
            let page = b.rs()?.swap_bytes();
            XItem::Text(crate::codepage::decode(&b.bytes(n)?, page))
        }
        2 => {
            if b.rc()? == 0 {
                XItem::Open
            } else {
                XItem::Close
            }
        }
        3 => XItem::Layer(handle(b)?),
        4 => {
            let n = usize::from(b.rc()?);
            XItem::Binary(b.bytes(n)?)
        }
        5 => XItem::Handle(handle(b)?),
        10..=13 => XItem::Point(1000 + u16::from(code), [b.rd()?, b.rd()?, b.rd()?]),
        40..=42 => XItem::Real(1000 + u16::from(code), b.rd()?),
        70 => XItem::Short(b.rs()? as i16),
        71 => XItem::Long(b.rl()? as i32),
        _ => return Err(Error::Invalid("extended data code")),
    })
}
