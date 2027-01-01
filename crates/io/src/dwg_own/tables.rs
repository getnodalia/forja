//! The header and the symbol tables of a DWG as DXF groups.

use std::collections::HashSet;

use forja_dwg::Drawing;
use forja_dwg::object::Links;
use forja_dwg::objects::ObjectData;
use forja_dwg::table::{Block, Camera, Dash, DimStyle, Layer, Linetype, TextStyle, Vport};
use forja_dwg::vars::{Value, lineweight};
use forja_dwg::version::Version;

use super::groups::{Groups, closest, hex};
use super::names::Names;

/// The jog angle (DIMJOGANG, radians) of every style in a file the bridge wrote.
const BRIDGE_JOG_ANGLE: f64 = 0.0873;

/// The group codes of a dimension style's variables, in the order DXF has them.
const DIM_CODES: &[(i32, &str)] = &[
    (3, "DIMPOST"),
    (4, "DIMAPOST"),
    (40, "DIMSCALE"),
    (41, "DIMASZ"),
    (42, "DIMEXO"),
    (43, "DIMDLI"),
    (44, "DIMEXE"),
    (45, "DIMRND"),
    (46, "DIMDLE"),
    (47, "DIMTP"),
    (48, "DIMTM"),
    (49, "DIMFXL"),
    (50, "DIMJOGANG"),
    (69, "DIMTFILL"),
    (70, "DIMTFILLCLR"),
    (140, "DIMTXT"),
    (141, "DIMCEN"),
    (142, "DIMTSZ"),
    (143, "DIMALTF"),
    (144, "DIMLFAC"),
    (145, "DIMTVP"),
    (146, "DIMTFAC"),
    (147, "DIMGAP"),
    (148, "DIMALTRND"),
    (71, "DIMTOL"),
    (72, "DIMLIM"),
    (73, "DIMTIH"),
    (74, "DIMTOH"),
    (75, "DIMSE1"),
    (76, "DIMSE2"),
    (77, "DIMTAD"),
    (78, "DIMZIN"),
    (79, "DIMAZIN"),
    (90, "DIMARCSYM"),
    (170, "DIMALT"),
    (171, "DIMALTD"),
    (172, "DIMTOFL"),
    (173, "DIMSAH"),
    (174, "DIMTIX"),
    (175, "DIMSOXD"),
    (176, "DIMCLRD"),
    (177, "DIMCLRE"),
    (178, "DIMCLRT"),
    (179, "DIMADEC"),
    (271, "DIMDEC"),
    (272, "DIMTDEC"),
    (273, "DIMALTU"),
    (274, "DIMALTTD"),
    (275, "DIMAUNIT"),
    (276, "DIMFRAC"),
    (277, "DIMLUNIT"),
    (278, "DIMDSEP"),
    (279, "DIMTMOVE"),
    (280, "DIMJUST"),
    (281, "DIMSD1"),
    (282, "DIMSD2"),
    (283, "DIMTOLJ"),
    (284, "DIMTZIN"),
    (285, "DIMALTZ"),
    (286, "DIMALTTZ"),
    (288, "DIMUPT"),
    (289, "DIMATFIT"),
    (290, "DIMFXLON"),
    (371, "DIMLWD"),
    (372, "DIMLWE"),
    (340, "DIMTXSTY"),
    (341, "DIMLDRBLK"),
    (342, "DIMBLK"),
    (343, "DIMBLK1"),
    (344, "DIMBLK2"),
    (345, "DIMLTYPE"),
    (346, "DIMLTEX1"),
    (347, "DIMLTEX2"),
];

/// The header section.
pub(super) fn header(g: &mut Groups, names: &Names, d: &Drawing) {
    g.s(9, "$ACADVER");
    g.s(1, d.version.code());
    if let Some(page) = forja_dwg::codepage::name(d.codepage) {
        g.s(9, "$DWGCODEPAGE");
        g.s(3, page);
    }
    summary(g, d);
    for (name, default) in OUTSIDE {
        if d.header.contains_key(name) {
            continue;
        }
        let v = variable(d, name).unwrap_or(default);
        g.s(9, format!("${name}"));
        match v.trim().parse::<i64>() {
            Ok(n) => g.i(280, n),
            Err(_) => g.s(1, v),
        }
    }
    for (name, v) in &d.header {
        g.s(9, format!("${name}"));
        match v {
            Value::Int(n) => g.i(70, *n),
            // DXF has an index here: the closest one.
            Value::Rgb(c) => g.i(62, super::groups::closest(*c)),
            Value::Real(r) if *name == "ANGBASE" => g.deg(50, *r),
            Value::Real(r) => g.n(40, *r),
            Value::Text(s) => g.s(1, s),
            Value::Point(p) => g.p(10, *p),
            Value::Handle(h) if *name == "HANDSEED" => g.h(5, *h),
            Value::Handle(h) => g.s(2, names.any(*h)),
        }
    }
}

