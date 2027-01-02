// SPDX-License-Identifier: MIT OR Apache-2.0
//! ACAD_TABLE with the INSERT header shared by both layouts. The older
//! layout has one handle per cell, including empty cells.

use super::{Reader, UNKNOWN, table_content};
use crate::bits::Bits;
use crate::entity::{Common, Entity};
use crate::error::Result;
use crate::object::Handles;
use crate::objects::XValue;
use crate::version::Version;

pub(crate) fn table_entity(f: &mut Bits<'_>, handles: &mut Handles<'_>, common: Common) -> Result<Entity> {
    let mut r = Reader { f, handles, out: Vec::new() };
    // Only the unrotated, unit-scale INSERT without attributes.
    r.point(10)?;
    if r.f.bb()? != 3 || r.f.bd()? != 0.0 || r.f.bd3()? != [0.0, 0.0, 1.0] || r.f.bit()? {
        return Err(UNKNOWN);
    }
    let block = r.handles.next()?.ok_or(UNKNOWN)?;
    r.class("AcDbTable");
    let content = if r.since(Version::R2010) {
        Some(Box::new(table_content::embedded(&mut r, block)?))
    } else {
        inline(&mut r, block)?;
        None
    };
    if r.f.remaining() != 0 || !r.f.no_more_texts() || r.out.iter().any(|(_, v)| matches!(v, XValue::Real(x) if !x.is_finite())) {
        return Err(UNKNOWN);
    }
    r.end_of_links()?;
    Ok(Entity::Table { common, block, groups: r.out, content })
}

fn inline(r: &mut Reader<'_, '_, '_>, block: u64) -> Result<()> {
    r.required_handle(342)?;
    r.out.push((343, XValue::Handle(block)));
    let flags = r.f.bs()?;
    if flags != 22 || r.f.bd3()? != [1.0, 0.0, 0.0] {
        return Err(UNKNOWN);
    }
    r.out.extend([(11, XValue::Real(1.0)), (21, XValue::Real(0.0)), (31, XValue::Real(0.0))]);
    r.put(90, flags);
    grid(r)
}

fn grid(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let cols = r.f.bl()?;
    let rows = r.f.bl()?;
    let n = rows.checked_mul(cols).ok_or(UNKNOWN)?;
    if n == 0 || n > 32_767 || rows > 10_000 || cols > 10_000 {
        return Err(UNKNOWN);
    }
    let count = r.f.count(n, 21, "table cells")?;
    r.put(91, rows);
    r.put(92, cols);
    // DXF puts overrides first, followed by heights, widths and cells.
    let start = r.out.len();
    for _ in 0..cols {
        positive(r, 142)?;
    }
    let widths = r.out.split_off(start);
    for _ in 0..rows {
        positive(r, 141)?;
    }
    r.out.extend(widths);
    let mut covered = vec![false; count];
    for index in 0..n {
        let kind = r.bs(171)?;
        if r.rc(172)? > 15 {
            return Err(UNKNOWN);
        }
        let merged = r.b(173)?;
        r.b(174)?;
        let w = r.bl(175)?;
        let h = r.bl(176)?;
        let x = index % cols;
        let y = index / cols;
        if w == 0 || h == 0 || w > cols - x || h > rows - y {
            return Err(UNKNOWN);
        }
        if (w, h) == (1, 1) {
            if merged != *covered.get(index as usize).ok_or(UNKNOWN)? {
                return Err(UNKNOWN);
            }
        } else {
            // The rectangle is inside the bounded grid. Reject overlaps
            // immediately so the total work is linear in its cell count.
            for row in y..y + h {
                for col in x..x + w {
                    let slot = covered.get_mut((row * cols + col) as usize).ok_or(UNKNOWN)?;
                    if std::mem::replace(slot, true) {
                        return Err(UNKNOWN);
                    }
                }
            }
        }
        cell(r, kind)?;
    }
    let end = r.out.len();
    overrides(r)?;
    let added = r.out.len() - end;
    r.out.get_mut(start..).ok_or(UNKNOWN)?.rotate_right(added);
    Ok(())
}

