// SPDX-License-Identifier: MIT OR Apache-2.0
//! Check cross-object links after the whole drawing has been decoded. The
//! owner, expression ID and graph node must agree independently of file order.

use forja_dwg::Drawing;
use forja_dwg::objects::{ObjectData, XValue};

pub(super) fn unresolved(d: &Drawing) -> Option<String> {
    if !d
        .classes
        .iter()
        .any(|c| c.dxf_name == "ACAD_EVALUATION_GRAPH" || c.dxf_name == "ACDB_BLOCKREPRESENTATION_DATA" || c.dxf_name.starts_with("BLOCK"))
    {
        return None;
    }
    check_links(d)
}

fn check_links(d: &Drawing) -> Option<String> {
    let mut links = 0usize;
    let mut expressions = 0usize;
    for o in d.objects.values() {
        let ObjectData::Record(record) = &o.data else { continue };
        match record.kind {
            "ACAD_EVALUATION_GRAPH" => {
                for pair in record.groups.windows(2) {
                    if let [(95, XValue::Int(id)), (360, XValue::Handle(target))] = pair {
                        if expression_id(d, *target, Some(o.handle)) != Some(*id) {
                            return Some(format!("unresolved dynamic block expression {target:X}"));
                        }
                        links += 1;
                    }
                }
            }
            "ACDB_BLOCKREPRESENTATION_DATA" => {
                for group in &record.groups {
                    if let (340, XValue::Handle(block)) = group
                        && !d.blocks.contains_key(block)
                    {
                        return Some(format!("unresolved dynamic block definition {block:X}"));
                    }
                }
            }
            _ if record.kind.starts_with("BLOCK") => {
                expressions += 1;
                if record.kind == "BLOCKVISIBILITYPARAMETER" {
                    for group in &record.groups {
                        if let (333, XValue::Handle(target)) = group
                            && expression_id(d, *target, o.owner).is_none()
                        {
                            return Some(format!("unresolved visibility expression {target:X}"));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // A target cannot be counted twice: node IDs in a graph are unique
    // and each expression has just one owner. Check for orphans as well.
    (links != expressions).then(|| "dynamic block expression without its graph node".to_string())
}

fn expression_id(d: &Drawing, handle: u64, owner: Option<u64>) -> Option<i64> {
    let o = d.objects.get(&handle)?;
    let ObjectData::Record(record) = &o.data else { return None };
    if o.owner != owner || !record.kind.starts_with("BLOCK") {
        return None;
    }
    match record.groups.as_slice() {
        [(100, XValue::Text(class)), (90, XValue::Int(id)), ..] if class == "AcDbEvalExpr" => Some(*id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawing, ObjectData, XValue, check_links};
    use forja_dwg::objects::Object;
    use forja_dwg::records::Record;

    fn object(handle: u64, owner: u64, kind: &'static str, groups: Vec<(u16, XValue)>) -> Object {
        Object {
            handle,
            owner: Some(owner),
            reactors: Vec::new(),
            dictionary: None,
            xdata: Vec::new(),
            data: ObjectData::Record(Record { kind, groups }),
        }
    }

    #[test]
    fn expression_handle_owner_and_id_must_agree() {
        let mut d = Drawing::default();
        d.objects.insert(9, object(9, 2, "ACAD_EVALUATION_GRAPH", vec![(95, XValue::Int(7)), (360, XValue::Handle(42))]));
        assert!(check_links(&d).is_some());
        for (owner, id, ok) in [(8, 7, false), (9, 6, false), (9, 7, true)] {
            d.objects.insert(42, object(42, owner, "BLOCKPOINTPARAMETER", vec![(100, XValue::Text("AcDbEvalExpr".into())), (90, XValue::Int(id))]));
            assert_eq!(check_links(&d).is_none(), ok);
        }
        d.objects.remove(&9);
        assert!(check_links(&d).is_some());
    }

    #[test]
    fn visibility_cannot_select_an_expression_in_another_graph() {
        let mut d = Drawing::default();
        d.objects.insert(9, object(9, 2, "ACAD_EVALUATION_GRAPH", vec![(95, XValue::Int(1)), (360, XValue::Handle(42))]));
        d.objects.insert(10, object(10, 2, "ACAD_EVALUATION_GRAPH", vec![(95, XValue::Int(2)), (360, XValue::Handle(43))]));
        let make_groups = |id| vec![(100, XValue::Text("AcDbEvalExpr".into())), (90, XValue::Int(id))];
        let mut groups = make_groups(1);
        groups.push((333, XValue::Handle(43)));
        d.objects.insert(42, object(42, 9, "BLOCKVISIBILITYPARAMETER", groups));
        d.objects.insert(43, object(43, 10, "BLOCKPOINTPARAMETER", make_groups(2)));
        assert!(check_links(&d).is_some());
    }

    #[test]
    fn missing_block_definition_requires_the_bridge() {
        let mut d = Drawing::default();
        d.objects.insert(9, object(9, 2, "ACDB_BLOCKREPRESENTATION_DATA", vec![(340, XValue::Handle(42))]));
        assert!(check_links(&d).is_some());
    }
}
