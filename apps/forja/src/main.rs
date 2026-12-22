//! Forja desktop app.
//!
//! Usage: `forja [--control <port>] [--sample] [files…]` (`forja --help` lists the rest; see [`launch_args`])
//!
//! `--control <port>` (or `FORJA_CONTROL_PORT`) starts a localhost JSON-lines control server:
//! `{"id":1,"method":"cmdline.input","params":{"text":"circle 0,0 5"}}` → `{"id":1,"ok":true,…}`.
//! See `forja_ui_egui::control` for the methods.
//!
//! `FORJA_VSYNC=1` presents with vsync on Linux/BSD, where the default is the low-latency
//! present mode (`FORJA_VSYNC=0` selects that elsewhere); see `forja_ui_egui::gpu::surface_config`.
//!
//! `log` records go to standard error and `<settings dir>/logs/forja.log` (`RUST_LOG` sets the
//! levels); see [`logging`]. The `FORJA_*` variables are read once, at startup; see [`env`].
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod control_server;
mod desktop_theme;
mod env;
#[cfg(any(target_os = "windows", test))]
mod graphics;
mod launch_args;
#[cfg(target_os = "linux")]
mod linux_menu;
mod logging;
#[cfg(target_os = "macos")]
mod native_menu;
#[cfg(target_os = "macos")]
mod sheet;
mod spacemouse;
mod system_animations;
mod workspace;

use forja_engine::Session;
use forja_ui_egui::switch::Switch;
use forja_ui_egui::{CadApp, Pick, Services, i18n};

struct App {
    cad: CadApp,
    spacemouse: spacemouse::SpaceMouse,
    /// The desktop's light/dark choice where winit reports none (Linux, the BSDs).
    desktop_theme: desktop_theme::DesktopTheme,
    /// Whether the OS shows animations, for the System choice of View ▸ Accessibility ▸ Animation Effects.
    system_animations: system_animations::SystemAnimations,
    workspace: workspace::Workspace,
    workspace_error: Option<String>,
    /// Documents that reach Forja from the file manager after it started (Finder, Open With, a
    /// second launch with a file); the ones named on the command line open at start-up.
    opener: nodalia_open::Opener,
    /// Linux: Forja's menus in the desktop's top bar, once tried (`None` inside: they stay in the window).
    #[cfg(target_os = "linux")]
    global_menu: Option<Option<linux_menu::GlobalMenu>>,
    /// `FORJA_NO_NATIVE_MENU` on Linux: no global menu.
    #[cfg(target_os = "linux")]
    global_menu_enabled: bool,
    #[cfg(target_os = "macos")]
    native_menu: Option<native_menu::NativeMenu>,
    /// `FORJA_NO_NATIVE_MENU`: the menus stay inside the window.
    #[cfg(target_os = "macos")]
    menus_in_window: bool,
    /// The `movable` flag last set on the main window.
    #[cfg(target_os = "macos")]
    movable: Option<bool>,
}

impl App {
    /// `ctx` is `None` only for the final attempt at exit.
    fn persist_workspace(&mut self, ctx: Option<&egui::Context>) {
        let result = match ctx {
            None => self.workspace.save_on_exit(&self.cad.ui),
            Some(ctx) => self.workspace.save_if_changed(&self.cad.ui, std::time::Instant::now()).map(|wait| {
                if let Some(wait) = wait {
                    ctx.request_repaint_after(wait);
                }
            }),
        };
        if let Err(error) = result {
            if self.workspace_error.as_ref() != Some(&error) {
                eprintln!("Forja workspace: {error}");
                self.cad.set_status(format!("Workspace could not be saved: {error}"));
                self.workspace_error = Some(error);
            }
        } else {
            self.workspace_error = None;
        }
    }
}

