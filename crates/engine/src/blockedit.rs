//! The Block Editor's state (BEDIT). While it is open, the drawing's tab shows the block's objects
//! as its model space, moved so that the block's base point is at the origin, and every command
//! edits them as it would any drawing. The drawing itself waits, untouched, with its undo history,
//! selection and views: BSAVE writes the objects back into the block definition (so every
//! reference shows them), BCLOSE puts the drawing back. The commands are in
//! `cmd::blocks::bedit`.
//!
//! Layer, style and block table changes made in the editor belong to the drawing too, as in
//! AutoCAD: saving keeps the editor's tables and only puts back what is the drawing's own (its
//! model and paper space objects, groups, constraints, tiled viewports and hidden objects).
//!
//! The editor can also open on the drawing itself ([`CURRENT_DRAWING`], AutoCAD's
//! `<Current Drawing>`): a dynamic block's own drawing, whose model space holds the block's
//! objects and authoring elements. Its objects are edited where they are; BSAVE keeps the
//! changes as the drawing's, BCLOSE without saving puts the drawing back as it was.

use std::sync::Arc;

use forja_doc::dynblock::author::BlockGrip;
use forja_doc::dynblock::{self, Action, ActionKind, Parameter, ParameterKind, author};
use forja_doc::{Drawing, EntityKind, EntityStore, Handle};
use forja_geom::{Mat3, Vec2, Vec3};

use crate::{DocState, EngineError, Result, Snapshot};

/// The undo step a save into the block records in the drawing.
const UNDO_LABEL: &str = "Block Editor";

/// The name the Block Editor gives the drawing itself (BEDIT `<Current Drawing>`).
pub const CURRENT_DRAWING: &str = "<Current Drawing>";

/// A parameter as the Block Editor shows it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementParameter {
    #[serde(flatten)]
    pub parameter: Parameter,
    /// Where its label is.
    pub label_at: Option<Vec3>,
}

/// What makes a block dynamic, as the Block Editor shows it
/// ([`DocState::block_author_elements`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockElements {
    pub parameters: Vec<ElementParameter>,
    pub actions: Vec<Action>,
    pub grips: Vec<BlockGrip>,
    /// The visibility state shown and every state's name, when the block has any.
    pub state: Option<String>,
    pub states: Vec<String>,
}

impl BlockElements {
    /// Every place an element is drawn at: a zoom to the extents shows them all.
    pub fn points(&self) -> Vec<Vec2> {
        let mut points: Vec<Vec2> = Vec::new();
        for p in &self.parameters {
            match &p.parameter.kind {
                ParameterKind::Linear { base, end, .. }
                | ParameterKind::Polar { base, end, .. }
                | ParameterKind::Xy { base, end, .. }
                | ParameterKind::Rotation { base, end, .. }
                | ParameterKind::Alignment { base, end }
                | ParameterKind::Flip { base, end, .. } => points.extend([base.xy(), end.xy()]),
                ParameterKind::Point { at, .. }
                | ParameterKind::Visibility { at, .. }
                | ParameterKind::Lookup { at, .. }
                | ParameterKind::BasePoint { at } => points.push(at.xy()),
                ParameterKind::Other { .. } => {}
            }
            points.extend(p.label_at.map(|at| at.xy()));
        }
        points.extend(self.grips.iter().map(|g| g.at.xy()));
        for a in &self.actions {
            points.push(a.at.xy());
            if let ActionKind::Stretch { frame, .. } = &a.kind {
                points.extend(frame);
            }
        }
        points
    }
}

/// Whether block `name` (or `*Model_Space`, a drawing's own) carries dynamic block data from
/// another program: parameters and actions in the `ACAD_ENHANCEDBLOCK` dictionary of its
/// BLOCK_RECORD table entry.
pub fn has_dynamic_data(d: &Drawing, name: &str) -> bool {
    let key = ("BLOCK_RECORD".to_string(), name.to_ascii_uppercase());
    let Some(xdict) = d.foreign.records.get(&key).and_then(|x| x.xdict) else { return false };
    d.foreign.objects.iter().any(|o| o.handle == xdict && o.tags.iter().any(|t| t.code == 3 && t.value.eq_ignore_ascii_case("ACAD_ENHANCEDBLOCK")))
}

