// SPDX-License-Identifier: MIT OR Apache-2.0
//! Forja's own DWG reader, written from the Open Design Alliance's public specification.
//!
//! It is a work in progress: it reads the 2000, 2004, 2007, 2010, 2013 and 2018 formats: the
//! container, header variables, symbol tables, the entities Forja draws and the objects around
//! them. `forja-io` opens a file with it when nothing the bridge in `nodalia-dwg` would give is
//! missing; everything else (older versions, other objects, writing) still goes through the bridge. See the crate README for what is and is not covered.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod bits;
pub mod codepage;
pub mod crc;
mod data_store;
pub mod entity;
pub mod error;
pub mod file;
mod lz;
mod lz21;
pub mod object;
pub mod objects;
mod pages;
mod pages21;
pub mod proxy;
pub mod records;
pub mod table;
pub mod vars;
pub mod version;
pub mod xdata;

pub use error::{Error, Result};

use std::collections::{BTreeMap, BTreeSet};

use entity::{Chain, Common, Entity, Insert, Part};
use object::{Attachment, Decoded, Links};
use objects::{Dictionary, Object, ObjectData, Table};
use table::{AppId, Block, DimStyle, Layer, Linetype, TextStyle, Ucs, View, Vport};
use vars::{Value, Vars};
use version::Version;

/// The version codes this reader decodes.
pub const SUPPORTED_VERSIONS: [&str; 6] = ["AC1015", "AC1018", "AC1021", "AC1024", "AC1027", "AC1032"];

/// The DWG version code at the start of `bytes` (such as `AC1032`), if they look like a DWG file.
pub fn version(bytes: &[u8]) -> Option<&str> {
    let head = bytes.get(..6)?;
    (head.starts_with(b"AC10") && head.get(4..6)?.iter().all(u8::is_ascii_digit)).then(|| std::str::from_utf8(head).ok()).flatten()
}

/// What reading every object of a drawing gave.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    /// The version of the format the file is in.
    pub version: Version,
    /// The code page number the file declares.
    pub codepage: u16,
    /// The maintenance version of the program that wrote the file.
    pub maintenance: u8,
    /// The header variables, by name without the `$`.
    pub header: Vars,
    /// Why the header variables stop short, when they do: `header` has those before the damage.
    pub header_error: Option<Error>,
    /// The document's properties.
    pub summary: file::Summary,
    /// The classes the file defines.
    pub classes: Vec<file::Class>,
    /// The entities this reader decodes, in object-map (handle) order; polylines and inserts hold
    /// their vertices and attributes.
    pub entities: Vec<Entity>,
    /// Inline SAB bodies, in object-map order. Use `BinaryModeler::sat_text` for supported DXF layouts.
    pub binary_modelers: Vec<entity::BinaryModeler>,
    /// R2013+ geometry by owning entity. Populated by [`read`] from the separate data store.
    pub modeler_data: BTreeMap<u64, Vec<u8>>,
    /// The layers, by handle.
    pub layers: BTreeMap<u64, Layer>,
    /// The block definitions, by block header handle.
    pub blocks: BTreeMap<u64, Block>,
    /// The line types, by handle.
    pub linetypes: BTreeMap<u64, Linetype>,
    /// The text styles, by handle.
    pub text_styles: BTreeMap<u64, TextStyle>,
    /// The dimension styles, by handle.
    pub dim_styles: BTreeMap<u64, DimStyle>,
    /// The applications extended data belongs to, by handle.
    pub app_ids: BTreeMap<u64, AppId>,
    /// The viewport configurations' tiles.
    pub vports: Vec<Vport>,
    /// The named views.
    pub views: Vec<View>,
    /// The named coordinate systems.
    pub ucss: Vec<Ucs>,
    /// The other objects, by handle: dictionaries, layouts, groups…
    pub objects: BTreeMap<u64, Object>,
    /// The symbol tables, by type code.
    pub tables: BTreeMap<u16, Table>,
    /// What ties each table record to the rest of the drawing, by its handle.
    pub links: BTreeMap<u64, Links>,
    /// The BLOCK, ENDBLK and SEQEND entities, by handle: their type code and common properties.
    pub markers: BTreeMap<u64, (u16, Common)>,
    /// The name each BLOCK entity has, by its handle. A paper space can have its number here and
    /// not in its block record.
    pub begin_names: BTreeMap<u64, String>,
    /// The highest handle in the file.
    pub last_handle: u64,
    /// Objects of types not decoded yet, counted by type code.
    pub skipped: BTreeMap<u16, usize>,
    /// Vertices and attributes no polyline or insert claims, by handle.
    pub orphans: Vec<u64>,
    /// Objects that were present but damaged: their handle and the reason.
    pub damaged: Vec<(u64, Error)>,
}

