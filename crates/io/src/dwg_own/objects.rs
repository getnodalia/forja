//! The objects of a DWG that are not drawn, as DXF groups.

use forja_dwg::Drawing;
use forja_dwg::objects::{Dictionary, Layout, MLineStyle, Object, ObjectData, PlotSettings, SpatialFilter, XValue};
use forja_dwg::version::Version;

use super::groups::Groups;
use super::names::Names;

/// The OBJECTS section: the dictionary of named objects first, then the others.
pub(super) fn objects(g: &mut Groups, names: &Names, d: &Drawing, root: u64) {
    let first = d.objects.get(&root);
    for o in first.into_iter().chain(d.objects.values().filter(|o| o.handle != root)) {
        object(g, names, d, o);
    }
}

fn kind(data: &ObjectData) -> &'static str {
    match data {
        ObjectData::Dictionary(Dictionary { default: Some(_), .. }) => "ACDBDICTIONARYWDFLT",
        ObjectData::Dictionary(_) => "DICTIONARY",
        ObjectData::Variable(_) => "DICTIONARYVAR",
        ObjectData::XRecord(_) => "XRECORD",
        ObjectData::Placeholder => "ACDBPLACEHOLDER",
        ObjectData::Group(_) => "GROUP",
        ObjectData::MLineStyle(_) => "MLINESTYLE",
        ObjectData::Layout(_) => "LAYOUT",
        ObjectData::ImageDefinition(_) => "IMAGEDEF",
        ObjectData::SortOrder(_) => "SORTENTSTABLE",
        ObjectData::Scale(_) => "SCALE",
        ObjectData::SpatialFilter(_) => "SPATIAL_FILTER",
        ObjectData::RasterVariables(_) => "RASTERVARIABLES",
        ObjectData::WipeoutFrame(_) => "WIPEOUTVARIABLES",
        ObjectData::PlotSettings(..) => "PLOTSETTINGS",
        ObjectData::Record(r) => r.kind,
        ObjectData::Proxy(_) => "ACAD_PROXY_OBJECT",
    }
}

fn object(g: &mut Groups, names: &Names, d: &Drawing, o: &Object) {
    g.s(0, kind(&o.data));
    g.h(5, Some(o.handle));
    super::links(g, &o.reactors, o.dictionary);
    g.h(330, o.owner);
    match &o.data {
        ObjectData::Dictionary(x) => dictionary(g, x),
        ObjectData::Variable(v) => {
            g.class("DictionaryVariables");
            g.i(280, 0);
            g.s(1, v);
        }
        ObjectData::XRecord(x) => {
            g.class("AcDbXrecord");
            g.i(280, x.cloning);
            for (code, v) in &x.groups {
                xrecord_value(g, i32::from(*code), v);
            }
        }
        ObjectData::Placeholder => {}
        ObjectData::Group(x) => {
            g.class("AcDbGroup");
            g.s(300, &x.description);
            g.b(70, x.unnamed);
            g.b(71, x.selectable);
            x.entities.iter().flatten().for_each(|h| g.h(340, Some(*h)));
        }
        ObjectData::MLineStyle(x) => mline_style(g, names, d, x),
        ObjectData::Layout(x) => layout(g, d, x),
        ObjectData::ImageDefinition(x) => {
            g.class("AcDbRasterImageDef");
            g.i(90, 0);
            g.s(1, &x.path);
            g.p2(10, x.size);
            g.p2(11, x.pixel);
            g.b(280, x.loaded);
            g.i(281, x.units);
        }
        ObjectData::SortOrder(x) => {
            g.class("AcDbSortentsTable");
            g.h(330, x.block);
            for (entity, order) in &x.entries {
                g.h(331, *entity);
                g.h(5, Some(*order));
            }
        }
        ObjectData::Scale(x) => {
            g.class("AcDbScale");
            g.i(70, 0);
            g.s(300, &x.name);
            g.n(140, x.paper);
            g.n(141, x.drawing);
            g.b(290, x.unit);
        }
        ObjectData::SpatialFilter(x) => spatial_filter(g, x),
        ObjectData::RasterVariables([frame, quality, units]) => {
            g.class("AcDbRasterVariables");
            g.i(90, 0);
            g.i(70, *frame);
            g.i(71, *quality);
            g.i(72, *units);
        }
        ObjectData::WipeoutFrame(v) => {
            g.class("AcDbWipeoutVariables");
            g.i(70, *v);
        }
        ObjectData::PlotSettings(p, view) => plot_settings(g, d, p, *view),
        // The texts of a field can have line breaks.
        ObjectData::Record(r) if r.kind == "FIELD" => {
            let lines = |v: &XValue| match v {
                XValue::Text(s) => XValue::Text(super::groups::paragraphs(s)),
                v => v.clone(),
            };
            record(g, names, &r.groups.iter().map(|(code, v)| (*code, lines(v))).collect::<Vec<_>>());
        }
        ObjectData::Record(r) if r.kind == "VISUALSTYLE" && kept_for_round_trip(d, o) => record(g, names, &switched_off(&r.groups)),
        ObjectData::Record(r) => record(g, names, &r.groups),
        ObjectData::Proxy(p) => super::proxy::object(g, d, p),
    }
    super::xdata(g, names, &o.xdata);
}

