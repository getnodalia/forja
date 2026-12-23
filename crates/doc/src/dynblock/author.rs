//! Making and changing dynamic blocks: their parameters, grips, actions, visibility states and
//! lookup tables, written into the data the drawing keeps as AutoCAD writes them (see
//! [`super::objects`]), so a block made here works in AutoCAD and the other way round.
//!
//! Everything is in block coordinates and changes the block named (`*Model_Space` for a drawing
//! that is a block's own). A change that can't be made says why and changes nothing.

use std::collections::{HashMap, HashSet};

use forja_geom::Vec3;

use super::eval::{stretched, supported};
use super::graph::{Graph, tag};
use super::objects::{self, Extras, Out, grip_counts, grip_slots};
use super::{
    Action, ActionKind, DynamicBlock, GripPart, LookupColumn, Parameter, ParameterKind, ValueSet, VisibilityState, block_xdict, dynamic_block,
};
use crate::foreign::{Foreign, ForeignObject};
use crate::{Drawing, Entity, Handle, RawTag};

/// Most rows or columns of a lookup table, visibility states, and values in a list.
const MAX_LIST: usize = 1000;
/// Longest name or description.
const MAX_TEXT: usize = 255;

type Result<T> = std::result::Result<T, String>;

fn foreign(d: &mut Drawing) -> &mut Foreign {
    std::sync::Arc::make_mut(&mut d.foreign)
}

fn record_key(name: &str) -> (String, String) {
    ("BLOCK_RECORD".to_string(), name.trim().to_ascii_uppercase())
}

/// The C++ class of a graph member's DXF type, as a file's CLASSES names it.
fn class_of(kind: &str) -> String {
    match kind {
        "ACAD_EVALUATION_GRAPH" => "AcDbEvalGraph".into(),
        "BLOCKGRIPLOCATIONCOMPONENT" => "AcDbBlockGripExpr".into(),
        "BLOCKROTATEACTION" => "AcDbBlockRotateAction".into(),
        "BLOCKXYPARAMETER" => "AcDbBlockXYParameter".into(),
        "BLOCKXYGRIP" => "AcDbBlockXYGrip".into(),
        k => {
            let rest = k.trim_start_matches("BLOCK");
            let end = ["PARAMETER", "GRIP", "ACTION"].into_iter().find(|e| rest.ends_with(e)).unwrap_or_default();
            let title = |s: &str| s.chars().enumerate().map(|(i, c)| if i == 0 { c } else { c.to_ascii_lowercase() }).collect::<String>();
            format!("AcDbBlock{}{}", title(rest.trim_end_matches(end)), title(end))
        }
    }
}

/// Add object `o`, and its class if the file has none of that type yet.
fn add_object(d: &mut Drawing, o: ForeignObject) {
    let f = foreign(d);
    let known = |c: &Vec<RawTag>| c.iter().any(|t| t.code == 1 && t.value.eq_ignore_ascii_case(&o.kind));
    if o.kind != "DICTIONARY" && !f.classes.iter().any(known) {
        let class = [(1, o.kind.clone()), (2, class_of(&o.kind)), (3, "ObjectDBX Classes".into()), (90, "1153".into())];
        let mut class: Vec<RawTag> = class.into_iter().map(|(c, v)| tag(c, v)).collect();
        class.extend([tag(91, "1"), tag(280, "0"), tag(281, "0")]);
        f.classes.push(class);
    }
    f.objects.push(o);
}

/// The graph of block `name`, to change it.
fn graph(d: &Drawing, name: &str) -> Result<Graph> {
    let xdict = block_xdict(d, name);
    let objects = super::ObjectIndex::new(d);
    let o = xdict.and_then(|x| super::evaluation_graph(&objects.0, x)).ok_or_else(|| format!("\"{name}\" has no parameters or actions."))?;
    Graph::read(o)
}

fn save(d: &mut Drawing, g: &Graph) {
    let new = g.write();
    if let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == g.handle) {
        *o = new;
    }
}

/// The graph of block `name`, made when it has none.
fn graph_or_new(d: &mut Drawing, name: &str) -> Result<Graph> {
    if let Ok(g) = graph(d, name) {
        return Ok(g);
    }
    if super::is_dynamic_block_in(d, &super::ObjectIndex::new(d), name) {
        // It has a graph that can't be read.
        return graph(d, name);
    }
    let key = record_key(name);
    let record = super::apply::record_handle(d, name).unwrap_or_else(|| {
        let h = d.new_handle();
        foreign(d).targets.insert(h, key.clone());
        h
    });
    let xdict = match block_xdict(d, name).filter(|x| d.foreign.objects.iter().any(|o| o.handle == *x)) {
        Some(x) => x,
        None => {
            let h = d.new_handle();
            let tags = vec![tag(5, h.hex()), tag(330, record.hex()), tag(100, "AcDbDictionary"), tag(280, "1"), tag(281, "1")];
            add_object(d, ForeignObject { handle: h, kind: "DICTIONARY".into(), tags });
            h
        }
    };
    let g = Graph::new(d.new_handle(), xdict);
    add_object(d, g.write());
    let f = foreign(d);
    if let Some(x) = f.objects.iter_mut().find(|o| o.handle == xdict) {
        x.tags.extend([tag(3, "ACAD_ENHANCEDBLOCK"), tag(360, g.handle.hex())]);
    }
    f.records.entry(key).or_default().xdict = Some(xdict);
    Ok(g)
}

/// The dynamic data of block `name`, empty when it has none.
fn model(d: &Drawing, name: &str) -> DynamicBlock {
    dynamic_block(d, name).unwrap_or_default()
}

fn find(m: &DynamicBlock, node: i32) -> Result<&Parameter> {
    m.parameters.iter().find(|p| p.node == node).ok_or_else(|| "The block has no such parameter.".to_string())
}

/// `base`, `base1`, `base2`… (from `base` itself or `base1` as `bare` says), the first not in `used`.
fn unused(base: &str, bare: bool, used: &HashSet<String>) -> String {
    let free = |s: &String| !used.contains(&s.to_lowercase());
    if bare && free(&base.to_string()) {
        return base.to_string();
    }
    (1..).map(|i| format!("{base}{i}")).find(free).unwrap_or_default()
}

/// The names of the block's parameters and actions in the Block Editor, lower case.
fn element_names(m: &DynamicBlock) -> HashSet<String> {
    m.parameters.iter().map(|p| p.element.to_lowercase()).chain(m.actions.iter().map(|a| a.name.to_lowercase())).collect()
}

/// The property labels of `kind`, to change them.
fn labels(kind: &mut ParameterKind) -> Vec<(&'static str, &mut String)> {
    match kind {
        ParameterKind::Linear { label, .. } => vec![("Distance", label)],
        ParameterKind::Polar { label, angle_label, .. } => vec![("Distance", label), ("Angle", angle_label)],
        ParameterKind::Xy { x_label, y_label, .. } => vec![("X Distance", x_label), ("Y Distance", y_label)],
        ParameterKind::Rotation { label, .. } => vec![("Angle", label)],
        ParameterKind::Flip { label, .. } => vec![("Flip state", label)],
        ParameterKind::Point { label, .. } => vec![("Position", label)],
        ParameterKind::Visibility { label, .. } => vec![("Visibility", label)],
        ParameterKind::Lookup { label, .. } => vec![("Lookup", label)],
        _ => Vec::new(),
    }
}

/// The labels the block's other parameters use, lower case.
fn labels_used(m: &DynamicBlock, except: i32) -> HashSet<String> {
    let mut out = HashSet::new();
    for p in m.parameters.iter().filter(|p| p.node != except) {
        out.extend(labels(&mut p.kind.clone()).into_iter().map(|(_, l)| l.to_lowercase()));
    }
    out
}

fn text(what: &str, s: &str) -> Result<()> {
    if s.chars().count() > MAX_TEXT || s.chars().any(char::is_control) {
        return Err(format!("{what} must be one line of at most {MAX_TEXT} characters."));
    }
    Ok(())
}

