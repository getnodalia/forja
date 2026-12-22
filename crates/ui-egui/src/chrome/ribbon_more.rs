//! What the ribbon does when its tools do not fit in the row: **families** (a tool with its
//! variants behind an arrow, drawn as a split tool) and **panels** (the rest of a group's menu,
//! opened from the group's name). Both come from the engine's own command registry, so a command
//! reachable from the menus is reachable from the ribbon without a second list to keep in step.
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::icons::Icon;
use crate::menus::Entry;
use crate::palettes::DRAFTING;

type Tool = (Icon, &'static str, &'static str);

/// A tool and the commands that are variants of it. The lead runs from the tool's icon; the
/// variants (the lead's own form among them) are the rows of its arrow's menu.
pub struct Family {
    pub lead: &'static str,
    pub also: &'static [&'static str],
}

/// The families, by lead command id. Every id here is a registered command (a test checks).
pub const FAMILIES: &[Family] = &[
    Family { lead: "circle", also: &["circle.cd", "circle.2p", "circle.3p", "circle.ttr", "circle.ttt"] },
    Family {
        lead: "arc",
        also: &["arc.sce", "arc.sca", "arc.scl", "arc.sea", "arc.sed", "arc.ser", "arc.cse", "arc.csa", "arc.csl", "arc.continue"],
    },
    Family { lead: "rectang", also: &["polygon"] },
    Family { lead: "ellipse", also: &["ellipse.axis", "ellipse.arc"] },
    Family { lead: "spline", also: &["spline.cv"] },
    Family { lead: "point.multiple", also: &["point", "divide", "measure"] },
    Family { lead: "revcloud", also: &["revcloud.polygonal", "revcloud.freehand"] },
    Family { lead: "hatch", also: &["gradient", "boundary"] },
    Family { lead: "trim", also: &["extend"] },
    Family { lead: "fillet", also: &["chamfer", "blend"] },
    Family { lead: "arrayrect", also: &["arraypolar", "arraypath"] },
    Family { lead: "break", also: &["breakatpoint"] },
    Family { lead: "mtext", also: &["text"] },
    Family { lead: "dimlinear", also: &["dimaligned", "dimangular", "dimarc", "dimradius", "dimdiameter", "dimjogged", "dimordinate"] },
    Family { lead: "dimbaseline", also: &["dimcontinue"] },
    Family { lead: "mleader", also: &["leader"] },
];

/// The family `id` leads.
pub fn family(id: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.lead == id)
}

/// A place in a ribbon group's row.
#[derive(Clone, Copy)]
pub enum Slot {
    Plain(Tool),
    Split(Tool, &'static Family),
}

/// The row of a group: a family's lead becomes a split tool and the tools that are its variants
/// leave the row (they are in its menu). A variant whose lead is not in the row (hidden in the
/// Tool Sets palette) stays where it was.
pub fn slots(tools: &[&Tool]) -> Vec<Slot> {
    let leads: Vec<&'static Family> = tools.iter().filter_map(|t| family(t.1)).collect();
    tools
        .iter()
        .filter_map(|&&tool| {
            if let Some(f) = family(tool.1) {
                return Some(Slot::Split(tool, f));
            }
            let folded = leads.iter().any(|f| f.also.contains(&tool.1));
            (!folded).then_some(Slot::Plain(tool))
        })
        .collect()
}

/// The icon of the drafting tool that runs `id`, if the tool tables have one.
pub fn icon_of(id: &str) -> Option<Icon> {
    DRAFTING.iter().flat_map(|g| g.1.iter().chain(g.2)).find(|t| t.1 == id).map(|t| t.0)
}

/// The name of the icon of a menu row that runs `id`: its tool's, or for a variant that has no
/// button of its own the drawing of what it makes.
pub fn icon_name_of(id: &str) -> Option<&'static str> {
    if let Some(icon) = icon_of(id) {
        return Some(crate::ndl_icons::tool_name(icon));
    }
    Some(match id {
        "circle.cd" => "circle-diameter",
        "circle.2p" => "circle-2-points",
        "circle.3p" => "circle-3-points",
        "circle.ttr" => "circle-tangent-radius",
        "circle.ttt" => "circle-tangent",
        "arc.sce" | "arc.sca" | "arc.scl" | "arc.cse" | "arc.csa" | "arc.csl" => "arc-center",
        "arc.sea" | "arc.sed" | "arc.ser" => "arc-start-end",
        "arc.continue" => "arc-tangent",
        "point" | "divide" | "measure" => "point",
        "blend" => "smooth",
        "arraypath" => "array",
        "breakatpoint" => "break",
        "dimjogged" => "dim-jogged",
        "leader" => "leader",
        _ => {
            let (tool, _) = id.split_once('.')?;
            return icon_of(tool).map(crate::ndl_icons::tool_name);
        }
    })
}

/// Where a group's panel comes from: the menu (and the submenu inside it) it lists, and the
/// submenus left out because they are not 2D drafting.
pub struct Panel {
    pub group: &'static str,
    pub menu: &'static [&'static str],
    pub skip: &'static [&'static str],
}

pub const PANELS: &[Panel] = &[
    Panel { group: "Draw", menu: &["Draw"], skip: &["3D Modeling"] },
    Panel { group: "Modify", menu: &["Modify"], skip: &["3D Operations", "Solid Editing", "Surface Editing", "Mesh Editing"] },
    Panel { group: "Text", menu: &["Format"], skip: &[] },
    Panel { group: "Dimension", menu: &["Dimension"], skip: &[] },
    Panel { group: "Block", menu: &["Insert"], skip: &[] },
    Panel { group: "Layers", menu: &["Format", "Layer Tools"], skip: &[] },
    Panel { group: "Parametric", menu: &["Tools", "Parametric"], skip: &[] },
];

