//! Forja draws its icons from Nodalia Design's icon set ([`nodalia_theme::icons`]), so a
//! concept has the same icon in every Nodalia app. The interface (files, edit, view, navigation,
//! the status bar, layer states) uses the suite's system icons; the CAD tools use the drafting
//! ones, or the regular, thinner stroke with the geometry a tool creates in the accent colour.

use egui::{Color32, Painter, Rect};
use nodalia_theme::icons::{self as ndl, Style};

use crate::icons::Icon;

/// How an icon is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An interface icon: the suite's system drawing.
    Interface,
    /// A CAD tool: NDL's regular stroke, the created geometry in the accent.
    Cad,
}

/// The NDL icon that draws `icon`, and how.
pub fn name(icon: Icon) -> (&'static str, Kind) {
    use Icon::*;
    let interface = match icon {
        // Drawn by its own drafting icon; this is only what stands in for it.
        Drafting(_) => "document",
        New => "new",
        Open => "open",
        Save => "save",
        Undo => "undo",
        Redo => "redo",
        Plot => "print",
        Import => "import",
        Attach => "attach",
        Share => "share",
        Pan => "pan",
        Orbit => "orbit",
        ZoomExtents | ZoomFit => "fit",
        ViewportMax => "fullscreen",
        ViewportMin => "fullscreen-exit",
        Help => "help",
        Table => "table",
        Copy => "copy",
        Rotate => "rotate",
        Erase => "delete",
        Gear => "settings",
        ChevronDown => "chevron-down",
        ChevronUp => "chevron-up",
        ChevronLeft => "chevron-left",
        ChevronRight => "chevron-right",
        Plus => "plus",
        Close => "close",
        Search => "search",
        Menu => "menu",
        ZoomIn => "zoom",
        ZoomOut => "zoom-out",
        SaveAs => "save-as",
        Publish => "publish",
        PageSetup => "page-setup",
        Preview => "preview",
        Export => "export",
        ZoomWindow => "zoom-window",
        Properties => "properties",
        Layers => "layers",
        Blocks => "blocks",
        Measure => "measure",
        List => "list",
        Area => "area",
        Distance => "distance",
        // The drawing aids of the status bar and the states of a layer or a viewport.
        Bulb => "bulb",
        BulbOff => "bulb-off",
        Snowflake => "snowflake",
        Grid => "grid",
        Snap => "snap",
        Ortho => "ortho",
        Polar => "polar",
        Osnap => "osnap",
        OTrack => "o-track",
        Lineweight => "lineweight",
        Transparency => "transparency",
        Isodraft => "isodraft",
        DynInput => "dyn-input",
        QuickProps => "quick-props",
        Annotation => "annotation",
        Workspace => "workspace",
        Switcher => "switcher",
        Lock => "lock",
        Unlock => "unlock",
        Sun => "sun",
        _ => "",
    };
    if !interface.is_empty() {
        return (interface, Kind::Interface);
    }
    let cad = match icon {
        Line => "line",
        Polyline => "polyline",
        Circle => "circle",
        Arc => "arc",
        Rectangle => "rectangle",
        Polygon => "cad-polygon",
        Ellipse => "ellipse",
        Spline => "spline",
        Point => "point",
        XLine => "x-line",
        Ray => "ray",
        Donut => "donut",
        RevCloud => "rev-cloud",
        Hatch => "hatch",
        Gradient => "cad-gradient",
        Boundary => "closed-boundary",
        Region => "region",
        Wipeout => "wipeout",
        Text => "cad-text",
        MText => "m-text",
        Move => "move",
        Scale => "scale",
        Mirror => "flip",
        Offset => "offset",
        Trim => "trim",
        Extend => "extend",
        Fillet => "fillet",
        Chamfer => "cad-chamfer",
        Explode => "explode",
        Stretch => "stretch",
        ArrayRect => "cad-pattern",
        ArrayPolar => "array-polar",
        Break => "break",
        Join => "join",
        Lengthen => "lengthen",
        MatchProp => "match-prop",
        DimLinear => "dimension",
        DimAligned => "dim-aligned",
        DimRadius => "radius",
        DimDiameter => "dim-diameter",
        DimAngular => "cad-angle",
        DimArc => "dim-arc",
        DimOrdinate => "dim-ordinate",
        DimBaseline => "dim-baseline",
        DimContinue => "dim-continue",
        QDim => "q-dim",
        MLeader => "m-leader",
        AddLeader => "add-leader",
        RemoveLeader => "remove-leader",
        AlignLeaders => "align-leaders",
        BlockCreate => "block-create",
        Insert => "insert",
        BlockEdit => "block-edit",
        AttDef => "att-def",
        LayerProps => "layer-props",
        LayerOff => "layer-off",
        LayerIso => "layer-iso",
        LayerFreeze => "layer-freeze",
        LayerLock => "layer-lock",
        LayerMatch => "layer-match",
        MakeCurrent => "make-current",
        LayerPrev => "layer-prev",
        Constraint => "constraint",
        Coincident => "coincident",
        Parallel => "parallel",
        Perpendicular => "perpendicular",
        Horizontal => "horizontal",
        Vertical => "vertical",
        Tangent => "tangent",
        Concentric => "concentric",
        Equal => "equal",
        Fix => "fix",
        Collinear => "collinear",
        Smooth => "smooth",
        Symmetric => "symmetric",
        DelConstraint => "del-constraint",
        Parameters => "parameters",
        PickAdd => "pick-add",
        SelectObjects => "select-objects",
        QuickSelect => "quick-select",
        MoveTop => "move-top",
        MoveUp => "move-up",
        MoveDown => "move-down",
        MoveBottom => "move-bottom",
        TextStyle => "text-style",
        DimStyle => "dim-style",
        // The 3D modelling tools: drawn in volume wherever there is room (`volumetric_name`),
        // with the nearest flat icon as the small fallback.
        Box => "cube",
        Cylinder => "cylinder",
        Cone => "triangle",
        Sphere => "sphere",
        Torus => "donut",
        Pyramid => "triangle",
        Extrude => "extrude",
        Revolve => "revolve",
        Sweep => "spline",
        Loft => "blend",
        Union => "union",
        Subtract => "subtract",
        Intersect => "intersect",
        _ => "",
    };
    (cad, Kind::Cad)
}

