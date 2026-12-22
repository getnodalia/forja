// SPDX-License-Identifier: MIT OR Apache-2.0
//! Building elements: walls, slabs, columns and beams defined by parameters, each an extruded
//! plan profile with a base elevation and a height, plus the doors, windows and voids of a wall.

use forja_geom::Vec2;

use crate::error::{Error, Result, finite, positive};
use crate::geometry::{
    MAX_POLYGON_VERTICES, counter_clockwise, is_ring, path_length, perimeter, point_along, rectangle, require_simple, ring_outlines, signed_area,
    wall_outline,
};

/// What an element is in a building.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Wall,
    Slab,
    Column,
    Beam,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Wall, Kind::Slab, Kind::Column, Kind::Beam];

    /// The name commands, files and reports use.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Wall => "wall",
            Kind::Slab => "slab",
            Kind::Column => "column",
            Kind::Beam => "beam",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// The parameters an element is built from.
#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// A wall of constant `thickness` along a centre line of straight segments.
    Wall { path: Vec<Vec2>, thickness: f64 },
    /// Any simple outline: a slab's boundary, or the plan profile of an imported solid.
    Polygon { outline: Vec<Vec2> },
    /// A rectangular section centred on a point and turned by `rotation` radians.
    Rect { center: Vec2, width: f64, depth: f64, rotation: f64 },
    /// A round section.
    Round { center: Vec2, diameter: f64 },
    /// A member along the straight line `from` to `to`, `width` wide.
    Beam { from: Vec2, to: Vec2, width: f64 },
}

/// The plan section of an element: what is extruded up its height.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    /// A simple polygon, counter-clockwise.
    Polygon(Vec<Vec2>),
    Circle {
        center: Vec2,
        radius: f64,
    },
}

impl Profile {
    pub fn area(&self) -> f64 {
        match self {
            Profile::Polygon(p) => signed_area(p).abs(),
            Profile::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
        }
    }

    pub fn perimeter(&self) -> f64 {
        match self {
            Profile::Polygon(p) => perimeter(p),
            Profile::Circle { radius, .. } => 2.0 * std::f64::consts::PI * radius,
        }
    }
}

/// What an opening in a wall is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningKind {
    Door,
    Window,
    /// A hole with nothing in it.
    Void,
}

impl OpeningKind {
    pub fn name(self) -> &'static str {
        match self {
            OpeningKind::Door => "door",
            OpeningKind::Window => "window",
            OpeningKind::Void => "void",
        }
    }

    pub fn parse(s: &str) -> Option<OpeningKind> {
        [OpeningKind::Door, OpeningKind::Window, OpeningKind::Void].into_iter().find(|k| k.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// A door, window or void cut through a wall.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub kind: OpeningKind,
    pub name: String,
    /// Distance along the wall's centre line from its first point to the opening's first edge.
    pub offset: f64,
    pub width: f64,
    pub height: f64,
    /// Height of the opening's bottom above the wall's base.
    pub sill: f64,
}

impl Opening {
    pub fn area(&self) -> f64 {
        self.width * self.height
    }
}

/// A building element.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub name: String,
    pub material: String,
    /// The storey it belongs to; empty when none.
    pub level: String,
    /// Elevation of the element's base.
    pub z0: f64,
    /// Extrusion height: a wall's or column's height, a slab's thickness, a beam's depth.
    pub height: f64,
    pub form: Form,
    pub openings: Vec<Opening>,
}

/// Largest coordinate, size or elevation accepted, in drawing units.
pub const MAX_EXTENT: f64 = 1.0e9;
/// Most openings in one wall.
pub const MAX_OPENINGS: usize = 1_000;
/// Longest name, material or level.
pub const MAX_TEXT: usize = 255;

fn check_text(what: &str, s: &str) -> Result<()> {
    if s.chars().count() > MAX_TEXT || s.chars().any(char::is_control) {
        return Err(Error::Invalid(format!("{what} must be at most {MAX_TEXT} characters with no control characters")));
    }
    Ok(())
}