impl App {
    /// Open what the file manager handed over since the last frame, and bring the window forward.
    fn open_from_file_manager(&mut self, ctx: &egui::Context) {
        let files = self.opener.take_files();
        if files.is_empty() {
            return;
        }
        for file in &files {
            self.cad.open_path(file);
        }
        // Focus alone is ignored while the window is minimized.
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
}

/// View ▸ Theme ▸ System resolves against `raw.system_theme`, which winit leaves empty on Linux
/// and the BSDs: the desktop's answer, where it gives one, stands in for it.
fn follow_desktop(raw: &mut egui::RawInput, desktop: Option<egui::Theme>) {
    if desktop.is_some() {
        raw.system_theme = desktop;
    }
}

impl eframe::App for App {
    /// eframe logic callback: syncs the OS animation setting and runs `CadApp::logic`; when the pass index is 0 (the first pass or a hidden tick) it also installs/polls the macOS native menu, polls the spacemouse and persists the workspace; a quit request closes the viewport.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.cad.system_animations = self.system_animations.current();
        self.open_from_file_manager(ctx);
        // Consume control/open/screenshot queues and time-based autosave, including hidden ticks.
        self.cad.guarded_logic(ctx);
        // Host frame work runs here, once per frame, and so also on a hidden logic-only tick (which
        // never reaches `App::ui`): native menus stay current, the spacemouse still navigates and a
        // workspace changed while hidden is persisted. `current_pass_index()` is zero on the first
        // pass and on every hidden tick, and non-zero on later passes of a multi-pass frame.
        if ctx.current_pass_index() == 0 {
            #[cfg(target_os = "macos")]
            {
                if self.native_menu.is_none() && !self.menus_in_window {
                    self.native_menu = Some(native_menu::NativeMenu::install(&mut self.cad, ctx));
                }
                if let Some(m) = &mut self.native_menu {
                    m.poll(&mut self.cad, ctx);
                }
            }
            #[cfg(target_os = "linux")]
            {
                let (cad, enabled) = (&self.cad, self.global_menu_enabled);
                if let Some(m) = self.global_menu.get_or_insert_with(|| linux_menu::install(cad, ctx, enabled)) {
                    m.poll(&mut self.cad, ctx);
                }
            }
            self.spacemouse.poll(&mut self.cad, ctx);
            // After `cad.logic`, so a control command's workspace change is saved in the same frame.
            self.persist_workspace(Some(ctx));
        }
        if std::mem::take(&mut self.cad.quit_requested) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    /// Apply the desktop-theme fallback, forward raw input to `CadApp`, and capture Tab at the command line.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        follow_desktop(raw, self.desktop_theme.current());
        self.cad.raw_input_hook(ctx, raw);
        forja_ui_egui::cmdline::capture_tab(ctx, raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.cad.guarded_ui(ui);
        #[cfg(target_os = "macos")]
        nodalia_window::title_bar::sync_movable(ui.ctx(), &mut self.movable);
    }
    /// A normal exit: the workspace is saved, and this run's autosave files are not needed (a
    /// crash leaves them for recovery).
    fn on_exit(&mut self) {
        self.persist_workspace(None);
        self.cad.cancel_screenshots();
        self.cad.shutdown_autosave();
    }
    /// Preferences (the interface theme) survive restarts; eframe saves the window state itself
    /// (`persist_window`); egui state is not kept.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(forja_ui_egui::options::PROFILE_KEY, self.cad.profile_json());
        storage.set_string(forja_ui_egui::PREFS_KEY, self.cad.prefs_json());
        storage.set_string(forja_ui_egui::autosave::PREFS_KEY, forja_ui_egui::autosave::prefs_json());
    }
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// File format hooks for the engine (it stays I/O-agnostic).
pub fn install_io() {
    forja_engine::cmd::file::set_io(forja_engine::cmd::file::IoHooks {
        read: |b, name| forja_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| forja_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| forja_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
    });
    forja_engine::cmd::file::set_image_decoder(|b| forja_io::raster::decode(b).map_err(|e| e.to_string()));
    forja_engine::cmd::file::set_write_as(|d, name, o| {
        forja_io::write_with(d, name, &forja_io::SaveOptions { version: o.version, binary: o.binary }).map_err(|e| e.to_string())
    });
    forja_engine::cmd::file::set_verifier(forja_io::roundtrip::compare_json);
    // AutoLISP's entget, entmake and entmod see entities as DXF groups.
    forja_engine::cmd::file::set_entity_codec(forja_engine::cmd::file::EntityCodec {
        groups: forja_io::entity_groups,
        entity: forja_io::entity_from_groups,
    });
}

fn services() -> Services {
    Services {
        pick_open: Some(Box::new(|| file_dialog(&Pick::Open).pick_file().map(|p| p.to_string_lossy().to_string()))),
        pick_save: Some(Box::new(|name: &str| file_dialog(&Pick::Save(name.into())).save_file().map(|p| p.to_string_lossy().to_string()))),
        // macOS shows the dialogs as sheets (`sheet::start_pick`), set once the window exists.
        start_pick: None,
        // APPLOAD: AutoLISP routines only, starting where the last one was loaded from.
        pick_lisp: Some(Box::new(|dir: &str| file_dialog(&Pick::Lisp(dir.into())).pick_file().map(|p| p.to_string_lossy().to_string()))),
        no_file_system: false,
        pick_pgp: Some(Box::new(|dir: Option<&str>| {
            file_dialog(&Pick::Pgp(dir.unwrap_or_default().into())).pick_file().map(|p| p.to_string_lossy().to_string())
        })),
    }
}

/// The file types `pick` offers: (label, extensions). Shared by the blocking dialogs and the
/// macOS sheets.
fn filters(pick: &Pick) -> Vec<(&'static str, Vec<&'static str>)> {
    match pick {
        Pick::Open => vec![
            (i18n::t("Drawings (DWG, DXF)"), vec!["dwg", "dxf", "dwt"]),
            (i18n::t("SVG drawings (SVG, SVGZ)"), vec!["svg", "svgz"]),
            (i18n::t("GIS files (GeoJSON, SHP)"), vec!["geojson", "shp"]),
            (i18n::t("Plot files (PLT, HPGL)"), vec!["plt", "hpgl", "hgl"]),
            (i18n::t("All files"), vec!["*"]),
        ],
        Pick::Save(name) => filters_for_save(name).iter().map(|(label, ext)| (i18n::t(label), vec![*ext])).collect(),
        Pick::Lisp(_) => vec![(i18n::t("AutoLISP (LSP)"), vec!["lsp"]), (i18n::t("All files"), vec!["*"])],
        Pick::Pgp(_) => vec![(i18n::t("Alias files (PGP)"), vec!["pgp"])],
    }
}

/// The blocking dialog for `pick` (Windows, Linux, FreeBSD).
fn file_dialog(pick: &Pick) -> rfd::FileDialog {
    let dialog = filters(pick).iter().fold(rfd::FileDialog::new(), |d, (label, exts)| d.add_filter(*label, exts));
    match pick {
        Pick::Save(name) => dialog.set_file_name(name),
        Pick::Lisp(dir) | Pick::Pgp(dir) if !dir.is_empty() => dialog.set_directory(dir),
        _ => dialog,
    }
}

/// File types for the Save dialog, the suggested name's type first: Windows adds the first
/// filter's extension, and macOS accepts only listed extensions, replacing any other with the
/// first one. DWG must be listed for a `.dwg` name to survive, and a drawing opened from DWG
/// then defaults to DWG; other names keep DXF first.
fn filters_for_save(name: &str) -> [(&'static str, &'static str); 6] {
    let mut filters =
        [("Drawing (DXF)", "dxf"), ("Drawing (DWG)", "dwg"), ("Drawing Template (DWT)", "dwt"), ("SVG", "svg"), ("PNG", "png"), ("PDF", "pdf")];
    let lower = name.to_ascii_lowercase();
    filters.sort_by_key(|(_, ext)| !lower.ends_with(&format!(".{ext}")));
    filters
}

/// Whether eframe's storage file (`app.ron`, a map of keys to strings) holds a saved main window
/// state. An unreadable or malformed file counts as none, as it does for eframe.
fn saved_window(app_ron: &str) -> bool {
    ron::from_str::<std::collections::HashMap<String, String>>(app_ron).is_ok_and(|kv| kv.contains_key(WINDOW_KEY))
}

/// The window state from the last session is saved and will be restored (#2595).
fn restores_window() -> bool {
    eframe::storage_dir(APP_ID).and_then(|dir| std::fs::read_to_string(dir.join("app.ron")).ok()).is_some_and(|ron| saved_window(&ron))
}

/// On Linux and Windows the root viewport draws its own window controls.
const NDL_WINDOW_CHROME: bool = forja_ui_egui::ndl_window_chrome::POSSIBLE;

/// The main window: its size, title bar, placement and rendering needs. `restoring`: a window state
/// saved by the last session is restored instead of opening centred.
fn window_options(restoring: bool) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Forja")
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            .with_decorations(!NDL_WINDOW_CHROME)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_app_id(APP_ID),
        // The size, position and maximized state are kept between sessions (#2595); eframe keeps a
        // restored window on the monitors that are connected now.
        persist_window: true,
        // The first launch opens centred on its screen, not cascaded from the top-left corner
        // (#1129); later launches go back where the window was (eframe would centre over that).
        // Wayland compositors place windows themselves.
        centered: !restoring,
        // Forja installs its own capped font chain (`theme::install_fonts`); never run
        // system-font discovery as a hidden fallback.
        system_font_fallback: false,
        // A stencil buffer clips the contents of clipped layout viewports on the GPU.
        stencil_buffer: STENCIL_BITS,
        ..Default::default()
    }
}