/// Check a value set of positive distances (`angles`: of angles in radians).
fn check_set(what: &str, v: &mut ValueSet, angles: bool, lists: bool) -> Result<()> {
    let bad = |why: &str| Err(format!("{what}: {why}"));
    let numbers = [v.minimum, v.maximum, v.increment];
    if !numbers.iter().chain(&v.list).all(|x| x.is_finite()) {
        return bad("every value must be a number.");
    }
    v.flags &= 15;
    if v.is_list() {
        if !lists {
            return bad("only a single distance or a rotation can have a list of values.");
        }
        if v.list.is_empty() || v.list.len() > MAX_LIST || (!angles && v.list.iter().any(|x| *x <= 0.0)) {
            return bad("a list needs at least one value, each more than 0.");
        }
        v.list.sort_by(f64::total_cmp);
        v.list.dedup();
        v.flags = 8;
        return Ok(());
    }
    v.list.clear();
    if v.has_minimum() && v.has_maximum() && v.minimum > v.maximum {
        return bad("the minimum is more than the maximum.");
    }
    if v.has_increment() && v.increment <= 0.0 {
        return bad("the increment must be more than 0.");
    }
    if !angles && ((v.has_minimum() && v.minimum < 0.0) || (v.has_maximum() && v.maximum <= 0.0)) {
        return bad("a distance can't be negative.");
    }
    Ok(())
}

/// Check a parameter's geometry, names and value sets, and give it names where it has none.
fn check_kind(m: &DynamicBlock, node: i32, kind: &mut ParameterKind) -> Result<()> {
    let used = labels_used(m, node);
    let mut own = HashSet::new();
    for (base, l) in labels(kind) {
        *l = l.trim().to_string();
        text("A label", l)?;
        if l.is_empty() {
            *l = unused(base, false, &used);
        }
        if used.contains(&l.to_lowercase()) || !own.insert(l.to_lowercase()) {
            return Err(format!("Another parameter is already called \"{l}\"."));
        }
    }
    let apart = |b: &Vec3, e: &Vec3| {
        let far = |p: &Vec3| p.is_finite() && p.len() < 1e100;
        if far(b) && far(e) && (*e - *b).len() > 1e-9 { Ok(()) } else { Err("The parameter needs two different points.".to_string()) }
    };
    let placed = |p: &Vec3| if p.is_finite() && p.len() < 1e100 { Ok(()) } else { Err("The position must be a point.".to_string()) };
    match kind {
        ParameterKind::Linear { base, end, values, description, .. } => {
            apart(base, end)?;
            text("The description", description)?;
            check_set("The distance", values, false, true)
        }
        ParameterKind::Polar { base, end, values, angles, description, .. } => {
            apart(base, end)?;
            text("The description", description)?;
            check_set("The distance", values, false, false)?;
            check_set("The angle", angles, true, false)
        }
        ParameterKind::Xy { base, end, x_values, y_values, .. } => {
            apart(base, end)?;
            if (end.x - base.x).abs() < 1e-9 || (end.y - base.y).abs() < 1e-9 {
                return Err("The two points must differ both horizontally and vertically.".into());
            }
            check_set("The horizontal distance", x_values, false, false)?;
            check_set("The vertical distance", y_values, false, false)
        }
        ParameterKind::Rotation { base, end, zero, values, description, .. } => {
            apart(base, end)?;
            apart(base, zero)?;
            text("The description", description)?;
            check_set("The angle", values, true, true)
        }
        ParameterKind::Flip { base, end, description, states: [no, yes], .. } => {
            apart(base, end)?;
            text("The description", description)?;
            for (s, name) in [(&mut *no, "Not flipped"), (&mut *yes, "Flipped")] {
                *s = s.trim().to_string();
                text("A state's name", s)?;
                if s.is_empty() {
                    *s = name.into();
                }
            }
            if no.eq_ignore_ascii_case(yes) { Err("The two states need different names.".into()) } else { Ok(()) }
        }
        ParameterKind::Point { at, description, .. } | ParameterKind::Lookup { at, description, .. } => {
            text("The description", description)?;
            placed(at)
        }
        ParameterKind::Visibility { at, description, states, .. } => {
            text("The description", description)?;
            check_states(states)?;
            placed(at)
        }
        _ => Err("Forja can't make that kind of parameter yet.".into()),
    }
}

fn check_states(states: &[VisibilityState]) -> Result<()> {
    let mut seen = HashSet::new();
    for s in states {
        text("A state's name", &s.name)?;
        if s.name.trim().is_empty() {
            return Err("A visibility state needs a name.".into());
        }
        if !seen.insert(s.name.to_lowercase()) {
            return Err(format!("There is already a visibility state called \"{}\".", s.name));
        }
    }
    if states.is_empty() || states.len() > MAX_LIST {
        return Err(format!("A block has between 1 and {MAX_LIST} visibility states."));
    }
    Ok(())
}

/// A parameter to add: its kind (empty labels get AutoCAD's names, "Distance1"…), where its label
/// goes, and how many grips it has.
#[derive(Clone, Debug)]
pub struct NewParameter {
    pub kind: ParameterKind,
    pub label_at: Option<Vec3>,
    pub grips: usize,
}

/// Add a parameter to block `name`: its graph id. A first visibility parameter with no states
/// gets one (VisibilityState0) that shows everything the block has.
pub fn add_parameter(d: &mut Drawing, name: &str, new: &NewParameter) -> Result<i32> {
    if !name.eq_ignore_ascii_case("*Model_Space") && d.block(name).is_none() {
        return Err(format!("There is no block \"{name}\"."));
    }
    let m = model(d, name);
    let mut kind = new.kind.clone();
    if let ParameterKind::Visibility { controlled, states, .. } = &mut kind {
        if m.parameters.iter().any(|p| matches!(p.kind, ParameterKind::Visibility { .. })) {
            return Err("The block already has a visibility parameter; a block has only one.".into());
        }
        if states.is_empty() {
            *controlled = members(d, name);
            let active = m.parameters.iter().map(|p| p.handle).chain(m.actions.iter().map(|a| a.handle)).chain(m.grip_objects.iter().map(|g| g.1));
            states.push(VisibilityState { name: "VisibilityState0".into(), visible: controlled.clone(), active: active.collect() });
        }
    }
    check_kind(&m, 0, &mut kind)?;
    let (dxf, _, element) = objects::parameter_names(&kind).ok_or("Forja can't make that kind of parameter yet.")?;
    check_grips(&kind, new.grips)?;
    let mut g = graph_or_new(d, name)?;
    let handle = d.new_handle();
    let node = g.add(handle)?;
    let element = unused(element, true, &element_names(&m));
    let x = new.label_at.map(|at| Extras::labelled(&kind, at)).unwrap_or_default();
    let p = Parameter { node, handle, element, show_properties: true, chain: false, kind, grips: Vec::new() };
    add_object(d, ForeignObject { handle, kind: dxf.into(), tags: Vec::new() });
    let p = put_grips(d, &mut g, p, new.grips)?;
    write_parameter(d, &g, &p, &x, 0);
    save(d, &g);
    Ok(node)
}

/// The objects of block `name` (or of the drawing, for `*Model_Space`).
fn members(d: &Drawing, name: &str) -> Vec<Handle> {
    if name.eq_ignore_ascii_case("*Model_Space") {
        return d.model.iter().map(|e| e.handle).collect();
    }
    d.block(name).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default()
}

fn object<'a>(d: &'a Drawing, name: &str, h: Handle) -> Option<&'a Entity> {
    let store = if name.eq_ignore_ascii_case("*Model_Space") { Some(&d.model) } else { d.block(name).map(|b| &b.entities) };
    store.and_then(|s| s.get(h)).map(|e| &**e)
}

fn check_grips(kind: &ParameterKind, count: usize) -> Result<()> {
    let counts = grip_counts(kind);
    if counts.contains(&count) {
        return Ok(());
    }
    let list: Vec<String> = counts.iter().map(ToString::to_string).collect();
    Err(format!("That parameter can have {} grips.", list.join(", ")))
}

/// Write parameter `p`'s object (it is one of the drawing's already).
fn write_parameter(d: &mut Drawing, g: &Graph, p: &Parameter, x: &Extras, lookup: i32) {
    let head = Out::element(p.handle, g.handle, p.node, &p.element);
    let tags = objects::parameter(head, (p.show_properties, p.chain), &p.kind, &p.grips, x, lookup);
    if let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == p.handle) {
        o.tags = tags;
    }
}