/// Whether drawing `d` has authoring elements: it is a dynamic block's own drawing, its model
/// space carrying the block's parameters and actions (AutoCAD offers to open it in the Block
/// Editor).
pub fn has_authoring_elements(d: &Drawing) -> bool {
    has_dynamic_data(d, "*Model_Space")
}

/// The Block Editor open in a drawing.
#[derive(Clone, Debug)]
pub struct BlockEdit {
    /// The block being edited, as the drawing names it.
    pub name: String,
    /// The drawing outside the editor: its drawing, undo history, selection and views, put back
    /// by BCLOSE. Its own `block_edit` is always `None`.
    pub host: Box<DocState>,
    /// The editor's drawing as last saved into the block; later changes are unsaved.
    pub saved: Arc<Drawing>,
    /// The block's objects as the drawing has them (block coordinates): objects left unchanged in
    /// the editor are saved back exactly as they were.
    original: EntityStore,
    /// The block's base point, at the origin in the editor.
    base: Vec2,
    /// The editor is open on the drawing itself ([`CURRENT_DRAWING`]).
    pub current: bool,
}

/// Why a block can't be opened in the Block Editor, if it can't.
pub fn refusal(d: &Drawing, name: &str) -> Option<String> {
    let Some(b) = d.block(name) else { return Some(format!("Block \"{name}\" not found.")) };
    if b.xref_path.is_some() {
        return Some(format!("\"{}\" is an external reference; open its drawing (XOPEN) to edit it.", b.name));
    }
    if b.anonymous || b.name.starts_with('*') {
        return Some(format!("\"{}\" is an anonymous block made by another object; it can't be edited in the Block Editor.", b.name));
    }
    None
}

/// `store` moved by `m`, objects in the same order with the same handles.
fn moved(store: &EntityStore, m: &Mat3) -> EntityStore {
    let mut out = EntityStore::new();
    for e in store.iter() {
        let mut e = (**e).clone();
        e.kind.transform(m);
        out.push(e);
    }
    out
}

/// Whether any object of `store` refers to block `name`, directly or through nested blocks of `d`.
fn refers_to(d: &Drawing, store: &EntityStore, name: &str) -> bool {
    let mut todo: Vec<String> = store.iter().filter_map(|e| if let EntityKind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None }).collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(b) = todo.pop() {
        if b.eq_ignore_ascii_case(name) {
            return true;
        }
        if seen.insert(b.to_ascii_uppercase())
            && let Some(blk) = d.block(&b)
        {
            todo.extend(blk.entities.iter().filter_map(|e| if let EntityKind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None }));
        }
    }
    false
}

/// The header variable of the editor's drawing with the visibility state shown in it (undone with
/// the drawing; the drawing saved doesn't have it).
const STATE: &str = "FORJA_BVSTATE";

/// The element tag a saved dynamic block's object has, which pairs it with its copies.
const ETAG: &str = "AcDbBlockRepETag";

/// `e` as the block has it but for what saving the block gives it: `was`'s element tag, and
/// whether its first visibility state shows it.
fn with_tag(e: &mut forja_doc::Entity, was: &forja_doc::Entity) {
    let has = |e: &forja_doc::Entity| e.common.xdata.iter().any(|t| t.code == 1001 && t.value.eq_ignore_ascii_case(ETAG));
    if has(e) || !has(was) {
        return;
    }
    let mut inside = false;
    for t in &was.common.xdata {
        if t.code == 1001 {
            inside = t.value.eq_ignore_ascii_case(ETAG);
        }
        if inside {
            e.common.xdata.push(t.clone());
        }
    }
}

/// Show every object of the editor's drawing `d` that visibility states of block `name` control:
/// which of them are seen is the current state's to say.
fn show_controlled(d: &mut Drawing, name: &str) {
    let hidden: Vec<Handle> = author::first_state(d, name).into_keys().filter(|h| d.model.get(*h).is_some_and(|e| !e.common.visible)).collect();
    for h in hidden {
        d.model.modify(h, |e| e.common.visible = true);
    }
}