const APP_ID: &str = "dev.danielmiguelt.Forja";

/// The key eframe saves the main window state under in its storage.
const WINDOW_KEY: &str = "window";

/// Stencil bits of the window's render pass (see `NativeOptions::stencil_buffer`).
const STENCIL_BITS: u8 = 8;

#[cfg(target_os = "macos")]
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/app-icon/forja-macos-512.png");
#[cfg(not(target_os = "macos"))]
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/app-icon/forja-256.png");

/// The loading banner's background: a photograph of the Eiffel Tower (1890s),
/// public domain; see `ATTRIBUTION.md`.
const SPLASH_BACKDROP_JPG: &[u8] = include_bytes!("../../../assets/splash/forja.jpg");
const SPLASH_CREDIT: &str = "Eiffel Tower, 1890s";

fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(APP_ICON_PNG).map_err(|e| log::warn!("app icon: {e}")).ok()
}

fn version_string() -> String {
    format!("forja {}", forja_engine::build_version())
}

/// Parse CLI options (`--control`, `--sample`, files, `--version`), install logging and I/O hooks, build the services and app, and run eframe.
fn main() -> eframe::Result {
    let started = std::time::Instant::now();
    // A copy of this program started to read or write a DWG file does only that.
    if let Some(code) = forja_io::dwg_worker::serve_if_asked() {
        std::process::exit(code);
    }
    // `forja --mcp`: an agent started this copy to reach the window that is open.
    if nodalia_assistant::live::wanted() {
        let code = nodalia_assistant::live::stdio("forja", "Forja").map_or_else(
            |e| {
                eprintln!("{e}");
                1
            },
            |()| 0,
        );
        std::process::exit(code);
    }
    forja_io::dwg_worker::use_own_worker();
    // First, so every start-up record is captured; see `logging`.
    let logger = logging::install();
    // `--help` and `--version` print to standard output and exit 0. A usage error (an unknown or
    // repeated flag, a missing or bad value, a bad FORJA_CONTROL_PORT) names the argument on
    // standard error and exits 2 before the window opens.
    let launch = launch_args::parse(launch_args::command(), std::env::args_os().skip(1)).unwrap_or_else(|e| e.exit());
    let vars = env::Env::read();
    let (control_port, sample, files) = (launch.control, launch.sample, launch.files);
    // A launch that only names files goes to the Forja already running, which opens them; macOS
    // hands Finder's files over as an Apple event instead of arguments. Automation runs
    // (`--control`, `--sample`) are apps of their own.
    let opener = match nodalia_open::Config::new(APP_ID).hand_over(control_port.is_none() && !sample).start(std::env::args_os().skip(1)) {
        nodalia_open::Launch::Forwarded => return Ok(()),
        nodalia_open::Launch::Run(opener) => opener,
    };
    // The log file lives under the settings directory; opened after the arguments, so `--version`
    // leaves no file behind. Records logged until now are written to it first.
    if let Some(logger) = logger {
        match vars.config_dir.as_ref().map(|d| logger.attach_dir(&d.join(logging::LOG_DIR))) {
            Some(Ok(path)) => log::info!("{} ({} {}), log file {}", version_string(), std::env::consts::OS, std::env::consts::ARCH, path.display()),
            Some(Err(e)) => log::warn!("no log file: {e}"),
            None => {
                logger.stderr_only();
                log::warn!("no log file: no settings directory (an empty FORJA_CONFIG_DIR turns it off)");
            }
        }
    }
    install_io();
    forja_engine::settings_dir::set(vars.config_dir.clone());
    if let Some(dir) = &vars.config_dir {
        forja_ui_egui::fault::install_report_hook(dir.join(forja_ui_egui::fault::REPORT_DIR));
    }
    if let Some(name) = &vars.font_alt {
        forja_engine::fonts::ttf::set_font_alt(name);
    }
    if let Some(list) = &vars.font_fallback {
        forja_engine::fonts::ttf::set_fallback_fonts(list);
    }
    let surface = forja_ui_egui::gpu::surface_config(vars.vsync, cfg!(all(unix, not(target_os = "macos"))));
    let mut options = eframe::NativeOptions {
        // The crosshair is drawn by the app: present without a queue on Linux/BSD, where X11
        // swapchains hold two frames back under vsync (`FORJA_VSYNC=1` restores vsync).
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration::default().with_surface_config(surface),
        ..window_options(restores_window())
    };
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    // Before eframe creates the wgpu instance: default Windows to DirectX 12 with FXC (see graphics.rs).
    #[cfg(target_os = "windows")]
    graphics::configure(&mut options, eframe::wgpu::Backends::from_env(), eframe::wgpu::Dx12Compiler::from_env());
    // Command previews (COPY, MOVE...) of large selections are tessellated by egui, whose index
    // buffer outgrew wgpu's default 256 MiB cap; the validation error is fatal. Ask for what the
    // adapter actually supports.
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup {
        let base = std::sync::Arc::clone(&create.device_descriptor);
        create.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut d = base(adapter);
            d.required_limits.max_buffer_size = d.required_limits.max_buffer_size.max(adapter.limits().max_buffer_size);
            d
        });
    }
    // winit has no file drag-and-drop on Wayland (only on X11), so dropping files from the file
    // manager showed a "no" cursor. Run through XWayland when it's there; FORJA_WAYLAND=1
    // keeps the native Wayland backend.
    // On a Nodalix session the window stays on Wayland instead: its top bar shows the menus of a
    // Wayland window (`linux_menu`), and FORJA_NO_NATIVE_MENU=1 brings XWayland back.
    #[cfg(target_os = "linux")]
    let global_menu_wanted = vars.no_native_menu != Switch::On && linux_menu::nodalix_session();
    #[cfg(not(target_os = "linux"))]
    let global_menu_wanted = false;
    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("DISPLAY").is_some() && vars.wayland != Switch::On && !global_menu_wanted {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    // macOS: Quit Forja (Cmd+Q), the Dock's Quit and logout end the app through AppKit's
    // terminate, which would skip the unsaved-changes prompt (#2157). winit turns each into a
    // close request for the window instead, so it asks first, as the close button does.
    #[cfg(target_os = "macos")]
    {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_close_requested_on_terminate(true);
        }));
    }
    // The loading banner: on by default, off in Preferences, and never in an automation run.
    let banner = control_port.is_none() && !sample && nodalia_splash::preference::enabled(vars.config_dir.as_deref());
    let stencil = eframe::egui_wgpu::depth_format_from_bits(0, STENCIL_BITS);
    eframe::run_native(
        "Forja",
        options,
        Box::new(move |cc| {
            // Light work only: the window must be on screen at once. What needs time is `prepare`,
            // which runs behind the banner, and `build`, which follows it on this thread.
            let ctx = cc.egui_ctx.clone();
            let profile = cc.storage.and_then(|s| s.get_string(forja_ui_egui::options::PROFILE_KEY));
            let prefs = cc.storage.and_then(|s| s.get_string(forja_ui_egui::PREFS_KEY));
            let autosave_prefs = cc.storage.and_then(|s| s.get_string(forja_ui_egui::autosave::PREFS_KEY));
            let render_state = cc.wgpu_render_state.clone();
            #[cfg(target_os = "macos")]
            let window = cc.winit_window().cloned();
            let faults = std::sync::Arc::<forja_ui_egui::gpu::GpuFaults>::default();
            let theme = prefs
                .as_deref()
                .and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
                .and_then(|v| v.get("theme").and_then(|t| t.as_str()).and_then(forja_ui_egui::theme::ThemePref::parse))
                .unwrap_or_default()
                .resolve(ctx.system_theme());
            let config_dir = vars.config_dir.clone();
            let vars_locale = vars.locale.clone();
            let saved_language = prefs
                .as_deref()
                .and_then(|p| serde_json::from_str::<serde_json::Value>(p).ok())
                .and_then(|v| v.get("interfaceLanguage").and_then(|t| t.as_str()).and_then(i18n::Preference::parse))
                .unwrap_or(i18n::Preference::Auto);
            let build_faults = std::sync::Arc::clone(&faults);
            let build_ctx = ctx.clone();
            let build_state = render_state.clone();
            let build = Box::new(move |prepared: Prepared| -> App {
                let mut app = CadApp::new(Session::empty(), services());
                app.gpu_faults = build_faults;
                // File dialogs are sheets on macOS: a modal loop inside the event handler crashes the
                // app when the dialog is resized (#1527).
                #[cfg(target_os = "macos")]
                if let Some(window) = window {
                    app.services.start_pick = Some(sheet::start_pick(window, build_ctx.clone()));
                }
                let (workspace, restored, workspace_error) = prepared.workspace;
                if let Some(ui) = restored {
                    app.ui = ui;
                }
                app.set_system_cursor_default(vars.system_cursor == Switch::On);
                if let Some(error) = &workspace_error {
                    eprintln!("Forja workspace: {error}");
                    app.set_status(error);
                }
                app.system_languages = vars.locale.clone().map(|s| vec![s]).unwrap_or_else(|| sys_locale::get_locales().collect());
                // The user profile (Options): drafting settings, selection sizes, drawing-area colours.
                if let Some(profile) = &profile {
                    app.load_profile(profile);
                }
                if let Some(prefs) = &prefs {
                    app.load_prefs(prefs);
                }
                if let Some(prefs) = &autosave_prefs {
                    forja_ui_egui::autosave::load_prefs(prefs);
                }
                // Autosave files (SAVEFILEPATH) default to `<settings dir>/autosave`.
                if let Some(dir) = &vars.config_dir {
                    app.enable_autosave(&dir.join("autosave"));
                    app.enable_update_check();
                    app.enable_assistant();
                    // Startup LISP (acad.lsp, acaddoc.lsp) is read from `<settings>/support`; the
                    // folder is made so it is there to put them in.
                    let support = dir.join("support");
                    if let Err(e) = std::fs::create_dir_all(&support) {
                        log::warn!("no LISP support folder {}: {e}", support.display());
                    }
                    app.session.set_lisp_support_dir(Some(support));
                }
                app.integrated_titlebar = cfg!(target_os = "macos");
                app.ndl_window_chrome = NDL_WINDOW_CHROME;
                if surface.present_mode == eframe::wgpu::PresentMode::AutoNoVsync {
                    app.frame_cap = Some(forja_ui_egui::gpu::FrameCap::new(240));
                }
                let (fonts_language, fonts) = prepared.fonts;
                app.adopt_fonts(&build_ctx, fonts_language, fonts);
                match (prepared.gpu, &build_state) {
                    (Some(target), Some(rs)) => app.adopt_gpu(target, rs.device.clone()),
                    (None, Some(rs)) => app.set_wgpu(rs, stencil),
                    _ => {}
                }
                if let Some(port) = control_port {
                    let rx = control_server::start(port, build_ctx.clone());
                    app = app.with_control(rx);
                }
                if sample {
                    let _ = app.run("ui.sample", serde_json::json!({}));
                }
                for f in &files {
                    app.open_path(f);
                }
                // Forja opens on the Start page; a new drawing only when Preferences ask for one.
                if app.session.docs.is_empty() && !app.ui.start_on_home {
                    // In the units the profile asks for (MEASUREINIT, restored above).
                    let metric = app.session.settings.measureinit;
                    app.session.new_drawing(metric);
                }
                let ctx = build_ctx.clone();
                opener.set_wake(move || ctx.request_repaint());
                let ctx = build_ctx.clone();
                let desktop_theme = desktop_theme::DesktopTheme::start(move || ctx.request_repaint());
                let ctx = build_ctx.clone();
                let system_animations = system_animations::SystemAnimations::start(move || ctx.request_repaint());
                App {
                    desktop_theme,
                    system_animations,
                    cad: app,
                    spacemouse: spacemouse::SpaceMouse::start(build_ctx.clone()),
                    workspace,
                    workspace_error,
                    opener,
                    #[cfg(target_os = "linux")]
                    global_menu: None,
                    #[cfg(target_os = "linux")]
                    global_menu_enabled: vars.no_native_menu != Switch::On,
                    #[cfg(target_os = "macos")]
                    native_menu: None,
                    #[cfg(target_os = "macos")]
                    menus_in_window: vars.no_native_menu == Switch::On,
                    #[cfg(target_os = "macos")]
                    movable: None,
                }
            });
            // The language the saved preferences ask for: the banner speaks it, and the fonts are built for it.
            let locales: Vec<String> = vars_locale.map(|l| vec![l]).unwrap_or_else(|| sys_locale::get_locales().collect());
            let language = saved_language.resolve(&locales);
            let language = if forja_ui_egui::theme::can_show(language) { language } else { "en" };
            let prepare = move |progress: &nodalia_splash::Progress| -> Prepared {
                progress.step(0.1, i18n::tr(language, "Reading the workspace"));
                let workspace = workspace::Workspace::load(config_dir.as_deref());
                progress.step(0.4, i18n::tr(language, "Preparing the drawing area"));
                let gpu = render_state.as_ref().map(|rs| forja_ui_egui::gpu::install(rs, &faults, stencil));
                progress.step(0.7, i18n::tr(language, "Loading fonts"));
                let fonts = (language, forja_ui_egui::theme::font_definitions(language));
                progress.step(0.95, i18n::tr(language, "Opening Forja"));
                Prepared { workspace, gpu, fonts }
            };
            Ok(Box::new(Boot::start(&ctx, banner, theme, language, prepare, build, started)))
        }),
    )
}

