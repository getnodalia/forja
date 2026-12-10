// SPDX-License-Identifier: MIT OR Apache-2.0
//! Superelevation: the cross slope of the lanes on each side along the alignment.

use crate::alignment::{Alignment, Element};
use crate::error::{Error, Result, finite};

/// Most entries a table holds.
pub const MAX_ENTRIES: usize = 100_000;

/// The cross slope of the lanes at one station, as rise over run going outward from the centre
/// line (a lane that falls away from the crown is negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuperEntry {
    pub station: f64,
    pub left: f64,
    pub right: f64,
}

/// Lane cross slopes along the alignment, linear between entries and held at the first and last.
#[derive(Clone, Debug, PartialEq)]
pub struct SuperTable {
    entries: Vec<SuperEntry>,
}

impl SuperTable {
    pub fn new(entries: Vec<SuperEntry>) -> Result<SuperTable> {
        if entries.len() > MAX_ENTRIES {
            return Err(Error::TooLarge { what: "the superelevation table", got: entries.len(), limit: MAX_ENTRIES });
        }
        for (i, e) in entries.iter().enumerate() {
            finite("a superelevation station", e.station)?;
            finite("a lane slope", e.left)?;
            finite("a lane slope", e.right)?;
            if e.left.abs() > 1.0 || e.right.abs() > 1.0 {
                return Err(Error::Invalid(format!("superelevation entry {}: a lane slope above 100 % is not a road", i + 1)));
            }
            if i > 0 && e.station <= entries[i - 1].station {
                return Err(Error::Geometry(format!("superelevation entry {} is not beyond entry {}; stations must increase", i + 1, i)));
            }
        }
        Ok(SuperTable { entries })
    }

    pub fn entries(&self) -> &[SuperEntry] {
        &self.entries
    }

    /// (left, right) lane slopes at `station`, or `None` for an empty table.
    pub fn at(&self, station: f64) -> Option<(f64, f64)> {
        let (first, last) = (self.entries.first()?, self.entries.last()?);
        if !station.is_finite() || station <= first.station {
            return Some((first.left, first.right));
        }
        if station >= last.station {
            return Some((last.left, last.right));
        }
        let i = self.entries.partition_point(|e| e.station <= station);
        let (a, b) = (self.entries.get(i.checked_sub(1)?)?, self.entries.get(i)?);
        let t = (station - a.station) / (b.station - a.station);
        Some((a.left + (b.left - a.left) * t, a.right + (b.right - a.right) * t))
    }
}

/// How [`auto_super`] shapes the transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuperSettings {
    /// The normal crown slope as a positive number (0.02 for 2 %).
    pub normal: f64,
    /// The full superelevation on a curve, a positive number greater than `normal`.
    pub full: f64,
    /// Length over which the outside lane turns from level to full superelevation (the
    /// runoff). `None` uses the length of the spiral that enters or leaves the curve.
    pub runoff: Option<f64>,
    /// With no spiral, the share of the runoff that lies on the tangent before the curve.
    pub tangent_fraction: f64,
    /// Curves with at least this radius keep the normal crown.
    pub flat_radius: f64,
}

/// A superelevation table for every circular curve of `alignment`.
///
/// Along a transition the outside lane first loses its adverse crown (the runout, as long as the
/// runoff times normal over full), turns level, rises to the normal crown slope and then both lanes
/// rotate together to the full slope at the end of the runoff; the inside lane stays at the normal
/// slope until then. The road is rotated about the centre line.
pub fn auto_super(alignment: &Alignment, set: &SuperSettings) -> Result<SuperTable> {
    let (n, e) = (finite("the normal slope", set.normal)?, finite("the full superelevation", set.full)?);
    finite("the tangent fraction", set.tangent_fraction)?;
    finite("the flat radius", set.flat_radius)?;
    if n < 0.0 || e <= n || e > 0.25 {
        return Err(Error::Invalid("the full superelevation must be greater than the normal slope and at most 25 %".into()));
    }
    if !(0.0..=1.0).contains(&set.tangent_fraction) {
        return Err(Error::Invalid("the tangent fraction must be between 0 and 1".into()));
    }
    if set.runoff.is_some_and(|r| !(r.is_finite() && r > 0.0)) {
        return Err(Error::Invalid("the runoff must be a number greater than zero".into()));
    }
    let els = alignment.elements();
    let mut starts = Vec::with_capacity(els.len());
    let mut s = alignment.start_station;
    for el in els {
        starts.push(s);
        s += el.length();
    }
    let mut out: Vec<SuperEntry> = vec![SuperEntry { station: alignment.start_station, left: -n, right: -n }];
    for (i, el) in els.iter().enumerate() {
        let Element::Arc { start, center, ccw, .. } = el else { continue };
        let radius = start.dist(*center);
        if radius >= set.flat_radius {
            continue;
        }
        let Some(&arc_start) = starts.get(i) else { continue };
        let arc_end = arc_start + el.length();
        let spiral = |j: Option<usize>| match j.and_then(|j| els.get(j)) {
            Some(Element::Spiral { length, .. }) => Some(*length),
            _ => None,
        };
        let (sp_in, sp_out) = (spiral(i.checked_sub(1)), spiral(Some(i + 1)));
        let run = |sp: Option<f64>| -> Result<f64> {
            set.runoff.or(sp).ok_or_else(|| Error::Invalid(format!("the curve at station {arc_start:.3} has no spiral: give the runoff length")))
        };
        let (ro_in, ro_out) = (run(sp_in)?, run(sp_out)?);
        let full_in = arc_start + if sp_in.is_some() { 0.0 } else { (1.0 - set.tangent_fraction) * ro_in };
        let full_out = arc_end - if sp_out.is_some() { 0.0 } else { (1.0 - set.tangent_fraction) * ro_out };
        if full_out < full_in {
            return Err(Error::Geometry(format!("the curve at station {arc_start:.3} is too short for the runoff: shorten it or use a spiral")));
        }
        let ratio = n / e;
        // (station, outside slope, inside slope)
        let entry = [
            (full_in - ro_in - ro_in * ratio, -n, -n),
            (full_in - ro_in, 0.0, -n),
            (full_in - ro_in + ro_in * ratio, n, -n),
            (full_in, e, -e),
            (full_out, e, -e),
            (full_out + ro_out - ro_out * ratio, n, -n),
            (full_out + ro_out, 0.0, -n),
            (full_out + ro_out + ro_out * ratio, -n, -n),
        ];
        for (station, outside, inside) in entry {
            // A left curve has its inside on the left.
            let (left, right) = if *ccw { (inside, outside) } else { (outside, inside) };
            match out.last_mut() {
                Some(last) if (station - last.station).abs() < 1e-9 && (last.left - left).abs() < 1e-12 && (last.right - right).abs() < 1e-12 => {}
                Some(last) if station <= last.station + 1e-9 => {
                    return Err(Error::Geometry(format!(
                        "the superelevation transitions near station {station:.3} overlap those of the curve before: shorten the runoff"
                    )));
                }
                _ => out.push(SuperEntry { station, left, right }),
            }
        }
    }
    let end = alignment.end_station();
    if out.last().is_some_and(|l| l.station < end) {
        out.push(SuperEntry { station: end, left: -n, right: -n });
    }
    SuperTable::new(out)
}
