// SPDX-License-Identifier: MIT OR Apache-2.0
//! Objects that are neither drawn nor in a table: dictionaries, layouts, groups and the like.

use crate::bits::Bits;
use crate::error::Result;
use crate::object::Handles;
use crate::records::Record;
use crate::version::Version;
use crate::xdata::XData;

/// An object.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    /// Its handle.
    pub handle: u64,
    /// Handle of what owns it: a dictionary, most times.
    pub owner: Option<u64>,
    /// Handles of the objects to tell when it changes.
    pub reactors: Vec<u64>,
    /// Handle of its extension dictionary.
    pub dictionary: Option<u64>,
    /// Its extended data.
    pub xdata: Vec<XData>,
    /// What it holds.
    pub data: ObjectData,
}

/// What an object holds.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectData {
    /// A dictionary.
    Dictionary(Dictionary),
    /// A named value (`DICTIONARYVAR`): variables that are not in the header.
    Variable(String),
    /// An extension record.
    XRecord(XRecord),
    /// An object with nothing of its own (`ACDBPLACEHOLDER`), which a dictionary names.
    Placeholder,
    /// A group of entities.
    Group(Group),
    /// A multiline style.
    MLineStyle(MLineStyle),
    /// A layout.
    Layout(Box<Layout>),
    /// An image's file.
    ImageDefinition(ImageDefinition),
    /// The drawing order of a block's entities.
    SortOrder(SortOrder),
    /// An annotation scale.
    Scale(Scale),
    /// The clip of a block reference (XCLIP).
    SpatialFilter(Box<SpatialFilter>),
    /// How images show (`RASTERVARIABLES`): frame, quality, units.
    RasterVariables([u16; 3]),
    /// Whether wipeouts show their frame (`WIPEOUTVARIABLES`).
    WipeoutFrame(u16),
    /// A page setup that is not a layout's.
    PlotSettings(Box<PlotSettings>, Option<u64>),
    /// A style or another object, as the groups DXF has for it.
    Record(Record),
    /// An object of an application this reader does not know, its data as it is.
    Proxy(Box<crate::proxy::Proxy>),
}

/// Names and the objects they stand for.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dictionary {
    /// What to do with duplicates when merging (1 keep the existing one).
    pub cloning: u16,
    /// True when it owns its entries.
    pub hard_owner: bool,
    /// The entries, in file order.
    pub entries: Vec<(String, Option<u64>)>,
    /// The entry other names stand for, when the dictionary has one (`ACDBDICTIONARYWDFLT`).
    pub default: Option<Option<u64>>,
}

impl Dictionary {
    /// The object with this name, which is not case sensitive.
    pub fn get(&self, name: &str) -> Option<u64> {
        self.entries.iter().find(|e| e.0.eq_ignore_ascii_case(name))?.1
    }
}

/// An extension record: groups with their values.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct XRecord {
    /// What to do with duplicates when merging (1 keep the existing one).
    pub cloning: u16,
    /// The groups, in order.
    pub groups: Vec<(u16, XValue)>,
}

/// A symbol table's control object.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Its handle.
    pub handle: u64,
    /// Its type code: 48 blocks, 50 layers, 52 text styles, 56 line types, 60 views, 62 coordinate
    /// systems, 64 viewports, 66 applications, 68 dimension styles, 70 viewport headers.
    pub code: u16,
    /// Handle of its extension dictionary.
    pub dictionary: Option<u64>,
    /// Handles of its records, in order; the two of model and paper space, or of the line types by
    /// layer and by block, are last.
    pub entries: Vec<u64>,
}

/// True for the type codes of the symbol tables.
pub(crate) fn is_control(code: u16) -> bool {
    matches!(code, 48 | 50 | 52 | 56 | 60 | 62 | 64 | 66 | 68 | 70)
}

