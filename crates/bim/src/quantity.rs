// SPDX-License-Identifier: MIT OR Apache-2.0
//! Quantities of building elements: lengths, areas and volumes, and the takeoff that groups them.
//!
//! Everything is computed from the same parameters the element is drawn and exported from, in
//! the drawing's units (lengths, squares, cubes); [`Row::scaled`] converts to metres. Openings
//! are deducted in full from a wall's side area and volume, whatever their size.

use std::collections::BTreeMap;

use crate::element::{Element, Form, Kind};
use crate::error::Result;
use crate::geometry::perimeter;

/// The quantities of one element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quantities {
    /// Length of a wall's or beam's centre line; a column's height.
    pub length: f64,
    pub height: f64,
    /// A wall's thickness or a beam's width.
    pub width: f64,
    /// Plan area: what the element covers (a slab's area, a column's section).
    pub footprint_area: f64,
    pub perimeter: f64,
    /// The area of the element's sides: a wall's length by its height.
    pub gross_side_area: f64,
    /// `gross_side_area` less the openings.
    pub net_side_area: f64,
    pub openings_area: f64,
    pub openings: usize,
    pub gross_volume: f64,
    /// `gross_volume` less the openings.
    pub net_volume: f64,
}

impl Quantities {
    /// The area a budget measures: a wall's net side area, the plan area of everything else.
    pub fn area(&self, kind: Kind) -> f64 {
        if kind == Kind::Wall { self.net_side_area } else { self.footprint_area }
    }
}

/// The quantities of `e` (which is validated first).
pub fn quantities(e: &Element) -> Result<Quantities> {
    e.validate()?;
    let profile = e.profile()?;
    let footprint = profile.area();
    let outline = e.ring().map_or_else(|| profile.perimeter(), |(outer, inner)| perimeter(&outer) + perimeter(&inner));
    let mut q = Quantities {
        height: e.height,
        width: e.width(),
        footprint_area: footprint,
        perimeter: outline,
        gross_volume: footprint * e.height,
        ..Quantities::default()
    };
    match &e.form {
        Form::Wall { thickness, .. } => {
            q.length = e.length();
            q.gross_side_area = q.length * e.height;
            q.openings = e.openings.len();
            q.openings_area = e.openings.iter().map(|o| o.area()).sum();
            q.net_side_area = (q.gross_side_area - q.openings_area).max(0.0);
            q.net_volume = (q.gross_volume - q.openings_area * thickness).max(0.0);
        }
        _ => {
            q.length = match e.kind {
                Kind::Column => e.height,
                Kind::Beam => e.length(),
                _ => 0.0,
            };
            q.gross_side_area = outline * e.height;
            q.net_side_area = q.gross_side_area;
            q.net_volume = q.gross_volume;
        }
    }
    Ok(q)
}

/// One line of a takeoff: the elements of a kind (and material and level, when grouped by them).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    pub material: String,
    pub level: String,
    pub count: usize,
    pub length: f64,
    /// Wall side area net of openings; plan area for the rest.
    pub area: f64,
    pub plan_area: f64,
    pub volume: f64,
}

impl Row {
    /// The row with lengths, areas and volumes multiplied by `metres` (per drawing unit), squared and cubed.
    pub fn scaled(&self, metres: f64) -> Row {
        Row {
            length: self.length * metres,
            area: self.area * metres * metres,
            plan_area: self.plan_area * metres * metres,
            volume: self.volume * metres * metres * metres,
            ..self.clone()
        }
    }
}

/// The takeoff of `elements`, one row per kind and, when asked, per material and per level,
/// ordered by kind, then material, then level. An element that fails validation is an error
/// naming it (`index`).
pub fn takeoff(elements: &[Element], by_material: bool, by_level: bool) -> Result<Vec<Row>> {
    let mut rows: BTreeMap<(Kind, String, String), Row> = BTreeMap::new();
    for (i, e) in elements.iter().enumerate() {
        let q = quantities(e).map_err(|err| crate::Error::Invalid(format!("element {}: {err}", i + 1)))?;
        let material = if by_material { e.material.clone() } else { String::new() };
        let level = if by_level { e.level.clone() } else { String::new() };
        let row = rows.entry((e.kind, material.clone(), level.clone())).or_insert(Row {
            kind: e.kind,
            material,
            level,
            count: 0,
            length: 0.0,
            area: 0.0,
            plan_area: 0.0,
            volume: 0.0,
        });
        row.count += 1;
        row.length += q.length;
        row.area += q.area(e.kind);
        row.plan_area += q.footprint_area;
        row.volume += q.net_volume;
    }
    Ok(rows.into_values().collect())
}

/// A cell of a CSV file: quoted when it needs to be, and defused when a spreadsheet would read it
/// as a formula.
pub fn csv_cell(s: &str) -> String {
    let danger = s.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let s = if danger { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

/// The takeoff as CSV text with a header line; numbers use a point and `decimals` places.
pub fn takeoff_csv(rows: &[Row], decimals: usize) -> String {
    let mut out = String::from("kind,material,level,count,length,area,plan_area,volume\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{:.d$},{:.d$},{:.d$},{:.d$}\n",
            r.kind.name(),
            csv_cell(&r.material),
            csv_cell(&r.level),
            r.count,
            r.length,
            r.area,
            r.plan_area,
            r.volume,
            d = decimals
        ));
    }
    out
}

