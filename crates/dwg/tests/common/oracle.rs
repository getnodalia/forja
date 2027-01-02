// SPDX-License-Identifier: MIT OR Apache-2.0
//! Compares what this reader decodes with two references: the DXF a drawing was generated from,
//! and what the existing bridge reads back from the same DWG. Both are lists of DXF groups, so an
//! entity is turned into the groups it stands for and each group's values are compared in order.

use std::collections::BTreeMap;

use forja_dwg::Drawing;
use forja_dwg::entity::*;
use forja_dwg::vars::{Value, lineweight};
use nodalia_dxf::{Tag, records, sections};

/// A group's value.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    N(f64),
    S(String),
}

/// Groups with the value each has when a file leaves it out.
#[derive(Clone, Debug, Default)]
pub struct Groups(pub Vec<(i32, V, Option<V>)>);

impl Groups {
    pub fn n(&mut self, code: i32, v: impl Into<f64>) {
        self.0.push((code, V::N(v.into()), None));
    }
    pub fn d(&mut self, code: i32, v: impl Into<f64>, default: f64) {
        self.0.push((code, V::N(v.into()), Some(V::N(default))));
    }
    pub fn s(&mut self, code: i32, v: &str) {
        self.0.push((code, V::S(v.to_string()), None));
    }
    pub fn sd(&mut self, code: i32, v: &str, default: &str) {
        self.0.push((code, V::S(v.to_string()), Some(V::S(default.to_string()))));
    }
    pub fn p(&mut self, code: i32, v: [f64; 3]) {
        for (i, x) in v.into_iter().enumerate() {
            self.d(code + 10 * i as i32, x, 0.0);
        }
    }
    pub fn p2(&mut self, code: i32, v: [f64; 2]) {
        self.n(code, v[0]);
        self.n(code + 10, v[1]);
    }
    fn ext(&mut self, v: [f64; 3]) {
        self.d(210, v[0], 0.0);
        self.d(220, v[1], 0.0);
        self.d(230, v[2], 1.0);
    }
    pub fn b(&mut self, code: i32, v: bool) {
        self.d(code, f64::from(u8::from(v)), 0.0);
    }
}

pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
}

fn same(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::N(a), V::N(b)) => close(*a, *b),
        // Table names are not case sensitive.
        (V::S(a), V::S(b)) => a == b || a.eq_ignore_ascii_case(b),
        _ => false,
    }
}

/// Check every group of `ours` against the groups `theirs` has with that code, up to extended data.
pub fn check(what: &str, ours: &Groups, theirs: &[Tag]) {
    let end = theirs.iter().position(|t| t.code >= 1000).unwrap_or(theirs.len());
    let theirs = &theirs[..end];
    let mut by_code: BTreeMap<i32, Vec<&(i32, V, Option<V>)>> = BTreeMap::new();
    for g in &ours.0 {
        by_code.entry(g.0).or_default().push(g);
    }
    for (code, ours) in by_code {
        let theirs: Vec<&Tag> = theirs.iter().filter(|t| t.code == code).collect();
        for (i, (_, v, default)) in ours.iter().enumerate() {
            let expected = match theirs.get(i) {
                Some(t) => match v {
                    V::N(_) => V::N(t.f64()),
                    V::S(_) => V::S(t.str()),
                },
                None => default.clone().unwrap_or_else(|| panic!("{what}: group {code} number {i} is missing from the reference, ours is {v:?}")),
            };
            assert!(same(v, &expected), "{what}: group {code} number {i}: {v:?} but the reference has {expected:?}");
        }
        assert!(theirs.len() <= ours.len(), "{what}: group {code}: {} values but the reference has {}", ours.len(), theirs.len());
    }
}

/// The records of a DXF section, with their types.
pub fn section(dxf: &[u8], name: &str) -> Vec<(String, Vec<Tag>)> {
    let tags = nodalia_dxf::parse(dxf).unwrap();
    sections(&tags).iter().filter(|s| s.name == name).flat_map(|s| records(&s.tags)).collect()
}

