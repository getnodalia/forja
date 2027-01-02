// SPDX-License-Identifier: MIT OR Apache-2.0
//! The entities this reader decodes: their fields and how each is laid out in a file of each version.

use crate::bits::{Bits, Color};
use crate::error::{Error, Result};
use crate::object::Handles;
use crate::version::Version;
use crate::xdata::XData;

mod mesh;
mod modeler;
mod sat;
pub use mesh::Mesh;
pub use modeler::BinaryModeler;
pub(crate) use modeler::{binary_modeler, stored_modeler};

/// Entity properties common to every kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Common {
    /// The entity's handle.
    pub handle: u64,
    /// Handle of the layer it is on.
    pub layer: Option<u64>,
    /// Handle of the block definition that owns the entity, when it is not in model or paper
    /// space.
    pub owner: Option<u64>,
    /// True when the entity is in paper space (false: model space or inside a block).
    pub paper_space: bool,
    /// Colour index (256 = by layer, 0 = by block).
    pub color: u16,
    /// True colour (0xRRGGBB), which wins over the index.
    pub true_color: Option<u32>,
    /// Handle of the record (`DBCOLOR`) that has the colour, when it is from a colour book.
    pub color_record: Option<u64>,
    /// Transparency as DXF group 440 has it: the top byte 0 by layer, 1 by block or 2 with the
    /// opacity (0 to 255) in the lowest byte.
    pub transparency: Option<u32>,
    /// Line type.
    pub linetype: EntityLinetype,
    /// Line type scale.
    pub ltype_scale: f64,
    /// True when the entity is invisible.
    pub invisible: bool,
    /// Line weight code.
    pub lineweight: u8,
    /// Where its plot style comes from.
    pub plot_style: PlotStyle,
    /// Handle of its material, when it has one of its own (2007 and later).
    pub material: Option<u64>,
    /// How it takes part in shadows: 0 casts and receives, 1 casts, 2 receives, 3 neither.
    pub shadows: u8,
    /// Handles of the objects to tell when it changes.
    pub reactors: Vec<u64>,
    /// The entity before this one in its space or block.
    pub previous: Option<u64>,
    /// The entity after this one in its space or block.
    pub next: Option<u64>,
    /// Handle of its extension dictionary.
    pub dictionary: Option<u64>,
    /// Extended data applications attached to it.
    pub xdata: Vec<XData>,
}

/// Where an entity's line type comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EntityLinetype {
    /// Its layer's.
    #[default]
    ByLayer,
    /// The one of the insert that shows it.
    ByBlock,
    /// Continuous.
    Continuous,
    /// The line type with this handle.
    Record(u64),
}

/// Where an entity's plot style comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotStyle {
    /// Its layer's.
    #[default]
    ByLayer,
    /// The one of the insert that shows it.
    ByBlock,
    /// The dictionary's default.
    Default,
    /// The one with this handle.
    Record(u64),
}

/// External file format of an underlay reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnderlayKind {
    Pdf,
    Dgn,
}

/// An unclipped underlay placed in the XY plane. Rotation is in radians.
/// The definition points at a file name. Reading never opens that file.
#[derive(Clone, Debug, PartialEq)]
pub struct Underlay {
    pub common: Common,
    pub kind: UnderlayKind,
    pub definition: u64,
    pub insertion: [f64; 3],
    pub rotation: f64,
    pub scale: [f64; 3],
    pub flags: u8,
    pub contrast: u8,
    pub fade: u8,
}

/// An entity this reader decodes.
#[derive(Clone, Debug, PartialEq)]
pub enum Entity {
    /// An entity of an application this reader does not know.
    Proxy(Box<crate::proxy::ProxyEntity>),
    /// A line segment.
    Line { common: Common, start: [f64; 3], end: [f64; 3], thickness: f64, extrusion: [f64; 3] },
    /// A circle.
    Circle { common: Common, center: [f64; 3], radius: f64, thickness: f64, extrusion: [f64; 3] },
    /// A circular arc (angles in radians, counter-clockwise).
    Arc { common: Common, center: [f64; 3], radius: f64, thickness: f64, extrusion: [f64; 3], start_angle: f64, end_angle: f64 },
    /// A point.
    Point { common: Common, position: [f64; 3], thickness: f64, extrusion: [f64; 3], x_axis_angle: f64 },
    /// A single line of text.
    Text(Text),
    /// A lightweight polyline.
    LwPolyline(LwPolyline),
    /// A reference to a block definition.
    Insert(Insert),
    /// Paragraph text.
    MText(MText),
    /// An ellipse or an arc of one.
    Ellipse(Ellipse),
    /// A NURBS curve.
    Spline(Spline),
    /// A HELIX: a spline and what it was made from.
    Helix(Helix),
    /// A polyline of the older kind, in a plane.
    Polyline2d(Polyline2d),
    /// A polyline through points in space.
    Polyline3d(Polyline3d),
    /// A mesh of vertices and faces that name them.
    PolyfaceMesh(PolyfaceMesh),
    /// A mesh of M by N vertices.
    PolygonMesh(PolygonMesh),
    /// A subdivision surface, stored at level zero.
    Mesh { common: Common, mesh: Mesh },
    /// ACAD_TABLE with its anonymous block, editable groups from insertion
    /// onward and, from R2010, the embedded linked data and formatting.
    Table { common: Common, block: u64, groups: Vec<(u16, crate::objects::XValue)>, content: Option<Box<crate::records::Record>> },
    /// SAT lines for DXF exchange, including spaces, CRLF and any shape history link.
    Modeler { common: Common, kind: &'static str, text: String, history: Option<u64> },
    /// A solid or region whose binary geometry is indexed by handle in Drawing::modeler_data.
    StoredModeler { common: Common, kind: &'static str, point: [f64; 3], revision: String, history: Option<u64> },
    /// A PDF page or DGN model.
    Underlay(Underlay),
    /// A filled triangle or quadrilateral (SOLID, or TRACE when `trace`).
    Solid(Solid),
    /// A triangle or quadrilateral in space.
    Face3d { common: Common, corners: [[f64; 3]; 4], hidden_edges: u16 },
    /// A line from a point to infinity.
    Ray { common: Common, base: [f64; 3], direction: [f64; 3] },
    /// A line infinite both ways.
    XLine { common: Common, base: [f64; 3], direction: [f64; 3] },
    /// The definition of an attribute, in a block.
    AttDef(Attribute),
    /// A filled or patterned area.
    Hatch(Hatch),
    /// A dimension.
    Dimension(Dimension),
    /// A leader.
    Leader(Leader),
    /// A geometric tolerance frame.
    Tolerance(Tolerance),
    /// A multiline.
    MLine(MLine),
    /// A shape of a shape file.
    Shape(Shape),
    /// An object of another program.
    Ole2Frame(Ole2Frame),
    /// A leader with its content.
    MultiLeader(Box<MultiLeader>),
    /// A paper space viewport.
    Viewport(Viewport),
    /// A raster image, or a wipeout when `wipeout`.
    Image(Image),
}

/// A TEXT entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// Common properties.
    pub common: Common,
    /// Insertion point (z is the elevation).
    pub insertion: [f64; 3],
    /// Second alignment point, when the text is aligned by one.
    pub alignment: Option<[f64; 2]>,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Thickness.
    pub thickness: f64,
    /// Oblique angle, in radians.
    pub oblique: f64,
    /// Rotation, in radians.
    pub rotation: f64,
    /// Text height.
    pub height: f64,
    /// Width factor.
    pub width_factor: f64,
    /// The text, decoded from the file's code page.
    pub value: String,
    /// Generation flags (bit 0 backward, bit 1 upside down).
    pub generation: u16,
    /// Horizontal alignment code (0 left, 1 centre, 2 right, 3 aligned, 4 middle, 5 fit).
    pub horizontal: u16,
    /// Vertical alignment code (0 baseline, 1 bottom, 2 middle, 3 top).
    pub vertical: u16,
    /// Handle of the text style.
    pub style: Option<u64>,
}

/// One vertex of a lightweight polyline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LwVertex {
    /// Position in the polyline's plane.
    pub point: [f64; 2],
    /// Bulge of the segment that starts here (tangent of a quarter of its included angle).
    pub bulge: f64,
    /// Width at the start of that segment.
    pub start_width: f64,
    /// Width at its end.
    pub end_width: f64,
}

