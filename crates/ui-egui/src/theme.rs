//! Design tokens. The interface colours come from the Nodalia Design Language (`nodalia-theme`)
//! with Forja's accent, a muted orange; every widget reads them from here.
//!
//! Two palettes: [`Tokens::DARK`] (the original look) and [`Tokens::LIGHT`]. The interface theme
//! changes the chrome (title and tool bar, menus, palettes, tabs, command line, status bar,
//! dialogs); the drawing area keeps its model-space colours in both, as drawing colours are not
//! part of the interface theme. [`Tokens::get`] returns the palette of the theme in use, which
//! [`CadApp::logic`](crate::CadApp::logic) resolves once per frame from the user's [`ThemePref`].

use std::cell::Cell;

use egui::{Color32, FontFamily, FontId, Theme, Visuals};
use serde::{Deserialize, Serialize};

/// The interface theme the user chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    /// Follow the operating system's light/dark appearance, live.
    System,
    Light,
    /// The default: Forja's original look.
    #[default]
    Dark,
}

/// The theme `System` uses when the OS (or browser) reports no appearance.
pub const SYSTEM_FALLBACK: Theme = Theme::Dark;

impl ThemePref {
    pub const ALL: [ThemePref; 3] = [ThemePref::System, ThemePref::Light, ThemePref::Dark];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<ThemePref> {
        ThemePref::ALL.into_iter().find(|t| t.as_str().eq_ignore_ascii_case(s.trim()))
    }

    /// The theme to show, given what the OS reports (`ctx.system_theme()`).
    pub fn resolve(self, system: Option<Theme>) -> Theme {
        match self {
            ThemePref::System => system.unwrap_or(SYSTEM_FALLBACK),
            ThemePref::Light => Theme::Light,
            ThemePref::Dark => Theme::Dark,
        }
    }
}

thread_local! {
    /// The theme in use on the UI thread (set by [`set_active`] each frame).
    static ACTIVE: Cell<Theme> = const { Cell::new(Theme::Dark) };
}

/// The theme [`Tokens::get`] returns colours for.
pub fn active() -> Theme {
    ACTIVE.with(Cell::get)
}

pub fn set_active(theme: Theme) {
    ACTIVE.with(|a| a.set(theme));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub chrome: Color32,
    pub chrome_dark: Color32,
    pub panel: Color32,
    pub tab_active: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub border: Color32,
    pub canvas: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub icon: Color32,
    pub icon_accent: Color32,
    pub icon_point: Color32,
    pub accent: Color32,
    pub selection: Color32,
    pub hover: Color32,
    pub grip: Color32,
    pub grip_hot: Color32,
    /// Grips of dynamic block references (AutoCAD's GRIPDYNCOLOR).
    pub grip_dyn: Color32,
    pub snap: Color32,
    /// COMPARE: objects only in this drawing, only in the other one, and the areas of change.
    pub compare_this: Color32,
    pub compare_other: Color32,
    pub compare_area: Color32,
    pub window_stroke: Color32,
    pub crossing_stroke: Color32,
    pub cmd_bg: Color32,
    pub toggle_on: Color32,
    /// Text fields and other inset (extreme) backgrounds.
    pub field: Color32,
    /// Selected text and selected list rows.
    pub select_bg: Color32,
    /// Lines and labels drawn straight onto the drawing area (UCS icon, viewport label, rubber
    /// bands): they follow the model-space background, not the interface theme.
    pub canvas_ink: Color32,
    /// The command-line history lines behind the input bar.
    pub cmd_history: Color32,
    pub cmd_border: Color32,
    /// Command-line keywords (`[Undo/Close]`) and their hover background.
    pub cmd_keyword: Color32,
    pub cmd_keyword_hover: Color32,
    /// The command-line AutoComplete list: background and the highlighted first row.
    pub list_bg: Color32,
    pub list_row: Color32,
    /// Transient warnings (status bar messages).
    pub warn: Color32,
    /// The drawing-area crosshair cursor and its pick box.
    pub crosshair: Color32,
    /// The sheet of paper on a layout tab.
    pub paper: Color32,
}

/// The Nodalia Design Language palettes with Forja's accent: every interface colour below comes
/// from them. Forja's dark palette is NDL's dark one lifted a few steps
/// ([`nodalia_theme::engineering::lifted_dark`], shared by the whole engineering suite).
const NDL_DARK: nodalia_theme::Palette = quiet_tint(nodalia_theme::engineering::lifted_dark(muted_accent(
    nodalia_theme::Mode::Dark.palette_with(nodalia_theme::Accent::Forja),
    nodalia_theme::Mode::Dark,
)));

/// What is chosen, on the dark islands: a fifth of the accent over the island, so that a chosen row
/// or tool reads as tinted glass and not as a second accent.
const fn quiet_tint(mut p: nodalia_theme::Palette) -> nodalia_theme::Palette {
    const fn fifth(under: u8, over: u8) -> u8 {
        ((under as u16 * 4 + over as u16) / 5) as u8
    }
    let (under, over) = (p.surface_panel, p.accent_default);
    p.accent_subtle = rgb(fifth(under.r, over.r), fifth(under.g, over.g), fifth(under.b, over.b));
    p.selection_bg = p.accent_subtle;
    p
}
const NDL_LIGHT: nodalia_theme::Palette =
    muted_accent(nodalia_theme::Mode::Light.palette_with(nodalia_theme::Accent::Forja), nodalia_theme::Mode::Light);

/// NDL's Forja ramp with three quarters of its chroma: an orange that stays calm next to a drawing.
/// Each step keeps the luminance of NDL's step, so it keeps NDL's contrast (tested).
const fn muted_accent(mut p: nodalia_theme::Palette, mode: nodalia_theme::Mode) -> nodalia_theme::Palette {
    let (default, hover, pressed, subtle, text) = match mode {
        nodalia_theme::Mode::Dark | nodalia_theme::Mode::DarkHc => {
            (rgb(228, 165, 128), rgb(228, 195, 176), rgb(220, 141, 92), rgb(74, 45, 28), rgb(228, 165, 128))
        }
        nodalia_theme::Mode::Light | nodalia_theme::Mode::LightHc => {
            (rgb(164, 103, 65), rgb(130, 80, 50), rgb(105, 65, 39), rgb(246, 239, 236), rgb(130, 80, 50))
        }
    };
    p.accent_default = default;
    p.accent_hover = hover;
    p.accent_pressed = pressed;
    p.accent_subtle = subtle;
    p.accent_text = text;
    p.text_link = text;
    p.border_focus = default;
    p.selection_bg = subtle;
    p
}

/// The NDL palette of the theme on screen, for widgets that paint NDL's own roles (accent fills,
/// text on the accent, fields, raised cards).
pub fn ndl_palette() -> nodalia_theme::Palette {
    match active() {
        Theme::Dark => NDL_DARK,
        Theme::Light => NDL_LIGHT,
    }
}

/// The NDL palette of `theme`, for what is drawn before the app's own theme is in place (the loading
/// banner).
pub fn ndl_palette_of(theme: Theme) -> nodalia_theme::Palette {
    match theme {
        Theme::Dark => NDL_DARK,
        Theme::Light => NDL_LIGHT,
    }
}

/// An NDL colour as egui's.
pub fn ndl_color(c: nodalia_theme::Rgba) -> Color32 {
    nodalia_theme::for_egui::color(c)
}

