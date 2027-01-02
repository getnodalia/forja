// SPDX-License-Identifier: MIT OR Apache-2.0
//! Styles and other objects that are read as the groups a DXF file has for them.
//!
//! Their layouts come from the public specification where it has them (table and multileader
//! styles) and from comparing files with the DXF of the same drawing where it does not (visual
//! styles, materials, view styles). So nothing is guessed: an object whose fields don't end
//! exactly where its data does, or with a value never seen in a field of unknown length, is not
//! read ([`read`] gives `None`), and the drawing reports it as skipped.

use crate::bits::Bits;
use crate::error::{Error, Result};
use crate::object::Handles;
use crate::objects::XValue;
use crate::version::Version;

mod dynamic;
mod geodata;
mod history;
mod linked;
mod mleader;
mod table_content;
mod table_entity;
pub(crate) use mleader::multileader;
pub(crate) use table_entity::table_entity;

/// An object as the groups a DXF file has for it, from its first subclass marker on.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Its DXF name.
    pub kind: &'static str,
    /// The groups, in order. A colour is its index and, when it has one, its true colour
    /// (420). Group 7 is the handle of the text style, which a DXF file names.
    pub groups: Vec<(u16, XValue)>,
}

/// The kinds [`read`] knows.
const KINDS: &[&str] = &[
    "GEODATA",
    "PDFDEFINITION",
    "DGNDEFINITION",
    "DATATABLE",
    "TABLECONTENT",
    "TABLEGEOMETRY",
    "ACSH_HISTORY_CLASS",
    "ACSH_BOX_CLASS",
    "ACSH_EXTRUSION_CLASS",
    "BREAKDATA",
    "ACDBPERSSUBENTMANAGER",
    "ACDBASSOCPERSSUBENTMANAGER",
    "ACDBASSOCACTION",
    "ACDBASSOCNETWORK",
    "ACDBASSOCDEPENDENCY",
    "ACDB_TEXTOBJECTCONTEXTDATA_CLASS",
    "SUN",
    "DBCOLOR",
    "FIELDLIST",
    "IMAGEDEF_REACTOR",
    "VISUALSTYLE",
    "MATERIAL",
    "MLEADERSTYLE",
    "TABLESTYLE",
    "CELLSTYLEMAP",
    "ACDBDETAILVIEWSTYLE",
    "ACDBSECTIONVIEWSTYLE",
    "DIMASSOC",
    "FIELD",
    "MENTALRAYRENDERSETTINGS",
    "RAPIDRTRENDERSETTINGS",
];

/// The kind with this DXF name, when [`read`] knows it.
pub(crate) fn kind(name: &str) -> Option<&'static str> {
    KINDS.iter().chain(dynamic::KINDS).find(|k| **k == name).copied()
}

/// A value this reader does not know the meaning of: the object is left unread.
const UNKNOWN: Error = Error::Invalid("value of unknown meaning");

/// The object's own fields, or `None` when they are not laid out as this reader knows.
pub(crate) fn read(kind: &'static str, f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Option<(Record, Option<u64>)> {
    let mut template = None;
    let mut r = Reader { f, handles, out: Vec::new() };
    let fields = match kind {
        "GEODATA" => geodata::read(&mut r),
        "PDFDEFINITION" => underlay_definition(&mut r),
        "DGNDEFINITION" if r.since(Version::R2010) => underlay_definition(&mut r),
        "DATATABLE" => linked::data_table(&mut r),
        "TABLECONTENT" if !r.since(Version::R2007) => table_content::standalone(&mut r),
        "TABLEGEOMETRY" => linked::table_geometry(&mut r),
        "ACSH_HISTORY_CLASS" => history::history(&mut r),
        "ACSH_BOX_CLASS" => history::box_node(&mut r),
        "ACSH_EXTRUSION_CLASS" => history::extrusion(&mut r),
        "BREAKDATA" => linked::break_data(&mut r),
        "ACDBPERSSUBENTMANAGER" | "ACDBASSOCPERSSUBENTMANAGER" => linked::persistent(kind, &mut r),
        "ACDBASSOCACTION" | "ACDBASSOCNETWORK" | "ACDBASSOCDEPENDENCY" => linked::association(kind, &mut r),
        "ACDB_TEXTOBJECTCONTEXTDATA_CLASS" => text_context(&mut r),
        "SUN" => sun(&mut r),
        "DBCOLOR" => color(&mut r),
        "FIELDLIST" => field_list(&mut r),
        "IMAGEDEF_REACTOR" => image_reactor(&mut r),
        "VISUALSTYLE" => visual_style(&mut r),
        "MATERIAL" => material(&mut r),
        "MLEADERSTYLE" => multileader_style(&mut r),
        "TABLESTYLE" => table_style(&mut r, &mut template),
        "CELLSTYLEMAP" => cell_styles(&mut r),
        "ACDBDETAILVIEWSTYLE" => detail_view_style(&mut r),
        "ACDBSECTIONVIEWSTYLE" => section_view_style(&mut r),
        "DIMASSOC" => dim_assoc(&mut r),
        "FIELD" => field(&mut r),
        "MENTALRAYRENDERSETTINGS" => mental_ray_settings(&mut r),
        "RAPIDRTRENDERSETTINGS" => rapid_settings(&mut r),
        _ => dynamic::read(kind, &mut r),
    };
    let groups = std::mem::take(&mut r.out);
    let whole = r.f.remaining() == 0 && r.f.no_more_texts();
    (fields.is_ok() && whole).then_some((Record { kind, groups }, template))
}