/// Perimeter of a polygon, re-exported for callers that draw outlines.
pub fn outline_perimeter(p: &[forja_geom::Vec2]) -> f64 {
    perimeter(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{Opening, OpeningKind};
    use forja_geom::Vec2;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn wall(path: Vec<Vec2>, t: f64, h: f64) -> Element {
        Element::new(Kind::Wall, Form::Wall { path, thickness: t }, 0.0, h)
    }

    #[test]
    fn straight_wall_quantities_are_exact() {
        let q = quantities(&wall(vec![v(0.0, 0.0), v(10.0, 0.0)], 0.2, 3.0)).unwrap();
        assert!((q.length - 10.0).abs() < 1e-12);
        assert!((q.gross_side_area - 30.0).abs() < 1e-12);
        assert!((q.gross_volume - 6.0).abs() < 1e-12);
        assert!((q.footprint_area - 2.0).abs() < 1e-12);
    }

    #[test]
    fn openings_come_off_area_and_volume() {
        let mut w = wall(vec![v(0.0, 0.0), v(10.0, 0.0)], 0.2, 3.0);
        w.openings = vec![
            Opening { kind: OpeningKind::Door, name: "D1".into(), offset: 1.0, width: 1.0, height: 2.0, sill: 0.0 },
            Opening { kind: OpeningKind::Window, name: "W1".into(), offset: 4.0, width: 1.5, height: 1.2, sill: 0.9 },
        ];
        let q = quantities(&w).unwrap();
        assert!((q.openings_area - 3.8).abs() < 1e-12);
        assert!((q.net_side_area - 26.2).abs() < 1e-12);
        assert!((q.net_volume - (6.0 - 3.8 * 0.2)).abs() < 1e-12);
        assert_eq!(q.openings, 2);
    }

    #[test]
    fn column_beam_and_slab() {
        let col = Element::new(Kind::Column, Form::Rect { center: v(0.0, 0.0), width: 0.4, depth: 0.5, rotation: 0.7 }, 0.0, 3.0);
        let q = quantities(&col).unwrap();
        assert!((q.net_volume - 0.6).abs() < 1e-12 && (q.length - 3.0).abs() < 1e-12);
        let round = Element::new(Kind::Column, Form::Round { center: v(0.0, 0.0), diameter: 0.5 }, 0.0, 3.0);
        let q = quantities(&round).unwrap();
        assert!((q.footprint_area - std::f64::consts::PI * 0.0625).abs() < 1e-12);
        let beam = Element::new(Kind::Beam, Form::Beam { from: v(0.0, 0.0), to: v(6.0, 0.0), width: 0.3 }, 2.5, 0.5);
        assert!((quantities(&beam).unwrap().net_volume - 0.9).abs() < 1e-12);
        let slab = Element::new(Kind::Slab, Form::Polygon { outline: vec![v(0.0, 0.0), v(5.0, 0.0), v(5.0, 4.0), v(0.0, 4.0)] }, 0.0, 0.25);
        let q = quantities(&slab).unwrap();
        assert!((q.footprint_area - 20.0).abs() < 1e-12 && (q.net_volume - 5.0).abs() < 1e-12);
        assert!((q.perimeter - 18.0).abs() < 1e-12);
    }

    #[test]
    fn takeoff_groups_and_scales() {
        let mut a = wall(vec![v(0.0, 0.0), v(10.0, 0.0)], 0.2, 3.0);
        a.material = "Brick".into();
        a.level = "L1".into();
        let mut b = a.clone();
        b.level = "L2".into();
        let c = Element::new(Kind::Column, Form::Rect { center: v(0.0, 0.0), width: 0.4, depth: 0.4, rotation: 0.0 }, 0.0, 3.0);
        let all = [a, b, c];
        let by_kind = takeoff(&all, false, false).unwrap();
        assert_eq!(by_kind.len(), 2);
        assert_eq!((by_kind[0].kind, by_kind[0].count), (Kind::Wall, 2));
        assert!((by_kind[0].volume - 12.0).abs() < 1e-12);
        let by_level = takeoff(&all, true, true).unwrap();
        assert_eq!(by_level.len(), 3);
        // Millimetres to metres: a 10000 mm wall is 10 m, its volume cubes the scale.
        let mm = Row { length: 10_000.0, area: 3.0e7, plan_area: 2.0e6, volume: 6.0e9, ..by_kind[0].clone() }.scaled(0.001);
        assert!((mm.length - 10.0).abs() < 1e-9 && (mm.area - 30.0).abs() < 1e-9 && (mm.volume - 6.0).abs() < 1e-9);
    }

    #[test]
    fn an_invalid_element_names_itself() {
        let bad = Element::new(Kind::Wall, Form::Wall { path: vec![v(0.0, 0.0), v(1.0, 0.0)], thickness: -1.0 }, 0.0, 3.0);
        let e = takeoff(&[bad], false, false).unwrap_err().to_string();
        assert!(e.starts_with("element 1:"), "{e}");
    }

    #[test]
    fn csv_cells_are_quoted_and_defused() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_cell("-1+1"), "'-1+1");
    }
}
