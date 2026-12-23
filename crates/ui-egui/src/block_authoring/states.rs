//! The Visibility States dialog (BVSTATE): the states of the block in the Block Editor, which one
//! is shown, and making, renaming, ordering and deleting them. Each button is one BVSTATE.

use egui::RichText;
use forja_engine::blockedit::BlockElements;
use serde_json::{Value, json};

use crate::CadApp;
use crate::canvas::blockelements;
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

/// The dialog's name in `ui.dialog`.
pub const DIALOG: &str = "bvstate";

/// What a new state shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shows {
    #[default]
    Like,
    Hide,
    Show,
}

#[derive(Default)]
pub struct State {
    /// The state picked in the list.
    picked: String,
    /// The name typed, for New and Rename.
    name: String,
    shows: Shows,
    error: Option<String>,
}

pub(super) fn open(app: &mut CadApp, all: &BlockElements) -> Result<Value, String> {
    let Some(current) = all.state.clone() else {
        return Err(crate::tl!("The block has no visibility parameter. Add one first.").to_string());
    };
    app.block_authoring.states = State { name: current.clone(), picked: current, ..State::default() };
    app.ui.dialog = Some(DIALOG.into());
    Ok(Value::Null)
}

/// `states` with the one at `from` moved to `to`.
fn moved(states: &[String], from: usize, to: usize) -> Vec<String> {
    let mut v = states.to_vec();
    if from < v.len() && to < v.len() {
        let s = v.remove(from);
        v.insert(to, s);
    }
    v
}

pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let all = blockelements::elements(app).unwrap_or_default();
    // The Block Editor closed, or the parameter was undone or deleted.
    let Some(current) = all.state.clone() else {
        *open = false;
        return;
    };
    let st = &mut app.block_authoring.states;
    if !all.states.contains(&st.picked) {
        st.picked = current.clone();
        st.name = current.clone();
    }
    let at = all.states.iter().position(|s| *s == st.picked).unwrap_or_default();
    let last = all.states.len().saturating_sub(1);
    let mut run: Option<Value> = None;
    let mut done = false;
    crate::ndl_window::Window::new(crate::tl!("Visibility States"))
        .id(egui::Id::unique("Visibility States"))
        .open(open)
        .resizable(false)
        .default_width(420.0)
        .show(ctx, |ui| {
            egui::Frame::NONE.fill(Tokens::get().chrome_dark).corner_radius(6).inner_margin(6).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(170.0).min_scrolled_height(170.0).auto_shrink([false, false]).show(ui, |ui| {
                    for s in &all.states {
                        let text = if *s == current { RichText::new(crate::tf!("{name} (current)", name = s)).strong() } else { RichText::new(s) };
                        let r = ui.selectable_label(st.picked == *s, text);
                        if r.clicked() {
                            st.picked.clone_from(s);
                            st.name.clone_from(s);
                            st.error = None;
                        }
                        if r.double_clicked() {
                            run = Some(json!({ "action": "set", "name": s }));
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(st.picked != current, egui::Button::new(crate::tl!("Set Current"))).clicked() {
                    run = Some(json!({ "action": "set", "name": st.picked }));
                }
                if ui.add_enabled(at > 0, egui::Button::new(crate::tl!("Move Up"))).clicked() {
                    run = Some(json!({ "action": "order", "order": moved(&all.states, at, at.saturating_sub(1)) }));
                }
                if ui.add_enabled(at < last, egui::Button::new(crate::tl!("Move Down"))).clicked() {
                    run = Some(json!({ "action": "order", "order": moved(&all.states, at, at + 1) }));
                }
                if ui.add_enabled(last > 0, egui::Button::new(crate::tl!("Delete"))).clicked() {
                    run = Some(json!({ "action": "delete", "name": st.picked }));
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let label = ui.label(crate::tl!("Name:"));
                ui.add(egui::TextEdit::singleline(&mut st.name).frame(crate::theme::field()).desired_width(200.0)).labelled_by(label.id);
            });
            ui.label(crate::tl!("A new state starts:"));
            ui.radio_choice(&mut st.shows, Shows::Like, crate::tl!("As the current state"));
            ui.radio_choice(&mut st.shows, Shows::Hide, crate::tl!("With every object hidden"));
            ui.radio_choice(&mut st.shows, Shows::Show, crate::tl!("With every object visible"));
            let typed = st.name.trim().to_string();
            let taken = all.states.iter().any(|s| s.eq_ignore_ascii_case(&typed));
            ui.horizontal(|ui| {
                if ui.add_enabled(!taken, egui::Button::new(crate::tl!("New State"))).clicked() {
                    let shows = match st.shows {
                        Shows::Like => "like",
                        Shows::Hide => "hide",
                        Shows::Show => "show",
                    };
                    run = Some(json!({ "action": "new", "name": typed, "shows": shows }));
                }
                if ui.add_enabled(!taken && !typed.is_empty(), egui::Button::new(crate::tl!("Rename"))).clicked() {
                    run = Some(json!({ "action": "rename", "name": st.picked, "to": typed }));
                }
            });
            if let Some(e) = &st.error {
                ui.label(RichText::new(e).color(Tokens::get().warn));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    done = ui.button(crate::tl!("Close")).clicked();
                });
            });
        });
    if done {
        *open = false;
    }
    let Some(params) = run else { return };
    let (new, order) = (params["action"] == "new" || params["action"] == "rename", params["action"] == "order");
    match app.run("bvstate", params) {
        Ok(r) => {
            let st = &mut app.block_authoring.states;
            st.error = None;
            // What was made or renamed is picked; the list moves with an ordered one.
            if new && let Some(c) = r["current"].as_str() {
                st.picked = c.to_string();
            }
            if !order {
                st.name.clone_from(&st.picked);
            }
        }
        Err(e) => app.block_authoring.states.error = Some(e),
    }
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn a_state_moves_one_place_and_never_out_of_the_list() {
        let all = ["a", "b", "c"].map(str::to_string);
        assert_eq!(moved(&all, 0, 1), ["b", "a", "c"]);
        assert_eq!(moved(&all, 2, 1), ["a", "c", "b"]);
        assert_eq!(moved(&all, 2, 3), all);
    }
}
