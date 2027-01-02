// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dynamic block objects, checked against R2000–R2018 DWG and DXF drawings.
//! Preserve the graph and its expressions as records. Never execute an action
//! while loading a drawing. A different layout goes to the compatibility reader.

use super::{Reader, UNKNOWN};
use crate::error::Result;
use crate::objects::XValue;
use crate::version::Version;

mod actions;
mod parameters;

pub(super) const KINDS: &[&str] = &[
    "ACAD_EVALUATION_GRAPH",
    "ACDB_BLOCKREPRESENTATION_DATA",
    "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
    "BLOCKGRIPLOCATIONCOMPONENT",
    "BLOCKBASEPOINTPARAMETER",
    "BLOCKPOINTPARAMETER",
    "BLOCKLOOKUPPARAMETER",
    "BLOCKVISIBILITYPARAMETER",
    "BLOCKALIGNMENTPARAMETER",
    "BLOCKFLIPPARAMETER",
    "BLOCKLINEARPARAMETER",
    "BLOCKROTATIONPARAMETER",
    "BLOCKPOLARPARAMETER",
    "BLOCKPOLARGRIP",
    "BLOCKPOLARSTRETCHACTION",
    "BLOCKXYPARAMETER",
    "BLOCKXYGRIP",
    "BLOCKLINEARGRIP",
    "BLOCKALIGNMENTGRIP",
    "BLOCKFLIPGRIP",
    "BLOCKROTATIONGRIP",
    "BLOCKVISIBILITYGRIP",
    "BLOCKLOOKUPGRIP",
    "BLOCKMOVEACTION",
    "BLOCKSCALEACTION",
    "BLOCKROTATEACTION",
    "BLOCKFLIPACTION",
    "BLOCKARRAYACTION",
    "BLOCKSTRETCHACTION",
    "BLOCKLOOKUPACTION",
];

pub(super) fn read(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    if !r.since(Version::R2007)
        && !matches!(
            kind,
            "ACAD_EVALUATION_GRAPH"
                | "ACDB_BLOCKREPRESENTATION_DATA"
                | "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION"
                | "BLOCKGRIPLOCATIONCOMPONENT"
                | "BLOCKVISIBILITYPARAMETER"
                | "BLOCKVISIBILITYGRIP"
                | "BLOCKLINEARPARAMETER"
                | "BLOCKLINEARGRIP"
                | "BLOCKSCALEACTION"
        )
    {
        return Err(UNKNOWN);
    }
    match kind {
        "ACAD_EVALUATION_GRAPH" => graph(r)?,
        "ACDB_BLOCKREPRESENTATION_DATA" => {
            r.class("AcDbBlockRepresentationData");
            version_one(r)?;
            r.required_handle(340)?;
        }
        "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION" => {
            r.class("AcDbDynamicBlockPurgePreventer");
            version_one(r)?;
            // DWG includes a possibly null block reference here. The DXF object
            // has only its version after the common object links.
            r.handles.next()?;
        }
        _ => expression(kind, r)?,
    }
    if r.out.iter().any(|(_, v)| matches!(v, XValue::Real(x) if !x.is_finite())) {
        return Err(UNKNOWN);
    }
    r.end_of_links()
}

fn version_one(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    (r.bs(70)? == 1).then_some(()).ok_or(UNKNOWN)
}

// Counts used for 16-bit DXF groups, and a bound on the number of items
// expanded per graph, visibility set or table, regardless of compressed size.
const LIMIT: u32 = i16::MAX as u32;

fn bounded(n: u32) -> Result<u32> {
    (n <= LIMIT).then_some(n).ok_or(UNKNOWN)
}

fn text(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    r.f.count_texts(1, "block text")?;
    r.tv(code)
}

// Node slots are consecutive, expression IDs need not be. Validate the edge
// chains by index without following them (bidirectional edges are legitimate).
fn graph(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbEvalGraph");
    let last = r.bl(96)?;
    if last > i32::MAX as u32 || last != r.bl(97)? {
        return Err(UNKNOWN);
    }
    let nodes = bounded(r.f.bl()?)?;
    r.f.count(nodes, 14, "evaluation nodes")?;
    let mut ids = std::collections::BTreeSet::new();
    let mut max_edge = None;
    for slot in 0..nodes {
        if r.bl(91)? != slot {
            return Err(UNKNOWN);
        }
        r.bl(93)?;
        let id = r.bl(95)?;
        if id == 0 || id > last || !ids.insert(id) {
            return Err(UNKNOWN);
        }
        r.required_handle(360)?;
        for _ in 0..4 {
            let edge = r.bl(92)?;
            if edge != u32::MAX {
                max_edge = max_edge.max(Some(edge));
            }
        }
    }
    let edges = bounded(r.f.bl()?)?;
    r.f.count(edges, 20, "evaluation edges")?;
    if max_edge.is_some_and(|e| e >= edges) {
        return Err(UNKNOWN);
    }
    for slot in 0..edges {
        if r.bl(92)? != slot {
            return Err(UNKNOWN);
        }
        r.bl(93)?;
        r.bl(94)?;
        if r.bl(91)? >= nodes || r.bl(91)? >= nodes {
            return Err(UNKNOWN);
        }
        for _ in 0..5 {
            let link = r.bl(92)?;
            if link != u32::MAX && link >= edges {
                return Err(UNKNOWN);
            }
        }
    }
    Ok(())
}

