// SPDX-License-Identifier: MIT OR Apache-2.0
//! Check cross-object links after the whole drawing has been decoded. The
//! owner, expression ID and graph node must agree independently of file order.

use std::collections::HashSet;

use forja_dwg::Drawing;
use forja_dwg::entity::Entity;
use forja_dwg::objects::{ObjectData, XValue};

pub(super) fn unresolved(d: &Drawing) -> Option<String> {
    if !d.classes.iter().any(|c| is_linked(&c.dxf_name)) {
        return None;
    }
    check_links(d)
}

fn is_linked(kind: &str) -> bool {
    let graph = matches!(kind, "ACAD_EVALUATION_GRAPH" | "ACDB_BLOCKREPRESENTATION_DATA");
    graph || kind.starts_with("BLOCK") || matches!(kind, "ACSH_HISTORY_CLASS" | "ACSH_BOX_CLASS" | "ACSH_EXTRUSION_CLASS")
}

fn check_links(d: &Drawing) -> Option<String> {
    let mut histories = HashSet::new();
    if d.classes.iter().any(|c| c.dxf_name == "ACSH_HISTORY_CLASS") {
        let solids: HashSet<_> = d.entities.iter().filter_map(solid_handle).collect();
        for o in d.objects.values() {
            let ObjectData::Record(record) = &o.data else { continue };
            if record.kind == "ACSH_HISTORY_CLASS" {
                let graph = history_graph(d, o.handle, &record.groups);
                if let Some(graph) = graph.filter(|_| o.owner.is_some_and(|h| solids.contains(&h))) {
                    histories.insert(graph);
                } else {
                    return Some(format!("unresolved solid history {:X}", o.handle));
                }
            }
        }
    }
    check_graphs(d, &histories)
}

fn solid_handle(e: &Entity) -> Option<u64> {
    match e {
        Entity::Modeler { common, kind: "3DSOLID", .. } | Entity::StoredModeler { common, kind: "3DSOLID", .. } => Some(common.handle),
        _ => None,
    }
}

fn history_graph(d: &Drawing, history: u64, groups: &[(u16, XValue)]) -> Option<u64> {
    let (360, XValue::Handle(graph)) = groups.iter().find(|(code, _)| *code == 360)? else { return None };
    let o = d.objects.get(graph)?;
    let ObjectData::Record(record) = &o.data else { return None };
    (o.owner == Some(history) && record.kind == "ACAD_EVALUATION_GRAPH").then_some(*graph)
}

fn check_graphs(d: &Drawing, histories: &HashSet<u64>) -> Option<String> {
    let mut links = 0usize;
    let mut expressions = 0usize;
    for o in d.objects.values() {
        let ObjectData::Record(record) = &o.data else { continue };
        match record.kind {
            "ACAD_EVALUATION_GRAPH" => {
                let shape = histories.contains(&o.handle);
                for pair in record.groups.windows(2) {
                    if let [(95, XValue::Int(id)), (360, XValue::Handle(target))] = pair {
                        if expression_id(d, *target, Some(o.handle), shape) != Some(*id) {
                            return Some(format!("unresolved evaluation expression {target:X}"));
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
            "ACSH_BOX_CLASS" | "ACSH_EXTRUSION_CLASS" => expressions += 1,
            _ if record.kind.starts_with("BLOCK") => {
                expressions += 1;
                if record.kind == "BLOCKVISIBILITYPARAMETER" {
                    for group in &record.groups {
                        if let (333, XValue::Handle(target)) = group
                            && expression_id(d, *target, o.owner, false).is_none()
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
    (links != expressions).then(|| "expression without its graph node".to_string())
}

fn expression_id(d: &Drawing, handle: u64, owner: Option<u64>, shape: bool) -> Option<i64> {
    let o = d.objects.get(&handle)?;
    let ObjectData::Record(record) = &o.data else { return None };
    let allowed = if shape { matches!(record.kind, "ACSH_BOX_CLASS" | "ACSH_EXTRUSION_CLASS") } else { record.kind.starts_with("BLOCK") };
    if o.owner != owner || !allowed {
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

    #[test]
    fn only_a_solid_history_graph_can_reference_a_shape() {
        let mut d = Drawing::default();
        let link = [(360, XValue::Handle(9))];
        let graph = vec![(95, XValue::Int(1)), (360, XValue::Handle(42))];
        let node = vec![(100, XValue::Text("AcDbEvalExpr".into())), (90, XValue::Int(1))];
        d.objects.insert(9, object(9, 2, "ACAD_EVALUATION_GRAPH", graph));
        d.objects.insert(42, object(42, 9, "ACSH_BOX_CLASS", node.clone()));
        assert_eq!(super::history_graph(&d, 3, &link), None);
        assert_eq!(super::history_graph(&d, 2, &link), Some(9));
        assert!(check_links(&d).is_some());
        let histories = super::HashSet::from([9]);
        assert_eq!(super::check_graphs(&d, &histories), None);
        d.objects.insert(42, object(42, 9, "ACSH_EXTRUSION_CLASS", node.clone()));
        assert!(check_links(&d).is_some());
        assert_eq!(super::check_graphs(&d, &histories), None);
        d.objects.insert(42, object(42, 9, "BLOCKPOINTPARAMETER", node));
        assert!(super::check_graphs(&d, &histories).is_some());
    }
}
