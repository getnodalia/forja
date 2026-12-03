//! Built-in drawing templates: starting points drawn in code (original Forja content) with the
//! layers, linetypes, units, title block and annotation a discipline starts from. NEW takes one
//! as `template: "builtin:<id>"`; the Start page lists them.

use forja_doc::{Common, Drawing, EntityKind, Point, Space};
use forja_geom::{PolyVertex, Vec2};

use crate::cmd::helpers::{circle, line, lwpoly, rect_vertices, v3};
use crate::sample::{layer, on, text};

/// What a template name starts with in the `template` parameter of NEW.
pub const PREFIX: &str = "builtin:";

/// A template shipped with Forja.
pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    /// One line on what it starts with.
    pub detail: &'static str,
    /// The shared CAD icon the Start page uses for it.
    pub icon: &'static str,
    pub build: fn() -> Drawing,
}

/// The templates, in the order the Start page lists them.
pub const BUILTIN: &[Builtin] = &[
    Builtin { id: "mechanical-a3", name: "Mechanical, A3", detail: "ISO sheet in mm with a title block", icon: "dimension", build: mechanical_a3 },
    Builtin { id: "architecture", name: "Architecture plan", detail: "Metric, structural grid and layers", icon: "layout", build: architecture },
    Builtin { id: "civil-site", name: "Civil site plan", detail: "Metres, survey grid and C-layers", icon: "line", build: civil_site },
    Builtin { id: "electrical-a3", name: "Electrical, A3", detail: "Single-line sheet with symbols", icon: "dimension", build: electrical_a3 },
];

/// The template `id` names (with or without the `builtin:` prefix).
pub fn find(id: &str) -> Option<&'static Builtin> {
    let id = id.strip_prefix(PREFIX).unwrap_or(id);
    BUILTIN.iter().find(|b| b.id == id)
}

fn add(d: &mut Drawing, c: Common, k: EntityKind) {
    let _ = d.add(&Space::Model, c, k);
}

fn centered(d: &mut Drawing, at: Vec2, h: f64, s: &str, layer: &str) {
    // A TEXT's insertion is its lower left corner: shift by half an average glyph run.
    let width = s.chars().count() as f64 * h * 0.6;
    add(d, on(layer), text(at - Vec2::new(width / 2.0, h / 2.0), h, s));
}

/// North arrow: a ring, a half-filled needle and an N above it.
fn north_arrow(d: &mut Drawing, at: Vec2, r: f64, layer: &str) {
    add(d, on(layer), circle(at, r));
    let needle = vec![
        PolyVertex::new(at + Vec2::new(0.0, r * 1.25)),
        PolyVertex::new(at + Vec2::new(-r * 0.45, -r * 0.7)),
        PolyVertex::new(at + Vec2::new(0.0, -r * 0.3)),
    ];
    add(d, on(layer), lwpoly(needle, true));
    let right = vec![
        PolyVertex::new(at + Vec2::new(0.0, r * 1.25)),
        PolyVertex::new(at + Vec2::new(r * 0.45, -r * 0.7)),
        PolyVertex::new(at + Vec2::new(0.0, -r * 0.3)),
    ];
    add(d, on(layer), lwpoly(right, true));
    centered(d, at + Vec2::new(0.0, r * 1.25 + r * 0.45), r * 0.5, "N", layer);
}

/// A scale bar of `segments` blocks of `step` drawing units, starting at `at`.
fn scale_bar(d: &mut Drawing, at: Vec2, step: f64, segments: usize, h: f64, unit: &str, layer: &str) {
    for i in 0..segments {
        let x = at.x + step * i as f64;
        add(d, on(layer), lwpoly(rect_vertices(Vec2::new(x, at.y), Vec2::new(x + step, at.y + h)), true));
        if i % 2 == 0 {
            add(d, on(layer), line(Vec2::new(x, at.y + h / 2.0), Vec2::new(x + step, at.y + h / 2.0)));
        }
        centered(d, Vec2::new(x, at.y - h), h * 0.9, &format!("{}", step * i as f64), layer);
    }
    let end = at.x + step * segments as f64;
    centered(d, Vec2::new(end, at.y - h), h * 0.9, &format!("{} {unit}", step * segments as f64), layer);
}

