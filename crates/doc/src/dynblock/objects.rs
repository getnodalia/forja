//! The objects of a dynamic block's graph as AutoCAD writes them: parameters, their grips, the
//! expressions that say where a grip sits, and actions. The groups, their order and their values
//! are those of drawings AutoCAD 2025 saved (one of each kind).

use forja_geom::Vec3;

use super::graph::tag;
use super::{ActionKind, Cursor, GripPart, ParameterKind, RawTag, ValueSet, section, sections};
use crate::Handle;

/// Groups being written.
pub(super) struct Out(pub Vec<RawTag>);

impl Out {
    pub fn t(&mut self, code: i32, value: impl Into<String>) -> &mut Self {
        self.0.push(tag(code, value));
        self
    }
    pub fn i(&mut self, code: i32, value: impl ToString) -> &mut Self {
        self.t(code, value.to_string())
    }
    pub fn p(&mut self, code: i32, p: Vec3) -> &mut Self {
        self.i(code, p.x).i(code + 10, p.y).i(code + 20, p.z)
    }
    fn h(&mut self, code: i32, h: Handle) -> &mut Self {
        self.t(code, h.hex())
    }
    /// The groups every member starts with.
    pub fn expression(handle: Handle, graph: Handle, node: i32) -> Out {
        let mut o = Out(Vec::new());
        o.h(5, handle).h(330, graph).t(100, "AcDbEvalExpr").i(90, node).t(98, "33").t(99, "329");
        o
    }
    /// And a member with a name in the Block Editor.
    pub fn element(handle: Handle, graph: Handle, node: i32, name: &str) -> Out {
        let mut o = Out::expression(handle, graph, node);
        o.t(100, "AcDbBlockElement").t(300, name).t(98, "33").t(99, "329").t(1071, "0");
        o
    }
}

/// What a parameter's object holds besides what [`ParameterKind`] models: kept when it changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Extras {
    /// How far its label is from the line between its points (a second one for the vertical
    /// distance of two).
    pub label_offset: [f64; 2],
    /// Where the label of a position or a flip is.
    pub label_at: Vec3,
    /// The descriptions of its value sets.
    pub set_descriptions: [String; 2],
    /// Its other programs' data.
    pub xdata: Vec<RawTag>,
}

impl Extras {
    pub fn read(kind: &ParameterKind, tags: &[RawTag]) -> Extras {
        let xdata = tags.iter().position(|t| t.code == 1001).and_then(|i| tags.get(i..)).unwrap_or_default().to_vec();
        let secs = sections(tags);
        let at = |marker: &str| section(&secs, marker);
        let real = |marker: &str, code: i32| Cursor::new(at(marker)).real(code);
        let text = |marker: &str, code: i32| Cursor::new(at(marker)).string(code);
        let point = |marker: &str, code: i32| Cursor::new(at(marker)).point(code);
        let mut x = Extras { xdata, ..Default::default() };
        match kind {
            ParameterKind::Linear { .. } => {
                x.label_offset[0] = real("AcDbBlockLinearParameter", 140);
                x.set_descriptions[0] = text("AcDbBlockLinearParameter", 307);
            }
            ParameterKind::Rotation { .. } => {
                x.label_offset[0] = real("AcDbBlockRotationParameter", 140);
                x.set_descriptions[0] = text("AcDbBlockRotationParameter", 307);
            }
            ParameterKind::Polar { .. } => {
                x.label_offset[0] = real("AcDbBlockPolarParameter", 140);
                x.set_descriptions = [text("AcDbBlockPolarParameter", 309), text("AcDbBlockPolarParameter", 410)];
            }
            ParameterKind::Xy { .. } => {
                x.label_offset = [real("AcDbBlockXYParameter", 140), real("AcDbBlockXYParameter", 141)];
                x.set_descriptions = [text("AcDbBlockXYParameter", 410), text("AcDbBlockXYParameter", 309)];
            }
            ParameterKind::Flip { .. } => x.label_at = point("AcDbBlockFlipParameter", 1012),
            ParameterKind::Point { .. } => x.label_at = point("AcDbBlockPointParameter", 1011),
            _ => {}
        }
        x
    }