/// An LWPOLYLINE entity.
#[derive(Clone, Debug, PartialEq)]
pub struct LwPolyline {
    /// Common properties.
    pub common: Common,
    /// True when the last vertex joins the first.
    pub closed: bool,
    /// True when the line type runs on through the vertices.
    pub continuous_linetype: bool,
    /// Width applied to every segment that has none of its own.
    pub constant_width: f64,
    /// Elevation of the polyline's plane.
    pub elevation: f64,
    /// Thickness.
    pub thickness: f64,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// The vertices.
    pub vertices: Vec<LwVertex>,
}

/// An INSERT entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    /// Common properties.
    pub common: Common,
    /// Insertion point.
    pub position: [f64; 3],
    /// Scale factors.
    pub scale: [f64; 3],
    /// Rotation, in radians.
    pub rotation: f64,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Handle of the block header it inserts.
    pub block: Option<u64>,
    /// True when the insert carries attributes.
    pub has_attributes: bool,
    /// The attributes, in order (filled in by [`crate::read`], which sees the whole file).
    pub attributes: Vec<Attribute>,
    /// The rows and columns of a rectangular array (MINSERT).
    pub array: Option<InsertArray>,
    pub(crate) chain: Chain,
}

/// The entities that belong to another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Chain {
    /// The first and the last, which are linked (2000).
    Links { first: Option<u64>, last: Option<u64> },
    /// Each of them (2004 and later).
    List(Vec<u64>),
}

/// The array of a MINSERT.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsertArray {
    /// Number of columns.
    pub columns: u16,
    /// Number of rows.
    pub rows: u16,
    /// Distance between columns.
    pub column_spacing: f64,
    /// Distance between rows.
    pub row_spacing: f64,
}

/// An attribute of an insert (ATTRIB) or its definition in a block (ATTDEF).
#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    /// The value and how it is drawn.
    pub text: Text,
    /// The attribute's name.
    pub tag: String,
    /// What the person is asked (definitions only).
    pub prompt: String,
    /// Field length (always 0 in practice).
    pub field_length: u16,
    /// Flags: 1 invisible, 2 constant, 4 verify, 8 preset.
    pub flags: u8,
    /// True when its place in the block is locked.
    pub locked: bool,
    /// The paragraph text it is drawn with, when it has several lines.
    pub multiline: Option<Box<MText>>,
}

/// An MTEXT entity.
#[derive(Clone, Debug, PartialEq)]
pub struct MText {
    /// Common properties.
    pub common: Common,
    /// Insertion point.
    pub insertion: [f64; 3],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Direction of the text's x axis.
    pub x_axis: [f64; 3],
    /// Width the text wraps at (0: none).
    pub width: f64,
    /// Text height.
    pub height: f64,
    /// Which corner or side the insertion point is (1 top left to 9 bottom right).
    pub attachment: u16,
    /// Drawing direction code.
    pub direction: u16,
    /// The text with its format codes.
    pub value: String,
    /// Line spacing style (1 at least, 2 exactly).
    pub spacing_style: u16,
    /// Line spacing factor.
    pub spacing_factor: f64,
    /// Handle of the text style.
    pub style: Option<u64>,
    /// Height of its box, when one was given.
    pub rect_height: f64,
    /// Height and width of the text as drawn.
    pub drawn: [f64; 2],
    /// What is behind it.
    pub background: Option<Background>,
    /// Its columns.
    pub columns: Option<Columns>,
    /// True when its size follows the annotation scale.
    pub annotative: bool,
}

/// What is behind a paragraph text.
#[derive(Clone, Debug, PartialEq)]
pub struct Background {
    /// Flags: 1 filled with the colour, 2 filled with the drawing's background, 16 a frame.
    pub flags: u32,
    /// How far it reaches past the text, in text heights.
    pub scale: f64,
    /// The colour.
    pub color: Color,
    /// Transparency, as an entity's.
    pub transparency: u32,
}

/// The columns of a paragraph text.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns {
    /// 1 static, 2 dynamic.
    pub kind: u16,
    /// How many there are.
    pub count: u32,
    /// Width of each.
    pub width: f64,
    /// Space between two.
    pub gutter: f64,
    /// True when their height follows the text.
    pub auto_height: bool,
    /// True when the text starts at the last one.
    pub reversed: bool,
    /// The height of each, when they were given.
    pub heights: Vec<f64>,
}

/// An ELLIPSE entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Ellipse {
    /// Common properties.
    pub common: Common,
    /// Centre.
    pub center: [f64; 3],
    /// End of the major axis, relative to the centre.
    pub major_axis: [f64; 3],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Minor axis over major axis.
    pub ratio: f64,
    /// Start parameter, in radians.
    pub start: f64,
    /// End parameter, in radians.
    pub end: f64,
}

/// A SPLINE entity. One given by fit points has no knots or control points, and the other way
/// round.
#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    /// Common properties.
    pub common: Common,
    /// Degree of the curve.
    pub degree: u32,
    /// True when it has weights.
    pub rational: bool,
    /// True when it is closed.
    pub closed: bool,
    /// True when it is periodic.
    pub periodic: bool,
    /// Knot tolerance.
    pub knot_tolerance: f64,
    /// Control point tolerance.
    pub control_tolerance: f64,
    /// Fit tolerance.
    pub fit_tolerance: f64,
    /// Knots.
    pub knots: Vec<f64>,
    /// Control points.
    pub control: Vec<[f64; 3]>,
    /// Weight of each control point (empty when they have none).
    pub weights: Vec<f64>,
    /// Points the curve goes through.
    pub fit: Vec<[f64; 3]>,
    /// Tangents at the first and last fit points.
    pub fit_tangents: Option<[[f64; 3]; 2]>,
    /// How knots are spaced through the fit points: 0 by chord, 1 by its square root, 2 uniform, 15
    /// custom (2013 and later).
    pub knot_parametrization: u32,
}

/// A HELIX entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Helix {
    /// Its curve, with the common properties.
    pub spline: Spline,
    /// Base point of its axis.
    pub base: [f64; 3],
    /// Where it starts.
    pub start: [f64; 3],
    /// Direction of its axis.
    pub axis: [f64; 3],
    /// Radius at the base.
    pub radius: f64,
    /// Number of turns.
    pub turns: f64,
    /// Height of a turn.
    pub turn_height: f64,
    /// True when it turns counterclockwise.
    pub ccw: bool,
    /// What stays when it is edited: 0 turn height, 1 turns, 2 height.
    pub constraint: u8,
}

/// A vertex of a [`Polyline2d`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex2d {
    /// Position in the polyline's coordinate system.
    pub point: [f64; 3],
    /// Flags: 1 added by curve fitting, 2 has a tangent, 8 added by spline fitting, 16 a spline's
    /// control point.
    pub flags: u8,
    /// Width at the start of the segment that starts here.
    pub start_width: f64,
    /// Width at its end.
    pub end_width: f64,
    /// Bulge of that segment.
    pub bulge: f64,
    /// Curve fitting tangent direction, in radians.
    pub tangent: f64,
}

/// A POLYLINE in a plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline2d {
    /// Common properties.
    pub common: Common,
    /// Flags: 1 closed, 2 curve fit, 4 spline fit, 128 line type runs through the vertices.
    pub flags: u16,
    /// Kind of smooth curve (0 none, 5 quadratic, 6 cubic, 8 Bézier).
    pub curve_type: u16,
    /// Default width at the start of a segment.
    pub start_width: f64,
    /// Default width at the end of a segment.
    pub end_width: f64,
    /// Thickness.
    pub thickness: f64,
    /// Elevation of the polyline's plane.
    pub elevation: f64,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// The vertices, in order (filled in by [`crate::read`]).
    pub vertices: Vec<Vertex2d>,
    pub(crate) chain: Chain,
}

/// A POLYLINE through points in space.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline3d {
    /// Common properties.
    pub common: Common,
    /// True when the last vertex joins the first.
    pub closed: bool,
    /// Kind of spline fitting: 0 none, 1 quadratic, 2 cubic.
    pub spline_type: u8,
    /// The vertices with their flags, in order (filled in by [`crate::read`]).
    pub vertices: Vec<Vertex3d>,
    pub(crate) chain: Chain,
}

/// A vertex of a polyline in space or of a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex3d {
    /// Position.
    pub point: [f64; 3],
    /// Flags: 8 added by spline fitting, 16 a spline's control point.
    pub flags: u8,
}

