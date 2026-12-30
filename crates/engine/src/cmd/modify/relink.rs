//! What ties objects together is carried over to their copies: a hatch copied with its boundary
//! follows the copied boundary, a dimension copied with its object follows the copied object, and a
//! group copied whole is a new group.

use std::collections::HashMap;

use forja_doc::{AssocSnap, Drawing, EntityKind, Handle};

use crate::Result;

/// Re-tie the copies made by one copy, `copies` mapping each original to its copy.
pub(super) fn copies(d: &mut Drawing, copies: &HashMap<Handle, Handle>) -> Result<()> {
    if copies.is_empty() {
        return Ok(());
    }
    let map = |h: Handle| copies.get(&h).copied();
    for &new in copies.values() {
        let tied = match d.entity(new).map(|e| &e.kind) {
            Some(EntityKind::Hatch(h)) => h.loops.iter().any(|l| !l.sources.is_empty()),
            Some(EntityKind::Dimension(m)) => !m.assoc.is_empty(),
            _ => false,
        };
        if !tied {
            continue;
        }
        d.modify_entity(new, |e| match &mut e.kind {
            EntityKind::Hatch(h) => {
                // A loop moves over only as a whole: one with an object left behind stays as it
                // was, and the hatch pass decides whether it still fits.
                for l in &mut h.loops {
                    if let Some(sources) = l.sources.iter().map(|s| map(*s)).collect::<Option<Vec<_>>>() {
                        l.sources = sources;
                    }
                }
            }
            EntityKind::Dimension(m) => {
                for a in &mut m.assoc {
                    if let Some(h) = map(a.handle) {
                        a.handle = h;
                    }
                    if let AssocSnap::Intersection { other } = &mut a.snap
                        && let Some(h) = map(*other)
                    {
                        *other = h;
                    }
                }
            }
            _ => {}
        })?;
    }
    crate::cmd::groups::copy_groups(d, copies);
    Ok(())
}