    /// The label at `at`, for a parameter `kind`.
    pub fn labelled(kind: &ParameterKind, at: Vec3) -> Extras {
        let mut x = Extras { label_at: at, ..Default::default() };
        x.label_offset = match kind {
            ParameterKind::Linear { base, end, .. } | ParameterKind::Polar { base, end, .. } => {
                let u = *end - *base;
                let len = u.len();
                let v = at - *base;
                [if len > 1e-12 { (u.x * v.y - u.y * v.x) / len } else { 0.0 }, 0.0]
            }
            ParameterKind::Rotation { base, .. } => [(at - *base).len(), 0.0],
            ParameterKind::Xy { base, end, .. } => [at.y - end.y.min(base.y), at.x - end.x.max(base.x)],
            _ => [0.0; 2],
        };
        if !x.label_offset.iter().all(|v| v.is_finite()) {
            x.label_offset = [0.0; 2];
        }
        x
    }
}

/// The DXF type of parameter `kind`, its subclass marker and the name the Block Editor gives it.
pub(super) fn parameter_names(kind: &ParameterKind) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match kind {
        ParameterKind::Linear { .. } => ("BLOCKLINEARPARAMETER", "AcDbBlockLinearParameter", "Linear"),
        ParameterKind::Polar { .. } => ("BLOCKPOLARPARAMETER", "AcDbBlockPolarParameter", "Polar"),
        ParameterKind::Xy { .. } => ("BLOCKXYPARAMETER", "AcDbBlockXYParameter", "XY"),
        ParameterKind::Rotation { .. } => ("BLOCKROTATIONPARAMETER", "AcDbBlockRotationParameter", "Rotation"),
        ParameterKind::Flip { .. } => ("BLOCKFLIPPARAMETER", "AcDbBlockFlipParameter", "Flip"),
        ParameterKind::Point { .. } => ("BLOCKPOINTPARAMETER", "AcDbBlockPointParameter", "Point"),
        ParameterKind::Visibility { .. } => ("BLOCKVISIBILITYPARAMETER", "AcDbBlockVisibilityParameter", "Visibility State"),
        ParameterKind::Lookup { .. } => ("BLOCKLOOKUPPARAMETER", "AcDbBlockLookupParameter", "Lookup"),
        ParameterKind::Alignment { .. } | ParameterKind::BasePoint { .. } | ParameterKind::Other { .. } => return None,
    })
}

/// A value set: its description, flags, minimum, maximum and increment, then its list.
fn limits(o: &mut Out, description: (i32, &str), flags: i32, codes: [i32; 3], count: i32, v: &ValueSet) {
    o.t(description.0, description.1).i(flags, v.flags);
    for (c, v) in codes.into_iter().zip([v.minimum, v.maximum, v.increment]) {
        o.i(c, v);
    }
    // Only a distance's or an angle's listed values (144) are known from AutoCAD's own files;
    // the others are not given lists (see `author`).
    o.i(count, v.list.len());
    for x in &v.list {
        o.i(144, *x);
    }
}

/// The two-point part of a parameter: its points and which grips move them.
fn two_points(o: &mut Out, kind: &ParameterKind, base: Vec3, end: Vec3, grips: &[i32], midpoint: bool) {
    let g = |i: usize| grips.get(i).copied().unwrap_or(0);
    o.t(100, "AcDbBlock2PtParameter").p(1010, base).p(1011, end).t(170, "4");
    for i in 0..4 {
        o.i(91, g(i));
    }
    // The grips that move the base point's x and y, and the end point's.
    let movers: [Vec<i32>; 4] = match kind {
        ParameterKind::Flip { .. } => Default::default(),
        ParameterKind::Xy { .. } => [vec![g(0), g(2)], vec![g(0), g(3)], vec![g(1), g(3)], vec![g(1), g(2)]],
        _ => [vec![g(0)], vec![g(0)], vec![g(1)], vec![g(1)]],
    };
    for (i, list) in (0..4).zip(movers) {
        let list: Vec<i32> = list.into_iter().filter(|g| *g != 0).collect();
        o.i(171 + i, list.len());
        for g in list {
            o.i(92 + i, g).t(301 + i, if i % 2 == 0 { "DisplacementX" } else { "DisplacementY" });
        }
    }
    o.t(177, if midpoint { "1" } else { "0" });
}