/// Whether a visual style is one of a file older than 2010 with what a newer program keeps
/// for when it is saved as a newer version again.
fn kept_for_round_trip(d: &Drawing, o: &Object) -> bool {
    d.version < Version::R2010 && o.dictionary.and_then(|h| d.dictionary(h)).is_some_and(|x| x.get("ACAD_XREC_ROUNDTRIP").is_some())
}

/// Such a style's face opacity and specular amount are negative while the face modifier that
/// turns them on is not set, which the file does not always say with the sign. The bridge gives
/// them so.
fn switched_off(groups: &[(u16, XValue)]) -> Vec<(u16, XValue)> {
    let modifiers = groups.iter().find_map(|g| if let (90, XValue::Int(m)) = g { Some(*m) } else { None }).unwrap_or(0);
    let signed = |(code, v): &(u16, XValue)| match (code, v) {
        (40, XValue::Real(x)) if modifiers & 1 == 0 => (40, XValue::Real(-x.abs())),
        (41, XValue::Real(x)) if modifiers & 2 == 0 => (41, XValue::Real(-x.abs())),
        _ => (*code, v.clone()),
    };
    groups.iter().map(signed).collect()
}

/// The groups of a record that DXF has as the file does.
pub(super) fn record(g: &mut Groups, names: &Names, groups: &[(u16, XValue)]) {
    for (i, (code, v)) in groups.iter().enumerate() {
        match (code, v) {
            // With a true colour the file does not say the index DXF has beside it.
            (62..=69, XValue::Int(0)) if let Some((420, XValue::Int(rgb))) = groups.get(i + 1) => {
                g.i(i32::from(*code), super::groups::closest(u32::try_from(*rgb).unwrap_or(0)));
            }
            (7, XValue::Handle(h)) => g.s(7, names.text_style(Some(*h))),
            _ => xrecord_value(g, i32::from(*code), v),
        }
    }
}

fn dictionary(g: &mut Groups, x: &Dictionary) {
    g.class("AcDbDictionary");
    g.b(280, x.hard_owner);
    g.i(281, x.cloning);
    // An entry with neither a name nor an object is nothing; the bridge leaves it out.
    for (name, h) in x.entries.iter().filter(|(name, h)| !(name.is_empty() && h.is_none())) {
        g.s(3, name);
        g.h(if x.hard_owner { 360 } else { 350 }, *h);
    }
    if let Some(default) = x.default {
        g.class("AcDbDictionaryWithDefault");
        g.h(340, default);
    }
}

fn xrecord_value(g: &mut Groups, code: i32, v: &XValue) {
    match v {
        XValue::Text(s) => g.s(code, s),
        XValue::Real(r) => g.n(code, *r),
        XValue::Point(p) => g.p(code, *p),
        XValue::Int(n) => g.i(code, *n),
        XValue::Handle(h) => g.h(code, Some(*h)),
        XValue::Binary(b) => super::binary(g, code, b),
    }
}

