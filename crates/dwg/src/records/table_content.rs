// SPDX-License-Identifier: MIT OR Apache-2.0
//! Linked and formatted table data (Open Design specification 20.4.97).
//! The same structure occurs as a separate object in all versions and
//! inside the visible table from R2010. Only the latter needs a projection
//! onto the single-value cells consumed by the editable table mapping.

use super::{CellStyle, Reader, Record, UNKNOWN, content_format, linked, style_data};
use crate::error::Result;
use crate::objects::XValue;
use crate::version::Version;

const MAX_CELLS: u32 = 32_767;
// A short run of inherited cells can expand into many group markers.
// Check the budget before expanding each bounded row, column or cell.
const MAX_GROUPS: usize = 1_000_000;

struct Grid {
    widths: Vec<f64>,
    heights: Vec<f64>,
    cells: Vec<Cell>,
    style: u64,
}

#[derive(Default)]
struct Cell {
    value: Option<std::ops::Range<usize>>,
    block: Option<u64>,
    scale: Option<f64>,
    height: Option<f64>,
    span: Option<(u32, u32)>,
    covered: bool,
}

pub(super) fn standalone(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    read(r, false)?;
    r.end_of_links()
}

pub(super) fn embedded(r: &mut Reader<'_, '_, '_>, block: u64) -> Result<Record> {
    if r.f.rc()? != 0 || r.handles.next()?.is_some() || r.f.bl()? != 0 {
        return Err(UNKNOWN);
    }
    if r.since(Version::R2013) {
        if r.f.bl()? != 0 {
            return Err(UNKNOWN);
        }
    } else if !r.f.bit()? {
        return Err(UNKNOWN);
    }
    let header = std::mem::take(&mut r.out);
    let grid = read(r, true)?;
    let groups = std::mem::replace(&mut r.out, header);
    let flags = r.f.bs()?;
    if !matches!(flags, 6 | 22 | 38) || r.f.bd3()? != [1.0, 0.0, 0.0] {
        return Err(UNKNOWN);
    }
    // A single continuous range covering all rows, with no manual breaks.
    if r.f.bl()? != 0 || r.f.bl()? != 1 || r.f.bd3()? != [0.0; 3] || r.f.bl()? != 0 || r.f.bl()? as usize != grid.heights.len() - 1 {
        return Err(UNKNOWN);
    }
    project(r, block, flags, grid, &groups)?;
    Ok(Record { kind: "TABLECONTENT", groups })
}

fn read(r: &mut Reader<'_, '_, '_>, embedded: bool) -> Result<Grid> {
    r.class("AcDbLinkedData");
    r.tv(1)?;
    r.tv(300)?;
    r.class("AcDbLinkedTableData");
    let cols = r.bl(90)?;
    if !(1..=10_000).contains(&cols) {
        return Err(UNKNOWN);
    }
    r.f.count(cols, 12, "table columns")?;
    let mut widths = Vec::new();
    for _ in 0..cols {
        begin(r, 300, "COLUMN")?;
        r.tv(300)?;
        end_axis(r, "COLUMN", "COLUMNTABLEFORMAT", 3)?;
        widths.push(size(r)?);
        r.text(309, "TABLECOLUMN_END");
    }
    let rows = r.bl(91)?;
    let n = rows.checked_mul(cols).ok_or(UNKNOWN)?;
    if rows == 0 || rows > 10_000 || n > MAX_CELLS {
        return Err(UNKNOWN);
    }
    let count = r.f.count(n, 18, "linked table cells")?;
    let mut cells = Vec::with_capacity(count);
    let mut heights = Vec::new();
    for _ in 0..rows {
        begin(r, 301, "ROW")?;
        if r.bl(90)? != cols {
            return Err(UNKNOWN);
        }
        let start = cells.len();
        for _ in 0..cols {
            cells.push(cell(r, embedded)?);
        }
        let row_height = end_axis(r, "ROW", "ROWTABLEFORMAT", 2)?;
        for cell in cells.get_mut(start..).ok_or(UNKNOWN)? {
            cell.height = cell.height.or(row_height);
        }
        heights.push(size(r)?);
        r.text(309, "TABLEROW_END");
    }
    if r.bl(92)? != 0 {
        return Err(UNKNOWN); // owned field references
    }
    r.class("AcDbFormattedTableData");
    style_data(r, "TABLEFORMAT", Some(4))?;
    merges(r, &mut cells, rows, cols)?;
    r.class("AcDbTableContent");
    let style = r.handles.next()?.ok_or(UNKNOWN)?;
    r.out.push((340, XValue::Handle(style)));
    if r.out.len() > MAX_GROUPS || r.out.iter().any(|(_, v)| matches!(v, XValue::Real(x) if !x.is_finite())) {
        return Err(UNKNOWN);
    }
    Ok(Grid { widths, heights, cells, style })
}

