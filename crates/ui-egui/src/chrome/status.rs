//! The status bar: an island along the bottom of the window with the layout tabs, the cursor's
//! coordinates, the drafting aids and the annotation or viewport scale.

use egui::{FontId, Rect, Sense, pos2, vec2};
use nodalia_theme::engineering::{self as eng, layout, menu};
use serde_json::json;

use super::{annoscale, coordinate_text, live_message};
use crate::CadApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

/// The island's height, and the margin inside its left and right ends.
const HEIGHT: f32 = 34.0;
const PAD: f32 = 10.0;
/// Widest layout tab name before it is cut with "…".
const LAYOUT_TAB_TEXT: f32 = 150.0;
/// Room on both sides of a layout tab's name.
const TAB_PAD: f32 = 8.0;
/// Room the layout tabs leave for the coordinates and messages.
const READOUT_MIN: f32 = 150.0;
/// The least the layout tabs and the readout keep when the drafting aids are laid out.
const LEFT_MIN: f32 = 330.0;

/// A drafting aid: its short name on the bar, whether it is on, its command and its full name.
struct Aid {
    short: &'static str,
    on: bool,
    command: &'static str,
    name: &'static str,
}

const fn aid(short: &'static str, on: bool, command: &'static str, name: &'static str) -> Aid {
    Aid { short, on, command, name }
}

/// The aids named on the bar, the first ones kept longest when the window gets narrow, and the
/// ones that are always in the menu beside them.
fn aids(app: &CadApp) -> (Vec<Aid>, Vec<Aid>) {
    use forja_engine::snap::mode;
    let s = &app.session.settings;
    let annotations = app.session.doc().is_ok_and(|d| d.anno_all_visible());
    let bar = vec![
        aid("GRID", s.gridmode, "grid", "Grid (F7)"),
        aid("SNAP", s.snapmode, "snap", "Snap Mode (F9)"),
        aid("ORTHO", s.orthomode, "ortho", "Ortho Mode (F8)"),
        aid("OSNAP", s.osmode & mode::OFF == 0 && s.osmode != 0, "osnap", "Object Snap (F3)"),
        aid("POLAR", s.polarmode, "polar", "Polar Tracking (F10)"),
        aid("OTRACK", s.otrack, "otrack", "Object Snap Tracking (F11)"),
        aid("DYN", s.dynmode, "dynmode", "Dynamic Input (F12)"),
        aid("LWT", s.lwdisplay, "lwdisplay", "Show/Hide Lineweight"),
    ];
    let menu = vec![
        aid("", s.isodraft, "isodraft", "Isometric Drafting"),
        aid("", s.transparency_display, "transparencydisplay", "Show/Hide Transparency"),
        aid("", s.qpmode, "qpmode", "Quick Properties"),
        aid("", annotations, "annovisible.toggle", "Annotation Visibility"),
    ];
    (bar, menu)
}

/// `text` laid out on one line no wider than `max_width`, ending in "…" when it had to be cut;
/// and whether it was.
fn elided(p: &egui::Painter, text: &str, font: FontId, color: egui::Color32, max_width: f32) -> (std::sync::Arc<egui::Galley>, bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_width.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = p.layout_job(job);
    let cut = galley.elided;
    (galley, cut)
}

/// Which of the tabs with these `widths` to show in `room`: all of them when they fit, else a run
/// that holds the `active` one (shown even when it alone is too wide), starting as early as it can.
fn visible_tabs(widths: &[f32], active: Option<usize>, room: f32) -> std::ops::Range<usize> {
    let fits = |range: std::ops::Range<usize>| widths.get(range).is_some_and(|w| w.iter().sum::<f32>() <= room);
    let mut end = 0;
    while end < widths.len() && fits(0..end + 1) {
        end += 1;
    }
    let Some(active) = active.filter(|a| *a >= end && *a < widths.len()) else { return 0..end };
    let mut start = active;
    while start > 0 && fits(start - 1..active + 1) {
        start -= 1;
    }
    start..active + 1
}

fn rule(p: &egui::Painter, x: f32, cy: f32, t: &Tokens) {
    p.vline(x, cy - 9.0..=cy + 9.0, egui::Stroke::new(1.0, t.border));
}

