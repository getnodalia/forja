//! REFEDIT on an external reference: REFCLOSE writes the working set back into the referenced
//! drawing, whose previous version the save keeps as `.bak`, and reloads the reference.
//!
//! The host's copy of an xref is its model space, object for object and in the same order, so the
//! referenced drawing is read again when the edit is saved and only the objects that were changed,
//! erased or added are touched. Everything else in the file stays as it was. Nothing is written
//! when the file has changed since the edit started, when saving it would drop content, or when
//! the edit uses something the referenced drawing can't hold.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use forja_doc::{Block, Drawing, Entity, EntityKind, EntityStore, RefEdit, SourceFile, XrefStatus};

use super::super::xref::load::{self, Sym};
use super::{to_block, unchanged};
use crate::cmd::{bad, file};
use crate::{Result, Session};

fn stamp(bytes: &[u8]) -> (u64, u64) {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    (bytes.len() as u64, h.finish())
}

/// Whether the drawing at `path` is open in this session: saving that tab later would silently
/// undo what REFCLOSE wrote.
fn is_open(s: &Session, path: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let want = canon(path);
    s.docs.iter().any(|st| st.path.as_deref().is_some_and(|p| canon(Path::new(p)) == want))
}

/// What a save of `x` to `path` would leave out.
fn would_drop(x: &Drawing, path: &Path) -> Option<String> {
    let lost = if file::drops_unknown(path) {
        file::not_saved(x)
    } else {
        // DXF of 2013 and later has no place for the SAT text of some solids.
        forja_doc::foreign::sat_text_dropped(x)
    };
    (!lost.is_empty()).then(|| lost.iter().map(|(t, n)| format!("{n} {t}")).collect::<Vec<_>>().join(", "))
}

/// Check the model space of `x` against the host's copy of it, xref block `blk`.
fn mirrors(blk: &Block, x: &Drawing) -> bool {
    blk.entities.len() == x.model.len() && blk.entities.iter().zip(x.model.iter()).all(|(b, e)| load::adopted(e, &blk.name, b.handle) == **b)
}

/// REFEDIT picked a reference to xref `blk`: the file it can be saved back to.
pub(super) fn open(s: &Session, blk: &Block) -> Result<SourceFile> {
    let refuse = |why: String| Err(bad("refedit", format!("the external reference \"{}\" can't be edited in place: {why}", blk.name)));
    if blk.name.contains('|') {
        return refuse("it is nested in another external reference".into());
    }
    if blk.xref_status != XrefStatus::Loaded {
        return refuse("it is not loaded (-XREF Reload)".into());
    }
    let host = s.state().ok().and_then(|st| st.path.clone());
    let Some(path) = blk.xref_path.as_deref().and_then(|p| load::find(p, host.as_deref().map(Path::new), false).ok()) else {
        return refuse("its file was not found".into());
    };
    if is_open(s, &path) {
        return refuse(format!("{} is open; close it first", path.display()));
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
        return refuse(format!("{} is read-only", path.display()));
    }
    let (x, bytes) = match load::read_source(&path) {
        Ok(r) => r,
        Err(e) => return refuse(format!("{}: {e}", path.display())),
    };
    if !mirrors(blk, &x) {
        return refuse("its file has changed since it was loaded (-XREF Reload)".into());
    }
    if let Some(lost) = would_drop(&x, &path) {
        return refuse(format!("saving {} would drop {lost}; open it with XOPEN instead", path.display()));
    }
    let (len, hash) = stamp(&bytes);
    Ok(SourceFile { path: path.to_string_lossy().into_owned(), len, hash })
}