/// The records of a symbol table.
pub(crate) fn control(code: u16, f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<Vec<u64>> {
    let n = f.bl()? as usize;
    // The two records every drawing has are not counted.
    let more = if matches!(code, 48 | 56) { 2 } else { 0 };
    Ok(handles.list(n.saturating_add(more))?.into_iter().flatten().collect())
}

/// A value of an extension record.
#[derive(Clone, Debug, PartialEq)]
pub enum XValue {
    /// Text.
    Text(String),
    /// A real number.
    Real(f64),
    /// A point.
    Point([f64; 3]),
    /// An integer or a flag.
    Int(i64),
    /// An object's handle.
    Handle(u64),
    /// Binary data.
    Binary(Vec<u8>),
}

/// A group of entities.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Description.
    pub description: String,
    /// True when it has no name of its own.
    pub unnamed: bool,
    /// True when picking one picks all.
    pub selectable: bool,
    /// Handles of its entities.
    pub entities: Vec<Option<u64>>,
}

/// A multiline style.
#[derive(Clone, Debug, PartialEq)]
pub struct MLineStyle {
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Flags as in DXF group 70: 1 filled, 2 mitres shown, 16, 32 and 64 the start's line, inner
    /// arcs and round cap, 256, 512 and 1024 the end's.
    pub flags: u16,
    /// Colour index of the fill.
    pub fill_color: u16,
    /// True colour of the fill (0xRRGGBB), which wins over the index.
    pub fill_true_color: Option<u32>,
    /// Angles of the caps, in radians.
    pub angles: [f64; 2],
    /// Its lines.
    pub lines: Vec<MLineElement>,
}

/// A line of a multiline style.
#[derive(Clone, Debug, PartialEq)]
pub struct MLineElement {
    /// Offset from the multiline's own line.
    pub offset: f64,
    /// Colour index.
    pub color: u16,
    /// True colour (0xRRGGBB), which wins over the index.
    pub true_color: Option<u32>,
    /// Line type's place in the line type table (32767 by layer, 32766 by block).
    pub linetype: u16,
    /// Handle of its line type, which 2018 files have instead of its place.
    pub linetype_handle: Option<u64>,
}

/// A layout, with how it plots.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Name on its tab.
    pub name: String,
    /// Place among the tabs.
    pub tab_order: u32,
    /// Flags: 1 PSLTSCALE, 2 LIMCHECK.
    pub flags: u16,
    /// Insertion base.
    pub insertion_base: [f64; 3],
    /// Limits.
    pub limits: [[f64; 2]; 2],
    /// Extents.
    pub extents: [[f64; 3]; 2],
    /// Origin, X and Y axes of its coordinate system.
    pub ucs: [[f64; 3]; 3],
    /// Elevation.
    pub elevation: f64,
    /// Handle of the block record with its entities.
    pub block: Option<u64>,
    /// Handle of the viewport used last.
    pub viewport: Option<u64>,
    /// Handle of the view it plots, for files that don't name it in [`PlotSettings::view`].
    pub plot_view: Option<u64>,
    /// How it plots.
    pub plot: PlotSettings,
}

/// How a layout plots.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotSettings {
    /// Name of the page setup.
    pub page_setup: String,
    /// Printer.
    pub printer: String,
    /// Flags (1024 it is the model's).
    pub flags: u16,
    /// Unprintable margins in millimetres: left, bottom, right, top.
    pub margins: [f64; 4],
    /// Paper size in millimetres.
    pub paper: [f64; 2],
    /// Paper size's name.
    pub paper_name: String,
    /// Plot origin in millimetres.
    pub origin: [f64; 2],
    /// Paper units: 0 inches, 1 millimetres, 2 pixels.
    pub units: u16,
    /// Rotation: 0 none, 1 90°, 2 upside down, 3 270°.
    pub rotation: u16,
    /// What plots: 0 display, 1 extents, 2 limits, 3 view, 4 window, 5 layout.
    pub kind: u16,
    /// Plot window.
    pub window: [[f64; 2]; 2],
    /// The view to plot.
    pub view: String,
    /// Custom scale: paper units and drawing units.
    pub scale: [f64; 2],
    /// Plot style sheet.
    pub style_sheet: String,
    /// Standard scale number.
    pub scale_type: u16,
    /// The standard scale's factor.
    pub scale_factor: f64,
    /// Origin of the paper image.
    pub image_origin: [f64; 2],
    /// How shaded views plot: mode, resolution and dots per inch. From 2004 on.
    pub shade: Option<[u16; 3]>,
}

/// An image's file.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageDefinition {
    /// Size in pixels.
    pub size: [f64; 2],
    /// Path.
    pub path: String,
    /// True when it is loaded.
    pub loaded: bool,
    /// Units of the resolution: 0 none, 2 centimetres, 5 inches.
    pub units: u8,
    /// Size of a pixel.
    pub pixel: [f64; 2],
}

