// SPDX-License-Identifier: MIT OR Apache-2.0
//! Auxiliary records with separate data, string and handle streams. Keep
//! association links as DXF groups, without following or executing them.

use super::{Reader, UNKNOWN};
use crate::error::Result;
use crate::version::Version;

const MAX_ITEMS: u32 = 32_767;

/// DATATABLE holds column metadata and values, unlike an ACAD_TABLE entity.
/// Version two stores each column together, including all its cell values.
pub(super) fn data_table(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbDataTable");
    if r.bs(70)? != 2 {
        return Err(UNKNOWN);
    }
    let columns = r.bl(90)?;
    let rows = r.bl(91)?;
    if columns == 0 || rows == 0 || columns.checked_mul(rows).is_none_or(|n| n > MAX_ITEMS) {
        return Err(UNKNOWN);
    }
    r.f.count(columns, 2, "data table columns")?;
    r.f.count_texts(columns + 1, "data table names")?;
    r.tv(1)?;
    for _ in 0..columns {
        let kind = r.bl(92)?;
        r.tv(2)?;
        match kind {
            1 => {
                r.f.count(rows, 2, "data table integers")?;
                for _ in 0..rows {
                    r.bl(93)?;
                }
            }
            2 => {
                r.f.count(rows, 2, "data table reals")?;
                for _ in 0..rows {
                    if !r.bd(40)?.is_finite() {
                        return Err(UNKNOWN);
                    }
                }
            }
            6 => {
                for _ in 0..rows {
                    r.required_handle(360)?;
                }
            }
            3 => {
                r.f.count_texts(rows, "data table strings")?;
                for _ in 0..rows {
                    r.tv(3)?;
                }
            }
            _ => return Err(UNKNOWN),
        }
    }
    r.end_of_links()
}

/// Dimension breaks between local dimensions in R2000. Each reference is
/// a single local object path. Nested paths and explicit points need the bridge.
pub(super) fn break_data(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBreakData");
    if r.since(Version::R2004) || r.bs(70)? != 0 {
        return Err(UNKNOWN);
    }
    r.required_handle(330)?;
    let n = count(r)?;
    if n == 0 {
        return Err(UNKNOWN);
    }
    r.f.count(n, 76, "dimension break references")?;
    for _ in 0..n {
        r.class("AcDbBreakPointRef");
        if r.f.bs()? != 0 || r.bs(71)? != 0 || r.bs(72)? != 0 || r.bl(91)? != u32::MAX {
            return Err(UNKNOWN);
        }
        for code in [10, 20, 30, 11, 21, 31] {
            if r.bd(code)? != 0.0 {
                return Err(UNKNOWN);
            }
        }
        if r.f.bl()? != 1 || r.handles.next()?.is_some() || r.handles.next()?.is_some() {
            return Err(UNKNOWN);
        }
        r.required_handle(331)?;
        if r.bs(73)? != 2 || r.bl(92)? != 0 || r.f.bl()? != 0 {
            return Err(UNKNOWN);
        }
    }
    r.end_of_links()
}

fn zero(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    (r.bl(90)? == 0).then_some(()).ok_or(UNKNOWN)
}

fn count(r: &mut Reader<'_, '_, '_>) -> Result<u32> {
    let n = r.bl(90)?;
    (n <= MAX_ITEMS).then_some(n).ok_or(UNKNOWN)
}

fn ids(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let n = count(r)?;
    r.f.count(n, 2, "persistent IDs")?;
    for _ in 0..n {
        r.bl(90)?;
    }
    Ok(())
}