/// The value groups of each header variable.
pub fn header(dxf: &[u8]) -> BTreeMap<String, Vec<Tag>> {
    let tags = nodalia_dxf::parse(dxf).unwrap();
    let mut out: BTreeMap<String, Vec<Tag>> = BTreeMap::new();
    let mut name = String::new();
    for t in sections(&tags).iter().filter(|s| s.name == "HEADER").flat_map(|s| s.tags.iter()) {
        if t.code == 9 {
            name = t.str().trim_start_matches('$').to_string();
        } else {
            out.entry(name.clone()).or_default().push(t.clone());
        }
    }
    out
}

pub fn handle_of(tags: &[Tag]) -> Option<u64> {
    tags.iter().find(|t| t.code == 5 || t.code == 105).and_then(|t| u64::from_str_radix(t.str().trim(), 16).ok())
}

fn deg(r: f64) -> f64 {
    r.to_degrees()
}

/// The groups of the properties every entity has.
pub fn common_groups(d: &Drawing, c: &Common) -> Groups {
    let mut g = Groups::default();
    g.s(8, &c.layer.and_then(|h| d.layers.get(&h)).expect("a layer").name);
    let ltype = match c.linetype {
        EntityLinetype::ByLayer => "ByLayer",
        EntityLinetype::ByBlock => "ByBlock",
        EntityLinetype::Continuous => "Continuous",
        EntityLinetype::Record(h) => &d.linetypes[&h].name,
    };
    g.sd(6, ltype, "ByLayer");
    if let Some(rgb) = c.true_color {
        g.n(420, rgb);
    } else {
        g.d(62, c.color as f64, 256.0);
    }
    g.d(440, c.transparency.unwrap_or(0), 0.0);
    g.d(48, c.ltype_scale, 1.0);
    g.b(60, c.invisible);
    g.d(370, lineweight(c.lineweight) as f64, -1.0);
    g.b(67, c.paper_space);
    g
}

fn style_name(d: &Drawing, h: Option<u64>) -> String {
    d.text_styles[&h.expect("a text style")].name.clone()
}

fn dim_style_name(d: &Drawing, h: Option<u64>) -> String {
    d.dim_styles[&h.expect("a dimension style")].name.clone()
}

fn text_groups(d: &Drawing, g: &mut Groups, t: &Text, vertical_code: i32) {
    g.p(10, t.insertion);
    g.d(39, t.thickness, 0.0);
    g.n(40, t.height);
    g.s(1, &t.value);
    g.d(50, deg(t.rotation), 0.0);
    g.d(41, t.width_factor, 1.0);
    g.d(51, deg(t.oblique), 0.0);
    g.sd(7, &style_name(d, t.style), "Standard");
    g.d(71, t.generation as f64, 0.0);
    g.d(72, t.horizontal as f64, 0.0);
    g.d(vertical_code, t.vertical as f64, 0.0);
    if let Some([x, y]) = t.alignment {
        g.p2(11, [x, y]);
    }
    g.ext(t.extrusion);
}

/// The groups an attribute stands for.
pub fn attribute_groups(d: &Drawing, a: &Attribute) -> Groups {
    let mut g = Groups::default();
    text_groups(d, &mut g, &a.text, 74);
    g.s(2, &a.tag);
    g.n(70, a.flags);
    g
}