impl BlockEdit {
    /// The block's base point, which is the origin of the editor: add it to a point of the
    /// editor for the block's own coordinates.
    pub fn base(&self) -> Vec2 {
        self.base
    }

    /// The block whose parameters and actions the editor edits (`*Model_Space`: the drawing's own).
    pub fn definition(&self) -> &str {
        if self.current { "*Model_Space" } else { &self.name }
    }

    /// The editor's objects in block coordinates, ready to be the block's: unchanged objects are
    /// the block's own, the others are moved back from the editor's origin to the base point.
    fn block_objects(&self, editor: &Drawing) -> EntityStore {
        if self.base == Vec2::ZERO && editor.model.same_as(&self.original) {
            return editor.model.clone();
        }
        let (to_editor, back) = (Mat3::translate(-self.base), Mat3::translate(self.base));
        let mut out = EntityStore::new();
        for e in editor.model.iter() {
            let unchanged = self.original.get(e.handle).filter(|o| {
                let mut shown = (***o).clone();
                if self.base != Vec2::ZERO {
                    shown.kind.transform(&to_editor);
                }
                shown.common.visible = e.common.visible;
                let mut e = (**e).clone();
                with_tag(&mut e, o);
                shown == e
            });
            let mut kept = unchanged.map_or_else(|| (**e).clone(), |o| (**o).clone());
            kept.common.visible = e.common.visible;
            if unchanged.is_none() {
                if self.base != Vec2::ZERO {
                    kept.kind.transform(&back);
                }
                if let Some(o) = self.original.get(e.handle) {
                    with_tag(&mut kept, o);
                }
            }
            out.push(kept);
        }
        out
    }

    /// The drawing with the editor's objects saved into block `name` (the edited block, or a new
    /// name for BSAVEAS), from `editor`, the editor's drawing.
    pub fn compose(&self, editor: &Drawing, name: &str) -> Result<Drawing> {
        // The drawing itself: the editor's drawing is the drawing.
        if self.current {
            if !name.eq_ignore_ascii_case(CURRENT_DRAWING) {
                return Err(EngineError::Other("The current drawing can't be saved as a block from the Block Editor; use WBLOCK or BLOCK.".into()));
            }
            let mut d = editor.clone();
            let name = self.definition();
            author::prune(&mut d, name);
            for (h, visible) in author::first_state(&d, name) {
                if d.model.get(h).is_some_and(|e| e.common.visible != visible) {
                    d.model.modify(h, |e| e.common.visible = visible);
                }
            }
            d.hidden_objects = self.host.doc.hidden_objects.clone();
            d.header.vars.remove(STATE);
            return Ok(d);
        }
        if refers_to(editor, &editor.model, name) {
            return Err(EngineError::Other(format!("Block \"{name}\" can't contain a reference to itself.")));
        }
        let host = &self.host.doc;
        let mut d = editor.clone();
        d.bump_handseed(Handle(host.handseed.saturating_sub(1)));
        d.header.vars.remove(STATE);
        // When saving a copy, the source keeps its last saved definition. The editor's own
        // table entry can still be the one from before BSAVE; the copy gets the edited data.
        if !name.eq_ignore_ascii_case(&self.name) {
            restore_saved_definition(&mut d, host, &self.name);
        }
        d.model = host.model.clone();
        d.layouts = host.layouts.clone();
        d.groups = host.groups.clone();
        d.constraints = host.constraints.clone();
        d.vports = host.vports.clone();
        d.hidden_objects = host.hidden_objects.clone();
        let entities = self.block_objects(editor);
        // The edited block's properties (the editor's definition, else the drawing's): the objects
        // are placed for its base point, also when saved under another name (BSAVEAS).
        let template = editor.block(&self.name).or_else(|| host.block(&self.name));
        let mut b = match template {
            Some(b) => (**b).clone(),
            None => forja_doc::Block::new(name),
        };
        // Block names are case-insensitive: an existing block keeps its name's spelling.
        let key = d.blocks.keys().find(|k| k.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string());
        if !b.name.eq_ignore_ascii_case(name) {
            b.name = key.clone();
        }
        b.base.x = self.base.x;
        b.base.y = self.base.y;
        b.entities = entities;
        d.blocks.insert(key.clone(), Arc::new(b));
        if !name.eq_ignore_ascii_case(&self.name) {
            copy_as(&mut d, host, &self.name, &key)?;
        }
        author::carry_references(&mut d, host);
        author::finish(&mut d, &key);
        author::refresh(&mut d, &key);
        Ok(d)
    }
}