/// The groups of a parameter's object from its own part on: `head` has its handle and name.
/// `lookup` is the node of a lookup's table.
pub(super) fn parameter(mut o: Out, (show, chain): (bool, bool), kind: &ParameterKind, grips: &[i32], x: &Extras, lookup: i32) -> Vec<RawTag> {
    let flag = |b: bool| if b { "1" } else { "0" };
    o.t(100, "AcDbBlockParameter").t(280, flag(show)).t(281, flag(chain));
    let marker = parameter_names(kind).map_or("", |n| n.1);
    match kind {
        ParameterKind::Linear { base, end, from_midpoint, .. } => two_points(&mut o, kind, *base, *end, grips, *from_midpoint),
        ParameterKind::Polar { base, end, .. }
        | ParameterKind::Xy { base, end, .. }
        | ParameterKind::Rotation { base, end, .. }
        | ParameterKind::Flip { base, end, .. } => two_points(&mut o, kind, *base, *end, grips, false),
        ParameterKind::Point { at, .. } | ParameterKind::Visibility { at, .. } | ParameterKind::Lookup { at, .. } => {
            let g = grips.first().copied().unwrap_or(0);
            o.t(100, "AcDbBlock1PtParameter").p(1010, *at).i(93, g);
            let moves = matches!(kind, ParameterKind::Point { .. }) && g != 0;
            for (count, id, name) in [(170, 91, "DisplacementX"), (171, 92, "DisplacementY")] {
                o.t(count, flag(moves));
                if moves {
                    o.i(id, g).t(if id == 91 { 301 } else { 302 }, name);
                }
            }
        }
        _ => {}
    }
    o.t(100, marker);
    let [d0, d1] = &x.set_descriptions;
    match kind {
        ParameterKind::Linear { label, description, values, .. } => {
            o.t(305, label).t(306, description).i(140, x.label_offset[0]);
            limits(&mut o, (307, d0), 96, [141, 142, 143], 175, values);
        }
        ParameterKind::Rotation { label, description, zero, values, .. } => {
            o.t(305, label).t(306, description).p(1011, *zero).i(140, x.label_offset[0]);
            limits(&mut o, (307, d0), 96, [141, 142, 143], 175, values);
        }
        ParameterKind::Polar { label, description, values, angle_label, angles, .. } => {
            o.t(305, label).t(306, description).t(307, angle_label).t(308, "").i(140, x.label_offset[0]);
            limits(&mut o, (309, d0), 96, [141, 142, 143], 175, values);
            limits(&mut o, (410, d1), 97, [145, 146, 147], 176, angles);
        }
        ParameterKind::Xy { x_label, y_label, x_values, y_values, .. } => {
            o.t(305, y_label).t(306, x_label).t(307, "").t(308, "").i(141, x.label_offset[1]).i(140, x.label_offset[0]);
            limits(&mut o, (309, d1), 97, [146, 147, 148], 176, y_values);
            limits(&mut o, (410, d0), 96, [142, 143, 144], 175, x_values);
        }
        ParameterKind::Flip { label, description, states: [no, yes], .. } => {
            o.t(305, label).t(306, description).t(307, no).t(308, yes).p(1012, x.label_at);
            let grip = grips.first().copied().unwrap_or(0);
            o.t(309, if grip == 0 { "" } else { "UpdatedFlip" }).i(96, grip);
        }
        ParameterKind::Point { label, description, .. } => {
            o.t(303, label).t(304, description).p(1011, x.label_at);
        }
        ParameterKind::Lookup { label, description, .. } => {
            o.i(94, lookup).t(303, label).t(304, description);
        }
        ParameterKind::Visibility { label, description, controlled, states, .. } => {
            o.t(281, "1").t(301, label).t(302, description).t(91, "0").i(93, controlled.len());
            controlled.iter().for_each(|h| {
                o.h(331, *h);
            });
            o.i(92, states.len());
            for s in states {
                o.t(303, &s.name).i(94, s.visible.len());
                s.visible.iter().for_each(|h| {
                    o.h(332, *h);
                });
                o.i(95, s.active.len());
                s.active.iter().for_each(|h| {
                    o.h(333, *h);
                });
            }
        }
        _ => {}
    }
    o.0.extend(x.xdata.iter().cloned());
    o.0
}