const fn rgb(r: u8, g: u8, b: u8) -> nodalia_theme::Rgba {
    nodalia_theme::Rgba::new(r, g, b, 255)
}

/// An opaque NDL colour (every colour taken from the palettes here is opaque).
const fn ndl(c: nodalia_theme::Rgba) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// An NDL colour at `alpha` (0–255), for the translucent command-line surfaces.
const fn ndl_alpha(c: nodalia_theme::Rgba, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(c.r, c.g, c.b, alpha)
}

impl Tokens {
    /// The Nodalia dark look: a near-black window frame (`chrome`) holding the panels and the
    /// drawing area as islands (`panel`).
    pub const DARK: Tokens = Tokens {
        chrome: ndl(NDL_DARK.surface_window),
        chrome_dark: ndl(NDL_DARK.surface_window),
        panel: ndl(NDL_DARK.surface_panel),
        tab_active: ndl(NDL_DARK.surface_raised),
        control: ndl(NDL_DARK.control_bg),
        control_hover: ndl(NDL_DARK.control_bg_hover),
        border: ndl(NDL_DARK.border_subtle),
        // Darker than every island over it.
        canvas: Color32::from_rgb(0x0d, 0x0e, 0x11),
        grid_minor: Color32::from_rgb(0x17, 0x19, 0x1f),
        grid_major: Color32::from_rgb(0x22, 0x25, 0x2d),
        axis_x: Color32::from_rgb(0x5e, 0x32, 0x36),
        axis_y: Color32::from_rgb(0x32, 0x56, 0x3c),
        text: ndl(NDL_DARK.text_primary),
        text_dim: ndl(NDL_DARK.text_secondary),
        text_faint: ndl(NDL_DARK.text_tertiary),
        icon: ndl(NDL_DARK.text_primary),
        icon_accent: ndl(NDL_DARK.accent_default),
        icon_point: ndl(NDL_DARK.accent_default),
        accent: ndl(NDL_DARK.accent_default),
        selection: Color32::from_rgb(0x4a, 0x8f, 0xff),
        hover: Color32::from_rgb(0x9c, 0xc6, 0xff),
        grip: Color32::from_rgb(0x2f, 0x6b, 0xff),
        grip_hot: Color32::from_rgb(0xff, 0x3b, 0x3b),
        grip_dyn: Color32::from_rgb(0x26, 0xc6, 0xe8),
        snap: Color32::from_rgb(0x2f, 0xd0, 0x62),
        compare_this: Color32::from_rgb(0x4c, 0xd9, 0x7b),
        compare_other: Color32::from_rgb(0xff, 0x5c, 0x5c),
        compare_area: Color32::from_rgb(0xff, 0xb4, 0x3c),
        window_stroke: Color32::from_rgb(0x6f, 0xa8, 0xff),
        crossing_stroke: Color32::from_rgb(0x7f, 0xe0, 0x7f),
        cmd_bg: ndl_alpha(NDL_DARK.surface_raised, 0xf0),
        toggle_on: ndl(NDL_DARK.accent_default),
        field: ndl(NDL_DARK.control_bg_hover),
        select_bg: ndl(NDL_DARK.selection_bg),
        canvas_ink: ndl(NDL_DARK.text_secondary),
        cmd_history: ndl_alpha(NDL_DARK.surface_sunken, 200),
        cmd_border: ndl(NDL_DARK.border_default),
        cmd_keyword: ndl(NDL_DARK.accent_text),
        cmd_keyword_hover: ndl(NDL_DARK.accent_subtle),
        list_bg: ndl(NDL_DARK.surface_overlay),
        list_row: ndl(NDL_DARK.control_bg_hover),
        warn: ndl(NDL_DARK.status_warning_fg),
        crosshair: Color32::from_rgb(0xe8, 0xe8, 0xe8),
        paper: Color32::WHITE,
    };

    /// The Nodalia light look: a grey frame with white islands. The drawing-area colours (axes,
    /// selection, grips, snap markers, selection windows) are the same as
    /// [`Tokens::DARK`]'s.
    pub const LIGHT: Tokens = Tokens {
        chrome: ndl(NDL_LIGHT.surface_window),
        chrome_dark: ndl(NDL_LIGHT.surface_window),
        panel: ndl(NDL_LIGHT.surface_panel),
        tab_active: ndl(NDL_LIGHT.surface_sunken),
        control: ndl(NDL_LIGHT.control_bg),
        control_hover: ndl(NDL_LIGHT.control_bg_hover),
        border: ndl(NDL_LIGHT.border_subtle),
        text: ndl(NDL_LIGHT.text_primary),
        text_dim: ndl(NDL_LIGHT.text_secondary),
        text_faint: ndl(NDL_LIGHT.text_tertiary),
        icon: ndl(NDL_LIGHT.text_primary),
        icon_accent: ndl(NDL_LIGHT.accent_default),
        icon_point: ndl(NDL_LIGHT.accent_default),
        accent: ndl(NDL_LIGHT.accent_default),
        cmd_bg: ndl_alpha(NDL_LIGHT.surface_raised, 0xf0),
        toggle_on: ndl(NDL_LIGHT.accent_default),
        field: ndl(NDL_LIGHT.control_bg),
        select_bg: ndl(NDL_LIGHT.selection_bg),
        cmd_history: ndl_alpha(NDL_LIGHT.surface_sunken, 0xdc),
        cmd_border: ndl(NDL_LIGHT.border_default),
        cmd_keyword: ndl(NDL_LIGHT.accent_text),
        cmd_keyword_hover: ndl(NDL_LIGHT.accent_subtle),
        list_bg: ndl(NDL_LIGHT.surface_overlay),
        list_row: ndl(NDL_LIGHT.control_bg_hover),
        warn: ndl(NDL_LIGHT.status_warning_fg),
        // White islands need less of a contrast than dark ones to stand out from it.
        canvas: Color32::from_rgb(0x1b, 0x1d, 0x23),
        grid_minor: Color32::from_rgb(0x23, 0x26, 0x2e),
        grid_major: Color32::from_rgb(0x2d, 0x31, 0x3b),
        ..Tokens::DARK
    };

    /// The palette of `theme`.
    pub fn of(theme: Theme) -> Tokens {
        match theme {
            Theme::Dark => Tokens::DARK,
            Theme::Light => Tokens::LIGHT,
        }
    }

    /// The palette of the theme in use, with the user's drawing-area colours ([`set_canvas`]).
    pub fn get() -> Tokens {
        CANVAS.with(Cell::get).over(Tokens::of(active()))
    }

    /// These tokens with `bg` as the model-space background: the grid, axes, crosshair and the
    /// lines drawn on the drawing area are recomputed to stay visible on it.
    pub fn with_model_background(self, bg: Color32) -> Tokens {
        let light = luminance(bg) > 0.5;
        let ink = if light { Color32::BLACK } else { Color32::WHITE };
        Tokens {
            canvas: bg,
            grid_minor: mix(bg, ink, 0.05),
            grid_major: mix(bg, ink, 0.11),
            axis_x: mix(bg, Color32::from_rgb(0xd0, 0x30, 0x30), 0.3),
            axis_y: mix(bg, Color32::from_rgb(0x30, 0xb0, 0x40), 0.3),
            canvas_ink: if light { Color32::from_rgb(0x47, 0x50, 0x5c) } else { Tokens::DARK.canvas_ink },
            crosshair: crosshair_color(bg),
            ..self
        }
    }