/// Reads fields and notes them as groups.
struct Reader<'r, 'a, 'h> {
    f: &'r mut Bits<'a>,
    handles: &'r mut Handles<'h>,
    out: Vec<(u16, XValue)>,
}

impl Reader<'_, '_, '_> {
    fn since(&self, version: Version) -> bool {
        self.f.since(version)
    }

    /// A whole number of its own, not from the file.
    fn put(&mut self, code: u16, v: impl Into<i64>) {
        self.out.push((code, XValue::Int(v.into())));
    }

    fn text(&mut self, code: u16, v: impl Into<String>) {
        self.out.push((code, XValue::Text(v.into())));
    }

    fn class(&mut self, name: &str) {
        self.text(100, name);
    }

    /// A short (BS).
    fn bs(&mut self, code: u16) -> Result<u16> {
        let v = self.f.bs()?;
        self.put(code, v as i16);
        Ok(v)
    }

    /// A long (BL).
    fn bl(&mut self, code: u16) -> Result<u32> {
        let v = self.f.bl()?;
        self.put(code, v as i32);
        Ok(v)
    }

    /// A byte.
    fn rc(&mut self, code: u16) -> Result<u8> {
        let v = self.f.rc()?;
        self.put(code, v);
        Ok(v)
    }

    /// A flag.
    fn b(&mut self, code: u16) -> Result<bool> {
        let v = self.f.bit()?;
        self.put(code, v);
        Ok(v)
    }

    /// A real.
    fn bd(&mut self, code: u16) -> Result<f64> {
        let v = self.f.bd()?;
        self.out.push((code, XValue::Real(v)));
        Ok(v)
    }

    /// Reals.
    fn reals(&mut self, codes: impl IntoIterator<Item = u16>) -> Result<()> {
        codes.into_iter().try_for_each(|c| self.bd(c).map(|_| ()))
    }

    /// A point: three reals, whose groups are ten apart.
    fn point(&mut self, code: u16) -> Result<()> {
        let [x, y, z] = self.f.bd3()?;
        self.out.extend([(code, XValue::Real(x)), (code + 10, XValue::Real(y)), (code + 20, XValue::Real(z))]);
        Ok(())
    }

    /// A two-dimensional point stored without bit-double compression.
    fn raw_pair(&mut self, code: u16) -> Result<()> {
        let [x, y] = self.f.rd2()?;
        if !x.is_finite() || !y.is_finite() {
            return Err(UNKNOWN);
        }
        self.out.extend([(code, XValue::Real(x)), (code + 10, XValue::Real(y))]);
        Ok(())
    }

    fn required_handle(&mut self, code: u16) -> Result<()> {
        let handle = self.handles.next()?.ok_or(UNKNOWN)?;
        self.out.push((code, XValue::Handle(handle)));
        Ok(())
    }

    fn end_of_links(&self) -> Result<()> {
        self.handles.at_end().then_some(()).ok_or(UNKNOWN)
    }

    /// A text.
    fn tv(&mut self, code: u16) -> Result<()> {
        let v = self.f.string()?;
        self.text(code, v);
        Ok(())
    }

    /// A handle; the null one as 0.
    fn h(&mut self, code: u16) -> Result<()> {
        let v = self.handles.next()?.unwrap_or(0);
        self.out.push((code, XValue::Handle(v)));
        Ok(())
    }

    /// A handle, noted only when it is not null.
    fn link(&mut self, code: u16) -> Result<()> {
        if let Some(h) = self.handles.next()? {
            self.out.push((code, XValue::Handle(h)));
        }
        Ok(())
    }

    /// A colour (CMC), with its true colour in 420.
    fn cmc(&mut self, code: u16) -> Result<()> {
        let c = self.f.cmc()?;
        self.color(code, c.index, c.rgb);
        Ok(())
    }

    /// A colour written in full in every version.
    fn full_color(&mut self, code: u16) -> Result<()> {
        let c = self.f.color_in_full()?;
        self.color(code, c.index, c.rgb);
        Ok(())
    }

    fn color(&mut self, code: u16, index: u16, rgb: Option<u32>) {
        self.put(code, index);
        if let Some(rgb) = rgb {
            self.put(420, rgb);
        }
    }

    /// A colour as the long later versions have.
    fn long_color(&mut self, code: u16) -> Result<()> {
        let v = self.f.long_color()?;
        self.put(code, v as i32);
        Ok(())
    }

    /// Give the groups noted since `from` the order of `codes`, which names each of them once.
    fn reorder(&mut self, from: usize, codes: &[u16]) {
        let mut left = self.out.split_off(from.min(self.out.len()));
        for code in codes {
            let Some(at) = left.iter().position(|g| g.0 == *code) else { continue };
            let end = if left.get(at + 1).is_some_and(|g| g.0 == 420) { at + 2 } else { at + 1 };
            self.out.extend(left.drain(at..end));
        }
        self.out.append(&mut left);
    }
}

/// Values whose kind their group code tells: 1 a text, 40 a real, 70 a short, 90 a long and
/// 290 a flag.
fn by_code(r: &mut Reader<'_, '_, '_>, codes: &[u16]) -> Result<()> {
    for &code in codes {
        match code {
            1 => r.tv(code)?,
            40 => r.bd(code).map(|_| ())?,
            70 => r.bs(code).map(|_| ())?,
            90 => r.bl(code).map(|_| ())?,
            _ => r.b(code).map(|_| ())?,
        }
    }
    Ok(())
}

// Underlays store the path and page or model as text. Never follow the path here.
fn underlay_definition(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbUnderlayDefinition");
    let path = r.f.string()?;
    let item = r.f.string()?;
    if path.is_empty() || item.is_empty() {
        return Err(UNKNOWN);
    }
    r.text(1, path);
    r.text(2, item);
    r.end_of_links()
}

