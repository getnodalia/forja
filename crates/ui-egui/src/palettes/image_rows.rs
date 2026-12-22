//! The Properties palette's rows for raster images: where they are, IMAGEADJUST's settings and
//! how they are shown.

use forja_doc::Image;
use serde_json::{Value, json};

use super::{VARIES, edit_field, number, pick_menu, prop_row, read_only};

/// How the palette writes numbers.
pub(super) struct Format<'a> {
    pub length: &'a dyn Fn(f64) -> String,
    /// A direction in radians.
    pub angle: &'a dyn Fn(f64) -> String,
}

/// What `f` gives for every image, `*VARIES*` when it isn't the same.
fn shared(images: &[&Image], f: impl Fn(&Image) -> String) -> String {
    let mut all = images.iter().map(|i| f(i));
    let first = all.next().unwrap_or_default();
    if all.all(|v| v == first) { first } else { VARIES.into() }
}

/// The rows; an edit goes to `set` as `properties.set` parameters, a typed value that isn't a
/// number to `bad`.
pub(super) fn show(
    ui: &mut egui::Ui,
    images: &[&Image],
    ids: &[String],
    format: &Format<'_>,
    group: &dyn Fn(&mut egui::Ui, &str),
    set: &mut Option<Value>,
    bad: &mut Option<String>,
) {
    group(ui, "Geometry");
    let length = format.length;
    for (label, value) in [
        ("Position X", shared(images, |i| length(i.insert.x))),
        ("Position Y", shared(images, |i| length(i.insert.y))),
        ("Position Z", shared(images, |i| length(i.insert.z))),
        ("Rotation", shared(images, |i| (format.angle)(i.u.xy().angle()))),
        ("Width", shared(images, |i| length(i.u.xy().len() * i.size.x))),
        ("Height", shared(images, |i| length(i.v.xy().len() * i.size.y))),
    ] {
        prop_row(ui, label, |ui| read_only(ui, &value));
    }
    group(ui, "Image Adjust");
    for (label, key, value) in [
        ("Brightness", "brightness", shared(images, |i| i.brightness.to_string())),
        ("Contrast", "contrast", shared(images, |i| i.contrast.to_string())),
        ("Fade", "fade", shared(images, |i| i.fade.to_string())),
    ] {
        prop_row(ui, label, |ui| {
            if let Some(v) = number(edit_field(ui, ui.scope_id().with((key, ids)), value), bad) {
                *set = Some(json!({ "handles": ids, key: v }));
            }
        });
    }
    group(ui, "Misc");
    prop_row(ui, "Name", |ui| read_only(ui, &shared(images, |i| i.name.clone())));
    prop_row(ui, "Path", |ui| read_only(ui, &shared(images, |i| i.path.clone())));
    let yes_no = |on: bool| crate::i18n::t(if on { "Yes" } else { "No" }).to_string();
    for (label, key, value) in [
        ("Show image", "showImage", shared(images, |i| yes_no(i.display & Image::SHOWN != 0))),
        ("Show clipped", "showClipped", shared(images, |i| yes_no(i.clipping))),
        ("Background transparency", "backgroundTransparency", shared(images, |i| yes_no(i.display & Image::TRANSPARENT != 0))),
    ] {
        prop_row(ui, label, |ui| {
            if let Some(picked) = pick_menu(ui, &value, [true, false].map(yes_no)) {
                *set = Some(json!({ "handles": ids, key: picked == yes_no(true) }));
            }
        });
    }
}