/// The DXF type of an entity and the groups of its own fields.
pub fn entity_groups(d: &Drawing, e: &Entity) -> (&'static str, Groups) {
    let mut g = Groups::default();
    let kind = match e {
        Entity::Proxy(_) => panic!("proxies are not compared with the DXF they were made from"),
        Entity::Table { .. } => panic!("tables are not among the sources"),
        Entity::Mesh { .. } | Entity::Underlay(_) => panic!("subdivision meshes and underlays are not among the sources"),
        Entity::Shape(_) | Entity::Ole2Frame(_) | Entity::MultiLeader(_) => panic!("shapes, OLE frames and multileaders are not among the sources"),
        Entity::Line { start, end, thickness, extrusion, .. } => {
            g.p(10, *start);
            g.p(11, *end);
            g.d(39, *thickness, 0.0);
            g.ext(*extrusion);
            "LINE"
        }
        Entity::StoredModeler { kind, revision, history, .. } => {
            g.b(290, true);
            g.s(2, revision);
            if let Some(h) = history {
                g.s(350, &format!("{h:X}"));
            }
            kind
        }
        Entity::Modeler { kind, text, history, .. } => {
            g.n(70, 1);
            for line in text.lines() {
                g.s(1, &line.replace('^', "^ "));
            }
            if let Some(h) = history {
                g.s(350, &format!("{h:X}"));
            }
            kind
        }
        Entity::Circle { center, radius, thickness, extrusion, .. } => {
            g.p(10, *center);
            g.n(40, *radius);
            g.d(39, *thickness, 0.0);
            g.ext(*extrusion);
            "CIRCLE"
        }
        Entity::Arc { center, radius, thickness, extrusion, start_angle, end_angle, .. } => {
            g.p(10, *center);
            g.n(40, *radius);
            g.d(39, *thickness, 0.0);
            g.ext(*extrusion);
            g.n(50, deg(*start_angle));
            g.n(51, deg(*end_angle));
            "ARC"
        }
        Entity::Point { position, thickness, extrusion, .. } => {
            g.p(10, *position);
            g.d(39, *thickness, 0.0);
            g.ext(*extrusion);
            "POINT"
        }
        Entity::Text(t) => {
            text_groups(d, &mut g, t, 73);
            "TEXT"
        }
        Entity::AttDef(a) => {
            g = attribute_groups(d, a);
            g.s(3, &a.prompt);
            "ATTDEF"
        }
        Entity::Insert(i) => {
            g.s(2, &d.block_of(i).expect("a block").name);
            g.p(10, i.position);
            for (c, v) in [(41, i.scale[0]), (42, i.scale[1]), (43, i.scale[2])] {
                g.d(c, v, 1.0);
            }
            g.d(50, deg(i.rotation), 0.0);
            g.ext(i.extrusion);
            g.b(66, i.has_attributes);
            let a = i.array.unwrap_or(InsertArray { columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 });
            g.d(70, a.columns as f64, 1.0);
            g.d(71, a.rows as f64, 1.0);
            g.d(44, a.column_spacing, 0.0);
            g.d(45, a.row_spacing, 0.0);
            "INSERT"
        }
        Entity::LwPolyline(p) => {
            g.n(90, p.vertices.len() as f64);
            g.d(70, f64::from(u8::from(p.closed)) + if p.continuous_linetype { 128.0 } else { 0.0 }, 0.0);
            g.d(38, p.elevation, 0.0);
            g.d(39, p.thickness, 0.0);
            for v in &p.vertices {
                g.p2(10, v.point);
                g.d(40, v.start_width, 0.0);
                g.d(41, v.end_width, 0.0);
                g.d(42, v.bulge, 0.0);
            }
            g.ext(p.extrusion);
            "LWPOLYLINE"
        }
        Entity::MText(m) => {
            g.p(10, m.insertion);
            g.n(40, m.height);
            g.n(41, m.width);
            g.n(71, m.attachment as f64);
            g.n(72, m.direction as f64);
            g.s(1, &m.value);
            g.sd(7, &style_name(d, m.style), "Standard");
            g.p(11, m.x_axis);
            g.d(73, m.spacing_style as f64, 1.0);
            g.d(44, m.spacing_factor, 1.0);
            g.ext(m.extrusion);
            "MTEXT"
        }
        Entity::Ellipse(x) => {
            g.p(10, x.center);
            g.p(11, x.major_axis);
            g.ext(x.extrusion);
            g.n(40, x.ratio);
            g.n(41, x.start);
            g.n(42, x.end);
            "ELLIPSE"
        }
        Entity::Spline(s) => {
            spline_groups(&mut g, s);
            "SPLINE"
        }
        Entity::Helix(h) => {
            spline_groups(&mut g, &h.spline);
            g.p(10, h.base);
            g.p(11, h.start);
            g.p(12, h.axis);
            g.n(40, h.radius);
            g.n(41, h.turns);
            // After the spline's knot tolerance, which has the same group.
            g.n(42, h.turn_height);
            g.b(290, h.ccw);
            g.n(280, h.constraint);
            "HELIX"
        }
        Entity::Polyline2d(p) => {
            g.n(70, p.flags as f64);
            g.d(75, p.curve_type as f64, 0.0);
            g.d(40, p.start_width, 0.0);
            g.d(41, p.end_width, 0.0);
            g.d(39, p.thickness, 0.0);
            g.d(30, p.elevation, 0.0);
            g.ext(p.extrusion);
            "POLYLINE"
        }
        Entity::Polyline3d(p) => {
            g.n(70, 8.0 + f64::from(u8::from(p.closed)) + if p.spline_type != 0 { 4.0 } else { 0.0 });
            "POLYLINE"
        }
        Entity::PolyfaceMesh(_) => {
            g.n(70, 64.0);
            "POLYLINE"
        }
        Entity::PolygonMesh(m) => {
            g.n(70, m.flags as f64);
            g.n(71, m.size[0] as f64);
            g.n(72, m.size[1] as f64);
            "POLYLINE"
        }
        Entity::Solid(s) => {
            for (i, c) in s.corners.iter().enumerate() {
                g.p(10 + i as i32, [c[0], c[1], s.elevation]);
            }
            g.d(39, s.thickness, 0.0);
            g.ext(s.extrusion);
            if s.trace { "TRACE" } else { "SOLID" }
        }
        Entity::Face3d { corners, hidden_edges, .. } => {
            for (i, c) in corners.iter().enumerate() {
                g.p(10 + i as i32, *c);
            }
            g.d(70, *hidden_edges as f64, 0.0);
            "3DFACE"
        }
        Entity::Ray { base, direction, .. } | Entity::XLine { base, direction, .. } => {
            g.p(10, *base);
            g.p(11, *direction);
            if matches!(e, Entity::Ray { .. }) { "RAY" } else { "XLINE" }
        }
        Entity::Hatch(h) => {
            hatch_groups(&mut g, h);
            "HATCH"
        }
        Entity::Dimension(x) => {
            dimension_groups(d, &mut g, x);
            "DIMENSION"
        }
        Entity::Leader(l) => {
            g.s(3, &dim_style_name(d, l.style));
            g.b(71, l.arrowhead);
            g.b(72, l.spline);
            g.d(73, l.annotation_type as f64, 3.0);
            g.d(40, l.box_height, 0.0);
            g.d(41, l.box_width, 0.0);
            for v in &l.vertices {
                g.p(10, *v);
            }
            g.ext(l.extrusion);
            for (i, x) in l.x_direction.into_iter().enumerate() {
                g.d(211 + 10 * i as i32, x, if i == 0 { 1.0 } else { 0.0 });
            }
            g.p(212, l.block_offset);
            g.p(213, l.annotation_offset);
            "LEADER"
        }
        Entity::Tolerance(t) => {
            g.s(3, &dim_style_name(d, t.style));
            g.p(10, t.insertion);
            g.s(1, &t.value);
            g.p(11, t.x_direction);
            g.ext(t.extrusion);
            "TOLERANCE"
        }
        Entity::MLine(m) => {
            g.n(40, m.scale);
            g.n(70, m.justification);
            g.n(72, m.vertices.len() as f64);
            g.n(73, m.lines);
            g.p(10, m.base);
            g.ext(m.extrusion);
            for v in &m.vertices {
                g.p(11, v.point);
                g.p(12, v.direction);
                g.p(13, v.miter);
                for [segments, fills] in &v.parameters {
                    g.n(74, segments.len() as f64);
                    segments.iter().for_each(|x| g.n(41, *x));
                    g.n(75, fills.len() as f64);
                    fills.iter().for_each(|x| g.n(42, *x));
                }
            }
            "MLINE"
        }
        Entity::Viewport(v) => {
            g.p(10, v.center);
            g.n(40, v.width);
            g.n(41, v.height);
            g.p2(12, v.view_center);
            g.p2(13, v.snap_base);
            g.p2(14, v.snap_spacing);
            g.p2(15, v.grid_spacing);
            g.p(16, v.direction);
            g.p(17, v.target);
            g.n(42, v.lens);
            g.d(43, v.clip_planes[0], 0.0);
            g.d(44, v.clip_planes[1], 0.0);
            g.n(45, v.view_height);
            g.d(50, deg(v.snap_angle), 0.0);
            g.d(51, deg(v.twist), 0.0);
            g.n(90, v.status);
            "VIEWPORT"
        }
        Entity::Image(i) => {
            g.p(10, i.insertion);
            g.p(11, i.u);
            g.p(12, i.v);
            g.p2(13, i.size);
            g.n(70, i.display as f64);
            g.b(280, i.clipping);
            for (c, v) in [(281, i.adjust[0]), (282, i.adjust[1]), (283, i.adjust[2])] {
                g.n(c, v);
            }
            g.n(71, if i.rectangular { 1.0 } else { 2.0 });
            g.n(91, i.boundary.len() as f64);
            i.boundary.iter().for_each(|p| g.p2(14, *p));
            if i.wipeout { "WIPEOUT" } else { "IMAGE" }
        }
    };
    (kind, g)
}

