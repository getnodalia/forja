//! What DXF calls the records a DWG refers to by handle.

use std::collections::{BTreeMap, HashSet};

use forja_dwg::Drawing;
use forja_dwg::objects::{ObjectData, XValue};

/// The names of a drawing's records, by handle.
pub(super) struct Names<'a> {
    d: &'a Drawing,
    blocks: BTreeMap<u64, String>,
}

impl<'a> Names<'a> {
    pub(super) fn new(d: &'a Drawing) -> Self {
        Self { d, blocks: block_names(d) }
    }

    pub(super) fn drawing(&self) -> &'a Drawing {
        self.d
    }

    pub(super) fn layer(&self, h: Option<u64>) -> &str {
        h.and_then(|h| self.d.layers.get(&h)).map_or("0", |l| &l.name)
    }

    pub(super) fn linetype(&self, h: Option<u64>) -> &str {
        h.and_then(|h| self.d.linetypes.get(&h)).map_or("", |l| &l.name)
    }

    pub(super) fn text_style(&self, h: Option<u64>) -> &str {
        h.and_then(|h| self.d.text_styles.get(&h)).map_or("Standard", |s| &s.name)
    }

    pub(super) fn dim_style(&self, h: Option<u64>) -> &str {
        h.and_then(|h| self.d.dim_styles.get(&h)).map_or("Standard", |s| &s.name)
    }

    pub(super) fn block(&self, h: Option<u64>) -> &str {
        h.and_then(|h| self.blocks.get(&h)).map_or("", String::as_str)
    }

    pub(super) fn app(&self, h: u64) -> Option<&str> {
        self.d.app_ids.get(&h).map(|a| a.name.as_str())
    }

    /// The groups of a colour from a colour book: its index, its true colour and its name.
    pub(super) fn book_color(&self, record: Option<u64>) -> Option<&[(u16, XValue)]> {
        match record.and_then(|h| self.d.objects.get(&h)).map(|o| &o.data) {
            Some(ObjectData::Record(r)) if r.kind == "DBCOLOR" => r.groups.get(1..),
            _ => None,
        }
    }

    pub(super) fn mline_style(&self, h: Option<u64>) -> &str {
        match h.and_then(|h| self.d.objects.get(&h)).map(|o| &o.data) {
            Some(ObjectData::MLineStyle(s)) => &s.name,
            _ => "Standard",
        }
    }

    /// The name a multiline style goes by, which is the one its dictionary gives it: a file can
    /// have `STANDARD` in the style and `Standard` in the dictionary.
    fn mline_style_key(&self, h: u64) -> Option<String> {
        let all = self.d.dictionary(self.d.named_objects()?.get("ACAD_MLINESTYLE")?)?;
        all.entries.iter().find(|e| e.1 == Some(h)).map(|e| e.0.clone())
    }

    /// The name of whatever record a variable points to.
    pub(super) fn any(&self, h: Option<u64>) -> String {
        let Some(h) = h else { return String::new() };
        let d = self.d;
        let record = d.layers.get(&h).map(|x| &x.name).or_else(|| d.linetypes.get(&h).map(|x| &x.name));
        let record = record.or_else(|| d.text_styles.get(&h).map(|x| &x.name)).or_else(|| d.dim_styles.get(&h).map(|x| &x.name));
        let record = record.or_else(|| self.blocks.get(&h)).or_else(|| d.ucss.iter().find(|u| u.handle == h).map(|u| &u.name));
        match d.objects.get(&h).map(|o| &o.data) {
            Some(ObjectData::MLineStyle(s)) => self.mline_style_key(h).unwrap_or_else(|| s.name.clone()),
            _ => match record.map_or("", String::as_str) {
                name if name.eq_ignore_ascii_case("ByLayer") => "ByLayer".to_string(),
                name if name.eq_ignore_ascii_case("ByBlock") => "ByBlock".to_string(),
                name => name.to_string(),
            },
        }
    }
}

/// The name of each block. A file calls every anonymous block of a kind the same (`*D`, `*U`):
/// those get their place in the block table as a number, which is what the bridge gives them.
/// Paper space sheets beyond the first are `*Paper_Space0`, `*Paper_Space1`…
fn block_names(d: &Drawing) -> BTreeMap<u64, String> {
    let mut order: Vec<u64> = d.tables.get(&48).map(|t| t.entries.clone()).unwrap_or_default();
    let place: BTreeMap<u64, u64> = order.iter().copied().zip(0..).collect();
    // Model space and the current sheet are the last two of the table, and keep their names.
    let last = order.len().min(2);
    order.rotate_right(last);
    order.extend(d.blocks.keys());
    let mut seen = HashSet::new();
    let blocks: Vec<_> = order.into_iter().filter(|h| seen.insert(*h)).filter_map(|h| Some((h, d.blocks.get(&h)?))).collect();
    let numbered = |name: &str| !name.is_empty() && name.ends_with(|c: char| c.is_ascii_digit());
    let sheet = |name: &str| name.eq_ignore_ascii_case("*Paper_Space");
    let mut out = BTreeMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    // A name that can stay stays: the first of each, but not a kind of anonymous block alone.
    for (h, b) in &blocks {
        let bare = b.anonymous && b.name.starts_with('*') && !numbered(&b.name);
        if !bare && taken.insert(b.name.to_ascii_uppercase()) {
            out.insert(*h, b.name.clone());
        }
    }
    let mut sheets = 0;
    for (h, b) in &blocks {
        if out.contains_key(h) {
            continue;
        }
        // A paper space can have its number in its BLOCK entity alone, which is the one the
        // bridge gives it.
        let own = b.begin.and_then(|h| d.begin_names.get(&h));
        if let Some(own) = own.filter(|own| sheet(&b.name) && numbered(own) && own.get(..b.name.len()).is_some_and(sheet))
            && taken.insert(own.to_ascii_uppercase())
        {
            out.insert(*h, own.clone());
            continue;
        }
        let mut place = place.get(h).copied().unwrap_or(0);
        let n = if sheet(&b.name) { &mut sheets } else { &mut place };
        let name = loop {
            let name = format!("{}{n}", b.name);
            *n = n.saturating_add(1);
            if taken.insert(name.to_ascii_uppercase()) {
                break name;
            }
        };
        out.insert(*h, name);
    }
    out
}
