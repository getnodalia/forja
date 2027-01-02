// SPDX-License-Identifier: MIT OR Apache-2.0
//! Resolve local dimension breaks and object-valued cells after decoding
//! the whole drawing. Neither link requires opening an external file.

use std::collections::HashSet;

use forja_dwg::Drawing;
use forja_dwg::entity::Entity;
use forja_dwg::objects::{ObjectData, XValue};

#[derive(Default)]
struct Dimensions {
    handles: HashSet<u64>,
    reactors: HashSet<(u64, u64)>,
}

pub(super) fn unresolved(d: &Drawing) -> Option<String> {
    if d.classes.iter().any(|c| c.dxf_name == "ACAD_TABLE")
        && let Some(reason) = tables(d)
    {
        return Some(reason);
    }
    let breaks = d.classes.iter().any(|c| c.dxf_name == "BREAKDATA");
    if !breaks && !d.classes.iter().any(|c| matches!(c.dxf_name.as_str(), "DATATABLE" | "TABLECONTENT")) {
        return None;
    }
    let mut dimensions = Dimensions::default();
    if breaks {
        for entity in &d.entities {
            if let Entity::Dimension(dim) = entity {
                let h = dim.common.handle;
                dimensions.handles.insert(h);
                dimensions.reactors.extend(dim.common.reactors.iter().map(|&r| (h, r)));
            }
        }
    }
    check_links(d, &dimensions)
}

pub(super) fn tables(d: &Drawing) -> Option<String> {
    for entity in &d.entities {
        let Entity::Table { block, groups, .. } = entity else { continue };
        if !d.blocks.contains_key(block) {
            return Some(format!("missing ACAD_TABLE block {block:X}"));
        }
        for group in groups {
            match group {
                (342, XValue::Handle(style)) if !table_style(d, *style) => return Some(format!("missing ACAD_TABLE style {style:X}")),
                (340, XValue::Handle(h))
                    if h == block
                        || !d.blocks.get(h).is_some_and(|b| {
                            !b.name.is_empty() && b.name.len() <= 1024 && !b.name.eq_ignore_ascii_case("*Model_Space") && !super::is_sheet(&b.name)
                        }) =>
                {
                    return Some(format!("ACAD_TABLE block cell {h:X} missing or recursive"));
                }
                _ => {}
            }
        }
    }
    None
}

fn table_style(d: &Drawing, style: u64) -> bool {
    matches!(d.objects.get(&style).map(|o| &o.data), Some(ObjectData::Record(record)) if record.kind == "TABLESTYLE")
}

fn content_links(d: &Drawing, groups: &[(u16, XValue)]) -> Option<String> {
    // Group 340 also names text styles and line types inside formatting.
    // Only the last one refers to the table style.
    let Some((340, XValue::Handle(style))) = groups.last() else { return Some("missing TABLECONTENT style".into()) };
    if !table_style(d, *style) {
        return Some(format!("missing TABLECONTENT style {style:X}"));
    }
    for part in groups.windows(3) {
        if let [(1, XValue::Text(name)), (90, XValue::Int(4)), (340, XValue::Handle(block))] = part
            && name == "CELLCONTENT_BEGIN"
            && !d.blocks.contains_key(block)
        {
            return Some(format!("missing TABLECONTENT block {block:X}"));
        }
    }
    None
}

fn check_links(d: &Drawing, dimensions: &Dimensions) -> Option<String> {
    for o in d.objects.values() {
        let ObjectData::Record(record) = &o.data else { continue };
        match record.kind {
            "TABLECONTENT" => {
                if let Some(reason) = content_links(d, &record.groups) {
                    return Some(reason);
                }
            }
            "BREAKDATA" => {
                for group in &record.groups {
                    match group {
                        (330, XValue::Handle(source)) if !dimensions.handles.contains(source) => {
                            return Some(format!("missing break dimension {source:X}"));
                        }
                        (331, XValue::Handle(target)) if !dimensions.reactors.contains(&(*target, o.handle)) => {
                            return Some(format!("unresolved break reference {target:X}"));
                        }
                        _ => {}
                    }
                }
            }
            "DATATABLE" => {
                for group in &record.groups {
                    if let (360, XValue::Handle(target)) = group
                        && !d.objects.get(target).is_some_and(|x| x.owner == Some(o.handle) && matches!(x.data, ObjectData::XRecord(_)))
                    {
                        return Some(format!("unresolved data table cell {target:X}"));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{Dimensions, Drawing, ObjectData, XValue, check_links};
    use forja_dwg::objects::{Object, XRecord};
    use forja_dwg::records::Record;

    fn object(handle: u64, owner: u64, data: ObjectData) -> Object {
        Object { handle, owner: Some(owner), reactors: Vec::new(), dictionary: None, xdata: Vec::new(), data }
    }

    #[test]
    fn dimension_and_reactor_must_match_the_break() {
        let mut d = Drawing::default();
        let data = Record { kind: "BREAKDATA", groups: vec![(330, XValue::Handle(15)), (331, XValue::Handle(43))] };
        d.objects.insert(9, object(9, 2, ObjectData::Record(data)));
        let mut dims = Dimensions::default();
        dims.reactors.insert((43, 8));
        assert_eq!(check_links(&d, &dims).as_deref(), Some("missing break dimension F"));
        dims.handles.insert(15);
        assert!(check_links(&d, &dims).is_some());
        dims.reactors.insert((43, 9));
        assert_eq!(check_links(&d, &dims), None);
    }

    #[test]
    fn table_content_checks_the_style_and_only_the_block_cell_links() {
        let mut d = Drawing::default();
        let style = Record { kind: "TABLESTYLE", groups: Vec::new() };
        let mut groups = vec![(340, XValue::Handle(0)), (340, XValue::Handle(23))];
        assert!(super::content_links(&d, &groups).is_some());
        d.objects.insert(23, object(23, 2, ObjectData::Record(style)));
        assert_eq!(super::content_links(&d, &groups), None);
        groups.splice(0..0, [(1, XValue::Text("CELLCONTENT_BEGIN".into())), (90, XValue::Int(4)), (340, XValue::Handle(31))]);
        assert_eq!(super::content_links(&d, &groups).as_deref(), Some("missing TABLECONTENT block 1F"));
    }

    #[test]
    fn table_cell_must_own_its_xrecord() {
        let mut d = Drawing::default();
        let table = Record { kind: "DATATABLE", groups: vec![(360, XValue::Handle(43))] };
        d.objects.insert(9, object(9, 2, ObjectData::Record(table.clone())));
        let dims = Dimensions::default();
        assert!(check_links(&d, &dims).is_some());
        d.objects.insert(43, object(43, 9, ObjectData::Record(table)));
        assert!(check_links(&d, &dims).is_some());
        let cell = ObjectData::XRecord(XRecord { cloning: 1, groups: Vec::new() });
        d.objects.insert(43, object(43, 8, cell.clone()));
        assert!(check_links(&d, &dims).is_some());
        d.objects.insert(43, object(43, 9, cell));
        assert_eq!(check_links(&d, &dims), None);
    }
}
