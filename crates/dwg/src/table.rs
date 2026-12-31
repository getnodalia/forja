// SPDX-License-Identifier: MIT OR Apache-2.0
//! The records of the symbol tables: layers, blocks, line types, text and dimension styles,
//! registered applications, viewport configurations, views and coordinate systems.

use crate::bits::Bits;
use crate::error::{Error, Result};
use crate::object::{Decoded, Links, Record};
use crate::vars::{self, Value, Vars};
use crate::version::Version;
use crate::xdata::XData;

/// A block definition (an entry of the block table).
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The block header's handle: what an [`crate::object::Insert::block`] and an entity's owner
    /// refer to.
    pub handle: u64,
    /// The block's name. AutoCAD stores anonymous blocks without their number, so many can be
    /// called `*D` or `*U` here; the ones DXF has (`*D3`) are made up when the file is opened.
    pub name: String,
    /// True for blocks the program made itself (dimensions, hatch patterns).
    pub anonymous: bool,
    /// True when it has attribute definitions.
    pub has_attributes: bool,
    /// True when the block is an external reference.
    pub xref: bool,
    /// True when the external reference is an overlay.
    pub overlay: bool,
    /// Base point.
    pub base: [f64; 3],
    /// Path of the external reference's drawing.
    pub xref_path: String,
    /// Description.
    pub description: String,
    /// Handle of the first entity in the block, for blocks that are not external references.
    pub first: Option<u64>,
    /// Handle of the last one.
    pub last: Option<u64>,
    /// Handles of its entities, in order, for files that list them (2004 and later).
    pub entities: Vec<u64>,
    /// Its units, as in the variable `INSUNITS` (0 none; files before 2007 don't say).
    pub units: u16,
    /// True when references to it can be exploded.
    pub explodable: bool,
    /// 1 when references to it are scaled uniformly.
    pub scaling: u8,
    /// Handle of its BLOCK entity.
    pub begin: Option<u64>,
    /// Handle of its ENDBLK entity.
    pub end: Option<u64>,
    /// Handle of the layout the block is the sheet of (model and paper space only).
    pub layout: Option<u64>,
    /// Handle of its extension dictionary (its drawing order, among others).
    pub dictionary: Option<u64>,
    /// Extended data.
    pub xdata: Vec<XData>,
}

/// A layer (an entry of the layer table).
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The layer's handle: what an entity's [`crate::object::Common::layer`] refers to.
    pub handle: u64,
    /// The layer's name.
    pub name: String,
    /// True when the layer is frozen.
    pub frozen: bool,
    /// True when the layer is turned off.
    pub off: bool,
    /// True when the layer is frozen in new viewports.
    pub frozen_in_new: bool,
    /// True when the layer is locked.
    pub locked: bool,
    /// True when the layer plots.
    pub plot: bool,
    /// Line weight code (31 = default; [`crate::vars::lineweight`] gives the DXF value).
    pub lineweight: u8,
    /// Colour index.
    pub color: u16,
    /// True colour (0xRRGGBB), which wins over the index.
    pub true_color: Option<u32>,
    /// The colour book the colour is from and its name there, as `book$name`.
    pub color_book: Option<String>,
    /// Handle of its line type.
    pub linetype: Option<u64>,
    /// Handle of its plot style.
    pub plot_style: Option<u64>,
    /// Handle of its material (2007 and later).
    pub material: Option<u64>,
    /// Extended data (its transparency and description, among others).
    pub xdata: Vec<XData>,
}

/// A line type.
#[derive(Clone, Debug, PartialEq)]
pub struct Linetype {
    /// Its handle.
    pub handle: u64,
    /// Its name.
    pub name: String,
    /// Its description.
    pub description: String,
    /// Length of the whole pattern.
    pub length: f64,
    /// The dashes, gaps and dots.
    pub dashes: Vec<Dash>,
}