/// A grip a parameter can have: its place in the parameter's list, its part, name, position, and
/// the two values of the parameter that say where it is.
pub(super) struct GripSlot {
    pub slot: usize,
    pub part: GripPart,
    pub name: &'static str,
    pub at: Vec3,
    pub follows: [&'static str; 2],
}

/// The grips of a parameter `kind` with `count` of them, in the order AutoCAD makes them.
pub(super) fn grip_slots(kind: &ParameterKind, count: usize) -> Vec<GripSlot> {
    let slot = |slot, part, name, at, follows| GripSlot { slot, part, name, at, follows };
    let base_xy = ["UpdatedBaseX", "UpdatedBaseY"];
    let end_xy = ["UpdatedEndX", "UpdatedEndY"];
    let mut all = match kind {
        ParameterKind::Linear { base, end, .. } | ParameterKind::Polar { base, end, .. } => {
            vec![slot(1, GripPart::End, "End Grip", *end, end_xy), slot(0, GripPart::Base, "Base Grip", *base, base_xy)]
        }
        ParameterKind::Xy { base, end, .. } => vec![
            slot(1, GripPart::End, "End Grip", *end, end_xy),
            slot(0, GripPart::Base, "Base Grip", *base, base_xy),
            slot(2, GripPart::BaseXEndY, "BaseX-EndY Grip", Vec3::new(base.x, end.y, base.z), ["UpdatedBaseX", "UpdatedEndY"]),
            slot(3, GripPart::EndXBaseY, "BaseY-EndX Grip", Vec3::new(end.x, base.y, base.z), ["UpdatedEndX", "UpdatedBaseY"]),
        ],
        ParameterKind::Rotation { end, .. } => vec![slot(1, GripPart::End, "Grip", *end, end_xy)],
        ParameterKind::Flip { base, .. } => vec![slot(0, GripPart::At, "Grip", *base, base_xy)],
        ParameterKind::Point { at, .. } | ParameterKind::Visibility { at, .. } | ParameterKind::Lookup { at, .. } => {
            vec![slot(0, GripPart::At, "Grip", *at, ["UpdatedX", "UpdatedY"])]
        }
        _ => Vec::new(),
    };
    all.truncate(count);
    all
}

/// How many grips a parameter `kind` can have.
pub(super) fn grip_counts(kind: &ParameterKind) -> &'static [usize] {
    match kind {
        ParameterKind::Linear { .. } | ParameterKind::Polar { .. } => &[0, 1, 2],
        ParameterKind::Xy { .. } => &[0, 1, 2, 4],
        _ => &[0, 1],
    }
}

/// The type of the grips of parameter `kind` and their subclass marker.
pub(super) fn grip_names(kind: &ParameterKind) -> (&'static str, &'static str) {
    match kind {
        ParameterKind::Linear { .. } => ("BLOCKLINEARGRIP", "AcDbBlockLinearGrip"),
        ParameterKind::Polar { .. } => ("BLOCKPOLARGRIP", "AcDbBlockPolarGrip"),
        ParameterKind::Rotation { .. } => ("BLOCKROTATIONGRIP", "AcDbBlockRotationGrip"),
        ParameterKind::Flip { .. } => ("BLOCKFLIPGRIP", "AcDbBlockFlipGrip"),
        ParameterKind::Visibility { .. } => ("BLOCKVISIBILITYGRIP", "AcDbBlockVisibilityGrip"),
        ParameterKind::Lookup { .. } => ("BLOCKLOOKUPGRIP", "AcDbBlockLookupGrip"),
        // A position's grip is the same as a horizontal and vertical distance's.
        _ => ("BLOCKXYGRIP", "AcDbBlockXYGrip"),
    }
}

