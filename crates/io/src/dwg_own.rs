//! Opening a DWG with Nodalia's own reader (`forja-dwg`).
//!
//! What it read becomes DXF groups, the same ones a DXF of the drawing has, and goes through the
//! DXF reader: one place decides what a group means to Forja, whichever way the file came in.
//!
//! The own reader opens a file only when it lost nothing the other one (`nodalia-dwg`) would
//! give Forja; [`why_not`] says what is missing otherwise, and that file goes the other way.

mod dynamic;
mod entities;
mod groups;
mod linked;
mod names;
mod objects;
mod proxy;
mod tables;
#[cfg(test)]
#[cfg(not(any(target_arch = "wasm32", all(target_os = "freebsd", target_arch = "aarch64"))))]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use forja_dwg::Drawing;
use forja_dwg::entity::{Entity, UnderlayKind};
use forja_dwg::objects::ObjectData;
use forja_dwg::xdata::{XData, XItem};
use nodalia_dxf::Tag;

use groups::{Groups, hex};
use names::Names;

/// Which reader opened a DWG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DwgReader {
    /// Nodalia's own (`forja-dwg`).
    Own,
    /// The bridge (`nodalia-dwg`), and why the own reader did not.
    Bridge(String),
}

/// What the own reader read, or why the bridge has to open the file.
pub(crate) fn read(bytes: &[u8]) -> Result<Drawing, String> {
    let mut d = forja_dwg::read(bytes).map_err(|e| e.to_string())?;
    if !d.binary_modelers.is_empty() {
        // Keep the low-level reader lossless. Only the DXF projection needs
        // text. Abandon the entire projection on any unsupported record.
        let mut budget = 64 * 1024 * 1024usize;
        for body in std::mem::take(&mut d.binary_modelers) {
            let text = body.sat_text(d.version).ok_or_else(|| format!("unsupported inline {} {:X}", body.kind, body.common.handle))?;
            budget = budget.checked_sub(text.len()).ok_or("modeler text budget exceeded")?;
            d.entities.push(Entity::Modeler { common: body.common, kind: body.kind, text, history: body.history });
        }
        d.entities.sort_by_key(|e| e.common().handle);
    }
    match why_not(&d) {
        Some(why) => Err(why),
        None => Ok(d),
    }
}

/// Kinds the own reader leaves out and the bridge does not give Forja either: opening the file
/// with one or the other makes no difference to them. Each was found in real files to have no
/// record at all in what the bridge makes of them; anything not here sends the file to the bridge.
const NOT_GIVEN: &[&str] = &["VP_ENT_HDR", "ACSH_SUBENT_MATERIAL_CLASS", "SPATIAL_INDEX", "TABLETEMPLATE", "AcDbAssocActionBodyTestDXF"];

/// What of the drawing the own reader did not read that the other one could have, if anything.
fn why_not(d: &Drawing) -> Option<String> {
    if let Some(e) = &d.header_error {
        return Some(format!("header variables: {e}"));
    }
    if let Some((h, e)) = d.damaged.first() {
        return Some(format!("{} damaged objects, the first {}: {e}", d.damaged.len(), hex(*h)));
    }
    if !d.orphans.is_empty() {
        return Some(format!("{} vertices or attributes without their entity", d.orphans.len()));
    }
    let mut left: Vec<&str> = d.skipped.keys().map(|c| kind_name(d, *c)).filter(|kind| !NOT_GIVEN.contains(kind)).collect();
    left.sort_unstable();
    left.dedup();
    if !left.is_empty() {
        return Some(format!("does not read {}", left.join(", ")));
    }
    // Before R2013 a DXF needs text modeler data. Saving inline SAB as
    // an external section there would silently drop the body.
    if let Some(body) = d.binary_modelers.first() {
        return Some(format!("binary modeler data in {} {:X} requires conversion", body.kind, body.common.handle));
    }
    for entity in &d.entities {
        let Entity::StoredModeler { common, history, .. } = entity else { continue };
        if !d.modeler_data.contains_key(&common.handle) {
            return Some(format!("missing modeler body {:X}", common.handle));
        }
        if let Some(h) = history
            && !d.objects.get(h).is_some_and(|o| {
                o.owner == Some(common.handle) && matches!(&o.data, ObjectData::Record(record) if record.kind == "ACSH_HISTORY_CLASS")
            })
        {
            return Some(format!("missing solid history {h:X}"));
        }
    }
    if d.classes.iter().any(|c| matches!(c.dxf_name.as_str(), "PDFUNDERLAY" | "DGNUNDERLAY")) {
        for entity in &d.entities {
            let Entity::Underlay(u) = entity else { continue };
            let kind = match u.kind {
                UnderlayKind::Dgn => "DGNDEFINITION",
                UnderlayKind::Pdf => "PDFDEFINITION",
            };
            let target = d.objects.get(&u.definition).map(|o| &o.data);
            if !matches!(target, Some(ObjectData::Record(record)) if record.kind == kind) {
                return Some(format!("missing {kind} for underlay {:X}", u.common.handle));
            }
        }
    }
    if let Some(reason) = linked::unresolved(d) {
        return Some(reason);
    }
    if let Some(reason) = dynamic::unresolved(d) {
        return Some(reason);
    }
    d.named_objects().is_none().then(|| "no dictionary of named objects".to_string())
}

