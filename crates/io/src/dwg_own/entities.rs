//! Entities of a DWG as DXF groups.

use forja_dwg::entity::{
    Attribute, Common, Dimension, DimensionKind, Entity, EntityLinetype, Hatch, HatchEdge, HatchShape, Helix, Image, Insert, InsertArray, Leader,
    LwPolyline, MLine, MText, Mesh, Ole2Frame, PlotStyle, PolyfaceMesh, Polyline2d, Shape, Spline, Text, UnderlayKind, Vertex3d, Viewport,
};

use super::groups::Groups;
use super::names::Names;

/// The groups every entity starts with, up to those of its own kind.
pub(super) fn common(g: &mut Groups, names: &Names, kind: &str, c: &Common, owner: Option<u64>, paper: bool) {
    g.s(0, kind);
    g.h(5, Some(c.handle));
    super::links(g, &c.reactors, c.dictionary);
    g.link(330, owner);
    g.class("AcDbEntity");
    if paper {
        g.i(67, 1);
    }
    g.s(8, names.layer(c.layer));
    match c.linetype {
        EntityLinetype::ByLayer => {}
        EntityLinetype::ByBlock => g.s(6, "ByBlock"),
        EntityLinetype::Continuous => g.s(6, "Continuous"),
        EntityLinetype::Record(h) => g.s(6, names.linetype(Some(h))),
    }
    g.link(347, c.material);
    if let Some(groups) = names.book_color(c.color_record) {
        super::objects::record(g, names, groups);
    } else {
        if c.color != 256 {
            g.i(62, c.color);
        }
        if let Some(rgb) = c.true_color {
            g.i(420, rgb);
        }
    }
    if let Some(t) = c.transparency.filter(|t| *t != 0) {
        g.i(440, t);
    }
    // Codes 24 to 28 mean nothing: like 29, the weight of the layer.
    if !(24..30).contains(&c.lineweight) {
        g.i(370, forja_dwg::vars::lineweight(c.lineweight));
    }
    g.unless(48, c.ltype_scale, 1.0);
    if c.invisible {
        g.i(60, 1);
    }
    match c.plot_style {
        PlotStyle::ByLayer => {}
        PlotStyle::ByBlock => g.i(380, 1),
        PlotStyle::Default => g.i(380, 2),
        PlotStyle::Record(h) => g.h(390, Some(h)),
    }
    if c.shadows != 0 {
        g.i(284, c.shadows);
    }
}

