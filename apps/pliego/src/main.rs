//! Pliego desktop app.
//!
//! Usage: `pliego [--control <port>] [--sample] [files…]`
//!
//! `--control <port>` (or `PLIEGO_CONTROL_PORT`) starts a localhost JSON-lines control server:
//! `{"id":1,"method":"ui.inspect","params":{}}` → `{"id":1,"ok":true,"result":…}`.
//! See `pliego_ui_egui::control` for the methods.
//!
//! The graphics backend (DirectX 12, Vulkan, Metal or OpenGL) and the adapter that draws the
//! window are chosen in `gpu`, with a fallback for a driver or adapter that fails at start-up;
//! `WGPU_BACKEND`, `WGPU_POWER_PREF` and `WGPU_ADAPTER_NAME` override them. Why the app stopped
//! is logged (`logging`), also when the window never opened.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod control_server;
mod gpu;
mod gpu_limits;
#[cfg(target_os = "linux")]
mod linux_menu;
mod logging;
#[cfg(target_os = "macos")]
mod native_menu;
mod open_requests;
#[cfg(target_os = "macos")]
mod pointer;
mod profile;
mod splash;
mod window_frame;

use pliego_engine::Session;
use pliego_ui_egui::{DesignApp, Services};

struct App {
    app: DesignApp,
    #[cfg(target_os = "macos")]
    menu: Option<native_menu::NativeMenu>,
    /// The desktop's global menu (Nodalix's top bar), once installed; `Some(None)` where there is none.
    #[cfg(target_os = "linux")]
    global_menu: Option<Option<linux_menu::GlobalMenu>>,
    /// The window's start: the adapter and backend chosen for it; see `gpu`.
    startup: std::sync::Arc<gpu::Startup>,
    /// Documents and quit requests from the file manager, the Dock and Open With.
    open_requests: nodalia_open::Inbox,
    /// The window's `movable` flag as last set; see `nodalia_window::title_bar`.
    #[cfg(target_os = "macos")]
    movable: Option<bool>,
    /// Frames begun so far.
    frames: u32,
    /// The device whose uncaptured errors are logged once the window is past its start-up frames
    /// (`gpu_limits::log_uncaptured_errors`). Until then wgpu's default handler panics, so a
    /// failing adapter still makes `gpu` start again on the next one.
    log_errors_after_startup: Option<eframe::wgpu::Device>,
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.startup.enter();
        // Queue/deadline work only. A hidden `run_logic` tick also reports pass index zero, so
        // startup counters and native-menu polling must not live here.
        self.app.logic(ctx);
        self.startup.leave();
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.app.raw_input_hook(ctx, raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.startup.enter();
        // `App::ui` is the only signal that a real layout pass ran. A discarded multipass first
        // pass reports index 0 once, so these once-per-frame counters/menu polls still run once.
        if ui.ctx().current_pass_index() == 0 {
            if let Some(note) = self.startup.take_notice() {
                self.app.status(note);
            }
            // The third UI callback: two frames went through `ui`, so the first was presented and
            // the driver survived it (a fault at the first present is what `gpu` falls back for).
            if self.frames == 2 {
                self.startup.presented();
            }
            self.frames = self.frames.saturating_add(1);
            if u64::from(self.frames) >= gpu::STARTUP_FRAMES
                && let Some(device) = self.log_errors_after_startup.take()
            {
                gpu_limits::log_uncaptured_errors(&device);
            }
            #[cfg(target_os = "macos")]
            {
                if self.menu.is_none() && std::env::var_os("PLIEGO_NO_NATIVE_MENU").is_none() {
                    self.menu = Some(native_menu::NativeMenu::install(&mut self.app, ui.ctx()));
                }
                if let Some(m) = &mut self.menu {
                    m.poll(&mut self.app, ui.ctx());
                }
            }
            #[cfg(target_os = "linux")]
            {
                let ctx = ui.ctx().clone();
                let app = &self.app;
                if let Some(m) = self.global_menu.get_or_insert_with(|| linux_menu::install(app, &ctx)) {
                    m.poll(&mut self.app, &ctx);
                }
            }
        }
        // Noted for a start again after a graphics failure, which reopens them (`gpu::restart`).
        self.startup.opening(open_requests::poll(&self.open_requests, &mut self.app, ui.ctx()));
        self.app.ui(ui);
        self.startup.leave();
        #[cfg(target_os = "macos")]
        if self.app.take_ime_discard() {
            discard_marked_text();
        }
        #[cfg(target_os = "macos")]
        nodalia_window::title_bar::sync_movable(ui.ctx(), &mut self.movable);
        // After the frame, never inside it: the dialog answers on a later frame. On macOS Save and
        // message boxes are sheets on this window.
        self.app.show_file_dialogs(Some(&*frame));
    }
    fn on_exit(&mut self) {
        // A normal exit before the third frame is not a crash.
        self.startup.presented();
        if let Err(e) = preserve_documents_on_exit(&mut self.app) {
            log::error!("Couldn't preserve documents on exit: {e}");
            eprintln!("pliego: couldn't preserve documents on exit: {e}");
        }
        save_prefs(&self.app);
    }
}

