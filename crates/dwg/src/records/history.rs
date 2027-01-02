// SPDX-License-Identifier: MIT OR Apache-2.0
//! Shape history records checked against paired DWG and DXF files.
//! Keep the evaluation graph and its parameters without executing it.

use super::{Reader, UNKNOWN};
use crate::error::Result;
use crate::objects::XValue;
use crate::version::Version;

fn revision(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    if r.bl(90)? != 33 || r.bl(91)? != 329 {
        return Err(UNKNOWN);
    }
    Ok(())
}

pub(super) fn history(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbShHistory");
    // The R2010 history header can use 29/37 even though the graph
    // and its individual operations have independent revisions.
    let revision = (r.bl(90)?, r.bl(91)?);
    r.required_handle(360)?;
    let value = r.bl(92)?;
    let flags = (r.b(280)?, r.b(281)?);
    match (revision, value, flags) {
        ((33, 329), 1, (false, false)) => {}
        ((29, 37), 1..=0x7fff_ffff, (false, true)) if r.f.version() == Version::R2010 => {}
        _ => return Err(UNKNOWN),
    }
    r.end_of_links()
}

fn primitive(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbEvalExpr");
    if r.f.bl()? != u32::MAX || r.f.bl()? != 33 || r.f.bl()? != 329 || r.f.bs()? as i16 != -9999 {
        return Err(UNKNOWN);
    }
    if !(1..=i32::MAX as u32).contains(&r.bl(90)?) {
        return Err(UNKNOWN);
    }
    r.put(98, 33);
    r.put(99, 329);
    r.class("AcDbShHistoryNode");
    revision(r)?;
    transform(r)?;
    if r.since(Version::R2004) {
        r.full_color(62)?;
    } else {
        r.bs(62)?;
    }
    r.bl(92)?;
    r.required_handle(347)?;
    r.class("AcDbShPrimitive");
    Ok(())
}

pub(super) fn box_node(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    primitive(r)?;
    r.class("AcDbShBox");
    revision(r)?;
    for code in 40..=42 {
        let v = r.bd(code)?;
        if !v.is_finite() || v <= 0.0 {
            return Err(UNKNOWN);
        }
    }
    r.end_of_links()
}

fn transform(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    // The last six matrix slots use DXF angle group codes. Keep the
    // conversion that the corresponding DXF uses, even for translations.
    for code in 40..=55 {
        let v = r.f.bd()?;
        let v = if code >= 50 { v.to_degrees() } else { v };
        if !v.is_finite() {
            return Err(UNKNOWN);
        }
        r.out.push((code, XValue::Real(v)));
    }
    Ok(())
}

/// Revision 33/329, straight sweep with two transforms and one inline
/// profile. The profile is opaque and its declared length is in bits.
pub(super) fn extrusion(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    primitive(r)?;
    r.class("AcDbShSweepBase");
    revision(r)?;
    let direction = [r.bd(10)?, r.bd(20)?, r.bd(30)?];
    if direction == [0.0; 3] {
        return Err(UNKNOWN);
    }
    let sweep = r.out.len();
    r.reals([42, 43, 44, 45])?;
    if r.bd(48)? <= 0.0 {
        return Err(UNKNOWN);
    }
    r.bd(49)?;
    let options = r.out.len();
    if !r.b(290)? || r.bs(70)? != 0 || r.bs(71)? != 2 {
        return Err(UNKNOWN);
    }
    for (code, expected) in [(292, true), (293, false), (294, false), (295, true), (296, false)] {
        if r.b(code)? != expected {
            return Err(UNKNOWN);
        }
    }
    r.point(11)?;
    r.reals([46; 16])?;
    r.reals([47; 16])?;
    r.out.get_mut(options..).ok_or(UNKNOWN)?.rotate_right(32);
    if r.out.iter().any(|(_, v)| matches!(v, XValue::Real(x) if !x.is_finite())) {
        return Err(UNKNOWN);
    }
    if r.bs(92)? != 77 || r.bl(90)? != 672 {
        return Err(UNKNOWN);
    }
    let profile = r.f.bytes(672 / 8)?;
    r.out.push((310, XValue::Binary(profile)));
    if r.bl(93)? != 0 {
        return Err(UNKNOWN);
    }
    r.out.get_mut(sweep..).ok_or(UNKNOWN)?.rotate_right(4);
    r.class("AcDbShExtrusion");
    r.end_of_links()
}