fn check_points(what: &str, pts: &[Vec2]) -> Result<()> {
    for p in pts {
        finite(what, p.x)?;
        finite(what, p.y)?;
        if p.x.abs() > MAX_EXTENT || p.y.abs() > MAX_EXTENT {
            return Err(Error::Invalid(format!("{what} is outside ±{MAX_EXTENT}")));
        }
    }
    Ok(())
}

impl Element {
    /// A new element with no name, material or level.
    pub fn new(kind: Kind, form: Form, z0: f64, height: f64) -> Element {
        Element { kind, name: String::new(), material: String::new(), level: String::new(), z0, height, form, openings: Vec::new() }
    }

    /// Error unless every number is finite and in range and the shape can be built.
    pub fn validate(&self) -> Result<()> {
        check_text("the name", &self.name)?;
        check_text("the material", &self.material)?;
        check_text("the level", &self.level)?;
        finite("the base elevation", self.z0)?;
        if self.z0.abs() > MAX_EXTENT {
            return Err(Error::Invalid(format!("the base elevation is outside ±{MAX_EXTENT}")));
        }
        positive("the height", self.height, MAX_EXTENT)?;
        match (&self.kind, &self.form) {
            (Kind::Wall, Form::Wall { .. }) | (Kind::Slab, Form::Polygon { .. }) | (Kind::Beam, Form::Beam { .. }) => {}
            (Kind::Column, Form::Rect { .. } | Form::Round { .. }) => {}
            (_, Form::Polygon { .. }) => {}
            (k, _) => return Err(Error::Invalid(format!("a {} cannot have that shape", k.name()))),
        }
        match &self.form {
            Form::Wall { path, thickness } => {
                check_points("the wall path", path)?;
                positive("the thickness", *thickness, MAX_EXTENT)?;
            }
            Form::Polygon { outline } => {
                check_points("the outline", outline)?;
                if outline.len() < 3 {
                    return Err(Error::Invalid("an outline needs at least three points".into()));
                }
                if outline.len() > MAX_POLYGON_VERTICES {
                    return Err(Error::TooLarge { what: "outline", got: outline.len(), limit: MAX_POLYGON_VERTICES });
                }
            }
            Form::Rect { center, width, depth, rotation } => {
                check_points("the centre", &[*center])?;
                positive("the width", *width, MAX_EXTENT)?;
                positive("the depth", *depth, MAX_EXTENT)?;
                finite("the rotation", *rotation)?;
            }
            Form::Round { center, diameter } => {
                check_points("the centre", &[*center])?;
                positive("the diameter", *diameter, MAX_EXTENT)?;
            }
            Form::Beam { from, to, width } => {
                check_points("the beam ends", &[*from, *to])?;
                positive("the width", *width, MAX_EXTENT)?;
                if from.dist(*to) <= *width * 1e-6 {
                    return Err(Error::Geometry("a beam needs two different end points".into()));
                }
            }
        }
        // Building the profile checks the outline is a simple polygon of some area.
        let profile = self.profile()?;
        if profile.area().is_nan() || profile.area() <= 0.0 || !profile.area().is_finite() {
            return Err(Error::Geometry("the element has no area".into()));
        }
        self.validate_openings()
    }

    /// Moves the element by `(dx, dy)` in plan and `dz` in elevation.
    pub fn translate(&mut self, dx: f64, dy: f64, dz: f64) {
        let d = Vec2::new(dx, dy);
        self.z0 += dz;
        match &mut self.form {
            Form::Wall { path, .. } => path.iter_mut().for_each(|p| *p += d),
            Form::Polygon { outline } => outline.iter_mut().for_each(|p| *p += d),
            Form::Rect { center, .. } | Form::Round { center, .. } => *center += d,
            Form::Beam { from, to, .. } => {
                *from += d;
                *to += d;
            }
        }
    }