fn spline_groups(g: &mut Groups, s: &Spline) {
    g.n(71, s.degree);
    g.n(72, s.knots.len() as f64);
    g.n(73, s.control.len() as f64);
    g.n(74, s.fit.len() as f64);
    g.d(42, s.knot_tolerance, 0.0);
    g.d(43, s.control_tolerance, 0.0);
    g.d(44, s.fit_tolerance, 0.0);
    for k in &s.knots {
        g.n(40, *k);
    }
    for w in &s.weights {
        g.n(41, *w);
    }
    for p in &s.control {
        g.p(10, *p);
    }
    for p in &s.fit {
        g.p(11, *p);
    }
}

fn hatch_groups(g: &mut Groups, h: &Hatch) {
    g.p(10, [0.0, 0.0, h.elevation]);
    g.ext(h.extrusion);
    g.s(2, &h.pattern);
    g.b(70, h.solid);
    g.b(71, h.associative);
    g.n(91, h.paths.len() as f64);
    for p in &h.paths {
        g.n(92, p.flags);
        match &p.shape {
            HatchShape::Polyline { closed, has_bulges, points } => {
                g.b(72, *has_bulges);
                g.b(73, *closed);
                g.n(93, points.len() as f64);
                for (q, bulge) in points {
                    g.p2(10, *q);
                    if *has_bulges {
                        g.n(42, *bulge);
                    }
                }
            }
            HatchShape::Edges(edges) => {
                g.n(93, edges.len() as f64);
                for e in edges {
                    match e {
                        HatchEdge::Line { start, end } => {
                            g.n(72, 1);
                            g.p2(10, *start);
                            g.p2(11, *end);
                        }
                        HatchEdge::Arc { center, radius, start, end, ccw } => {
                            g.n(72, 2);
                            g.p2(10, *center);
                            g.n(40, *radius);
                            g.n(50, deg(*start));
                            g.n(51, deg(*end));
                            g.b(73, *ccw);
                        }
                        HatchEdge::Ellipse { center, major_axis, ratio, start, end, ccw } => {
                            g.n(72, 3);
                            g.p2(10, *center);
                            g.p2(11, *major_axis);
                            g.n(40, *ratio);
                            // The bridge passes these two through as they are, where DXF has degrees.
                            g.n(50, *start);
                            g.n(51, *end);
                            g.b(73, *ccw);
                        }
                        HatchEdge::Spline { degree, rational, periodic, knots, control, fit, fit_tangents } => {
                            g.n(72, 4);
                            g.n(94, *degree);
                            g.b(73, *rational);
                            g.b(74, *periodic);
                            g.n(95, knots.len() as f64);
                            g.n(96, control.len() as f64);
                            knots.iter().for_each(|k| g.n(40, *k));
                            for (q, w) in control {
                                g.p2(10, *q);
                                if *rational {
                                    g.n(42, *w);
                                }
                            }
                            if !matches!(super::version(), "AC1015" | "AC1018" | "AC1021") {
                                g.n(97, fit.len() as f64);
                                fit.iter().for_each(|p| g.p2(11, *p));
                                if let Some([a, b]) = fit_tangents {
                                    g.p2(12, *a);
                                    g.p2(13, *b);
                                }
                            }
                        }
                    }
                }
            }
        }
        g.n(97, p.sources.len() as f64);
    }
    g.n(75, h.style as f64);
    g.n(76, h.pattern_type as f64);
    if !h.solid {
        g.n(52, deg(h.angle));
        g.n(41, h.scale);
        g.b(77, h.double);
        g.n(78, h.lines.len() as f64);
        for l in &h.lines {
            g.n(53, deg(l.angle));
            g.n(43, l.base[0]);
            g.n(44, l.base[1]);
            g.n(45, l.offset[0]);
            g.n(46, l.offset[1]);
            g.n(79, l.dashes.len() as f64);
            l.dashes.iter().for_each(|x| g.n(49, *x));
        }
    }
    g.n(98, h.seeds.len() as f64);
    h.seeds.iter().for_each(|p| g.p2(10, *p));
}

