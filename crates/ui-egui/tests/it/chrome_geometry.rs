//! The real app's painted geometry at native and compact window sizes. Layout tabs stay anchored
//! to the status bar independently of palette visibility and docking, and remain interactive.

use egui::{Rect, Shape, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use forja_engine::Session;
use forja_geom::Vec2;
use forja_ui_egui::{CadApp, Services};

fn harness(width: f32, height: f32, scale: f32, message: bool) -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::default(), Services::default());
    app.run("new", serde_json::json!({})).unwrap();
    app.ui.start_tab = false;
    app.ui.in_window_menu = false;
    app.integrated_titlebar = true;
    if message {
        app.set_status("Drawing saved successfully with a long status message");
    }
    let mut h = Harness::builder().with_size(vec2(width, height)).with_pixels_per_point(scale).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.canvas.cursor = Some(Vec2::new(1234.5, -9876.25));
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);
    h
}

fn visible_text(shape: &Shape, clip: Rect, result: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.visual_bounding_rect().intersect(clip);
            if rect.is_positive() {
                result.push((text.galley.text().to_string(), rect));
            }
        }
        Shape::Vec(shapes) => {
            for shape in shapes {
                visible_text(shape, clip, result);
            }
        }
        _ => {}
    }
}

fn check_status_labels_case(width: f32, height: f32, scale: f32, message: bool, overlaps: &mut Vec<String>) {
    let mut h = harness(width, height, scale, message);
    if let Ok(directory) = std::env::var("NODALIA_UI_VISUAL_DIR") {
        std::fs::create_dir_all(&directory).unwrap();
        h.render().unwrap().save(format!("{directory}/cad-{width}-{scale}-{message}.png")).unwrap();
    }
    let mut texts = Vec::new();
    for shape in &h.output().shapes {
        visible_text(&shape.shape, shape.clip_rect, &mut texts);
    }
    texts.retain(|(_, rect)| rect.center().y > height - 44.0);
    // The current tab is always drawn; the others move to the layout list when the bar is narrow.
    assert!(texts.iter().any(|(text, _)| text == "Model"));
    if width >= 1200.0 {
        assert!(texts.iter().any(|(text, _)| text == "Layout2"));
    }
    for (i, (first, first_rect)) in texts.iter().enumerate() {
        for (second, second_rect) in texts.iter().skip(i + 1) {
            if first_rect.intersects(*second_rect) {
                overlaps.push(format!("{width}px @{scale}: {first:?} {first_rect:?} overlaps {second:?} {second_rect:?}"));
            }
        }
    }
}

#[test]
fn status_labels_never_overlap_at_standard_and_compact_sizes() {
    let mut overlaps = Vec::new();
    for (width, height) in [(1200.0, 760.0), (900.0, 560.0)] {
        for scale in [1.0, 2.0] {
            for message in [false, true] {
                check_status_labels_case(width, height, scale, message, &mut overlaps);
            }
        }
    }
    assert!(overlaps.is_empty(), "{}", overlaps.join("\n"));
}

#[test]
fn layout_tabs_stay_anchored_when_toolsets_toggle_resize_or_move() {
    for scale in [1.0, 2.0] {
        let mut h = harness(1200.0, 760.0, scale, false);
        // The palette and the ribbon are alternatives; this test moves the palette.
        h.state_mut().ui.show_toolbar = false;
        h.state_mut().ui.show_toolsets = true;
        h.run_steps(3);
        let tab_rects =
            |h: &Harness<'_, CadApp>| ["Model", "Layout1", "Layout2"].map(|name| h.get_by_role_and_label(egui::accesskit::Role::Tab, name).rect());
        let original = tab_rects(&h);
        for (command, params) in [
            ("ui.toggle.toolsets", serde_json::json!({})),
            ("ui.toggle.toolsets", serde_json::json!({})),
            ("ui.dock", serde_json::json!({"operation":"resizeSplit", "path":[], "size":{"FixedFirst":360.0}})),
            ("ui.dock", serde_json::json!({"operation":"float", "panel":"toolSets", "rect":[400,120,260,480]})),
            ("ui.dock", serde_json::json!({"operation":"move", "panel":"toolSets", "target":"canvas", "zone":"right"})),
            ("ui.toggle.toolsets", serde_json::json!({})),
            ("ui.toggle.toolsets", serde_json::json!({})),
            ("ui.dock.reset", serde_json::json!({})),
        ] {
            h.state_mut().run(command, params.clone()).unwrap();
            h.run_steps(5);
            assert_eq!(tab_rects(&h), original, "{command} {params} at scale {scale} must not move the tabs");
        }
        // A fixed but oversized blank reservation would stop the jump without fixing the layout.
        let gap = original[0].left() - h.get_by_label("Layout list").rect().right();
        assert!((0.0..=16.0).contains(&gap), "tabs must follow the layout actions, not reserve palette space: {gap}");
    }
}