/// Tell the macOS input method to drop its composition (the Type tool kept the marked text as
/// typed). winit's IME toggle only clears its own copy, so the IME would type it again.
#[cfg(target_os = "macos")]
fn discard_marked_text() {
    if let Some(mtm) = objc2::MainThreadMarker::new()
        && let Some(ic) = objc2_app_kit::NSTextInputContext::currentInputContext(mtm)
    {
        ic.discardMarkedText();
    }
}

/// Orderly OS termination can bypass egui's cancelable close event. Finish only a complete,
/// current quit plan; otherwise preserve every live document, including edits after the timer.
fn preserve_documents_on_exit(app: &mut DesignApp) -> Result<(), String> {
    app.finish_confirmed_quit()?;
    if app.session.documents().is_empty() {
        return Ok(());
    }
    if app.session.recovery_dir.is_none() {
        return if app.session.documents().iter().any(|d| d.is_dirty()) {
            Err("Recovery is unavailable; unsaved documents could not be preserved on exit".into())
        } else {
            Ok(())
        };
    }
    // Also discard stale recovery for clean documents (for example, Undo back to the saved
    // state after the last timer tick). Never choose a fallback recovery path here.
    app.run("file.recovery.save", serde_json::json!({})).map(|_| ())
}

/// `PLIEGO_NO_PREFS`: read and write nothing in the settings directory (tests, demos).
fn no_prefs() -> bool {
    std::env::var_os("PLIEGO_NO_PREFS").is_some()
}

fn prefs_path() -> Option<std::path::PathBuf> {
    profile::config_dir().map(|b| b.join("ui.json"))
}