    /// The plan section.
    pub fn profile(&self) -> Result<Profile> {
        Ok(match &self.form {
            Form::Wall { path, thickness } => Profile::Polygon(wall_outline(path, *thickness)?),
            Form::Polygon { outline } => {
                require_simple("the outline", outline)?;
                Profile::Polygon(counter_clockwise(outline.clone()))
            }
            Form::Rect { center, width, depth, rotation } => Profile::Polygon(rectangle(*center, *width, *depth, *rotation)),
            Form::Round { center, diameter } => Profile::Circle { center: *center, radius: diameter / 2.0 },
            Form::Beam { from, to, width } => {
                let d = *to - *from;
                Profile::Polygon(rectangle(from.mid(*to), d.len(), *width, d.angle()))
            }
        })
    }

    /// The outer and the inner outline of a ring of walls; `None` for everything else.
    pub fn ring(&self) -> Option<(Vec<Vec2>, Vec<Vec2>)> {
        match &self.form {
            Form::Wall { path, thickness } if is_ring(path) => ring_outlines(path, *thickness).ok(),
            _ => None,
        }
    }

    /// The centre line of a wall or beam, or `None` for the other elements.
    pub fn axis(&self) -> Option<Vec<Vec2>> {
        match &self.form {
            Form::Wall { path, .. } => Some(path.clone()),
            Form::Beam { from, to, .. } => Some(vec![*from, *to]),
            _ => None,
        }
    }

    /// Length of the centre line (walls and beams), else 0.
    pub fn length(&self) -> f64 {
        self.axis().map_or(0.0, |a| path_length(&a))
    }

    /// Thickness of a wall or width of a beam, else 0.
    pub fn width(&self) -> f64 {
        match &self.form {
            Form::Wall { thickness, .. } => *thickness,
            Form::Beam { width, .. } => *width,
            _ => 0.0,
        }
    }

    fn validate_openings(&self) -> Result<()> {
        if self.openings.is_empty() {
            return Ok(());
        }
        let Form::Wall { path, thickness } = &self.form else {
            return Err(Error::Invalid("only a wall can have openings".into()));
        };
        if self.openings.len() > MAX_OPENINGS {
            return Err(Error::TooLarge { what: "openings", got: self.openings.len(), limit: MAX_OPENINGS });
        }
        let _ = thickness;
        // Where each segment starts along the path.
        let mut starts = Vec::with_capacity(path.len());
        let mut at = 0.0;
        for w in path.windows(2) {
            starts.push(at);
            at += w[0].dist(w[1]);
        }
        starts.push(at);
        for (i, o) in self.openings.iter().enumerate() {
            let n = i + 1;
            check_text("an opening's name", &o.name)?;
            finite("an opening's offset", o.offset)?;
            finite("an opening's sill", o.sill)?;
            positive("an opening's width", o.width, MAX_EXTENT)?;
            positive("an opening's height", o.height, MAX_EXTENT)?;
            if o.offset < 0.0 || o.sill < 0.0 {
                return Err(Error::Geometry(format!("opening {n}: the offset and the sill cannot be negative")));
            }
            if o.sill + o.height > self.height + 1e-9 {
                return Err(Error::Geometry(format!("opening {n} is taller than the wall (sill + height {} > {})", o.sill + o.height, self.height)));
            }
            let end = o.offset + o.width;
            let tol = 1e-9 * at.max(1.0);
            let segment = starts.windows(2).position(|s| o.offset >= s[0] - tol && end <= s[1] + tol);
            if segment.is_none() {
                return Err(Error::Geometry(format!(
                    "opening {n} does not fit inside one straight part of the wall (offset {}, width {}; the wall is {:.3} long)",
                    o.offset, o.width, at
                )));
            }
            for (j, other) in self.openings.iter().enumerate().take(i) {
                let overlap_x = o.offset < other.offset + other.width - tol && other.offset < end - tol;
                let overlap_z = o.sill < other.sill + other.height - tol && other.sill < o.sill + o.height - tol;
                if overlap_x && overlap_z {
                    return Err(Error::Geometry(format!("openings {} and {n} overlap", j + 1)));
                }
            }
        }
        Ok(())
    }