/// The drawing order of a block's entities.
#[derive(Clone, Debug, PartialEq)]
pub struct SortOrder {
    /// Handle of the block record.
    pub block: Option<u64>,
    /// Each entity with the handle it is drawn in the order of.
    pub entries: Vec<(Option<u64>, u64)>,
}

/// An annotation scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    /// Name.
    pub name: String,
    /// Paper units.
    pub paper: f64,
    /// Drawing units.
    pub drawing: f64,
    /// True for 1:1.
    pub unit: bool,
}

/// The clip of a block reference.
#[derive(Clone, Debug, PartialEq)]
pub struct SpatialFilter {
    /// The boundary: two corners or a polygon.
    pub boundary: Vec<[f64; 2]>,
    /// Normal of its plane.
    pub normal: [f64; 3],
    /// Origin of its coordinate system.
    pub origin: [f64; 3],
    /// True when the boundary shows.
    pub shown: bool,
    /// Distance of the front clipping plane, when there is one.
    pub front: Option<f64>,
    /// Distance of the back clipping plane, when there is one.
    pub back: Option<f64>,
    /// Inverse of the block's transform: three rows of four.
    pub inverse_block: [f64; 12],
    /// Transform to the clip's coordinate system: three rows of four.
    pub clip: [f64; 12],
}

/// True for the kinds [`read`] decodes.
pub(crate) fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        "DICTIONARY"
            | "ACDBDICTIONARYWDFLT"
            | "ACDBPLACEHOLDER"
            | "DICTIONARYVAR"
            | "XRECORD"
            | "GROUP"
            | "MLINESTYLE"
            | "LAYOUT"
            | "IMAGEDEF"
            | "SORTENTSTABLE"
            | "SCALE"
            | "SPATIAL_FILTER"
            | "RASTERVARIABLES"
            | "WIPEOUTVARIABLES"
            | "PLOTSETTINGS"
    )
}

