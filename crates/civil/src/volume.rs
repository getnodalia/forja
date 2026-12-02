// SPDX-License-Identifier: MIT OR Apache-2.0
//! Earthwork volumes.

use forja_geom::Vec2;

use crate::tin::Tin;
use crate::{Error, Result, error::finite};

/// Most cells one grid volume samples.
pub const MAX_CELLS: usize = 25_000_000;

/// Cut (material above the reference, to remove) and fill (a hollow below it, to fill), with the
/// plan area they were measured over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    pub cut: f64,
    pub fill: f64,
    pub area: f64,
}

impl Volume {
    /// Cut minus fill: positive means material to take away.
    pub fn net(&self) -> f64 {
        self.cut - self.fill
    }
}

/// Cut and fill of `tin` against a level datum. Exact: the surface is piecewise linear, so the
/// part of each triangle above and below the datum is integrated in closed form.
pub fn volume_to_datum(tin: &Tin, datum: f64) -> Result<Volume> {
    finite("the datum", datum)?;
    let mut v = Volume::default();
    for i in 0..tin.triangles.len() {
        let Some(c) = tin.corners(i) else { continue };
        let area = ((c[1].xy() - c[0].xy()).cross(c[2].xy() - c[0].xy())).abs() / 2.0;
        let h = [c[0].z - datum, c[1].z - datum, c[2].z - datum];
        let up = positive_integral(h, area);
        let down = positive_integral([-h[0], -h[1], -h[2]], area);
        v.cut += up;
        v.fill += down;
        v.area += area;
    }
    Ok(v)
}

/// ∫ max(h, 0) over a triangle of this area whose heights at the corners are `h` (linear between).
fn positive_integral(h: [f64; 3], area: f64) -> f64 {
    let pos = h.iter().filter(|&&x| x > 0.0).count();
    match pos {
        0 => 0.0,
        3 => area * (h[0] + h[1] + h[2]) / 3.0,
        1 => {
            let Some(&p) = h.iter().find(|&&x| x > 0.0) else { return 0.0 };
            let others: Vec<f64> = h.iter().copied().filter(|&x| x <= 0.0).collect();
            // The part above is a triangle at the positive corner, similar to the whole.
            let f = p * p / ((p - others[0]) * (p - others[1]));
            area * f * p / 3.0
        }
        _ => {
            let Some(&n) = h.iter().find(|&&x| x <= 0.0) else { return 0.0 };
            let others: Vec<f64> = h.iter().copied().filter(|&x| x > 0.0).collect();
            let f = n * n / ((n - others[0]) * (n - others[1]));
            // The whole integral minus the negative corner's part.
            area * (h[0] + h[1] + h[2]) / 3.0 - area * f * n / 3.0
        }
    }
}