/// How many of its values a parameter takes from its grip: a grip that is dragged moves it in x
/// and y, one that is clicked changes one value.
pub(super) fn grip_uses(kind: &ParameterKind) -> i32 {
    if matches!(kind, ParameterKind::Flip { .. } | ParameterKind::Visibility { .. } | ParameterKind::Lookup { .. }) { 1 } else { 2 }
}

/// A grip's own part, following the location expressions `places` (the flip's state first, for a
/// flip).
pub(super) fn grip(mut o: Out, kind: &ParameterKind, slot: &GripSlot, places: &[i32]) -> Vec<RawTag> {
    let cycles = matches!(kind, ParameterKind::Linear { .. } | ParameterKind::Polar { .. } | ParameterKind::Xy { .. } | ParameterKind::Point { .. });
    let flip = matches!(kind, ParameterKind::Flip { .. });
    let place = |i: usize| places.get(i + usize::from(flip)).copied().unwrap_or(0);
    o.t(100, "AcDbBlockGrip").i(91, place(0)).i(92, place(1)).p(1010, slot.at);
    o.t(280, if cycles { "1" } else { "0" }).t(93, "-1").t(100, grip_names(kind).1);
    if let Some(v) = grip_direction(kind, slot.part) {
        o.i(140, v.x).i(141, v.y).i(142, v.z);
    }
    if flip {
        o.i(93, places.first().copied().unwrap_or(0));
    }
    o.0
}

/// The direction a grip's object keeps: away from a distance's other point, or along a flip's
/// reflection line.
pub(super) fn grip_direction(kind: &ParameterKind, part: GripPart) -> Option<Vec3> {
    match kind {
        ParameterKind::Linear { base, end, .. } => Some(if part == GripPart::Base { *base - *end } else { *end - *base }),
        ParameterKind::Flip { base, end, .. } => Some(*end - *base),
        _ => None,
    }
}

/// An expression a grip's place (or a flip grip's state) comes from: value `name` of `parameter`.
/// It starts with the value AutoCAD gives one not worked out yet.
pub(super) fn location(mut o: Out, parameter: i32, name: &str) -> Vec<RawTag> {
    o.t(1, "");
    if name == "UpdatedFlip" {
        o.t(70, "70").t(70, "0");
    } else {
        let unset = if name.starts_with("UpdatedEnd") {
            "1.7976931348623158E+307"
        } else if name.starts_with("UpdatedBase") {
            "2.2250738585072014E-307"
        } else {
            "0.0"
        };
        o.t(70, "40").t(140, unset);
    }
    o.t(100, "AcDbBlockGripExpr").i(91, parameter).t(300, name);
    o.0
}

/// The DXF type of action `kind` and the name the Block Editor gives it.
pub(super) fn action_names(kind: &ActionKind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        ActionKind::Move { .. } => ("BLOCKMOVEACTION", "Move"),
        ActionKind::Stretch { .. } => ("BLOCKSTRETCHACTION", "Stretch"),
        ActionKind::Scale { own_base: false } => ("BLOCKSCALEACTION", "Scale"),
        ActionKind::Rotate { own_base: false } => ("BLOCKROTATEACTION", "Rotate"),
        ActionKind::Flip => ("BLOCKFLIPACTION", "Flip"),
        ActionKind::Array { .. } => ("BLOCKARRAYACTION", "Array"),
        ActionKind::Lookup { .. } => ("BLOCKLOOKUPACTION", "Lookup"),
        _ => return None,
    })
}

