// SPDX-License-Identifier: MIT OR Apache-2.0
//! Parameters, their property connections and the grips they refer to.

use super::{LIMIT, Reader, UNKNOWN, bounded, text};
use crate::error::Result;

pub(super) fn read(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockParameter");
    r.b(280)?;
    r.b(281)?;
    match kind {
        "BLOCKBASEPOINTPARAMETER" | "BLOCKPOINTPARAMETER" | "BLOCKLOOKUPPARAMETER" | "BLOCKVISIBILITYPARAMETER" => one_point(kind, r),
        _ => two_points(kind, r),
    }
}

// DWG stores property connections before the grip IDs, DXF has them
// afterwards. Rotate the whole run, keeping repeated groups in order.
fn connections(r: &mut Reader<'_, '_, '_>, one: bool) -> Result<()> {
    let start = r.out.len();
    let (first, property, count) = if one { (170, 91, 2) } else { (171, 92, 4) };
    for i in 0..count {
        let n = bounded(r.f.bl()?)?;
        r.f.count(n, 2, "block property connections")?;
        r.f.count_texts(n, "block property names")?;
        r.put(first + i, n);
        for _ in 0..n {
            r.bl(property + i)?;
            text(r, 301 + i)?;
        }
    }
    if one {
        r.bl(93)?;
    } else {
        r.put(170, 4);
        for _ in 0..4 {
            r.bl(91)?;
        }
    }
    let tail = r.out.get_mut(start..).ok_or(UNKNOWN)?;
    tail.rotate_right(if one { 1 } else { 5 });
    if !one && r.bs(177)? != 0 {
        return Err(UNKNOWN);
    }
    Ok(())
}

fn one_point(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlock1PtParameter");
    r.point(1010)?;
    connections(r, true)?;
    match kind {
        "BLOCKBASEPOINTPARAMETER" => {
            r.class("AcDbBlockBasepointParameter");
            r.point(1011)?;
            r.point(1012)?;
        }
        "BLOCKPOINTPARAMETER" => {
            r.class("AcDbBlockPointParameter");
            text(r, 303)?;
            text(r, 304)?;
            r.point(1011)?;
        }
        "BLOCKLOOKUPPARAMETER" => {
            r.class("AcDbBlockLookUpParameter");
            text(r, 303)?;
            text(r, 304)?;
            r.bl(94)?;
        }
        "BLOCKVISIBILITYPARAMETER" => visibility(r)?,
        _ => return Err(UNKNOWN),
    }
    Ok(())
}

fn visibility(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockVisibilityParameter");
    r.b(281)?;
    text(r, 301)?;
    text(r, 302)?;
    r.b(91)?;
    let total = bounded(r.bl(93)?)?;
    let mut members = std::collections::BTreeSet::new();
    for _ in 0..total {
        let handle = r.handles.next()?.ok_or(UNKNOWN)?;
        if !members.insert(handle) {
            return Err(UNKNOWN);
        }
        r.out.push((331, crate::objects::XValue::Handle(handle)));
    }
    let states = bounded(r.bl(92)?)?;
    r.f.count(states, 4, "visibility states")?;
    r.f.count_texts(states, "visibility state names")?;
    let mut budget = LIMIT;
    for _ in 0..states {
        text(r, 303)?;
        let visible = r.bl(94)?;
        if visible > total {
            return Err(UNKNOWN);
        }
        budget = budget.checked_sub(visible).ok_or(UNKNOWN)?;
        for _ in 0..visible {
            let handle = r.handles.next()?.ok_or(UNKNOWN)?;
            if !members.contains(&handle) {
                return Err(UNKNOWN);
            }
            r.out.push((332, crate::objects::XValue::Handle(handle)));
        }
        // A state may also select expressions in its own evaluation graph.
        let expressions = r.bl(95)?;
        budget = budget.checked_sub(expressions).ok_or(UNKNOWN)?;
        for _ in 0..expressions {
            r.required_handle(333)?;
        }
    }
    Ok(())
}

fn two_points(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlock2PtParameter");
    r.point(1010)?;
    r.point(1011)?;
    connections(r, false)?;
    match kind {
        "BLOCKALIGNMENTPARAMETER" => {
            r.class("AcDbBlockAlignmentParameter");
            r.b(280)?;
        }
        "BLOCKFLIPPARAMETER" => {
            r.class("AcDbBlockFlipParameter");
            for code in 305..=308 {
                text(r, code)?;
            }
            r.point(1012)?;
            text(r, 309)?;
            r.bl(96)?;
        }
        "BLOCKLINEARPARAMETER" | "BLOCKROTATIONPARAMETER" => {
            let rotate = kind == "BLOCKROTATIONPARAMETER";
            r.class(if rotate { "AcDbBlockRotationParameter" } else { "AcDbBlockLinearParameter" });
            text(r, 305)?;
            text(r, 306)?;
            if rotate {
                r.point(1011)?;
            }
            r.bd(140)?;
            range(r, 307, 96, 141, 175)?;
        }
        "BLOCKPOLARPARAMETER" => {
            r.class("AcDbBlockPolarParameter");
            for code in 305..=308 {
                text(r, code)?;
            }
            r.bd(140)?;
            range(r, 309, 96, 141, 175)?;
            range(r, 410, 97, 145, 176)?;
        }
        "BLOCKXYPARAMETER" => {
            r.class("AcDbBlockXYParameter");
            for code in 305..=308 {
                text(r, code)?;
            }
            r.bd(141)?;
            r.bd(140)?;
            range(r, 309, 97, 146, 176)?;
            range(r, 410, 96, 142, 175)?;
        }
        _ => return Err(UNKNOWN),
    }
    Ok(())
}

// The paired files use unnamed ranges without a list of allowed values.
fn range(r: &mut Reader<'_, '_, '_>, name: u16, flags: u16, first: u16, count: u16) -> Result<()> {
    r.text(name, "");
    if !matches!(r.bl(flags)?, 0 | 1 | 3) {
        return Err(UNKNOWN);
    }
    r.reals(first..=first + 2)?;
    (r.bs(count)? == 0).then_some(()).ok_or(UNKNOWN)
}
