//! The current user coordinate system (UCS) of a 2D drawing: an origin and a rotation about Z.
//!
//! Forja draws on the XY plane, so a UCS is a point and an angle (AutoCAD's `UCS` options that
//! tilt the plane, ZAxis, X and Y rotation, are refused rather than half-honoured). Typed points,
//! the polar angle of `@d<a`, the readout and the grid are read in it; clicked points, snaps and
//! everything stored in the drawing stay in world coordinates.

use forja_doc::Ucs;
use forja_geom::{Vec2, Vec3};

/// Tolerance for treating a saved axis as lying in the XY plane.
const PLANE_TOL: f64 = 1e-9;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurrentUcs {
    /// The saved name this system was restored from or saved as; `None` for World or unnamed.
    pub name: Option<String>,
    pub origin: Vec2,
    /// Rotation of the UCS X axis from the world X axis, in radians, counterclockwise.
    pub angle: f64,
}

impl CurrentUcs {
    /// The World coordinate system.
    pub fn world() -> Self {
        Self::default()
    }

    pub fn is_world(&self) -> bool {
        self.origin == Vec2::ZERO && self.angle == 0.0
    }

    /// A UCS point (typed coordinates) as a world point.
    pub fn to_world(&self, p: Vec2) -> Vec2 {
        self.origin + p.rotate(self.angle)
    }

    /// A UCS displacement as a world displacement (origin does not apply).
    pub fn vector_to_world(&self, v: Vec2) -> Vec2 {
        v.rotate(self.angle)
    }

    /// A world point as UCS coordinates (the readout).
    pub fn from_world(&self, p: Vec2) -> Vec2 {
        (p - self.origin).rotate(-self.angle)
    }

    /// A UCS direction in radians as a world direction.
    pub fn angle_to_world(&self, a: f64) -> f64 {
        a + self.angle
    }

    /// `f(base, p)` computed in the UCS axes: both points are turned so the UCS X axis lies along
    /// world X, `f` runs there, and its answer is turned back. For aids that only depend on
    /// directions and distances from `base` (ortho), which makes them follow a turned UCS.
    pub fn about(&self, base: Vec2, p: Vec2, f: impl FnOnce(Vec2, Vec2) -> Vec2) -> Vec2 {
        if self.angle == 0.0 || !self.angle.is_finite() {
            return f(base, p);
        }
        let r = f(base.rotate(-self.angle), p.rotate(-self.angle)).rotate(self.angle);
        if r.is_finite() { r } else { p }
    }

    /// The system through three points: the new origin, a point on the positive X axis and a point
    /// on the positive Y side (AutoCAD's 3point). The Y point only fixes handedness: a mirrored
    /// system is refused, as the drawing plane cannot flip.
    pub fn from_three_points(origin: Vec2, on_x: Vec2, on_y: Vec2) -> Result<Self, String> {
        let x = on_x - origin;
        if !(x.is_finite() && on_y.is_finite()) || x.len() < 1e-12 {
            return Err("the X axis point coincides with the origin".into());
        }
        let y = on_y - origin;
        if x.cross(y).abs() < 1e-12 * x.len() * y.len().max(1e-300) {
            return Err("the three points are collinear".into());
        }
        if x.cross(y) < 0.0 {
            return Err("the Y point lies on the clockwise side: a mirrored UCS is not supported in 2D".into());
        }
        Ok(Self { name: None, origin, angle: x.angle() })
    }

    /// A saved UCS from the drawing's table. Axes out of the XY plane are refused.
    pub fn from_saved(u: &Ucs) -> Result<Self, String> {
        let (x, y) = (u.x_axis, u.y_axis);
        if x.z.abs() > PLANE_TOL || y.z.abs() > PLANE_TOL || !x.is_finite() || !y.is_finite() || !u.origin.is_finite() {
            return Err(format!("UCS \"{}\" is not parallel to the XY plane (3D systems are not supported)", u.name));
        }
        if x.xy().len() < 1e-12 {
            return Err(format!("UCS \"{}\" has no X axis", u.name));
        }
        if x.xy().cross(y.xy()) <= 0.0 {
            return Err(format!("UCS \"{}\" is mirrored or degenerate", u.name));
        }
        Ok(Self { name: Some(u.name.clone()), origin: u.origin.xy(), angle: x.xy().angle() })
    }