/// Set when `ui.json` could not be read in full and no copy of it could be kept: the file is
/// then left as it is rather than overwritten.
static KEEP_UI_PREFS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Copy an unreadable (or partly unreadable) `ui.json` beside it, as `ui.unreadable.json` or the
/// first free `ui.unreadable-N.json`, before the next save replaces it. A newer Pliego may
/// have written it.
fn keep_unreadable_prefs(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write as _;
    for n in 1..100u32 {
        let name = if n == 1 { "ui.unreadable.json".to_string() } else { format!("ui.unreadable-{n}.json") };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(path.with_file_name(name)) {
            Ok(mut file) => {
                if file.write_all(bytes).is_ok() {
                    return;
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    KEEP_UI_PREFS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether Pliego draws the window's own frame. Always on Windows, with Windows-style buttons in
/// the app bar; with Nodalia's round window controls on Linux and the BSDs, unless Preferences › Interface › Use the Desktop's Title Bar is on (read from the
/// saved preferences before the window opens) or `PLIEGO_TITLEBAR=system` asks for the desktop's.
/// macOS always keeps its native window controls.
fn draws_own_frame() -> bool {
    if nodalia_caption::WANTED {
        return true;
    }
    if cfg!(target_os = "macos") {
        return false;
    }
    match std::env::var("PLIEGO_TITLEBAR").ok().as_deref() {
        Some("system" | "desktop") => return false,
        Some("app") => return true,
        _ => {}
    }
    if no_prefs() {
        return true;
    }
    let saved = prefs_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| pliego_ui_egui::UiState::read_preferences(&b).ok());
    !saved.is_some_and(|read| read.ui.system_title_bar)
}

/// The UI state kept by the last run, for what the window needs before the app is there.
fn saved_ui() -> Option<pliego_ui_egui::UiState> {
    if no_prefs() {
        return None;
    }
    let bytes = prefs_path().and_then(|p| std::fs::read(p).ok())?;
    pliego_ui_egui::UiState::read_preferences(&bytes).ok().map(|read| read.ui)
}

fn load_prefs(app: &mut DesignApp) {
    if no_prefs() {
        return;
    }
    if let Some(p) = prefs_path()
        && let Ok(bytes) = std::fs::read(&p)
    {
        match pliego_ui_egui::UiState::read_preferences(&bytes) {
            Ok(read) => {
                app.ui = read.ui;
                if !read.intact {
                    keep_unreadable_prefs(&p, &bytes);
                }
            }
            Err(_) => keep_unreadable_prefs(&p, &bytes),
        }
        app.sync_keymap();
    }
    // Engine preferences (Preferences dialog, favourites…) live beside the UI state.
    if let Some(p) = prefs_path().map(|p| p.with_file_name("prefs.json"))
        && let Ok(bytes) = std::fs::read(&p)
        && let Ok(prefs) = serde_json::from_slice::<pliego_engine::Prefs>(&bytes)
    {
        app.session.prefs = prefs;
    }
}

fn save_prefs(app: &DesignApp) {
    if no_prefs() {
        return;
    }
    if let Some(p) = prefs_path() {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
        if !KEEP_UI_PREFS.load(std::sync::atomic::Ordering::Relaxed)
            && let Ok(bytes) = serde_json::to_vec_pretty(&app.ui)
        {
            let _ = std::fs::write(&p, bytes);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&app.session.prefs) {
            let _ = std::fs::write(p.with_file_name("prefs.json"), bytes);
        }
    }
}

fn services() -> Services {
    Services {
        read: Some(Box::new(|p: &str| std::fs::read(p).map_err(|e| e.to_string()))),
        write: Some(Box::new(|p: &str, b: &[u8]| pliego_engine::atomic::write_atomic(std::path::Path::new(p), b).map_err(|e| e.to_string()))),
        clipboard_text: Some(Box::new(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok())),
        #[cfg(target_os = "macos")]
        pointer: Some(Box::new(pointer::screen_position)),
        ..Default::default()
    }
}

/// Desktop app ID: the Linux `.desktop` file name and hicolor icon name (Wayland matches windows by it).
const APP_ID: &str = "dev.danielmiguelt.Pliego";

/// The window, Dock, taskbar and Alt-Tab icon. macOS gets Apple's icon grid (transparent margin);
/// elsewhere the full tile. Regenerate with `packaging/icons.sh`.
fn app_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/pliego-macos-512.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/dev.danielmiguelt.Pliego.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("app icon: {e}")).ok()
}

/// The control port from `--control <port>` or `PLIEGO_CONTROL_PORT` (`source`); a value that
/// is not a port is logged and ignored instead of silently starting no control channel.
fn control_port_from(source: &str, value: Option<String>) -> Option<u16> {
    let value = value?;
    let port = value.trim().parse().ok();
    if port.is_none() {
        log::warn!("{source}: {value:?} is not a port number; the control channel is off");
    }
    port
}

/// `pliego --mcp` answers the person's own agents over stdio, through the open window.
fn agent_pipe() -> Option<std::process::ExitCode> {
    if !nodalia_assistant::live::wanted() {
        return None;
    }
    Some(match nodalia_assistant::live::stdio("pliego", "Pliego") {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pliego: {e}");
            std::process::ExitCode::FAILURE
        }
    })
}

fn main() -> std::process::ExitCode {
    // Before anything is read or started: stdout carries only the protocol.
    if let Some(code) = agent_pipe() {
        return code;
    }
    // First, so every start-up record (and the engine's panic hook, installed with the first
    // Session) is captured; see `logging`.
    let logger = logging::install();
    let mut control_port = control_port_from("PLIEGO_CONTROL_PORT", std::env::var("PLIEGO_CONTROL_PORT").ok());
    let mut files = Vec::new();
    let mut sample = false;
    let mut skip = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--control" => control_port = control_port_from("--control", args.next()),
            "--sample" => sample = true,
            "--version" => {
                println!("pliego {}", env!("CARGO_PKG_VERSION"));
                return std::process::ExitCode::SUCCESS;
            }
            _ => match gpu::skip_arg(&a) {
                Some(list) => skip = list,
                None => files.push(a),
            },
        }
    }
    // Registered before the event loop starts, so it catches the Finder event that launched the app
    // as well as later ones, and on Linux and Windows hands a launch that only names files to the
    // Pliego already running (before any log or recovery state is touched). An automation run
    // (`--control`) keeps a window of its own. Lives until the event loop returns; the app
    // shares it.
    let opener = match nodalia_open::Config::new("dev.danielmiguelt.Pliego")
        .hand_over(control_port.is_none())
        .handle_quit(true)
        .start(std::env::args_os().skip(1))
    {
        nodalia_open::Launch::Forwarded => return std::process::ExitCode::SUCCESS,
        nodalia_open::Launch::Run(opener) => opener,
    };
    let opener = std::rc::Rc::new(opener);
    let requests = opener.clone();
    // A portable.txt whose PliegoData folder cannot be written: the platform folders are used
    // instead (see `profile`), and the user is told, in the log and in the status bar.
    let portable_note = profile::unwritable_portable_dir().map(|dir| {
        log::warn!("portable mode is off: {} cannot be written; settings and recovery use the usual folders", dir.display());
        format!("Portable mode is off: {} cannot be written, so settings are kept in the usual place.", dir.display())
    });
    // The log file lives under the settings directory; opened after the arguments, so `--version`
    // leaves no file behind. Records logged until now are written to it first.
    if let (Some(logger), Some(dir)) = (logger, profile::config_dir()) {
        match logger.attach_dir(&dir.join("logs")) {
            Ok(path) => log::info!("Pliego {}, log file {}", env!("CARGO_PKG_VERSION"), path.display()),
            // Standard error only by now (`attach_dir` gave up on the file); unlike `eprintln!`, never panics.
            Err(e) => log::warn!("no log file: {e}"),
        }
    }
    let own_frame = draws_own_frame();
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pliego")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 560.0])
            .with_decorations(!own_frame)
            .with_drag_and_drop(true)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        // Pliego's own FontDb supplies script-specific system fallbacks; egui's system-font
        // provider would put its discovery ahead of that order and change line metrics.
        system_font_fallback: false,
        ..Default::default()
    };
    options.viewport = options.viewport.with_app_id(APP_ID);
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    // The adapter's largest texture side and buffer instead of eframe's 8192 and wgpu's 256 MiB, so a
    // window across several monitors keeps its surface and a large frame its vertex buffer (see `gpu_limits`).
    gpu_limits::request_adapter_sizes(&mut options);
    // The graphics backend, decided before the window exists: a driver that faults takes the
    // process down before any Rust code can catch it (see `gpu::backend`).
    let fallback = gpu::backend::Fallback::begin(
        if no_prefs() { None } else { profile::config_dir().map(|d| d.join(gpu::backend::FILE)) },
        env!("CARGO_PKG_VERSION"),
        &gpu::backend::skipped_backends(&skip),
    );
    let instance_backends = fallback.as_ref().map(gpu::backend::Fallback::backends);
    let startup = std::sync::Arc::new(gpu::Startup::new(fallback, skip.clone()));
    // The adapter: the GPU that drives the (primary) display unless `WGPU_POWER_PREF` chooses a
    // kind; a GPU without a monitor reset its driver and took every monitor down. Logged first:
    // the first question in every black-window report.
    let power_env = eframe::wgpu::PowerPreference::from_env();
    let power = gpu::power_preference(power_env);
    let displays = gpu::preferred_displays(power_env);
    let chosen_gpu = !gpu::automatic(power_env);
    if chosen_gpu {
        log::info!("graphics processor chosen by WGPU_POWER_PREF ({power:?}): which GPU drives the display isn't considered");
    } else {
        let listed: Vec<String> = displays.iter().map(ToString::to_string).collect();
        log::info!("display GPUs (PCI vendor:device): {}", if listed.is_empty() { "unknown".to_string() } else { listed.join(", ") });
    }
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup {
        if let Some(backends) = instance_backends {
            create.instance_descriptor.backends = backends;
        }
        create.instance_descriptor.flags = gpu::instance_flags();
        // Only adapters that can show the window, in the order `gpu` gives.
        create.native_adapter_selector = Some(gpu::selector(power, displays, startup.clone()));
    }
    gpu::watch_panics();
    gpu::watch_first_frame(startup.clone());
    // winit has no file drag-and-drop on Wayland (only on X11), so dropping images from the file
    // manager showed a "no" cursor. Run through XWayland when it's there; PLIEGO_WAYLAND=1
    // keeps the native Wayland backend.
    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("PLIEGO_WAYLAND").is_none() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    // AppKit Dock Quit otherwise terminates before egui can cancel the close. Route it through
    // ordinary CloseRequested events, preserving the same transactional Save/Don't Save flow.
    #[cfg(target_os = "macos")]
    {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_close_requested_on_terminate(true);
        }));
    }
    let created = startup.clone();
    // A panic that ends the window (egui-wgpu's own) is caught here: never a crash.
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eframe::run_native(
            "Pliego",
            options,
            Box::new(move |cc| {
                // Number fields and sliders follow the system's decimal mark.
                cc.egui_ctx.options_mut(|o| o.decimal_separator = nodalia_region::system().decimal);
                let mut restarted = None;
                let mut device = None;
                if let Some(rs) = &cc.wgpu_render_state {
                    device = Some(rs.device.clone());
                    // What a bug report needs to know about the graphics driver.
                    let info = rs.adapter.get_info();
                    log::info!(
                        "graphics: {} on {:?} ({:?}; driver {} {}; power preference {power:?})",
                        info.name,
                        info.backend,
                        info.device_type,
                        info.driver,
                        info.driver_info
                    );
                    let limits = rs.device.limits();
                    log::info!(
                        "graphics: largest texture side {}, largest buffer {} MiB",
                        limits.max_texture_dimension_2d,
                        limits.max_buffer_size >> 20
                    );
                    created.started_with(info.backend);
                    created.created(&cc.egui_ctx);
                    if !skip.is_empty() {
                        // A processor chosen by `WGPU_POWER_PREF` can be the one that can't show the window.
                        let hint = if chosen_gpu { " (without WGPU_POWER_PREF it uses the one that drives your display)" } else { "" };
                        restarted = Some(format!(
                            "The graphics processor tried first couldn't show the window, so Pliego started again on {} ({:?}, {:?}){hint}.",
                            info.name.trim(),
                            info.backend,
                            info.device_type
                        ));
                    }
                }
                let window_frame = window_frame::service(cc, own_frame);
                // An agent's run (`--control`) gets the app at once.
                let banner = if control_port.is_none() { splash::banner() } else { None };
                // The banner's own first frame is what the watchdog waits for.
                if banner.is_some() {
                    created.ready();
                }
                let load = move |ctx: &egui::Context, ()| {
                    let mut session = Session::new();
                    // Crash recovery: reopen what a previous run left unsaved, then keep it current.
                    session.recovery_dir = profile::recovery_dir();
                    let recovered = session.execute("file.recovery.open", &serde_json::json!({})).ok();
                    let mut app = DesignApp::new(session, services());
                    app.set_startup_update_check(true);
                    app.enable_assistant();
                    if let Some(line) = restarted.or_else(|| created.status_line()) {
                        app.status(line);
                    }
                    // Recovered documents matter more than the graphics note; both are in the log.
                    if let Some(n) = recovered.as_ref().and_then(|r| r["opened"].as_array()).map(Vec::len).filter(|n| *n > 0) {
                        app.status(format!("Recovered {n} unsaved document{} from the last session.", if n == 1 { "" } else { "s" }));
                    }
                    load_prefs(&mut app);
                    app.ui.follow_system_language(pliego_ui_egui::i18n::system_language());
                    // After `load_prefs`, which replaces the UI state and with it the status line.
                    if let Some(note) = portable_note {
                        app.status(note);
                    }
                    app.integrated_titlebar = cfg!(target_os = "macos");
                    app.custom_titlebar = own_frame;
                    // The custom title bar's undecorated window must stay borderless, or its caption
                    // and border offset the content and the pointer on some Windows systems (#1295).
                    app.services.window_frame = window_frame;
                    if let Some(port) = control_port {
                        let rx = control_server::start(port, ctx.clone());
                        app = app.with_control(rx);
                    }
                    if sample {
                        let _ = app.run("file.newSample", serde_json::json!({}));
                    }
                    for f in files {
                        if let Err(e) = app.open_file("file.open", serde_json::json!({"path": f})) {
                            log::warn!("{f}: {e}");
                        }
                    }
                    // The first frame is due from now (`gpu::watch_first_frame`).
                    created.ready();
                    App {
                        app,
                        #[cfg(target_os = "macos")]
                        menu: None,
                        #[cfg(target_os = "linux")]
                        global_menu: None,
                        startup: created,
                        open_requests: {
                            let ctx = ctx.clone();
                            opener.set_wake(move || ctx.request_repaint());
                            opener.inbox()
                        },
                        #[cfg(target_os = "macos")]
                        movable: None,
                        frames: 0,
                        log_errors_after_startup: device,
                    }
                };
                Ok(Box::new(nodalia_splash::Boot::start(&cc.egui_ctx, banner, |_| (), load)))
            }),
        )
    }))
    .map_err(|payload| pliego_engine::guard::panic_message(payload.as_ref()));
    // The window's end, or a graphics failure that starts the app again. A failure is logged:
    // standard error and the log file, since a Windows start has no console to show it.
    // Documents that arrived after the last frame, for a start again to open too.
    startup.opening(open_requests::queued(&requests.inbox()));
    match gpu::finish(run, &startup) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            log::error!("Pliego stopped: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_unreadable_ui_json_is_kept_beside_it() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("pliego-ui-prefs-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("ui.json");
        super::keep_unreadable_prefs(&path, b"{\"docking\": {\"root\": {\"FutureLayout\": {}}}}");
        super::keep_unreadable_prefs(&path, b"not json");
        let first = std::fs::read(dir.join("ui.unreadable.json")).unwrap();
        let second = std::fs::read(dir.join("ui.unreadable-2.json")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(first.starts_with(b"{\"docking\""), "the first copy is not replaced");
        assert_eq!(second, b"not json");
        assert!(!super::KEEP_UI_PREFS.load(std::sync::atomic::Ordering::Relaxed), "ui.json can be saved once a copy is kept");
    }

    #[test]
    fn control_port_values_that_are_not_ports_are_ignored() {
        assert_eq!(super::control_port_from("--control", Some("7979".into())), Some(7979));
        assert_eq!(super::control_port_from("--control", Some(" 7979 ".into())), Some(7979));
        assert_eq!(super::control_port_from("--control", None), None);
        for bad in ["", "abc", "-1", "65536", "99999999999999999999"] {
            assert_eq!(super::control_port_from("--control", Some(bad.into())), None, "{bad:?}");
        }
    }
}