#[test]
fn layout_tabs_and_add_button_work_with_toolsets_shown_or_hidden() {
    for visible in [true, false] {
        let mut h = harness(1400.0, 760.0, 1.0, false);
        h.state_mut().run("ui.toggle.toolsets", serde_json::json!({"on":visible})).unwrap();
        h.run_steps(5);
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Layout1").click();
        h.run_steps(3);
        assert_eq!(h.state().session.state().unwrap().space, forja_engine::doc::Space::Paper("Layout1".into()));
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Model").click();
        h.run_steps(3);
        assert_eq!(h.state().session.state().unwrap().space, forja_engine::doc::Space::Model);
        // There are two add buttons; exercise the one between Model and the paper-layout tabs.
        let model = h.get_by_role_and_label(egui::accesskit::Role::Tab, "Model").rect();
        h.get_all_by_label("New layout").find(|node| node.rect().left() >= model.right() - 0.5).unwrap().click();
        h.run_steps(3);
        assert_eq!(h.state().session.state().unwrap().space, forja_engine::doc::Space::Paper("Layout3".into()));
        assert_eq!(h.state().session.doc().unwrap().layouts.len(), 3);
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Layout2").click();
        h.run_steps(3);
        assert_eq!(h.state().session.state().unwrap().space, forja_engine::doc::Space::Paper("Layout2".into()));
    }
}

#[test]
fn compact_ribbon_keeps_output_tools_reachable() {
    let mut h = harness(900.0, 560.0, 1.0, false);
    h.state_mut().ui.ribbon_tab = 4;
    h.run_steps(3);
    h.get_by_label("Page Setup Manager").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog.as_deref(), Some("pagesetup"));
}

#[test]
fn ribbon_plot_preview_opens_dialog() {
    let mut h = harness(1200.0, 760.0, 1.0, false);
    h.state_mut().ui.ribbon_tab = 4;
    h.run_steps(3);
    h.get_by_label("Plot Preview").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.dialog.as_deref(), Some("preview"));
}

fn flat_rects(shape: &Shape, out: &mut Vec<egui::epaint::RectShape>) {
    match shape {
        Shape::Rect(rect) => out.push(rect.clone()),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| flat_rects(s, out)),
        _ => {}
    }
}

/// The ribbon sits in a rounded island between the mode selector and the window's edge, and holds
/// the tabs.
#[test]
fn the_ribbon_is_drawn_inside_a_rounded_island_at_every_window_width() {
    for width in [1280.0_f32, 900.0] {
        let h = harness(width, 700.0, 1.0, false);
        let mut rects = Vec::new();
        for shape in &h.output().shapes {
            flat_rects(&shape.shape, &mut rects);
        }
        let island = rects.iter().find(|r| {
            let rect = r.rect;
            r.corner_radius.nw > 0
                && (width - rect.max.x - 16.0).abs() < 1.0
                && rect.min.x > 48.0
                && rect.width() > width * 0.7
                && rect.height() > 60.0
                && rect.height() < 160.0
        });
        let island = island.unwrap_or_else(|| {
            let near: Vec<Rect> = rects.iter().map(|r| r.rect).filter(|r| r.height() > 60.0 && r.width() > 300.0).collect();
            panic!("no rounded ribbon island at width {width}: {near:?}")
        });
        let home = h.get_by_label("Home").rect();
        assert!(island.rect.contains_rect(home), "the Home tab {home:?} is outside the island {:?}", island.rect);
        assert!(island.rect.min.y > 36.0, "the island overlaps the title bar: {:?}", island.rect);
    }
}

/// Stacked side islands (Layers over Blocks) stand apart by the same gap as the columns,
/// and no panel content is painted into that gap.
#[test]
fn stacked_side_islands_keep_a_gap_between_them() {
    let gap = nodalia_theme::component::WINDOW_GAP;
    for (height, scale) in [(900.0_f32, 1.0), (700.0, 2.0)] {
        let width = 1500.0;
        let h = harness(width, height, scale, false);
        let mut islands = Vec::new();
        for shape in &h.output().shapes {
            flat_rects(&shape.shape, &mut islands);
        }
        let layers = h.get_by_role_and_label(egui::accesskit::Role::Tab, "Layers").rect();
        let (column, below) = (egui::Rangef::new(layers.left(), layers.left() + 260.0), layers.top() - 40.0);
        islands.retain(|r| {
            r.corner_radius.nw > 0
                && r.fill.a() > 0
                && column.contains(r.rect.center().x)
                && r.rect.width() > 250.0
                && r.rect.height() > 80.0
                && r.rect.min.y > below
        });
        let mut islands: Vec<Rect> = islands.iter().map(|r| r.rect).collect();
        islands.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
        islands.dedup_by(|a, b| (a.min.y - b.min.y).abs() < 1.0);
        assert!(islands.len() >= 2, "expected Layers and Blocks islands at {height}: {islands:?}");
        let mut texts = Vec::new();
        for shape in &h.output().shapes {
            visible_text(&shape.shape, shape.clip_rect, &mut texts);
        }
        for pair in islands.windows(2) {
            let (above, below) = (pair[0], pair[1]);
            assert!(below.min.y - above.max.y >= gap - 0.5, "{height}: {above:?} and {below:?} are {} apart", below.min.y - above.max.y);
            let strip = Rect::from_min_max(egui::pos2(above.min.x, above.max.y + 0.5), egui::pos2(above.max.x, below.min.y - 0.5));
            let inside: Vec<_> = texts.iter().filter(|(_, r)| r.intersects(strip)).collect();
            assert!(inside.is_empty(), "{height}: text painted in the gap {strip:?}: {inside:?}");
        }
    }
}