/// The coloured drafting icon for `icon`, when it is a CAD tool: what the tool makes in Forja's
/// accent, what was there in grey, what is picked in blue. The ribbon, its menus, the Tool Sets and
/// the CAD toolbars of the palettes draw it; interface icons, layer states and the status bar stay
/// flat.
pub fn drafting_name(icon: Icon) -> Option<&'static str> {
    use Icon::*;
    Some(match icon {
        Drafting(name) => name,
        Line => "line",
        Polyline => "polyline",
        Circle => "circle",
        Arc => "arc",
        Rectangle => "rectangle",
        Polygon => "polygon",
        Ellipse => "ellipse",
        Spline => "spline",
        Point => "point",
        XLine => "x-line",
        Ray => "ray",
        Donut => "donut",
        RevCloud => "rev-cloud",
        Hatch => "hatch",
        Gradient => "gradient",
        Boundary => "boundary",
        Region => "region",
        Wipeout => "wipeout",
        Table => "table",
        Text => "text",
        MText => "m-text",
        Search => "find-text",
        TextStyle => "text-style",
        Move => "move",
        Copy => "copy",
        Rotate => "rotate",
        Scale => "scale",
        Mirror => "mirror",
        Offset => "offset",
        Trim => "trim",
        Extend => "extend",
        Fillet => "fillet",
        Chamfer => "chamfer",
        Explode => "explode",
        Erase => "erase",
        Stretch => "stretch",
        ArrayRect => "array",
        ArrayPolar => "array-polar",
        Break => "break",
        Join => "join",
        Lengthen => "lengthen",
        MatchProp => "match-properties",
        DimLinear => "dimension",
        DimAligned => "dim-aligned",
        DimRadius => "dim-radius",
        DimDiameter => "dim-diameter",
        DimAngular => "dim-angular",
        DimArc => "dim-arc",
        DimOrdinate => "dim-ordinate",
        DimBaseline => "dim-baseline",
        DimContinue => "dim-continue",
        QDim => "dim-quick",
        DimStyle => "dim-style",
        MLeader => "leader",
        AddLeader => "leader-add",
        RemoveLeader => "leader-remove",
        AlignLeaders => "leader-align",
        Blocks => "blocks",
        BlockCreate => "block-create",
        Insert => "block-insert",
        BlockEdit => "block-edit",
        AttDef => "attribute-define",
        Layers => "layers",
        LayerProps => "layer-properties",
        LayerOff => "layer-off",
        LayerIso => "layer-isolate",
        LayerFreeze => "layer-freeze",
        LayerLock => "layer-lock",
        Unlock => "layer-unlock",
        LayerMatch => "layer-match",
        MakeCurrent => "layer-current",
        LayerPrev => "layer-previous",
        Constraint => "constraint-auto",
        DelConstraint => "constraint-delete",
        Parameters => "parameters",
        Coincident => "coincident",
        Parallel => "parallel",
        Perpendicular => "perpendicular",
        Horizontal => "horizontal",
        Vertical => "vertical",
        Tangent => "tangent",
        Concentric => "concentric",
        Equal => "equal",
        Fix => "fix",
        Collinear => "collinear",
        Smooth => "smooth",
        Symmetric => "symmetric",
        PickAdd => "select-add",
        SelectObjects => "select-objects",
        QuickSelect => "quick-select",
        Properties => "properties",
        Measure => "measure",
        Distance => "distance",
        Area => "area",
        List => "list",
        _ => return None,
    })
}