/// What `prepare` hands to `build`: the work that needs no window state.
struct Prepared {
    workspace: (workspace::Workspace, Option<forja_ui_egui::UiState>, Option<String>),
    /// The canvas pipelines, built ahead of time; `None` when there is no GPU to build them on.
    gpu: Option<forja_ui_egui::gpu::GpuTarget>,
    /// The interface fonts, built for the language the saved preferences ask for.
    fonts: (&'static str, egui::FontDefinitions),
}

/// Why the work behind the banner did not finish: the message of the panic that stopped it.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct PrepareFailed(String);

/// Forja while it starts: the loading banner over the window until `prepare` has run on its worker
/// thread, then the app itself. With the banner off, both run before the first frame instead.
// `Loading` lives for a fraction of a second and then becomes `Ready`; boxing it would only add a hop.
#[allow(clippy::large_enum_variant)]
enum Boot {
    Loading {
        splash: nodalia_splash::Splash,
        loader: nodalia_splash::Loader<Prepared>,
        /// The worker's answer, held until the banner has been up long enough to read.
        loaded: Option<Result<Prepared, PrepareFailed>>,
        build: Option<Box<dyn FnOnce(Prepared) -> App>>,
        failed: Option<String>,
        started: std::time::Instant,
    },
    Ready(Box<App>),
}

impl Boot {
    fn start(
        ctx: &egui::Context,
        banner: bool,
        theme: egui::Theme,
        language: &'static str,
        prepare: impl FnOnce(&nodalia_splash::Progress) -> Prepared + Send + 'static,
        build: Box<dyn FnOnce(Prepared) -> App>,
        started: std::time::Instant,
    ) -> Boot {
        if !banner {
            return Boot::Ready(Box::new(build(prepare(&nodalia_splash::Progress::detached()))));
        }
        // The banner already speaks in the suite's typeface; the full font chain follows with the app.
        forja_ui_egui::theme::install_banner_fonts(ctx);
        let p = forja_ui_egui::theme::ndl_palette_of(theme);
        let c = forja_ui_egui::theme::ndl_color;
        let colors = nodalia_splash::Colors::new(
            c(p.surface_window),
            c(p.surface_panel),
            c(p.text_primary),
            c(p.text_secondary),
            c(p.accent_default),
            c(p.control_track),
        );
        let mut splash = nodalia_splash::Splash::new("Forja", forja_engine::build_version(), colors).with_status(i18n::tr(language, "Starting"));
        if let Some(icon) = app_icon() {
            splash = splash.with_icon_rgba(icon.rgba, icon.width, icon.height);
        }
        match image::load_from_memory_with_format(SPLASH_BACKDROP_JPG, image::ImageFormat::Jpeg) {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                splash = splash.with_backdrop_rgba(rgba.into_raw(), w, h).with_credit(SPLASH_CREDIT);
            }
            Err(e) => log::warn!("loading banner picture: {e}"),
        }
        Boot::Loading { splash, loader: nodalia_splash::Loader::spawn(ctx, prepare), loaded: None, build: Some(build), failed: None, started }
    }