/// Draws the bar. The layout tabs keep to the left whatever is docked beside the drawing; the
/// readout and the aids keep to the right.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let panel = egui::Panel::bottom("cc_status").exact_size(HEIGHT + layout::GAP).show_separator_line(false).frame(egui::Frame::NONE);
    panel.show(ui, |ui| {
        let full = ui.max_rect();
        let r = Rect::from_min_max(pos2(full.left() + layout::GAP, full.top()), pos2(full.right() - layout::GAP, full.top() + HEIGHT));
        let p = ui.painter().clone();
        p.rect_filled(r, layout::ISLAND_RADIUS, t.panel);
        // The bar keeps its clicks from the drawing under it.
        ui.interact(r, ui.scope_id().with("status_island"), Sense::click());
        // Clear the status message on time even when no input arrives (the app only repaints on input).
        if let Some((_, left)) = live_message(app) {
            ui.ctx().request_repaint_after(left);
        }
        let right = aids_row(app, ui, r);
        let x = layout_tabs(app, ui, r, right);
        readout(app, ui, r, x, right);
    });
}

/// The right-hand side: the aids' names, the scale and the menu with the rest. Returns its left edge.
fn aids_row(app: &mut CadApp, ui: &mut egui::Ui, r: Rect) -> f32 {
    let t = Tokens::get();
    let look = eng::Look::new(crate::theme::ndl_palette()).with_drafting();
    let p = ui.painter().clone();
    let cy = r.center().y;
    let mut chosen: Option<&str> = None;
    let more = Rect::from_center_size(pos2(r.right() - PAD - 11.0, cy), vec2(24.0, 24.0));
    let mut right = more.left() - 6.0;
    // The annotation scale list (model space).
    right = annoscale::status(app, ui, right, cy);
    // MODEL / PAPER (layouts only): toggles MSPACE and PSPACE like AutoCAD's status button.
    if matches!(app.session.layout_space(), forja_doc::Space::Paper(_)) {
        // Scale and lock of the active or selected viewport.
        right = crate::vpscale::status(app, ui, right, cy) - 4.0;
        right = crate::vpscale::maximize_button(app, ui, right, cy) - 6.0;
        let model = app.session.state().is_ok_and(|st| st.mspace.is_some());
        let label = if model { "MODEL" } else { "PAPER" };
        let g = p.layout_no_wrap(crate::i18n::t(label).into(), short_font(), t.text);
        let br = Rect::from_min_max(pos2(right - g.size().x - 14.0, cy - 10.0), pos2(right, cy + 10.0));
        let resp = ui.interact(br, ui.scope_id().with("mspace_toggle"), Sense::click());
        p.rect_filled(br, 6.0, if resp.hovered() { t.control_hover } else { t.control });
        p.galley(br.center() - g.size() / 2.0, g, t.text);
        icons::describe_control(ui, &resp, label, None, false);
        if resp.on_hover_text(crate::tl!("Switch between model space in a viewport and paper space")).clicked() {
            let _ = app.run(if model { "pspace" } else { "mspace" }, json!({}));
            app.canvas.list = None;
        }
        right = br.left();
    }
    right -= 10.0;
    rule(&p, right, cy, &t);
    right -= 8.0;

    let (bar, rest) = aids(app);
    let names: Vec<_> = bar.iter().map(|a| p.layout_no_wrap(crate::i18n::t(a.short).into(), short_font(), t.text_dim)).collect();
    let width = |i: usize| names.get(i).map_or(0.0, |g| g.size().x + 14.0);
    let room = right - r.left() - LEFT_MIN;
    let mut shown = 0;
    let mut used = 0.0;
    while shown < bar.len() && used + width(shown) + 2.0 <= room {
        used += width(shown) + 2.0;
        shown += 1;
    }
    let mut x = right - used;
    let left = x;
    for (i, (a, g)) in bar.iter().zip(&names).enumerate().take(shown) {
        let br = Rect::from_min_size(pos2(x, cy - 10.0), vec2(width(i), 20.0));
        let resp = ui.interact(br, ui.scope_id().with(("tg", a.name)), Sense::click());
        if a.on {
            p.rect_filled(br, 6.0, t.cmd_keyword_hover);
        } else if resp.hovered() {
            p.rect_filled(br, 6.0, t.control_hover);
        }
        let ink = if a.on { t.text } else { t.text_dim };
        p.galley_with_override_text_color(br.center() - g.size() / 2.0, g.clone(), ink);
        icons::describe_control(ui, &resp, a.name, Some(a.on), false);
        if resp.on_hover_text(crate::i18n::t(a.name)).clicked() {
            chosen = Some(a.command);
        }
        x += br.width() + 2.0;
    }

    let resp = ui.interact(more, ui.scope_id().with("drafting_aids"), Sense::click());
    if resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp)) {
        p.rect_filled(more, 6.0, t.control_hover);
    }
    icons::paint(&p, more.shrink(3.5), Icon::Gear, false);
    icons::describe_control(ui, &resp, "Drafting aids", None, false);
    let resp = resp.on_hover_text(crate::tl!("Drafting aids"));
    list_popup(&resp, &look).show(|ui| {
        ui.set_min_width(menu::metric::MIN_WIDTH);
        for a in bar.iter().skip(shown).chain(&rest) {
            if menu::item(ui, &look, &menu::Item::new(crate::i18n::t(a.name)).checked(a.on)).clicked() {
                chosen = Some(a.command);
                ui.close();
            }
        }
        menu::separator(ui, &look);
        if menu::item(ui, &look, &menu::Item::new(crate::tl!("Drafting Settings")).gutter()).clicked() {
            chosen = Some("ui.dialog.dsettings");
            ui.close();
        }
    });
    // The toggles don't cancel the active command (#1108); the dialog starts its own.
    match chosen {
        Some(c) if c.starts_with("ui.") => app.start(c),
        Some(c) => crate::menus::run_transparent(app, c),
        None => {}
    }
    if shown > 0 {
        rule(&p, left - 8.0, cy, &t);
        left - 18.0
    } else {
        right
    }
}