/// The entries of `group`'s panel, taken from the menu `tree`; empty when the group has none.
pub fn panel_entries(tree: &[(String, Vec<Entry>)], group: &str) -> Vec<Entry> {
    let Some(panel) = PANELS.iter().find(|p| p.group == group) else { return Vec::new() };
    let Some((first, rest)) = panel.menu.split_first() else { return Vec::new() };
    let Some((_, mut entries)) = tree.iter().find(|(name, _)| name == first).map(|(n, e)| (n, e.as_slice())) else { return Vec::new() };
    for name in rest {
        let found = entries.iter().find_map(|e| match e {
            Entry::Sub { label, children } if label == name => Some(children.as_slice()),
            _ => None,
        });
        let Some(children) = found else { return Vec::new() };
        entries = children;
    }
    entries.iter().filter(|e| !matches!(e, Entry::Sub { label, .. } if panel.skip.contains(&label.as_str()))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_tools() -> Vec<&'static Tool> {
        DRAFTING.iter().flat_map(|g| g.1.iter().chain(g.2)).collect()
    }

    #[test]
    fn every_family_command_is_a_registered_command() {
        for f in FAMILIES {
            assert!(forja_engine::find_command(f.lead).is_some(), "lead {} is not a command", f.lead);
            for id in f.also {
                assert!(forja_engine::find_command(id).is_some(), "variant {id} of {} is not a command", f.lead);
            }
        }
    }

    #[test]
    fn every_row_of_a_family_menu_has_a_drafting_icon() {
        for f in FAMILIES {
            for id in std::iter::once(&f.lead).chain(f.also) {
                let name = icon_name_of(id);
                assert!(name.is_some_and(|n| nodalia_theme::icons::drafting::get(n).is_some()), "{id}: {name:?}");
            }
        }
        assert_eq!(icon_name_of("no.such"), None);
    }

    #[test]
    fn a_lead_is_a_split_tool_and_its_variants_leave_the_row() {
        let draw: Vec<&Tool> = DRAFTING.iter().find(|g| g.0 == "Draw").map(|g| g.1.iter().chain(g.2).collect()).unwrap_or_default();
        let slots = slots(&draw);
        let split = |id: &str| slots.iter().any(|s| matches!(s, Slot::Split(t, _) if t.1 == id));
        let plain = |id: &str| slots.iter().any(|s| matches!(s, Slot::Plain(t) if t.1 == id));
        assert!(split("circle") && split("arc") && split("rectang") && split("ellipse"));
        assert!(!plain("polygon"), "Polygon is in Rectangle's menu, not a second button");
        assert!(plain("xline") && plain("donut"), "tools without variants stay as they are");
    }

    #[test]
    fn no_tool_of_the_tables_is_lost() {
        for group in DRAFTING {
            let tools: Vec<&Tool> = group.1.iter().chain(group.2).collect();
            let slots = slots(&tools);
            for tool in &tools {
                let reachable = slots.iter().any(|s| match s {
                    Slot::Plain(t) => t.1 == tool.1,
                    Slot::Split(t, f) => t.1 == tool.1 || f.also.contains(&tool.1),
                });
                assert!(reachable, "{} in {} is neither a button nor in a menu", tool.1, group.0);
            }
        }
    }

    #[test]
    fn a_variant_stays_a_button_when_its_lead_is_hidden() {
        let tools: Vec<&Tool> = all_tools().into_iter().filter(|t| t.1 != "trim").collect();
        let slots = slots(&tools);
        assert!(slots.iter().any(|s| matches!(s, Slot::Plain(t) if t.1 == "extend")));
    }

    #[test]
    fn a_family_is_led_by_one_tool_only() {
        let mut seen = std::collections::BTreeSet::new();
        for f in FAMILIES {
            assert!(seen.insert(f.lead), "{} leads two families", f.lead);
            assert!(!f.also.contains(&f.lead), "{} lists itself", f.lead);
        }
    }

    fn item(label: &str, id: &str) -> Entry {
        Entry::Item { label: label.into(), id: id.into(), shortcut: None, enabled: true }
    }

    #[test]
    fn a_panel_is_the_group_menu_without_the_3d_submenus() {
        let tree = vec![(
            "Draw".to_string(),
            vec![item("Line", "line"), Entry::Sub { label: "3D Modeling".into(), children: vec![item("Box", "box")] }, item("Ray", "ray")],
        )];
        let panel = panel_entries(&tree, "Draw");
        let labels: Vec<&str> = panel.iter().map(|e| if let Entry::Item { label, .. } = e { label.as_str() } else { "sub" }).collect();
        assert_eq!(labels, ["Line", "Ray"]);
        assert!(panel_entries(&tree, "Nowhere").is_empty());
    }

    #[test]
    fn a_panel_can_come_from_a_submenu() {
        let tree = vec![(
            "Format".to_string(),
            vec![item("Layers", "layer"), Entry::Sub { label: "Layer Tools".into(), children: vec![item("Isolate Layer", "layiso")] }],
        )];
        let panel = panel_entries(&tree, "Layers");
        assert!(matches!(panel.as_slice(), [Entry::Item { id, .. }] if id == "layiso"));
    }
}