    /// Where opening `o` sits in plan: the centre of its footprint on the wall's centre line and
    /// the wall's direction there.
    pub fn opening_position(&self, o: &Opening) -> Option<(Vec2, Vec2)> {
        let Form::Wall { path, .. } = &self.form else { return None };
        point_along(path, o.offset + o.width / 2.0)
    }

    /// The footprint of an opening: the wall's thickness by the opening's width.
    pub fn opening_footprint(&self, o: &Opening) -> Option<Vec<Vec2>> {
        let (c, d) = self.opening_position(o)?;
        Some(rectangle(c, o.width, self.width(), d.angle()))
    }
}

/// How a door opens, seen along the direction of its wall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swing {
    /// Hinged at the opening's far edge instead of its first.
    pub far_hinge: bool,
    /// Opens to the right of the wall's direction instead of the left.
    pub right: bool,
}

/// The plan symbol of a door: its leaf, open, and the arc it sweeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoorSymbol {
    pub hinge: Vec2,
    pub leaf_end: Vec2,
    /// The arc about the hinge, counter-clockwise, in radians.
    pub start: f64,
    pub end: f64,
}

impl Element {
    /// The symbol of door `o`, hinged on the wall's face on the side it opens to.
    pub fn door_symbol(&self, o: &Opening, swing: Swing) -> Option<DoorSymbol> {
        let (c, d) = self.opening_position(o)?;
        let left = Vec2::new(-d.y, d.x);
        let out = if swing.right { left * -1.0 } else { left };
        let along = if swing.far_hinge { d * -1.0 } else { d };
        let hinge = c - along * (o.width / 2.0) + out * (self.width() / 2.0);
        let (open, shut) = (out.angle(), along.angle());
        let (start, end) = if along.cross(out) > 0.0 { (shut, open) } else { (open, shut) };
        Some(DoorSymbol { hinge, leaf_end: hinge + out * o.width, start, end })
    }