    /// The warning colour that shows on the drawing area, whichever theme the windows have.
    pub(crate) fn canvas_warn(self) -> Color32 {
        if luminance(self.canvas) > 0.5 { Tokens::LIGHT.warn } else { Tokens::DARK.warn }
    }
}

/// The thin crosshair and pickbox contrast with the surface under their centre.
pub(crate) fn crosshair_color(background: Color32) -> Color32 {
    if luminance(background) > 0.5 { Color32::from_rgb(0x20, 0x20, 0x20) } else { Tokens::DARK.crosshair }
}

/// The user's drawing-area preferences (Options ▸ Display and Drafting); `None` keeps the theme's
/// colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub model: Option<Color32>,
    pub paper: Option<Color32>,
    /// The side of an object snap marker, in points.
    pub snap_marker: f32,
    /// The colour selected objects are highlighted in.
    pub selection: Option<Color32>,
    /// The colour of the crosshair; `None` contrasts with what is under it.
    pub crosshair: Option<Color32>,
    /// How thick the crosshair is, in points.
    pub crosshair_width: f32,
    /// The colour of object snap markers and tracking paths.
    pub snap: Option<Color32>,
    /// Whether the name of an object snap shows beside its marker.
    pub snap_name: bool,
    pub grip: Option<Color32>,
    pub grid_style: GridStyle,
    pub grid_strength: GridStrength,
}

/// What the drawing grid is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridStyle {
    #[default]
    Lines,
    /// A dot at every crossing. The isometric grid stays in lines.
    Dots,
}

impl GridStyle {
    pub const ALL: [GridStyle; 2] = [GridStyle::Lines, GridStyle::Dots];

    /// The JSON name.
    pub fn as_str(self) -> &'static str {
        match self {
            GridStyle::Lines => "lines",
            GridStyle::Dots => "dots",
        }
    }

    pub fn parse(s: &str) -> Option<GridStyle> {
        GridStyle::ALL.into_iter().find(|c| c.as_str().eq_ignore_ascii_case(s.trim()))
    }
}

/// How much the drawing grid stands out from the background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridStrength {
    Faint,
    #[default]
    Normal,
    Strong,
}

impl GridStrength {
    pub const ALL: [GridStrength; 3] = [GridStrength::Faint, GridStrength::Normal, GridStrength::Strong];

    /// The JSON name.
    pub fn as_str(self) -> &'static str {
        match self {
            GridStrength::Faint => "faint",
            GridStrength::Normal => "normal",
            GridStrength::Strong => "strong",
        }
    }

    pub fn parse(s: &str) -> Option<GridStrength> {
        GridStrength::ALL.into_iter().find(|c| c.as_str().eq_ignore_ascii_case(s.trim()))
    }

    /// `line` over the background `bg`, nearer to it or further away.
    pub fn apply(self, bg: Color32, line: Color32) -> Color32 {
        match self {
            GridStrength::Faint => mix(bg, line, 0.5),
            GridStrength::Normal => line,
            GridStrength::Strong => mix(bg, line, 2.2),
        }
    }
}

/// The default object snap marker size.
pub const SNAP_MARKER: f32 = 11.0;

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            model: None,
            paper: None,
            snap_marker: SNAP_MARKER,
            selection: None,
            crosshair: None,
            crosshair_width: 1.0,
            snap: None,
            snap_name: true,
            grip: None,
            grid_style: GridStyle::Lines,
            grid_strength: GridStrength::Normal,
        }
    }
}

impl Canvas {
    fn over(self, t: Tokens) -> Tokens {
        let t = match self.model {
            Some(bg) => t.with_model_background(bg),
            None => t,
        };
        Tokens {
            paper: self.paper.unwrap_or(t.paper),
            selection: self.selection.unwrap_or(t.selection),
            crosshair: self.crosshair.unwrap_or(t.crosshair),
            snap: self.snap.unwrap_or(t.snap),
            grip: self.grip.unwrap_or(t.grip),
            grid_minor: self.grid_strength.apply(t.canvas, t.grid_minor),
            grid_major: self.grid_strength.apply(t.canvas, t.grid_major),
            ..t
        }
    }
}

thread_local! {
    /// The drawing-area preferences in use on the UI thread (set by [`set_canvas`] each frame).
    static CANVAS: Cell<Canvas> = Cell::new(Canvas::default());
}

pub fn set_canvas(c: Canvas) {
    CANVAS.with(|v| v.set(c));
}

/// The drawing-area preferences in use.
pub fn canvas_prefs() -> Canvas {
    CANVAS.with(Cell::get)
}

/// Half the side of an object snap marker, in points.
pub fn snap_marker_half() -> f32 {
    canvas_prefs().snap_marker / 2.0
}