/// Block `name` gets the parameters and actions `d` has for block `was`, which gets back those the
/// drawing `saved` has.
fn copy_as(d: &mut Drawing, saved: &Drawing, was: &str, name: &str) -> Result<()> {
    author::copy_dynamic(d, was, name).map_err(EngineError::Other)?;
    author::restore_dynamic(d, saved, was);
    Ok(())
}

/// Keep the source block's saved objects and metadata when the edited objects are saved as a copy.
/// Without a saved source, drop the empty definition an editor description may have created.
fn restore_saved_definition(d: &mut Drawing, host: &Drawing, name: &str) {
    match host.block(name) {
        Some(h) => {
            let key = d.blocks.keys().find(|key| key.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| h.name.clone());
            d.blocks.insert(key, h.clone());
        }
        None => d.blocks.retain(|k, b| !(k.eq_ignore_ascii_case(name) && b.entities.is_empty())),
    }
}

impl DocState {
    /// The drawing as a file saves it: outside the Block Editor's changes while it is open.
    pub fn drawing(&self) -> &Arc<Drawing> {
        match &self.block_edit {
            Some(be) => &be.host.doc,
            None => &self.doc,
        }
    }
    /// [`DocState::drawing`], to change it (a save's file version).
    pub fn drawing_arc_mut(&mut self) -> &mut Arc<Drawing> {
        match &mut self.block_edit {
            Some(be) => &mut be.host.doc,
            None => &mut self.doc,
        }
    }
    /// The block the Block Editor is editing, when it is open.
    pub fn block_editor(&self) -> Option<&str> {
        self.block_edit.as_ref().map(|b| b.name.as_str())
    }
    /// The Block Editor has changes not yet saved into the block.
    pub fn block_unsaved(&self) -> bool {
        self.block_edit.as_ref().is_some_and(|b| !Arc::ptr_eq(&b.saved, &self.doc))
    }
    /// The drawing to keep for recovery (autosave): with the Block Editor's unsaved changes in the
    /// block, so a crash doesn't lose them. An error when the editor's changes can't be put in the
    /// block (it would contain itself): the host drawing alone would lose them.
    pub fn recovery_drawing(&self) -> Result<Arc<Drawing>> {
        match &self.block_edit {
            Some(be) if self.block_unsaved() => be.compose(&self.doc, &be.name).map(Arc::new),
            Some(be) => Ok(be.host.doc.clone()),
            None => Ok(self.doc.clone()),
        }
    }

    /// Open the Block Editor on block `name` (BEDIT).
    /// With `create`, a name no block has yet starts a new, empty block, which BSAVE creates.
    pub fn open_block_editor(&mut self, name: &str, create: bool) -> Result<()> {
        if let Some(open) = self.block_editor() {
            return Err(EngineError::Other(format!("The Block Editor is already open on \"{open}\"; close it first (BCLOSE).")));
        }
        if name.trim().eq_ignore_ascii_case(CURRENT_DRAWING) {
            let host = Box::new(self.clone());
            let editor = self.doc.clone();
            if dynblock::dynamic_block(&editor, "*Model_Space").is_some() {
                show_controlled(Arc::make_mut(&mut self.doc), "*Model_Space");
            }
            self.enter_block_editor(BlockEdit {
                name: CURRENT_DRAWING.into(),
                host,
                saved: editor,
                original: EntityStore::new(),
                base: Vec2::ZERO,
                current: true,
            });
            return Ok(());
        }
        let block = match self.doc.block(name) {
            None if create => Arc::new(forja_doc::Block::new(name)),
            _ => {
                if let Some(why) = refusal(&self.doc, name) {
                    return Err(EngineError::Other(why));
                }
                self.doc.block(name).cloned().ok_or_else(|| EngineError::Other(format!("Block \"{name}\" not found.")))?
            }
        };
        let base = block.base.xy();
        let mut d = (*self.doc).clone();
        d.model = if base == Vec2::ZERO { block.entities.clone() } else { moved(&block.entities, &Mat3::translate(-base)) };
        // The drawing's own groups, constraints and hidden objects stay with it.
        d.groups.clear();
        d.constraints.clear();
        d.hidden_objects.clear();
        show_controlled(&mut d, &block.name);
        let host = Box::new(self.clone());
        let editor = Arc::new(d);
        self.doc = editor.clone();
        self.enter_block_editor(BlockEdit { name: block.name.clone(), host, saved: editor, original: block.entities.clone(), base, current: false });
        Ok(())
    }