#[cfg(all(test, unix))]
mod atomic_writer_tests {
    #[test]
    fn desktop_write_preserves_an_existing_reader_and_private_symlink_target() {
        use std::io::Read;
        use std::os::unix::fs::{PermissionsExt, symlink};
        struct Fixture(std::path::PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("pliego-desktop-atomic-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let fixture = Fixture(dir);
        let target = fixture.0.join(format!("{}.png", "a".repeat(243)));
        let old = b"previous private export";
        std::fs::write(&target, old).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        let alias = fixture.0.join("linked.png");
        symlink(target.file_name().unwrap(), &alias).unwrap();
        let mut reader = std::fs::File::open(&target).unwrap();
        let mut write = super::services().write.unwrap();
        write(alias.to_str().unwrap(), b"complete new export").unwrap();
        let mut observed = Vec::new();
        reader.read_to_end(&mut observed).unwrap();
        assert!(observed == old, "desktop export changed bytes under an existing reader");
        assert_eq!(std::fs::read(&target).unwrap(), b"complete new export");
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::fs::symlink_metadata(alias).unwrap().file_type().is_symlink());
    }
}

#[cfg(test)]
mod exit_recovery_tests {
    use super::*;
    use serde_json::json;

    fn dirty_app(label: &str) -> (DesignApp, std::path::PathBuf) {
        let mut app = DesignApp::new(Session::new(), Services::default());
        app.run("file.new", json!({})).unwrap();
        app.run("frame.create", json!({"rect": [20, 20, 120, 120]})).unwrap();
        let uid = app.session.active().unwrap().uid;
        let dir = std::env::temp_dir().join(format!("pliego-exit-{label}-{}-{uid}", std::process::id()));
        assert!(!dir.exists());
        app.session.recovery_dir = Some(dir.clone());
        (app, dir)
    }