/// A polyface mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct PolyfaceMesh {
    /// Common properties.
    pub common: Common,
    /// The vertices, in order (filled in by [`crate::read`]).
    pub vertices: Vec<Vertex3d>,
    /// The faces: up to four vertex numbers from 1, negative for a hidden edge, 0 for none.
    pub faces: Vec<[i16; 4]>,
    pub(crate) chain: Chain,
}

/// A polygon mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct PolygonMesh {
    /// Common properties.
    pub common: Common,
    /// Flags: 1 closed in M, 4 spline fit, 32 closed in N.
    pub flags: u16,
    /// Kind of smooth surface.
    pub curve_type: u16,
    /// Vertices in the M and N directions.
    pub size: [u16; 2],
    /// Smooth surface density in the M and N directions.
    pub density: [u16; 2],
    /// The vertices, row by row (filled in by [`crate::read`]).
    pub vertices: Vec<Vertex3d>,
    pub(crate) chain: Chain,
}

/// A SOLID or TRACE entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    /// Common properties.
    pub common: Common,
    /// True for a TRACE.
    pub trace: bool,
    /// Thickness.
    pub thickness: f64,
    /// Elevation of the plane.
    pub elevation: f64,
    /// The corners, in the plane (the third and fourth cross over, as DXF has them).
    pub corners: [[f64; 2]; 4],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
}

/// A HATCH entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Hatch {
    /// Common properties.
    pub common: Common,
    /// Elevation of the hatch's plane.
    pub elevation: f64,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Pattern name.
    pub pattern: String,
    /// True for a solid fill.
    pub solid: bool,
    /// True when it follows its boundary objects.
    pub associative: bool,
    /// The boundary.
    pub paths: Vec<HatchPath>,
    /// How nested areas are filled (0 odd parity, 1 outermost, 2 everything).
    pub style: u16,
    /// Pattern type (0 user, 1 predefined, 2 custom).
    pub pattern_type: u16,
    /// Pattern angle, in radians.
    pub angle: f64,
    /// Pattern scale, or spacing for a user pattern.
    pub scale: f64,
    /// True for a double (crossed) user pattern.
    pub double: bool,
    /// The pattern's lines, as drawn.
    pub lines: Vec<HatchLine>,
    /// Pixel size used to find the boundary.
    pub pixel_size: f64,
    /// Points inside the filled areas.
    pub seeds: Vec<[f64; 2]>,
    /// The gradient it is filled with.
    pub gradient: Option<Gradient>,
}

/// The gradient a hatch is filled with.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Name (`LINEAR`, `CYLINDER`…).
    pub name: String,
    /// Angle, in radians.
    pub angle: f64,
    /// 0 centred, 1 shifted.
    pub shift: f64,
    /// True when it goes from one colour to a tint of it.
    pub single: bool,
    /// The tint.
    pub tint: f64,
    /// Its colours with their places, from 0 to 1.
    pub colors: Vec<(f64, Color)>,
}

/// One closed path of a hatch boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchPath {
    /// Flags: 1 external, 2 polyline, 4 derived, 8 text box, 16 outermost.
    pub flags: u32,
    /// The path itself.
    pub shape: HatchShape,
    /// The objects it was made from.
    pub sources: Vec<u64>,
}

/// The geometry of a hatch path.
#[derive(Clone, Debug, PartialEq)]
pub enum HatchShape {
    /// Points with bulges.
    Polyline { closed: bool, has_bulges: bool, points: Vec<([f64; 2], f64)> },
    /// Edges one after another.
    Edges(Vec<HatchEdge>),
}

/// One edge of a hatch path.
#[derive(Clone, Debug, PartialEq)]
pub enum HatchEdge {
    /// A segment.
    Line { start: [f64; 2], end: [f64; 2] },
    /// A circular arc (angles in radians).
    Arc { center: [f64; 2], radius: f64, start: f64, end: f64, ccw: bool },
    /// An elliptical arc (the major axis end is relative to the centre).
    Ellipse { center: [f64; 2], major_axis: [f64; 2], ratio: f64, start: f64, end: f64, ccw: bool },
    /// A spline.
    Spline {
        degree: u32,
        rational: bool,
        periodic: bool,
        knots: Vec<f64>,
        control: Vec<([f64; 2], f64)>,
        fit: Vec<[f64; 2]>,
        fit_tangents: Option<[[f64; 2]; 2]>,
    },
}

/// One family of lines of a hatch pattern, scaled and turned as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchLine {
    /// Angle, in radians.
    pub angle: f64,
    /// A point the first line goes through.
    pub base: [f64; 2],
    /// From one line to the next.
    pub offset: [f64; 2],
    /// Dash lengths (negative for gaps).
    pub dashes: Vec<f64>,
}

/// What a dimension measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DimensionKind {
    /// Along a direction: rotation and extension line angle, in radians.
    Linear { rotation: f64, oblique: f64 },
    /// Along the line between its points: extension line angle, in radians.
    Aligned { oblique: f64 },
    /// The angle between two lines.
    Angular,
    /// The angle at a vertex.
    Angular3Point,
    /// A diameter, with its leader's length.
    Diameter { leader: f64 },
    /// A radius, with its leader's length.
    Radius { leader: f64 },
    /// A coordinate: x when `x_type`, y otherwise.
    Ordinate { x_type: bool },
}

/// A DIMENSION entity. The points are named by their DXF groups; those its kind has none of are
/// zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimension {
    /// Common properties.
    pub common: Common,
    /// What it measures.
    pub kind: DimensionKind,
    /// Definition point (group 10).
    pub definition: [f64; 3],
    /// Middle of the text, in the dimension's plane (group 11).
    pub text_middle: [f64; 3],
    /// Insertion point of the block, for clones (group 12).
    pub insertion: [f64; 3],
    /// Group 13.
    pub point13: [f64; 3],
    /// Group 14.
    pub point14: [f64; 3],
    /// Group 15.
    pub point15: [f64; 3],
    /// Group 16.
    pub point16: [f64; 3],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// True when the text is where the person put it.
    pub user_text_position: bool,
    /// The text the person wrote (`<>` stands for the measurement).
    pub text: String,
    /// Text rotation, in radians.
    pub text_rotation: f64,
    /// Horizontal direction, in radians.
    pub horizontal_direction: f64,
    /// Attachment point of the text.
    pub attachment: u16,
    /// Line spacing style of the text.
    pub spacing_style: u16,
    /// Line spacing factor of the text.
    pub spacing_factor: f64,
    /// The measurement.
    pub measurement: f64,
    /// Handle of the dimension style.
    pub style: Option<u64>,
    /// Handle of the block that draws it.
    pub block: Option<u64>,
}

/// A LEADER entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Leader {
    /// Common properties.
    pub common: Common,
    /// What the leader points from: 0 text, 1 a tolerance, 2 a block, 3 nothing.
    pub annotation_type: u16,
    /// True when it is drawn as a spline.
    pub spline: bool,
    /// The vertices.
    pub vertices: Vec<[f64; 3]>,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Horizontal direction.
    pub x_direction: [f64; 3],
    /// Offset of the last vertex from the block's insertion point.
    pub block_offset: [f64; 3],
    /// Offset of the last vertex from the annotation's insertion point.
    pub annotation_offset: [f64; 3],
    /// Height of the annotation (0 in files since 2010, which leave it out).
    pub box_height: f64,
    /// Width of the annotation (likewise).
    pub box_width: f64,
    /// True when the hook line follows the x direction.
    pub hook_on_x: bool,
    /// True when it has an arrowhead.
    pub arrowhead: bool,
    /// Handle of the annotation.
    pub annotation: Option<u64>,
    /// Handle of the dimension style.
    pub style: Option<u64>,
}

/// A TOLERANCE entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Tolerance {
    /// Common properties.
    pub common: Common,
    /// Insertion point.
    pub insertion: [f64; 3],
    /// Direction of the x axis.
    pub x_direction: [f64; 3],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// The frame's text with its codes.
    pub value: String,
    /// Handle of the dimension style.
    pub style: Option<u64>,
}

/// A SHAPE entity: one shape of a shape file, placed.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Common properties.
    pub common: Common,
    /// Insertion point.
    pub insertion: [f64; 3],
    /// Size.
    pub scale: f64,
    /// Rotation, in radians.
    pub rotation: f64,
    /// Width factor.
    pub width: f64,
    /// Slant, in radians.
    pub oblique: f64,
    /// Thickness.
    pub thickness: f64,
    /// The shape's number in its file.
    pub number: u16,
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Handle of the text style that names the shape file.
    pub style: Option<u64>,
}

