//! Plot Stamp (PLOTSTAMP): what the stamp says and where it goes on the sheet. Every change runs
//! `plotstamp`, so scripts and the dialog agree; the settings are the session's and the app keeps
//! them between runs.

use egui::{Rect, RichText, Sense, Stroke, vec2};
use forja_doc::{MAX_STAMP_FIELD, PlotStamp, StampCorner};
use serde_json::{Value, json};

use super::{Action, num_field, set_temp, temp};
use crate::CadApp;
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

/// Set when the Plot dialog opened this one: closing goes back to it.
const FROM_PLOT: &str = "plot_stamp_from_plot";

const CORNERS: [(StampCorner, &str); 4] = [
    (StampCorner::TopLeft, "Top left"),
    (StampCorner::BottomLeft, "Bottom left"),
    (StampCorner::BottomRight, "Bottom right"),
    (StampCorner::TopRight, "Top right"),
];

/// Open the dialog from the Plot dialog, which comes back when it closes.
pub(super) fn open_from_plot(app: &mut CadApp, ctx: &egui::Context) {
    set_temp(ctx, FROM_PLOT, true);
    app.ui.dialog = Some("plotstamp".into());
}

pub(super) fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) -> Action {
    let st = app.session.settings.plot_stamp.clone();
    let mut change: Option<Value> = None;
    let mut close = false;
    crate::ndl_window::Window::new(crate::tl!("Plot Stamp")).id(egui::Id::unique("Plot Stamp")).open(open).collapsible(false).resizable(false).show(
        ctx,
        |ui| {
            let mut on = st.on;
            if ui.check(&mut on, crate::tl!("Stamp every plot")).changed() {
                change = Some(json!({ "on": on }));
            }
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| fields(ui, &st, &mut change));
                ui.add_space(12.0);
                ui.vertical(|ui| place(ui, &st, &mut change));
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(crate::tl!("Reset to Defaults")).clicked() {
                    change = Some(json!({ "reset": true, "on": st.on }));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button(crate::tl!("Close")).clicked();
                });
            });
        },
    );
    if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
    if !*open && temp::<bool>(ctx, FROM_PLOT) == Some(true) {
        set_temp(ctx, FROM_PLOT, false);
        app.ui.dialog = Some("plot".into());
    }
    change.map(|p| ("plotstamp", p))
}

fn flag(ui: &mut egui::Ui, on: bool, label: &str, key: &str, change: &mut Option<Value>) {
    let mut on = on;
    if ui.check(&mut on, crate::i18n::t(label)).changed() {
        *change = Some(json!({ key: on }));
    }
}

/// What the stamp says, its font and size.
fn fields(ui: &mut egui::Ui, st: &PlotStamp, change: &mut Option<Value>) {
    ui.label(RichText::new(crate::tl!("Plot stamp fields")).strong());
    for (on, label, key) in [
        (st.drawing_name, "Drawing name", "drawingName"),
        (st.layout_name, "Layout name", "layoutName"),
        (st.date_time, "Date and time", "dateTime"),
        (st.login_name, "Login name", "loginName"),
        (st.device_name, "Device name", "deviceName"),
        (st.paper_size, "Paper size", "paperSize"),
        (st.plot_scale, "Plot scale", "plotScale"),
    ] {
        flag(ui, on, label, key, change);
    }
    ui.add_space(6.0);
    egui::Grid::new("plot_stamp_text").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        for (value, label, key, empty) in
            [(&st.user1, "User field 1", "user1", true), (&st.user2, "User field 2", "user2", true), (&st.font, "Font", "font", false)]
        {
            let label = ui.label(crate::i18n::t(label));
            if let Some(text) = text_field(ui, key, value, label.id).filter(|t| empty || !t.is_empty()) {
                *change = Some(json!({ key: text }));
            }
            ui.end_row();
        }
        let label = ui.label(crate::tl!("Text height (mm)"));
        if let Some(h) = num_field(ui, "plot_stamp_height", st.height, Some(label.id)) {
            *change = Some(json!({ "height": h }));
        }
        ui.end_row();
    });
    flag(ui, st.single_line, "Single line plot stamp", "singleLine", change);
}