/// How wide the lists of scales are: the longest imperial scale fits.
pub(crate) const LIST_W: f32 = 168.0;

/// The menu a value or button of the bar opens: over the bar's own island, one gap above it, with
/// its right edge on the button's.
pub(crate) fn list_popup<'a>(button: &'a egui::Response, look: &eng::Look) -> egui::Popup<'a> {
    let above = (layout::STATUS_BAR - button.rect.height()).max(0.0) / 2.0 + nodalia_theme::component::WINDOW_GAP;
    menu::popup(egui::Popup::from_toggle_button_response(button), look).align(egui::RectAlign::TOP_END).gap(above)
}

/// A value of the bar with the list it opens, ending at `right`: its text and an arrow.
pub(crate) fn list_chip(ui: &egui::Ui, id: &str, text: &str, ink: egui::Color32, right: f32, cy: f32) -> egui::Response {
    let t = Tokens::get();
    let p = ui.painter();
    let (g, _) = elided(p, text, short_font(), ink, 150.0);
    let r = Rect::from_min_max(pos2(right - g.size().x - 28.0, cy - 10.0), pos2(right, cy + 10.0));
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    if resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp)) {
        p.rect_filled(r, 6.0, t.control_hover);
    }
    p.galley(pos2(r.left() + 7.0, cy - g.size().y / 2.0), g, ink);
    crate::palettes::flat_icon(p, Rect::from_center_size(pos2(r.right() - 11.0, cy), vec2(11.0, 11.0)), "chevron-down", t.text_dim);
    resp
}

/// The font of the aids' short names.
fn short_font() -> FontId {
    FontId::new(eng::size::CAPTION, eng::panel_title().family)
}