/// The name of the icon a ribbon tool draws: the drafting one, or NDL's flat icon for the rest.
pub fn tool_name(icon: Icon) -> &'static str {
    drafting_name(icon).unwrap_or_else(|| name(icon).0)
}

/// Paint the drafting icon of `icon` into `rect` in Forja's colours. False when it has none.
pub fn paint_drafting(p: &Painter, rect: Rect, icon: Icon, dim: bool) -> bool {
    use nodalia_theme::engineering as eng;
    let Some(name) = drafting_name(icon) else {
        return false;
    };
    let look = eng::Look::new(crate::theme::ndl_palette());
    if dim {
        let mut faded = p.clone();
        faded.multiply_opacity(0.4);
        return eng::paint_drafting(&faded, rect, &look, name);
    }
    eng::paint_drafting(p, rect, &look, name)
}

/// The volumetric NDL icon for `icon`, when it has one. Volume is for what is a solid: the 3D
/// modelling tools (primitives, solid operations, booleans). Everything else in Forja is flat
/// and drawn in one family, so a drafting tool never changes style with the size of its button.
pub fn volumetric_name(icon: Icon) -> Option<&'static str> {
    use Icon::*;
    Some(match icon {
        Box => "box",
        Cylinder => "cylinder",
        Cone => "cone",
        Pyramid => "pyramid",
        Sphere => "sphere",
        Torus => "torus",
        Extrude => "extrude",
        Revolve => "revolve",
        Sweep => "sweep",
        Loft => "loft",
        Union => "combine",
        Subtract => "cut",
        Intersect => "intersect",
        _ => return None,
    })
}

/// The icon size from which a 3D modelling tool is drawn in volume.
pub const VOLUMETRIC_FROM: f32 = 18.0;

/// Paint the volumetric icon of `icon` into `rect`, in Forja's light or dark roles and accent.
/// False when there is none.
pub fn paint_volumetric(p: &Painter, rect: Rect, icon: Icon, dim: bool) -> bool {
    use nodalia_theme::icons::volumetric as vol;
    let Some(glyph) = volumetric_name(icon).and_then(vol::get) else {
        return false;
    };
    let t = crate::theme::Tokens::get();
    let dark = (t.panel.r() as u32 * 299 + t.panel.g() as u32 * 587 + t.panel.b() as u32 * 114) / 1000 < 128;
    let base = if dark { vol::Roles::dark() } else { vol::Roles::light() };
    let a = t.accent;
    let mix = |to: u8, k: f32| {
        let m = |c: u8| (c as f32 + (to as f32 - c as f32) * k).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgb(m(a.r()), m(a.g()), m(a.b()))
    };
    let roles = base.with_accent(mix(255, 0.62), mix(255, 0.1), mix(0, 0.38));
    if dim {
        let mut faded = p.clone();
        faded.multiply_opacity(0.4);
        return vol::paint(&faded, rect, glyph, &roles);
    }
    vol::paint(p, rect, glyph, &roles)
}