/// An entity with its vertices or attributes, and its extended data. `sheet` is the number a
/// viewport has on its sheet.
pub(super) fn entity(g: &mut Groups, names: &Names, e: &Entity, owner: Option<u64>, paper: bool, sheet: i64) {
    let c = e.common();
    common(g, names, kind(e), c, owner, paper);
    match e {
        Entity::Line { start, end, thickness, extrusion, .. } => {
            g.class("AcDbLine");
            g.unless(39, *thickness, 0.0);
            g.p(10, *start);
            g.p(11, *end);
            g.normal(*extrusion);
        }
        Entity::Circle { center, radius, thickness, extrusion, .. } => round(g, *center, *radius, *thickness, *extrusion),
        Entity::Arc { center, radius, thickness, extrusion, start_angle, end_angle, .. } => {
            round(g, *center, *radius, *thickness, *extrusion);
            g.class("AcDbArc");
            g.deg(50, *start_angle);
            g.deg(51, *end_angle);
        }
        Entity::Point { position, thickness, extrusion, x_axis_angle, .. } => {
            g.class("AcDbPoint");
            g.p(10, *position);
            g.unless(39, *thickness, 0.0);
            g.normal(*extrusion);
            g.unless(50, x_axis_angle.to_degrees(), 0.0);
        }
        Entity::Text(t) => {
            text(g, names, t);
            g.class("AcDbText");
            g.i(73, t.vertical);
        }
        Entity::AttDef(a) => attribute(g, names, a, true),
        Entity::Insert(i) => insert(g, names, i, c, paper),
        Entity::LwPolyline(p) => lwpolyline(g, p),
        Entity::MText(m) => {
            g.class("AcDbMText");
            mtext(g, names, m);
        }
        Entity::Ellipse(x) => {
            g.class("AcDbEllipse");
            g.p(10, x.center);
            g.p(11, x.major_axis);
            g.normal(x.extrusion);
            g.n(40, x.ratio);
            g.n(41, x.start);
            g.n(42, x.end);
        }
        Entity::Spline(s) => spline(g, s),
        Entity::Helix(h) => helix(g, h),
        Entity::Polyline2d(p) => polyline2d(g, names, p, paper),
        Entity::Polyline3d(p) => {
            g.class("AcDb3dPolyline");
            g.i(66, 1);
            g.p(10, [0.0; 3]);
            g.i(70, 8 | i64::from(p.closed) | if p.spline_type != 0 { 4 } else { 0 });
            vertices(g, names, c, paper, &p.vertices, 32, "AcDb3dPolylineVertex");
        }
        Entity::PolyfaceMesh(m) => polyface(g, names, m, paper),
        Entity::PolygonMesh(m) => {
            g.class("AcDbPolygonMesh");
            g.i(66, 1);
            g.p(10, [0.0; 3]);
            g.i(70, m.flags | 16);
            g.i(71, m.size[0]);
            g.i(72, m.size[1]);
            g.i(73, m.density[0]);
            g.i(74, m.density[1]);
            g.i(75, m.curve_type);
            vertices(g, names, c, paper, &m.vertices, 64, "AcDbPolygonMeshVertex");
        }
        Entity::Solid(s) => {
            g.class("AcDbTrace");
            for (code, [x, y]) in (10..).zip(s.corners) {
                g.p(code, [x, y, s.elevation]);
            }
            g.unless(39, s.thickness, 0.0);
            g.normal(s.extrusion);
        }
        Entity::Face3d { corners, hidden_edges, .. } => {
            g.class("AcDbFace");
            for (code, p) in (10..).zip(corners) {
                g.p(code, *p);
            }
            if *hidden_edges != 0 {
                g.i(70, *hidden_edges);
            }
        }
        Entity::Ray { base, direction, .. } | Entity::XLine { base, direction, .. } => {
            g.class(if matches!(e, Entity::Ray { .. }) { "AcDbRay" } else { "AcDbXline" });
            g.p(10, *base);
            g.p(11, *direction);
        }
        Entity::Hatch(h) => hatch(g, h),
        Entity::Dimension(d) => dimension(g, names, d),
        Entity::Leader(l) => leader(g, names, l),
        Entity::Tolerance(t) => {
            g.class("AcDbFcf");
            g.s(3, names.dim_style(t.style));
            g.p(10, t.insertion);
            g.p(210, t.extrusion);
            g.p(11, t.x_direction);
            g.s(1, super::groups::paragraphs(&t.value));
        }
        Entity::MLine(m) => mline(g, names, m),
        Entity::Viewport(v) => viewport(g, v, sheet),
        Entity::Image(i) => image(g, i),
        Entity::Proxy(p) => super::proxy::entity(g, names.drawing(), p),
        Entity::Mesh { mesh, .. } => subdivision_mesh(g, mesh),
        Entity::Table { block, groups, .. } => {
            g.class("AcDbBlockReference");
            g.s(2, names.block(Some(*block)));
            super::objects::record(g, names, groups);
        }
        Entity::Modeler { text, history, .. } => {
            modeler(g, text);
            if history.is_some() {
                g.class("AcDb3dSolid");
                g.h(350, *history);
            }
        }
        Entity::StoredModeler { revision, history, .. } => {
            g.class("AcDbModelerGeometry");
            g.b(290, true);
            g.s(2, revision);
            if history.is_some() {
                g.class("AcDb3dSolid");
                g.h(350, *history);
            }
        }
        Entity::Underlay(u) => {
            g.class("AcDbUnderlayReference");
            g.h(340, Some(u.definition));
            g.p(10, u.insertion);
            for (code, scale) in (41..=43).zip(u.scale) {
                g.unless(code, scale, 1.0);
            }
            g.unless(50, u.rotation.to_degrees(), 0.0);
            g.i(280, u.flags);
            g.i(281, u.contrast);
            g.i(282, u.fade);
        }
        Entity::Shape(s) => shape(g, s),
        Entity::Ole2Frame(o) => ole_frame(g, o),
        Entity::MultiLeader(m) => super::objects::record(g, names, &m.groups),
    }
    // Those with parts have it before them.
    if !matches!(e, Entity::Insert(_) | Entity::Polyline2d(_) | Entity::Polyline3d(_) | Entity::PolyfaceMesh(_) | Entity::PolygonMesh(_)) {
        super::xdata(g, names, &c.xdata);
    }
}