/// What to tell the person of the kinds left out, as the bridge does of those it leaves out.
pub(crate) fn left_out(d: &Drawing) -> Option<String> {
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for (code, n) in &d.skipped {
        *kinds.entry(kind_name(d, *code)).or_default() += n;
    }
    for body in &d.binary_modelers {
        *kinds.entry(body.kind).or_default() += 1;
    }
    // Part of the file's own bookkeeping: saving writes it anew.
    kinds.remove("VP_ENT_HDR");
    let total: usize = kinds.values().sum();
    let kinds: Vec<String> = kinds.iter().map(|(kind, n)| format!("{kind} × {n}")).collect();
    let (objects, was) = if total == 1 { ("object", "was") } else { ("objects", "were") };
    (total > 0).then(|| {
        format!(
            "DWG: {total} {objects} of types Forja doesn't keep {was} left out ({}); saving over the original file would lose them",
            kinds.join(", ")
        )
    })
}

/// The DXF name of a type code of the file.
fn kind_name(d: &Drawing, code: u16) -> &str {
    let class = d.classes.iter().find(|c| c.number == code).map(|c| c.dxf_name.as_str());
    class.or_else(|| forja_dwg::object::type_name(code)).unwrap_or("an unknown kind")
}

/// The drawing as the groups of a DXF file.
pub(crate) fn tags(d: &Drawing) -> Vec<Tag> {
    let names = Names::new(d);
    let mut g = Groups::default();
    section(&mut g, "HEADER", |g| tables::header(g, &names, d));
    section(&mut g, "CLASSES", |g| tables::classes(g, d));
    section(&mut g, "TABLES", |g| tables::tables(g, &names, d));
    let content = Content::new(d);
    // The model and the current sheet have their entities in a section of their own.
    let shown = |name: &str| name.eq_ignore_ascii_case("*Model_Space") || name.eq_ignore_ascii_case("*Paper_Space");
    let blocks: Vec<_> = tables::in_order(d, 48, d.blocks.keys().copied()).into_iter().filter_map(|h| d.blocks.get(&h)).collect();
    section(&mut g, "BLOCKS", |g| {
        for b in &blocks {
            let name = names.block(Some(b.handle));
            let paper = is_sheet(name);
            tables::block_begin(g, &names, d, b, paper);
            if !shown(name) {
                content.write(g, &names, b.handle, paper);
            }
            tables::block_end(g, &names, d, b, paper);
        }
    });
    section(&mut g, "ENTITIES", |g| {
        for b in blocks.iter().filter(|b| shown(names.block(Some(b.handle)))) {
            content.write(g, &names, b.handle, is_sheet(names.block(Some(b.handle))));
        }
    });
    let root = d.objects.values().find(|o| o.owner.is_none() && d.dictionary(o.handle).is_some()).map_or(0, |o| o.handle);
    section(&mut g, "OBJECTS", |g| objects::objects(g, &names, d, root));
    if !d.modeler_data.is_empty() {
        section(&mut g, "ACDSDATA", |g| modeler_store(g, d));
    }
    g.s(0, "EOF");
    g.0
}

// The existing DXF reader carries this section through edits and filters
// records of deleted entities at save time. Emit only the geometry schema.
fn modeler_store(g: &mut Groups, d: &Drawing) {
    g.i(70, 2);
    g.i(71, 2);
    g.s(0, "ACDSSCHEMA");
    g.i(90, 1);
    g.s(1, "AcDb3DSolid_ASM_Data");
    g.s(2, "AcDbDs::ID");
    g.i(280, 10);
    g.i(91, 8);
    g.s(2, "ASM_Data");
    g.i(280, 15);
    g.i(91, 0);
    for (&handle, bytes) in &d.modeler_data {
        g.s(0, "ACDSRECORD");
        g.i(90, 1);
        g.s(2, "AcDbDs::ID");
        g.i(280, 10);
        g.h(320, Some(handle));
        g.s(2, "ASM_Data");
        g.i(280, 15);
        g.i(94, bytes.len() as i64);
        binary(g, 310, bytes);
    }
}