fn text_context(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbObjectContextData");
    if !r.since(Version::R2010) || r.bs(70)? != 4 {
        return Err(UNKNOWN);
    }
    r.b(290)?;
    r.class("AcDbAnnotScaleObjectContextData");
    r.required_handle(340)?;
    if r.bs(70)? > 5 {
        return Err(UNKNOWN);
    }
    let angle = r.f.bd()?.to_degrees();
    if !angle.is_finite() {
        return Err(UNKNOWN);
    }
    r.out.push((50, XValue::Real(angle)));
    r.raw_pair(10)?;
    r.raw_pair(11)?;
    r.end_of_links()
}

/// What the settings of every renderer start with.
fn render_settings(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbRenderSettings");
    by_code(r, &[90, 1, 290, 290, 290, 290, 1, 1, 90])
}

fn mental_ray_settings(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    render_settings(r)?;
    r.class("AcDbMentalRayRenderSettings");
    by_code(r, &[90, 90, 90, 70, 40, 40, 40, 40, 40, 40, 70, 290, 290, 90, 90, 90, 290, 90, 290, 40, 90, 90, 90, 90, 290, 90])?;
    by_code(r, &[290, 290, 290, 40, 40, 40, 70, 70, 40, 70, 70, 290, 1, 90, 70, 90, 290, 40])
}

fn rapid_settings(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    render_settings(r)?;
    r.class("AcDbRapidRTRenderSettings");
    by_code(r, &[90, 70, 90, 90, 70, 70, 40, 40, 290])
}

fn sun(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbSun");
    r.bl(90)?;
    r.b(290)?;
    r.cmc(63)?;
    r.bd(40)?;
    r.b(291)?;
    r.bl(91)?;
    r.bl(92)?;
    r.b(292)?;
    r.bs(70)?;
    r.bs(71)?;
    r.rc(280)?;
    Ok(())
}

/// A colour of a colour book.
fn color(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbColor");
    let c = r.f.cmc()?;
    r.color(62, c.index, c.rgb);
    if let Some(names) = c.names {
        let [name, book] = *names;
        r.text(430, if book.is_empty() { name } else { format!("{book}${name}") });
    }
    Ok(())
}

fn field_list(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbIdSet");
    let n = r.bl(90)? as usize;
    r.f.bit()?;
    for h in r.handles.list(n)? {
        r.out.push((330, XValue::Handle(h.unwrap_or(0))));
    }
    r.class("AcDbFieldList");
    Ok(())
}

/// A field (specification, 20.4.76). A DXF file has its value after the values it is made from,
/// under a name of its own.
fn field(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbField");
    r.tv(1)?;
    r.tv(2)?;
    let children = r.bl(90)? as usize;
    handles(r, 360, children)?;
    let objects = r.bl(97)? as usize;
    handles(r, 331, objects)?;
    if !r.since(Version::R2007) {
        r.tv(4)?;
    }
    for code in [91, 92, 94, 95, 96] {
        r.bl(code)?;
    }
    r.tv(300)?;
    let from = r.out.len();
    value(r, false)?;
    r.tv(301)?;
    r.bl(98)?;
    let own = r.out.split_off(from);
    // Each takes bits of the data, so a count that lies runs out of them.
    for _ in 0..r.bl(93)? {
        r.tv(6)?;
        value(r, false)?;
    }
    r.text(7, "ACFD_FIELD_VALUE");
    r.out.extend(own);
    Ok(())
}

/// A field or table value (specification, 20.4.99). Only tables have
/// paired samples for 3D points.
fn value(r: &mut Reader<'_, '_, '_>, table: bool) -> Result<()> {
    let late = r.since(Version::R2007);
    // Bit 0: there is no data.
    let flags = if late { r.bl(93)? } else { 0 };
    let kind = r.bl(90)?;
    if table && (flags > 7 || !matches!(kind, 0 | 1 | 2 | 4 | 8 | 32)) {
        return Err(UNKNOWN);
    }
    if flags & 1 == 0 {
        match kind {
            0 | 1 => {
                r.bl(91)?;
            }
            2 => {
                r.bd(140)?;
            }
            // A text value is among the data in every version.
            4 => {
                let text = r.f.sized_string()?;
                r.text(1, text);
            }
            8 => {
                let size = r.bl(92)? as usize;
                if table && !matches!(size, 8 | 16) {
                    return Err(UNKNOWN);
                }
                let data = r.f.bytes(size)?;
                r.out.push((310, XValue::Binary(data)));
            }
            32 if table && r.f.bl()? == 24 => {
                for code in [11, 21, 31] {
                    let v = r.f.rd()?;
                    r.out.push((code, XValue::Real(v)));
                }
            }
            _ => return Err(UNKNOWN),
        }
    }
    if late {
        r.bl(94)?;
        r.tv(300)?;
        r.tv(302)?;
        r.text(304, "ACVALUE_END");
    }
    Ok(())
}

/// What ties a dimension to the entities it measures: not in the specification.
fn dim_assoc(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbDimAssoc");
    r.h(330)?;
    // Which of the four points are tied, one bit each.
    let tied = r.bl(90)?;
    if tied > 0xF {
        return Err(UNKNOWN);
    }
    r.b(70)?;
    r.rc(71)?;
    let mut left = tied.count_ones();
    // A point can be followed by one more for the same bit, which it says with its last flag.
    let mut another = false;
    while left > 0 || another {
        if !another {
            left -= 1;
        }
        another = point_ref(r)?;
    }
    Ok(())
}