/// Relative luminance of `c` (0 black … 1 white).
pub fn luminance(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

/// `a` moved the fraction `f` towards `b`.
fn mix(a: Color32, b: Color32, f: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The engineering suite's type scale (Torno, Vortia and Forja share it: `nodalia_theme::engineering`).
pub fn small() -> FontId {
    nodalia_theme::engineering::caption()
}
pub fn body() -> FontId {
    nodalia_theme::engineering::body()
}
pub fn mono() -> FontId {
    nodalia_theme::engineering::value_font()
}

/// Load a system UI font at run time when one is installed (not bundled), else keep egui's
/// bundled bounded Latin/icon faces (`default_fonts` + `monochrome_emoji_fonts`, enabled in the
/// workspace manifest for native and web); then CJK fonts after the Latin ones, so Latin text
/// keeps its look, in every interface
/// language: file, layout and layer names can be Japanese or Chinese whatever the interface
/// shows (#513). In a Chinese interface (`language` "zh…") the Chinese font comes first, else a
/// Japanese one, so names take their own glyph forms; in an Arabic interface an installed
/// Arabic font follows. The embedded Georgian face loads in every language, so the language
/// picker can show ქართული, and so does the embedded Hebrew face (עברית); a Traditional Chinese
/// interface puts a font with Traditional forms ([`traditional_font`]) first, and a Hebrew one adds
/// an installed Hebrew font ([`hebrew_font`]). A font embedded from nodalia-fonts comes
/// last, for systems without any (and the web build, which has no system fonts). A Korean
/// interface adds a Hangul font only when the CJK font found doesn't cover Hangul
/// ([`korean_font`]).
pub fn install_fonts(ctx: &egui::Context, language: &str) {
    crate::mtext_editor::install_diameter_glyph(ctx);
    ctx.set_fonts(font_definitions(language));
}

/// Only the suite's own typeface (embedded, so instant): enough for the loading banner, until
/// [`install_fonts`] or [`font_definitions`] brings the full chain.
pub fn install_banner_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    nodalia_theme::engineering::add_fonts(&mut fonts);
    nodalia_arco::install_emoji(&mut fonts);
    ctx.set_fonts(fonts);
}

/// The font chain [`install_fonts`] installs, built without touching the UI: it reads system font
/// files (tens of MB for a CJK face), so the loading banner has it built on a worker thread.
pub fn font_definitions(language: &str) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let mut added: Vec<(String, std::sync::Arc<egui::FontData>)> = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    let chinese = language.starts_with("zh");
    #[cfg(not(target_arch = "wasm32"))]
    {
        for path in system_ui_candidates() {
            // A Vietnamese interface takes the first one with its letters.
            if language == "vi" && vietnamese_font() != Some(std::path::Path::new(path)) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(path) {
                fonts.font_data.insert("system-ui".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
                if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
                    f.insert(0, "system-ui".into());
                }
                // Keep Hack first in Monospace, then use the system face for glyphs Hack lacks.
                if let Some(f) = fonts.families.get_mut(&FontFamily::Monospace) {
                    let at = f.iter().position(|name| name == "Hack").map_or(0, |i| i + 1);
                    f.insert(at, "system-ui".into());
                }
                break;
            }
        }
        let mut paths: Vec<&std::path::Path> = Vec::new();
        if !chinese {
            paths.extend(japanese_font());
        }
        // 繁體中文: a font with the Traditional forms leads, ahead of the Simplified-first CJK one.
        if language == "zh-TW" {
            paths.extend(traditional_font());
        }
        paths.extend(cjk_font());
        paths.dedup();
        added.extend(
            paths
                .into_iter()
                .filter_map(|p| read_capped(p, MAX_UI_FONT_BYTES))
                .enumerate()
                .map(|(i, bytes)| (format!("system-cjk-{i}"), std::sync::Arc::new(egui::FontData::from_owned(bytes)))),
        );
        // العربية: an installed Arabic face after the Latin ones (egui's bundled faces carry no
        // Arabic glyphs), for the Arabic interface.
        if language == "ar"
            && let Some(bytes) = arabic_font().and_then(|p| read_capped(p, MAX_UI_FONT_BYTES))
        {
            added.push(("system-arabic".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes))));
        }
        // עברית: an installed Hebrew face for the Hebrew interface (the embedded one loads in every
        // language below, so the language picker can name it).
        if language == "he"
            && let Some(bytes) = hebrew_font().and_then(|p| read_capped(p, MAX_UI_FONT_BYTES))
        {
            added.push(("system-hebrew".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes))));
        }
    }
    let embedded: Vec<_> = forja_fonts::NODALIA_FONTS.iter().collect();
    added.extend(
        embedded_ui_faces(&embedded, language)
            .into_iter()
            .map(|f| (format!("nodalia-{}", f.stem()), std::sync::Arc::new(egui::FontData::from_static(f.bytes)))),
    );
    // Korean: Noto Sans CJK and most CJK fonts above already cover Hangul; else a Hangul font.
    if language == "ko"
        && !cjk_covers_hangul()
        && let Some(face) = korean_font()
    {
        let mut data = egui::FontData::from_owned(face.bytes.as_ref().clone());
        data.index = face.index;
        added.push(("korean-ui".into(), std::sync::Arc::new(data)));
    }
    for (name, data) in added {
        fonts.font_data.insert(name.clone(), data);
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(f) = fonts.families.get_mut(&family) {
                f.push(name.clone());
            }
        }
    }
    // `default_fonts` supplies Ubuntu-Light (Proportional) and Hack (Monospace). Hack also
    // carries the modifier symbols (⇧) that proportional shortcut labels use; keep it as a
    // bounded late fallback when Ubuntu-Light lacks one. The monochrome emoji face (enabled by
    // `monochrome_emoji_fonts`) supplies ⌘ in both families.
    if fonts.font_data.contains_key("Hack")
        && let Some(f) = fonts.families.get_mut(&FontFamily::Proportional)
        && !f.iter().any(|name| name == "Hack")
    {
        f.push("Hack".into());
    }
    // The engineering suite's faces (Nodalia Arco Técnica and Mono) lead; everything above stays
    // behind them as fallbacks for the scripts Arco doesn't cover.
    nodalia_theme::engineering::add_fonts(&mut fonts);
    nodalia_arco::install_emoji(&mut fonts);
    fonts
}

/// The system interface fonts [`install_fonts`] looks for, in order; it loads the first installed
/// one ahead of egui's bundled faces.
#[cfg(not(target_arch = "wasm32"))]
fn system_ui_candidates() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Helvetica.ttc", "/Library/Fonts/Arial.ttf"]
    } else if cfg!(windows) {
        &["C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\arial.ttf"]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ]
    }
}

/// The first of `candidates` that is `installed` and, for the Vietnamese interface, has the
/// Vietnamese letters: the system interface font [`install_fonts`] loads ahead of egui's faces.
#[cfg(not(target_arch = "wasm32"))]
fn ui_font_choice<'a>(
    candidates: &[&'a str],
    vietnamese: bool,
    installed: impl Fn(&str) -> bool,
    has_vietnamese: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    candidates.iter().copied().find(|p| installed(p) && (!vietnamese || has_vietnamese(p)))
}

/// Whether `face` has every letter Vietnamese adds to Latin: the tone-marked vowels of Latin
/// Extended Additional (U+1EA0–U+1EF9), and ơ, ư, đ.
#[cfg(not(target_arch = "wasm32"))]
fn covers_vietnamese(face: &forja_fonts::ttf::Face) -> bool {
    ('\u{1ea0}'..='\u{1ef9}').chain(['ơ', 'Ơ', 'ư', 'Ư', 'đ', 'Đ']).all(|c| face.has_glyph(c))
}

/// The system interface font the Vietnamese interface takes: the first of
/// [`system_ui_candidates`] whose first face (the one egui uses) has every Vietnamese letter.
/// Segoe UI, Arial, SF, DejaVu Sans and Noto Sans do; egui's bundled faces stop at Latin
/// Extended-A, so without one the interface stays English (as the web build does). Checked once.
pub fn vietnamese_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let has_vietnamese = |p: &str| {
                    read_capped(std::path::Path::new(p), MAX_UI_FONT_BYTES)
                        .and_then(|bytes| forja_fonts::ttf::faces(&std::sync::Arc::new(bytes)).into_iter().next())
                        .is_some_and(|face| covers_vietnamese(&face))
                };
                ui_font_choice(system_ui_candidates(), true, |p| std::path::Path::new(p).is_file(), has_vietnamese).map(std::path::PathBuf::from)
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// Whether the interface in `language` shows the Vietnamese letters (Tiếng Việt in the language
/// picker): the Vietnamese interface with [`vietnamese_font`], any other when the system interface
/// font it loads is that one.
pub fn shows_vietnamese(language: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let loaded = || ui_font_choice(system_ui_candidates(), false, |p| std::path::Path::new(p).is_file(), |_| true);
        vietnamese_font().is_some_and(|v| language == "vi" || loaded().is_some_and(|p| std::path::Path::new(p) == v))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = language;
        false
    }
}

/// The faces `build.rs` embedded from nodalia-fonts that the interface loads, in order: every CJK
/// face, because file, layout and layer names can be Japanese or Chinese whatever the interface
/// shows (#513), with the interface's own face leading. A sans-serif face reads best, and a
/// Chinese interface takes the face with its own glyphs ahead of a Japanese one — a Japanese face
/// shares most ideographs but lacks the simplified-only ones (图 园 测), which would be tofu.
/// The Georgian and Hebrew faces follow in every language (egui's bundled faces carry neither
/// script, and the picker names the languages ქართული and עברית); العربية adds its Arabic face
/// after those.
fn embedded_ui_faces<'a>(faces: &[&'a forja_fonts::NodaliaFont], language: &str) -> Vec<&'a forja_fonts::NodaliaFont> {
    let cjk = |f: &&forja_fonts::NodaliaFont| f.style == "Regular" && f.scripts.iter().any(|s| matches!(*s, "Jpan" | "Hans" | "Hant"));
    let mut out: Vec<_> = faces.iter().copied().filter(cjk).collect();
    out.sort_by_key(|f| !f.family.contains("Gothic") && !f.family.contains("Sans"));
    if language == "zh-TW" {
        out.sort_by_key(|f| !f.scripts.contains(&"Hant"));
    } else if language.starts_with("zh") {
        out.sort_by_key(|f| !f.scripts.contains(&"Hans"));
    }
    out.extend(faces.iter().copied().filter(|f| f.style == "Regular" && f.scripts.iter().any(|s| matches!(*s, "Geor" | "Hebr"))));
    if language == "ar" {
        out.extend(faces.iter().copied().filter(|f| f.style == "Regular" && f.scripts.contains(&"Arab")));
    }
    out
}