/// Where the stamp goes, over a sketch of the sheet.
fn place(ui: &mut egui::Ui, st: &PlotStamp, change: &mut Option<Value>) {
    ui.label(RichText::new(crate::tl!("Location and offset")).strong());
    sketch(ui, st);
    ui.add_space(6.0);
    egui::Grid::new("plot_stamp_place").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let label = ui.label(crate::tl!("Location"));
        let name = CORNERS.iter().find(|(c, _)| *c == st.location).map_or("", |(_, n)| *n);
        let corners = crate::ndl_widgets::combo("plot_stamp_corner").selected_text(crate::i18n::t(name)).width(150.0).show_ui(ui, |ui| {
            for (corner, name) in CORNERS {
                if ui.selectable_label(corner == st.location, crate::i18n::t(name)).clicked() && corner != st.location {
                    *change = Some(json!({ "location": corner.as_str() }));
                }
            }
        });
        corners.response.labelled_by(label.id);
        ui.end_row();
        for (i, label) in [(0, "X offset (mm)"), (1, "Y offset (mm)")] {
            let label = ui.label(crate::i18n::t(label));
            if let Some(v) = num_field(ui, ("plot_stamp_offset", i), st.offset[i], Some(label.id)) {
                let mut offset = st.offset;
                offset[i] = v;
                *change = Some(json!({ "offset": offset }));
            }
            ui.end_row();
        }
    });
    flag(ui, st.vertical, "Vertical stamp", "vertical", change);
    flag(ui, st.upside_down, "Stamp upside down", "upsideDown", change);
    if ui.choice(!st.from_paper_border, crate::tl!("Offset from the printable area")).clicked() && st.from_paper_border {
        *change = Some(json!({ "fromPaperBorder": false }));
    }
    if ui.choice(st.from_paper_border, crate::tl!("Offset from the paper border")).clicked() && !st.from_paper_border {
        *change = Some(json!({ "fromPaperBorder": true }));
    }
}

/// A text field that commits on Enter or focus loss and, unlike `expr_field`, can be emptied.
fn text_field(ui: &mut egui::Ui, key: &str, value: &str, label: egui::Id) -> Option<String> {
    let id = egui::Id::unique(("plot_stamp", key));
    let mut buf = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.to_string());
    let edit = egui::TextEdit::singleline(&mut buf).frame(crate::theme::field()).id(id.with("te")).char_limit(MAX_STAMP_FIELD).desired_width(150.0);
    let r = ui.add(edit).labelled_by(label);
    if ui.memory(|m| m.has_focus(id.with("te"))) {
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    (r.lost_focus() && buf.trim() != value).then(|| buf.trim().to_string())
}

/// The corner of `area` the stamp's bar sits in on the sketch.
fn bar(area: Rect, st: &PlotStamp) -> Rect {
    let size = if st.vertical { vec2(5.0, 56.0) } else { vec2(72.0, 5.0) };
    let align = match st.location {
        StampCorner::TopLeft => egui::Align2::LEFT_TOP,
        StampCorner::BottomLeft => egui::Align2::LEFT_BOTTOM,
        StampCorner::BottomRight => egui::Align2::RIGHT_BOTTOM,
        StampCorner::TopRight => egui::Align2::RIGHT_TOP,
    };
    align.align_size_within_rect(size, area)
}

/// A sheet with its printable area and the stamp's place on it (not to scale).
fn sketch(ui: &mut egui::Ui, st: &PlotStamp) {
    let t = Tokens::get();
    let (sheet, _) = ui.allocate_exact_size(vec2(170.0, 120.0), Sense::hover());
    let printable = sheet.shrink(9.0);
    let p = ui.painter();
    p.rect_filled(sheet, 0.0, t.field);
    p.rect_stroke(sheet, 0.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    p.rect_stroke(printable, 0.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
    let area = if st.from_paper_border { sheet } else { printable };
    p.rect_filled(bar(area.shrink(3.0), st), 1.0, t.accent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sketch_puts_the_stamp_in_its_corner() {
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(170.0, 120.0));
        let at = |location, vertical| bar(area, &PlotStamp { location, vertical, ..PlotStamp::default() });
        assert_eq!(at(StampCorner::TopLeft, false).min, area.min);
        assert_eq!(at(StampCorner::BottomRight, false).max, area.max);
        assert_eq!(at(StampCorner::BottomLeft, false).left_bottom(), area.left_bottom());
        let side = at(StampCorner::TopRight, true);
        assert_eq!(side.right_top(), area.right_top());
        assert!(side.height() > side.width());
    }
}