/// Variables of a DXF header that a file of the 2000 format keeps in a dictionary, and what they
/// are when it does not have them.
const OUTSIDE: &[(&str, &str)] =
    &[("XCLIPFRAME", "2"), ("INDEXCTL", "0"), ("SORTENTS", "127"), ("HIDETEXT", "1"), ("DIMASSOC", "2"), ("PROJECTNAME", "")];

/// The variable with this name among those that are objects of their own.
fn variable<'a>(d: &'a Drawing, name: &str) -> Option<&'a str> {
    let all = d.dictionary(d.named_objects()?.get("AcDbVariableDictionary")?)?;
    match &d.objects.get(&all.get(name)?)?.data {
        ObjectData::Variable(v) => Some(v),
        _ => None,
    }
}

/// The document's properties, those it has.
fn summary(g: &mut Groups, d: &Drawing) {
    let s = &d.summary;
    let line = |v: &str| v.replace("\r\n", "\\P").replace(['\n', '\r'], "\\P");
    let texts = [
        ("$TITLE", &s.title),
        ("$SUBJECT", &s.subject),
        ("$AUTHOR", &s.author),
        ("$KEYWORDS", &s.keywords),
        ("$COMMENTS", &s.comments),
        ("$LASTSAVEDBY", &s.last_saved_by),
        ("$REVISIONNUMBER", &s.revision),
    ];
    for (name, v) in texts.into_iter().filter(|(_, v)| !v.is_empty()) {
        g.s(9, name);
        g.s(1, line(v));
    }
    for (name, v) in &s.custom {
        g.s(9, "$CUSTOMPROPERTYTAG");
        g.s(1, line(name));
        g.s(9, "$CUSTOMPROPERTY");
        g.s(1, line(v));
    }
}

/// The CLASSES section.
pub(super) fn classes(g: &mut Groups, d: &Drawing) {
    for c in &d.classes {
        g.s(0, "CLASS");
        g.s(1, &c.dxf_name);
        g.s(2, &c.cpp_name);
        g.s(3, &c.application);
        g.i(90, c.proxy_flags);
        if d.version > Version::R2000 {
            g.i(91, c.instances);
        }
        g.b(280, c.missing);
        g.b(281, c.is_entity);
    }
}

/// The TABLES section.
pub(super) fn tables(g: &mut Groups, names: &Names, d: &Drawing) {
    table(
        g,
        d,
        "VPORT",
        64,
        d.vports.iter().map(|v| v.handle),
        |g, h| {
            for v in d.vports.iter().filter(|v| v.handle == h) {
                vport(g, v);
            }
        },
        names,
    );
    let standard = d.text_styles.iter().find(|(_, s)| s.name.eq_ignore_ascii_case("Standard")).map(|(h, _)| *h);
    table(
        g,
        d,
        "LTYPE",
        56,
        d.linetypes.keys().copied(),
        |g, h| {
            if let Some(x) = d.linetypes.get(&h) {
                linetype(g, x, standard);
            }
        },
        names,
    );
    table(
        g,
        d,
        "LAYER",
        50,
        d.layers.keys().copied(),
        |g, h| {
            if let Some(x) = d.layers.get(&h) {
                layer(g, names, x);
            }
        },
        names,
    );
    table(
        g,
        d,
        "STYLE",
        52,
        d.text_styles.keys().copied(),
        |g, h| {
            if let Some(x) = d.text_styles.get(&h) {
                text_style(g, x);
            }
        },
        names,
    );
    table(
        g,
        d,
        "VIEW",
        60,
        d.views.iter().map(|v| v.handle),
        |g, h| {
            for v in d.views.iter().filter(|v| v.handle == h) {
                g.class("AcDbViewTableRecord");
                g.s(2, &v.name);
                g.b(70, v.paper_space);
                let Camera { height, width, center, target, direction, twist, lens, clip_planes } = v.camera;
                g.n(40, height);
                g.p2(10, center);
                g.n(41, width);
                g.p(11, direction);
                g.p(12, target);
                g.n(42, lens);
                g.n(43, clip_planes[0]);
                g.n(44, clip_planes[1]);
                g.deg(50, twist);
            }
        },
        names,
    );
    table(
        g,
        d,
        "UCS",
        62,
        d.ucss.iter().map(|v| v.handle),
        |g, h| {
            for u in d.ucss.iter().filter(|v| v.handle == h) {
                g.class("AcDbUCSTableRecord");
                g.s(2, &u.name);
                g.i(70, 0);
                g.p(10, u.origin);
                g.p(11, u.x_axis);
                g.p(12, u.y_axis);
            }
        },
        names,
    );
    table(
        g,
        d,
        "APPID",
        66,
        d.app_ids.keys().copied(),
        |g, h| {
            if let Some(x) = d.app_ids.get(&h) {
                g.class("AcDbRegAppTableRecord");
                g.s(2, &x.name);
                g.i(70, 0);
            }
        },
        names,
    );
    table(
        g,
        d,
        "DIMSTYLE",
        68,
        d.dim_styles.keys().copied(),
        |g, h| {
            if let Some(x) = d.dim_styles.get(&h) {
                dim_style(g, x);
            }
        },
        names,
    );
    table(
        g,
        d,
        "BLOCK_RECORD",
        48,
        d.blocks.keys().copied(),
        |g, h| {
            if let Some(x) = d.blocks.get(&h) {
                block_record(g, names, x);
            }
        },
        names,
    );
}