/// Largest interface font file read or embedded face copied (CJK collections are 15–60 MB).
const MAX_UI_FONT_BYTES: u64 = 96 * 1024 * 1024;

#[cfg(not(target_arch = "wasm32"))]
fn read_capped(path: &std::path::Path, max: u64) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 || len > max {
        return None;
    }
    // Enforce the cap during the read too, even if the file grows after metadata was read.
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= max).then_some(bytes)
}

/// An installed font with Chinese characters, for the Chinese interface; fonts are never bundled
/// (only looked for where the OS or common packages put them). Checked once.
pub fn cjk_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &["/System/Library/Fonts/PingFang.ttc", "/System/Library/Fonts/STHeiti Light.ttc", "/System/Library/Fonts/Hiragino Sans GB.ttc"]
                } else if cfg!(windows) {
                    &["C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\msyh.ttf", "C:\\Windows\\Fonts\\simsun.ttc"]
                } else {
                    &[
                        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
                        "/usr/local/share/fonts/noto/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                        "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
                        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
                        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
                    ]
                };
                candidates.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// An installed font with Traditional Chinese forms, for the 繁體中文 interface; fonts are never
/// bundled. [`cjk_font`] may be Simplified-only (Microsoft YaHei), so this one looks for a font
/// that has the Traditional letters first (Microsoft JhengHei, PingFang, Noto Sans CJK, WenQuanYi,
/// AR PL UMing). Checked once.
pub fn traditional_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &[
                        "/System/Library/Fonts/PingFang.ttc",
                        "/System/Library/Fonts/STHeiti Medium.ttc",
                        "/System/Library/Fonts/Supplemental/Songti.ttc",
                    ]
                } else if cfg!(windows) {
                    &["C:\\Windows\\Fonts\\msjh.ttc", "C:\\Windows\\Fonts\\msjh.ttf", "C:\\Windows\\Fonts\\mingliu.ttc"]
                } else {
                    &[
                        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/opentype/noto/NotoSansCJKtc-Regular.otf",
                        "/usr/local/share/fonts/noto/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                        "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
                        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
                        "/usr/share/fonts/truetype/arphic/uming.ttc",
                        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
                    ]
                };
                candidates.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// An installed font with Hebrew glyphs, for the עברית interface; fonts are never bundled (only
/// looked for where the OS or common packages put them). Checked once.
pub fn hebrew_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &[
                        "/System/Library/Fonts/ArialHB.ttc",
                        "/System/Library/Fonts/Supplemental/Arial Hebrew.ttc",
                        "/System/Library/Fonts/Supplemental/Arial.ttf",
                    ]
                } else if cfg!(windows) {
                    &["C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\arial.ttf", "C:\\Windows\\Fonts\\tahoma.ttf"]
                } else {
                    &[
                        "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
                        "/usr/share/fonts/noto/NotoSansHebrew-Regular.ttf",
                        "/usr/share/fonts/opentype/noto/NotoSansHebrew-Regular.ttf",
                        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                        "/usr/share/fonts/TTF/DejaVuSans.ttf",
                        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                        "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
                    ]
                };
                candidates.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// Whether the interface in `language` shows Hebrew letters (עברית in the language picker): in
/// every language with the Hebrew face embedded from nodalia-fonts, in a Hebrew interface also
/// with an installed font ([`hebrew_font`]).
pub fn shows_hebrew(language: &str) -> bool {
    embedded_script("Hebr") || (language == "he" && hebrew_font().is_some())
}

/// An installed font with Arabic glyphs, for the العربية interface; fonts are never bundled
/// (only looked for where the OS or common packages put them). Checked once.
pub fn arabic_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &[
                        "/System/Library/Fonts/GeezaPro.ttc",
                        "/System/Library/Fonts/Supplemental/Geeza Pro.ttf",
                        "/System/Library/Fonts/Supplemental/Al Nile.ttc",
                        "/System/Library/Fonts/Supplemental/Baghdad.ttf",
                    ]
                } else if cfg!(windows) {
                    &[
                        "C:\\Windows\\Fonts\\segoeui.ttf",
                        "C:\\Windows\\Fonts\\tahoma.ttf",
                        "C:\\Windows\\Fonts\\trado.ttf",
                        "C:\\Windows\\Fonts\\arabtype.ttf",
                        "C:\\Windows\\Fonts\\arial.ttf",
                    ]
                } else {
                    &[
                        "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
                        "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf",
                        "/usr/share/fonts/opentype/noto/NotoSansArabic-Regular.ttf",
                        "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf",
                        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                        "/usr/share/fonts/TTF/DejaVuSans.ttf",
                        "/usr/share/fonts/truetype/amiri/Amiri-Regular.ttf",
                        "/usr/share/fonts/truetype/kacst/KacstOne.ttf",
                    ]
                };
                candidates.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// An installed Japanese font, for Japanese names in a non-Chinese interface. Checked once.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn japanese_font() -> Option<&'static std::path::Path> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static FOUND: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &["/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", "/System/Library/Fonts/Hiragino Sans GB.ttc"]
                } else if cfg!(windows) {
                    &["C:\\Windows\\Fonts\\YuGothR.ttc", "C:\\Windows\\Fonts\\meiryo.ttc", "C:\\Windows\\Fonts\\msgothic.ttc"]
                } else {
                    &[
                        "/usr/share/fonts/opentype/ipafont-gothic/ipagp.ttf",
                        "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
                        "/usr/share/fonts/ipa-pgothic/ipagp.ttf",
                        "/usr/share/fonts/vl-gothic/VL-PGothic-Regular.ttf",
                    ]
                };
                candidates.iter().map(std::path::PathBuf::from).find(|p| p.is_file())
            })
            .as_deref()
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// The Hangul letters the Korean interface shows: its catalog and its own name.
fn hangul_letters() -> &'static std::collections::BTreeSet<char> {
    static LETTERS: std::sync::OnceLock<std::collections::BTreeSet<char>> = std::sync::OnceLock::new();
    LETTERS.get_or_init(|| {
        include_str!("i18n/ko.tsv")
            .lines()
            .filter_map(|line| line.split('\t').nth(2))
            .flat_map(str::chars)
            .chain("한국어".chars())
            .filter(|c| matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}'))
            .collect()
    })
}

/// Whether `face` has every Hangul letter the Korean interface shows (rejects malformed fonts
/// and Chinese- or Japanese-only faces).
fn covers_hangul(face: &forja_fonts::ttf::Face) -> bool {
    hangul_letters().iter().all(|c| face.has_glyph(*c))
}