/// Only the flat lists of persistent subentity IDs. A nonempty mapping
/// section (for example a solid's topology) needs the compatibility reader.
pub(super) fn persistent(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let assoc = kind == "ACDBASSOCPERSSUBENTMANAGER";
    r.class(if assoc { "AcDbAssocPersSubentManager" } else { "AcDbPersSubentManager" });
    let revision = r.bl(90)?;
    if assoc {
        if !matches!(revision, 1 | 2) || r.bl(90)? != 3 {
            return Err(UNKNOWN);
        }
    } else if revision != 2 {
        return Err(UNKNOWN);
    }
    zero(r)?;
    if r.bl(90)? != 2 {
        return Err(UNKNOWN);
    }
    r.bl(90)?;
    zero(r)?;
    ids(r)?;
    if assoc {
        if revision == 2 {
            ids(r)?;
        }
        zero(r)?;
        if r.b(290)? {
            return Err(UNKNOWN);
        }
    }
    r.end_of_links()
}

// A hard owner uses 360. A soft pointer uses 330. Each entry has a bit
// in the data stream and a non-null reference in the handle stream.
fn references(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let n = count(r)?;
    r.f.count(n, 1, "association references")?;
    for _ in 0..n {
        let code = if r.f.bit()? { 360 } else { 330 };
        r.required_handle(code)?;
    }
    Ok(())
}

pub(super) fn association(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    if !r.since(Version::R2013) && kind != "ACDBASSOCNETWORK" {
        return Err(UNKNOWN);
    }
    if kind == "ACDBASSOCDEPENDENCY" {
        return dependency(r);
    }
    r.class("AcDbAssocAction");
    let revision = r.bl(90)?;
    if !matches!((revision, r.since(Version::R2013)), (1, false) | (2, true)) {
        return Err(UNKNOWN);
    }
    zero(r)?;
    r.h(330)?;
    r.h(360)?;
    r.bl(90)?;
    r.bl(90)?;
    references(r)?;
    // Revision one predates the action and value parameter lists.
    if revision == 2 {
        for _ in 0..4 {
            zero(r)?;
        }
    }
    if kind == "ACDBASSOCNETWORK" {
        r.class("AcDbAssocNetwork");
        zero(r)?;
        r.bl(90)?;
        references(r)?;
        zero(r)?;
    }
    r.end_of_links()
}

fn dependency(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbAssocDependency");
    if r.bl(90)? != 2 {
        return Err(UNKNOWN);
    }
    zero(r)?;
    for _ in 0..4 {
        r.b(290)?;
    }
    r.bl(90)?;
    r.required_handle(330)?;
    if r.b(290)? {
        return Err(UNKNOWN);
    }
    r.h(330)?;
    r.h(330)?;
    r.h(360)?;
    r.bl(90)?;
    r.end_of_links()
}

/// Cached cell geometry (Open Design specification, 20.4.103). The table
/// content and the visible entity must still be decoded independently.
pub(super) fn table_geometry(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbTableGeometry");
    let rows = r.bl(90)?;
    let columns = r.bl(91)?;
    let cells = r.bl(92)?;
    if cells == 0 || cells > MAX_ITEMS || rows.checked_mul(columns) != Some(cells) {
        return Err(UNKNOWN);
    }
    r.f.count(cells, 8, "table geometry cells")?;
    let mut remaining = MAX_ITEMS;
    for _ in 0..cells {
        r.bl(93)?;
        for code in [40, 41] {
            extent(r, code)?;
        }
        r.h(330)?;
        let items = r.bl(94)?;
        remaining = remaining.checked_sub(items).ok_or(UNKNOWN)?;
        r.f.count(items, 22, "cell geometry items")?;
        for _ in 0..items {
            cell_geometry(r)?;
        }
    }
    r.end_of_links()
}

fn extent(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    let v = r.bd(code)?;
    (v.is_finite() && v >= 0.0).then_some(()).ok_or(UNKNOWN)
}

pub(super) fn cell_geometry(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    for code in [10, 20, 30, 11, 21, 31] {
        if !r.bd(code)?.is_finite() {
            return Err(UNKNOWN);
        }
    }
    for code in 43..=46 {
        extent(r, code)?;
    }
    // A bit-double in DWG but an integer group in DXF. Only zero is known.
    if r.f.bd()? != 0.0 {
        return Err(UNKNOWN);
    }
    r.put(95, 0);
    Ok(())
}