/// Paint `icon` into the square `rect`: a CAD icon in `ink` with its accented parts in `accent`, an
/// interface one as the system draws it, its node in `accent` (all `ink` when `accent` is the same colour). False when NDL has no such icon (nothing is painted).
pub fn paint(p: &Painter, rect: Rect, icon: Icon, ink: Color32, accent: Color32) -> bool {
    let (_, kind) = name(icon);
    paint_kind(p, rect, icon, kind, ink, accent)
}

/// [`paint`] in an explicit `kind`: the Tool Sets draw every tool in the CAD style, whichever
/// family the icon belongs to in the toolbars.
pub fn paint_kind(p: &Painter, rect: Rect, icon: Icon, kind: Kind, ink: Color32, accent: Color32) -> bool {
    let (name, _) = name(icon);
    let Some(def) = ndl::get(name) else {
        return false;
    };
    match kind {
        Kind::Interface => ndl::suite::paint_tool(p, rect, def, ink, accent),
        Kind::Cad => {
            let style = Style { ink, accent: Some(accent), bold: false, stroke: Some(cad_stroke(rect.width())) };
            ndl::paint(p, rect, def, style)
        }
    }
}

/// The stroke of a CAD tool icon `size` points wide: fine at every size (1–1.4 pt). NDL's regular
/// stroke grows with the icon, so the 28–32 pt Tool Sets buttons drew at 2 pt and more, which
/// reads as bold and clogs the geometry.
fn cad_stroke(size: f32) -> f32 {
    (size * 1.25 / 24.0).clamp(1.0, 1.4)
}

/// Paint `icon` into `rect` entirely in `color` (window controls, rows of a card).
pub fn paint_ink(p: &Painter, rect: Rect, icon: Icon, color: Color32) -> bool {
    paint(p, rect, icon, color, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_volumetric_icon_is_in_nodalia_design() {
        for icon in crate::icons::ALL {
            if let Some(n) = volumetric_name(*icon) {
                assert!(nodalia_theme::icons::volumetric::get(n).is_some(), "{n} is not a volumetric icon");
            }
        }
    }

    #[test]
    fn every_drafting_icon_is_in_nodalia_design() {
        for icon in crate::icons::ALL {
            if let Some(n) = drafting_name(*icon) {
                assert!(nodalia_theme::icons::drafting::get(n).is_some(), "{n} is not a drafting icon");
            }
        }
    }

    #[test]
    fn every_tool_of_the_drafting_tool_sets_is_drawn_in_colour() {
        for (group, large, small) in crate::palettes::DRAFTING {
            for tool in large.iter().chain(*small) {
                assert!(drafting_name(tool.0).is_some(), "{group}: {} has no drafting icon", tool.1);
            }
        }
        // The interface keeps its own icons.
        for icon in [Icon::Save, Icon::Pan, Icon::Gear, Icon::Ortho, Icon::Bulb] {
            assert_eq!(drafting_name(icon), None, "{icon:?}");
        }
    }

    #[test]
    fn every_icon_forja_shows_is_in_nodalia_design() {
        for icon in crate::icons::ALL {
            let (n, _) = name(*icon);
            assert!(ndl::get(n).is_some(), "{icon:?} -> {n:?}");
        }
    }

    #[test]
    fn cad_tools_are_thin_and_two_tone_and_the_interface_draws_system_icons() {
        assert_eq!(name(Icon::Trim), ("trim", Kind::Cad));
        assert_eq!(name(Icon::Line), ("line", Kind::Cad));
        for (icon, drawn) in [(Icon::Save, "save"), (Icon::Osnap, "osnap"), (Icon::Snowflake, "snowflake"), (Icon::Lock, "lock")] {
            assert_eq!(name(icon), (drawn, Kind::Interface));
        }
        assert!(ndl::get("trim").is_some_and(|d| !d.accent.is_empty()));
        // The large Tool Sets buttons stay fine, unlike NDL's regular 1.75 stroke on the 24 grid.
        assert_eq!(cad_stroke(32.0), 1.4);
        assert!(cad_stroke(32.0) < nodalia_theme::icons::STROKE * 32.0 / 24.0);
        assert_eq!(cad_stroke(12.0), 1.0);
    }
}