/// The first face of a font file (the one egui uses) when it covers the Korean interface.
fn korean_face(bytes: std::sync::Arc<Vec<u8>>) -> Option<forja_fonts::ttf::Face> {
    forja_fonts::ttf::faces(&bytes).into_iter().find(covers_hangul)
}

/// Whether the CJK fonts [`install_fonts`] loads in every language already show Hangul (Noto Sans
/// CJK, Microsoft YaHei, PingFang do). Only asked about Korean, so other interfaces never read the
/// font twice. Checked once.
pub fn cjk_covers_hangul() -> bool {
    static COVERS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *COVERS.get_or_init(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // egui uses a collection's first face, and each letter from the first font with it.
            let first_covers = |p: &std::path::Path| {
                read_capped(p, MAX_UI_FONT_BYTES)
                    .and_then(|bytes| forja_fonts::ttf::faces(&std::sync::Arc::new(bytes)).into_iter().next())
                    .is_some_and(|face| covers_hangul(&face))
            };
            if cjk_font().is_some_and(first_covers) {
                return true;
            }
        }
        forja_fonts::NODALIA_FONTS
            .iter()
            .filter(|f| f.style == "Regular" && f.scripts.iter().any(|s| matches!(*s, "Jpan" | "Hans" | "Hant")))
            .any(|f| forja_fonts::ttf::faces(&std::sync::Arc::new(f.bytes.to_vec())).first().is_some_and(covers_hangul))
    })
}

/// A Hangul font for the Korean interface when the CJK fonts don't cover it: a Korean face from
/// the optional nodalia-fonts input, else one installed where the OS or common packages put it.
/// Nothing is bundled or downloaded; without one the interface stays English. Only looked for
/// when Korean is asked about. Checked once; collections are scanned with the fonts crate's
/// face-count cap and reads are capped.
pub fn korean_font() -> Option<&'static forja_fonts::ttf::Face> {
    static FOUND: std::sync::OnceLock<Option<forja_fonts::ttf::Face>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            for font in forja_fonts::NODALIA_FONTS.iter().filter(|f| f.scripts.iter().any(|s| matches!(*s, "Hang" | "Kore"))) {
                if font.bytes.len() as u64 > MAX_UI_FONT_BYTES {
                    continue;
                }
                if let Some(face) = korean_face(std::sync::Arc::new(font.bytes.to_vec())) {
                    return Some(face);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let candidates: &[&str] = if cfg!(target_os = "macos") {
                    &[
                        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
                        "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
                        "/Library/Fonts/NanumGothic.ttf",
                    ]
                } else if cfg!(windows) {
                    &["C:\\Windows\\Fonts\\malgun.ttf", "C:\\Windows\\Fonts\\gulim.ttc"]
                } else {
                    &[
                        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
                        "/usr/share/fonts/nanum/NanumGothic.ttf",
                        "/usr/share/fonts/opentype/noto/NotoSansCJKkr-Regular.otf",
                        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                        "/usr/local/share/fonts/nanum/NanumGothic.ttf",
                        "/usr/local/share/fonts/noto/NotoSansCJK-Regular.ttc",
                    ]
                };
                for path in candidates {
                    if let Some(face) =
                        read_capped(std::path::Path::new(path), MAX_UI_FONT_BYTES).and_then(|bytes| korean_face(std::sync::Arc::new(bytes)))
                    {
                        return Some(face);
                    }
                }
            }
            None
        })
        .as_ref()
}

/// Whether the interface in `language` shows Hangul (the Korean name in the language picker):
/// in every language when the CJK fonts cover it, in a Korean interface with [`korean_font`].
pub fn shows_hangul(language: &str) -> bool {
    cjk_covers_hangul() || (language == "ko" && korean_font().is_some())
}

/// Whether the interface can show `language` without missing-glyph boxes: Chinese needs a font
/// with its glyphs (installed, or the CJK face this build embedded from nodalia-fonts), Korean a
/// font with Hangul, العربية an installed Arabic font or the embedded Arabic face, Tiếng Việt a
/// system interface font with its tone-marked letters ([`vietnamese_font`]), ქართული the
/// embedded Georgian face, עברית the embedded Hebrew face or an installed one, 日本語 a Japanese or
/// CJK font, 繁體中文 a font with Traditional forms.
pub fn can_show(language: &str) -> bool {
    match language {
        "ko" => shows_hangul("ko"),
        "vi" => vietnamese_font().is_some(),
        "ar" => arabic_font().is_some() || embedded_script("Arab"),
        "ka" => embedded_script("Geor"),
        "he" => shows_hebrew("he"),
        "ja" => japanese_font().is_some() || cjk_font().is_some() || embedded_script("Jpan"),
        "zh-TW" => traditional_font().is_some() || embedded_script("Hant"),
        l if l.starts_with("zh") => cjk_font().is_some() || embedded_script("Hans") || embedded_script("Hant"),
        _ => true,
    }
}

/// Whether a face this build embedded from nodalia-fonts carries `script` (ISO 15924). The web
/// build has no system fonts, so there the interface rides on the embedded faces alone; the
/// Korean gate already asks this way ([`korean_font`]) and Arabic and Chinese match it. Only a
/// build made with `NODALIA_FONTS_DIR` embeds any (`build.rs`), so the rest is unchanged.
fn embedded_script(script: &str) -> bool {
    any_script(forja_fonts::NODALIA_FONTS, script)
}

/// Whether any face of `faces` carries `script` (ISO 15924), the question [`embedded_script`]
/// asks of the table this build embedded.
fn any_script(faces: &[forja_fonts::NodaliaFont], script: &str) -> bool {
    faces.iter().any(|f| f.style == "Regular" && f.scripts.contains(&script))
}

/// Corners of rows, fields and the command line: the engineering suite's.
pub const ROW_RADIUS: f32 = nodalia_theme::engineering::layout::ROW_RADIUS;

/// The frame of a text field: the engineering suite's (same fill, corners and no outline), with
/// less air above and below, because the palettes here are dense.
pub fn field() -> egui::Frame {
    let p = match active() {
        Theme::Dark => NDL_DARK,
        Theme::Light => NDL_LIGHT,
    };
    nodalia_theme::engineering::field(&nodalia_theme::engineering::Look::new(p)).inner_margin(egui::Margin::symmetric(8, 3))
}

/// egui's visuals for `theme`: the Nodalia Design Language's, with Forja's muted accent, its
/// lifted dark surfaces and the window frame behind the panels.
fn visuals(theme: Theme) -> Visuals {
    use nodalia_theme::for_egui::color;
    let t = Tokens::of(theme);
    let (mode, p) = match theme {
        Theme::Dark => (nodalia_theme::Mode::Dark, NDL_DARK),
        Theme::Light => (nodalia_theme::Mode::Light, NDL_LIGHT),
    };
    let mut v = nodalia_theme::for_egui::visuals_with(mode, nodalia_theme::Accent::Forja);
    // `visuals_with` reads NDL's own palette; repaint its slots from Forja's.
    let w = &mut v.widgets;
    for (wv, fill, border) in [
        (&mut w.noninteractive, p.surface_panel, p.border_subtle),
        (&mut w.inactive, p.control_bg, p.border_default),
        (&mut w.hovered, p.control_bg_hover, p.border_strong),
        (&mut w.active, p.control_bg_pressed, p.border_focus),
        (&mut w.open, p.control_bg_hover, p.border_default),
    ] {
        wv.bg_fill = color(fill);
        wv.weak_bg_fill = color(fill);
        wv.bg_stroke.color = color(border);
    }
    nodalia_theme::engineering::flat_controls(&mut v);
    v.selection.bg_fill = color(p.selection_bg);
    v.selection.stroke.color = color(p.accent_text);
    v.hyperlink_color = color(p.text_link);
    v.faint_bg_color = color(p.surface_sunken);
    v.extreme_bg_color = color(p.control_field_bg);
    v.text_edit_bg_color = Some(t.field);
    v.code_bg_color = color(p.surface_sunken);
    v.panel_fill = color(p.surface_panel);
    v.window_fill = color(p.surface_overlay);
    v.window_stroke.color = color(p.border_subtle);
    v.weak_text_color = Some(color(p.text_secondary));
    v.override_text_color = Some(t.text);
    v
}