    /// The glass of window `o`: a line along the middle of the wall.
    pub fn glass_line(&self, o: &Opening) -> Option<(Vec2, Vec2)> {
        let (c, d) = self.opening_position(o)?;
        let half = d * (o.width / 2.0);
        Some((c - half, c + half))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn wall() -> Element {
        Element::new(Kind::Wall, Form::Wall { path: vec![v(0.0, 0.0), v(6.0, 0.0), v(6.0, 4.0)], thickness: 0.2 }, 0.0, 2.7)
    }

    #[test]
    fn translating_moves_the_outline_and_the_base() {
        let mut w = wall();
        let before = w.profile().unwrap();
        w.translate(3.0, -2.0, 1.5);
        assert_eq!(w.z0, 1.5);
        let (Profile::Polygon(a), Profile::Polygon(b)) = (before, w.profile().unwrap()) else { panic!("polygons") };
        for (p, q) in a.iter().zip(&b) {
            assert!((q.x - p.x - 3.0).abs() < 1e-12 && (q.y - p.y + 2.0).abs() < 1e-12);
        }
    }

    #[test]
    fn a_door_swings_from_its_hinge_to_the_other_jamb() {
        let w = wall();
        let o = Opening { kind: OpeningKind::Door, name: String::new(), offset: 1.0, width: 0.9, height: 2.1, sill: 0.0 };
        for (swing, hinge, leaf) in [
            (Swing::default(), v(1.0, 0.1), v(1.0, 1.0)),
            (Swing { far_hinge: true, right: false }, v(1.9, 0.1), v(1.9, 1.0)),
            (Swing { far_hinge: false, right: true }, v(1.0, -0.1), v(1.0, -1.0)),
            (Swing { far_hinge: true, right: true }, v(1.9, -0.1), v(1.9, -1.0)),
        ] {
            let s = w.door_symbol(&o, swing).unwrap();
            assert!(s.hinge.near(hinge, 1e-12) && s.leaf_end.near(leaf, 1e-12), "{s:?}");
            let sweep = (s.end - s.start).rem_euclid(std::f64::consts::TAU);
            assert!((sweep - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "a quarter turn: {s:?}");
        }
    }

    #[test]
    fn valid_wall_builds() {
        assert!(wall().validate().is_ok());
    }

    #[test]
    fn hostile_numbers_are_refused() {
        let mut w = wall();
        w.height = f64::NAN;
        assert!(w.validate().is_err());
        let mut w = wall();
        w.height = 0.0;
        assert!(w.validate().is_err());
        let mut w = wall();
        w.form = Form::Wall { path: vec![v(0.0, 0.0), v(f64::INFINITY, 0.0)], thickness: 0.2 };
        assert!(w.validate().is_err());
        let mut w = wall();
        w.form = Form::Wall { path: vec![v(0.0, 0.0), v(1.0e12, 0.0)], thickness: 0.2 };
        assert!(w.validate().is_err());
        let mut w = wall();
        w.name = "line\nbreak".into();
        assert!(w.validate().is_err());
    }

    #[test]
    fn a_kind_cannot_take_the_wrong_shape() {
        let e = Element::new(Kind::Wall, Form::Round { center: v(0.0, 0.0), diameter: 0.4 }, 0.0, 3.0);
        assert!(e.validate().is_err());
    }

    #[test]
    fn openings_must_fit_and_not_overlap() {
        let door = |offset, width| Opening { kind: OpeningKind::Door, name: String::new(), offset, width, height: 2.1, sill: 0.0 };
        let mut w = wall();
        w.openings = vec![door(1.0, 0.9)];
        assert!(w.validate().is_ok());
        // Straddles the corner at 6 m.
        w.openings = vec![door(5.5, 1.0)];
        assert!(w.validate().is_err());
        // Overlaps the first door.
        w.openings = vec![door(1.0, 0.9), door(1.5, 0.9)];
        assert!(w.validate().is_err());
        // Taller than the wall.
        w.openings = vec![Opening { height: 3.0, ..door(1.0, 0.9) }];
        assert!(w.validate().is_err());
        // A window above a door in the same place is fine.
        w.openings = vec![door(1.0, 0.9), Opening { kind: OpeningKind::Window, sill: 2.2, height: 0.4, ..door(1.0, 0.9) }];
        assert!(w.validate().is_ok());
        // Not on a column.
        let mut c = Element::new(Kind::Column, Form::Rect { center: v(0.0, 0.0), width: 0.3, depth: 0.3, rotation: 0.0 }, 0.0, 3.0);
        c.openings = vec![door(0.0, 0.1)];
        assert!(c.validate().is_err());
    }

    #[test]
    fn beam_profile_follows_its_axis() {
        let b = Element::new(Kind::Beam, Form::Beam { from: v(0.0, 0.0), to: v(0.0, 5.0), width: 0.3 }, 2.5, 0.5);
        assert!(b.validate().is_ok());
        assert!((b.profile().unwrap().area() - 1.5).abs() < 1e-12);
        assert!((b.length() - 5.0).abs() < 1e-12);
        let degenerate = Element::new(Kind::Beam, Form::Beam { from: v(1.0, 1.0), to: v(1.0, 1.0), width: 0.3 }, 0.0, 0.5);
        assert!(degenerate.validate().is_err());
    }

    #[test]
    fn kind_names_round_trip() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.name()), Some(k));
        }
        assert_eq!(Kind::parse(" WALL "), Some(Kind::Wall));
        assert_eq!(Kind::parse("roof"), None);
    }
}