/// A drawing sheet with a frame (wider on the binding side) and a title block at the lower right.
fn sheet(d: &mut Drawing, w: f64, h: f64, title: &str, scale: &str) {
    let (left, edge) = (20.0, 10.0);
    add(d, on("BORDER"), lwpoly(rect_vertices(Vec2::ZERO, Vec2::new(w, h)), true));
    let (x0, y0, x1, y1) = (left, edge, w - edge, h - edge);
    add(d, on("TITLE"), lwpoly(rect_vertices(Vec2::new(x0, y0), Vec2::new(x1, y1)), true));
    // Centring marks on the middle of each edge.
    for (a, b) in [
        (Vec2::new(w / 2.0, 0.0), Vec2::new(w / 2.0, edge)),
        (Vec2::new(w / 2.0, h - edge), Vec2::new(w / 2.0, h)),
        (Vec2::new(0.0, h / 2.0), Vec2::new(left, h / 2.0)),
        (Vec2::new(w - edge, h / 2.0), Vec2::new(w, h / 2.0)),
    ] {
        add(d, on("BORDER"), line(a, b));
    }
    // Title block: 180 x 56 with a wide title cell above four small ones.
    let (bw, bh) = (180.0, 56.0);
    let (bx, by) = (x1 - bw, y0);
    add(d, on("TITLE"), lwpoly(rect_vertices(Vec2::new(bx, by), Vec2::new(x1, by + bh)), true));
    add(d, on("TITLE"), line(Vec2::new(bx, by + 36.0), Vec2::new(x1, by + 36.0)));
    add(d, on("TITLE"), line(Vec2::new(bx, by + 18.0), Vec2::new(x1, by + 18.0)));
    for k in 1..4 {
        let x = bx + bw / 4.0 * f64::from(k);
        add(d, on("TITLE"), line(Vec2::new(x, by), Vec2::new(x, by + 36.0)));
    }
    let cell = bw / 4.0;
    let labels = [
        ("DRAWN", 0.0, 18.0),
        ("CHECKED", 1.0, 18.0),
        ("DATE", 2.0, 18.0),
        ("SHEET", 3.0, 18.0),
        ("SCALE", 0.0, 0.0),
        ("REVISION", 1.0, 0.0),
        ("SIZE", 2.0, 0.0),
        ("STATUS", 3.0, 0.0),
    ];
    for (label, col, row) in labels {
        add(d, on("TITLE"), text(Vec2::new(bx + cell * col + 2.0, by + row + 13.0), 2.0, label));
    }
    add(d, on("TITLE"), text(Vec2::new(bx + 2.0, by + 6.0), 3.5, scale));
    add(d, on("TITLE"), text(Vec2::new(bx + cell * 2.0 + 2.0, by + 6.0), 3.5, if w > 500.0 { "A2" } else { "A3" }));
    add(d, on("TITLE"), text(Vec2::new(bx + 2.0, by + 41.0), 2.0, "TITLE"));
    add(d, on("TITLE"), text(Vec2::new(bx + 2.0, by + 46.0), 5.0, title));
    add(d, on("TITLE"), text(Vec2::new(bx + 2.0, by + 52.0), 2.0, "FORJA"));
}

fn setup(d: &mut Drawing, layers: &[(&str, u8, &str, u16)], ltscale: f64, current: &str) {
    d.linetypes.extend(forja_doc::library::standard_linetypes());
    d.layers.extend(layers.iter().map(|(n, c, lt, lw)| layer(n, *c, lt, *lw)));
    d.header.set_f64("LTSCALE", ltscale);
    d.header.set_str("CLAYER", current);
}