fn dimension_groups(d: &Drawing, g: &mut Groups, x: &Dimension) {
    g.p(10, x.definition);
    g.p(11, x.text_middle);
    let user = if x.user_text_position { 128.0 } else { 0.0 };
    let mut leader = 0.0;
    let mut kind = match x.kind {
        DimensionKind::Linear { rotation, oblique } => {
            g.d(50, deg(rotation), 0.0);
            g.d(52, deg(oblique), 0.0);
            0.0
        }
        DimensionKind::Aligned { oblique } => {
            g.d(52, deg(oblique), 0.0);
            1.0
        }
        DimensionKind::Angular => 2.0,
        DimensionKind::Diameter { leader: l } => {
            leader = l;
            3.0
        }
        DimensionKind::Radius { leader: l } => {
            leader = l;
            4.0
        }
        DimensionKind::Angular3Point => 5.0,
        DimensionKind::Ordinate { x_type } => 6.0 + if x_type { 64.0 } else { 0.0 },
    };
    kind += user;
    if matches!(x.kind, DimensionKind::Radius { .. }) {
        g.d(40, leader, 0.0);
    }
    g.n(70, kind);
    let has = |k: &[i32]| {
        let ty = kind as i32 & 7;
        k.contains(&ty)
    };
    if has(&[0, 1, 2, 5, 6]) {
        g.p(13, x.point13);
        g.p(14, x.point14);
    }
    if has(&[2, 3, 4, 5]) {
        g.p(15, x.point15);
    }
    if has(&[2]) {
        g.p(16, x.point16);
    }
    g.ext(x.extrusion);
    g.sd(1, &x.text, "");
    g.d(53, deg(x.text_rotation), 0.0);
    g.d(51, deg(x.horizontal_direction), 0.0);
    g.n(71, x.attachment as f64);
    g.d(72, x.spacing_style as f64, 1.0);
    g.d(41, x.spacing_factor, 1.0);
    g.n(42, x.measurement);
    g.s(3, &dim_style_name(d, x.style));
}