/// The layout list and the layout tabs: Model, "+", then the layouts that fit before `right` (the
/// current one always); the list reaches the rest. Returns where they end.
fn layout_tabs(app: &mut CadApp, ui: &mut egui::Ui, r: Rect, right: f32) -> f32 {
    let t = Tokens::get();
    let p = ui.painter().clone();
    let cy = r.center().y;
    let mut x = r.left() + PAD;
    let br = Rect::from_center_size(pos2(x + 10.0, cy), vec2(20.0, 20.0));
    let list = ui.interact(br, ui.scope_id().with(("sb", "Layout list")), Sense::click());
    if list.hovered() {
        p.rect_filled(br, 6.0, t.control_hover);
    }
    icons::paint(&p, br.shrink(3.0), Icon::Menu, false);
    icons::describe_control(ui, &list, "Layout list", None, false);
    let list = list.on_hover_text(crate::tl!("Layout list"));
    x = br.right() + 4.0;

    let mut tabs: Vec<String> = vec!["Model".into()];
    let cur = app.session.state().map(|s| match &s.space {
        forja_doc::Space::Model => "Model".to_string(),
        forja_doc::Space::Paper(n) => n.clone(),
    });
    if let Ok(st) = app.session.state() {
        let mut ls: Vec<_> = st.doc.layouts.iter().collect();
        ls.sort_by_key(|l| l.tab_order);
        tabs.extend(ls.iter().map(|l| l.name.clone()));
    }
    let shown_name = |i: usize, name: &str| if i == 0 { crate::tl!("Model").to_string() } else { name.to_string() };
    let limit = (right - READOUT_MIN).max(x);
    let active_tab = tabs.iter().position(|n| cur.as_deref().is_ok_and(|c| c == n));
    let font = |i: usize| if active_tab == Some(i) { FontId::new(eng::size::BODY, eng::panel_title().family) } else { crate::theme::body() };
    let labels: Vec<_> = tabs.iter().enumerate().map(|(i, n)| elided(&p, &shown_name(i, n), font(i), t.text, LAYOUT_TAB_TEXT)).collect();
    let widths: Vec<f32> = labels.iter().map(|(g, _)| g.size().x + 2.0 * TAB_PAD).collect();
    // Model and "+" stay; the layouts share what is left.
    let layouts = widths.get(1..).unwrap_or_default();
    let room = limit - x - widths.first().copied().unwrap_or(0.0) - 24.0;
    let active_layout = active_tab.and_then(|a| a.checked_sub(1));
    let mut shown = visible_tabs(layouts, active_layout, room);
    let hidden = shown.len() < layouts.len();
    if hidden {
        shown = visible_tabs(layouts, active_layout, room - 24.0);
    }
    let clip = Rect::from_min_max(r.min, pos2(limit.max(r.left()), r.bottom()));
    let tp = p.with_clip_rect(clip);
    let mut switch = None;
    for (i, (name, (g, cut))) in tabs.iter().zip(labels).enumerate() {
        if i > 0 && !shown.contains(&(i - 1)) {
            continue;
        }
        let w = g.size().x + 2.0 * TAB_PAD;
        let tr = Rect::from_min_size(pos2(x, r.top() + 4.0), vec2(w, r.height() - 8.0)).intersect(clip);
        let active = active_tab == Some(i);
        let resp = ui.interact(tr, ui.scope_id().with(("lt", i)), Sense::click());
        let color = if active || resp.hovered() { t.text } else { t.text_dim };
        tp.galley_with_override_text_color(pos2(tr.left() + TAB_PAD, tr.center().y - g.size().y / 2.0), g, color);
        icons::describe_control(ui, &resp, name, Some(active), true);
        let resp = if cut { resp.on_hover_text(shown_name(i, name)) } else { resp };
        if resp.clicked() {
            switch = Some(name.clone());
        }
        crate::shortcut_menus::attach(app, &resp, |app| crate::shortcut_menus::layout_tab_entries(app, name));
        x += w;
        if i == 0 {
            let pr = Rect::from_center_size(pos2(x + 10.0, cy), vec2(20.0, 20.0));
            let presp = ui.interact(pr, ui.scope_id().with("layout_plus"), Sense::click());
            if presp.hovered() {
                p.rect_filled(pr, 6.0, t.control_hover);
            }
            icons::paint(&p, pr.shrink(4.0), Icon::Plus, false);
            icons::describe_control(ui, &presp, "New layout", None, false);
            if presp.on_hover_text(crate::tl!("New layout")).clicked()
                && let Ok(v) = app.run("layout.new", json!({}))
                && let Some(n) = v.get("name").and_then(serde_json::Value::as_str)
            {
                switch = Some(n.to_string());
            }
            x += 24.0;
        }
    }
    // The layouts that didn't fit, behind a button after the last tab shown.
    let more = hidden.then(|| {
        let mr = Rect::from_center_size(pos2(x + 10.0, cy), vec2(20.0, 20.0));
        let resp = ui.interact(mr, ui.scope_id().with("layout_more"), Sense::click());
        if resp.hovered() {
            p.rect_filled(mr, 6.0, t.control_hover);
        }
        icons::paint(&p, mr.shrink(4.0), Icon::ChevronDown, false);
        icons::describe_control(ui, &resp, "Layout list", None, false);
        x += 24.0;
        resp.on_hover_text(crate::tl!("Layout list"))
    });
    let look = eng::Look::new(crate::theme::ndl_palette());
    for button in [Some(list), more].into_iter().flatten() {
        list_popup(&button, &look).align(egui::RectAlign::TOP_START).show(|ui| {
            ui.set_min_width(menu::metric::MIN_WIDTH);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, name) in tabs.iter().enumerate() {
                    if menu::item(ui, &look, &menu::Item::new(&shown_name(i, name)).checked(active_tab == Some(i))).clicked() {
                        switch = Some(name.clone());
                        ui.close();
                    }
                }
            });
        });
    }
    if let Some(n) = switch {
        let _ = app.run("layout.set", json!({ "name": n }));
    }
    x
}