fn modeler(g: &mut Groups, text: &str) {
    g.class("AcDbModelerGeometry");
    g.i(70, 1);
    for line in text.lines() {
        g.s(1, line);
    }
}

fn subdivision_mesh(g: &mut Groups, m: &Mesh) {
    g.class("AcDbSubDMesh");
    g.i(71, 2);
    g.b(72, m.blend);
    g.i(91, m.level);
    g.i(92, m.vertices.len() as i64);
    for p in &m.vertices {
        g.p(10, *p);
    }
    g.i(93, m.faces.len() as i64);
    for v in &m.faces {
        g.i(90, *v);
    }
    g.i(94, m.edges.len() as i64);
    for [a, b] in &m.edges {
        g.i(90, *a);
        g.i(90, *b);
    }
    g.i(95, m.creases.len() as i64);
    for v in &m.creases {
        g.n(140, *v);
    }
    g.i(90, 0); // no subentity overrides
}

fn shape(g: &mut Groups, s: &Shape) {
    g.class("AcDbShape");
    g.unless(39, s.thickness, 0.0);
    g.p(10, s.insertion);
    g.n(40, s.scale);
    // The name is in the shape file; the bridge leaves it empty.
    g.s(2, "");
    g.deg(50, s.rotation);
    g.unless(41, s.width, 1.0);
    if s.oblique != 0.0 {
        g.deg(51, s.oblique);
    }
    if s.extrusion != [0.0, 0.0, 1.0] {
        g.p(210, s.extrusion);
    }
}

fn ole_frame(g: &mut Groups, o: &Ole2Frame) {
    g.class("AcDbOle2Frame");
    g.i(70, 2);
    let (upper_left, lower_right) = ole_corners(&o.data);
    g.p(10, upper_left);
    g.p(11, lower_right);
    g.i(71, o.kind);
    g.i(72, o.mode);
    g.i(73, o.quality);
    g.i(90, i64::try_from(o.data.len()).unwrap_or(0));
    super::binary(g, 310, &o.data);
    g.s(1, "OLE");
}

/// The upper left and lower right corners of an OLE frame. Its data starts with two bytes and
/// then the four corners, from the upper left clockwise. Data too short for the four, or a corner
/// that is not a number, gives what the bridge does.
fn ole_corners(data: &[u8]) -> ([f64; 3], [f64; 3]) {
    let point = |at: usize| -> Option<[f64; 3]> {
        let n = |i: usize| data.get(at + 8 * i..)?.first_chunk().map(|b| f64::from_le_bytes(*b)).filter(|v| v.is_finite());
        Some([n(0)?, n(1)?, n(2)?])
    };
    let corners = (data.len() >= 98).then(|| point(2).zip(point(50))).flatten();
    corners.unwrap_or(([1.0, 1.0, 0.0], [0.0; 3]))
}

/// The DXF name of an entity.
fn kind(e: &Entity) -> &'static str {
    match e {
        Entity::Line { .. } => "LINE",
        Entity::Circle { .. } => "CIRCLE",
        Entity::Arc { .. } => "ARC",
        Entity::Point { .. } => "POINT",
        Entity::Text(_) => "TEXT",
        Entity::LwPolyline(_) => "LWPOLYLINE",
        Entity::Insert(_) => "INSERT",
        Entity::MText(_) => "MTEXT",
        Entity::Ellipse(_) => "ELLIPSE",
        Entity::Spline(_) => "SPLINE",
        Entity::Helix(_) => "HELIX",
        Entity::Polyline2d(_) | Entity::Polyline3d(_) | Entity::PolyfaceMesh(_) | Entity::PolygonMesh(_) => "POLYLINE",
        Entity::Solid(s) if s.trace => "TRACE",
        Entity::Solid(_) => "SOLID",
        Entity::Face3d { .. } => "3DFACE",
        Entity::Ray { .. } => "RAY",
        Entity::XLine { .. } => "XLINE",
        Entity::AttDef(_) => "ATTDEF",
        Entity::Hatch(_) => "HATCH",
        Entity::Dimension(_) => "DIMENSION",
        Entity::Leader(_) => "LEADER",
        Entity::Tolerance(_) => "TOLERANCE",
        Entity::MLine(_) => "MLINE",
        Entity::Viewport(_) => "VIEWPORT",
        Entity::Image(i) if i.wipeout => "WIPEOUT",
        Entity::Image(_) => "IMAGE",
        Entity::Proxy(_) => "ACAD_PROXY_ENTITY",
        Entity::Mesh { .. } => "MESH",
        Entity::Table { .. } => "ACAD_TABLE",
        Entity::Modeler { kind, .. } | Entity::StoredModeler { kind, .. } => kind,
        Entity::Underlay(u) => match u.kind {
            UnderlayKind::Pdf => "PDFUNDERLAY",
            UnderlayKind::Dgn => "DGNUNDERLAY",
        },
        Entity::Shape(_) => "SHAPE",
        Entity::Ole2Frame(_) => "OLE2FRAME",
        Entity::MultiLeader(_) => "MULTILEADER",
    }
}