/// A variable's value as groups like the reference's.
pub fn variable_groups(d: &Drawing, name: &str, v: &Value, reference: &[Tag]) -> Groups {
    let mut g = Groups::default();
    let code = reference.first().map_or(0, |t| t.code);
    match v {
        Value::Int(n) => g.n(code, *n as f64),
        Value::Rgb(c) => g.n(code, *c),
        Value::Real(r) if name == "ANGBASE" => g.n(code, r.to_degrees()),
        Value::Real(r) => g.n(code, *r),
        Value::Text(s) => g.s(code, s),
        Value::Point(p) if reference.len() == 2 => g.p2(10, [p[0], p[1]]),
        Value::Point(p) => g.p(10, *p),
        Value::Handle(Some(h)) if name == "HANDSEED" => g.s(code, &format!("{h:X}")),
        Value::Handle(h) => g.s(code, &name_of(d, *h).unwrap_or_default()),
    }
    g
}

/// The name of the table record or block with this handle.
pub fn name_of(d: &Drawing, h: Option<u64>) -> Option<String> {
    let h = h?;
    d.layers
        .get(&h)
        .map(|x| &x.name)
        .or_else(|| d.linetypes.get(&h).map(|x| &x.name))
        .or_else(|| d.text_styles.get(&h).map(|x| &x.name))
        .or_else(|| d.dim_styles.get(&h).map(|x| &x.name))
        .or_else(|| d.blocks.get(&h).map(|x| &x.name))
        .or_else(|| d.ucss.iter().find(|u| u.handle == h).map(|x| &x.name))
        .cloned()
}