/// One element of a line type.
#[derive(Clone, Debug, PartialEq)]
pub struct Dash {
    /// Length: positive for a dash, negative for a gap, 0 for a dot.
    pub length: f64,
    /// Flags as in DXF group 74: 1 the rotation is absolute, 2 it has text, 4 it has a shape.
    pub flags: u16,
    /// The shape's number.
    pub shape: u16,
    /// The text.
    pub text: String,
    /// Offset of the text or shape.
    pub offset: [f64; 2],
    /// Its scale.
    pub scale: f64,
    /// Its rotation, in radians.
    pub rotation: f64,
    /// Handle of its text style.
    pub style: Option<u64>,
}

/// A text style.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Its handle.
    pub handle: u64,
    /// Its name (empty for a shape file).
    pub name: String,
    /// True when it only names a file of shapes.
    pub shape_file: bool,
    /// True for vertical text.
    pub vertical: bool,
    /// Fixed text height (0: none).
    pub height: f64,
    /// Width factor.
    pub width_factor: f64,
    /// Oblique angle, in radians.
    pub oblique: f64,
    /// Generation flags: 2 backward, 4 upside down.
    pub generation: u8,
    /// Height used last.
    pub last_height: f64,
    /// Font file.
    pub font: String,
    /// Big font file.
    pub big_font: String,
    /// Extended data (the TrueType face, among others).
    pub xdata: Vec<XData>,
}

/// A dimension style.
#[derive(Clone, Debug, PartialEq)]
pub struct DimStyle {
    /// Its handle.
    pub handle: u64,
    /// Its name.
    pub name: String,
    /// Its variables, by name (`DIMSCALE`…).
    pub vars: Vars,
    /// Extended data.
    pub xdata: Vec<XData>,
}

/// A registered application: whose extended data is whose.
#[derive(Clone, Debug, PartialEq)]
pub struct AppId {
    /// Its handle.
    pub handle: u64,
    /// Its name.
    pub name: String,
}

/// What a view shows and from where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Height of the view.
    pub height: f64,
    /// Width of the view.
    pub width: f64,
    /// Centre, in display coordinates.
    pub center: [f64; 2],
    /// Target.
    pub target: [f64; 3],
    /// Direction from the target.
    pub direction: [f64; 3],
    /// Twist, in radians.
    pub twist: f64,
    /// Lens length.
    pub lens: f64,
    /// Front and back clipping planes.
    pub clip_planes: [f64; 2],
}

/// One tile of a viewport configuration (`*ACTIVE` is the one shown).
#[derive(Clone, Debug, PartialEq)]
pub struct Vport {
    /// Its handle.
    pub handle: u64,
    /// The configuration's name.
    pub name: String,
    /// What it shows.
    pub camera: Camera,
    /// Its corners, as fractions of the drawing area.
    pub corners: [[f64; 2]; 2],
    /// True when the grid shows.
    pub grid: bool,
    /// Grid spacing.
    pub grid_spacing: [f64; 2],
    /// True when snap is on.
    pub snap: bool,
    /// True for isometric snap.
    pub snap_isometric: bool,
    /// Isometric plane.
    pub snap_isopair: u16,
    /// Snap rotation, in radians.
    pub snap_rotation: f64,
    /// Snap base point.
    pub snap_base: [f64; 2],
    /// Snap spacing.
    pub snap_spacing: [f64; 2],
}

/// A named view.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Its handle.
    pub handle: u64,
    /// Its name.
    pub name: String,
    /// What it shows.
    pub camera: Camera,
    /// True for a view of paper space.
    pub paper_space: bool,
    /// Extended data.
    pub xdata: Vec<XData>,
}

/// A named coordinate system.
#[derive(Clone, Debug, PartialEq)]
pub struct Ucs {
    /// Its handle.
    pub handle: u64,
    /// Its name.
    pub name: String,
    /// Origin.
    pub origin: [f64; 3],
    /// X axis.
    pub x_axis: [f64; 3],
    /// Y axis.
    pub y_axis: [f64; 3],
}