fn round(g: &mut Groups, center: [f64; 3], radius: f64, thickness: f64, extrusion: [f64; 3]) {
    g.class("AcDbCircle");
    g.unless(39, thickness, 0.0);
    g.p(10, center);
    g.n(40, radius);
    g.normal(extrusion);
}

/// The groups TEXT, ATTDEF and ATTRIB share.
fn text(g: &mut Groups, names: &Names, t: &Text) {
    g.class("AcDbText");
    g.unless(39, t.thickness, 0.0);
    g.p(10, t.insertion);
    g.n(40, t.height);
    g.s(1, &t.value);
    g.deg(50, t.rotation);
    g.n(41, t.width_factor);
    g.deg(51, t.oblique);
    g.s(7, names.text_style(t.style));
    g.i(71, t.generation);
    g.i(72, t.horizontal);
    if t.alignment.is_some() || t.horizontal != 0 || t.vertical != 0 {
        let [x, y] = t.alignment.unwrap_or_default();
        g.p(11, [x, y, t.insertion[2]]);
    }
    g.normal(t.extrusion);
}

fn attribute(g: &mut Groups, names: &Names, a: &Attribute, definition: bool) {
    text(g, names, &a.text);
    g.class(if definition { "AcDbAttributeDefinition" } else { "AcDbAttribute" });
    if definition {
        g.s(3, &a.prompt);
    }
    g.s(2, &a.tag);
    g.i(70, a.flags);
    g.i(73, a.field_length);
    g.i(74, a.text.vertical);
    g.b(280, a.locked);
    if let Some(m) = &a.multiline {
        g.s(101, "Embedded Object");
        mtext(g, names, m);
    }
}

fn insert(g: &mut Groups, names: &Names, i: &Insert, c: &Common, paper: bool) {
    let array = i.array.unwrap_or(InsertArray { columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 });
    g.class(if i.array.is_some() { "AcDbMInsertBlock" } else { "AcDbBlockReference" });
    if !i.attributes.is_empty() {
        g.i(66, 1);
    }
    g.s(2, names.block(i.block));
    g.p(10, i.position);
    for (code, s) in (41..).zip(i.scale) {
        g.unless(code, s, 1.0);
    }
    g.unless(50, i.rotation.to_degrees(), 0.0);
    if i.array.is_some() {
        g.i(70, array.columns);
        g.i(71, array.rows);
        g.n(44, array.column_spacing);
        g.n(45, array.row_spacing);
    }
    g.normal(i.extrusion);
    super::xdata(g, names, &c.xdata);
    if i.attributes.is_empty() {
        return;
    }
    for a in &i.attributes {
        common(g, names, "ATTRIB", &a.text.common, Some(c.handle), paper);
        attribute(g, names, a, false);
        super::xdata(g, names, &a.text.common.xdata);
    }
    end_of_sequence(g, names, c);
}

/// The SEQEND after an entity's parts.
fn end_of_sequence(g: &mut Groups, names: &Names, c: &Common) {
    g.s(0, "SEQEND");
    g.h(330, Some(c.handle));
    g.class("AcDbEntity");
    g.s(8, names.layer(c.layer));
}

fn lwpolyline(g: &mut Groups, p: &LwPolyline) {
    g.class("AcDbPolyline");
    g.i(90, i64::try_from(p.vertices.len()).unwrap_or(0));
    g.i(70, i64::from(p.closed) | if p.continuous_linetype { 128 } else { 0 });
    g.n(38, p.elevation);
    g.unless(39, p.thickness, 0.0);
    // A width all segments share is given once.
    let shared = p.constant_width != 0.0 && p.vertices.iter().all(|v| v.start_width == p.constant_width && v.end_width == p.constant_width);
    if shared {
        g.n(43, p.constant_width);
    }
    for v in &p.vertices {
        g.p2(10, v.point);
        g.n(40, if shared { 0.0 } else { v.start_width });
        g.n(41, if shared { 0.0 } else { v.end_width });
        g.n(42, v.bulge);
    }
    g.normal(p.extrusion);
}