/// The handles of a table's records in its own order, then any it does not list.
pub(super) fn in_order(d: &Drawing, code: u16, all: impl Iterator<Item = u64>) -> Vec<u64> {
    let all: Vec<u64> = all.collect();
    let known: HashSet<u64> = all.iter().copied().collect();
    let mut seen = HashSet::new();
    let listed = d.tables.get(&code).map(|t| t.entries.as_slice()).unwrap_or_default();
    listed.iter().chain(&all).copied().filter(|h| known.contains(h) && seen.insert(*h)).collect()
}

fn table(g: &mut Groups, d: &Drawing, kind: &str, code: u16, all: impl Iterator<Item = u64>, own: impl Fn(&mut Groups, u64), names: &Names) {
    let mut order = in_order(d, code, all);
    // The bridge lists the records people pick from by handle, whatever order the table's
    // control has them in, and Forja's lists must not differ.
    if matches!(kind, "LTYPE" | "LAYER" | "STYLE" | "DIMSTYLE") {
        order.sort_unstable();
    }
    g.s(0, "TABLE");
    g.s(2, kind);
    let control = d.tables.get(&code);
    g.h(5, control.map(|t| t.handle));
    super::links(g, &[], control.and_then(|t| t.dictionary));
    g.h(330, None);
    g.class("AcDbSymbolTable");
    g.i(70, i64::try_from(order.len()).unwrap_or(0));
    let none = Links::default();
    for h in order {
        let links = d.links.get(&h).unwrap_or(&none);
        g.s(0, kind);
        g.h(if kind == "DIMSTYLE" { 105 } else { 5 }, Some(h));
        super::links(g, &links.reactors, links.dictionary);
        g.h(330, links.owner);
        g.class("AcDbSymbolTableRecord");
        own(g, h);
        super::xdata(g, names, &links.xdata);
    }
    g.s(0, "ENDTAB");
}

fn vport(g: &mut Groups, v: &Vport) {
    g.class("AcDbViewportTableRecord");
    g.s(2, &v.name);
    g.i(70, 0);
    let c = &v.camera;
    g.p2(10, v.corners[0]);
    g.p2(11, v.corners[1]);
    g.p2(12, c.center);
    g.p2(13, v.snap_base);
    g.p2(14, v.snap_spacing);
    g.p2(15, v.grid_spacing);
    g.p(16, c.direction);
    g.p(17, c.target);
    g.n(40, c.height);
    // The file has the width; DXF, its ratio to the height.
    g.n(41, if c.height == 0.0 { 0.0 } else { c.width / c.height });
    g.n(42, c.lens);
    g.n(43, c.clip_planes[0]);
    g.n(44, c.clip_planes[1]);
    g.deg(50, v.snap_rotation);
    g.deg(51, c.twist);
    g.b(75, v.snap);
    g.b(76, v.grid);
    g.b(77, v.snap_isometric);
    g.i(78, v.snap_isopair);
}

fn linetype(g: &mut Groups, x: &Linetype, standard: Option<u64>) {
    g.class("AcDbLinetypeTableRecord");
    g.s(2, &x.name);
    g.i(70, 0);
    g.s(3, &x.description);
    g.i(72, 65);
    g.i(73, i64::try_from(x.dashes.len()).unwrap_or(0));
    g.n(40, x.length);
    for Dash { length, flags, shape, text, offset, scale, rotation, style } in &x.dashes {
        g.n(49, *length);
        g.i(74, *flags);
        if flags & 6 != 0 {
            g.i(75, *shape);
            // The bridge gives a shape or text with no style the standard one.
            g.h(340, style.or(standard));
            g.n(46, *scale);
            g.deg(50, *rotation);
            g.n(44, offset[0]);
            g.n(45, offset[1]);
            if flags & 2 != 0 {
                g.s(9, text);
            }
        }
    }
}