/// Give parameter `p` `count` grips (it has none).
fn put_grips(d: &mut Drawing, g: &mut Graph, mut p: Parameter, count: usize) -> Result<Parameter> {
    p.grips = vec![0; if matches!(p.kind, ParameterKind::Xy { .. }) { 4 } else { 2 }];
    for s in grip_slots(&p.kind, count) {
        let handle = d.new_handle();
        let node = g.add(handle)?;
        let flip = matches!(p.kind, ParameterKind::Flip { .. }).then_some("UpdatedFlip");
        let mut places = Vec::new();
        let mut parts = Vec::new();
        for value in flip.into_iter().chain(s.follows) {
            let h = d.new_handle();
            let id = g.add(h)?;
            g.connect(p.node, id, 1);
            places.push(id);
            parts.push(ForeignObject {
                handle: h,
                kind: "BLOCKGRIPLOCATIONCOMPONENT".into(),
                tags: objects::location(Out::expression(h, g.handle, id), p.node, value),
            });
        }
        g.connect(node, p.node, objects::grip_uses(&p.kind));
        let head = Out::element(handle, g.handle, node, s.name);
        let tags = objects::grip(head, &p.kind, &s, &places);
        add_object(d, ForeignObject { handle, kind: objects::grip_names(&p.kind).0.into(), tags });
        parts.into_iter().for_each(|o| add_object(d, o));
        if let Some(slot) = p.grips.get_mut(s.slot) {
            *slot = node;
        }
    }
    Ok(p)
}

/// The grip object `h`'s location expressions.
fn grip_places(d: &Drawing, h: Handle, flip: bool) -> Vec<i32> {
    let Some(o) = d.foreign.objects.iter().find(|o| o.handle == h) else { return Vec::new() };
    let secs = super::sections(&o.tags);
    let mut c = super::Cursor::new(super::section(&secs, "AcDbBlockGrip"));
    let mut out = vec![c.int(91), c.int(92)];
    if flip {
        out.push(super::Cursor::new(super::section(&secs, "AcDbBlockFlipGrip")).int(93));
    }
    out
}

/// Remove node `id` and its object.
fn drop_node(d: &mut Drawing, g: &mut Graph, id: i32) {
    if let Some(h) = g.object(id) {
        g.remove(id);
        foreign(d).objects.retain(|o| o.handle != h);
    }
}

fn drop_grips(d: &mut Drawing, g: &mut Graph, p: &Parameter) {
    for id in p.grips.iter().filter(|i| **i != 0) {
        let places = g.object(*id).map(|h| grip_places(d, h, matches!(p.kind, ParameterKind::Flip { .. }))).unwrap_or_default();
        for n in places.into_iter().chain([*id]) {
            drop_node(d, g, n);
        }
    }
}

/// The lookup table (its action's node) parameter object `h` belongs to.
fn lookup_node(d: &Drawing, h: Handle) -> i32 {
    let o = d.foreign.objects.iter().find(|o| o.handle == h);
    o.map_or(0, |o| super::Cursor::new(super::section(&super::sections(&o.tags), "AcDbBlockLookupParameter")).int(94))
}

fn extras(d: &Drawing, p: &Parameter) -> Extras {
    d.foreign.objects.iter().find(|o| o.handle == p.handle).map(|o| Extras::read(&p.kind, &o.tags)).unwrap_or_default()
}

/// What of a parameter can change.
#[derive(Clone, Debug, Default)]
pub struct ParameterChange {
    /// Its points, labels, descriptions, value sets, states' names: the same kind as it is.
    pub kind: Option<ParameterKind>,
    /// Shown in a reference's Properties.
    pub show_properties: Option<bool>,
    /// Its actions follow other parameters' actions too.
    pub chain: Option<bool>,
    pub grips: Option<usize>,
    /// Its name in the Block Editor.
    pub element: Option<String>,
    /// Where its label goes.
    pub label_at: Option<Vec3>,
}

/// Change parameter `node` of block `name`.
pub fn change_parameter(d: &mut Drawing, name: &str, node: i32, change: &ParameterChange) -> Result<()> {
    let m = model(d, name);
    let old = find(&m, node)?.clone();
    let mut p = old.clone();
    if let Some(kind) = &change.kind {
        if std::mem::discriminant(kind) != std::mem::discriminant(&p.kind) {
            return Err("A parameter can't become one of another kind.".into());
        }
        p.kind = kind.clone();
    }
    check_kind(&m, node, &mut p.kind)?;
    p.show_properties = change.show_properties.unwrap_or(p.show_properties);
    p.chain = change.chain.unwrap_or(p.chain);
    if let Some(e) = &change.element {
        p.element = rename(&m, &p.element, e)?;
    }
    if let Some(n) = change.grips {
        check_grips(&p.kind, n)?;
    }
    let mut g = graph(d, name)?;
    let (mut x, lookup) = (extras(d, &old), lookup_node(d, old.handle));
    if let Some(at) = change.label_at {
        let new = Extras::labelled(&p.kind, at);
        (x.label_at, x.label_offset) = (new.label_at, new.label_offset);
    }
    let had = old.grips.iter().filter(|g| **g != 0).count();
    match change.grips.filter(|n| *n != had) {
        Some(n) => {
            drop_grips(d, &mut g, &old);
            p = put_grips(d, &mut g, p, n)?;
        }
        None => move_grips(d, &g, &old, &p),
    }
    write_parameter(d, &g, &p, &x, lookup);
    save(d, &g);
    Ok(())
}

/// A new name in the Block Editor for an element called `old`.
fn rename(m: &DynamicBlock, old: &str, new: &str) -> Result<String> {
    let new = new.trim();
    text("A name", new)?;
    if new.is_empty() {
        return Err("The name can't be empty.".into());
    }
    if !new.eq_ignore_ascii_case(old) && element_names(m).contains(&new.to_lowercase()) {
        return Err(format!("There is already a parameter or action called \"{new}\"."));
    }
    Ok(new.to_string())
}

/// The grips of a parameter that changed from `old` to `new` move with its points, each as far
/// from its point as it was.
fn move_grips(d: &mut Drawing, g: &Graph, old: &Parameter, new: &Parameter) {
    for (a, b) in grip_slots(&old.kind, 4).iter().zip(grip_slots(&new.kind, 4)) {
        let Some(h) = new.grips.get(b.slot).filter(|n| **n != 0).and_then(|n| g.object(*n)) else { continue };
        let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == h) else { continue };
        let by = b.at - a.at;
        for (code, v) in [(1010, by.x), (1020, by.y), (1030, by.z)] {
            if let Some(t) = o.tags.iter_mut().find(|t| t.code == code) {
                t.value = (t.value.trim().parse::<f64>().unwrap_or(0.0) + v).to_string();
            }
        }
        if let Some(u) = objects::grip_direction(&new.kind, b.part) {
            for (code, v) in [(140, u.x), (141, u.y), (142, u.z)] {
                if let Some(t) = o.tags.iter_mut().find(|t| t.code == code) {
                    t.value = v.to_string();
                }
            }
        }
    }
}

/// An action to add.
#[derive(Clone, Debug)]
pub struct NewAction {
    pub kind: ActionKind,
    /// The parameter it follows.
    pub parameter: i32,
    /// Which of the parameter's points a move or a stretch follows.
    pub point: GripPart,
    /// The objects and parameters it acts on.
    pub selection: Vec<Handle>,
    /// Where the Block Editor shows it (at its parameter when not said).
    pub at: Option<Vec3>,
}

/// Whether an action of `kind` can follow a parameter of kind `p`.
pub fn suits(kind: &ActionKind, p: &ParameterKind) -> bool {
    use ParameterKind as P;
    let distance = matches!(p, P::Linear { .. } | P::Polar { .. } | P::Xy { .. });
    match kind {
        ActionKind::Move { .. } | ActionKind::Stretch { .. } => distance || matches!(p, P::Point { .. }),
        ActionKind::Scale { .. } | ActionKind::Array { .. } => distance,
        ActionKind::Rotate { .. } => matches!(p, P::Rotation { .. }),
        ActionKind::Flip => matches!(p, P::Flip { .. }),
        ActionKind::Lookup { .. } => matches!(p, P::Lookup { .. }),
        _ => false,
    }
}

/// The point of parameter `p` that part `part` of it is, if it has one.
fn part_at(p: &ParameterKind, part: GripPart) -> Option<Vec3> {
    grip_slots(p, 4).into_iter().find(|s| s.part == part).map(|s| s.at)
}