fn begin(r: &mut Reader<'_, '_, '_>, code: u16, name: &str) -> Result<()> {
    if r.out.len() >= MAX_GROUPS {
        return Err(UNKNOWN);
    }
    r.text(code, name);
    r.text(1, format!("LINKEDTABLEDATA{name}_BEGIN"));
    Ok(())
}

fn size(r: &mut Reader<'_, '_, '_>) -> Result<f64> {
    let v = r.bd(40)?;
    (v.is_finite() && v > 0.0).then_some(v).ok_or(UNKNOWN)
}

fn end_axis(r: &mut Reader<'_, '_, '_>, axis: &str, format: &str, kind: u32) -> Result<Option<f64>> {
    custom(r)?;
    r.text(309, format!("LINKEDTABLEDATA{axis}_END"));
    r.text(1, format!("FORMATTEDTABLEDATA{axis}_BEGIN"));
    let style = style_data(r, format, Some(kind))?;
    r.text(309, format!("FORMATTEDTABLEDATA{axis}_END"));
    r.text(1, format!("TABLE{axis}_BEGIN"));
    r.bl(90)?;
    height(style)
}

fn height(style: Option<CellStyle>) -> Result<Option<f64>> {
    let Some(s) = style.filter(|s| s.overrides & 128 != 0) else { return Ok(None) };
    if s.content.height <= 0.0 {
        return Err(UNKNOWN);
    }
    Ok(Some(s.content.height))
}

fn cell(r: &mut Reader<'_, '_, '_>, embedded: bool) -> Result<Cell> {
    begin(r, 300, "CELL")?;
    if r.bl(90)? != 0 {
        return Err(UNKNOWN); // locked, linked or read-only
    }
    r.tv(300)?;
    custom(r)?;
    if r.bl(92)? != 0 {
        return Err(UNKNOWN);
    }
    let count = r.bl(95)?;
    if count > 16 || (embedded && count > 1) {
        return Err(UNKNOWN);
    }
    let mut cell = Cell::default();
    for _ in 0..count {
        cell = item(r)?;
    }
    r.text(309, "LINKEDTABLEDATACELL_END");
    r.text(1, "FORMATTEDTABLEDATACELL_BEGIN");
    let style = style_data(r, "CELLTABLEFORMAT", Some(1))?;
    cell.height = cell.height.or(height(style)?);
    r.text(309, "FORMATTEDTABLEDATACELL_END");
    r.text(1, "TABLECELL_BEGIN");
    r.bl(90)?;
    match r.bl(91)? {
        0 => {}
        1 => geometry(r, count)?,
        _ => return Err(UNKNOWN),
    }
    r.text(309, "TABLECELL_END");
    Ok(cell)
}

fn item(r: &mut Reader<'_, '_, '_>) -> Result<Cell> {
    r.text(302, "CONTENT");
    r.text(1, "CELLCONTENT_BEGIN");
    let mut cell = Cell::default();
    match r.bl(90)? {
        1 => {
            r.text(300, "VALUE");
            let start = r.out.len();
            super::value(r, true)?;
            cell.value = Some(start..r.out.len());
        }
        4 => {
            let block = r.handles.next()?.ok_or(UNKNOWN)?;
            r.out.push((340, XValue::Handle(block)));
            cell.block = Some(block);
        }
        _ => return Err(UNKNOWN),
    }
    if r.bl(91)? != 0 {
        return Err(UNKNOWN); // attributes
    }
    r.text(309, "CELLCONTENT_END");
    r.text(1, "FORMATTEDCELLCONTENT_BEGIN");
    match r.bs(170)? {
        0 => {}
        1 => {
            let c = content_format(r)?;
            if c.rotation != 0.0 || c.scale <= 0.0 || c.height <= 0.0 {
                return Err(UNKNOWN);
            }
            cell.scale = Some(c.scale);
            cell.height = (c.overrides & 128 != 0).then_some(c.height);
        }
        _ => return Err(UNKNOWN),
    }
    r.text(309, "FORMATTEDCELLCONTENT_END");
    Ok(cell)
}