/// An MTEXT's own groups, and its columns as an embedded object.
fn mtext(g: &mut Groups, names: &Names, m: &MText) {
    g.p(10, m.insertion);
    g.n(40, m.height);
    g.n(41, m.width);
    if m.rect_height != 0.0 {
        g.n(46, m.rect_height);
    }
    g.i(71, m.attachment);
    g.i(72, m.direction);
    g.s(1, &m.value);
    g.s(7, names.text_style(m.style));
    g.normal(m.extrusion);
    g.p(11, m.x_axis);
    g.i(73, m.spacing_style);
    g.n(44, m.spacing_factor);
    if let Some(b) = &m.background {
        g.i(90, b.flags);
        g.i(63, b.color.index);
        if let Some(rgb) = b.color.rgb {
            g.i(421, rgb);
        }
        g.n(45, b.scale);
        g.i(441, b.transparency);
    }
    let Some(c) = &m.columns else { return };
    g.s(101, "Embedded Object");
    g.i(70, 1);
    g.p(10, m.x_axis);
    g.p(11, m.insertion);
    g.n(40, m.width);
    g.n(41, m.rect_height);
    g.n(42, m.drawn[1]);
    g.n(43, m.drawn[0]);
    g.i(71, c.kind);
    g.i(72, c.count);
    g.n(44, c.width);
    g.n(45, c.gutter);
    g.b(73, c.auto_height);
    g.b(74, c.reversed);
    for h in &c.heights {
        g.n(46, *h);
    }
}

fn spline(g: &mut Groups, s: &Spline) {
    g.class("AcDbSpline");
    g.normal([0.0, 0.0, 1.0]);
    g.i(70, i64::from(s.closed) | if s.periodic { 2 } else { 0 } | if s.rational { 4 } else { 0 });
    g.i(71, s.degree);
    for (code, n) in [(72, s.knots.len()), (73, s.control.len()), (74, s.fit.len())] {
        g.i(code, i64::try_from(n).unwrap_or(0));
    }
    g.n(42, s.knot_tolerance);
    g.n(43, s.control_tolerance);
    g.n(44, s.fit_tolerance);
    for (code, t) in [12, 13].into_iter().zip(s.fit_tangents.unwrap_or_default()) {
        if t != [0.0; 3] {
            g.p(code, t);
        }
    }
    for k in &s.knots {
        g.n(40, *k);
    }
    for (i, p) in s.control.iter().enumerate() {
        g.p(10, *p);
        if let Some(w) = s.weights.get(i) {
            g.n(41, *w);
        }
    }
    for p in &s.fit {
        g.p(11, *p);
    }
}

fn helix(g: &mut Groups, h: &Helix) {
    spline(g, &h.spline);
    g.class("AcDbHelix");
    g.p(10, h.base);
    g.p(11, h.start);
    g.p(12, h.axis);
    g.n(40, h.radius);
    g.n(41, h.turns);
    g.n(42, h.turn_height);
    g.b(290, h.ccw);
    g.i(280, h.constraint);
}

fn polyline2d(g: &mut Groups, names: &Names, p: &Polyline2d, paper: bool) {
    g.class("AcDb2dPolyline");
    g.i(66, 1);
    g.p(10, [0.0, 0.0, p.elevation]);
    g.i(70, p.flags);
    g.unless(39, p.thickness, 0.0);
    g.unless(40, p.start_width, 0.0);
    g.unless(41, p.end_width, 0.0);
    if p.curve_type != 0 {
        g.i(75, p.curve_type);
    }
    g.normal(p.extrusion);
    super::xdata(g, names, &p.common.xdata);
    for v in &p.vertices {
        vertex(g, names, &p.common, paper, "AcDb2dVertex");
        g.p(10, v.point);
        g.n(40, v.start_width);
        g.n(41, v.end_width);
        g.unless(42, v.bulge, 0.0);
        g.i(70, v.flags);
        g.deg(50, v.tangent);
    }
    end_of_sequence(g, names, &p.common);
}