/// NDL scroll bars: thin, rounded, faint handles with no track that widen under the pointer.
/// They float, but over a gutter of their own (`floating_allocated_width`): a bar over the
/// content would cover the controls at a panel's right edge (the Tool Sets gear). The solid
/// style ignores the handle opacities, so its bars showed as bright full-opacity strips.
fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        bar_width: 8.0,
        floating_width: 4.0,
        floating_allocated_width: 10.0,
        handle_min_length: 24.0,
        bar_inner_margin: 2.0,
        bar_outer_margin: 2.0,
        foreground_color: true,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.0,
        dormant_handle_opacity: 0.22,
        active_handle_opacity: 0.4,
        interact_handle_opacity: 0.65,
        ..egui::style::ScrollStyle::floating()
    }
}

/// Install the styles of both themes and show `theme` (egui's own widgets, popups and menus
/// follow it; our own painting follows [`Tokens::get`]). `follow_system` is true for the
/// [`ThemePref::System`] choice, whose `theme` was resolved from the OS report.
pub fn apply(ctx: &egui::Context, theme: Theme, follow_system: bool) {
    set_active(theme);
    ctx.set_visuals_of(Theme::Dark, visuals(Theme::Dark));
    ctx.set_visuals_of(Theme::Light, visuals(Theme::Light));
    let accent = match theme {
        Theme::Dark => NDL_DARK.accent_default,
        Theme::Light => NDL_LIGHT.accent_default,
    };
    nodalia_theme::slider::set_accent(ctx, nodalia_theme::for_egui::color(accent));
    // A System choice keeps egui's own System preference: a concrete Light/Dark would pin the native
    // window appearance (winit then stops reporting OS changes) and the app would never follow again.
    ctx.set_theme(if follow_system { egui::ThemePreference::System } else { egui::ThemePreference::from(theme) });
    ctx.all_styles_mut(|s| {
        // A drafting workspace is dense: NDL's compact density, kept to the 20 pt rows the
        // palettes and dialogs are laid out for.
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 20.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll = scroll_style();
        s.text_styles.insert(egui::TextStyle::Body, body());
        s.text_styles.insert(egui::TextStyle::Button, body());
        s.text_styles.insert(egui::TextStyle::Small, small());
        s.text_styles.insert(egui::TextStyle::Monospace, mono());
    });
}

#[cfg(test)]
mod tests {
    /// The system interface font loaded: the first installed one, and for Vietnamese the first
    /// installed one with its letters (a later one when the first lacks them).
    #[test]
    fn the_vietnamese_interface_takes_the_first_installed_font_with_its_letters() {
        let candidates = ["a.ttf", "b.ttf", "c.ttf", "d.ttf"];
        let installed = |p: &str| p != "a.ttf";
        let has_vietnamese = |p: &str| p == "c.ttf" || p == "d.ttf";
        assert_eq!(super::ui_font_choice(&candidates, false, installed, has_vietnamese), Some("b.ttf"));
        assert_eq!(super::ui_font_choice(&candidates, true, installed, has_vietnamese), Some("c.ttf"));
        assert_eq!(super::ui_font_choice(&candidates, true, installed, |_| false), None);
    }

    use forja_fonts::NodaliaFont;

