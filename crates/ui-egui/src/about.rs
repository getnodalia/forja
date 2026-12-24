//! The About window every Nodalia app shows (`nodalia_theme::about`): the heading with its round
//! close button, then the page with Forja's icon, name and version, what it is, the suite it
//! belongs to and the links, in the engineering suite's faces. There are no Contributors or Models
//! tabs; the authors of the code this app began from are credited in `NOTICE`.

use egui::{Rect, TextureHandle};
use nodalia_theme::about as ndl;
use nodalia_theme::engineering::{self as eng, Look};

use crate::ndl_window;

const WEBSITE: &str = "https://getnodalia.com/forja";
const GITHUB: &str = "https://github.com/getnodalia/forja";
const ISSUES: &str = "https://github.com/getnodalia/forja/issues";

pub fn show(ctx: &egui::Context, open: &mut bool) {
    let look = eng::about_look(&Look::new(crate::theme::ndl_palette()));
    let mut close = false;
    let mut link = None;
    ndl_window::Window::new("")
        .id(egui::Id::unique("About Forja"))
        .open(open)
        .title_bar(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_width(ndl::measures::WIDTH);
            close = ndl::heading(ui, &look, crate::tl!("About Forja"), egui::Id::NULL.with("forja.about.close")).closed;
            let version = crate::tf!("Version {version}", version = env!("CARGO_PKG_VERSION"));
            let links = [
                ndl::Link { label: crate::tl!("Forja page"), url: WEBSITE },
                ndl::Link { label: crate::tl!("GitHub"), url: GITHUB },
                ndl::Link { label: crate::tl!("Report an issue"), url: ISSUES },
            ];
            let info = ndl::Info {
                name: "Forja",
                version: &version,
                tagline: crate::tl!("Computer-aided design and drafting: an open-source, clean-room CAD application written in pure Rust."),
                suite: crate::tl!("Part of the Nodalia suite of open engineering tools."),
                links: &links,
                footer: crate::tl!("Open source. No telemetry."),
            };
            let page = ndl::page(ui, &look, &info, |ui, rect: Rect| {
                if let Some(icon) = icon(ui.ctx(), rect.width()) {
                    egui::Image::new(&icon).fit_to_exact_size(rect.size()).paint_at(ui, rect);
                }
            });
            if let Some(i) = page.picked {
                link = links.get(i).map(|l| l.url);
            }
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                let dim = ui.visuals().weak_text_color();
                ui.label(egui::RichText::new(crate::tl!("Not affiliated with Autodesk, Inc.")).small().color(dim));
            });
        });
    if let Some(url) = link {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if close {
        *open = false;
    }
}

/// The app icon at `points`, drawn at that size so it stays sharp; made once per size.
pub(crate) fn icon(ctx: &egui::Context, points: f32) -> Option<TextureHandle> {
    nodalia_app_icon::texture(ctx, &nodalia_app_icon::apps::FORJA, nodalia_app_icon::Style::Face, points)
}