/// What a VERTEX starts with.
fn vertex(g: &mut Groups, names: &Names, c: &Common, paper: bool, class: &str) {
    g.s(0, "VERTEX");
    g.h(330, Some(c.handle));
    g.class("AcDbEntity");
    if paper {
        g.i(67, 1);
    }
    g.s(8, names.layer(c.layer));
    g.class("AcDbVertex");
    g.class(class);
}

/// The vertices of a polyline in space or a polygon mesh, after its extended data.
fn vertices(g: &mut Groups, names: &Names, c: &Common, paper: bool, points: &[Vertex3d], flag: u8, class: &str) {
    super::xdata(g, names, &c.xdata);
    for v in points {
        vertex(g, names, c, paper, class);
        g.p(10, v.point);
        g.i(70, v.flags | flag);
    }
    end_of_sequence(g, names, c);
}

fn polyface(g: &mut Groups, names: &Names, m: &PolyfaceMesh, paper: bool) {
    g.class("AcDbPolyFaceMesh");
    g.i(66, 1);
    g.p(10, [0.0; 3]);
    g.i(70, 64);
    g.i(71, i64::try_from(m.vertices.len()).unwrap_or(0));
    g.i(72, i64::try_from(m.faces.len()).unwrap_or(0));
    super::xdata(g, names, &m.common.xdata);
    for v in &m.vertices {
        vertex(g, names, &m.common, paper, "AcDbPolyFaceMeshVertex");
        g.p(10, v.point);
        g.i(70, 192);
    }
    for f in &m.faces {
        vertex(g, names, &m.common, paper, "AcDbFaceRecord");
        g.p(10, [0.0; 3]);
        g.i(70, 128);
        for (code, v) in (71..).zip(f) {
            g.i(code, *v);
        }
    }
    end_of_sequence(g, names, &m.common);
}

fn hatch(g: &mut Groups, h: &Hatch) {
    g.class("AcDbHatch");
    g.p(10, [0.0, 0.0, h.elevation]);
    g.p(210, h.extrusion);
    g.s(2, &h.pattern);
    g.b(70, h.solid);
    g.b(71, h.associative);
    let count = |n: usize| i64::try_from(n).unwrap_or(0);
    g.i(91, count(h.paths.len()));
    for p in &h.paths {
        g.i(92, p.flags);
        match &p.shape {
            HatchShape::Polyline { closed, has_bulges, points } => {
                g.b(72, *has_bulges);
                g.b(73, *closed);
                g.i(93, count(points.len()));
                for (q, bulge) in points {
                    g.p2(10, *q);
                    if *has_bulges {
                        g.n(42, *bulge);
                    }
                }
            }
            HatchShape::Edges(edges) => {
                g.i(93, count(edges.len()));
                edges.iter().for_each(|e| hatch_edge(g, e));
            }
        }
        g.i(97, count(p.sources.len()));
        p.sources.iter().for_each(|s| g.h(330, Some(*s)));
    }
    g.i(75, h.style);
    g.i(76, h.pattern_type);
    if !h.solid {
        g.deg(52, h.angle);
        g.n(41, h.scale);
        g.b(77, h.double);
        g.i(78, count(h.lines.len()));
        for l in &h.lines {
            g.deg(53, l.angle);
            g.n(43, l.base[0]);
            g.n(44, l.base[1]);
            g.n(45, l.offset[0]);
            g.n(46, l.offset[1]);
            g.i(79, count(l.dashes.len()));
            l.dashes.iter().for_each(|d| g.n(49, *d));
        }
    }
    g.unless(47, h.pixel_size, 0.0);
    g.i(98, count(h.seeds.len()));
    h.seeds.iter().for_each(|p| g.p2(10, *p));
    let Some(x) = &h.gradient else { return };
    g.i(450, 1);
    g.i(451, 0);
    g.n(460, x.angle);
    g.n(461, x.shift);
    g.b(452, x.single);
    g.n(462, x.tint);
    g.i(453, count(x.colors.len()));
    for (at, color) in &x.colors {
        g.n(463, *at);
        g.i(63, color.index);
        if let Some(rgb) = color.rgb {
            g.i(421, rgb);
        }
    }
    g.s(470, &x.name);
}