    /// Start editing in the Block Editor `be` (the drawing is already the editor's): a fresh
    /// undo history, nothing selected, nothing for OOPS, model space.
    fn enter_block_editor(&mut self, be: BlockEdit) {
        self.undo.clear();
        self.redo.clear();
        self.undo_ctl = Default::default();
        self.erased = Default::default();
        self.selection.clear();
        self.previous_selection.clear();
        self.space = forja_doc::Space::Model;
        self.mspace = None;
        self.tiles = Default::default();
        self.views.clear();
        self.view_history.clear();
        self.block_edit = Some(be);
        self.follow_block_state(None);
        // What opening it shows and hides isn't a change of the block.
        if let Some(be) = &mut self.block_edit {
            be.saved = self.doc.clone();
        }
        self.revision += 1;
    }

    /// The parameters and actions of the block the Block Editor is open on (block coordinates).
    pub fn block_elements(&self) -> Option<dynblock::DynamicBlock> {
        dynblock::dynamic_block(&self.doc, self.block_edit.as_ref()?.definition())
    }

    /// Everything BPARAMETER and BACTION made in the Block Editor, in its coordinates and with
    /// angles in degrees; `None` with it closed.
    pub fn block_author_elements(&self) -> Option<BlockElements> {
        let be = self.block_edit.as_ref()?;
        let (name, back) = (be.definition(), -be.base().to3(0.0));
        let m = self.block_elements().unwrap_or_default();
        let parameter = |p: Parameter| {
            let mut kind = author::moved(&p.kind, back);
            if let ParameterKind::Rotation { values, .. } | ParameterKind::Polar { angles: values, .. } = &mut kind {
                let limits = [&mut values.minimum, &mut values.maximum, &mut values.increment];
                limits.into_iter().chain(values.list.iter_mut()).for_each(|a| *a = a.to_degrees());
            }
            let label_at = author::label_at(&self.doc, name, p.node).map(|at| at + back);
            ElementParameter { parameter: Parameter { kind, ..p }, label_at }
        };
        let action = |a: Action| {
            let mut kind = author::moved_action(&a.kind, back);
            if let ActionKind::Move { angle_offset, .. } | ActionKind::Stretch { angle_offset, .. } = &mut kind {
                *angle_offset = angle_offset.to_degrees();
            }
            Action { kind, at: a.at + back, ..a }
        };
        let mut grips = author::block_grips(&self.doc, name);
        grips.iter_mut().for_each(|g| g.at = g.at + back);
        let (state, states) = self.block_states().unzip();
        Some(BlockElements {
            parameters: m.parameters.into_iter().map(parameter).collect(),
            actions: m.actions.into_iter().map(action).collect(),
            grips,
            state,
            states: states.into_iter().flatten().map(|v| v.name).collect(),
        })
    }