impl Drawing {
    /// The layer an entity is on, if its layer handle resolves to a decoded layer.
    pub fn layer_of(&self, entity: &Entity) -> Option<&Layer> {
        self.layers.get(&entity.common().layer?)
    }

    /// The block definition an insert refers to, if its handle resolves to a decoded block.
    pub fn block_of(&self, insert: &Insert) -> Option<&Block> {
        self.blocks.get(&insert.block?)
    }

    /// The entities inside the block definition with this header handle (not model space).
    pub fn entities_of_block(&self, block: u64) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.common().owner == Some(block))
    }

    /// The dictionary with this handle.
    pub fn dictionary(&self, handle: u64) -> Option<&Dictionary> {
        match &self.objects.get(&handle)?.data {
            ObjectData::Dictionary(d) => Some(d),
            _ => None,
        }
    }

    /// The dictionary the drawing's named objects are in: the one nothing owns.
    pub fn named_objects(&self) -> Option<&Dictionary> {
        self.objects.values().filter(|o| o.owner.is_none()).find_map(|o| match &o.data {
            ObjectData::Dictionary(d) => Some(d),
            _ => None,
        })
    }

    /// Give each polyline its vertices and each insert its attributes. They are linked from first
    /// to last, or listed; those a broken link leaves out follow in handle order.
    fn attach_parts(&mut self, mut parts: BTreeMap<u64, Part>) {
        let mut by_owner: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (handle, part) in &parts {
            if let Some(owner) = part.common().owner {
                by_owner.entry(owner).or_default().push(*handle);
            }
        }
        for entity in &mut self.entities {
            let Some(chain) = entity.chain() else { continue };
            let owner = entity.common().handle;
            // Every step takes its part out of the map, so a loop of links ends.
            let mut take = |handle: u64| parts.get(&handle).is_some_and(|p| p.common().owner == Some(owner)).then(|| parts.remove(&handle)).flatten();
            let mut found = Vec::new();
            match chain {
                Chain::Links { first, last } => {
                    let mut at = *first;
                    while let Some((handle, part)) = at.and_then(|h| Some((h, take(h)?))) {
                        at = part.common().next.filter(|_| *last != Some(handle));
                        found.push(part);
                    }
                }
                Chain::List(handles) => found.extend(handles.iter().filter_map(|h| take(*h))),
            }
            found.extend(by_owner.remove(&owner).unwrap_or_default().into_iter().filter_map(take));
            for part in found {
                let handle = part.common().handle;
                if !entity.attach(part) {
                    self.orphans.push(handle);
                }
            }
        }
        self.orphans.extend(parts.into_keys());
    }

    /// Say which entity comes before and after each one, from the lists later versions keep in the
    /// blocks instead.
    fn link_entities(&mut self) {
        let mut around: BTreeMap<u64, (Option<u64>, Option<u64>)> = BTreeMap::new();
        for block in self.blocks.values() {
            for pair in block.entities.windows(2) {
                if let [a, b] = pair {
                    around.entry(*a).or_default().1 = Some(*b);
                    around.entry(*b).or_default().0 = Some(*a);
                }
            }
        }
        let entities = self.entities.iter_mut().map(Entity::common_mut);
        for common in entities.chain(self.binary_modelers.iter_mut().map(|m| &mut m.common)) {
            if let Some((previous, next)) = around.get(&common.handle) {
                (common.previous, common.next) = (*previous, *next);
            }
        }
    }
}

/// Read a drawing from DWG bytes. Only the versions in [`SUPPORTED_VERSIONS`] are decoded so far;
/// any other fails with [`Error::UnsupportedVersion`] so the caller can fall back to another reader.
pub fn read(bytes: &[u8]) -> Result<Drawing> {
    let (contents, pages) = file::Contents::with_pages(bytes)?;
    let mut drawing = read_contents(&contents);
    drop(contents);
    if let Some(pages) = pages {
        let mut owners = BTreeSet::new();
        for entity in &drawing.entities {
            if let Entity::StoredModeler { common, .. } = entity
                && !owners.insert(common.handle)
            {
                return Err(Error::Invalid("duplicate modeler entity"));
            }
        }
        if !owners.is_empty() {
            drawing.modeler_data = data_store::read(&pages.modeler_store()?, owners)?;
        }
    }
    Ok(drawing)
}