    /// The system a drawing was saved with (UCSORG, UCSXDIR, UCSYDIR, UCSNAME); World when the
    /// header has none or it is tilted, mirrored or not finite.
    pub fn from_header(d: &forja_doc::Drawing) -> Self {
        let (Some(origin), Some(x), Some(y)) = (d.header.point("UCSORG"), d.header.point("UCSXDIR"), d.header.point("UCSYDIR")) else {
            return Self::world();
        };
        let name = match d.header.get("UCSNAME") {
            Some(forja_doc::HVal::Str(n)) if !n.trim().is_empty() => n.trim().to_string(),
            _ => String::new(),
        };
        Self::from_saved(&Ucs { name: name.clone(), origin, x_axis: x, y_axis: y })
            .map(|u| Self { name: (!name.is_empty()).then_some(name), ..u })
            .unwrap_or_default()
    }

    /// This system as a named table entry.
    pub fn to_saved(&self, name: &str) -> Ucs {
        let x = Vec2::from_angle(self.angle);
        Ucs { name: name.to_string(), origin: self.origin.to3(0.0), x_axis: x.to3(0.0), y_axis: x.perp().to3(0.0) }
    }

    /// The saved origin and axes of the table entry as a [`Vec3`] triple, for DXF.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let x = Vec2::from_angle(self.angle);
        (self.origin.to3(0.0), x.to3(0.0), x.perp().to3(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn near(a: Vec2, b: Vec2) -> bool {
        a.near(b, 1e-9)
    }

    #[test]
    fn world_changes_nothing() {
        let w = CurrentUcs::world();
        assert!(w.is_world());
        assert_eq!(w.to_world(Vec2::new(3.0, 4.0)), Vec2::new(3.0, 4.0));
        assert_eq!(w.from_world(Vec2::new(3.0, 4.0)), Vec2::new(3.0, 4.0));
    }

    #[test]
    fn typed_coordinates_are_rotated_and_shifted_and_read_back() {
        let u = CurrentUcs { name: None, origin: Vec2::new(10.0, 5.0), angle: FRAC_PI_2 };
        assert!(near(u.to_world(Vec2::new(2.0, 0.0)), Vec2::new(10.0, 7.0)), "UCS X points along world Y");
        assert!(near(u.to_world(Vec2::new(0.0, 3.0)), Vec2::new(7.0, 5.0)), "UCS Y points along world -X");
        for p in [Vec2::new(1.0, 2.0), Vec2::new(-7.5, 3.25)] {
            assert!(near(u.from_world(u.to_world(p)), p));
        }
        assert!(near(u.vector_to_world(Vec2::new(1.0, 0.0)), Vec2::new(0.0, 1.0)), "a displacement ignores the origin");
        assert!((u.angle_to_world(0.0) - FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn three_points_give_origin_and_angle() {
        let u = CurrentUcs::from_three_points(Vec2::new(1.0, 1.0), Vec2::new(2.0, 2.0), Vec2::new(0.0, 2.0)).unwrap();
        assert!((u.angle - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
        assert_eq!(u.origin, Vec2::new(1.0, 1.0));
    }

    #[test]
    fn three_points_refuse_degenerate_and_mirrored_input() {
        let o = Vec2::ZERO;
        assert!(CurrentUcs::from_three_points(o, o, Vec2::new(0.0, 1.0)).is_err(), "no X axis");
        assert!(CurrentUcs::from_three_points(o, Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0)).is_err(), "collinear");
        assert!(CurrentUcs::from_three_points(o, Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0)).is_err(), "mirrored");
        assert!(CurrentUcs::from_three_points(o, Vec2::new(f64::NAN, 0.0), Vec2::new(0.0, 1.0)).is_err(), "not finite");
    }

    #[test]
    fn a_saved_system_round_trips_and_a_tilted_one_is_refused() {
        let u = CurrentUcs { name: None, origin: Vec2::new(4.0, -2.0), angle: 0.5 };
        let saved = u.to_saved("Plate");
        let back = CurrentUcs::from_saved(&saved).unwrap();
        assert_eq!(back.name.as_deref(), Some("Plate"));
        assert!(near(back.origin, u.origin) && (back.angle - 0.5).abs() < 1e-12);
        let mut tilted = saved.clone();
        tilted.y_axis = Vec3::new(0.0, 0.0, 1.0);
        assert!(CurrentUcs::from_saved(&tilted).unwrap_err().contains("not parallel"));
        let mut mirrored = saved;
        mirrored.y_axis = Vec3::new(mirrored.x_axis.y, -mirrored.x_axis.x, 0.0);
        assert!(CurrentUcs::from_saved(&mirrored).is_err());
    }
}