fn positive(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    let v = r.bd(code)?;
    (v.is_finite() && v > 0.0).then_some(()).ok_or(UNKNOWN)
}

fn cell(r: &mut Reader<'_, '_, '_>, kind: u16) -> Result<()> {
    let start = r.out.len();
    if r.bd(145)? != 0.0 {
        return Err(UNKNOWN);
    }
    // R2007 moved the value after the overrides. Its display string is
    // separate from the inline bytes of a typed text value.
    let typed = r.since(Version::R2007);
    match (kind, r.handles.next()?) {
        (1, None) if typed => {}
        (1, None) => r.tv(1)?,
        (2, Some(block)) => {
            r.out.push((340, XValue::Handle(block)));
            positive(r, 144)?;
            if r.f.bit()? {
                return Err(UNKNOWN);
            }
            r.put(179, 0);
        }
        _ => return Err(UNKNOWN),
    }
    let (mask, edges) = if r.f.bit()? { (r.f.bl()?, r.f.rc()?) } else { (0, 0) };
    // A text style override needs another link.
    if mask & !0x0007_FFEF != 0 || edges != 0 {
        return Err(UNKNOWN);
    }
    if typed {
        r.put(91, mask);
    } else {
        r.put(177, mask as i16);
    }
    r.put(178, edges);
    r.out.get_mut(start..).ok_or(UNKNOWN)?.rotate_right(2);
    if mask & 1 != 0 && !(1..=9).contains(&r.bs(170)?) {
        return Err(UNKNOWN);
    }
    let background = mask & 2 != 0 && r.f.bit()?;
    if mask & 4 != 0 {
        indexed_color(r, 63)?;
    }
    if mask & 8 != 0 {
        indexed_color(r, 64)?;
    }
    if mask & 2 != 0 {
        r.put(283, background);
    }
    if mask & 32 != 0 {
        positive(r, 140)?;
    }
    borders(r, mask)?;
    if typed {
        if r.bl(92)? != 0 {
            return Err(UNKNOWN);
        }
        r.text(301, "CELL_VALUE");
        super::value(r, true)?;
    }
    Ok(())
}

fn indexed_color(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    // These cells store a full colour even in R2000. Only unnamed
    // indexed colours have been verified in this layout.
    if r.f.bs()? != 0 {
        return Err(UNKNOWN);
    }
    let value = r.f.bl()?;
    if value >> 8 != 0x00C3_0000 || r.f.rc()? != 0 {
        return Err(UNKNOWN);
    }
    r.put(code, value as u8);
    Ok(())
}

fn borders(r: &mut Reader<'_, '_, '_>, mask: u32) -> Result<()> {
    let start = r.out.len();
    for (i, code) in [69, 65, 66, 68].into_iter().enumerate() {
        if mask & (64 << i) != 0 {
            indexed_color(r, code)?;
        }
        if mask & (1024 << i) != 0 {
            r.bs(code + 210)?;
        }
        if mask & (16384 << i) != 0 && r.f.bs()? != 0 {
            return Err(UNKNOWN);
        }
    }
    if start != r.out.len() {
        r.reorder(start, &[275, 65, 276, 66, 278, 68, 279, 69]);
    }
    Ok(())
}

fn overrides(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let mask = if r.f.bit()? { r.f.bl()? } else { 0 };
    if mask & !0x0070_0018 != 0 {
        return Err(UNKNOWN);
    }
    r.put(93, mask);
    for code in 94..=96 {
        r.put(code, 0);
    }
    for (bit, code) in [(8, 40), (16, 41)] {
        if mask & bit != 0 && r.bd(code)? < 0.0 {
            return Err(UNKNOWN);
        }
    }
    let start = r.out.len();
    for bit in [20, 21, 22] {
        if mask & (1 << bit) != 0 {
            positive(r, 140)?;
        }
    }
    // Title, header, data in DWG. Data, title, header in DXF.
    if mask & (1 << 22) != 0 {
        r.out.get_mut(start..).ok_or(UNKNOWN)?.rotate_right(1);
    }
    if r.f.bit()? || r.f.bit()? || r.f.bit()? {
        return Err(UNKNOWN);
    }
    Ok(())
}
