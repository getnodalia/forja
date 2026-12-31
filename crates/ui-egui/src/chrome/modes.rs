//! The modes of the window: drawing, 3D modelling, building and civil works. A mode is a choice of
//! ribbon tabs over the same drawing; nothing else changes with it. The selector is Nodalia
//! Design's (`engineering::mode`), an island at the left of the ribbon as in the rest of the suite.
// SPDX-License-Identifier: MIT OR Apache-2.0

use nodalia_theme::engineering::mode::Entry;

use super::ribbon::{self, tab};
use crate::UiState;

/// A mode: its drawing, its name, what it is for and its tabs, in order.
pub struct Mode {
    /// Its name in the preferences file.
    pub id: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    /// Indices into [`ribbon::TABS`]. The first one opens with the mode.
    pub tabs: &'static [usize],
}

pub const MODES: &[Mode] = &[
    Mode {
        id: "drawing",
        icon: "module-draft",
        name: "Drawing",
        line: "2D drafting and dimensions",
        tabs: &[tab::HOME, tab::INSERT, tab::ANNOTATE, tab::PARAMETRIC, tab::VIEW, tab::OUTPUT],
    },
    Mode {
        id: "modeling",
        icon: "module-solid",
        name: "3D Modeling",
        line: "Solids and surfaces",
        tabs: &[tab::MODELING, tab::HOME, tab::VIEW, tab::OUTPUT],
    },
    Mode {
        id: "building",
        icon: "module-building",
        name: "Building",
        line: "Walls, slabs and takeoff",
        tabs: &[tab::BUILDING, tab::HOME, tab::ANNOTATE, tab::VIEW, tab::OUTPUT],
    },
    Mode {
        id: "civil",
        icon: "module-civil",
        name: "Civil Works",
        line: "Terrain, roads and pipes",
        tabs: &[tab::TERRAIN, tab::ALIGNMENT, tab::PIPES, tab::HOME, tab::ANNOTATE, tab::VIEW, tab::OUTPUT],
    },
];

/// The mode showing. A tab chosen some other way (a saved session, a script) that the saved mode
/// does not have shows the first mode that has it, so the ribbon never shows a tab without its row.
pub fn current(ui: &UiState) -> &'static Mode {
    const FALLBACK: &Mode = &MODES[0];
    let saved = offered().iter().find(|m| m.id == ui.ribbon_mode).copied().unwrap_or(FALLBACK);
    if ui.ribbon_tab >= ribbon::TABS.len() || saved.tabs.contains(&ui.ribbon_tab) {
        return saved;
    }
    offered().iter().find(|m| m.tabs.contains(&ui.ribbon_tab)).copied().unwrap_or(saved)
}

/// The modes there is to choose from: those whose own tools all run. 3D modelling waits here for
/// its commands, and shows by itself the day the engine has them.
pub fn offered() -> &'static [&'static Mode] {
    static OFFERED: std::sync::LazyLock<Vec<&'static Mode>> =
        std::sync::LazyLock::new(|| MODES.iter().filter(|m| m.tabs.first().is_some_and(|t| ribbon::all_run(*t))).collect());
    &OFFERED
}

/// Open the offered mode called `id`, on its first tab.
pub fn open(ui: &mut UiState, id: &str) {
    if let Some(mode) = offered().iter().find(|m| m.id == id) {
        ui.ribbon_mode = mode.id.into();
        ui.ribbon_tab = mode.tabs.first().copied().unwrap_or_default();
    }
}

/// The name a tab shows in `mode`: Home is the drafting tools, which is what it is called where the
/// mode opens on tools of its own.
pub fn tab_name(mode: &Mode, index: usize) -> &'static str {
    if index == tab::HOME && mode.tabs.first() != Some(&tab::HOME) {
        return "Drafting";
    }
    ribbon::TABS.get(index).copied().unwrap_or(ribbon::BLOCK_EDITOR)
}

/// The modes as the selector lists them, translated.
pub fn entries() -> Vec<Entry<'static>> {
    offered().iter().map(|m| Entry { icon: m.icon, name: crate::i18n::t(m.name), line: crate::i18n::t(m.line) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_belongs_to_a_mode_and_every_mode_has_its_drawing() {
        for (i, name) in ribbon::TABS.iter().enumerate() {
            assert!(MODES.iter().any(|m| m.tabs.contains(&i)), "no mode shows {name}");
        }
        for m in MODES {
            assert!(nodalia_theme::icons::suite::get(m.icon).is_some(), "{}: {}", m.id, m.icon);
            assert!(m.tabs.iter().all(|t| *t < ribbon::TABS.len()));
        }
    }

    #[test]
    fn a_tab_of_another_mode_shows_the_mode_that_has_it() {
        let mut ui = UiState::default();
        assert_eq!(current(&ui).id, "drawing");
        ui.ribbon_tab = tab::BUILDING;
        assert_eq!(current(&ui).id, "building");
        // A tab both have stays where the person was.
        ui.ribbon_tab = tab::VIEW;
        ui.ribbon_mode = "civil".into();
        assert_eq!(current(&ui).id, "civil");
        ui.ribbon_mode = "no such mode".into();
        assert_eq!(current(&ui).id, "drawing");
        // The Block Editor's tab is nobody's: the mode stays.
        ui.ribbon_mode = "building".into();
        ui.ribbon_tab = ribbon::TABS.len();
        assert_eq!(current(&ui).id, "building");
    }

    /// A mode is offered only when what it opens on works: no button that answers "unknown command".
    #[test]
    fn a_mode_whose_tools_do_not_run_is_not_offered() {
        let ids: Vec<&str> = offered().iter().map(|m| m.id).collect();
        assert!(["drawing", "building", "civil"].iter().all(|id| ids.contains(id)), "{ids:?}");
        assert_eq!(ids.contains(&"modeling"), forja_engine::cmd::find_command("extrude").is_some(), "{ids:?}");
        for t in [tab::HOME, tab::ANNOTATE, tab::PARAMETRIC, tab::BUILDING, tab::TERRAIN, tab::ALIGNMENT, tab::PIPES] {
            assert!(ribbon::all_run(t), "a tool of {} does not run", ribbon::TABS[t]);
        }
        let mut ui = UiState { ribbon_mode: "modeling".into(), ribbon_tab: tab::MODELING, ..UiState::default() };
        if !ids.contains(&"modeling") {
            assert_eq!(current(&ui).id, "drawing");
            open(&mut ui, "modeling");
            assert_eq!(ui.ribbon_tab, tab::MODELING, "a mode that is not offered does not open");
        }
    }

    #[test]
    fn opening_a_mode_goes_to_its_first_tab() {
        let mut ui = UiState::default();
        open(&mut ui, "civil");
        assert_eq!((ui.ribbon_mode.as_str(), ui.ribbon_tab), ("civil", tab::TERRAIN));
        open(&mut ui, "no such mode");
        assert_eq!(ui.ribbon_mode, "civil");
        assert_eq!(tab_name(current(&ui), tab::HOME), "Drafting");
        assert_eq!(tab_name(&MODES[0], tab::HOME), "Home");
    }
}
