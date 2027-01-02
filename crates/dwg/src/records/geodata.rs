// SPDX-License-Identifier: MIT OR Apache-2.0
//! GEODATA v3. ODA 20.4.78 and the DXF GEODATA reference. A paired drawing
//! confirms two raw doubles for north, despite the specification's "3RD".

use super::{Reader, UNKNOWN};
use crate::error::Result;
use crate::objects::XValue;
use crate::version::Version;

pub(super) fn read(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbGeoData");
    if !r.since(Version::R2010) || r.bl(90)? != 3 {
        return Err(UNKNOWN);
    }
    r.required_handle(330)?;
    if r.bs(70)? > 3 {
        return Err(UNKNOWN);
    }
    r.point(10)?;
    r.point(11)?;
    r.bd(40)?;
    r.bl(91)?;
    r.bd(41)?;
    r.bl(92)?;
    r.point(210)?;
    r.raw_pair(12)?;
    r.bl(95)?;
    r.bd(141)?;
    r.b(294)?;
    r.bd(142)?;
    r.bd(143)?;
    if r.out.iter().any(|(_, v)| matches!(v, XValue::Real(x) if !x.is_finite())) || r.f.no_more_texts() {
        return Err(UNKNOWN);
    }
    let definition = r.f.string()?;
    coordinate_system(r, &definition)?;
    for code in [302, 305, 306, 307] {
        r.tv(code)?;
    }
    mesh(r)?;
    r.end_of_links()
}

// DXF has continuation groups before the final 301. Split before escaping
// control characters and never cut a surrogate pair in half.
fn coordinate_system(r: &mut Reader<'_, '_, '_>, text: &str) -> Result<()> {
    let (mut start, mut units) = (0, 0);
    for (pos, ch) in text.char_indices() {
        if units + ch.len_utf16() > 250 {
            r.text(303, text.get(start..pos).ok_or(UNKNOWN)?);
            start = pos;
            units = 0;
        }
        units += ch.len_utf16();
    }
    r.text(301, text.get(start..).ok_or(UNKNOWN)?);
    Ok(())
}

fn mesh(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    let points = r.bl(93)?;
    let n = r.f.count(points, 256, "geographic point pairs")?;
    if n > 1 << 18 {
        return Err(UNKNOWN);
    }
    for _ in 0..n {
        r.raw_pair(13)?;
        r.raw_pair(14)?;
    }
    let faces = r.bl(96)?;
    let n = r.f.count(faces, 6, "geographic faces")?;
    if n > 1 << 18 {
        return Err(UNKNOWN);
    }
    for _ in 0..n {
        for code in 97..=99 {
            if r.bl(code)? >= points {
                return Err(UNKNOWN);
            }
        }
    }
    Ok(())
}