/// The cursor's coordinates, or a transient message in their place, between `left` and `right`.
/// Cut short with a tooltip when it doesn't fit, so it never covers the layout tabs.
fn readout(app: &CadApp, ui: &mut egui::Ui, r: Rect, left: f32, right: f32) {
    let t = Tokens::get();
    let left = left + 8.0;
    let width = right - left;
    let message = live_message(app).map(|(message, _)| message.to_string());
    let Some(text) = message.clone().or_else(|| app.canvas.cursor.map(|c| coordinate_text(app, c))) else { return };
    if width <= 4.0 {
        return;
    }
    let p = ui.painter();
    let mut job = egui::text::LayoutJob::default();
    if message.is_some() {
        job = egui::text::LayoutJob::simple_singleline(text.clone(), crate::theme::body(), t.warn);
    } else {
        for (axis, value) in ["X ", "   Y "].iter().zip(text.split(", ")) {
            job.append(axis, 0.0, egui::TextFormat::simple(crate::theme::mono(), t.text_dim));
            job.append(value, 0.0, egui::TextFormat::simple(crate::theme::mono(), t.text));
        }
    }
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    let rect = Rect::from_min_max(pos2(left, r.top()), pos2(right, r.bottom()));
    let x = if message.is_some() { left } else { right - galley.size().x };
    p.with_clip_rect(rect).galley(pos2(x, r.center().y - galley.size().y / 2.0), galley, t.text);
    ui.interact(rect, ui.scope_id().with("status_readout"), Sense::hover()).on_hover_text(text);
}

#[cfg(test)]
mod tests {
    use super::visible_tabs;

    #[test]
    fn layout_tabs_that_do_not_fit_keep_the_current_one() {
        let w = [50.0; 6];
        // All fit, with or without a current tab.
        assert_eq!(visible_tabs(&w, None, 300.0), 0..6);
        assert_eq!(visible_tabs(&w, Some(5), 300.0), 0..6);
        // Too many: the first ones, unless the current one is further on.
        assert_eq!(visible_tabs(&w, None, 170.0), 0..3);
        assert_eq!(visible_tabs(&w, Some(1), 170.0), 0..3);
        assert_eq!(visible_tabs(&w, Some(4), 170.0), 2..5);
        // No room at all: nothing but the current tab; hostile numbers don't panic.
        assert_eq!(visible_tabs(&w, None, -10.0), 0..0);
        assert_eq!(visible_tabs(&w, Some(3), 0.0), 3..4);
        assert_eq!(visible_tabs(&w, Some(9), f32::NAN), 0..0);
        assert_eq!(visible_tabs(&[], Some(0), 100.0), 0..0);
    }
}