/// One tie of a dimension's point: the object snap and what it snaps to.
fn point_ref(r: &mut Reader<'_, '_, '_>) -> Result<bool> {
    r.tv(1)?;
    let snap = r.rc(72)?;
    let objects = r.f.bl()? as usize;
    handles(r, 331, objects)?;
    r.bs(73)?;
    r.bl(91)?;
    paths(r, 301)?;
    r.reals([40, 10, 20, 30])?;
    // An intersection has the other object too.
    if matches!(snap, 6 | 11) {
        let objects = r.f.bl()? as usize;
        handles(r, 332, objects)?;
        if objects > 0 {
            r.bs(74)?;
            r.bl(92)?;
            paths(r, 302)?;
        }
    }
    r.b(75)
}

/// The paths of an object that is in an external reference, after their number.
fn paths(r: &mut Reader<'_, '_, '_>, code: u16) -> Result<()> {
    let n = r.f.bs()?;
    // An empty one takes two bits, so the count is checked before any is read.
    let n = r.f.count_texts(n.into(), "reference paths")?;
    (0..n).try_for_each(|_| r.tv(code))
}

/// The next `n` handles, each with the same code.
fn handles(r: &mut Reader<'_, '_, '_>, code: u16, n: usize) -> Result<()> {
    for h in r.handles.list(n)? {
        r.out.push((code, XValue::Handle(h.unwrap_or(0))));
    }
    Ok(())
}

fn image_reactor(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbRasterImageDefReactor");
    r.bl(90)?;
    Ok(())
}

/// The field a visual style of 2013 and later has at each place.
#[derive(Clone, Copy)]
enum Style {
    Long,
    Real,
    Color,
    Flag,
    Text,
}

/// The fields of a visual style from 2013 on, after its name and kind; each is followed by how
/// it applies.
const STYLE: &[(usize, Style)] = {
    use Style::{Color, Flag, Long, Real, Text};
    &[
        (4, Long),
        (2, Real),
        (1, Color),
        (2, Long),
        (2, Color),
        (2, Long),
        (1, Real),
        (1, Long),
        (1, Color),
        (1, Real),
        (3, Long),
        (1, Color),
        (3, Long),
        (1, Flag),
        (1, Long),
        (1, Real),
        (1, Long),
        (9, Flag),
        (1, Long),
        (2, Real),
        (1, Long),
        (1, Color),
        (2, Long),
        (1, Color),
        (1, Flag),
        (3, Long),
        (1, Flag),
        (1, Long),
        (1, Color),
        (1, Real),
        (1, Long),
        (1, Text),
        (1, Flag),
        (2, Real),
    ]
};

fn visual_style(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbVisualStyle");
    r.tv(2)?;
    r.bl(70)?;
    if r.since(Version::R2010) {
        r.bs(177)?;
        r.b(291)?;
    }
    if r.since(Version::R2013) {
        r.put(70, 58);
        for (n, field) in STYLE {
            for _ in 0..*n {
                match field {
                    Style::Long => r.bl(90).map(|_| ())?,
                    Style::Real => r.bd(40).map(|_| ())?,
                    Style::Color => r.cmc(62)?,
                    Style::Flag => r.b(290).map(|_| ())?,
                    Style::Text => r.tv(1)?,
                }
                r.bs(176)?;
            }
        }
        return Ok(());
    }
    if r.since(Version::R2010) {
        for code in [71u16, 72, 73, 90, 40, 41, 63, 74, 91, 64, 65, 75, 175, 42, 92, 66, 43, 76, 77, 78, 67, 79, 170, 171, 290, 93, 44, 173] {
            match code {
                40..=44 => r.bd(code).map(|_| ())?,
                63..=67 => r.cmc(code)?,
                290 => r.b(code).map(|_| ())?,
                _ => r.bl(code).map(|_| ())?,
            }
            r.bs(176)?;
        }
        return Ok(());
    }
    let from = r.out.len();
    for code in [71, 72, 73, 40, 41, 63, 90, 74, 91, 64, 65, 75, 42, 92, 66, 43, 76, 77, 78, 67, 79] {
        match code {
            40..=43 => r.bd(code).map(|_| ())?,
            63..=67 => r.cmc(code)?,
            _ => r.bl(code).map(|_| ())?,
        }
    }
    // Only ever seen as 0, which leaves how they are written open.
    if r.rc(170)? != 0 || r.bs(171)? != 0 || r.b(290)? || r.bs(174)? != 0 {
        return Err(UNKNOWN);
    }
    r.bs(175)?;
    r.bl(93)?;
    // The brightness is a whole number here, a real from 2010 on.
    let brightness = r.f.bl()? as i32;
    r.out.push((44, XValue::Real(f64::from(brightness))));
    if r.bs(173)? != 0 {
        return Err(UNKNOWN);
    }
    if r.since(Version::R2007) {
        r.bd(45)?;
    } else {
        r.out.push((45, XValue::Real(0.0)));
    }
    r.b(291)?;
    r.reorder(
        from,
        &[71, 72, 73, 90, 74, 91, 40, 41, 63, 64, 65, 75, 42, 92, 66, 43, 76, 77, 78, 67, 79, 170, 171, 290, 174, 175, 93, 44, 173, 45, 291],
    );
    Ok(())
}

/// The codes of a material's map: blend, projection, tiling, automatic transform, matrix, source
/// and file.
struct Map {
    blend: u16,
    flags: [u16; 3],
    matrix: u16,
    source: u16,
    file: u16,
}

const fn map(blend: u16, flags: [u16; 3], matrix: u16, source: u16, file: u16) -> Map {
    Map { blend, flags, matrix, source, file }
}