    fn close_frame(app: &mut DesignApp, ctx: &egui::Context, close: bool) {
        let mut raw = egui::RawInput::default();
        if close {
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }
        let mut out = ctx.run_ui(raw, |ui| app.logic(ui.ctx()));
        out.textures_delta.clear();
    }

    #[test]
    fn exit_recovery_preserves_latest_dirty_document_without_mutating_it() {
        let (mut app, dir) = dirty_app("latest");
        app.run("file.recovery.save", json!({})).unwrap();
        app.run("frame.create", json!({"rect": [200, 200, 300, 300]})).unwrap();
        let d = app.session.active().unwrap();
        let (uid, revision, saved_revision, doc, selection, undo, redo) =
            (d.uid, d.revision, d.saved_revision, d.doc.clone(), d.selection.items.clone(), d.history.undo.len(), d.history.redo.len());
        preserve_documents_on_exit(&mut app).unwrap();
        let current = app.session.active().unwrap();
        assert_eq!(
            (current.uid, current.revision, current.saved_revision, &current.selection.items, current.history.undo.len(), current.history.redo.len()),
            (uid, revision, saved_revision, &selection, undo, redo)
        );
        assert!(std::sync::Arc::ptr_eq(&current.doc, &doc));
        assert!(current.is_dirty());
        let recovered = pliego_engine::cmd::from_bytes(&std::fs::read(dir.join(format!("{uid}.pliego"))).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&recovered).unwrap(), serde_json::to_value(doc.as_ref()).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exit_recovery_removes_stale_data_after_undo_to_saved_state() {
        let (mut app, dir) = dirty_app("clean");
        let uid = app.session.active().unwrap().uid;
        app.run("file.recovery.save", json!({})).unwrap();
        let entry = dir.join(format!("{uid}.pliego"));
        assert!(entry.exists());
        app.run("edit.undo", json!({})).unwrap();
        assert!(!app.session.active().unwrap().is_dirty());
        let doc = app.session.active().unwrap().doc.clone();
        preserve_documents_on_exit(&mut app).unwrap();
        assert!(!entry.exists(), "clean exit must not resurrect the pre-Undo edits");
        assert!(std::sync::Arc::ptr_eq(&app.session.active().unwrap().doc, &doc));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exit_recovery_reports_unavailable_or_failed_storage_without_changing_documents() {
        let (mut app, dir) = dirty_app("failure");
        let doc = app.session.active().unwrap().doc.clone();
        app.session.recovery_dir = None;
        assert!(preserve_documents_on_exit(&mut app).unwrap_err().contains("unavailable"));
        std::fs::create_dir(&dir).unwrap();
        let blocked = dir.join("not-a-directory");
        std::fs::write(&blocked, b"preserve this file").unwrap();
        app.session.recovery_dir = Some(blocked.clone());
        assert!(preserve_documents_on_exit(&mut app).is_err());
        assert_eq!(std::fs::read(&blocked).unwrap(), b"preserve this file");
        assert!(std::sync::Arc::ptr_eq(&app.session.active().unwrap().doc, &doc));
        assert!(app.session.active().unwrap().is_dirty());
        assert_eq!(app.session.documents().len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exit_recovery_respects_complete_incomplete_stale_and_new_document_quit_plans() {
        for case in ["complete", "incomplete", "stale", "new"] {
            let (mut app, dir) = dirty_app(case);
            if case == "incomplete" {
                app.run("file.new", json!({})).unwrap();
                app.run("frame.create", json!({"rect": [20, 20, 120, 120]})).unwrap();
            }
            app.run("file.recovery.save", json!({})).unwrap();
            let first_uid = app.session.documents()[0].uid;
            let ctx = egui::Context::default();
            close_frame(&mut app, &ctx, true);
            app.ui.dialog.as_mut().unwrap().fields.insert("discard".into(), json!(true));
            pliego_ui_egui::dialogs::confirm(&mut app).unwrap();
            close_frame(&mut app, &ctx, false);
            if case == "stale" {
                app.run("frame.create", json!({"rect": [200, 200, 300, 300]})).unwrap();
            } else if case == "new" {
                app.run("file.new", json!({})).unwrap();
                app.run("frame.create", json!({"rect": [20, 20, 120, 120]})).unwrap();
            }
            let active = app.session.active().unwrap().uid;
            let before: Vec<_> = app
                .session
                .documents()
                .iter()
                .map(|d| (d.uid, d.revision, d.doc.clone(), d.selection.items.clone(), d.history.undo.len(), d.history.redo.len()))
                .collect();
            preserve_documents_on_exit(&mut app).unwrap();
            if case == "complete" {
                assert!(app.session.documents().is_empty());
                assert!(!dir.join(format!("{first_uid}.pliego")).exists(), "accepted Don't Save must not be recovered");
            } else {
                assert_eq!(app.session.documents().len(), before.len(), "{case}");
                assert_eq!(app.session.active().unwrap().uid, active, "{case}");
                for (d, (uid, revision, doc, selection, undo, redo)) in app.session.documents().iter().zip(before) {
                    assert_eq!(
                        (d.uid, d.revision, &d.selection.items, d.history.undo.len(), d.history.redo.len()),
                        (uid, revision, &selection, undo, redo),
                        "{case}"
                    );
                    assert!(std::sync::Arc::ptr_eq(&d.doc, &doc), "{case}");
                    let recovered = pliego_engine::cmd::from_bytes(&std::fs::read(dir.join(format!("{uid}.pliego"))).unwrap()).unwrap();
                    assert_eq!(serde_json::to_value(&recovered).unwrap(), serde_json::to_value(doc.as_ref()).unwrap(), "{case}");
                }
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