    /// A face shaped like `build.rs` writes them, with no font file (as in `forja-fonts`).
    fn face(family: &'static str, scripts: &'static [&'static str]) -> NodaliaFont {
        NodaliaFont { family, style: "Regular", scripts, bytes: &[] }
    }

    fn families<'a>(faces: &[&'a NodaliaFont]) -> Vec<&'a str> {
        faces.iter().map(|f| f.family).collect()
    }

    #[test]
    fn korean_font_rejects_invalid_or_glyphless_files() {
        for bytes in [vec![], vec![0xff; 32], vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]] {
            assert!(super::korean_face(std::sync::Arc::new(bytes)).is_none());
        }
    }

    /// The interface's own script leads the embedded faces it loads, and العربية adds its face.
    #[test]
    fn embedded_faces_lead_with_the_interfaces_own_script() {
        let japanese = face("BIZ UDPGothic", &["Jpan", "Latn"]);
        let chinese = face("Han Test Face", &["Hans", "Latn"]);
        let arabic = face("Noto Sans Arabic", &["Arab"]);
        let georgian = face("Noto Sans Georgian", &["Geor"]);
        let faces = [&japanese, &chinese, &arabic, &georgian];
        // Every interface reads CJK names, so both CJK faces load, the sans-serif face first.
        // The Georgian face loads in every interface too, after them: the picker shows ქართული.
        assert_eq!(families(&super::embedded_ui_faces(&faces, "en")), ["BIZ UDPGothic", "Han Test Face", "Noto Sans Georgian"]);
        // A Chinese interface takes the Han face first: a Japanese face lacks 图 园 测.
        assert_eq!(families(&super::embedded_ui_faces(&faces, "zh")), ["Han Test Face", "BIZ UDPGothic", "Noto Sans Georgian"]);
        // العربية adds the Arabic face, after the CJK ones egui's bundled faces have no glyphs for.
        assert_eq!(families(&super::embedded_ui_faces(&faces, "ar")), ["BIZ UDPGothic", "Han Test Face", "Noto Sans Georgian", "Noto Sans Arabic"]);
        assert_eq!(families(&super::embedded_ui_faces(&faces, "ka")), ["BIZ UDPGothic", "Han Test Face", "Noto Sans Georgian"]);
        // The Hebrew face loads in every interface, like the Georgian one: the picker shows עברית.
        let hebrew = face("Noto Sans Hebrew", &["Hebr"]);
        let more = [&japanese, &chinese, &arabic, &georgian, &hebrew];
        assert_eq!(families(&super::embedded_ui_faces(&more, "en")), ["BIZ UDPGothic", "Han Test Face", "Noto Sans Georgian", "Noto Sans Hebrew"]);
        assert_eq!(families(&super::embedded_ui_faces(&more, "he")), families(&super::embedded_ui_faces(&more, "en")));
        // A Traditional Chinese interface takes a Hant face first, ahead of the Han and Japanese ones.
        let traditional = face("Hant Test Face", &["Hant", "Latn"]);
        let cjk = [&japanese, &chinese, &traditional];
        assert_eq!(families(&super::embedded_ui_faces(&cjk, "zh-TW")), ["Hant Test Face", "BIZ UDPGothic", "Han Test Face"]);
        assert_eq!(families(&super::embedded_ui_faces(&cjk, "zh")), ["Han Test Face", "BIZ UDPGothic", "Hant Test Face"]);
        // Another weight is a style of a face, not an interface face of its own.
        let bold = NodaliaFont { family: "BIZ UDPGothic", style: "Bold", scripts: &["Jpan"], bytes: &[] };
        assert!(super::embedded_ui_faces(&[&bold], "en").is_empty());
    }

    /// What the gate asks of the table: an embedded face of the script stands in for an installed
    /// font, which the web build never has. The default (no `NODALIA_FONTS_DIR`) table answers no,
    /// leaving the installed-font answer the gate had before.
    #[test]
    fn embedded_faces_answer_for_their_scripts() {
        let faces = [face("BIZ UDPGothic", &["Jpan", "Latn"]), face("Noto Sans Arabic", &["Arab"]), face("Noto Sans Georgian", &["Geor"])];
        assert!(super::any_script(&faces, "Jpan") && super::any_script(&faces, "Arab") && super::any_script(&faces, "Geor"));
        assert!(!super::any_script(&faces, "Hans") && !super::any_script(&faces, "Hant"));
        // A `Bold`-only face is not the interface's, and a script code is matched whole.
        let bold = NodaliaFont { family: "Some Han Bold", style: "Bold", scripts: &["Hans"], bytes: &[] };
        assert!(!super::any_script(&[bold], "Hans") && !super::any_script(&faces, "Ara"));
        assert!(!super::embedded_script("Hans") || super::can_show("zh"));
        // ქართული rides on the embedded Georgian face alone.
        assert_eq!(super::can_show("ka"), super::embedded_script("Geor"));
        // עברית rides on the embedded Hebrew face or an installed one.
        assert_eq!(super::can_show("he"), super::embedded_script("Hebr") || super::hebrew_font().is_some());
        assert_eq!(super::shows_hebrew("en"), super::embedded_script("Hebr"), "the picker shows עברית only with the embedded face");
        assert!(!super::embedded_script("Hant") || super::can_show("zh-TW"));
        assert!(super::can_show("en") && super::can_show("uk"));
    }

    /// The engineering suite's Nodalia Arco faces lead the interface fonts in every language, and the
    /// faces Forja found before them stay behind as fallbacks.
    #[test]
    fn the_suite_faces_lead_and_keep_the_fallbacks() {
        for language in ["en", "zh-Hans", "zh-TW", "ja", "ar", "he"] {
            let ctx = egui::Context::default();
            super::install_fonts(&ctx, language);
            let mut output = ctx.run_ui(Default::default(), |_| {});
            output.textures_delta.clear();
            ctx.fonts_mut(|view| {
                let defs = view.definitions();
                let regular = &defs.families[&egui::FontFamily::Proportional];
                assert_eq!(regular.first().map(String::as_str), Some("ndl-arco-tecnica-400"), "{language}");
                assert!(regular.len() > 1, "{language}: fallbacks kept");
                let mono = &defs.families[&egui::FontFamily::Monospace];
                assert_eq!(mono.first().map(String::as_str), Some("ndl-plex-mono-400"), "{language}");
                assert!(regular.iter().chain(mono).any(|f| f == nodalia_arco::EMOJI_NAME), "{language}: colour emoji");
                let bold = egui::FontFamily::Name(nodalia_theme::engineering::SEMIBOLD.into());
                assert!(view.has_glyph(&egui::FontId::new(12.0, bold), 'A'), "{language}: semibold family bound");
            });
        }
        assert_eq!(super::body(), nodalia_theme::engineering::body());
    }

    /// With the nodalia-fonts Georgian face (release and web builds), every Mkhedruli letter and the
    /// picker's ქართული render in both families, in a Georgian and in an English interface.
    #[test]
    fn embedded_georgian_face_covers_the_alphabet_in_every_interface() {
        if !super::embedded_script("Geor") {
            return;
        }
        let letters: Vec<char> = ('ა'..='ჰ').chain("ქართული".chars()).collect();
        for language in ["ka", "en"] {
            let ctx = egui::Context::default();
            super::install_fonts(&ctx, language);
            let mut output = ctx.run_ui(Default::default(), |_| {});
            output.textures_delta.clear();
            ctx.fonts_mut(|view| {
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    for c in &letters {
                        assert!(view.has_glyph(&egui::FontId::new(12.0, family.clone()), *c), "{language}: missing Georgian glyph {c} in {family:?}");
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod palette_tests {
    use super::{NDL_DARK, NDL_LIGHT, Tokens};
    use nodalia_theme::{Palette, contrast};

    fn surfaces(p: &Palette) -> [nodalia_theme::Rgba; 6] {
        [p.surface_window, p.surface_panel, p.surface_raised, p.surface_sunken, p.surface_overlay, p.control_bg]
    }

    /// Every text colour reads at 4.5:1 or better on every surface of the lifted dark palette
    /// (the light one is NDL's own).
    #[test]
    fn text_keeps_its_contrast_on_every_surface() {
        for p in [&NDL_DARK] {
            for bg in surfaces(p) {
                for fg in [p.text_primary, p.text_secondary, p.text_tertiary] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{fg:?} on {bg:?}: {c:.2}");
                }
            }
        }
    }

    /// The dark frame and islands are lighter than NDL's own, and the islands stay distinct from
    /// the frame around them.
    #[test]
    fn the_dark_surfaces_are_lifted_and_keep_their_steps() {
        let ndl = nodalia_theme::Mode::Dark.palette();
        let lum = nodalia_theme::luminance;
        assert!(lum(NDL_DARK.surface_window) > lum(ndl.surface_window));
        assert!(lum(NDL_DARK.surface_panel) > lum(ndl.surface_panel));
        assert!(lum(NDL_DARK.surface_panel) > lum(NDL_DARK.surface_window));
        assert!(lum(NDL_DARK.surface_raised) > lum(NDL_DARK.surface_panel));
    }

    /// The interface accent is a muted orange: Forja's NDL hue with less chroma than NDL's ramp.
    #[test]
    fn the_accent_is_a_muted_orange() {
        for (t, mode) in [(Tokens::DARK, nodalia_theme::Mode::Dark), (Tokens::LIGHT, nodalia_theme::Mode::Light)] {
            let (r, g, b) = (t.accent.r(), t.accent.g(), t.accent.b());
            assert!(r > g && g > b, "orange: {:?}", t.accent);
            let ndl = mode.palette_with(nodalia_theme::Accent::Forja).accent_default;
            let spread = |r: u8, b: u8| i32::from(r) - i32::from(b);
            assert!(spread(r, b) < spread(ndl.r, ndl.b), "calmer than NDL's {ndl:?}: {:?}", t.accent);
        }
    }

    /// The muted accent keeps NDL's accent contrast: text on the accent, the accent as text on
    /// every surface, and text on the accent's subtle fill.
    #[test]
    fn the_accent_keeps_its_contrast() {
        for p in [&NDL_DARK, &NDL_LIGHT] {
            let c = contrast(p.text_on_accent, p.accent_default);
            assert!(c >= 4.5, "text on accent: {c:.2}");
            for bg in [p.surface_panel, p.surface_raised, p.accent_subtle] {
                let c = contrast(p.accent_text, bg);
                assert!(c >= 4.5, "accent text on {bg:?}: {c:.2}");
            }
            let c = contrast(p.text_primary, p.selection_bg);
            assert!(c >= 4.5, "text on selection: {c:.2}");
        }
    }
}