/// Check an action of parameter `p` and complete it: the vertices of a stretch, and only what the
/// block has in its selection.
fn check_action(d: &Drawing, name: &str, m: &DynamicBlock, p: &Parameter, new: &mut NewAction) -> Result<()> {
    let what = objects::action_names(&new.kind).map(|n| n.1).filter(|_| supported(&new.kind)).ok_or("Forja can't make that kind of action yet.")?;
    if !suits(&new.kind, &p.kind) {
        return Err(format!("A {} action can't follow that kind of parameter ({}).", what.to_lowercase(), p.element));
    }
    let mut seen = HashSet::new();
    new.selection.retain(|h| *h != p.handle && seen.insert(*h));
    let parameters: HashSet<Handle> = m.parameters.iter().map(|p| p.handle).collect();
    if let Some(h) = new.selection.iter().find(|h| !parameters.contains(h) && object(d, name, **h).is_none()) {
        return Err(format!("Object {} is not one of the block's.", h.hex()));
    }
    if matches!(new.kind, ActionKind::Lookup { .. }) {
        new.selection.clear();
    } else if new.selection.is_empty() {
        return Err("The action needs at least one object.".into());
    }
    match &mut new.kind {
        ActionKind::Move { multiplier, angle_offset } | ActionKind::Stretch { multiplier, angle_offset, .. } => {
            if !multiplier.is_finite() || *multiplier == 0.0 || !angle_offset.is_finite() {
                return Err("The distance multiplier must be a number other than 0, and the angle offset a number.".into());
            }
            if part_at(&p.kind, new.point).is_none() {
                return Err("The parameter has no such point.".into());
            }
        }
        ActionKind::Array { row_offset, column_offset } => {
            let used = if matches!(p.kind, ParameterKind::Xy { .. }) { vec![*row_offset, *column_offset] } else { vec![*column_offset] };
            if !row_offset.is_finite() || !column_offset.is_finite() || used.contains(&0.0) {
                return Err("The distance between copies must be a number other than 0.".into());
            }
        }
        _ => {}
    }
    if let ActionKind::Stretch { frame, vertices, .. } = &mut new.kind {
        if frame.len() < 2 || frame.len() > MAX_LIST || !frame.iter().all(|p| p.is_finite()) {
            return Err("The stretch frame needs two corners, or the points of a polygon.".into());
        }
        *vertices = new.selection.iter().filter_map(|h| Some((*h, stretched(object(d, name, *h)?, frame)))).collect();
    }
    Ok(())
}

/// Add an action to block `name`: its graph id.
pub fn add_action(d: &mut Drawing, name: &str, new: &NewAction) -> Result<i32> {
    let m = model(d, name);
    let p = find(&m, new.parameter)?;
    let mut new = new.clone();
    check_action(d, name, &m, p, &mut new)?;
    let mut g = graph(d, name)?;
    if let ActionKind::Lookup { columns, rows } = &mut new.kind {
        if lookup_node(d, p.handle) != 0 {
            return Err(format!("{} already has a lookup table.", p.element));
        }
        rows.clear();
        *columns = vec![LookupColumn { node: p.node, property: "lookupString".into(), lookup: true, unmatched: "Custom".into() }];
    }
    let (dxf, element) = objects::action_names(&new.kind).ok_or("Forja can't make that kind of action yet.")?;
    let element = unused(element, true, &element_names(&m));
    let handle = d.new_handle();
    let node = g.add(handle)?;
    let names = objects::follows(&new.kind, new.point);
    let at = new.at.filter(|p| p.is_finite()).or_else(|| part_at(&p.kind, new.point)).or_else(|| first_point(&p.kind)).unwrap_or_default();
    let head = Out::element(handle, g.handle, node, &element);
    let tags = objects::action(head, &new.kind, p.node, &names, &new.selection, at);
    add_object(d, ForeignObject { handle, kind: dxf.into(), tags });
    if matches!(new.kind, ActionKind::Lookup { .. }) {
        g.connect_both(p.node, node, 1);
        set_lookup_node(d, p.handle, node);
    } else {
        g.connect(p.node, node, i32::try_from(names.len()).unwrap_or(1));
    }
    save(d, &g);
    Ok(node)
}

/// Where a parameter starts.
fn first_point(p: &ParameterKind) -> Option<Vec3> {
    let slots = grip_slots(p, 4);
    slots.iter().find(|s| s.slot == 0).or_else(|| slots.first()).map(|s| s.at)
}

fn set_lookup_node(d: &mut Drawing, parameter: Handle, node: i32) {
    let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == parameter) else { return };
    let own = o.tags.iter().position(|t| t.code == 100 && t.value.eq_ignore_ascii_case("AcDbBlockLookupParameter")).unwrap_or(o.tags.len());
    if let Some(t) = o.tags.iter_mut().skip(own).find(|t| t.code == 94) {
        t.value = node.to_string();
    }
}

/// What of an action can change.
#[derive(Clone, Debug, Default)]
pub struct ActionChange {
    /// Its multiplier, angle offset, stretch frame or spacing: the same kind as it is.
    pub kind: Option<ActionKind>,
    pub point: Option<GripPart>,
    pub selection: Option<Vec<Handle>>,
    pub at: Option<Vec3>,
    /// Its name in the Block Editor.
    pub element: Option<String>,
}

/// Which point of its parameter action `a` follows.
fn followed(a: &Action) -> GripPart {
    let names: Vec<String> = a.connections.iter().map(|(_, n)| n.to_ascii_lowercase()).collect();
    let is = |i: usize, s: &str| names.get(i).is_some_and(|n| n.starts_with(s));
    match (is(0, "base"), is(0, "end"), is(1, "base")) {
        (true, _, true) => GripPart::Base,
        (true, ..) => GripPart::BaseXEndY,
        (_, true, true) => GripPart::EndXBaseY,
        (_, true, false) => GripPart::End,
        _ => GripPart::At,
    }
}

/// Change action `node` of block `name` (a lookup's table with [`set_lookup`]).
pub fn change_action(d: &mut Drawing, name: &str, node: i32, change: &ActionChange) -> Result<()> {
    let m = model(d, name);
    let a = m.actions.iter().find(|a| a.node == node).ok_or("The block has no such action.")?;
    let element = match &change.element {
        Some(e) => rename(&m, &a.name, e)?,
        None => a.name.clone(),
    };
    let lookup = matches!(a.kind, ActionKind::Lookup { .. });
    if change.kind.is_none() && change.point.is_none() && change.selection.is_none() || lookup {
        // Only its name and place: whatever else it holds stays as it is.
        let o = foreign(d).objects.iter_mut().find(|o| o.handle == a.handle).ok_or("The block has no such action.")?;
        if let Some(t) = o.tags.iter_mut().find(|t| t.code == 300) {
            t.value = element;
        }
        if let Some(p) = change.at.filter(|p| p.is_finite()) {
            for (code, v) in [(1010, p.x), (1020, p.y), (1030, p.z)] {
                if let Some(t) = o.tags.iter_mut().find(|t| t.code == code) {
                    t.value = v.to_string();
                }
            }
        }
        return Ok(());
    }
    let parameter = a.connections.first().map_or(0, |c| c.0);
    if a.connections.iter().any(|c| c.0 != parameter) {
        return Err("The action follows more than one parameter; Forja can't change it yet.".into());
    }
    let p = find(&m, parameter)?;
    let kind = change.kind.clone().unwrap_or_else(|| a.kind.clone());
    if std::mem::discriminant(&kind) != std::mem::discriminant(&a.kind) {
        return Err("An action can't become one of another kind.".into());
    }
    let mut new = NewAction {
        kind,
        parameter,
        point: change.point.unwrap_or_else(|| followed(a)),
        selection: change.selection.clone().unwrap_or_else(|| a.selection.clone()),
        at: change.at,
    };
    let grips: HashSet<Handle> = m.grip_objects.iter().map(|g| g.1).collect();
    new.selection.retain(|h| !grips.contains(h));
    check_action(d, name, &m, p, &mut new)?;
    let g = graph(d, name)?;
    let names = objects::follows(&new.kind, new.point);
    let head = Out::element(a.handle, g.handle, node, &element);
    let mut tags = objects::action(head, &new.kind, parameter, &names, &new.selection, new.at.filter(|p| p.is_finite()).unwrap_or(a.at));
    if let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == a.handle) {
        tags.extend(o.tags.iter().skip_while(|t| t.code != 1001).cloned());
        o.tags = tags;
    }
    Ok(())
}

/// The value of a parameter a lookup table's column stands for, as AutoCAD spells it.
fn lookup_property(p: &ParameterKind, property: &str) -> Option<&'static str> {
    let options: &[&str] = match p {
        ParameterKind::Linear { .. } | ParameterKind::Polar { .. } => &["UpdatedDistance"],
        ParameterKind::Point { .. } => &["UpdatedX", "UpdatedY"],
        ParameterKind::Visibility { .. } => &["VisibilityState"],
        ParameterKind::Lookup { .. } => &["lookupString"],
        _ => &[],
    };
    let named = options.iter().copied().find(|o| o.eq_ignore_ascii_case(property.trim()));
    named.or_else(|| options.first().copied().filter(|_| property.trim().is_empty() && options.len() == 1))
}