fn is_sheet(name: &str) -> bool {
    name.get(..12).is_some_and(|n| n.eq_ignore_ascii_case("*Paper_Space"))
}

fn section(g: &mut Groups, name: &str, body: impl FnOnce(&mut Groups)) {
    g.s(0, "SECTION");
    g.s(2, name);
    body(g);
    g.s(0, "ENDSEC");
}

/// The reactors and the extension dictionary of a record.
fn links(g: &mut Groups, reactors: &[u64], dictionary: Option<u64>) {
    if !reactors.is_empty() {
        g.s(102, "{ACAD_REACTORS");
        reactors.iter().for_each(|h| g.h(330, Some(*h)));
        g.s(102, "}");
    }
    if dictionary.is_some() {
        g.s(102, "{ACAD_XDICTIONARY");
        g.h(360, dictionary);
        g.s(102, "}");
    }
}

/// Extended data. That of an application the file does not register has no name to go under.
fn xdata(g: &mut Groups, names: &Names, blocks: &[XData]) {
    for x in blocks {
        let Some(app) = names.app(x.app) else { continue };
        g.s(1001, app);
        for item in &x.items {
            match item {
                XItem::Text(s) => g.s(1000, s),
                XItem::Open => g.s(1002, "{"),
                XItem::Close => g.s(1002, "}"),
                XItem::Layer(h) => g.s(1003, names.layer(Some(*h))),
                XItem::Binary(b) => binary(g, 1004, b),
                XItem::Handle(h) => g.h(1005, Some(*h)),
                XItem::Point(code, p) => g.p(i32::from(*code), *p),
                XItem::Real(code, v) => g.n(i32::from(*code), *v),
                XItem::Short(v) => g.i(1070, *v),
                XItem::Long(v) => g.i(1071, *v),
            }
        }
    }
}

/// Binary data, in groups of up to 127 bytes.
fn binary(g: &mut Groups, code: i32, data: &[u8]) {
    for chunk in data.chunks(127) {
        g.s(code, chunk.iter().map(|b| format!("{b:02X}")).collect::<String>());
    }
}

/// The entities of each block, in the order they are drawn.
struct Content<'a> {
    of: BTreeMap<u64, Vec<&'a Entity>>,
}

impl<'a> Content<'a> {
    fn new(d: &'a Drawing) -> Self {
        let by_handle: HashMap<u64, &Entity> = d.entities.iter().map(|e| (e.common().handle, e)).collect();
        let mut placed = HashSet::new();
        let mut of: BTreeMap<u64, Vec<&Entity>> = BTreeMap::new();
        for b in d.blocks.values() {
            let list = of.entry(b.handle).or_default();
            if b.entities.is_empty() {
                // The 2000 format links them from the first to the last.
                let mut at = b.first;
                while let Some(h) = at.filter(|h| placed.insert(*h)) {
                    let Some(e) = by_handle.get(&h) else { break };
                    list.push(e);
                    at = e.common().next.filter(|_| b.last != Some(h));
                }
            } else {
                list.extend(b.entities.iter().filter(|h| placed.insert(**h)).filter_map(|h| by_handle.get(h)));
            }
        }
        // Those a broken chain leaves out go last, where they say they belong.
        let space = |paper: bool| {
            let name = if paper { "*Paper_Space" } else { "*Model_Space" };
            d.blocks.values().find(|b| b.name.eq_ignore_ascii_case(name)).map(|b| b.handle)
        };
        let (model, sheet) = (space(false), space(true));
        for e in d.entities.iter().filter(|e| !placed.contains(&e.common().handle)) {
            let c = e.common();
            if let Some(h) = c.owner.or(if c.paper_space { sheet } else { model }) {
                of.entry(h).or_default().push(e);
            }
        }
        Self { of }
    }

    fn write(&self, g: &mut Groups, names: &Names, block: u64, paper: bool) {
        // A file does not number its viewports; the first is the sheet itself.
        let mut sheet = 0;
        for e in self.of.get(&block).into_iter().flatten() {
            sheet += i64::from(matches!(e, Entity::Viewport(_)));
            entities::entity(g, names, e, Some(block), paper, sheet);
        }
    }
}