/// A drawing object on its way into the referenced drawing: the `key|` names become the file's
/// own, and the host symbols it uses are listed in `need`.
fn disown(e: &mut Entity, key: &str, need: &RefCell<Vec<(Sym, String)>>) {
    let prefix = format!("{key}|");
    if let EntityKind::Dimension(dm) = &mut e.kind {
        dm.block = None;
    }
    load::rename_refs(e, &|sym, n| {
        if load::has_prefix(n, &prefix) {
            return n.get(prefix.len()..).map(str::to_string);
        }
        if !load::shared(sym, n) {
            need.borrow_mut().push((sym, n.to_string()));
        }
        None
    });
}

/// Give `x` the host's symbol `name` when it has none of that name.
fn bring(x: &mut Drawing, host: &Drawing, key: &str, sym: Sym, name: &str) -> Result<()> {
    if name.contains('|') {
        return Err(bad("refclose", format!("\"{name}\" belongs to another external reference and can't be saved in {key}")));
    }
    let own = |n: &str| {
        let prefix = format!("{key}|");
        if load::has_prefix(n, &prefix) { n.get(prefix.len()..).unwrap_or(n).to_string() } else { n.to_string() }
    };
    let same = |n: &str| n.eq_ignore_ascii_case(name);
    match sym {
        // The drawing's own blocks arrive under `key|`, so this one is the host's: binding by name
        // could put another block, or none, in the file.
        Sym::Block => {
            return Err(bad(
                "refclose",
                format!("block \"{name}\" belongs to this drawing, not to {key}; remove it from the working set (REFSET) or discard the changes"),
            ));
        }
        Sym::Layer => {
            if let Some(l) = host.layers.iter().find(|l| same(&l.name)).filter(|_| !x.layers.iter().any(|l| same(&l.name))) {
                let mut l = l.clone();
                l.linetype = own(&l.linetype);
                let linetype = l.linetype.clone();
                x.layers.push(l);
                if !load::shared(Sym::Linetype, &linetype) {
                    bring(x, host, key, Sym::Linetype, &linetype)?;
                }
            }
        }
        Sym::Linetype => {
            if let Some(t) = host.linetypes.iter().find(|t| same(&t.name)).filter(|_| !x.linetypes.iter().any(|t| same(&t.name))) {
                x.linetypes.push(t.clone());
            }
        }
        Sym::Style => {
            if let Some(t) = host.text_styles.iter().find(|t| same(&t.name)).filter(|_| !x.text_styles.iter().any(|t| same(&t.name))) {
                x.text_styles.push(t.clone());
            }
        }
        Sym::DimStyle => {
            if let Some(t) = host.dim_styles.iter().find(|t| same(&t.name)).filter(|_| !x.dim_styles.iter().any(|t| same(&t.name))) {
                let mut t = t.clone();
                t.text_style = own(&t.text_style);
                let style = t.text_style.clone();
                x.dim_styles.push(t);
                bring(x, host, key, Sym::Style, &style)?;
            }
        }
        Sym::MLeaderStyle => {
            if let Some(t) = host.mleader_styles.iter().find(|t| same(&t.name)).filter(|_| !x.mleader_styles.iter().any(|t| same(&t.name))) {
                let mut t = t.clone();
                t.text_style = own(&t.text_style);
                let style = t.text_style.clone();
                x.mleader_styles.push(t);
                bring(x, host, key, Sym::Style, &style)?;
            }
        }
        Sym::TableStyle => {
            if let Some(t) = host.table_styles.iter().find(|t| same(&t.name)).filter(|_| !x.table_styles.iter().any(|t| same(&t.name))) {
                x.table_styles.push(t.clone());
            }
        }
    }
    Ok(())
}