/// Decode the object map and list damage. Use [`read`] for the separate R2013+ modeler section.
pub fn read_contents(contents: &file::Contents<'_>) -> Drawing {
    let format = object::Format { version: contents.version, codepage: contents.codepage };
    let mut d = Drawing {
        version: format.version,
        codepage: format.codepage,
        maintenance: contents.maintenance,
        classes: contents.classes.clone(),
        summary: contents.summary.clone(),
        ..Drawing::default()
    };
    d.header_error = vars::read_header(&contents.variables, format, &mut d.header).err();
    if let Some(metric) = contents.measurement {
        d.header.insert("MEASUREMENT", Value::Int(i64::from(metric)));
    }
    d.last_handle = contents.objects.iter().map(|o| o.handle).max().unwrap_or(0);
    let template_code = d.classes.iter().find(|c| !c.is_entity && c.dxf_name == "TABLETEMPLATE").map(|c| c.number);
    let mut templates = BTreeSet::new();
    let mut deferred_histories = BTreeMap::new();
    let mut styles = Vec::new();
    let mut parts = BTreeMap::new();
    for at in &contents.objects {
        let decoded = object::decode_linked(&contents.data, *at, &contents.classes, format).map(|(decoded, links)| {
            match links {
                Some(Attachment::Symbol(links)) => {
                    d.links.insert(at.handle, links);
                }
                Some(Attachment::Template(target)) => styles.push((at.handle, target)),
                Some(Attachment::DeferredHistory(owner)) => {
                    deferred_histories.insert(at.handle, owner);
                }
                None => {}
            }
            decoded
        });
        match decoded {
            Ok(Decoded::Entity(e)) => d.entities.push(e),
            Ok(Decoded::BinaryModeler(m)) => d.binary_modelers.push(*m),
            Ok(Decoded::Part(p)) => {
                parts.insert(at.handle, p);
            }
            Ok(Decoded::Marker(code, common, name)) => {
                d.markers.insert(at.handle, (code, *common));
                if let Some(name) = name {
                    d.begin_names.insert(at.handle, name);
                }
            }
            Ok(Decoded::Table(t)) => {
                d.tables.insert(t.code, t);
            }
            Ok(Decoded::Layer(x)) => {
                d.layers.insert(x.handle, x);
            }
            Ok(Decoded::Block(x)) => {
                d.blocks.insert(x.handle, x);
            }
            Ok(Decoded::Linetype(x)) => {
                d.linetypes.insert(x.handle, x);
            }
            Ok(Decoded::TextStyle(x)) => {
                d.text_styles.insert(x.handle, x);
            }
            Ok(Decoded::DimStyle(x)) => {
                d.dim_styles.insert(x.handle, x);
            }
            Ok(Decoded::AppId(x)) => {
                d.app_ids.insert(x.handle, x);
            }
            Ok(Decoded::Vport(x)) => d.vports.push(x),
            Ok(Decoded::View(x)) => d.views.push(x),
            Ok(Decoded::Ucs(x)) => d.ucss.push(x),
            Ok(Decoded::Object(x)) => {
                d.objects.insert(x.handle, x);
            }
            Ok(Decoded::Skipped(code)) => {
                if Some(code) == template_code {
                    templates.insert(at.handle);
                }
                *d.skipped.entry(code).or_insert(0) += 1;
            }
            Err(e) => d.damaged.push((at.handle, e)),
        }
    }
    // The template contents remain in the omission report. Accept a style
    // only when its link points to a framed TABLETEMPLATE in this drawing.
    for (style, target) in styles {
        if !templates.contains(&target) {
            d.damaged.push((style, Error::Invalid("unresolved table template")));
        }
    }
    for body in &d.binary_modelers {
        let Some(history) = body.history else { continue };
        let resolved = d.objects.get(&history).is_some_and(|o| {
            o.owner == Some(body.common.handle) && matches!(&o.data, ObjectData::Record(record) if record.kind == "ACSH_HISTORY_CLASS")
        });
        // An unsupported history still sends the drawing to the bridge.
        // Its framed handle and owner distinguish it from a broken link.
        if !resolved && deferred_histories.get(&history) != Some(&body.common.handle) {
            d.damaged.push((body.common.handle, Error::Invalid("unresolved solid history")));
        }
    }
    d.attach_parts(parts);
    if format.version >= Version::R2004 {
        d.link_entities();
    }
    d
}