/// The parameter values an action of `kind` follows; a move or a stretch follows point `part` of
/// its parameter.
pub(super) fn follows(kind: &ActionKind, part: GripPart) -> Vec<&'static str> {
    match kind {
        ActionKind::Move { .. } | ActionKind::Stretch { .. } => match part {
            GripPart::At => vec!["XDelta", "YDelta"],
            GripPart::Base => vec!["BaseXDelta", "BaseYDelta"],
            GripPart::End => vec!["EndXDelta", "EndYDelta"],
            GripPart::BaseXEndY => vec!["BaseXDelta", "EndYDelta"],
            GripPart::EndXBaseY => vec!["EndXDelta", "BaseYDelta"],
        },
        ActionKind::Scale { .. } => vec!["UpdatedBaseX", "UpdatedBaseY", "Scale", "XScale", "YScale"],
        ActionKind::Rotate { .. } => vec!["UpdatedBaseX", "UpdatedBaseY", "AngleDelta"],
        ActionKind::Flip => vec!["Flip", "UpdatedFlip", "UpdatedBase", "UpdatedEnd"],
        ActionKind::Array { .. } => vec!["Base", "End", "UpdatedBase", "UpdatedEnd"],
        _ => Vec::new(),
    }
}

/// Connections of parameter values `names` at codes 92… and 301….
fn connect(o: &mut Out, parameter: i32, names: &[&str], (id, name): (i32, i32)) {
    for (i, _) in (0..).zip(names) {
        o.i(id + i, parameter);
    }
    for (i, n) in (0..).zip(names) {
        o.t(name + i, *n);
    }
}

/// An action's own part. `parameter` is the one it follows, `at` where the Block Editor shows it.
pub(super) fn action(mut o: Out, kind: &ActionKind, parameter: i32, names: &[&str], selection: &[Handle], at: Vec3) -> Vec<RawTag> {
    o.t(100, "AcDbBlockAction").t(70, "0").i(71, selection.len());
    selection.iter().for_each(|h| {
        o.h(330, *h);
    });
    o.p(1010, at);
    match kind {
        ActionKind::Move { multiplier, angle_offset } => {
            o.t(100, "AcDbBlockMoveAction");
            connect(&mut o, parameter, names, (92, 301));
            o.i(140, *multiplier).i(141, *angle_offset).t(280, "0");
        }
        ActionKind::Stretch { frame, vertices, multiplier, angle_offset } => {
            o.t(100, "AcDbBlockStretchAction");
            connect(&mut o, parameter, names, (92, 301));
            o.i(72, frame.len());
            for p in frame {
                o.i(1011, p.x).i(1021, p.y);
            }
            o.i(73, vertices.len());
            for (h, idx) in vertices {
                o.h(331, *h).i(74, idx.len());
                for i in idx {
                    o.i(94, *i);
                }
            }
            o.t(75, "0").i(140, *multiplier).i(141, *angle_offset).t(280, "0");
        }
        ActionKind::Scale { .. } | ActionKind::Rotate { .. } => {
            let (base, own) = names.split_at(2.min(names.len()));
            o.t(100, "AcDbBlockActionWithBasePt");
            connect(&mut o, parameter, base, (92, 301));
            o.p(1011, Vec3::ZERO).t(280, "1").p(1012, Vec3::ZERO);
            o.t(100, if matches!(kind, ActionKind::Scale { .. }) { "AcDbBlockScaleAction" } else { "AcDbBlockRotationAction" });
            connect(&mut o, parameter, own, (94, 303));
        }
        ActionKind::Flip => {
            o.t(100, "AcDbBlockFlipAction");
            connect(&mut o, parameter, names, (92, 301));
        }
        ActionKind::Array { row_offset, column_offset } => {
            o.t(100, "AcDbBlockArrayAction");
            connect(&mut o, parameter, names, (92, 301));
            o.i(140, *row_offset).i(141, *column_offset);
        }
        ActionKind::Lookup { columns, rows } => {
            o.t(100, "AcDbBlockLookupAction").i(92, rows.len()).i(93, columns.len()).t(301, "");
            for r in rows {
                for i in 0..columns.len() {
                    o.t(302, r.get(i).cloned().unwrap_or_default());
                }
            }
            for c in columns {
                let text = c.lookup || c.property.eq_ignore_ascii_case("VisibilityState");
                let flag = if c.lookup { "1" } else { "0" };
                o.t(303, "").i(94, c.node).t(95, if text { "1" } else { "40" });
                o.t(96, if text { "0" } else { "2" }).t(282, flag).t(305, &c.unmatched).t(281, flag).t(304, &c.property);
            }
            o.t(280, "1");
        }
        _ => {}
    }
    o.0
}