    /// Moves from the banner to the app once the worker has answered.
    fn advance(&mut self) {
        let Boot::Loading { splash, loader, loaded, build, failed, started } = self else { return };
        if loaded.is_none() {
            *loaded = loader.poll().map(|answer| answer.map_err(PrepareFailed));
        }
        if loaded.is_none() || !splash.visible_long_enough() {
            return;
        }
        let (Some(result), Some(build)) = (loaded.take(), build.take()) else { return };
        if let Some(at) = splash.first_paint() {
            log::info!(
                "loading banner: first frame {} ms after launch, gone after {} ms",
                at.duration_since(*started).as_millis(),
                started.elapsed().as_millis()
            );
        }
        match result {
            Ok(prepared) => *self = Boot::Ready(Box::new(build(prepared))),
            Err(why) => *failed = Some(why.to_string()),
        }
    }
}

impl eframe::App for Boot {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.advance();
        match self {
            Boot::Ready(app) => eframe::App::logic(&mut **app, ctx, frame),
            Boot::Loading { .. } => {}
        }
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Boot::Ready(app) = self {
            eframe::App::raw_input_hook(&mut **app, ctx, raw);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        match self {
            Boot::Ready(app) => eframe::App::ui(&mut **app, ui, frame),
            Boot::Loading { splash, loader, failed, .. } => {
                let progress = loader.progress();
                match failed {
                    Some(message) => {
                        let message = format!("Forja could not start: {message}");
                        progress.step(0.0, &message);
                        splash.ui(ui, &progress);
                    }
                    None => splash.ui(ui, &progress),
                }
            }
        }
    }
    fn on_exit(&mut self) {
        if let Boot::Ready(app) = self {
            eframe::App::on_exit(&mut **app);
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Boot::Ready(app) = self {
            eframe::App::save(&mut **app, storage);
        }
    }
    fn persist_egui_memory(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{filters_for_save, follow_desktop, saved_window, window_options};

    #[test]
    fn save_dialog_offers_dwg_with_the_drawing_format_first() {
        let first = |name: &str| filters_for_save(name)[0].1;
        assert_eq!(first("Waco Winnelson Floorplan.dwg"), "dwg");
        assert_eq!(first("FLOORPLAN.DWG"), "dwg");
        // New drawings and DXF files keep DXF first.
        assert_eq!(first("Drawing1.dxf"), "dxf");
        assert_eq!(first("Drawing1"), "dxf");
        assert_eq!(first("plan.pdf"), "pdf");
        assert_eq!(first("office.dwt"), "dwt");
        for name in ["a.dwg", "b.dxf", "c"] {
            let exts: Vec<_> = filters_for_save(name).iter().map(|(_, e)| *e).collect();
            assert!(exts.contains(&"dwg") && exts.contains(&"dxf"), "{name}");
        }
    }

    #[test]
    fn only_linux_disables_the_root_viewports_native_decorations() {
        assert_eq!(window_options(false).viewport.decorations, Some(!cfg!(target_os = "linux")));
    }

    /// #1129: the first launch opens centred, not cascaded from the top-left corner.
    #[test]
    fn the_first_launch_opens_centred() {
        let o = window_options(false);
        assert!(o.centered, "centred on launch");
        assert!(o.persist_window, "the window state is saved for the next launch");
    }

    /// #2595: a saved window state (size, position, maximized) is restored, not centred over.
    #[test]
    fn a_saved_window_reopens_where_it_was() {
        let o = window_options(true);
        assert!(!o.centered, "centring would move a restored window");
        assert!(o.persist_window);
    }

    /// Only a readable `app.ron` with a window entry counts as a saved window state.
    #[test]
    fn a_saved_window_is_read_from_app_ron() {
        assert!(saved_window(r#"{"forja.prefs": "{}", "window": "(maximized: true)"}"#));
        assert!(!saved_window(r#"{"forja.prefs": "{\"window\":1}"}"#), "a value mentioning it is not the key");
        assert!(!saved_window(""));
        assert!(!saved_window("{\"window\": "), "truncated");
        assert!(!saved_window("not ron at all"));
    }

    /// View ▸ Theme ▸ System on Linux: winit reports no theme, so the desktop's answer stands in;
    /// without one (or where winit answers and the desktop doesn't) the input is left alone.
    #[test]
    fn the_desktop_answers_for_the_system_theme() {
        let mut raw = egui::RawInput::default();
        follow_desktop(&mut raw, Some(egui::Theme::Light));
        assert_eq!(raw.system_theme, Some(egui::Theme::Light));
        let mut raw = egui::RawInput { system_theme: Some(egui::Theme::Dark), ..Default::default() };
        follow_desktop(&mut raw, None);
        assert_eq!(raw.system_theme, Some(egui::Theme::Dark));
        let mut raw = egui::RawInput::default();
        follow_desktop(&mut raw, None);
        assert_eq!(raw.system_theme, None);
    }
}
