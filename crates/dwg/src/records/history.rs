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
    revision(r)?;
    r.required_handle(360)?;
    if r.bl(92)? != 1 || r.b(280)? || r.b(281)? {
        return Err(UNKNOWN);
    }
    r.end_of_links()
}

pub(super) fn box_node(r: &mut Reader<'_, '_, '_>) -> Result<()> {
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