/// An OLE2FRAME entity: an object of another program, embedded or linked.
#[derive(Clone, Debug, PartialEq)]
pub struct Ole2Frame {
    /// Common properties.
    pub common: Common,
    /// As DXF group 71: 1 a link, 2 embedded, 3 a static picture.
    pub kind: u16,
    /// As DXF group 72: 1 in paper space.
    pub mode: u16,
    /// The object: its corners, then what the other program keeps of it.
    pub data: Vec<u8>,
    /// As DXF group 73 (2000 and later).
    pub quality: u8,
}

/// A MULTILEADER entity.
#[derive(Clone, Debug, PartialEq)]
pub struct MultiLeader {
    /// Common properties.
    pub common: Common,
    /// The groups a DXF file has from its `AcDbMLeader` marker on.
    pub groups: Vec<(u16, crate::objects::XValue)>,
}

/// An MLINE entity.
#[derive(Clone, Debug, PartialEq)]
pub struct MLine {
    /// Common properties.
    pub common: Common,
    /// Scale.
    pub scale: f64,
    /// Justification: 0 top, 1 middle, 2 bottom.
    pub justification: u8,
    /// Base point.
    pub base: [f64; 3],
    /// Extrusion direction.
    pub extrusion: [f64; 3],
    /// Flags: 1 open, 3 closed.
    pub flags: u16,
    /// Lines in the style.
    pub lines: u8,
    /// The vertices.
    pub vertices: Vec<MLineVertex>,
    /// Handle of the multiline style.
    pub style: Option<u64>,
}

/// A vertex of a multiline.
#[derive(Clone, Debug, PartialEq)]
pub struct MLineVertex {
    /// Position.
    pub point: [f64; 3],
    /// Direction of the segment that starts here.
    pub direction: [f64; 3],
    /// Direction of the mitre.
    pub miter: [f64; 3],
    /// For each line of the style, its segment and area fill parameters.
    pub parameters: Vec<[Vec<f64>; 2]>,
}

/// A VIEWPORT entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    /// Common properties.
    pub common: Common,
    /// Centre on the sheet.
    pub center: [f64; 3],
    /// Width on the sheet.
    pub width: f64,
    /// Height on the sheet.
    pub height: f64,
    /// View target.
    pub target: [f64; 3],
    /// View direction.
    pub direction: [f64; 3],
    /// View twist, in radians.
    pub twist: f64,
    /// Height of the view in model units.
    pub view_height: f64,
    /// Lens length.
    pub lens: f64,
    /// Front and back clipping planes.
    pub clip_planes: [f64; 2],
    /// Snap angle, in radians.
    pub snap_angle: f64,
    /// View centre, in display coordinates.
    pub view_center: [f64; 2],
    /// Snap base point.
    pub snap_base: [f64; 2],
    /// Snap spacing.
    pub snap_spacing: [f64; 2],
    /// Grid spacing.
    pub grid_spacing: [f64; 2],
    /// Circle zoom percent.
    pub circle_zoom: u16,
    /// Status flags (16384 locked, 65536 clipped by an entity, 131072 off…).
    pub status: u32,
    /// Plot style sheet.
    pub style_sheet: String,
    /// Render mode.
    pub render_mode: u8,
    /// Handles of the layers frozen in it.
    pub frozen_layers: Vec<u64>,
    /// Handle of the entity that clips it.
    pub clip_boundary: Option<u64>,
}

/// An IMAGE or WIPEOUT entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Common properties.
    pub common: Common,
    /// True for a WIPEOUT.
    pub wipeout: bool,
    /// Insertion point (lower left corner).
    pub insertion: [f64; 3],
    /// One pixel along the image's width.
    pub u: [f64; 3],
    /// One pixel along the image's height.
    pub v: [f64; 3],
    /// Size in pixels.
    pub size: [f64; 2],
    /// Display flags: 1 show, 2 show when not aligned with the screen, 4 clip, 8 transparent.
    pub display: u16,
    /// True when it is clipped.
    pub clipping: bool,
    /// Brightness, contrast and fade (0 to 100).
    pub adjust: [u8; 3],
    /// True when the clip boundary is a rectangle given by two corners.
    pub rectangular: bool,
    /// The clip boundary, in pixels.
    pub boundary: Vec<[f64; 2]>,
    /// True when the clip hides the inside of its boundary instead of the outside.
    pub clip_inside: bool,
    /// Handle of the image's definition.
    pub definition: Option<u64>,
}

/// A piece of another entity.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// An insert's attribute.
    Attribute(Attribute),
    /// A vertex of a polyline in a plane.
    Vertex2d(Common, Vertex2d),
    /// A vertex of a polyline in space or a mesh.
    Vertex3d(Common, Vertex3d),
    /// A face of a polyface mesh.
    Face(Common, [i16; 4]),
}

impl Part {
    /// The properties every entity has.
    pub fn common(&self) -> &Common {
        match self {
            Part::Attribute(a) => &a.text.common,
            Part::Vertex2d(c, _) | Part::Vertex3d(c, _) | Part::Face(c, _) => c,
        }
    }
}

// A new entity has to expose the same properties when reading and when
// rebuilding the block links. Keep a single list for both borrows.
macro_rules! common_accessors {
    (inline: $($inline:ident),+; wrapped: $($wrapped:ident),+ $(,)?) => {
        /// The properties every entity has.
        pub fn common(&self) -> &Common {
            match self {
                $(Entity::$inline { common, .. })|+ => common,
                $(Entity::$wrapped(e) => &e.common,)+
                Entity::Helix(e) => &e.spline.common,
                Entity::AttDef(e) => &e.text.common,
            }
        }

        pub(crate) fn common_mut(&mut self) -> &mut Common {
            match self {
                $(Entity::$inline { common, .. })|+ => common,
                $(Entity::$wrapped(e) => &mut e.common,)+
                Entity::Helix(e) => &mut e.spline.common,
                Entity::AttDef(e) => &mut e.text.common,
            }
        }
    };
}

impl Entity {
    common_accessors! {
        inline: Line, Circle, Arc, Point, Mesh, Table, Modeler, StoredModeler, Face3d, Ray, XLine;
        wrapped: Text, LwPolyline, Insert, MText, Ellipse, Spline, Polyline2d, Polyline3d, PolyfaceMesh,
        PolygonMesh, Solid, Hatch, Dimension, Leader, Tolerance, MLine, Viewport, Image, Underlay, Proxy, Shape, Ole2Frame, MultiLeader,
    }

    /// The entities that belong to this one, if it can have any.
    pub(crate) fn chain(&self) -> Option<&Chain> {
        match self {
            Entity::Insert(e) if e.has_attributes => Some(&e.chain),
            Entity::Polyline2d(e) => Some(&e.chain),
            Entity::Polyline3d(e) => Some(&e.chain),
            Entity::PolyfaceMesh(e) => Some(&e.chain),
            Entity::PolygonMesh(e) => Some(&e.chain),
            _ => None,
        }
    }

    /// Add a part that belongs to this entity. False when it is not of a kind the entity has.
    pub(crate) fn attach(&mut self, part: Part) -> bool {
        match (self, part) {
            (Entity::Insert(e), Part::Attribute(a)) => e.attributes.push(a),
            (Entity::Polyline2d(e), Part::Vertex2d(_, v)) => e.vertices.push(v),
            (Entity::Polyline3d(e), Part::Vertex3d(_, v)) => e.vertices.push(v),
            (Entity::PolyfaceMesh(e), Part::Vertex3d(_, v)) => e.vertices.push(v),
            (Entity::PolyfaceMesh(e), Part::Face(_, f)) => e.faces.push(f),
            (Entity::PolygonMesh(e), Part::Vertex3d(_, v)) => e.vertices.push(v),
            _ => return false,
        }
        true
    }
}

/// True for the type codes of entities that belong to another one.
pub(crate) fn is_part(code: u16) -> bool {
    matches!(code, 2 | 10..=14)
}