const DIFFUSE: Map = map(42, [73, 74, 75], 43, 72, 3);
const SPECULAR: Map = map(46, [78, 79, 170], 47, 77, 4);
const REFLECTION: Map = map(48, [172, 173, 174], 49, 171, 6);
const OPACITY: Map = map(141, [176, 177, 178], 142, 175, 7);
const BUMP: Map = map(143, [270, 271, 272], 144, 179, 8);
const REFRACTION: Map = map(146, [274, 275, 276], 147, 273, 9);

/// A material's colour: how it is given, a factor and, when it is its own, the colour.
fn material_color(r: &mut Reader<'_, '_, '_>, flag: u16, factor: u16, value: u16) -> Result<()> {
    let own = r.rc(flag)?;
    r.bd(factor)?;
    match own {
        0 => Ok(()),
        1 => r.bl(value).map(|_| ()),
        _ => Err(UNKNOWN),
    }
}

fn material_map(r: &mut Reader<'_, '_, '_>, m: &Map) -> Result<()> {
    r.bd(m.blend)?;
    let from = r.out.len();
    for code in m.flags {
        r.rc(code)?;
    }
    r.reals([m.matrix; 16])?;
    // Where the picture comes from goes before: 0 the drawing, 1 a file, 2 computed.
    let source = r.f.rc()?;
    let mut before = vec![(m.source, XValue::Int(i64::from(source)))];
    match source {
        0 => {}
        1 => {
            let file = r.f.string()?;
            if !file.is_empty() {
                before.insert(0, (m.file, XValue::Text(file)));
            }
        }
        _ => return Err(UNKNOWN),
    }
    let rest = r.out.split_off(from);
    r.out.extend(before.into_iter().chain(rest));
    Ok(())
}

fn material(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbMaterial");
    let (name, description) = (r.f.string()?, r.f.string()?);
    // Of the three every drawing has, a DXF file says no more than this and the channels.
    let built_in = ["Global", "ByLayer", "ByBlock"].contains(&name.as_str());
    r.text(1, name);
    let from = r.out.len();
    if !description.is_empty() {
        r.text(2, description);
    }
    material_color(r, 70, 40, 90)?;
    material_color(r, 71, 41, 91)?;
    material_map(r, &DIFFUSE)?;
    material_color(r, 76, 45, 92)?;
    let gloss = r.out.len();
    material_map(r, &SPECULAR)?;
    let specular = r.out.split_off(gloss);
    r.bd(44)?;
    r.out.extend(specular);
    material_map(r, &REFLECTION)?;
    r.bd(140)?;
    material_map(r, &OPACITY)?;
    material_map(r, &BUMP)?;
    r.bd(145)?;
    material_map(r, &REFRACTION)?;
    let tail = if r.since(Version::R2007) {
        let reals = [r.f.bd()?, r.f.bd()?, r.f.bd()?];
        let longs = [r.f.bl()?, r.f.bl()?];
        if r.f.bs()? != 0 {
            return Err(UNKNOWN);
        }
        (reals, longs)
    } else {
        ([0.0; 3], [0, 127])
    };
    let ([bleed, luminance, reflectance], [mode, channels]) = tail;
    if built_in {
        let source = r.out.iter().find(|g| g.0 == DIFFUSE.source).cloned();
        r.out.truncate(from);
        r.out.extend(source);
        r.put(94, channels as i32);
        return Ok(());
    }
    r.out.push((148, XValue::Real(bleed)));
    r.put(90, luminance != 0.0);
    r.out.push((149, XValue::Real(luminance)));
    r.out.push((468, XValue::Real(reflectance)));
    r.put(93, mode as i32);
    r.put(94, channels as i32);
    r.put(282, 0);
    Ok(())
}

/// A multileader style (specification, 20.4.87).
fn multileader_style(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbMLeaderStyle");
    let late = r.since(Version::R2010);
    if late && r.f.bs()? != 2 {
        return Err(UNKNOWN); // another version of the class
    }
    for code in [170, 171, 172] {
        r.bs(code)?;
    }
    r.bl(90)?;
    r.reals([40, 41])?;
    r.bs(173)?;
    r.long_color(91)?;
    r.h(340)?;
    r.bl(92)?;
    r.b(290)?;
    r.bd(42)?;
    r.b(291)?;
    r.bd(43)?;
    r.tv(3)?;
    r.link(341)?;
    r.bd(44)?;
    r.tv(300)?;
    r.h(342)?;
    let from = r.out.len();
    for code in [174, 178, 175, 176] {
        r.bs(code)?;
    }
    r.reorder(from, &[174, 175, 176, 178]);
    r.long_color(93)?;
    r.bd(45)?;
    r.b(292)?;
    r.b(297)?;
    r.bd(46)?;
    r.link(343)?;
    r.long_color(94)?;
    r.reals([47, 49, 140])?;
    r.b(293)?;
    r.bd(141)?;
    r.b(294)?;
    r.bs(177)?;
    r.bd(142)?;
    r.b(295)?;
    r.b(296)?;
    r.bd(143)?;
    if late {
        // How the text attaches to a leader from above or below, which has no group.
        for _ in 0..3 {
            r.f.bs()?;
        }
    }
    if r.since(Version::R2013) {
        r.f.bit()?;
    }
    Ok(())
}

/// What a cell of a table holds and how it is written (specification, 20.4.101.3).
struct Content {
    overrides: u32,
    rotation: f64,
    scale: f64,
    data_type: u32,
    unit_type: u32,
    format: String,
    alignment: u32,
    style: u64,
    height: f64,
    color: (u16, Option<u32>),
}