/// A metric mechanical sheet: A3, third-angle projection symbol, ISO layers and dimensions.
fn mechanical_a3() -> Drawing {
    let mut d = Drawing::new_metric();
    setup(
        &mut d,
        &[
            ("BORDER", 8, "Continuous", 25),
            ("TITLE", 7, "Continuous", 35),
            ("VISIBLE", 7, "Continuous", 50),
            ("HIDDEN", 2, "HIDDEN", 25),
            ("CENTER", 1, "CENTER", 18),
            ("DIMENSION", 4, "Continuous", 18),
            ("HATCH", 8, "Continuous", 13),
            ("NOTES", 3, "Continuous", 18),
        ],
        1.0,
        "VISIBLE",
    );
    sheet(&mut d, 420.0, 297.0, "PART NAME", "1:1");
    // Third-angle projection symbol, left of the title block: a truncated cone seen from the side
    // and from the end.
    let p = Vec2::new(420.0 - 10.0 - 180.0 - 36.0, 10.0 + 14.0);
    for (a, b) in [(Vec2::new(0.0, 6.0), Vec2::new(14.0, 3.5)), (Vec2::new(0.0, -6.0), Vec2::new(14.0, -3.5))] {
        add(&mut d, on("TITLE"), line(p + a, p + b));
    }
    add(&mut d, on("TITLE"), line(p + Vec2::new(0.0, 6.0), p + Vec2::new(0.0, -6.0)));
    add(&mut d, on("TITLE"), line(p + Vec2::new(14.0, 3.5), p + Vec2::new(14.0, -3.5)));
    add(&mut d, on("TITLE"), circle(p + Vec2::new(26.0, 0.0), 6.0));
    add(&mut d, on("TITLE"), circle(p + Vec2::new(26.0, 0.0), 3.5));
    add(&mut d, on("CENTER"), line(p + Vec2::new(-3.0, 0.0), p + Vec2::new(33.0, 0.0)));
    // General tolerance note above the block.
    add(&mut d, on("NOTES"), text(Vec2::new(30.0, 16.0), 3.0, "GENERAL TOLERANCES ISO 2768-m. DIMENSIONS IN MM."));
    add(&mut d, on("NOTES"), text(Vec2::new(30.0, 22.0), 3.0, "BREAK SHARP EDGES 0.3 MAX. SURFACE ROUGHNESS Ra 3.2."));
    d
}

/// A metric floor-plan start: structural grid with bubbles, north arrow and scale bar, drawn at
/// full size in millimetres (plotted at 1:50).
fn architecture() -> Drawing {
    let mut d = Drawing::new_metric();
    setup(
        &mut d,
        &[
            ("A-GRID", 1, "CENTER", 13),
            ("A-WALL", 7, "Continuous", 50),
            ("A-DOOR", 3, "Continuous", 25),
            ("A-GLAZ", 4, "Continuous", 18),
            ("A-FURN", 8, "Continuous", 13),
            ("A-DIMS", 6, "Continuous", 18),
            ("A-ANNO", 2, "Continuous", 18),
        ],
        50.0,
        "A-WALL",
    );
    d.header.set_f64("DIMSCALE", 50.0);
    d.header.set_i64("INSUNITS", 4);
    let (cols, rows, bay) = (4usize, 3usize, 6000.0);
    let (r, over, h) = (450.0, 1800.0, 280.0);
    let (w, depth) = (bay * (cols - 1) as f64, bay * (rows - 1) as f64);
    for c in 0..cols {
        let x = bay * c as f64;
        add(&mut d, on("A-GRID"), line(Vec2::new(x, -over), Vec2::new(x, depth + over)));
        add(&mut d, on("A-GRID"), circle(Vec2::new(x, depth + over + r), r));
        let label = char::from(b'A' + u8::try_from(c).unwrap_or(0)).to_string();
        centered(&mut d, Vec2::new(x, depth + over + r), h, &label, "A-ANNO");
    }
    for rw in 0..rows {
        let y = bay * rw as f64;
        add(&mut d, on("A-GRID"), line(Vec2::new(-over, y), Vec2::new(w + over, y)));
        add(&mut d, on("A-GRID"), circle(Vec2::new(-over - r, y), r));
        centered(&mut d, Vec2::new(-over - r, y), h, &format!("{}", rw + 1), "A-ANNO");
    }
    // A first bay of walls, 200 mm thick, to show the layer and the scale.
    add(&mut d, on("A-WALL"), lwpoly(rect_vertices(Vec2::new(-100.0, -100.0), Vec2::new(bay + 100.0, bay + 100.0)), true));
    add(&mut d, on("A-WALL"), lwpoly(rect_vertices(Vec2::new(100.0, 100.0), Vec2::new(bay - 100.0, bay - 100.0)), true));
    centered(&mut d, Vec2::new(bay / 2.0, bay / 2.0), h * 1.2, "ROOM", "A-ANNO");
    north_arrow(&mut d, Vec2::new(w + over + 2200.0, depth), 600.0, "A-ANNO");
    scale_bar(&mut d, Vec2::new(0.0, -over - 1800.0), 1000.0, 5, 150.0, "mm", "A-ANNO");
    d
}