/// Check a lookup table's columns, input columns first, with the rows' cells in the same order.
fn check_lookup(m: &DynamicBlock, columns: &[LookupColumn], rows: &[Vec<String>]) -> Result<(Vec<LookupColumn>, Vec<Vec<String>>)> {
    if columns.len() > MAX_LIST || rows.len() > MAX_LIST {
        return Err(format!("A lookup table has at most {MAX_LIST} rows and columns."));
    }
    let mut seen = HashSet::new();
    let mut cols = Vec::new();
    for c in columns {
        let p = find(m, c.node)?;
        let property = lookup_property(&p.kind, &c.property).ok_or_else(|| format!("A lookup table can't use that property of {}.", p.element))?;
        let lookup = matches!(p.kind, ParameterKind::Lookup { .. });
        if !seen.insert((c.node, property)) {
            return Err(format!("{} is in the table twice.", p.element));
        }
        text("The value shown when no row matches", &c.unmatched)?;
        let unmatched = if c.unmatched.trim().is_empty() { "Custom".to_string() } else { c.unmatched.trim().to_string() };
        cols.push((p, LookupColumn { node: c.node, property: property.into(), lookup, unmatched }));
    }
    if !cols.iter().any(|(_, c)| c.lookup) {
        return Err("The table needs the lookup parameter's own column.".into());
    }
    for (i, r) in rows.iter().enumerate() {
        for (j, (p, c)) in cols.iter().enumerate() {
            let cell = r.get(j).map(String::as_str).unwrap_or_default().trim();
            text("A cell", cell)?;
            let fine = match &p.kind {
                _ if c.lookup => true,
                ParameterKind::Visibility { states, .. } => states.iter().any(|s| s.name.eq_ignore_ascii_case(cell)),
                ParameterKind::Point { .. } => cell.parse::<f64>().is_ok_and(f64::is_finite),
                _ => cell.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0),
            };
            if !fine {
                return Err(format!("Row {}: \"{cell}\" is not a value of {}.", i + 1, p.element));
            }
        }
    }
    let mut order: Vec<usize> = (0..cols.len()).collect();
    order.sort_by_key(|i| cols.get(*i).is_some_and(|(_, c)| c.lookup));
    let cell = |r: &Vec<String>, i: usize| r.get(i).map(|c| c.trim().to_string()).unwrap_or_default();
    let rows = rows.iter().map(|r| order.iter().map(|i| cell(r, *i)).collect()).collect();
    Ok((order.iter().filter_map(|i| cols.get(*i)).map(|(_, c)| c.clone()).collect(), rows))
}

/// Set the lookup table `node` is the action of, or its lookup parameter (which gets an action
/// when it has none): a column for each parameter value the table sets and one for each lookup
/// parameter that shows its name, then the rows.
pub fn set_lookup(d: &mut Drawing, name: &str, node: i32, columns: &[LookupColumn], rows: &[Vec<String>]) -> Result<()> {
    let m = model(d, name);
    let (columns, rows) = check_lookup(&m, columns, rows)?;
    let action = match m.parameters.iter().find(|p| p.node == node) {
        Some(p) if matches!(p.kind, ParameterKind::Lookup { .. }) => match lookup_node(d, p.handle) {
            0 => {
                let kind = ActionKind::Lookup { columns: Vec::new(), rows: Vec::new() };
                add_action(d, name, &NewAction { kind, parameter: node, point: GripPart::At, selection: Vec::new(), at: None })?
            }
            a => a,
        },
        Some(_) => return Err("Only a lookup parameter has a lookup table.".into()),
        None => node,
    };
    let m = model(d, name);
    let a =
        m.actions.iter().find(|a| a.node == action && matches!(a.kind, ActionKind::Lookup { .. })).ok_or("The block has no such lookup table.")?;
    for c in columns.iter().filter(|c| c.lookup) {
        let p = find(&m, c.node)?;
        let table = lookup_node(d, p.handle);
        if table != 0 && table != action {
            return Err(format!("{} belongs to another lookup table.", p.element));
        }
    }
    let mut g = graph(d, name)?;
    g.retain_edges(|a, b| a != action && b != action);
    let mut uses: Vec<(i32, i32)> = Vec::new();
    for c in &columns {
        match uses.iter_mut().find(|(n, _)| *n == c.node) {
            Some((_, n)) => *n += 1,
            None => uses.push((c.node, 1)),
        }
    }
    for (n, k) in uses {
        g.connect_both(n, action, k);
    }
    for p in m.parameters.iter().filter(|p| matches!(p.kind, ParameterKind::Lookup { .. })) {
        if columns.iter().any(|c| c.node == p.node) {
            set_lookup_node(d, p.handle, action);
        } else if lookup_node(d, p.handle) == action {
            set_lookup_node(d, p.handle, 0);
        }
    }
    let head = Out::element(a.handle, g.handle, action, &a.name);
    let tags = objects::action(head, &ActionKind::Lookup { columns, rows }, 0, &[], &[], a.at);
    if let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == a.handle) {
        o.tags = tags;
    }
    save(d, &g);
    Ok(())
}

/// Remove the parameter or action `node` of block `name`. A parameter's grips go with it, and
/// the actions that follow it and its columns of lookup tables.
pub fn remove(d: &mut Drawing, name: &str, node: i32) -> Result<()> {
    let m = model(d, name);
    let mut g = graph(d, name)?;
    let object = g.object(node).filter(|_| m.parameters.iter().any(|p| p.node == node) || m.actions.iter().any(|a| a.node == node));
    object.ok_or("The block has no such parameter or action.")?;
    let mut gone = vec![node];
    if let Some(p) = m.parameters.iter().find(|p| p.node == node) {
        for a in &m.actions {
            match &a.kind {
                ActionKind::Lookup { columns, rows } if columns.iter().any(|c| c.node == node) => {
                    let keep: Vec<usize> = columns.iter().enumerate().filter(|(_, c)| c.node != node).map(|(i, _)| i).collect();
                    let left: Vec<LookupColumn> = keep.iter().filter_map(|i| columns.get(*i).cloned()).collect();
                    if left.iter().any(|c| c.lookup) {
                        let rows: Vec<Vec<String>> =
                            rows.iter().map(|r| keep.iter().map(|i| r.get(*i).cloned().unwrap_or_default()).collect()).collect();
                        set_lookup(d, name, a.node, &left, &rows)?;
                        g = graph(d, name)?;
                    } else {
                        gone.push(a.node);
                    }
                }
                _ if a.connections.iter().any(|(n, _)| *n == node) => gone.push(a.node),
                _ => {}
            }
        }
        drop_grips(d, &mut g, p);
    }
    for id in &gone {
        drop_node(d, &mut g, *id);
        // Lookup parameters whose table went have none.
        for p in m.parameters.iter().filter(|p| matches!(p.kind, ParameterKind::Lookup { .. }) && !gone.contains(&p.node)) {
            if lookup_node(d, p.handle) == *id {
                set_lookup_node(d, p.handle, 0);
            }
        }
    }
    save(d, &g);
    prune(d, name);
    let left = model(d, name);
    if left.parameters.is_empty() && left.actions.is_empty() && left.other.is_empty() {
        // An ordinary block again.
        clear(d, name);
    }
    Ok(())
}

/// The lists of objects in a member's part `marker`: the group with their count, the group that
/// names each, and the groups that follow each one.
fn object_lists(marker: &str) -> &'static [(i32, i32, &'static [i32])] {
    match marker {
        "AcDbBlockAction" => &[(71, 330, &[])],
        "AcDbBlockVisibilityParameter" => &[(93, 331, &[]), (94, 332, &[]), (95, 333, &[])],
        "AcDbBlockStretchAction" => &[(73, 331, &[74, 94])],
        "AcDbBlockPolarStretchAction" => &[(72, 331, &[]), (74, 332, &[75, 76])],
        _ => &[],
    }
}