/// Cut and fill between a design surface and an existing surface, sampled on a square grid
/// of `cell` (the grid method: its error shrinks with the cell; cells are counted only where both
/// surfaces exist). Cut is where `existing` is above `design`.
pub fn volume_between(existing: &Tin, design: &Tin, cell: f64) -> Result<Volume> {
    let cell = finite("the grid cell", cell)?;
    if cell <= 0.0 {
        return Err(Error::Invalid("the grid cell must be greater than zero".into()));
    }
    let (Some((elo, ehi)), Some((dlo, dhi))) = (existing.bounds(), design.bounds()) else { return Ok(Volume::default()) };
    let (lo, hi) = (elo.max(dlo), ehi.min(dhi));
    if hi.x <= lo.x || hi.y <= lo.y {
        return Ok(Volume::default());
    }
    let (nx, ny) = (((hi.x - lo.x) / cell).ceil() as usize, ((hi.y - lo.y) / cell).ceil() as usize);
    if nx.saturating_mul(ny) > MAX_CELLS {
        return Err(Error::TooLarge { what: "the volume grid", got: nx.saturating_mul(ny), limit: MAX_CELLS });
    }
    let mut v = Volume::default();
    for j in 0..ny {
        for i in 0..nx {
            let p = Vec2::new(lo.x + (i as f64 + 0.5) * cell, lo.y + (j as f64 + 0.5) * cell);
            let (Some(e), Some(d)) = (existing.elevation(p), design.elevation(p)) else { continue };
            let dz = (e - d) * cell * cell;
            if dz > 0.0 {
                v.cut += dz;
            } else {
                v.fill -= dz;
            }
            v.area += cell * cell;
        }
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use forja_geom::Vec3;

    use super::*;
    use crate::tin::TinOptions;

    fn square(z: [f64; 4]) -> Tin {
        let pts = vec![Vec3::new(0.0, 0.0, z[0]), Vec3::new(10.0, 0.0, z[1]), Vec3::new(10.0, 10.0, z[2]), Vec3::new(0.0, 10.0, z[3])];
        Tin::build(&pts, &TinOptions::default()).unwrap()
    }

    #[test]
    fn a_flat_surface_above_the_datum_is_all_cut() {
        let v = volume_to_datum(&square([5.0; 4]), 2.0).unwrap();
        assert!((v.cut - 300.0).abs() < 1e-9);
        assert_eq!(v.fill, 0.0);
        assert!((v.area - 100.0).abs() < 1e-9);
        let v = volume_to_datum(&square([5.0; 4]), 8.0).unwrap();
        assert!((v.fill - 300.0).abs() < 1e-9 && v.cut == 0.0);
        assert!((v.net() + 300.0).abs() < 1e-9);
    }

    #[test]
    fn a_sloped_plane_through_the_datum_splits_evenly() {
        // z = x - 5: half the square is 5 above the datum at its edge, half 5 below.
        let t = square([-5.0, 5.0, 5.0, -5.0]);
        let v = volume_to_datum(&t, 0.0).unwrap();
        // A prism: cross-section is a triangle of base 5, height 5; length 10.
        assert!((v.cut - 125.0).abs() < 1e-9, "{v:?}");
        assert!((v.fill - 125.0).abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn a_pyramid_has_a_third_of_its_prism() {
        // Apex 12 high over a 10 x 10 base at the datum, in four triangles.
        let pts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(10.0, 10.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(5.0, 5.0, 12.0),
        ];
        let t = Tin::build(&pts, &TinOptions::default()).unwrap();
        let v = volume_to_datum(&t, 0.0).unwrap();
        assert!((v.cut - 100.0 * 12.0 / 3.0).abs() < 1e-9, "{v:?}");
        // Datum halfway up cuts a smaller pyramid: (1/2)^3 of the whole.
        let half = volume_to_datum(&t, 6.0).unwrap();
        assert!((half.cut - 400.0 / 8.0).abs() < 1e-9, "{half:?}");
        assert!((half.fill - (6.0 * 100.0 - (400.0 - 50.0))).abs() < 1e-9, "{half:?}");
    }

    #[test]
    fn grid_volume_between_two_planes() {
        let existing = square([8.0; 4]);
        let design = square([5.0, 5.0, 5.0, 5.0]);
        let v = volume_between(&existing, &design, 0.5).unwrap();
        assert!((v.cut - 300.0).abs() < 1e-6 && v.fill == 0.0, "{v:?}");
        let tilt = square([2.0, 8.0, 8.0, 2.0]);
        let v = volume_between(&tilt, &square([5.0; 4]), 0.1).unwrap();
        assert!((v.cut - 75.0).abs() < 0.5 && (v.fill - 75.0).abs() < 0.5, "{v:?}");
        assert!(volume_between(&existing, &design, 0.0).is_err());
        assert!(volume_between(&existing, &design, 1e-6).is_err(), "a trillion cells are refused");
    }

    #[test]
    fn bad_numbers_are_refused() {
        assert!(volume_to_datum(&square([1.0; 4]), f64::NAN).is_err());
    }
}