/// Read a part of another entity (a type [`is_part`] accepts).
pub(crate) fn read_part(code: u16, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Part> {
    Ok(match code {
        2 => Part::Attribute(read_attribute(f, common, handles, false)?),
        10 => {
            let flags = f.rc()?;
            let point = f.bd3()?;
            // A negative start width is the width at both ends, and the end width is left out.
            let start = f.bd()?;
            let (start_width, end_width) = if start < 0.0 { (-start, -start) } else { (start, f.bd()?) };
            let bulge = f.bd()?;
            if f.since(Version::R2010) {
                f.bl()?; // the vertex's number
            }
            Part::Vertex2d(common, Vertex2d { point, flags, start_width, end_width, bulge, tangent: f.bd()? })
        }
        14 => Part::Face(common, [f.bs()? as i16, f.bs()? as i16, f.bs()? as i16, f.bs()? as i16]),
        _ => {
            let flags = f.rc()?;
            Part::Vertex3d(common, Vertex3d { point: f.bd3()?, flags })
        }
    })
}

/// Only the layouts checked against paired DWG and DXF files. Later fields,
/// separate texts or extra references mean the bridge must open the drawing.
pub(crate) fn exchange(kind: &str, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Option<Entity> {
    if kind == "DGNUNDERLAY" && !f.since(Version::R2010) {
        return None;
    }
    let entity = match kind {
        "MESH" => Entity::Mesh { common, mesh: mesh::read(f).ok()? },
        "PDFUNDERLAY" | "DGNUNDERLAY" => {
            let kind = if kind == "PDFUNDERLAY" { UnderlayKind::Pdf } else { UnderlayKind::Dgn };
            if f.bd3().ok()? != [0.0, 0.0, 1.0] {
                return None;
            }
            let insertion = f.bd3().ok()?;
            let rotation = f.bd().ok()?;
            let scale = f.bd3().ok()?;
            if !insertion.into_iter().all(f64::is_finite) || !rotation.to_degrees().is_finite() {
                return None;
            }
            if !scale.into_iter().all(|v| v.is_finite() && v > 0.0) {
                return None;
            }
            let (flags, contrast, fade) = (f.rc().ok()?, f.rc().ok()?, f.rc().ok()?);
            if flags > 31 || !(20..=100).contains(&contrast) || fade > 80 || f.bl().ok()? != 0 {
                return None;
            }
            let definition = handles.next().ok()??;
            Entity::Underlay(Underlay { common, kind, definition, insertion, rotation, scale, flags, contrast, fade })
        }
        _ => return None,
    };
    (f.remaining() == 0 && f.no_more_texts() && handles.at_end()).then_some(entity)
}

/// Only the fixed modeler entity codes have this layout.
pub(crate) fn modeler(code: u16, f: &mut Bits<'_>, common: Common, handles: &Handles<'_>) -> Option<Entity> {
    let kind = crate::object::type_name(code)?;
    let text = modeler::read(f).ok()?;
    (f.remaining() == 0 && handles.at_end()).then_some(Entity::Modeler { common, kind, text, history: None })
}

/// True for the DXF names of the entities [`read`] decodes.
pub(crate) fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        "TEXT"
            | "ATTDEF"
            | "INSERT"
            | "MINSERT"
            | "POLYLINE_2D"
            | "POLYLINE_3D"
            | "POLYLINE_PFACE"
            | "POLYLINE_MESH"
            | "ARC"
            | "CIRCLE"
            | "LINE"
            | "DIMENSION_ORDINATE"
            | "DIMENSION_LINEAR"
            | "DIMENSION_ALIGNED"
            | "DIMENSION_ANG_3PT"
            | "DIMENSION_ANG_2LN"
            | "DIMENSION_RADIUS"
            | "DIMENSION_DIAMETER"
            | "POINT"
            | "3DFACE"
            | "SOLID"
            | "TRACE"
            | "VIEWPORT"
            | "ELLIPSE"
            | "SPLINE"
            | "HELIX"
            | "RAY"
            | "XLINE"
            | "MTEXT"
            | "LEADER"
            | "TOLERANCE"
            | "MLINE"
            | "LWPOLYLINE"
            | "HATCH"
            | "IMAGE"
            | "WIPEOUT"
            | "SHAPE"
            | "OLE2FRAME"
    )
}