    /// Change the parameters and actions of the block the Block Editor is open on: `change` gets
    /// the editor's drawing with the block as it would be saved, and the block's name.
    pub fn author<T>(&mut self, change: impl FnOnce(&mut Drawing, &str) -> std::result::Result<T, String>) -> Result<T> {
        let be = self.block_edit.as_ref().ok_or_else(|| EngineError::Other("The Block Editor is not open.".into()))?;
        let name = be.definition().to_string();
        let mut d = (*self.doc).clone();
        let mut had = None;
        if !be.current {
            let key = d.blocks.keys().find(|k| k.eq_ignore_ascii_case(&name)).cloned().unwrap_or_else(|| name.clone());
            let block = d.blocks.get(&key).cloned();
            let mut b = block.as_ref().map_or_else(|| forja_doc::Block::new(&name), |b| (**b).clone());
            b.entities = be.block_objects(&self.doc);
            d.blocks.insert(key.clone(), Arc::new(b));
            had = Some((key, block));
        }
        let out = change(&mut d, &name).map_err(EngineError::Other)?;
        // The definition in the editor's tables stays as it was: saving writes it.
        match had {
            Some((key, Some(b))) => {
                d.blocks.insert(key, b);
            }
            Some((key, None)) => {
                d.blocks.remove(&key);
            }
            None => {}
        }
        self.doc = Arc::new(d);
        Ok(out)
    }

    /// The visibility states of the block in the Block Editor and the one shown, if it has any.
    pub fn block_states(&self) -> Option<(String, Vec<dynblock::VisibilityState>)> {
        let states = self.block_elements()?.parameters.into_iter().find_map(|p| match p.kind {
            ParameterKind::Visibility { states, .. } => Some(states),
            _ => None,
        })?;
        let name = self.doc.header.str(STATE, "");
        let current = states.iter().find(|s| s.name.eq_ignore_ascii_case(&name)).or_else(|| states.first())?.name.clone();
        Some((current, states))
    }

    /// Show visibility state `name` in the Block Editor.
    pub(crate) fn show_block_state(&mut self, name: &str) {
        Arc::make_mut(&mut self.doc).header.set_str(STATE, name);
        self.follow_block_state(None);
    }

    /// After a command in the Block Editor (`before`: the drawing it started from): what it drew
    /// belongs to the visibility state shown, what it erased leaves the block's actions and
    /// states, and only what the state shows is seen (all of it with BVMODE 1).
    pub(crate) fn follow_block_state(&mut self, before: Option<&Arc<Drawing>>) {
        let Some(name) = self.block_edit.as_ref().map(|b| b.definition().to_string()) else { return };
        if !has_dynamic_data(&self.doc, &name) {
            return;
        }
        if let Some(b) = before {
            if Arc::ptr_eq(b, &self.doc) {
                return;
            }
            let state = self.block_states().map(|s| s.0);
            let new: Vec<Handle> = match &state {
                Some(_) => self.doc.model.iter().map(|e| e.handle).filter(|h| b.model.get(*h).is_none()).collect(),
                None => Vec::new(),
            };
            let erased = b.model.iter().any(|e| self.doc.model.get(e.handle).is_none());
            if erased || !new.is_empty() {
                // A list that can't be read stays as it is.
                let _ = self.author(|d, n| {
                    author::prune(d, n);
                    author::appear(d, n, state.as_deref().unwrap_or_default(), &new)
                });
            }
        }
        let mut hidden = self.doc.hidden_objects.clone();
        let controlled = author::first_state(&self.doc, &name);
        hidden.retain(|h| !controlled.contains_key(h));
        if let Some((current, states)) = self.block_states().filter(|_| self.doc.header.i64("BVMODE", 0) == 0) {
            let shown = states.iter().find(|s| s.name == current).map(|s| &s.visible[..]).unwrap_or_default();
            let shown: std::collections::HashSet<Handle> = shown.iter().copied().collect();
            hidden.extend(controlled.keys().filter(|h| !shown.contains(h) && self.doc.model.get(**h).is_some()));
        }
        if hidden != self.doc.hidden_objects {
            Arc::make_mut(&mut self.doc).hidden_objects = hidden;
        }
    }

    /// Show what the current visibility state hides, while BVSHOW asks which of it to show.
    pub(crate) fn show_every_state(&mut self) {
        let Some(name) = self.block_edit.as_ref().map(|b| b.definition().to_string()) else { return };
        let controlled = author::first_state(&self.doc, &name);
        Arc::make_mut(&mut self.doc).hidden_objects.retain(|h| !controlled.contains_key(h));
    }