/// `tags` with only the objects `keep` says in their lists, or `None` when nothing goes.
fn without(tags: &[RawTag], keep: impl Fn(Handle) -> bool) -> Option<Vec<RawTag>> {
    let mut out: Vec<RawTag> = Vec::with_capacity(tags.len());
    let mut lists = object_lists("");
    let mut i = 0;
    let mut changed = false;
    while let Some(t) = tags.get(i) {
        i += 1;
        if t.code == 100 {
            lists = object_lists(&t.value);
        }
        out.push(t.clone());
        let Some((_, item, inner)) = lists.iter().find(|(count, ..)| *count == t.code) else { continue };
        let count_at = out.len() - 1;
        let mut left = 0usize;
        let mut dropped = false;
        while let Some(t) = tags.get(i).filter(|t| t.code == *item) {
            let kept = Handle::parse_hex(&t.value).is_some_and(&keep);
            dropped |= !kept;
            left += usize::from(kept);
            let rest = tags.get(i + 1..).unwrap_or_default().iter().take_while(|t| inner.contains(&t.code)).count();
            if kept {
                out.extend_from_slice(tags.get(i..=i + rest).unwrap_or_default());
            }
            i += rest + 1;
        }
        if dropped && let Some(c) = out.get_mut(count_at) {
            c.value = left.to_string();
            changed = true;
        }
    }
    changed.then_some(out)
}

/// Drop the objects block `name` no longer has from its actions and visibility states.
pub fn prune(d: &mut Drawing, name: &str) {
    let Some(xdict) = block_xdict(d, name) else { return };
    let mut alive: HashSet<Handle> = members(d, name).into_iter().collect();
    let new: Vec<(Handle, Vec<RawTag>)> = {
        let objects = super::ObjectIndex::new(d);
        let Some(parts) = super::graph_members(&objects.0, xdict) else { return };
        alive.extend(parts.iter().map(|o| o.handle));
        parts.iter().filter_map(|o| Some((o.handle, without(&o.tags, |h| alive.contains(&h))?))).collect()
    };
    if new.is_empty() {
        return;
    }
    let mut new: HashMap<Handle, Vec<RawTag>> = new.into_iter().collect();
    for o in &mut foreign(d).objects {
        if let Some(t) = new.remove(&o.handle) {
            o.tags = t;
        }
    }
}

/// Block `name`'s visibility parameter, its controlled objects and states given to `change`.
fn visibility(d: &mut Drawing, name: &str, change: impl FnOnce(&mut Vec<Handle>, &mut Vec<VisibilityState>) -> Result<()>) -> Result<()> {
    let m = model(d, name);
    let p = m.parameters.iter().find(|p| matches!(p.kind, ParameterKind::Visibility { .. })).ok_or("The block has no visibility parameter.")?;
    let mut p = p.clone();
    let x = extras(d, &p);
    if let ParameterKind::Visibility { controlled, states, .. } = &mut p.kind {
        change(controlled, states)?;
        check_states(states)?;
    }
    let g = graph(d, name)?;
    write_parameter(d, &g, &p, &x, 0);
    Ok(())
}

fn state_at(states: &[VisibilityState], name: &str) -> Result<usize> {
    let at = states.iter().position(|s| s.name.eq_ignore_ascii_case(name.trim()));
    at.ok_or_else(|| format!("The block has no visibility state called \"{}\".", name.trim()))
}

/// What a new visibility state shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewState<'a> {
    /// The same as this state.
    Like(&'a str),
    HideAll,
    ShowAll,
}

/// Add visibility state `state` to block `name`.
pub fn add_state(d: &mut Drawing, name: &str, state: &str, shows: NewState<'_>) -> Result<()> {
    let m = model(d, name);
    let elements: Vec<Handle> = m.parameters.iter().map(|p| p.handle).chain(m.actions.iter().map(|a| a.handle)).collect();
    let all = members(d, name);
    visibility(d, name, |controlled, states| {
        let mut s = VisibilityState { name: state.trim().to_string(), ..Default::default() };
        match shows {
            NewState::Like(from) => {
                if let Some(like) = states.get(state_at(states, from)?) {
                    (s.visible, s.active) = (like.visible.clone(), like.active.clone());
                }
            }
            NewState::HideAll => {}
            NewState::ShowAll => {
                // Objects no state controls are shown in all of them already.
                s.visible = all.iter().copied().filter(|h| controlled.contains(h)).collect();
                s.active = elements;
            }
        }
        if shows == NewState::HideAll {
            // Everything can be hidden only once the states control everything.
            let known: HashSet<Handle> = controlled.iter().copied().collect();
            for h in all.iter().filter(|h| !known.contains(h)) {
                controlled.push(*h);
                states.iter_mut().for_each(|s| s.visible.push(*h));
            }
        }
        states.push(s);
        Ok(())
    })
}

pub fn rename_state(d: &mut Drawing, name: &str, state: &str, new: &str) -> Result<()> {
    let mut old = String::new();
    visibility(d, name, |_, states| {
        let i = state_at(states, state)?;
        if let Some(s) = states.get_mut(i) {
            old = std::mem::replace(&mut s.name, new.trim().to_string());
        }
        Ok(())
    })?;
    // Lookup tables name states by their name.
    let m = model(d, name);
    let is_state = |n: i32| m.parameters.iter().any(|p| p.node == n && matches!(p.kind, ParameterKind::Visibility { .. }));
    for a in &m.actions {
        let ActionKind::Lookup { columns, rows } = &a.kind else { continue };
        let mut rows = rows.clone();
        for (i, _) in columns.iter().enumerate().filter(|(_, c)| is_state(c.node)) {
            for cell in rows.iter_mut().filter_map(|r| r.get_mut(i)).filter(|c| c.eq_ignore_ascii_case(&old)) {
                *cell = new.trim().to_string();
            }
        }
        if (ActionKind::Lookup { columns: columns.clone(), rows: rows.clone() }) != a.kind {
            set_lookup(d, name, a.node, columns, &rows)?;
        }
    }
    Ok(())
}

pub fn remove_state(d: &mut Drawing, name: &str, state: &str) -> Result<()> {
    let m = model(d, name);
    let is_state = |n: i32| m.parameters.iter().any(|p| p.node == n && matches!(p.kind, ParameterKind::Visibility { .. }));
    let used = m.actions.iter().any(|a| match &a.kind {
        ActionKind::Lookup { columns, rows } => {
            let at: Vec<usize> = columns.iter().enumerate().filter(|(_, c)| is_state(c.node)).map(|(i, _)| i).collect();
            rows.iter().any(|r| at.iter().any(|i| r.get(*i).is_some_and(|c| c.eq_ignore_ascii_case(state.trim()))))
        }
        _ => false,
    });
    if used {
        return Err(format!("\"{}\" is used by a lookup table; change the table first.", state.trim()));
    }
    visibility(d, name, |_, states| {
        let i = state_at(states, state)?;
        if states.len() == 1 {
            return Err("A block with a visibility parameter needs at least one state.".into());
        }
        states.remove(i);
        Ok(())
    })
}

/// Put the visibility states in the order `names` says (every one of them): the first is the one
/// a new reference shows.
pub fn order_states(d: &mut Drawing, name: &str, names: &[String]) -> Result<()> {
    visibility(d, name, |_, states| {
        let mut left = states.clone();
        let mut out = Vec::new();
        for n in names {
            out.push(left.remove(state_at(&left, n)?));
        }
        if !left.is_empty() {
            return Err("The order must name every visibility state once.".into());
        }
        *states = out;
        Ok(())
    })
}

/// Show or hide objects, parameters and actions `handles` of block `name` in visibility states
/// `in_states` (all of them for `None`).
pub fn set_visible(d: &mut Drawing, name: &str, in_states: Option<&[String]>, handles: &[Handle], show: bool) -> Result<()> {
    let own: HashSet<Handle> = members(d, name).into_iter().collect();
    let m = model(d, name);
    let elements: HashSet<Handle> = m.parameters.iter().map(|p| p.handle).chain(m.actions.iter().map(|a| a.handle)).collect();
    let mut seen = HashSet::new();
    let handles: Vec<Handle> = handles.iter().copied().filter(|h| seen.insert(*h)).collect();
    if let Some(h) = handles.iter().find(|h| !own.contains(h) && !elements.contains(h)) {
        return Err(format!("Object {} is not one of the block's.", h.hex()));
    }
    visibility(d, name, |controlled, states| {
        let chosen: HashSet<usize> = match in_states {
            None => (0..states.len()).collect(),
            Some(names) => names.iter().map(|n| state_at(states, n)).collect::<Result<_>>()?,
        };
        let known: HashSet<Handle> = controlled.iter().copied().collect();
        let picked: HashSet<Handle> = handles.iter().copied().collect();
        for h in handles.iter().filter(|h| own.contains(h) && !known.contains(h)) {
            // Shown in every state until now.
            controlled.push(*h);
            states.iter_mut().for_each(|s| s.visible.push(*h));
        }
        for (_, s) in states.iter_mut().enumerate().filter(|(i, _)| chosen.contains(i)) {
            s.visible.retain(|h| !picked.contains(h));
            s.active.retain(|h| !picked.contains(h));
            if show {
                s.visible.extend(handles.iter().filter(|h| own.contains(h)));
                s.active.extend(handles.iter().filter(|h| elements.contains(h)));
            }
        }
        Ok(())
    })
}