fn hatch_edge(g: &mut Groups, e: &HatchEdge) {
    let count = |n: usize| i64::try_from(n).unwrap_or(0);
    match e {
        HatchEdge::Line { start, end } => {
            g.i(72, 1);
            g.p2(10, *start);
            g.p2(11, *end);
        }
        HatchEdge::Arc { center, radius, start, end, ccw } => {
            g.i(72, 2);
            g.p2(10, *center);
            g.n(40, *radius);
            g.deg(50, *start);
            g.deg(51, *end);
            g.b(73, *ccw);
        }
        HatchEdge::Ellipse { center, major_axis, ratio, start, end, ccw } => {
            g.i(72, 3);
            g.p2(10, *center);
            g.p2(11, *major_axis);
            g.n(40, *ratio);
            g.deg(50, *start);
            g.deg(51, *end);
            g.b(73, *ccw);
        }
        HatchEdge::Spline { degree, rational, periodic, knots, control, fit, fit_tangents } => {
            g.i(72, 4);
            g.i(94, *degree);
            g.b(73, *rational);
            g.b(74, *periodic);
            g.i(95, count(knots.len()));
            g.i(96, count(control.len()));
            knots.iter().for_each(|k| g.n(40, *k));
            for (p, w) in control {
                g.p2(10, *p);
                if *rational {
                    g.n(42, *w);
                }
            }
            if !fit.is_empty() {
                g.i(97, count(fit.len()));
                fit.iter().for_each(|p| g.p2(11, *p));
                if let Some([a, b]) = fit_tangents {
                    g.p2(12, *a);
                    g.p2(13, *b);
                }
            }
        }
    }
}

fn dimension(g: &mut Groups, names: &Names, d: &Dimension) {
    g.class("AcDbDimension");
    g.s(2, names.block(d.block));
    g.p(10, d.definition);
    g.p(11, d.text_middle);
    if d.insertion[..2] != [0.0; 2] {
        g.p(12, d.insertion);
    }
    let kind = match d.kind {
        DimensionKind::Linear { .. } => 0,
        DimensionKind::Aligned { .. } => 1,
        DimensionKind::Angular => 2,
        DimensionKind::Diameter { .. } => 3,
        DimensionKind::Radius { .. } => 4,
        DimensionKind::Angular3Point => 5,
        DimensionKind::Ordinate { x_type } => 6 | if x_type { 64 } else { 0 },
    };
    g.i(70, kind | if d.user_text_position { 128 } else { 0 });
    if !d.text.is_empty() {
        g.s(1, &d.text);
    }
    g.normal(d.extrusion);
    g.n(42, d.measurement);
    g.deg(53, d.text_rotation);
    g.unless(51, d.horizontal_direction.to_degrees(), 0.0);
    g.i(71, d.attachment);
    g.i(72, d.spacing_style);
    g.unless(41, d.spacing_factor, 1.0);
    g.s(3, names.dim_style(d.style));
    match d.kind {
        DimensionKind::Linear { rotation, oblique } => {
            g.class("AcDbAlignedDimension");
            g.p(13, d.point13);
            g.p(14, d.point14);
            g.deg(50, rotation);
            g.unless(52, oblique.to_degrees(), 0.0);
            g.class("AcDbRotatedDimension");
        }
        DimensionKind::Aligned { oblique } => {
            g.class("AcDbAlignedDimension");
            g.p(13, d.point13);
            g.p(14, d.point14);
            g.unless(52, oblique.to_degrees(), 0.0);
        }
        DimensionKind::Angular => {
            g.class("AcDb2LineAngularDimension");
            g.p(13, d.point13);
            g.p(14, d.point14);
            g.p(15, d.point15);
            g.p(16, d.point16);
        }
        DimensionKind::Angular3Point => {
            g.class("AcDb3PointAngularDimension");
            g.p(13, d.point13);
            g.p(14, d.point14);
            g.p(15, d.point15);
        }
        DimensionKind::Diameter { leader } | DimensionKind::Radius { leader } => {
            g.class(if kind == 3 { "AcDbDiametricDimension" } else { "AcDbRadialDimension" });
            g.p(15, d.point15);
            g.n(40, leader);
        }
        DimensionKind::Ordinate { .. } => {
            g.class("AcDbOrdinateDimension");
            g.p(13, d.point13);
            g.p(14, d.point14);
        }
    }
}