/// Read the fields of a table record.
pub(crate) fn read(code: u16, r: Record<'_>, links: &Links, f: &mut Bits<'_>) -> Result<Decoded> {
    Ok(match code {
        49 => Decoded::Block(read_block(r, links, f)?),
        51 => Decoded::Layer(read_layer(r, f)?),
        53 => Decoded::TextStyle(TextStyle {
            handle: r.handle,
            name: r.name,
            shape_file: f.bit()?,
            vertical: f.bit()?,
            height: f.bd()?,
            width_factor: f.bd()?,
            oblique: f.bd()?,
            generation: f.rc()?,
            last_height: f.bd()?,
            font: f.string()?,
            big_font: f.string()?,
            xdata: r.xdata,
        }),
        57 => Decoded::Linetype(read_linetype(r, f)?),
        61 => {
            let camera = read_camera(f)?;
            f.bits(4)?; // view mode
            f.rc()?; // render mode
            skip_lighting(f)?;
            Decoded::View(View { handle: r.handle, name: r.name, camera, paper_space: f.bit()?, xdata: r.xdata })
        }
        63 => Decoded::Ucs(Ucs { handle: r.handle, name: r.name, origin: f.bd3()?, x_axis: f.bd3()?, y_axis: f.bd3()? }),
        65 => Decoded::Vport(read_vport(r, f)?),
        67 => Decoded::AppId(AppId { handle: r.handle, name: r.name }),
        69 => {
            let mut vars = vars::dim_style(f)?;
            let mut handles = r.handles;
            for name in vars::dim_handles(f.version()) {
                vars.insert(name, Value::Handle(handles.optional()));
            }
            Decoded::DimStyle(DimStyle { handle: r.handle, name: r.name, vars, xdata: r.xdata })
        }
        _ => return Err(Error::Invalid("table record type")),
    })
}

/// A LAYER: a packed flags short (bit 0 frozen, 1 off, 2 frozen in new viewports, 3 locked, 4
/// plots, 5-9 line weight) and the colour.
fn read_layer(mut r: Record<'_>, f: &mut Bits<'_>) -> Result<Layer> {
    let flags = f.bs()?;
    let color = f.cmc()?;
    let plot_style = r.handles.optional();
    let material = if f.since(Version::R2007) { r.handles.optional() } else { None };
    Ok(Layer {
        handle: r.handle,
        name: r.name,
        frozen: flags & 1 != 0,
        off: flags & 2 != 0,
        frozen_in_new: flags & 4 != 0,
        locked: flags & 8 != 0,
        plot: flags & 16 != 0,
        lineweight: ((flags >> 5) & 0x1F) as u8,
        color: color.index,
        true_color: color.rgb,
        color_book: color.names.map(|n| format!("{}${}", n[1], n[0])),
        plot_style,
        material,
        linetype: r.handles.optional(),
        xdata: r.xdata,
    })
}

fn read_block(mut r: Record<'_>, links: &Links, f: &mut Bits<'_>) -> Result<Block> {
    let (anonymous, has_attributes, xref, overlay) = (f.bit()?, f.bit()?, f.bit()?, f.bit()?);
    f.bit()?; // the external reference is loaded
    let external = xref || overlay;
    let owned = if f.since(Version::R2004) && !external { f.bl()? as usize } else { 0 };
    let (base, xref_path) = (f.bd3()?, f.string()?);
    // One non-zero byte for each insert of the block, then a zero.
    let mut inserts = 0usize;
    while f.rc()? != 0 {
        inserts += 1;
    }
    let description = f.string()?;
    let preview = f.bl()?;
    f.skip_bytes(usize::try_from(preview).map_err(|_| Error::TooLarge("block picture"))?)?;
    let (units, explodable, scaling) = if f.since(Version::R2007) { (f.bs()?, f.bit()?, f.rc()?) } else { (0, true, 0) };
    let begin = r.handles.optional();
    let mut entities = Vec::new();
    let (first, last) = if f.since(Version::R2004) {
        entities = r.handles.list(owned)?.into_iter().flatten().collect();
        (entities.first().copied(), entities.last().copied())
    } else if external {
        (None, None)
    } else {
        (r.handles.optional(), r.handles.optional())
    };
    let end = r.handles.optional();
    r.handles.list(inserts)?;
    let layout = r.handles.optional();
    Ok(Block {
        handle: r.handle,
        name: r.name,
        anonymous,
        has_attributes,
        xref,
        overlay,
        base,
        xref_path,
        description,
        first,
        last,
        entities,
        units,
        explodable,
        scaling,
        begin,
        end,
        layout,
        dictionary: links.dictionary,
        xdata: r.xdata,
    })
}