/// A survey sheet in metres: local coordinate grid, north arrow, scale bar and the usual civil
/// layer names, ready for points, a surface and alignments.
fn civil_site() -> Drawing {
    let mut d = Drawing::new_metric();
    setup(
        &mut d,
        &[
            ("C-GRID", 8, "Continuous", 9),
            ("C-NODE", 3, "Continuous", 13),
            ("C-TOPO", 3, "Continuous", 13),
            ("C-TOPO-MAJR", 3, "Continuous", 35),
            ("C-ROAD-CNTR", 1, "CENTER", 25),
            ("C-PROP", 6, "PHANTOM", 35),
            ("C-ANNO", 2, "Continuous", 18),
        ],
        15.0,
        "C-NODE",
    );
    d.header.set_i64("INSUNITS", 6);
    d.header.set_f64("DIMSCALE", 5.0);
    let (nx, ny, step, tick) = (7usize, 6usize, 100.0, 6.0);
    for i in 0..nx {
        for j in 0..ny {
            let at = Vec2::new(step * i as f64, step * j as f64);
            add(&mut d, on("C-GRID"), line(at - Vec2::X * tick, at + Vec2::X * tick));
            add(&mut d, on("C-GRID"), line(at - Vec2::Y * tick, at + Vec2::Y * tick));
        }
    }
    for i in 0..nx {
        centered(&mut d, Vec2::new(step * i as f64, -22.0), 6.0, &format!("E {}", i * 100), "C-ANNO");
    }
    for j in 0..ny {
        centered(&mut d, Vec2::new(-40.0, step * j as f64), 6.0, &format!("N {}", j * 100), "C-ANNO");
    }
    // A parcel boundary and a few survey points to show what the layers are for.
    let parcel = [(120.0, 90.0), (480.0, 110.0), (520.0, 380.0), (260.0, 440.0), (90.0, 330.0)];
    add(&mut d, on("C-PROP"), lwpoly(parcel.iter().map(|(x, y)| PolyVertex::new(Vec2::new(*x, *y))).collect(), true));
    for (i, (x, y)) in [(180.0, 160.0), (300.0, 210.0), (410.0, 180.0), (360.0, 320.0), (200.0, 300.0)].into_iter().enumerate() {
        add(&mut d, on("C-NODE"), EntityKind::Point(Point { p: v3(Vec2::new(x, y)), angle: 0.0 }));
        add(&mut d, on("C-NODE"), circle(Vec2::new(x, y), 3.0));
        add(&mut d, on("C-ANNO"), text(Vec2::new(x + 6.0, y + 3.0), 5.0, &format!("P{}", i + 1)));
    }
    north_arrow(&mut d, Vec2::new(step * nx as f64 + 20.0, step * (ny - 1) as f64), 25.0, "C-ANNO");
    scale_bar(&mut d, Vec2::new(0.0, -90.0), 100.0, 4, 8.0, "m", "C-ANNO");
    d
}