fn leader(g: &mut Groups, names: &Names, l: &Leader) {
    g.class("AcDbLeader");
    g.s(3, names.dim_style(l.style));
    g.b(71, l.arrowhead);
    g.b(72, l.spline);
    g.i(73, l.annotation_type);
    g.i(74, 0);
    g.b(75, l.hook_on_x);
    g.n(40, l.box_height);
    g.n(41, l.box_width);
    g.i(76, i64::try_from(l.vertices.len()).unwrap_or(0));
    l.vertices.iter().for_each(|v| g.p(10, *v));
    g.p(210, l.extrusion);
    for (code, v) in [(211, l.x_direction), (212, l.block_offset), (213, l.annotation_offset)] {
        for (i, x) in (0..).zip(v) {
            g.n(code + 10 * i, x);
        }
    }
    g.link(340, l.annotation);
}

fn mline(g: &mut Groups, names: &Names, m: &MLine) {
    g.class("AcDbMline");
    g.s(2, names.mline_style(m.style));
    g.h(340, m.style);
    g.n(40, m.scale);
    g.i(70, m.justification);
    g.i(71, m.flags);
    g.i(72, i64::try_from(m.vertices.len()).unwrap_or(0));
    g.i(73, m.lines);
    g.p(10, m.base);
    g.p(210, m.extrusion);
    for v in &m.vertices {
        g.p(11, v.point);
        g.p(12, v.direction);
        g.p(13, v.miter);
        for [segments, fills] in &v.parameters {
            for (count, value, list) in [(74, 41, segments), (75, 42, fills)] {
                g.i(count, i64::try_from(list.len()).unwrap_or(0));
                list.iter().for_each(|x| g.n(value, *x));
            }
        }
    }
}

fn viewport(g: &mut Groups, v: &Viewport, sheet: i64) {
    g.class("AcDbViewport");
    g.p(10, v.center);
    g.n(40, v.width);
    g.n(41, v.height);
    g.i(68, 1);
    g.i(69, sheet);
    g.i(90, v.status);
    g.p2(12, v.view_center);
    g.p2(13, v.snap_base);
    g.p2(14, v.snap_spacing);
    g.p2(15, v.grid_spacing);
    g.p(16, v.direction);
    g.p(17, v.target);
    g.n(42, v.lens);
    g.n(43, v.clip_planes[0]);
    g.n(44, v.clip_planes[1]);
    g.n(45, v.view_height);
    g.deg(50, v.snap_angle);
    g.deg(51, v.twist);
    g.i(72, v.circle_zoom);
    v.frozen_layers.iter().for_each(|l| g.h(331, Some(*l)));
    g.link(340, v.clip_boundary);
    if !v.style_sheet.is_empty() {
        g.s(1, &v.style_sheet);
    }
    g.i(281, v.render_mode);
}

fn image(g: &mut Groups, i: &Image) {
    g.class(if i.wipeout { "AcDbWipeout" } else { "AcDbRasterImage" });
    g.i(90, 0);
    g.p(10, i.insertion);
    g.p(11, i.u);
    g.p(12, i.v);
    g.p2(13, i.size);
    g.link(340, i.definition);
    g.i(70, i.display);
    g.b(280, i.clipping);
    for (code, v) in (281..).zip(i.adjust) {
        g.i(code, v);
    }
    if i.clip_inside {
        g.b(290, true);
    }
    g.i(71, if i.rectangular { 1 } else { 2 });
    g.i(91, i64::try_from(i.boundary.len()).unwrap_or(0));
    i.boundary.iter().for_each(|p| g.p2(14, *p));
}

#[cfg(test)]
mod tests {
    use super::{Groups, Mesh, subdivision_mesh};
    use nodalia_dxf::Tag;

    #[test]
    fn subdivision_faces_and_edges_are_separate_lists_of_group_90() {
        let mesh = Mesh {
            blend: true,
            level: 2,
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            faces: vec![3, 0, 1, 2],
            edges: vec![[2, 0]],
            creases: vec![-1.],
        };
        let mut g = Groups::default();
        subdivision_mesh(&mut g, &mesh);
        assert_eq!(g.0[..5], [Tag::s(100, "AcDbSubDMesh"), Tag::i(71, 2), Tag::i(72, 1), Tag::i(91, 2), Tag::i(92, 3)]);
        assert_eq!(
            g.0[14..],
            [
                Tag::i(93, 4),
                Tag::i(90, 3),
                Tag::i(90, 0),
                Tag::i(90, 1),
                Tag::i(90, 2),
                Tag::i(94, 1),
                Tag::i(90, 2),
                Tag::i(90, 0),
                Tag::i(95, 1),
                Tag::f(140, -1.),
                Tag::i(90, 0),
            ]
        );
    }
}