/// Read the fields and handles of an entity (a kind [`is_read`] accepts).
pub(crate) fn read(kind: &str, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Entity> {
    Ok(match kind {
        "LINE" => {
            let z_zero = f.bit()?;
            let sx = f.rd()?;
            let ex = f.dd(sx)?;
            let sy = f.rd()?;
            let ey = f.dd(sy)?;
            let (sz, ez) = if z_zero {
                (0.0, 0.0)
            } else {
                let sz = f.rd()?;
                (sz, f.dd(sz)?)
            };
            Entity::Line { common, start: [sx, sy, sz], end: [ex, ey, ez], thickness: f.bt()?, extrusion: f.be()? }
        }
        "CIRCLE" => Entity::Circle { common, center: f.bd3()?, radius: f.bd()?, thickness: f.bt()?, extrusion: f.be()? },
        "ARC" => Entity::Arc {
            common,
            center: f.bd3()?,
            radius: f.bd()?,
            thickness: f.bt()?,
            extrusion: f.be()?,
            start_angle: f.bd()?,
            end_angle: f.bd()?,
        },
        "POINT" => Entity::Point { common, position: f.bd3()?, thickness: f.bt()?, extrusion: f.be()?, x_axis_angle: f.bd()? },
        "TEXT" => Entity::Text(read_text(f, common, handles)?),
        "ATTDEF" => Entity::AttDef(read_attribute(f, common, handles, true)?),
        "INSERT" => Entity::Insert(read_insert(f, common, handles, false)?),
        "MINSERT" => Entity::Insert(read_insert(f, common, handles, true)?),
        "LWPOLYLINE" => Entity::LwPolyline(read_lwpolyline(f, common)?),
        "MTEXT" => Entity::MText(read_mtext(f, common, handles)?),
        "ELLIPSE" => Entity::Ellipse(Ellipse {
            common,
            center: f.bd3()?,
            major_axis: f.bd3()?,
            extrusion: f.bd3()?,
            ratio: f.bd()?,
            start: f.bd()?,
            end: f.bd()?,
        }),
        "SPLINE" => Entity::Spline(read_spline(f, common)?),
        "HELIX" => Entity::Helix(read_helix(f, common)?),
        "POLYLINE_2D" => Entity::Polyline2d(Polyline2d {
            common,
            flags: f.bs()?,
            curve_type: f.bs()?,
            start_width: f.bd()?,
            end_width: f.bd()?,
            thickness: f.bt()?,
            elevation: f.bd()?,
            extrusion: f.be()?,
            vertices: Vec::new(),
            chain: read_chain(f, handles)?,
        }),
        "POLYLINE_3D" => Entity::Polyline3d(Polyline3d {
            common,
            spline_type: f.rc()? & 3,
            closed: f.rc()? & 1 != 0,
            vertices: Vec::new(),
            chain: read_chain(f, handles)?,
        }),
        "POLYLINE_PFACE" => {
            // How many vertices and faces follow; the entities themselves say so too.
            f.bs()?;
            f.bs()?;
            Entity::PolyfaceMesh(PolyfaceMesh { common, vertices: Vec::new(), faces: Vec::new(), chain: read_chain(f, handles)? })
        }
        "POLYLINE_MESH" => Entity::PolygonMesh(PolygonMesh {
            common,
            flags: f.bs()?,
            curve_type: f.bs()?,
            size: [f.bs()?, f.bs()?],
            density: [f.bs()?, f.bs()?],
            vertices: Vec::new(),
            chain: read_chain(f, handles)?,
        }),
        "SOLID" | "TRACE" => Entity::Solid(Solid {
            common,
            trace: kind == "TRACE",
            thickness: f.bt()?,
            elevation: f.bd()?,
            corners: [f.rd2()?, f.rd2()?, f.rd2()?, f.rd2()?],
            extrusion: f.be()?,
        }),
        "3DFACE" => {
            let no_flags = f.bit()?;
            let z_zero = f.bit()?;
            let a = [f.rd()?, f.rd()?, if z_zero { 0.0 } else { f.rd()? }];
            let b = f.dd3(a)?;
            let c = f.dd3(b)?;
            let d = f.dd3(c)?;
            Entity::Face3d { common, corners: [a, b, c, d], hidden_edges: if no_flags { 0 } else { f.bs()? } }
        }
        "RAY" => Entity::Ray { common, base: f.bd3()?, direction: f.bd3()? },
        "XLINE" => Entity::XLine { common, base: f.bd3()?, direction: f.bd3()? },
        "HATCH" => Entity::Hatch(read_hatch(f, common, handles)?),
        "LEADER" => Entity::Leader(read_leader(f, common, handles)?),
        "TOLERANCE" => Entity::Tolerance(Tolerance {
            common,
            insertion: f.bd3()?,
            x_direction: f.bd3()?,
            extrusion: f.bd3()?,
            value: f.string()?,
            style: handles.optional(),
        }),
        "MLINE" => Entity::MLine(read_mline(f, common, handles)?),
        "VIEWPORT" => Entity::Viewport(read_viewport(f, common, handles)?),
        "IMAGE" | "WIPEOUT" => Entity::Image(read_image(f, common, handles, kind == "WIPEOUT")?),
        "SHAPE" => Entity::Shape(Shape {
            common,
            insertion: f.bd3()?,
            scale: f.bd()?,
            rotation: f.bd()?,
            width: f.bd()?,
            oblique: f.bd()?,
            thickness: f.bd()?,
            number: f.bs()?,
            extrusion: f.bd3()?,
            style: handles.optional(),
        }),
        "OLE2FRAME" => {
            let (kind, mode, data, quality) = ole_object(f)?;
            Entity::Ole2Frame(Ole2Frame { common, kind, mode, data, quality })
        }
        _ => Entity::Dimension(read_dimension(kind, f, common, handles)?),
    })
}

/// The own data of an OLE2FRAME (specification, 20.4.88, which calls groups 71 and 72 the flags
/// and the mode): those two, the object and the quality. The size is checked against what is left
/// before the object is allocated.
fn ole_object(f: &mut Bits<'_>) -> Result<(u16, u16, Vec<u8>, u8)> {
    let (kind, mode) = (f.bs()?, f.bs()?);
    let size = usize::try_from(f.bl()?).map_err(|_| Error::TooLarge("OLE object"))?;
    let data = f.bytes(size)?;
    Ok((kind, mode, data, f.rc()?))
}

/// The handles of the entities that belong to this one: the first and last or, from 2004 on, all
/// of them after their count.
fn read_chain(f: &mut Bits<'_>, handles: &mut Handles<'_>) -> Result<Chain> {
    if f.since(Version::R2004) {
        let n = f.bl()? as usize;
        return Ok(Chain::List(handles.list(n)?.into_iter().flatten().collect()));
    }
    Ok(Chain::Links { first: handles.optional(), last: handles.optional() })
}

/// TEXT: flags say which fields are present, the rest take their defaults.
fn read_text(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Text> {
    let flags = f.rc()?;
    let elevation = if flags & 0x01 == 0 { f.rd()? } else { 0.0 };
    let [ix, iy] = f.rd2()?;
    let alignment = if flags & 0x02 == 0 { Some([f.dd(ix)?, f.dd(iy)?]) } else { None };
    Ok(Text {
        common,
        insertion: [ix, iy, elevation],
        alignment,
        extrusion: f.be()?,
        thickness: f.bt()?,
        oblique: if flags & 0x04 == 0 { f.rd()? } else { 0.0 },
        rotation: if flags & 0x08 == 0 { f.rd()? } else { 0.0 },
        height: f.rd()?,
        width_factor: if flags & 0x10 == 0 { f.rd()? } else { 1.0 },
        value: f.string()?,
        generation: if flags & 0x20 == 0 { f.bs()? } else { 0 },
        horizontal: if flags & 0x40 == 0 { f.bs()? } else { 0 },
        vertical: if flags & 0x80 == 0 { f.bs()? } else { 0 },
        style: handles.optional(),
    })
}

fn read_attribute(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>, definition: bool) -> Result<Attribute> {
    let text = read_text(f, common, handles)?;
    if f.since(Version::R2010) {
        f.rc()?; // class version
    }
    let mut multiline = None;
    if f.since(Version::R2018) && matches!(f.rc()?, 2 | 4) {
        // A whole MTEXT, without what every object starts with.
        let (common, _) = crate::object::read_common_from_mode(f, handles, Vec::new())?;
        multiline = Some(Box::new(read_mtext(f, common, handles)?));
        let n = usize::from(f.bs()?);
        if n > 0 {
            f.skip_bytes(n)?; // its annotation data
            handles.next()?;
            f.bs()?;
        }
    }
    Ok(Attribute {
        text,
        tag: f.string()?,
        field_length: f.bs()?,
        flags: f.rc()?,
        locked: f.since(Version::R2007) && f.bit()?,
        prompt: if definition {
            if f.since(Version::R2010) {
                f.rc()?; // class version
            }
            f.string()?
        } else {
            String::new()
        },
        multiline,
    })
}

fn read_insert(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>, array: bool) -> Result<Insert> {
    let position = f.bd3()?;
    let scale = match f.bb()? {
        0 => {
            let x = f.rd()?;
            [x, f.dd(x)?, f.dd(x)?]
        }
        1 => [1.0, f.dd(1.0)?, f.dd(1.0)?],
        2 => [f.rd()?; 3],
        _ => [1.0; 3],
    };
    let rotation = f.bd()?;
    // Unlike most entities', in full: no flag bit for the default.
    let extrusion = f.bd3()?;
    let has_attributes = f.bit()?;
    let owned = if has_attributes && f.since(Version::R2004) { f.bl()? as usize } else { 0 };
    let array = if array { Some(InsertArray { columns: f.bs()?, rows: f.bs()?, column_spacing: f.bd()?, row_spacing: f.bd()? }) } else { None };
    let block = handles.optional();
    let chain = if has_attributes && !f.since(Version::R2004) {
        Chain::Links { first: handles.optional(), last: handles.optional() }
    } else {
        Chain::List(handles.list(owned)?.into_iter().flatten().collect())
    };
    Ok(Insert { common, position, scale, rotation, extrusion, block, has_attributes, attributes: Vec::new(), array, chain })
}

fn read_lwpolyline(f: &mut Bits<'_>, common: Common) -> Result<LwPolyline> {
    let flag = f.bs()?;
    let constant_width = if flag & 4 != 0 { f.bd()? } else { 0.0 };
    let elevation = if flag & 8 != 0 { f.bd()? } else { 0.0 };
    let thickness = if flag & 2 != 0 { f.bd()? } else { 0.0 };
    let extrusion = if flag & 1 != 0 { f.bd3()? } else { [0.0, 0.0, 1.0] };
    const WHAT: &str = "polyline vertex count";
    let points = f.bl()?;
    let bulges = if flag & 16 != 0 { f.bl()? } else { 0 };
    let numbers = if flag & 1024 != 0 && f.since(Version::R2010) { f.bl()? } else { 0 };
    let widths = if flag & 32 != 0 { f.bl()? } else { 0 };
    // Every vertex takes at least two bits, so a count above the bits left is a lie.
    let (points, bulges, widths) = (f.count(points, 2, WHAT)?, f.count(bulges, 2, WHAT)?, f.count(widths, 2, WHAT)?);
    let mut last: Option<[f64; 2]> = None;
    let mut vertices = f.list(points, |f| {
        let point = match last {
            Some([x, y]) => [f.dd(x)?, f.dd(y)?],
            None => f.rd2()?,
        };
        last = Some(point);
        Ok(LwVertex { point, bulge: 0.0, start_width: constant_width, end_width: constant_width })
    })?;
    for i in 0..bulges {
        let b = f.bd()?;
        if let Some(v) = vertices.get_mut(i) {
            v.bulge = b;
        }
    }
    for _ in 0..f.count(numbers, 2, WHAT)? {
        f.bl()?; // the vertex's number
    }
    for i in 0..widths {
        let [s, e] = f.bd2()?;
        if let Some(v) = vertices.get_mut(i) {
            (v.start_width, v.end_width) = (s, e);
        }
    }
    Ok(LwPolyline {
        common,
        closed: flag & 512 != 0,
        continuous_linetype: flag & 256 != 0,
        constant_width,
        elevation,
        thickness,
        extrusion,
        vertices,
    })
}

fn read_mtext(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<MText> {
    let (insertion, extrusion, x_axis) = (f.bd3()?, f.bd3()?, f.bd3()?);
    let width = f.bd()?;
    let rect_height = if f.since(Version::R2007) { f.bd()? } else { 0.0 };
    let height = f.bd()?;
    let (attachment, direction) = (f.bs()?, f.bs()?);
    let drawn = f.bd2()?;
    let value = f.string()?;
    let style = handles.optional();
    let (spacing_style, spacing_factor) = (f.bs()?, f.bd()?);
    let mut text = MText {
        common,
        insertion,
        extrusion,
        x_axis,
        width,
        height,
        attachment,
        direction,
        value,
        spacing_style,
        spacing_factor,
        style,
        rect_height,
        drawn,
        background: None,
        columns: None,
        annotative: false,
    };
    f.bit()?;
    if f.since(Version::R2004) {
        let flags = f.bl()?;
        if flags & 1 != 0 || (flags & 0x10 != 0 && f.since(Version::R2018)) {
            text.background = Some(Background { flags, scale: f.bd()?, color: f.cmc()?, transparency: f.bl()? });
        }
    }
    if f.since(Version::R2018) {
        text.annotative = !f.bit()?;
        if !text.annotative {
            f.bs()?; // class version
            f.bit()?;
            handles.next()?; // the application of its old extended data
            f.bl()?; // what comes above, once more
            f.bd3()?;
            f.bd3()?;
            f.bd2()?;
            f.bd2()?;
            let kind = f.bs()?;
            if kind != 0 {
                text.columns = Some(read_columns(f, kind)?);
            }
        }
    }
    Ok(text)
}

fn read_columns(f: &mut Bits<'_>, kind: u16) -> Result<Columns> {
    let mut c = Columns { kind, count: f.bl()?, width: f.bd()?, gutter: f.bd()?, auto_height: f.bit()?, reversed: f.bit()?, heights: Vec::new() };
    if !c.auto_height && kind == 2 {
        let n = f.count(c.count, 2, "text column count")?;
        c.heights = f.list(n, Bits::bd)?;
    }
    Ok(c)
}

fn read_spline(f: &mut Bits<'_>, common: Common) -> Result<Spline> {
    let mut scenario = f.bl()?;
    let (mut knot_parametrization, mut fit_closed) = (0, false);
    if f.since(Version::R2013) {
        // Fit points are used when the first of these flags says so, whatever the scenario.
        let flags = f.bl()?;
        knot_parametrization = f.bl()?;
        fit_closed = flags & 4 != 0;
        if flags & 1 != 0 {
            scenario = 2;
        }
    }
    let mut s = Spline {
        common,
        degree: f.bl()?,
        rational: false,
        closed: false,
        periodic: false,
        knot_tolerance: 0.0,
        control_tolerance: 0.0,
        fit_tolerance: 0.0,
        knots: Vec::new(),
        control: Vec::new(),
        weights: Vec::new(),
        fit: Vec::new(),
        fit_tangents: None,
        knot_parametrization,
    };
    match scenario {
        1 => {
            (s.rational, s.closed, s.periodic) = (f.bit()?, f.bit()?, f.bit()?);
            (s.knot_tolerance, s.control_tolerance) = (f.bd()?, f.bd()?);
            let (knots, control) = (f.bl()?, f.bl()?);
            let weighted = f.bit()?;
            let knots = f.count(knots, 2, "spline knot count")?;
            s.knots = f.list(knots, Bits::bd)?;
            let control = f.count(control, 6, "spline control point count")?;
            let points = f.list(control, |f| Ok((f.bd3()?, if weighted { f.bd()? } else { 1.0 })))?;
            if weighted {
                s.weights = points.iter().map(|p| p.1).collect();
            }
            s.control = points.into_iter().map(|p| p.0).collect();
        }
        2 => {
            s.closed = fit_closed;
            s.fit_tolerance = f.bd()?;
            s.fit_tangents = Some([f.bd3()?, f.bd3()?]);
            let n = f.bl()?;
            let n = f.count(n, 6, "spline fit point count")?;
            s.fit = f.list(n, Bits::bd3)?;
        }
        _ => return Err(Error::Invalid("spline scenario")),
    }
    Ok(s)
}

fn read_helix(f: &mut Bits<'_>, common: Common) -> Result<Helix> {
    let spline = read_spline(f, common)?;
    f.bl()?; // the release that made it
    f.bl()?;
    Ok(Helix {
        spline,
        base: f.bd3()?,
        start: f.bd3()?,
        axis: f.bd3()?,
        radius: f.bd()?,
        turns: f.bd()?,
        turn_height: f.bd()?,
        ccw: f.bit()?,
        constraint: f.rc()?,
    })
}

/// A hatch's gradient, which the file has a place for even when there is none.
fn read_gradient(f: &mut Bits<'_>) -> Result<Option<Gradient>> {
    let there = f.bl()? != 0;
    f.bl()?;
    let (angle, shift) = (f.bd()?, f.bd()?);
    let single = f.bl()? != 0;
    let tint = f.bd()?;
    let n = f.bl()?;
    let n = f.count(n, 14, "gradient colour count")?;
    let colors = f.list(n, |f| Ok((f.bd()?, f.cmc()?)))?;
    let name = f.string()?;
    Ok(there.then_some(Gradient { name, angle, shift, single, tint, colors }))
}

fn read_hatch(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Hatch> {
    let gradient = if f.since(Version::R2004) { read_gradient(f)? } else { None };
    let elevation = f.bd()?;
    let extrusion = f.bd3()?;
    let pattern = f.string()?;
    let (solid, associative) = (f.bit()?, f.bit()?);
    let n = f.bl()?;
    let n = f.count(n, 6, "hatch path count")?;
    let paths = f.list(n, |f| {
        let flags = f.bl()?;
        let shape = if flags & 2 != 0 {
            let (has_bulges, closed) = (f.bit()?, f.bit()?);
            let n = f.bl()?;
            let n = f.count(n, 128, "hatch path point count")?;
            HatchShape::Polyline { closed, has_bulges, points: f.list(n, |f| Ok((f.rd2()?, if has_bulges { f.bd()? } else { 0.0 })))? }
        } else {
            let n = f.bl()?;
            let n = f.count(n, 8, "hatch edge count")?;
            HatchShape::Edges(f.list(n, read_hatch_edge)?)
        };
        Ok((flags, shape, f.bl()? as usize))
    })?;
    let mut out = Vec::with_capacity(paths.len().min(1024));
    for (flags, shape, sources) in paths {
        let sources = handles.list(sources)?.into_iter().flatten().collect();
        out.push(HatchPath { flags, shape, sources });
    }
    let (style, pattern_type) = (f.bs()?, f.bs()?);
    let mut h = Hatch {
        common,
        elevation,
        extrusion,
        pattern,
        solid,
        associative,
        paths: out,
        style,
        pattern_type,
        angle: 0.0,
        scale: 1.0,
        double: false,
        lines: Vec::new(),
        pixel_size: 0.0,
        seeds: Vec::new(),
        gradient,
    };
    if !solid {
        (h.angle, h.scale, h.double) = (f.bd()?, f.bd()?, f.bit()?);
        let n = f.bs()?;
        let n = f.count(n.into(), 12, "hatch pattern line count")?;
        h.lines = f.list(n, |f| {
            let (angle, base, offset) = (f.bd()?, f.bd2()?, f.bd2()?);
            let n = f.bs()?;
            let n = f.count(n.into(), 2, "hatch dash count")?;
            Ok(HatchLine { angle, base, offset, dashes: f.list(n, Bits::bd)? })
        })?;
    }
    if h.paths.iter().any(|p| p.flags & 4 != 0) {
        h.pixel_size = f.bd()?;
    }
    let n = f.bl()?;
    let n = f.count(n, 128, "hatch seed count")?;
    h.seeds = f.list(n, Bits::rd2)?;
    Ok(h)
}

fn read_hatch_edge(f: &mut Bits<'_>) -> Result<HatchEdge> {
    Ok(match f.rc()? {
        1 => HatchEdge::Line { start: f.rd2()?, end: f.rd2()? },
        2 => HatchEdge::Arc { center: f.rd2()?, radius: f.bd()?, start: f.bd()?, end: f.bd()?, ccw: f.bit()? },
        3 => HatchEdge::Ellipse { center: f.rd2()?, major_axis: f.rd2()?, ratio: f.bd()?, start: f.bd()?, end: f.bd()?, ccw: f.bit()? },
        4 => {
            let degree = f.bl()?;
            let (rational, periodic) = (f.bit()?, f.bit()?);
            let (knots, control) = (f.bl()?, f.bl()?);
            let knots = f.count(knots, 2, "hatch spline knot count")?;
            let knots = f.list(knots, Bits::bd)?;
            let control = f.count(control, 128, "hatch spline control point count")?;
            let control = f.list(control, |f| Ok((f.rd2()?, if rational { f.bd()? } else { 1.0 })))?;
            let (mut fit, mut fit_tangents) = (Vec::new(), None);
            if f.since(Version::R2010) {
                let n = f.bl()?;
                let n = f.count(n, 128, "hatch spline fit point count")?;
                if n > 0 {
                    fit = f.list(n, Bits::rd2)?;
                    fit_tangents = Some([f.rd2()?, f.rd2()?]);
                }
            }
            HatchEdge::Spline { degree, rational, periodic, knots, control, fit, fit_tangents }
        }
        _ => return Err(Error::Invalid("hatch edge type")),
    })
}

fn read_dimension(kind: &str, f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Dimension> {
    if f.since(Version::R2010) {
        f.rc()?; // class version
    }
    let extrusion = f.bd3()?;
    let [tx, ty] = f.rd2()?;
    let elevation = f.bd()?;
    let flags = f.rc()?;
    let text = f.string()?;
    let (text_rotation, horizontal_direction) = (f.bd()?, f.bd()?);
    // The scale and rotation of the block that draws it, which DXF leaves out.
    f.bd3()?;
    f.bd()?;
    let (attachment, spacing_style, spacing_factor) = (f.bs()?, f.bs()?, f.bd()?);
    let measurement = f.bd()?;
    if f.since(Version::R2007) {
        f.bits(3)?; // one unknown, then which arrows are flipped
    }
    let [ix, iy] = f.rd2()?;
    let zero = [0.0; 3];
    let mut d = Dimension {
        common,
        kind: DimensionKind::Angular,
        definition: zero,
        text_middle: [tx, ty, elevation],
        insertion: [ix, iy, elevation],
        point13: zero,
        point14: zero,
        point15: zero,
        point16: zero,
        extrusion,
        // The bit says the text is where it would be by itself.
        user_text_position: flags & 1 == 0,
        text,
        text_rotation,
        horizontal_direction,
        attachment,
        spacing_style,
        spacing_factor,
        measurement,
        style: None,
        block: None,
    };
    match kind {
        "DIMENSION_ORDINATE" => {
            (d.definition, d.point13, d.point14) = (f.bd3()?, f.bd3()?, f.bd3()?);
            d.kind = DimensionKind::Ordinate { x_type: f.rc()? & 1 != 0 };
        }
        "DIMENSION_LINEAR" => {
            (d.point13, d.point14, d.definition) = (f.bd3()?, f.bd3()?, f.bd3()?);
            let oblique = f.bd()?;
            d.kind = DimensionKind::Linear { rotation: f.bd()?, oblique };
        }
        "DIMENSION_ALIGNED" => {
            (d.point13, d.point14, d.definition) = (f.bd3()?, f.bd3()?, f.bd3()?);
            d.kind = DimensionKind::Aligned { oblique: f.bd()? };
        }
        "DIMENSION_ANG_3PT" => {
            (d.definition, d.point13, d.point14, d.point15) = (f.bd3()?, f.bd3()?, f.bd3()?, f.bd3()?);
            d.kind = DimensionKind::Angular3Point;
        }
        "DIMENSION_ANG_2LN" => {
            let [x, y] = f.rd2()?;
            d.point16 = [x, y, elevation];
            (d.point13, d.point14, d.point15, d.definition) = (f.bd3()?, f.bd3()?, f.bd3()?, f.bd3()?);
        }
        "DIMENSION_RADIUS" => {
            (d.definition, d.point15) = (f.bd3()?, f.bd3()?);
            d.kind = DimensionKind::Radius { leader: f.bd()? };
        }
        "DIMENSION_DIAMETER" => {
            (d.point15, d.definition) = (f.bd3()?, f.bd3()?);
            d.kind = DimensionKind::Diameter { leader: f.bd()? };
        }
        _ => return Err(Error::Invalid("dimension kind")),
    }
    (d.style, d.block) = (handles.optional(), handles.optional());
    Ok(d)
}

fn read_leader(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Leader> {
    f.bit()?;
    let annotation_type = f.bs()?;
    let spline = f.bs()? != 0;
    let n = f.bl()?;
    let n = f.count(n, 6, "leader vertex count")?;
    let vertices = f.list(n, Bits::bd3)?;
    // The end of the leader projected on the annotation's plane.
    f.bd3()?;
    let (extrusion, x_direction, block_offset, annotation_offset) = (f.bd3()?, f.bd3()?, f.bd3()?, f.bd3()?);
    // Whatever the specification says, files leave the size of the annotation out since 2010.
    let [box_height, box_width] = if f.since(Version::R2010) { [0.0; 2] } else { f.bd2()? };
    Ok(Leader {
        common,
        annotation_type,
        spline,
        vertices,
        extrusion,
        x_direction,
        block_offset,
        annotation_offset,
        box_height,
        box_width,
        hook_on_x: f.bit()?,
        arrowhead: f.bit()?,
        annotation: handles.optional(),
        style: handles.optional(),
    })
}

fn read_mline(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<MLine> {
    let (scale, justification, base, extrusion) = (f.bd()?, f.rc()?, f.bd3()?, f.bd3()?);
    let (flags, lines) = (f.bs()?, f.rc()?);
    let n = f.bs()?;
    let n = f.count(n.into(), 18, "multiline vertex count")?;
    let parameters = |f: &mut Bits<'_>| {
        let n = f.bs()?;
        let n = f.count(n.into(), 2, "multiline parameter count")?;
        f.list(n, Bits::bd)
    };
    let vertices = f.list(n, |f| {
        Ok(MLineVertex {
            point: f.bd3()?,
            direction: f.bd3()?,
            miter: f.bd3()?,
            parameters: f.list(usize::from(lines), |f| Ok([parameters(f)?, parameters(f)?]))?,
        })
    })?;
    Ok(MLine { common, scale, justification, base, extrusion, flags, lines, vertices, style: handles.optional() })
}

fn read_viewport(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>) -> Result<Viewport> {
    let mut v = Viewport {
        common,
        center: f.bd3()?,
        width: f.bd()?,
        height: f.bd()?,
        target: f.bd3()?,
        direction: f.bd3()?,
        twist: f.bd()?,
        view_height: f.bd()?,
        lens: f.bd()?,
        clip_planes: f.bd2()?,
        snap_angle: f.bd()?,
        view_center: f.rd2()?,
        snap_base: f.rd2()?,
        snap_spacing: f.rd2()?,
        grid_spacing: f.rd2()?,
        circle_zoom: f.bs()?,
        status: 0,
        style_sheet: String::new(),
        render_mode: 0,
        frozen_layers: Vec::new(),
        clip_boundary: None,
    };
    if f.since(Version::R2007) {
        f.bs()?; // minor grid lines to a major one
    }
    let frozen = f.bl()? as usize;
    (v.status, v.style_sheet, v.render_mode) = (f.bl()?, f.string()?, f.rc()?);
    v.frozen_layers = handles.list(frozen)?.into_iter().flatten().collect();
    v.clip_boundary = handles.optional();
    Ok(v)
}

fn read_image(f: &mut Bits<'_>, common: Common, handles: &mut Handles<'_>, wipeout: bool) -> Result<Image> {
    f.bl()?; // class version
    let (insertion, u, v, size) = (f.bd3()?, f.bd3()?, f.bd3()?, f.rd2()?);
    let (display, clipping) = (f.bs()?, f.bit()?);
    let adjust = [f.rc()?, f.rc()?, f.rc()?];
    let clip_inside = f.since(Version::R2010) && f.bit()?;
    let rectangular = f.bs()? == 1;
    let n = if rectangular { 2 } else { f.bl()? };
    let n = f.count(n, 128, "image boundary point count")?;
    let boundary = f.list(n, Bits::rd2)?;
    Ok(Image {
        common,
        wipeout,
        insertion,
        u,
        v,
        size,
        display,
        clipping,
        adjust,
        rectangular,
        boundary,
        clip_inside,
        definition: handles.optional(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ole_object_longer_than_its_record_is_refused() {
        // Two bit shorts of 2 and 0, a bit long of 0x7FFF_FFFF, and no bytes to go with it.
        let mut bits = Vec::new();
        let mut push = |value: u64, n: u32| bits.extend((0..n).rev().map(|i| value >> i & 1 == 1));
        push(0b00, 2);
        push(2, 8);
        push(0, 8);
        push(0b10, 2);
        push(0b00, 2);
        for byte in 0x7FFF_FFFFu32.to_le_bytes() {
            push(u64::from(byte), 8);
        }
        let data: Vec<u8> = bits.chunks(8).map(|c| (0..8).fold(0, |b, i| b << 1 | u8::from(c.get(i) == Some(&true)))).collect();
        let mut f = Bits::new(&data);
        assert_eq!(ole_object(&mut f), Err(Error::Truncated("some bytes")));
    }
}