/// A single-line diagram sheet: A3, a transformer, a busbar and three feeders with breakers.
fn electrical_a3() -> Drawing {
    let mut d = Drawing::new_metric();
    setup(
        &mut d,
        &[
            ("BORDER", 8, "Continuous", 25),
            ("TITLE", 7, "Continuous", 35),
            ("E-POWR", 1, "Continuous", 50),
            ("E-CTRL", 4, "Continuous", 25),
            ("E-GRND", 3, "Continuous", 25),
            ("E-ANNO", 2, "Continuous", 18),
        ],
        1.0,
        "E-POWR",
    );
    sheet(&mut d, 420.0, 297.0, "SINGLE-LINE DIAGRAM", "N.T.S.");
    // Incoming line, transformer (two overlapping circles) and the busbar.
    let bus_y = 170.0;
    add(&mut d, on("E-POWR"), line(Vec2::new(210.0, 282.0), Vec2::new(210.0, 250.0)));
    add(&mut d, on("E-POWR"), circle(Vec2::new(210.0, 238.0), 12.0));
    add(&mut d, on("E-POWR"), circle(Vec2::new(210.0, 222.0), 12.0));
    add(&mut d, on("E-POWR"), line(Vec2::new(210.0, 210.0), Vec2::new(210.0, bus_y)));
    add(&mut d, on("E-ANNO"), text(Vec2::new(226.0, 244.0), 3.5, "TR1  20 kV / 0.4 kV"));
    add(&mut d, on("E-ANNO"), text(Vec2::new(226.0, 238.0), 3.0, "1000 kVA  Dyn11"));
    add(&mut d, on("E-POWR"), lwpoly(rect_vertices(Vec2::new(60.0, bus_y - 1.5), Vec2::new(360.0, bus_y + 1.5)), true));
    add(&mut d, on("E-ANNO"), text(Vec2::new(62.0, bus_y + 5.0), 3.5, "MAIN BUSBAR  400 V"));
    // Three feeders: a breaker (box with a slash) and a load circle each.
    for (i, x) in [100.0, 210.0, 320.0].into_iter().enumerate() {
        add(&mut d, on("E-POWR"), line(Vec2::new(x, bus_y), Vec2::new(x, bus_y - 22.0)));
        add(&mut d, on("E-POWR"), lwpoly(rect_vertices(Vec2::new(x - 4.0, bus_y - 34.0), Vec2::new(x + 4.0, bus_y - 22.0)), true));
        add(&mut d, on("E-POWR"), line(Vec2::new(x - 4.0, bus_y - 34.0), Vec2::new(x + 4.0, bus_y - 22.0)));
        add(&mut d, on("E-POWR"), line(Vec2::new(x, bus_y - 34.0), Vec2::new(x, bus_y - 60.0)));
        add(&mut d, on("E-POWR"), circle(Vec2::new(x, bus_y - 70.0), 10.0));
        centered(&mut d, Vec2::new(x, bus_y - 70.0), 6.0, "M", "E-ANNO");
        add(&mut d, on("E-ANNO"), text(Vec2::new(x + 8.0, bus_y - 30.0), 3.0, &format!("Q{}  63 A", i + 1)));
        add(&mut d, on("E-ANNO"), text(Vec2::new(x - 14.0, bus_y - 88.0), 3.5, &format!("FEEDER {}", i + 1)));
    }
    // Earth: a neutral wire from the transformer with three shortening bars.
    let g = Vec2::new(150.0, 222.0);
    add(&mut d, on("E-GRND"), line(Vec2::new(198.0, g.y), g));
    add(&mut d, on("E-GRND"), line(g, g - Vec2::Y * 8.0));
    for (k, half) in [8.0, 5.0, 2.0].into_iter().enumerate() {
        let y = g.y - 8.0 - 3.0 * k as f64;
        add(&mut d, on("E-GRND"), line(Vec2::new(g.x - half, y), Vec2::new(g.x + half, y)));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_builds_with_content_layers_and_a_unique_id() {
        let mut ids = std::collections::BTreeSet::new();
        for b in BUILTIN {
            assert!(ids.insert(b.id), "{} is listed twice", b.id);
            let d = (b.build)();
            assert!(!d.model.iter().next().is_none(), "{} starts empty", b.id);
            assert!(d.layers.len() > 4, "{} has too few layers", b.id);
            let used: std::collections::BTreeSet<_> = d.model.iter().map(|e| e.common.layer.to_ascii_lowercase()).collect();
            for name in used {
                assert!(d.layers.iter().any(|l| l.name.to_ascii_lowercase() == name), "{}: layer {name} is used but not defined", b.id);
            }
            assert!(!d.extents(&Space::Model).is_empty(), "{} has no extents", b.id);
        }
    }

    #[test]
    fn templates_are_found_by_id_with_or_without_the_prefix() {
        assert!(find("builtin:civil-site").is_some());
        assert!(find("civil-site").is_some());
        assert!(find("builtin:nope").is_none());
    }
}