/// New objects, parameters and actions `handles` of block `name` belong to visibility state
/// `state` alone, as AutoCAD has it for what is drawn while one is current. Nothing for a block
/// without states.
pub fn appear(d: &mut Drawing, name: &str, state: &str, handles: &[Handle]) -> Result<()> {
    if handles.is_empty() || !model(d, name).parameters.iter().any(|p| matches!(p.kind, ParameterKind::Visibility { .. })) {
        return Ok(());
    }
    set_visible(d, name, None, handles, false)?;
    set_visible(d, name, Some(&[state.to_string()]), handles, true)
}

/// A grip of a block's parameter, as the Block Editor lists it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockGrip {
    pub node: i32,
    pub parameter: i32,
    pub part: GripPart,
    /// "End Grip".
    pub name: String,
    pub at: Vec3,
    /// While the block is inserted, Ctrl goes to the next grip that cycles (BCYCLEORDER).
    pub cycles: bool,
    /// Its place in that order, when it was given one.
    pub order: Option<i32>,
}

/// The grips of block `name`'s parameters.
pub fn block_grips(d: &Drawing, name: &str) -> Vec<BlockGrip> {
    let m = model(d, name);
    let objects: HashMap<Handle, &ForeignObject> = super::ObjectIndex::new(d).0;
    let handles: HashMap<i32, Handle> = m.grip_objects.iter().copied().collect();
    let mut out = Vec::new();
    for p in &m.parameters {
        for s in grip_slots(&p.kind, 4) {
            let Some(node) = p.grips.get(s.slot).copied().filter(|n| *n != 0) else { continue };
            let Some(o) = handles.get(&node).and_then(|h| objects.get(h)) else { continue };
            let secs = super::sections(&o.tags);
            let mut c = super::Cursor::new(super::section(&secs, "AcDbBlockGrip"));
            let (at, cycles, order) = (c.point(1010), c.int(280) != 0, c.int(93));
            let name = super::Cursor::new(super::section(&secs, "AcDbBlockElement")).string(300);
            out.push(BlockGrip { node, parameter: p.node, part: s.part, name, at, cycles, order: (order >= 0).then_some(order) });
        }
    }
    out
}

/// Say which grips of block `name` cycle while it is inserted, in order (BCYCLEORDER); the rest
/// don't.
pub fn set_cycle(d: &mut Drawing, name: &str, order: &[i32]) -> Result<()> {
    let all = block_grips(d, name);
    let mut seen = HashSet::new();
    if let Some(n) = order.iter().find(|n| !all.iter().any(|g| g.node == **n) || !seen.insert(**n)) {
        return Err(format!("{n} is not a grip of the block, or is in the order twice."));
    }
    let g = graph(d, name)?;
    for grip in &all {
        let place = order.iter().position(|n| *n == grip.node);
        let Some(h) = g.object(grip.node) else { continue };
        let Some(o) = foreign(d).objects.iter_mut().find(|o| o.handle == h) else { continue };
        let own = o.tags.iter().position(|t| t.code == 100 && t.value.eq_ignore_ascii_case("AcDbBlockGrip")).unwrap_or(o.tags.len());
        for (code, v) in [(280, i32::from(place.is_some()).to_string()), (93, place.map_or("-1".into(), |p| p.to_string()))] {
            if let Some(t) = o.tags.iter_mut().skip(own).find(|t| t.code == code) {
                t.value = v;
            }
        }
    }
    Ok(())
}

/// Give block `to` a copy of block `from`'s parameters and actions, about the same objects (BSAVEAS).
/// Its own, if it had any, go.
pub fn copy_dynamic(d: &mut Drawing, from: &str, to: &str) -> Result<()> {
    clear(d, to);
    let Some(xdict) = block_xdict(d, from) else { return Ok(()) };
    let parts: Vec<ForeignObject> = {
        let objects = super::ObjectIndex::new(d);
        match super::graph_members(&objects.0, xdict) {
            Some(p) => p.into_iter().cloned().collect(),
            None => return Ok(()),
        }
    };
    let old = graph(d, from)?;
    let new = graph_or_new(d, to)?;
    let map: HashMap<Handle, Handle> = parts.iter().map(|o| (o.handle, d.new_handle())).chain([(old.handle, new.handle)]).collect();
    let owner = block_xdict(d, to).unwrap_or_default();
    for mut o in parts {
        o.handle = map.get(&o.handle).copied().unwrap_or(o.handle);
        for t in o.tags.iter_mut().filter(|t| matches!(t.code, 5 | 330..=369 | 1005)) {
            if let Some(h) = Handle::parse_hex(&t.value).and_then(|h| map.get(&h)) {
                t.value = h.hex();
            }
        }
        add_object(d, o);
    }
    let g = old.renamed(new.handle, owner, |h| map.get(&h).copied().unwrap_or(h));
    save(d, &g);
    Ok(())
}

/// Take block `name`'s parameters and actions away.
fn clear(d: &mut Drawing, name: &str) {
    let Some(xdict) = block_xdict(d, name) else { return };
    let mut gone: HashSet<Handle> = HashSet::new();
    {
        let objects = super::ObjectIndex::new(d);
        if let (Some(g), Some(parts)) = (super::evaluation_graph(&objects.0, xdict), super::graph_members(&objects.0, xdict)) {
            gone.insert(g.handle);
            gone.extend(parts.iter().map(|o| o.handle));
        }
    }
    let f = foreign(d);
    f.objects.retain(|o| !gone.contains(&o.handle));
    if let Some(x) = f.objects.iter_mut().find(|o| o.handle == xdict)
        && let Some(at) = x.tags.iter().position(|t| t.code == 3 && t.value.eq_ignore_ascii_case("ACAD_ENHANCEDBLOCK"))
    {
        x.tags.drain(at..(at + 2).min(x.tags.len()));
    }
}

/// Finish a block whose parameters or objects changed (BSAVE): its lists name only what it has,
/// its objects show what its first visibility state shows, and they and its record carry the
/// tags that pair them with their copies.
pub fn finish(d: &mut Drawing, name: &str) {
    if !super::is_dynamic_block_in(d, &super::ObjectIndex::new(d), name) {
        return;
    }
    prune(d, name);
    let m = model(d, name);
    for a in &m.actions {
        // The points in a stretch's frame, as its objects are now.
        let ActionKind::Stretch { frame, vertices, .. } = &a.kind else { continue };
        let now = |h: Handle| object(d, name, h).map(|e| stretched(e, frame));
        if vertices.iter().any(|(h, was)| now(*h).is_some_and(|n| n != *was)) {
            // One Forja can't change keeps the lists it has.
            let _ = change_action(d, name, a.node, &ActionChange { kind: Some(a.kind.clone()), ..Default::default() });
        }
    }
    let Some(b) = d.block(name).cloned() else { return };
    let shown = super::apply::shown(&m, &super::apply::all(&m, &Default::default()));
    let mut b = (*b).clone();
    let change: Vec<Handle> = b.entities.iter().filter(|e| shown.get(&e.handle).is_some_and(|v| *v != e.common.visible)).map(|e| e.handle).collect();
    for h in change {
        b.entities.modify(h, |e| e.common.visible = !e.common.visible);
    }
    let true_name = b.name.clone();
    let key = d.blocks.keys().find(|k| k.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string());
    d.blocks.insert(key, std::sync::Arc::new(b));
    let tags = super::apply::tag_elements(d, name);
    let x = &mut foreign(d).records.entry(record_key(name)).or_default().xdata;
    let has = |x: &[RawTag], app: &str| x.iter().any(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(app));
    if !has(x, "AcDbDynamicBlockTrueName") {
        x.extend([tag(1001, "AcDbDynamicBlockTrueName"), tag(1000, true_name)]);
    }
    if let Some(at) = x.iter().position(|t| t.code == 1001 && t.value.eq_ignore_ascii_case("AcDbBlockRepETag")) {
        if let Some(t) = x.iter_mut().skip(at + 1).take_while(|t| t.code != 1001).find(|t| t.code == 1071) {
            t.value = tags.to_string();
        }
    } else {
        x.extend([tag(1001, "AcDbBlockRepETag"), tag(1070, "1"), tag(1071, tags.to_string())]);
    }
}