fn custom(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.bl(91)?;
    r.text(301, "CUSTOMDATA");
    r.text(1, "DATAMAP_BEGIN");
    let n = r.bl(90)?;
    if n > 16 {
        return Err(UNKNOWN);
    }
    for _ in 0..n {
        r.tv(300)?;
        r.text(301, "DATAMAP_VALUE");
        super::value(r, true)?;
    }
    r.text(309, "DATAMAP_END");
    Ok(())
}

fn geometry(r: &mut Reader<'_, '_, '_>, count: u32) -> Result<()> {
    if !matches!(r.bl(91)?, 0 | 3 | 7) || r.bd(40)? < 0.0 || r.bd(41)? < 0.0 {
        return Err(UNKNOWN);
    }
    let flags = r.f.bl()?;
    r.h(330)?;
    r.put(92, flags);
    match flags {
        0 => Ok(()),
        1 if count > 0 => (0..count).try_for_each(|_| linked::cell_geometry(r)),
        _ => Err(UNKNOWN),
    }
}

fn merges(r: &mut Reader<'_, '_, '_>, cells: &mut [Cell], rows: u32, cols: u32) -> Result<()> {
    let count = r.bl(90)?;
    if count as usize > cells.len() / 2 {
        return Err(UNKNOWN);
    }
    r.f.count(count, 8, "merged ranges")?;
    for _ in 0..count {
        let (top, left, bottom, right) = (r.bl(91)?, r.bl(92)?, r.bl(93)?, r.bl(94)?);
        if bottom >= rows || right >= cols || top > bottom || left > right || (top, left) == (bottom, right) {
            return Err(UNKNOWN);
        }
        // Reject overlaps as soon as encountered. Each successful visit
        // therefore consumes one cell from the bounded grid.
        for y in top..=bottom {
            for x in left..=right {
                let cell = cells.get_mut((y * cols + x) as usize).ok_or(UNKNOWN)?;
                if cell.covered || cell.span.is_some() {
                    return Err(UNKNOWN);
                }
                if (y, x) == (top, left) {
                    cell.span = Some((right - left + 1, bottom - top + 1));
                } else {
                    cell.covered = true;
                }
            }
        }
    }
    Ok(())
}

fn project(r: &mut Reader<'_, '_, '_>, block: u64, flags: u16, grid: Grid, groups: &[(u16, XValue)]) -> Result<()> {
    r.out.push((342, XValue::Handle(grid.style)));
    r.out.push((343, XValue::Handle(block)));
    r.out.extend([(11, XValue::Real(1.0)), (21, XValue::Real(0.0)), (31, XValue::Real(0.0))]);
    r.put(90, flags);
    r.put(91, grid.heights.len() as u32);
    r.put(92, grid.widths.len() as u32);
    for code in 93..=96 {
        r.put(code, 0);
    }
    for (code, sizes) in [(141, grid.heights), (142, grid.widths)] {
        r.out.extend(sizes.into_iter().map(|size| (code, XValue::Real(size))));
    }
    for cell in grid.cells {
        let (w, h) = cell.span.unwrap_or((1, 1));
        r.put(171, if cell.block.is_some() { 2 } else { 1 });
        r.put(172, 0);
        r.put(173, cell.covered);
        r.put(174, 0);
        r.put(175, w);
        r.put(176, h);
        r.put(177, if cell.height.is_some() { 32 } else { 0 });
        r.put(178, 0);
        r.out.push((145, XValue::Real(0.0)));
        if let Some(handle) = cell.block {
            r.out.push((340, XValue::Handle(handle)));
            r.out.push((144, XValue::Real(cell.scale.unwrap_or(1.0))));
            r.put(179, 0);
        }
        if let Some(height) = cell.height {
            r.out.push((140, XValue::Real(height)));
        }
        if let Some(range) = cell.value {
            // Use the DXF value envelope so both readers agree on which
            // 140 is a height and which is the value of a numeric cell.
            r.text(301, "CELL_VALUE");
            r.out.extend_from_slice(groups.get(range).ok_or(UNKNOWN)?);
        }
    }
    Ok(())
}