/// Size of the area a line type keeps its texts in, in characters.
const TEXT_AREA: usize = 256;

fn read_linetype(mut r: Record<'_>, f: &mut Bits<'_>) -> Result<Linetype> {
    let (description, length) = (f.string()?, f.bd()?);
    f.rc()?; // alignment, always `A`
    let n = f.rc()?;
    let mut dashes = f.list(usize::from(n), |f| {
        Ok(Dash {
            length: f.bd()?,
            shape: f.bs()?,
            offset: f.rd2()?,
            scale: f.bd()?,
            rotation: f.bd()?,
            // AutoCAD also sets bit 8 on dashes with text; it is in neither the specification nor
            // the DXF it writes.
            flags: f.bs()? & 7,
            text: String::new(),
            style: None,
        })
    })?;
    // The texts, each ended by a zero; a dash with text has the text's place as its shape.
    let wide = f.since(Version::R2007);
    let area = match (wide, dashes.iter().any(|d| d.flags & 2 != 0)) {
        (true, false) => Vec::new(),
        (true, true) => f.bytes(TEXT_AREA * 2)?,
        _ => f.bytes(TEXT_AREA)?,
    };
    for d in &mut dashes {
        if d.flags & 2 != 0 {
            let at = area.get(usize::from(d.shape)..).unwrap_or_default();
            d.text = if wide {
                let units = at.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0);
                crate::codepage::decode_wide(&units.collect::<Vec<_>>())
            } else {
                let raw: Vec<u8> = at.iter().copied().take_while(|b| *b != 0).collect();
                crate::codepage::decode(&raw, f.codepage())
            };
            d.shape = 0;
        }
        d.style = r.handles.optional();
    }
    Ok(Linetype { handle: r.handle, name: r.name, description, length, dashes })
}

fn read_camera(f: &mut Bits<'_>) -> Result<Camera> {
    Ok(Camera {
        height: f.bd()?,
        width: f.bd()?,
        center: f.rd2()?,
        target: f.bd3()?,
        direction: f.bd3()?,
        twist: f.bd()?,
        lens: f.bd()?,
        clip_planes: f.bd2()?,
    })
}

/// The default lights of a view and its ambient colour, from 2007 on.
fn skip_lighting(f: &mut Bits<'_>) -> Result<()> {
    if f.since(Version::R2007) {
        f.bit()?;
        f.rc()?;
        f.bd2()?;
        f.cmc()?;
    }
    Ok(())
}

fn read_vport(r: Record<'_>, f: &mut Bits<'_>) -> Result<Vport> {
    let camera = read_camera(f)?;
    f.bits(4)?; // view mode
    f.rc()?; // render mode
    skip_lighting(f)?;
    let corners = [f.rd2()?, f.rd2()?];
    f.bit()?; // the coordinate system follows the view
    f.bs()?; // circle zoom
    f.bit()?; // fast zoom
    f.bb()?; // coordinate system icon
    Ok(Vport {
        handle: r.handle,
        name: r.name,
        camera,
        corners,
        grid: f.bit()?,
        grid_spacing: f.rd2()?,
        snap: f.bit()?,
        snap_isometric: f.bit()?,
        snap_isopair: f.bs()?,
        snap_rotation: f.bd()?,
        snap_base: f.rd2()?,
        snap_spacing: f.rd2()?,
    })
}