fn mline_style(g: &mut Groups, names: &Names, d: &Drawing, x: &MLineStyle) {
    g.class("AcDbMlineStyle");
    g.s(2, &x.name);
    g.i(70, x.flags);
    g.s(3, &x.description);
    g.i(62, x.fill_color);
    if let Some(rgb) = x.fill_true_color {
        g.i(420, rgb);
    }
    g.deg(51, x.angles[0]);
    g.deg(52, x.angles[1]);
    g.i(71, i64::try_from(x.lines.len()).unwrap_or(0));
    let table = super::tables::in_order(d, 56, d.linetypes.keys().copied());
    for l in &x.lines {
        g.n(49, l.offset);
        g.i(62, l.color);
        if let Some(rgb) = l.true_color {
            g.i(420, rgb);
        }
        let linetype = match (l.linetype_handle, l.linetype) {
            (Some(h), _) => names.linetype(Some(h)),
            (None, 32766) => "ByBlock",
            (None, 32767) => "ByLayer",
            (None, place) => names.linetype(table.get(usize::from(place)).copied()),
        };
        g.s(6, linetype);
    }
}

fn plot_settings(g: &mut Groups, d: &Drawing, p: &PlotSettings, view: Option<u64>) {
    g.class("AcDbPlotSettings");
    g.s(1, &p.page_setup);
    g.s(2, &p.printer);
    g.s(4, &p.paper_name);
    // Later files name the view by its record.
    let named = view.and_then(|h| d.views.iter().find(|v| v.handle == h)).map_or(p.view.as_str(), |v| v.name.as_str());
    g.s(6, named);
    g.s(7, &p.style_sheet);
    for (code, v) in (40..).zip(p.margins) {
        g.n(code, v);
    }
    g.n(44, p.paper[0]);
    g.n(45, p.paper[1]);
    g.n(46, p.origin[0]);
    g.n(47, p.origin[1]);
    let [from, to] = p.window;
    for (code, v) in [(48, from[0]), (49, from[1]), (140, to[0]), (141, to[1]), (142, p.scale[0]), (143, p.scale[1]), (147, p.scale_factor)] {
        g.n(code, v);
    }
    g.n(148, p.image_origin[0]);
    g.n(149, p.image_origin[1]);
    for (code, v) in [(70, p.flags), (72, p.units), (73, p.rotation), (74, p.kind), (75, p.scale_type)] {
        g.i(code, v);
    }
    for (code, v) in (76..).zip(p.shade.unwrap_or([0, 2, 300])) {
        g.i(code, v);
    }
}

fn layout(g: &mut Groups, d: &Drawing, x: &Layout) {
    plot_settings(g, d, &x.plot, x.plot_view);
    g.class("AcDbLayout");
    g.s(1, &x.name);
    g.i(70, x.flags);
    g.i(71, x.tab_order);
    g.p2(10, x.limits[0]);
    g.p2(11, x.limits[1]);
    g.p(12, x.insertion_base);
    g.p(14, x.extents[0]);
    g.p(15, x.extents[1]);
    g.n(146, x.elevation);
    g.p(13, x.ucs[0]);
    g.p(16, x.ucs[1]);
    g.p(17, x.ucs[2]);
    g.i(76, 0);
    g.link(331, x.viewport);
    // Last: the reader takes the last 330 as the block.
    g.h(330, x.block);
}

fn spatial_filter(g: &mut Groups, x: &SpatialFilter) {
    g.class("AcDbFilter");
    g.class("AcDbSpatialFilter");
    g.i(70, i64::try_from(x.boundary.len()).unwrap_or(0));
    x.boundary.iter().for_each(|p| g.p2(10, *p));
    g.p(210, x.normal);
    g.p(11, x.origin);
    g.b(71, x.shown);
    for (flag, distance, v) in [(72, 40, x.front), (73, 41, x.back)] {
        g.b(flag, v.is_some());
        if let Some(v) = v {
            g.n(distance, v);
        }
    }
    x.inverse_block.iter().chain(&x.clip).for_each(|v| g.n(40, *v));
}