/// A cell style (specification, 20.4.101.4).
struct CellStyle {
    overrides: u32,
    merge: u32,
    background: (u16, Option<u32>),
    content: Content,
    margins: Option<[f64; 6]>,
    borders: Vec<Border>,
}

struct Border {
    edge: u32,
    color: (u16, Option<u32>),
    lineweight: i32,
    hidden: bool,
}

/// Content formats occur both on individual values and inside a cell style.
fn content_format(r: &mut Reader<'_, '_, '_>) -> Result<Content> {
    r.text(300, "CONTENTFORMAT");
    r.text(1, "CONTENTFORMAT_BEGIN");
    let overrides = r.bl(90)?;
    r.bl(91)?;
    let (data_type, unit_type, format) = (r.bl(92)?, r.bl(93)?, r.f.string()?);
    r.text(300, format.clone());
    let rotation = r.bd(40)?;
    let scale = r.bd(140)?;
    let alignment = r.bl(94)?;
    let text = r.f.color_in_full()?;
    r.color(62, text.index, text.rgb);
    let style = r.handles.next()?.unwrap_or(0);
    r.out.push((340, XValue::Handle(style)));
    let height = r.bd(144)?;
    r.text(309, "CONTENTFORMAT_END");
    Ok(Content { overrides, rotation, scale, data_type, unit_type, format, alignment, style, height, color: (text.index, text.rgb) })
}

/// A style map needs a full style. A table can inherit one without overrides.
fn cell_style(r: &mut Reader<'_, '_, '_>) -> Result<CellStyle> {
    style_data(r, "CELLSTYLE", None)?.ok_or(UNKNOWN)
}

fn style_data(r: &mut Reader<'_, '_, '_>, name: &str, expected: Option<u32>) -> Result<Option<CellStyle>> {
    r.text(300, name);
    r.text(1, "TABLEFORMAT_BEGIN");
    let kind = r.bl(90)?;
    if expected.is_some_and(|k| k != kind) {
        return Err(UNKNOWN);
    }
    match r.bs(170)? {
        0 => {
            r.text(309, "TABLEFORMAT_END");
            return Ok(None);
        }
        1 => {}
        _ => return Err(UNKNOWN),
    }
    let overrides = r.bl(91)?;
    let merge = r.bl(92)?;
    let background = r.f.color_in_full()?;
    r.color(62, background.index, background.rgb);
    r.bl(93)?;
    let content = content_format(r)?;
    let margins = if r.bs(171)? != 0 {
        r.text(301, "MARGIN");
        r.text(1, "CELLMARGIN_BEGIN");
        let mut m = [0.0; 6];
        for v in &mut m {
            *v = r.bd(40)?;
        }
        r.text(309, "CELLMARGIN_END");
        Some(m)
    } else {
        None
    };
    let n = r.bl(94)?;
    if n > 6 {
        return Err(Error::Invalid("table borders"));
    }
    let mut borders = Vec::new();
    for _ in 0..n {
        let edge = r.bl(95)?;
        if edge == 0 {
            continue;
        }
        r.text(302, "GRIDFORMAT");
        r.text(1, "GRIDFORMAT_BEGIN");
        r.bl(90)?;
        r.bl(91)?;
        let c = r.f.color_in_full()?;
        r.color(62, c.index, c.rgb);
        let lineweight = r.bl(92)? as i32;
        r.h(340)?;
        let hidden = r.bl(93)? != 0;
        r.bd(40)?;
        r.text(309, "GRIDFORMAT_END");
        borders.push(Border { edge, color: (c.index, c.rgb), lineweight, hidden });
    }
    r.text(309, "TABLEFORMAT_END");
    Ok(Some(CellStyle { overrides, merge, background: (background.index, background.rgb), content, margins, borders }))
}

/// What a cell style is called.
fn cell_style_name(r: &mut Reader<'_, '_, '_>) -> Result<u32> {
    r.text(1, "CELLSTYLE_BEGIN");
    let id = r.bl(90)?;
    r.bl(91)?;
    r.tv(300)?;
    r.text(309, "CELLSTYLE_END");
    Ok(id)
}

fn cell_styles(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbCellStyleMap");
    let n = r.bl(90)?;
    let n = r.f.count(n, 64, "cell styles")?;
    for _ in 0..n {
        cell_style(r)?;
        cell_style_name(r)?;
    }
    Ok(())
}

/// No background: the colour a table style without one has.
const NO_COLOR: u16 = 257;

/// The edge flags of the borders in the order of groups 274 to 279.
const EDGES: [u32; 6] = [1, 2, 4, 8, 16, 32];

