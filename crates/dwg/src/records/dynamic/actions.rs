// SPDX-License-Identifier: MIT OR Apache-2.0
//! The DXF groups of actions referenced by an evaluation graph.

use super::{LIMIT, Reader, UNKNOWN, bounded, text};
use crate::error::Result;

pub(super) fn read(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockAction");
    let start = r.out.len();
    r.point(1010)?;
    let selection = bounded(r.f.bl()?)?;
    if r.bs(70)? != 0 {
        return Err(UNKNOWN);
    }
    r.put(71, selection);
    for _ in 0..selection {
        r.required_handle(330)?;
    }
    r.out.get_mut(start..).ok_or(UNKNOWN)?.rotate_left(3);
    match kind {
        "BLOCKMOVEACTION" | "BLOCKSTRETCHACTION" => {
            let stretch = kind == "BLOCKSTRETCHACTION";
            r.class(if stretch { "AcDbBlockStretchAction" } else { "AcDbBlockMoveAction" });
            r.bl(92)?;
            text(r, 301)?;
            r.bl(93)?;
            text(r, 302)?;
            if stretch {
                window(r, 72)?;
                targets(r, 73, 331, 74, 94)?;
                if r.bs(75)? != 0 {
                    return Err(UNKNOWN);
                }
            }
            r.bd(140)?;
            r.bd(141)?;
            if r.rc(280)? != 0 {
                return Err(UNKNOWN);
            }
        }
        "BLOCKPOLARSTRETCHACTION" => {
            r.class("AcDbBlockPolarStretchAction");
            connections(r, 92, 301, 6)?;
            window(r, 73)?;
            // The first list names objects to rotate. Only the second has vertex indices.
            let rotate = bounded(r.f.bl()?)?;
            r.put(72, rotate);
            for _ in 0..rotate {
                r.required_handle(331)?;
            }
            targets(r, 74, 332, 75, 76)?;
            if r.bs(78)? != 0 {
                return Err(UNKNOWN);
            }
            r.reals([141, 140])?;
            if r.bs(77)? != 0 {
                return Err(UNKNOWN);
            }
        }
        "BLOCKSCALEACTION" | "BLOCKROTATEACTION" => {
            base_point(r)?;
            if kind == "BLOCKSCALEACTION" {
                r.class("AcDbBlockScaleAction");
                connections(r, 94, 303, 3)?;
                if r.f.rc()? != 0 {
                    return Err(UNKNOWN);
                }
            } else {
                r.class("AcDbBlockRotationAction");
                connections(r, 94, 303, 1)?;
            }
        }
        "BLOCKARRAYACTION" | "BLOCKFLIPACTION" => {
            let array = kind == "BLOCKARRAYACTION";
            r.class(if array { "AcDbBlockArrayAction" } else { "AcDbBlockFlipAction" });
            connections(r, 92, 301, 4)?;
            if array {
                r.reals([140, 141])?;
            }
        }
        "BLOCKLOOKUPACTION" => lookup(r)?,
        _ => return Err(UNKNOWN),
    }
    Ok(())
}

fn connections(r: &mut Reader<'_, '_, '_>, first: u16, name: u16, n: u16) -> Result<()> {
    // Older DWGs interleave a connection and its name. DXF lists the
    // IDs first, even when the file has no separate string stream.
    r.f.count_texts(u32::from(n), "action connections")?;
    let mut labels = Vec::with_capacity(usize::from(n));
    for i in 0..n {
        r.bl(first + i)?;
        labels.push(r.f.string()?);
    }
    for (i, label) in (0..n).zip(labels) {
        r.text(name + i, label);
    }
    Ok(())
}

fn base_point(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockActionWithBasePt");
    let start = r.out.len();
    r.point(1011)?;
    connections(r, 92, 301, 2)?;
    r.out.get_mut(start..).ok_or(UNKNOWN)?.rotate_left(3);
    r.b(280)?;
    r.point(1012)
}

fn window(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    let count = bounded(r.f.bl()?)?;
    r.f.count(count, 128, "stretch window")?;
    if count < 2 {
        return Err(UNKNOWN);
    }
    r.put(code, count);
    for _ in 0..count {
        r.raw_pair(1011)?;
    }
    Ok(())
}

fn targets(r: &mut Reader<'_, '_, '_>, count: u16, object: u16, size: u16, index: u16) -> Result<()> {
    let objects = bounded(r.f.bl()?)?;
    r.f.count(objects, 2, "stretch targets")?;
    r.put(count, objects);
    let mut budget = LIMIT;
    for _ in 0..objects {
        r.required_handle(object)?;
        let indices = r.f.bl()?;
        budget = budget.checked_sub(indices).ok_or(UNKNOWN)?;
        r.f.count(indices, 2, "stretch indices")?;
        r.put(size, indices);
        for _ in 0..indices {
            r.bl(index)?;
        }
    }
    Ok(())
}

fn lookup(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockLookupAction");
    let rows = bounded(r.bl(92)?)?;
    let cols = bounded(r.bl(93)?)?;
    let cells = bounded(rows.checked_mul(cols).ok_or(UNKNOWN)?)?;
    if cells == 0 {
        return Err(UNKNOWN);
    }
    r.f.count(cols, 8, "lookup columns")?;
    r.f.count_texts(cells + 2 * cols, "lookup cells and headers")?;
    // Empty labels are explicit in DXF but take no text slot in this layout.
    r.text(301, "");
    for _ in 0..cells {
        text(r, 302)?;
    }
    for _ in 0..cols {
        r.text(303, "");
        for code in 94..=96 {
            r.bl(code)?;
        }
        r.b(282)?;
        text(r, 305)?;
        r.b(281)?;
        text(r, 304)?;
    }
    r.b(280)?;
    Ok(())
}