/// Put block `name`'s parameters and actions back as drawing `was` has them (the block is still
/// about the same objects).
pub fn restore_dynamic(d: &mut Drawing, was: &Drawing, name: &str) {
    clear(d, name);
    let key = record_key(name);
    let Some(record) = was.foreign.records.get(&key) else { return };
    let mut back: Vec<ForeignObject> = Vec::new();
    if let Some(xdict) = record.xdict {
        let objects = super::ObjectIndex::new(was);
        back.extend(objects.0.get(&xdict).map(|o| (*o).clone()));
        if let (Some(g), Some(parts)) = (super::evaluation_graph(&objects.0, xdict), super::graph_members(&objects.0, xdict)) {
            back.push(g.clone());
            back.extend(parts.into_iter().cloned());
        }
    }
    let theirs: HashSet<Handle> = back.iter().map(|o| o.handle).collect();
    let f = foreign(d);
    f.objects.retain(|o| !theirs.contains(&o.handle));
    f.objects.extend(back);
    f.records.insert(key, record.clone());
}

/// Work out again what the references to block `name` show, with the values each was given, once
/// the block has changed (BSAVE). Only those in the model and the layouts: a reference inside
/// another block keeps what it shows.
pub fn refresh(d: &mut Drawing, name: &str) {
    let dynamic = super::is_dynamic_block_in(d, &super::ObjectIndex::new(d), name);
    let m = model(d, name);
    let inserts: Vec<(Handle, String)> = (d.model.iter().chain(d.layouts.iter().flat_map(|l| l.entities.iter())))
        .filter_map(|e| match &e.kind {
            crate::EntityKind::Insert(i) if i.block.starts_with("*U") => Some((e.handle, i.block.clone())),
            _ => None,
        })
        .collect();
    for (h, shows) in inserts {
        if !dynamic {
            super::apply::undynamic(d, h, &shows, name);
            continue;
        }
        let Some(r) = super::reference(d, h).filter(|r| r.definition.eq_ignore_ascii_case(name)) else { continue };
        // A visibility state that is gone becomes the first one.
        let gone = m.parameters.iter().find_map(|p| match (&p.kind, r.values.get(&p.node)) {
            (ParameterKind::Visibility { states, .. }, Some(super::Value::Text { value })) => {
                let first = states.first().filter(|_| !states.iter().any(|s| s.name.eq_ignore_ascii_case(value)))?;
                Some((p.node, first.name.clone()))
            }
            _ => None,
        });
        // One that can't be worked out keeps what it shows.
        let _ = super::apply::again(d, h, name, &r.values, gone);
    }
}

/// The references of `d`'s model and layouts are the ones drawing `from` has: give `d` the values
/// and the anonymous blocks `from` keeps for them (they may have changed there since `d` was
/// copied from it).
pub fn carry_references(d: &mut Drawing, from: &Drawing) {
    let mut taken: Vec<(Handle, String, HashSet<Handle>)> = Vec::new();
    for e in from.model.iter().chain(from.layouts.iter().flat_map(|l| l.entities.iter())) {
        let crate::EntityKind::Insert(i) = &e.kind else { continue };
        if let Some(rep) = super::apply::representation(from, e.handle) {
            taken.push((e.handle, i.block.clone(), super::apply::owned(from, rep)));
        }
    }
    let mine: HashSet<Handle> = taken.iter().filter_map(|t| Some(super::apply::owned(d, super::apply::representation(d, t.0)?))).flatten().collect();
    let theirs: HashSet<Handle> =
        taken.iter().flat_map(|t| t.2.iter().copied()).chain(taken.iter().filter_map(|t| from.foreign.entities.get(&t.0)?.xdict)).collect();
    let f = foreign(d);
    f.objects.retain(|o| !mine.contains(&o.handle) && !theirs.contains(&o.handle));
    f.objects.extend(from.foreign.objects.iter().filter(|o| theirs.contains(&o.handle)).cloned());
    for (h, shows, _) in taken {
        if let Some(x) = from.foreign.entities.get(&h) {
            foreign(d).entities.insert(h, x.clone());
        }
        let Some(b) = from.blocks.get(&shows).filter(|_| shows.starts_with('*')) else { continue };
        let key = record_key(&shows);
        if let Some(x) = from.foreign.records.get(&key) {
            foreign(d).records.insert(key, x.clone());
        }
        for e in b.entities.iter() {
            if let Some(x) = from.foreign.entities.get(&e.handle) {
                foreign(d).entities.insert(e.handle, x.clone());
            }
        }
        d.blocks.insert(shows, b.clone());
    }
}

/// How many grips a parameter `kind` can have.
pub fn grip_choices(kind: &ParameterKind) -> &'static [usize] {
    grip_counts(kind)
}

/// The points of a parameter that have (or can have) a grip, and that a move or a stretch can
/// follow.
pub fn places(kind: &ParameterKind) -> Vec<(GripPart, Vec3)> {
    grip_slots(kind, 4).into_iter().map(|s| (s.part, s.at)).collect()
}

/// What block `name`'s objects that visibility states control show in its first state.
pub fn first_state(d: &Drawing, name: &str) -> HashMap<Handle, bool> {
    let m = model(d, name);
    super::apply::shown(&m, &super::apply::all(&m, &Default::default()))
}

/// `kind` moved by `by` (from the Block Editor's coordinates to the block's, or back).
pub fn moved(kind: &ParameterKind, by: Vec3) -> ParameterKind {
    let mut k = kind.clone();
    match &mut k {
        ParameterKind::Linear { base, end, .. }
        | ParameterKind::Polar { base, end, .. }
        | ParameterKind::Xy { base, end, .. }
        | ParameterKind::Alignment { base, end }
        | ParameterKind::Flip { base, end, .. } => (*base, *end) = (*base + by, *end + by),
        ParameterKind::Rotation { base, end, zero, .. } => (*base, *end, *zero) = (*base + by, *end + by, *zero + by),
        ParameterKind::Point { at, .. }
        | ParameterKind::Visibility { at, .. }
        | ParameterKind::Lookup { at, .. }
        | ParameterKind::BasePoint { at } => *at = *at + by,
        ParameterKind::Other { .. } => {}
    }
    k
}

/// Action `kind` moved by `by`: a stretch's frame.
pub fn moved_action(kind: &ActionKind, by: Vec3) -> ActionKind {
    let mut k = kind.clone();
    if let ActionKind::Stretch { frame, .. } = &mut k {
        frame.iter_mut().for_each(|p| *p += by.xy());
    }
    k
}

/// Where parameter `node` of block `name` shows its label: on its dimension line for a distance
/// (for two, that point is both on the horizontal one's height and the vertical one's side).
pub fn label_at(d: &Drawing, name: &str, node: i32) -> Option<Vec3> {
    let m = model(d, name);
    let p = m.parameters.iter().find(|p| p.node == node)?;
    let x = extras(d, p);
    let [off, side] = x.label_offset;
    let at = match &p.kind {
        ParameterKind::Linear { base, end, .. } | ParameterKind::Polar { base, end, .. } => {
            let u = *end - *base;
            let len = u.len().max(1e-12);
            (*base + *end) * 0.5 + Vec3::new(-u.y, u.x, 0.0) * (off / len)
        }
        ParameterKind::Rotation { base, end, zero, .. } => {
            let (a, b) = ((*zero - *base).xy().angle(), (*end - *base).xy().angle());
            let turn = (b - a).rem_euclid(std::f64::consts::TAU);
            let dir = a + turn / 2.0;
            let r = if off > 0.0 { off } else { (*end - *base).len() };
            *base + Vec3::new(dir.cos(), dir.sin(), 0.0) * r
        }
        ParameterKind::Xy { base, end, .. } => Vec3::new(base.x.max(end.x) + side, base.y.min(end.y) + off, 0.0),
        ParameterKind::Flip { .. } | ParameterKind::Point { .. } => x.label_at,
        ParameterKind::Visibility { at, .. } | ParameterKind::Lookup { at, .. } => *at,
        _ => return None,
    };
    at.is_finite().then_some(at)
}