/// A table style (specification, 20.4.101).
fn table_style(r: &mut Reader<'_, '_, '_>, template: &mut Option<u64>) -> Result<()> {
    r.class("AcDbTableStyle");
    if !r.since(Version::R2010) {
        r.tv(3)?;
        r.bs(70)?;
        r.bs(71)?;
        r.reals([40, 41])?;
        r.b(280)?;
        r.b(281)?;
        for _ in 0..3 {
            r.h(7)?;
            r.bd(140)?;
            r.bs(170)?;
            r.full_color(62)?;
            r.full_color(63)?;
            r.b(283)?;
            let from = r.out.len();
            for i in 0..6 {
                r.bs(274 + i)?;
                r.b(284 + i)?;
                r.full_color(64 + i)?;
            }
            let borders = r.out.split_off(from);
            if r.since(Version::R2007) {
                r.bl(90)?;
                r.bl(91)?;
                r.tv(1)?;
            } else {
                r.put(90, 512);
                r.put(91, 0);
                r.text(1, "");
            }
            r.out.extend(borders);
        }
        return Ok(());
    }
    // From 2010 on the same is in the styles of the table, the titles, the headers and the data.
    if r.f.rc()? != 0 {
        return Err(UNKNOWN);
    }
    let description = r.f.string()?;
    let flags = r.f.bl()?;
    r.f.bl()?; // the number the next style of its own gets
    // A linked template is a separate object, not another cell style.
    // Its identity is checked after the entire object map has been read.
    *template = r.handles.next()?;
    let table = cell_style(r)?;
    cell_style_name(r)?;
    if r.f.bl()? != 3 {
        return Err(UNKNOWN);
    }
    let mut rows = Vec::new();
    for _ in 0..3 {
        let first = r.f.bl()?;
        let style = cell_style(r)?;
        if cell_style_name(r)? != first {
            return Err(UNKNOWN);
        }
        rows.push((first, style));
    }
    r.out.clear();
    r.class("AcDbTableStyle");
    r.text(3, description);
    r.put(70, i64::from(table.merge & 0x1_0000 != 0));
    r.put(71, flags as i32);
    let [vertical, horizontal, ..] = table.margins.unwrap_or_default();
    r.out.push((40, XValue::Real(horizontal)));
    r.out.push((41, XValue::Real(vertical)));
    // Whether the title and the header are left out.
    r.put(280, flags & 1 != 0);
    r.put(281, flags & 2 != 0);
    for id in [3, 1, 2] {
        let (_, row) = rows.iter().find(|row| row.0 == id).ok_or(UNKNOWN)?;
        table_row(r, row)?;
    }
    r.end_of_links()
}

/// A row of a table style, as a DXF file has it.
fn table_row(r: &mut Reader<'_, '_, '_>, row: &CellStyle) -> Result<()> {
    let c = &row.content;
    r.out.push((7, XValue::Handle(c.style)));
    r.out.push((140, XValue::Real(c.height)));
    r.put(170, c.alignment);
    r.color(62, c.color.0, c.color.1);
    let filled = row.background.0 != NO_COLOR || row.background.1.is_some();
    if filled {
        r.color(63, row.background.0, row.background.1);
    } else {
        r.put(63, 7);
    }
    r.put(283, filled);
    r.put(90, c.data_type);
    r.put(91, c.unit_type);
    r.text(1, c.format.clone());
    for (i, edge) in (0u16..).zip(EDGES) {
        // An edge the style says nothing of is drawn as the block has it.
        let b = row.borders.iter().find(|b| b.edge == edge);
        r.put(274 + i, b.map_or(-2, |b| b.lineweight));
        r.put(284 + i, b.is_none_or(|b| !b.hidden));
        let (index, rgb) = b.map_or((0, None), |b| b.color);
        r.color(64 + i, index, rgb);
    }
    Ok(())
}

/// The part the styles of section and detail views have in common.
fn view_style(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    r.class("AcDbModelDocViewStyle");
    r.bs(70)?;
    r.tv(3)?;
    r.b(290)?;
    if r.since(Version::R2018) {
        r.tv(300)?;
        r.bl(90)?;
    }
    Ok(())
}

fn detail_view_style(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    view_style(r)?;
    r.class("AcDbDetailViewStyle");
    r.bs(70)?;
    r.put(71, 0);
    r.bl(90)?;
    r.put(71, 1);
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    let from = r.out.len();
    r.tv(300)?;
    r.bd(40)?;
    r.rc(280)?;
    let symbol = r.out.split_off(from);
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    r.out.extend(symbol);
    r.put(71, 2);
    r.h(340)?;
    r.bl(90)?;
    r.cmc(62)?;
    r.put(71, 3);
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    r.bl(90)?;
    r.bd(40)?;
    r.bl(90)?;
    r.tv(300)?;
    r.put(71, 4);
    for _ in 0..2 {
        r.h(340)?;
        r.bl(90)?;
        r.cmc(62)?;
    }
    r.rc(280)?;
    Ok(())
}