/// The model space of `x` with the edit applied. `blk` is the host's copy of it.
fn apply(x: &mut Drawing, host: &Drawing, blk: &Block, r: &RefEdit) -> Result<EntityStore> {
    let inv = r.to_world.inverse().ok_or_else(|| bad("refclose", "the reference can't be inverted; use REFCLOSE Discard"))?;
    let need = RefCell::new(Vec::new());
    let mut out = EntityStore::new();
    let changed = |e: &Entity, handle| {
        let mut c = to_block(&inv, e, handle);
        disown(&mut c, &blk.name, &need);
        c
    };
    for (b, e) in blk.entities.iter().zip(x.model.iter()) {
        match r.items.iter().find(|i| i.source == Some(b.handle)) {
            // A working object the user erased leaves the drawing.
            Some(i) => match host.entity(i.copy) {
                Some(c) if unchanged(r, b, c) => out.push((**e).clone()),
                Some(c) => out.push(changed(c, e.handle)),
                None => {}
            },
            None => match r.released.iter().find(|y| y.handle == b.handle) {
                Some(y) => {
                    let mut c = y.clone();
                    c.handle = e.handle;
                    disown(&mut c, &blk.name, &need);
                    out.push(c);
                }
                None => out.push((**e).clone()),
            },
        }
    }
    for i in r.items.iter().filter(|i| i.source.is_none()) {
        if let Some(c) = host.entity(i.copy) {
            let h = x.new_handle();
            out.push(changed(c, h));
        }
    }
    for (sym, name) in need.into_inner() {
        bring(x, host, &blk.name, sym, &name)?;
    }
    Ok(out)
}

/// Write the edit into the referenced drawing `source` and take the objects added to it out of
/// `host`; returns the number of objects the file now has in model space.
pub(super) fn save(s: &Session, host: &mut Drawing, r: &RefEdit, source: &SourceFile) -> Result<usize> {
    let refuse = |why: String| Err(bad("refclose", format!("{why}; nothing was written (REFCLOSE Discard ends the edit)")));
    let path = Path::new(&source.path);
    let blk: Arc<Block> =
        host.block(&r.block).cloned().ok_or_else(|| bad("refclose", format!("xref \"{}\" is gone; use REFCLOSE Discard", r.block)))?;
    // A reload during the edit replaces the host's objects, and the edit no longer says which is which.
    let known = r.items.iter().filter_map(|i| i.source).chain(r.ghosts.iter().map(|g| g.1)).all(|h| blk.entities.get(h).is_some());
    if !known {
        return refuse(format!("xref \"{}\" was reloaded during the edit", r.block));
    }
    if is_open(s, path) {
        return refuse(format!("{} is open; close it first", source.path));
    }
    let (mut x, bytes) = match load::read_source(path) {
        Ok(v) => v,
        Err(e) => return refuse(format!("{}: {e}", source.path)),
    };
    if stamp(&bytes) != (source.len, source.hash) || !mirrors(&blk, &x) {
        return refuse(format!("{} has changed since REFEDIT", source.path));
    }
    let model = apply(&mut x, host, &blk, r)?;
    let n = model.len();
    x.model = model;
    // In the format of the file it came from: its own version, binary DXF staying binary.
    let opts = file::SaveAs { binary: nodalia_dxf::is_binary(&bytes), ..Default::default() };
    let written = file::write_bytes(&x, "refclose", &source.path, &opts)?;
    file::store(&source.path, &written)?;
    // Objects that joined the working set belong to the referenced drawing now.
    for i in r.items.iter().filter(|i| i.source.is_none()) {
        host.remove_entity(i.copy);
    }
    Ok(n)
}

/// Load the saved file into the host again, and say what was written.
pub(super) fn reload(s: &Session, host: &mut Drawing, r: &RefEdit) -> Vec<String> {
    let path = s.state().ok().and_then(|st| st.path.clone());
    let mut notes: Vec<String> =
        load::load(host, &r.block, path.as_deref(), false).iter().filter(|o| o.status != XrefStatus::Loaded).map(load::Outcome::message).collect();
    if let Some(source) = &r.source_file {
        let backup = if crate::autosave::isavebak() {
            format!(" The previous version is {}.", file::backup_path(Path::new(&source.path)).display())
        } else {
            String::new()
        };
        notes.push(format!("{} saved. UNDO does not change the file back.{backup}", source.path));
    }
    notes
}