    /// The objects of the Block Editor the visibility state shown hides, seen dimmed (BVMODE 1).
    pub fn dimmed_objects(&self) -> Vec<Handle> {
        if self.block_edit.is_none() || self.doc.header.i64("BVMODE", 0) == 0 {
            return Vec::new();
        }
        let Some((current, states)) = self.block_states() else { return Vec::new() };
        let shown = states.iter().find(|s| s.name == current).map(|s| &s.visible[..]).unwrap_or_default();
        let name = self.block_edit.as_ref().map(|b| b.definition().to_string()).unwrap_or_default();
        author::first_state(&self.doc, &name).into_keys().filter(|h| !shown.contains(h)).collect()
    }

    /// Save the Block Editor's objects into the block (BSAVE), or into a new block `as_name`
    /// (BSAVEAS), which the editor then edits. One undo step in the drawing.
    pub fn save_block_editor(&mut self, as_name: Option<&str>) -> Result<()> {
        let Some(be) = &self.block_edit else { return Err(EngineError::Other("The Block Editor is not open.".into())) };
        let name = as_name.unwrap_or(&be.name).to_string();
        let d = be.compose(&self.doc, &name)?;
        let original = d.block(&name).map(|b| b.entities.clone()).unwrap_or_default();
        let name = d.block(&name).map(|b| b.name.clone()).unwrap_or(name);
        // When BSAVEAS saves the block under another name, the editor's drawing and each undo and
        // redo step get the block as saved and the edited block as the drawing has it, so a later
        // save and the description shown start from them after an undo too.
        if !name.eq_ignore_ascii_case(&be.name)
            && let Some(b) = d.block(&name).cloned()
        {
            let was = be.name.clone();
            let reconcile = |doc: &mut Arc<Drawing>| {
                let editor = Arc::make_mut(doc);
                restore_saved_definition(editor, &d, &was);
                editor.blocks.retain(|k, _| !k.eq_ignore_ascii_case(&name));
                editor.blocks.insert(name.clone(), b.clone());
                editor.bump_handseed(Handle(d.handseed.saturating_sub(1)));
                copy_as(editor, &d, &was, &name)
            };
            // Steps whose parameters can't be copied would come back without them.
            let mut current = self.doc.clone();
            reconcile(&mut current)?;
            self.doc = current;
            for step in self.undo.iter_mut().chain(self.redo.iter_mut()) {
                reconcile(&mut step.doc)?;
            }
        }
        // Handles the save gave out aren't free in the editor either, now or after an undo.
        for doc in std::iter::once(&mut self.doc).chain(self.undo.iter_mut().chain(self.redo.iter_mut()).map(|s| &mut s.doc)) {
            if doc.handseed < d.handseed {
                Arc::make_mut(doc).handseed = d.handseed;
            }
        }
        let editor = self.doc.clone();
        let Some(be) = &mut self.block_edit else { return Ok(()) };
        let before = be.host.doc.clone();
        let selection = be.host.selection.clone();
        be.host.push_undo(Snapshot { label: UNDO_LABEL.into(), doc: before, selection });
        be.host.doc = Arc::new(d);
        be.host.revision += 1;
        be.original = original;
        be.saved = editor;
        be.name = name;
        self.revision += 1;
        Ok(())
    }

    /// Close the Block Editor (BCLOSE), saving its changes into the block first when `save`.
    pub fn close_block_editor(&mut self, save: bool) -> Result<()> {
        if self.block_edit.is_none() {
            return Err(EngineError::Other("The Block Editor is not open.".into()));
        }
        if save && self.block_unsaved() {
            self.save_block_editor(None)?;
        }
        let Some(be) = self.block_edit.take() else { return Ok(()) };
        let host = *be.host;
        self.doc = host.doc;
        self.undo = host.undo;
        self.redo = host.redo;
        self.undo_ctl = host.undo_ctl;
        self.erased = host.erased;
        // The drawing comes back with nothing selected; Previous is what was selected before.
        self.selection.clear();
        self.previous_selection = if host.selection.is_empty() { host.previous_selection } else { host.selection };
        self.space = host.space;
        self.mspace = host.mspace;
        self.tiles = host.tiles;
        self.views = host.views;
        self.view_history = host.view_history;
        self.revision += 1;
        Ok(())
    }
}