/// Read an object's own fields.
pub(crate) fn read(kind: &str, f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<ObjectData> {
    Ok(match kind {
        "DICTIONARY" | "ACDBDICTIONARYWDFLT" => {
            let n = f.bl()?;
            let (cloning, hard_owner) = (f.bs()?, f.rc()? != 0);
            let n = f.count_texts(n, "dictionary")?;
            let names = f.list(n, Bits::string)?;
            let entries = names.into_iter().zip(handles.list(n)?).collect();
            let default = (kind == "ACDBDICTIONARYWDFLT").then(|| handles.optional());
            ObjectData::Dictionary(Dictionary { cloning, hard_owner, entries, default })
        }
        "ACDBPLACEHOLDER" => ObjectData::Placeholder,
        "DICTIONARYVAR" => {
            f.rc()?;
            ObjectData::Variable(f.string()?)
        }
        "XRECORD" => {
            let n = f.bl()? as usize;
            let mut block = f.limited(n.saturating_mul(8));
            f.skip_bytes(n)?;
            let groups = xrecord(&mut block)?;
            ObjectData::XRecord(XRecord { cloning: f.bs()?, groups })
        }
        "GROUP" => {
            let (description, unnamed, selectable) = (f.string()?, f.bs()? != 0, f.bs()? != 0);
            let n = f.bl()? as usize;
            ObjectData::Group(Group { description, unnamed, selectable, entities: handles.list(n)? })
        }
        "MLINESTYLE" => ObjectData::MLineStyle(mline_style(f, handles)?),
        "LAYOUT" => ObjectData::Layout(Box::new(layout(f, handles)?)),
        "IMAGEDEF" => {
            f.bl()?; // class version
            ObjectData::ImageDefinition(ImageDefinition { size: f.rd2()?, path: f.string()?, loaded: f.bit()?, units: f.rc()?, pixel: f.rd2()? })
        }
        "SORTENTSTABLE" => {
            let n = f.bl()?;
            let n = f.count(n, 8, "drawing order")?;
            let order = f.list(n, |f| Ok(f.handle()?.1))?;
            let block = handles.next()?;
            ObjectData::SortOrder(SortOrder { block, entries: handles.list(n)?.into_iter().zip(order).collect() })
        }
        "SPATIAL_FILTER" => ObjectData::SpatialFilter(Box::new(spatial_filter(f)?)),
        "RASTERVARIABLES" => {
            f.bl()?; // class version
            ObjectData::RasterVariables([f.bs()?, f.bs()?, f.bs()?])
        }
        "WIPEOUTVARIABLES" => ObjectData::WipeoutFrame(f.bs()?),
        "PLOTSETTINGS" => {
            let plot = plot_settings(f)?;
            ObjectData::PlotSettings(Box::new(plot), plot_view(f, handles))
        }
        _ => {
            f.bs()?;
            ObjectData::Scale(Scale { name: f.string()?, paper: f.bd()?, drawing: f.bd()?, unit: f.bit()? })
        }
    })
}

fn matrix(f: &mut Bits<'_>) -> Result<[f64; 12]> {
    let mut m = [0.0; 12];
    for v in &mut m {
        *v = f.bd()?;
    }
    Ok(m)
}

fn spatial_filter(f: &mut Bits<'_>) -> Result<SpatialFilter> {
    let n = f.bs()?;
    let n = f.count(u32::from(n), 128, "clip boundary")?;
    Ok(SpatialFilter {
        boundary: f.list(n, Bits::rd2)?,
        normal: f.bd3()?,
        origin: f.bd3()?,
        shown: f.bs()? != 0,
        front: if f.bs()? != 0 { Some(f.bd()?) } else { None },
        back: if f.bs()? != 0 { Some(f.bd()?) } else { None },
        inverse_block: matrix(f)?,
        clip: matrix(f)?,
    })
}

/// The place of the line type `ByLayer`.
const BY_LAYER: u16 = 32767;

/// The flags of a multiline style in DXF's order: the file swaps the fill with the mitres, and
/// the inner arcs with the round cap at each end (specification, 20.4.73).
fn mline_style_flags(stored: u16) -> u16 {
    const DXF: [(u16, u16); 8] = [(1, 2), (2, 1), (16, 16), (32, 64), (64, 32), (256, 256), (512, 1024), (1024, 512)];
    DXF.iter().filter(|(bit, _)| stored & bit != 0).fold(0, |flags, (_, dxf)| flags | dxf)
}

fn mline_style(f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<MLineStyle> {
    let (name, description, flags) = (f.string()?, f.string()?, mline_style_flags(f.bs()?));
    let (fill, angles) = (f.cmc()?, f.bd2()?);
    let n = f.rc()?;
    let lines = f.list(usize::from(n), |f| {
        let (offset, color) = (f.bd()?, f.cmc()?);
        let (linetype, linetype_handle) = if f.since(Version::R2018) { (BY_LAYER, handles.next()?) } else { (f.bs()?, None) };
        Ok(MLineElement { offset, color: color.index, true_color: color.rgb, linetype, linetype_handle })
    })?;
    Ok(MLineStyle { name, description, flags, fill_color: fill.index, fill_true_color: fill.rgb, angles, lines })
}

fn plot_settings(f: &mut Bits<'_>) -> Result<PlotSettings> {
    Ok(PlotSettings {
        page_setup: f.string()?,
        printer: f.string()?,
        flags: f.bs()?,
        margins: [f.bd()?, f.bd()?, f.bd()?, f.bd()?],
        paper: f.bd2()?,
        paper_name: f.string()?,
        origin: f.bd2()?,
        units: f.bs()?,
        rotation: f.bs()?,
        kind: f.bs()?,
        window: [f.bd2()?, f.bd2()?],
        view: if f.since(Version::R2004) { String::new() } else { f.string()? },
        scale: f.bd2()?,
        style_sheet: f.string()?,
        scale_type: f.bs()?,
        scale_factor: f.bd()?,
        image_origin: f.bd2()?,
        shade: if f.since(Version::R2004) { Some([f.bs()?, f.bs()?, f.bs()?]) } else { None },
    })
}

/// The view later files plot, and past the visual style it plots with.
fn plot_view(f: &Bits<'_>, handles: &mut Handles<'_>) -> Option<u64> {
    let view = if f.since(Version::R2004) { handles.optional() } else { None };
    if f.since(Version::R2007) {
        handles.optional();
    }
    view
}

fn layout(f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<Layout> {
    let plot = plot_settings(f)?;
    let (name, tab_order, flags) = (f.string()?, f.bl()?, f.bs()?);
    let origin = f.bd3()?;
    let limits = [f.rd2()?, f.rd2()?];
    let insertion_base = f.bd3()?;
    let ucs = [origin, f.bd3()?, f.bd3()?];
    let elevation = f.bd()?;
    f.bs()?; // orthographic view type
    let extents = [f.bd3()?, f.bd3()?];
    let plot_view = plot_view(f, handles);
    let (block, viewport) = (handles.optional(), handles.optional());
    Ok(Layout { name, tab_order, flags, insertion_base, limits, extents, ucs, elevation, block, viewport, plot_view, plot })
}

/// How an extension record keeps the values of a group.
enum Kind {
    Text,
    Real,
    Point,
    Byte,
    Short,
    Long,
    Long64,
    Handle,
    Binary,
}

fn kind(code: u16) -> Option<Kind> {
    Some(match code {
        0..=4 | 6..=9 | 100..=102 | 300..=309 | 410..=419 | 430..=439 | 470..=479 | 999..=1003 => Kind::Text,
        10..=37 | 110..=119 | 210..=239 | 1010..=1039 => Kind::Point,
        38..=59 | 120..=149 | 460..=469 | 1040..=1059 => Kind::Real,
        60..=79 | 170..=179 | 270..=279 | 370..=389 | 400..=409 | 1060..=1070 => Kind::Short,
        90..=99 | 420..=429 | 440..=459 | 1071 => Kind::Long,
        160..=169 => Kind::Long64,
        280..=299 => Kind::Byte,
        5 | 105 | 320..=369 | 390..=399 | 480..=481 | 1005 => Kind::Handle,
        310..=319 | 1004 => Kind::Binary,
        _ => return None,
    })
}

fn xrecord(f: &mut Bits<'_>) -> Result<Vec<(u16, XValue)>> {
    let mut out = Vec::new();
    while f.remaining() >= 16 {
        let code = f.rs()?;
        // What follows a group this reader does not know can't be told apart: keep what came before.
        let Some(kind) = kind(code) else { break };
        let value = match kind {
            Kind::Text => {
                let n = usize::from(f.rs()?);
                if f.since(Version::R2007) {
                    out.push((code, XValue::Text(f.wide(n)?)));
                    continue;
                }
                let page = u16::from(f.rc()?);
                XValue::Text(crate::codepage::decode(&f.bytes(n)?, page))
            }
            Kind::Real => XValue::Real(f.rd()?),
            Kind::Point => XValue::Point([f.rd()?, f.rd()?, f.rd()?]),
            Kind::Byte => XValue::Int(i64::from(f.rc()?)),
            Kind::Short => XValue::Int(i64::from(f.rs()? as i16)),
            Kind::Long => XValue::Int(i64::from(f.rl()? as i32)),
            Kind::Long64 => {
                let (low, high) = (f.rl()?, f.rl()?);
                XValue::Int(((u64::from(high) << 32) | u64::from(low)) as i64)
            }
            Kind::Handle => XValue::Handle(u64::from(f.rl()?) | (u64::from(f.rl()?) << 32)),
            Kind::Binary => {
                let n = usize::from(f.rc()?);
                XValue::Binary(f.bytes(n)?)
            }
        };
        out.push((code, value));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiline_style_flags_are_in_the_order_of_dxf() {
        for (stored, dxf) in
            [(0u16, 0u16), (1, 2), (2, 1), (16, 16), (32, 64), (64, 32), (256, 256), (512, 1024), (1024, 512), (0x0232, 0x0451), (0xFFFF, 0x0773)]
        {
            // Name and description empty (BS 0: `10`), the flags as a whole short (`00`), the fill
            // colour and both angles zero (`10`), and no lines.
            let [low, high] = stored.to_le_bytes();
            let bits = format!("101000{low:08b}{high:08b}10101000000000");
            let bytes: Vec<u8> = bits.as_bytes().chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (i, x)| b | ((x - b'0') << (7 - i)))).collect();
            let style = mline_style(&mut Bits::new(&bytes), &mut Handles::none()).unwrap();
            assert_eq!(style.flags, dxf, "{stored:#x}");
            assert!(style.name.is_empty() && style.lines.is_empty());
        }
    }
}