fn expression(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    // DWG puts the expression ID after the optional typed value. DXF
    // puts it first, before both version fields.
    if r.f.bl()? != u32::MAX {
        return Err(UNKNOWN);
    }
    r.class("AcDbEvalExpr");
    let major = r.f.bl()?;
    let minor = r.f.bl()?;
    // Before the separate text stream the element has its own revision,
    // distinct from the evaluation expression.
    let separate = r.since(Version::R2007);
    let supported = match (separate, major, minor) {
        (_, 33, 329) => true,
        (false, 29, 65) | (true, 31, 125) => matches!(kind, "BLOCKVISIBILITYPARAMETER" | "BLOCKVISIBILITYGRIP" | "BLOCKGRIPLOCATIONCOMPONENT"),
        (true, 27, 25) => matches!(kind, "BLOCKLINEARPARAMETER" | "BLOCKLINEARGRIP" | "BLOCKSTRETCHACTION" | "BLOCKGRIPLOCATIONCOMPONENT"),
        _ => false,
    };
    if !supported {
        return Err(UNKNOWN);
    }
    let value = match (kind, r.f.bs()? as i16) {
        ("BLOCKGRIPLOCATIONCOMPONENT", 40) => Some((40, XValue::Real(grip_value(r.f.bd()?)))),
        ("BLOCKGRIPLOCATIONCOMPONENT", 70) => Some((70, XValue::Int(i64::from(r.f.bs()? as i16)))),
        ("BLOCKGRIPLOCATIONCOMPONENT", -9999) if major == 27 => None,
        ("BLOCKGRIPLOCATIONCOMPONENT", _) => return Err(UNKNOWN),
        (_, -9999) => None,
        _ => return Err(UNKNOWN),
    };
    if !(1..=i32::MAX as u32).contains(&r.bl(90)?) {
        return Err(UNKNOWN);
    }
    r.put(98, major);
    r.put(99, minor);
    if let Some((code, value)) = value {
        r.text(1, "");
        r.put(70, code);
        r.out.push((if code == 40 { 140 } else { 70 }, value));
    }
    if kind == "BLOCKGRIPLOCATIONCOMPONENT" {
        r.class("AcDbBlockGripExpr");
        r.bl(91)?;
        return text(r, 300);
    }
    r.class("AcDbBlockElement");
    text(r, 300)?;
    let element = if separate { (major, minor) } else { (25, 104) };
    if (r.bl(98)?, r.bl(99)?) != element {
        return Err(UNKNOWN);
    }
    r.bl(1071)?;
    if kind.ends_with("PARAMETER") {
        parameters::read(kind, r)
    } else if kind.ends_with("GRIP") {
        grip(kind, r)
    } else {
        actions::read(kind, r)
    }
}

// Unset coordinates in the paired LINEAR, ROTATION and XY blocks use
// these two finite DWG sentinels. Only convert those exact values, only on
// grip expressions. In particular, never clamp an ordinary drawing point.
fn grip_value(v: f64) -> f64 {
    if v == f64::MAX / 10.0 {
        1.797_693_134_862_314e99
    } else if v == f64::MIN_POSITIVE * 10.0 {
        0.0
    } else {
        v
    }
}

fn grip(kind: &str, r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbBlockGrip");
    r.bl(91)?;
    r.bl(92)?;
    r.point(1010)?;
    r.b(280)?;
    r.bl(93)?;
    r.class(match kind {
        "BLOCKPOLARGRIP" => "AcDbBlockPolarGrip",
        "BLOCKXYGRIP" => "AcDbBlockXYGrip",
        "BLOCKLINEARGRIP" => "AcDbBlockLinearGrip",
        "BLOCKFLIPGRIP" => "AcDbBlockFlipGrip",
        "BLOCKALIGNMENTGRIP" => "AcDbBlockAlignmentGrip",
        "BLOCKROTATIONGRIP" => "AcDbBlockRotationGrip",
        "BLOCKLOOKUPGRIP" => "AcDbBlockLookUpGrip",
        "BLOCKVISIBILITYGRIP" => "AcDbBlockVisibilityGrip",
        _ => return Err(UNKNOWN),
    });
    let flip = (kind == "BLOCKFLIPGRIP").then(|| r.f.bl()).transpose()?;
    if flip.is_some() || matches!(kind, "BLOCKALIGNMENTGRIP" | "BLOCKLINEARGRIP") {
        r.reals(140..=142)?;
    }
    if let Some(id) = flip {
        r.put(93, id as i32);
    }
    Ok(())
}