fn section_view_style(r: &mut Reader<'_, '_, '_>) -> Result<()> {
    view_style(r)?;
    r.class("AcDbSectionViewStyle");
    r.bs(70)?;
    r.put(71, 0);
    r.bl(90)?;
    r.put(71, 1);
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    r.h(340)?;
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    r.tv(300)?;
    r.bd(40)?;
    // The three fields that end this part, and one of the next, are at the end of the data.
    let arrows = r.out.len();
    r.put(71, 2);
    r.h(340)?;
    r.bl(90)?;
    r.cmc(62)?;
    r.h(340)?;
    r.bl(90)?;
    r.cmc(62)?;
    r.bd(40)?;
    let line = r.out.len();
    r.bd(40)?;
    r.put(71, 3);
    r.h(340)?;
    r.cmc(62)?;
    r.bd(40)?;
    r.bl(90)?;
    r.bd(40)?;
    r.bl(90)?;
    r.tv(300)?;
    r.put(71, 4);
    r.cmc(62)?;
    r.cmc(62)?;
    r.tv(300)?;
    r.bd(40)?;
    r.bl(90)?;
    r.b(290)?;
    r.b(290)?;
    let last = r.out.len();
    r.bl(90)?;
    r.bd(40)?;
    r.bl(90)?;
    r.bd(40)?;
    let mut moved = r.out.split_off(last);
    let n = r.bl(90)?;
    let n = r.f.count(n, 2, "hatch angles")?;
    r.reals(std::iter::repeat_n(40, n))?;
    if let Some(overshoot) = moved.pop() {
        r.out.insert(line, overshoot);
    }
    let rest = r.out.split_off(arrows);
    r.out.extend(moved.into_iter().chain(rest));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_that_is_not_laid_out_as_known_is_not_read() {
        let read = |kind: &'static str, data: &[u8], version: Version| read(kind, &mut Bits::new(data).with_version(version), &mut Handles::none());
        for version in [Version::R2000, Version::R2007, Version::R2018] {
            for k in KINDS {
                assert_eq!(kind(k), Some(*k));
                for byte in [0x00, 0x55, 0xAA, 0xFF] {
                    // Far more data than any of these has in so regular a pattern.
                    assert_eq!(read(k, &[byte; 4096], version), None, "{k} {byte:02X} {version:?}");
                    let _ = read(k, &[byte; 7], version);
                }
                assert_eq!(read(k, &[], version), None, "{k} {version:?}");
            }
        }
        assert_eq!(kind("ACAD_TABLE"), None);
    }

    /// Bits written most significant first, with texts among them or apart from them.
    #[derive(Default)]
    struct Written {
        data: Vec<bool>,
        texts: Vec<bool>,
        apart: bool,
    }

    fn push(to: &mut Vec<bool>, value: u64, n: u32) {
        to.extend((0..n).rev().map(|i| value >> i & 1 == 1));
    }

    impl Written {
        /// A BL or BS that fits a byte.
        fn small(&mut self, v: u8) {
            push(&mut self.data, 1, 2);
            push(&mut self.data, u64::from(v), 8);
        }

        fn bytes(&mut self, bytes: &[u8]) {
            bytes.iter().for_each(|b| push(&mut self.data, u64::from(*b), 8));
        }

        fn text(&mut self, t: &str) {
            let to = if self.apart { &mut self.texts } else { &mut self.data };
            push(to, 1, 2);
            push(to, t.len() as u64, 8);
            if self.apart {
                t.encode_utf16().flat_map(u16::to_le_bytes).for_each(|b| push(to, u64::from(b), 8));
            } else {
                t.bytes().for_each(|b| push(to, u64::from(b), 8));
            }
        }

        /// The groups read from what was written.
        fn read(mut self, kind: &'static str) -> Option<Record> {
            let version = if self.apart { Version::R2007 } else { Version::R2000 };
            if self.apart {
                let size = self.texts.len() as u16;
                self.data.append(&mut self.texts);
                size.to_le_bytes().iter().for_each(|b| push(&mut self.data, u64::from(*b), 8));
                self.data.push(true);
            }
            let bytes: Vec<u8> = self.data.chunks(8).map(|c| (0..8).fold(0, |b, i| b << 1 | u8::from(c.get(i) == Some(&true)))).collect();
            let mut bits = Bits::new(&bytes).with_version(version);
            if self.apart {
                bits.split_strings(self.data.len()).ok()?;
            } else {
                bits.end_at(self.data.len());
            }
            read(kind, &mut bits, &mut Handles::none()).map(|(record, _)| record)
        }
    }

    /// A value's size is a long and a TV's a short: they read the same only below 256.
    #[test]
    fn a_long_field_text_before_2007() {
        let long = "a".repeat(300);
        let bytes: Vec<u8> = long.bytes().chain([0]).collect();
        let mut w = Written::default();
        w.text("AcVar");
        w.text("code");
        w.small(0);
        w.small(0);
        w.text("");
        for v in [63, 0, 59, 2, 0] {
            w.small(v);
        }
        w.text("");
        w.small(4); // the value is a text
        push(&mut w.data, 0, 2);
        w.bytes(&(bytes.len() as u32).to_le_bytes());
        w.bytes(&bytes);
        // The text that shows it.
        push(&mut w.data, 0, 2);
        w.bytes(&(bytes.len() as u16).to_le_bytes());
        w.bytes(&bytes);
        w.small(44); // length
        w.small(0); // values
        let record = w.read("FIELD").unwrap();
        for code in [1, 301] {
            assert!(record.groups.contains(&(code, XValue::Text(long.clone()))), "{code}");
        }
    }

    /// A field whose own value is a text, made from one other value: a number, or bytes.
    fn field(apart: bool, size_of_bytes: u8) -> Written {
        let mut w = Written { apart, ..Written::default() };
        w.text("AcVar");
        w.text("\\AcVar Title");
        w.small(0); // child fields
        w.small(0); // objects
        if !apart {
            w.text(""); // format
        }
        for v in [63, 0, 59, 2, 0] {
            w.small(v);
        }
        w.text("");
        if apart {
            w.small(4); // flags
        }
        w.small(4);
        if apart {
            w.small(6);
            w.bytes(&[b'H', 0, b'i', 0, 0, 0]);
            w.small(0); // unit
            w.text("");
            w.text("Hi");
        } else {
            w.text("Hi");
        }
        w.text("Hi");
        w.small(2); // length
        w.small(1); // values
        w.text("Date");
        if apart {
            w.small(4);
        }
        w.small(8);
        w.small(size_of_bytes);
        w.bytes(&[0xD6, 0x07]);
        if apart {
            w.small(0);
            w.text("");
            w.text("");
        }
        w
    }

    #[test]
    fn a_field_has_its_own_value_after_those_it_is_made_from() {
        for apart in [false, true] {
            let record = field(apart, 2).read("FIELD").unwrap();
            let at = |code: u16| record.groups.iter().position(|g| g.0 == code).unwrap();
            assert!(at(6) < at(7), "{apart}");
            let own = &record.groups[at(7)..];
            assert!(own.contains(&(1, XValue::Text("Hi".into()))), "{apart}: {own:?}");
            assert!(record.groups.contains(&(310, XValue::Binary(vec![0xD6, 0x07]))), "{apart}");
            // A size past the end of the data is refused before anything is made for it.
            assert_eq!(field(apart, 200).read("FIELD"), None, "{apart}");
        }
    }
}