fn layer(g: &mut Groups, names: &Names, x: &Layer) {
    g.class("AcDbLayerTableRecord");
    g.s(2, &x.name);
    g.i(70, i64::from(x.frozen) | if x.frozen_in_new { 2 } else { 0 } | if x.locked { 4 } else { 0 });
    // A negative colour is a layer that is off.
    g.i(62, if x.off { -i64::from(x.color) } else { i64::from(x.color) });
    if let Some(rgb) = x.true_color {
        g.i(420, rgb);
    }
    if let Some(book) = &x.color_book {
        g.s(430, book);
    }
    g.s(6, names.linetype(x.linetype));
    g.b(290, x.plot);
    g.i(370, lineweight(x.lineweight));
    g.link(390, x.plot_style);
    g.link(347, x.material);
}

fn text_style(g: &mut Groups, x: &TextStyle) {
    g.class("AcDbTextStyleTableRecord");
    g.s(2, &x.name);
    g.i(70, i64::from(x.shape_file) | if x.vertical { 4 } else { 0 });
    g.n(40, x.height);
    g.n(41, x.width_factor);
    g.deg(50, x.oblique);
    g.i(71, x.generation);
    g.n(42, x.last_height);
    g.s(3, &x.font);
    g.s(4, &x.big_font);
}

fn dim_style(g: &mut Groups, x: &DimStyle) {
    g.class("AcDbDimStyleTableRecord");
    g.s(2, &x.name);
    g.i(70, 0);
    for (code, name) in DIM_CODES {
        match x.vars.get(name) {
            // The writer Forja saves with puts this one in every style, whatever its angle.
            Some(Value::Real(BRIDGE_JOG_ANGLE)) if *code == 50 => {}
            // The background of the text and its colour are there only when they are set.
            Some(Value::Int(0)) if matches!(code, 69 | 70) => {}
            Some(Value::Int(n)) => g.i(*code, *n),
            Some(Value::Real(r)) => g.n(*code, *r),
            Some(Value::Text(s)) => g.s(*code, s),
            Some(Value::Handle(h)) => g.link(*code, *h),
            // DXF has room for an index alone.
            Some(Value::Rgb(rgb)) => g.i(*code, closest(*rgb)),
            Some(Value::Point(_)) | None => {}
        }
    }
}

fn block_record(g: &mut Groups, names: &Names, b: &Block) {
    g.class("AcDbBlockTableRecord");
    g.s(2, names.block(Some(b.handle)));
    g.h(340, b.layout);
    g.i(70, b.units);
    g.b(280, b.explodable);
    g.i(281, b.scaling);
}

/// A block's BLOCK record.
pub(super) fn block_begin(g: &mut Groups, names: &Names, d: &Drawing, b: &Block, paper: bool) {
    let name = names.block(Some(b.handle));
    marker(g, names, d, "BLOCK", b.begin, b.handle, paper);
    g.class("AcDbBlockBegin");
    g.s(2, name);
    let flags = [(b.anonymous, 1), (b.has_attributes, 2), (b.xref || b.overlay, 4), (b.overlay, 8)];
    g.i(70, flags.iter().filter(|f| f.0).map(|f| f.1).sum::<i64>());
    g.p(10, b.base);
    g.s(3, name);
    g.s(1, &b.xref_path);
    if !b.description.is_empty() {
        g.s(4, &b.description);
    }
    if let Some((_, c)) = b.begin.and_then(|h| d.markers.get(&h)) {
        super::xdata(g, names, &c.xdata);
    }
}

/// A block's ENDBLK record.
pub(super) fn block_end(g: &mut Groups, names: &Names, d: &Drawing, b: &Block, paper: bool) {
    marker(g, names, d, "ENDBLK", b.end, b.handle, paper);
    g.class("AcDbBlockEnd");
}

fn marker(g: &mut Groups, names: &Names, d: &Drawing, kind: &str, h: Option<u64>, block: u64, paper: bool) {
    if let Some((_, c)) = h.and_then(|h| d.markers.get(&h)) {
        super::entities::common(g, names, kind, c, Some(block), paper);
        return;
    }
    g.s(0, kind);
    g.s(5, hex(h.unwrap_or(0)));
    g.h(330, Some(block));
    g.class("AcDbEntity");
    g.s(8, "0");
}
