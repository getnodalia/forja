//! The navigation overlays on the drawing area: the ViewCube (Top face, Home, compass ring and
//! the WCS menu) and the UCS icon.
//!
//! Every overlay registers a widget that senses clicks *and* drags, so egui hands the pointer to
//! the overlay instead of the canvas underneath (a click on the ViewCube must never also pick or
//! start a selection window in the drawing). What the overlays do goes through commands:
//! `zoom.extents` (Top face, Home), `ui.toggle.viewcube`, `ui.toggle.ucsicon`.
//!
//! Forja's model view is a 2D plan view of the World Coordinate System: there is no view
//! twist, no 3D view direction and no user coordinate system yet, so the compass ring explains
//! that instead of rotating, and the WCS menu lists the only coordinate system there is.

use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use serde_json::json;

use crate::CadApp;
use crate::ndl_widgets::NdlUi as _;
use crate::theme::Tokens;

/// Shown when the compass ring is clicked or dragged.
pub const NO_TWIST: &str = "ViewCube: rotating the view needs a view twist, which the 2D plan view doesn't support yet.";

/// Where the ViewCube's parts are on the canvas.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub center: Pos2,
    /// Radius of the compass ring's centre line.
    pub ring: f32,
    pub face: Rect,
    pub home: Rect,
    /// The "WCS" coordinate-system menu under the cube.
    pub pill: Rect,
    /// Everything that belongs to the cube (the area kept away from the canvas).
    pub bounds: Rect,
}

impl Layout {
    pub fn new(canvas: Rect) -> Self {
        let center = pos2(canvas.right() - 60.0, canvas.top() + 60.0);
        let ring = 34.0;
        Layout {
            center,
            ring,
            face: Rect::from_center_size(center, vec2(26.0, 26.0)),
            home: Rect::from_center_size(center + vec2(-ring + 1.0, -ring + 1.0), vec2(16.0, 16.0)),
            pill: Rect::from_center_size(center + vec2(0.0, ring + 19.0), vec2(44.0, 14.0)),
            bounds: Rect::from_center_size(center, vec2(2.0 * (ring + 8.0), 2.0 * (ring + 8.0))),
        }
    }

    /// The part of the cube at `p` (not the pill, which is its own widget).
    pub fn part_at(&self, p: Pos2) -> Option<Part> {
        if self.home.contains(p) {
            return Some(Part::Home);
        }
        if self.face.contains(p) {
            return Some(Part::Face);
        }
        let d = p.distance(self.center);
        ((self.ring - 7.0..=self.ring + 7.0).contains(&d)).then_some(Part::Ring)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Face,
    Home,
    Ring,
}

impl Part {
    fn tip(self) -> &'static str {
        match self {
            Part::Face => "Top: plan view of the drawing (zoom extents)",
            Part::Home => "Home: zoom to the drawing extents",
            Part::Ring => "Compass: view rotation isn't available in the 2D plan view yet",
        }
    }
}

/// Paint the ViewCube's ring, compass letters, Top face and Home button, and handle the pointer.
/// The canvas paints the WCS pill itself; this returns the pointer's part for its highlight.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui, l: &Layout) {
    let resp = ui.interact(l.bounds, ui.scope_id().with("viewcube"), Sense::click_and_drag());
    let part = resp.hover_pos().and_then(|p| l.part_at(p));
    let p = ui.painter_at(l.bounds.union(l.pill));
    // The cube sits on the drawing, so it stays quiet until the pointer is near it.
    let near = resp.hovered() || resp.dragged();
    let veil = |c: Color32| if near { c } else { c.gamma_multiply(0.7) };
    let ring_col = if part == Some(Part::Ring) { Color32::from_rgb(0x5c, 0x67, 0x7c) } else { Color32::from_rgb(0x48, 0x50, 0x5c) };
    p.circle_stroke(l.center, l.ring, Stroke::new(6.0, veil(ring_col)));
    p.circle_stroke(l.center, l.ring + 3.0, Stroke::new(1.0, veil(Color32::from_rgb(0x5c, 0x65, 0x72))));
    let f = egui::FontId::proportional(11.0);
    let lc = veil(Color32::from_rgb(0xc8, 0xcc, 0xd2));
    let c = l.center;
    let ring = l.ring;
    p.text(c + vec2(0.0, -ring - 1.0), egui::Align2::CENTER_CENTER, crate::tl!("N"), f.clone(), lc);
    p.text(c + vec2(0.0, ring + 1.0), egui::Align2::CENTER_CENTER, crate::tl!("S"), f.clone(), lc);
    p.text(c + vec2(ring + 1.0, 0.0), egui::Align2::CENTER_CENTER, crate::tl!("E"), f.clone(), lc);
    p.text(c + vec2(-ring - 1.0, 0.0), egui::Align2::CENTER_CENTER, crate::tl!("W"), f, lc);
    let face_col = if part == Some(Part::Face) { Color32::from_rgb(0xb8, 0xbc, 0xc2) } else { Color32::from_rgb(0x9a, 0x9e, 0xa4) };
    p.rect_filled(l.face, 3.0, veil(face_col));
    p.rect_stroke(l.face, 3.0, Stroke::new(1.0, veil(Color32::from_rgb(0x6c, 0x70, 0x76))), egui::StrokeKind::Inside);
    p.text(c, egui::Align2::CENTER_CENTER, crate::tl!("TOP"), egui::FontId::proportional(9.0), Color32::from_rgb(0x50, 0x54, 0x5a));
    paint_home(&p, l.home, part == Some(Part::Home), lc);

    let resp = match part {
        Some(part) => resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(part.tip()),
        None => resp,
    };
    let pressed_on = resp.interact_pointer_pos().and_then(|o| l.part_at(o));
    if resp.clicked() {
        match pressed_on {
            Some(Part::Face | Part::Home) => {
                let _ = app.run("zoom.extents", json!({}));
            }
            Some(Part::Ring) => app.session.echo(NO_TWIST),
            None => {}
        }
    }
    if resp.drag_started() && pressed_on == Some(Part::Ring) {
        app.session.echo(NO_TWIST);
    }
    let mut action = None;
    resp.context_menu(|ui| {
        if ui.button(crate::tl!("Home")).clicked() {
            action = Some(("zoom.extents", json!({})));
            ui.close();
        }
        if ui.button(crate::tl!("Hide ViewCube")).clicked() {
            action = Some(("ui.toggle.viewcube", json!({"on": false})));
            ui.close();
        }
    });
    if let Some((id, params)) = action {
        let _ = app.run(id, params);
    }
    // The WCS pill (painted by the canvas) opens the coordinate-system menu.
    let pill = ui.interact(l.pill, ui.scope_id().with("viewcube_wcs"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let pill = pill.on_hover_text(crate::tl!("Coordinate system"));
    ucs_menu(app, egui::Popup::menu(&pill));
}

/// The house of the suite, in the colour of the compass letters until the pointer is on it: the
/// drawing is dark in both themes.
fn paint_home(p: &egui::Painter, r: Rect, hot: bool, letters: Color32) {
    let t = Tokens::get();
    if hot {
        p.rect_filled(r, 3.0, t.control_hover);
    }
    let ink = if hot { t.text } else { letters };
    if let Some(home) = nodalia_theme::icons::get("home") {
        nodalia_theme::icons::suite::paint_tool(p, r, home, ink, if hot { t.accent } else { ink });
    }
}

/// Where the UCS icon is drawn: its origin, the screen directions of its X and Y arms and the arm
/// length. With the X axis along the world X the icon sits in the lower-left corner as always; a
/// rotated UCS moves it clear of the corner so both arms stay on the canvas.
pub fn ucs_icon_frame(canvas: Rect, angle: f64) -> (Pos2, Vec2, Vec2, f32) {
    if angle.rem_euclid(std::f64::consts::TAU) < 1e-9 {
        return (pos2(canvas.left() + 36.0, canvas.bottom() - 34.0), vec2(1.0, 0.0), vec2(0.0, -1.0), 60.0);
    }
    let (s, c) = (angle.sin() as f32, angle.cos() as f32);
    (pos2(canvas.left() + 80.0, canvas.bottom() - 80.0), vec2(c, -s), vec2(-s, -c), 45.0)
}

/// The icon's frame: origin, screen directions of its X and Y arms, arm length.
pub type IconFrame = (Pos2, Vec2, Vec2, f32);

/// Where the UCS icon goes. `ucs_angle` and the view `twist` (radians) give the arms' screen
/// directions; `origin` is where the UCS origin lies on screen, used when the icon is set to sit
/// there and the whole icon fits on the canvas around it, else the icon takes its corner.
/// `size_pct` (5 to 95, 50 = the standard size) scales the arms.
pub fn place_ucs_icon(canvas: Rect, ucs_angle: f64, twist: f64, origin: Option<Pos2>, size_pct: u32) -> IconFrame {
    let (corner, dx, dy, len) = ucs_icon_frame(canvas, ucs_angle + twist);
    let len = len * size_pct.clamp(5, 95) as f32 / 50.0;
    match origin {
        Some(p) if p.is_finite() && canvas.shrink(len + 14.0).contains(p) => (p, dx, dy, len),
        _ => (corner, dx, dy, len),
    }
}

/// Whether the X arm runs straight across the screen (the usual, unrotated icon).
pub fn icon_is_level(frame: &IconFrame) -> bool {
    frame.1.y.abs() < 1e-6 && frame.1.x > 0.0
}

/// The UCS icon's clickable parts: the X arm and the Y arm (one square around a rotated icon).
pub fn ucs_arms(frame: &IconFrame) -> [Rect; 2] {
    let (o, _, _, len) = *frame;
    if icon_is_level(frame) {
        return [
            Rect::from_min_max(o + vec2(-8.0, -8.0), o + vec2(len + 20.0, 8.0)),
            Rect::from_min_max(o + vec2(-8.0, -(len + 22.0)), o + vec2(8.0, 8.0)),
        ];
    }
    let r = Rect::from_center_size(o, Vec2::splat(2.0 * (len + 14.0)));
    [r, r]
}

/// Make the UCS icon clickable: hovering highlights it, a click (either button) opens the
/// coordinate-system menu.
pub fn ucs_icon(app: &mut CadApp, ui: &mut egui::Ui, canvas: Rect, frame: IconFrame) {
    let t = Tokens::get();
    let [x, y] = ucs_arms(&frame);
    let rx = ui.interact(x, ui.scope_id().with("ucs_x"), Sense::click_and_drag());
    let ry = ui.interact(y, ui.scope_id().with("ucs_y"), Sense::click_and_drag());
    let resp = (rx | ry).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(crate::tl!("UCS icon: World Coordinate System"));
    if resp.hovered() {
        let (o, dx, dy, len) = frame;
        let st = Stroke::new(2.0, t.hover);
        let p = ui.painter_at(canvas);
        p.line_segment([o, o + dx * len], st);
        p.line_segment([o, o + dy * len], st);
    }
    // Opened with `Bool(true)`: a pointer-anchored popup records its position only then.
    let open = (resp.clicked() || resp.secondary_clicked()).then_some(egui::SetOpenCommand::Bool(true));
    ucs_menu(app, egui::Popup::menu(&resp).open_memory(open).at_pointer_fixed());
}

/// The coordinate-system menu: World, the drawing's saved systems, New UCS and the icon switch.
fn ucs_menu(app: &mut CadApp, popup: egui::Popup<'_>) {
    let mut hide = false;
    let mut run: Option<serde_json::Value> = None;
    let mut new_ucs = false;
    let mut at_origin: Option<bool> = None;
    let current = app.session.ucs();
    let saved: Vec<String> = app.session.doc().map(|d| d.ucss.iter().map(|u| u.name.clone()).collect()).unwrap_or_default();
    popup.show(|ui| {
        if ui.choice(current.is_world(), "World (WCS)").clicked() {
            run = Some(json!({"option": "world"}));
            ui.close();
        }
        for name in &saved {
            if ui.choice(current.name.as_deref() == Some(name.as_str()), name).clicked() {
                run = Some(json!({"option": "restore", "name": name}));
                ui.close();
            }
        }
        ui.separator();
        if ui.button(crate::tl!("New UCS")).clicked() {
            new_ucs = true;
            ui.close();
        }
        if ui.choice(app.ui.ucs_icon_at_origin, crate::tl!("Show at Origin")).clicked() {
            at_origin = Some(!app.ui.ucs_icon_at_origin);
            ui.close();
        }
        if ui.button(crate::tl!("Hide UCS Icon")).clicked() {
            hide = true;
            ui.close();
        }
    });
    if let Some(params) = run {
        let _ = app.run("ucs", params);
    }
    if new_ucs {
        app.start("ucs");
    }
    if let Some(on) = at_origin {
        let _ = app.run("ucsicon", json!({"option": if on { "origin" } else { "noorigin" }}));
    }
    if hide {
        let _ = app.run("ui.toggle.ucsicon", json!({"on": false}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_engine::Session;

    /// The app with the sample drawing, laid out once in a 1400×900 window.
    fn app_and_ctx() -> (CadApp, egui::Context) {
        let mut app = CadApp::new(Session::empty(), crate::Services::default());
        app.ui.in_window_menu = true;
        app.start("ui.sample");
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, Vec::new());
        frame(&mut app, &ctx, Vec::new());
        (app, ctx)
    }

    fn frame(app: &mut CadApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
        });
        out.textures_delta.clear();
    }

    /// A real pointer click (move, press, release in separate frames, like the control channel).
    pub(crate) fn click(app: &mut CadApp, ctx: &egui::Context, at: Pos2, button: egui::PointerButton) {
        let m = egui::Modifiers::default();
        frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
        frame(app, ctx, vec![egui::Event::PointerButton { pos: at, button, pressed: true, modifiers: m }]);
        frame(app, ctx, vec![egui::Event::PointerButton { pos: at, button, pressed: false, modifiers: m }]);
        frame(app, ctx, Vec::new());
    }

    /// The house keeps the colour of the compass letters in both themes: with the light theme's
    /// ink it all but vanished on the dark drawing.
    #[test]
    fn the_house_reads_on_the_drawing_in_both_themes() {
        let letters = Color32::from_rgb(0xc8, 0xcc, 0xd2);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, theme, false);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_home(ui.painter(), Rect::from_min_size(pos2(40.0, 40.0), vec2(16.0, 16.0)), false, letters);
            });
            out.textures_delta.clear();
            let inks: Vec<Color32> = ctx
                .tessellate(out.shapes, 1.0)
                .into_iter()
                .filter_map(|c| match c.primitive {
                    egui::epaint::Primitive::Mesh(m) => Some(m.vertices),
                    egui::epaint::Primitive::Callback(_) => None,
                })
                .flatten()
                .map(|v| v.color)
                .filter(|c| c.a() == 255)
                .collect();
            assert!(!inks.is_empty(), "{theme:?}: the house is drawn");
            assert!(inks.iter().all(|c| *c == letters), "{theme:?}: {inks:?}");
        }
    }

    /// A menu popup was shown in the last frame.
    fn menu_shown(ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.order == egui::Order::Foreground))
    }

    fn canvas(app: &CadApp) -> Rect {
        app.canvas.rect.unwrap_or(Rect::NOTHING)
    }

    fn view(app: &CadApp) -> (f64, f64, f64) {
        let v = app.session.state().map(|s| s.view()).unwrap_or_default();
        (v.center.x, v.center.y, v.height)
    }

    #[test]
    fn parts_are_found_where_they_are_drawn() {
        let l = Layout::new(Rect::from_min_size(pos2(200.0, 80.0), vec2(1000.0, 800.0)));
        assert_eq!(l.part_at(l.center), Some(Part::Face));
        assert_eq!(l.part_at(l.home.center()), Some(Part::Home));
        assert_eq!(l.part_at(l.center + vec2(0.0, -l.ring)), Some(Part::Ring), "N");
        assert_eq!(l.part_at(l.center + vec2(l.ring + 3.0, 0.0)), Some(Part::Ring), "E");
        assert_eq!(l.part_at(l.center + vec2(15.0, 15.0)), None, "between the face and the ring");
        assert!(l.bounds.contains_rect(l.home) && l.bounds.contains_rect(l.face));
    }

    #[test]
    fn viewcube_clicks_reach_the_cube_not_the_drawing() {
        let (mut app, ctx) = app_and_ctx();
        let l = Layout::new(canvas(&app));
        let fitted = view(&app);
        // Zoomed in, the Top face fits the drawing again (zoom extents) and nothing is picked.
        let _ = app.run("zoom.in", json!({}));
        assert_ne!(view(&app), fitted);
        click(&mut app, &ctx, l.center, egui::PointerButton::Primary);
        assert_eq!(view(&app), fitted, "Top face zooms to extents");
        assert!(app.session.pending_window.is_none(), "the click didn't start a selection window");
        assert!(app.session.selection().is_empty());
        // Home does the same.
        let _ = app.run("zoom.in", json!({}));
        click(&mut app, &ctx, l.home.center(), egui::PointerButton::Primary);
        assert_eq!(view(&app), fitted, "Home zooms to extents");
        // The ring explains that the 2D view can't rotate, and doesn't touch the drawing.
        click(&mut app, &ctx, l.center + vec2(0.0, -l.ring), egui::PointerButton::Primary);
        assert_eq!(app.session.log.last().map(String::as_str), Some(NO_TWIST));
        assert!(app.session.pending_window.is_none());
        assert_eq!(view(&app), fitted);
        // A click in the drawing still reaches the drawing.
        let empty = canvas(&app).center() + vec2(0.0, -300.0);
        click(&mut app, &ctx, empty, egui::PointerButton::Primary);
        assert!(app.session.pending_window.is_some(), "an empty-space click starts a selection window");
    }

    #[test]
    fn ucs_icon_and_wcs_pill_open_the_coordinate_system_menu() {
        let (mut app, ctx) = app_and_ctx();
        let [x, _] = ucs_arms(&ucs_icon_frame(canvas(&app), 0.0));
        click(&mut app, &ctx, x.center(), egui::PointerButton::Primary);
        assert!(menu_shown(&ctx), "UCS icon menu");
        assert!(app.session.pending_window.is_none(), "the click stayed on the icon");
        let l = Layout::new(canvas(&app));
        click(&mut app, &ctx, l.pill.center(), egui::PointerButton::Primary);
        assert!(menu_shown(&ctx), "WCS menu");
        assert!(app.session.pending_window.is_none());
    }

    #[test]
    fn the_icon_sits_at_the_origin_only_when_the_whole_icon_fits() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let corner = place_ucs_icon(canvas, 0.0, 0.0, None, 50);
        assert_eq!((corner.0, corner.3), (pos2(36.0, 566.0), 60.0));
        let at = pos2(400.0, 300.0);
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, Some(at), 50).0, at);
        // Too near the edge for its arms: back to the corner.
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, Some(pos2(790.0, 300.0)), 50).0, corner.0);
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, Some(pos2(f32::NAN, 1.0)), 50).0, corner.0);
    }

    #[test]
    fn size_scales_the_arms_and_the_view_twist_turns_them() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, None, 25).3, 30.0);
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, None, 95).3, 114.0);
        assert_eq!(place_ucs_icon(canvas, 0.0, 0.0, None, 1).3, 6.0, "clamped to 5 %");
        // A quarter turn of the view lifts the X arm to point up the screen.
        let f = place_ucs_icon(canvas, 0.0, std::f64::consts::FRAC_PI_2, None, 50);
        assert!(f.1.x.abs() < 1e-6 && (f.1.y + 1.0).abs() < 1e-6, "{:?}", f.1);
        // Turned UCS and opposite twist cancel out: the usual level icon.
        let level = place_ucs_icon(canvas, 0.5, -0.5, None, 50);
        assert!(icon_is_level(&level));
    }
}
