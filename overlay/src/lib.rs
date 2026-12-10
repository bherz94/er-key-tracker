//! In-game key item tracker for the Elden Ring randomizer.
//!
//! Install: copy `er_key_tracker.dll` into `<randomizer>/dll/` and add it to
//! `external_dlls` in the Mod Engine 2 config, next to RandomizerCrashFix.dll.

mod game;
mod icons;
mod popout;
mod settings;
mod ui;

use er_tracker_core::{Seed, Snapshot, View};
use game::{DebugFile, Game, Source};
use hudhook::hooks::dx12::ImguiDx12Hooks;
use hudhook::imgui::{Context, Key, Ui};
use hudhook::{ImguiRenderLoop, MessageFilter, RenderContext};
use settings::{Mode, Settings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const POLL_EVERY: Duration = Duration::from_millis(300);

struct Tracker {
    dll_dir: PathBuf,
    settings_path: PathBuf,
    settings: Settings,

    loading: Option<Mutex<Receiver<anyhow::Result<Seed>>>>,
    seed: Option<Arc<Seed>>,
    error: Option<String>,

    source: Box<dyn Source>,
    snapshot: Option<Snapshot>,
    last_poll: Instant,
    view: Option<View>,
    /// Key item counts last time, to spot pickups.
    last_owned: HashMap<&'static str, u32>,
    toasts: Vec<ui::Toast>,

    interact: Arc<AtomicBool>,
    show_settings: bool,
    icons: icons::Icons,
    popout: Option<popout::Popout>,
    /// Key items picked up this session, oldest first (for the pop-out).
    history: Vec<popout::Found>,
    /// Frames left to force windows back to their default positions.
    reset_layout: u8,
}

impl Tracker {
    fn new() -> Tracker {
        let dll_dir = dll_dir();
        let settings_path = dll_dir.join("er_key_tracker.toml");
        let settings = Settings::load(&settings_path);
        if !settings_path.exists() {
            settings.save(&settings_path);
        }

        let debug = DebugFile::new(dll_dir.join("er_key_tracker_debug.txt"));
        let source: Box<dyn Source> = if debug.exists() { Box::new(debug) } else { Box::new(Game::new()) };

        let dll_dir_for_icons = dll_dir.clone();
        let randomizer_exe = settings.randomizer_dir(&dll_dir).join("EldenRingRandomizer.exe");
        let mut t = Tracker {
            dll_dir,
            settings_path,
            settings,
            loading: None,
            seed: None,
            error: None,
            source,
            snapshot: None,
            last_poll: Instant::now() - POLL_EVERY,
            view: None,
            last_owned: HashMap::new(),
            toasts: Vec::new(),
            interact: Arc::new(AtomicBool::new(false)),
            show_settings: false,
            icons: icons::Icons::start(
                dll_dir_for_icons.join("er_key_tracker_icons"),
                game_dir(),
                randomizer_exe,
            ),
            reset_layout: 0,
            popout: None,
            history: Vec::new(),
        };
        if t.settings.popout {
            t.popout = Some(popout::Popout::start(t.settings.popout_port, t.dll_dir.join("er_key_tracker_icons")));
        }
        t.start_loading();
        t
    }

    /// Parsing the randomizer files takes a moment, so it happens off the render thread.
    fn start_loading(&mut self) {
        let dir = self.settings.randomizer_dir(&self.dll_dir);
        let log = Some(self.settings.spoiler_log.trim().to_string()).filter(|s| !s.is_empty()).map(PathBuf::from);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Seed::load(&dir, log.as_deref()));
        });
        self.loading = Some(Mutex::new(rx));
        self.seed = None;
        self.view = None;
    }

    fn update(&mut self) {
        let loaded = self.loading.as_ref().and_then(|m| m.lock().ok().and_then(|rx| rx.try_recv().ok()));
        if let Some(res) = loaded {
            self.loading = None;
            match res {
                Ok(seed) => {
                    self.seed = Some(Arc::new(seed));
                    self.error = None;
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        }
        let Some(seed) = self.seed.clone() else { return };
        if self.last_poll.elapsed() < POLL_EVERY {
            return;
        }
        self.last_poll = Instant::now();
        let snap = self.source.poll(&seed);
        let changed = match (&snap, &self.snapshot) {
            (Some(a), Some(b)) => a.goods != b.goods || a.checked != b.checked || a.map != b.map,
            (None, None) => false,
            _ => true,
        };
        if changed || self.view.is_none() {
            self.snapshot = snap;
            self.refresh_view(&seed);
        }
    }

    fn refresh_view(&mut self, seed: &Seed) {
        let snap = self.snapshot.clone().unwrap_or_default();
        let old_gates: Vec<(&'static str, bool)> =
            self.view.as_ref().map(|v| v.gates.iter().map(|g| (g.label, g.open)).collect()).unwrap_or_default();
        let view = seed.view(&snap, self.settings.spoilers.level());

        let owned: HashMap<&'static str, u32> = view.keys.iter().map(|k| (k.def.config, k.owned)).collect();
        // No toasts for the first snapshot: that's loading a save, not picking things up.
        if !self.last_owned.is_empty() {
            let opened: Vec<&str> = view
                .gates
                .iter()
                .filter(|g| g.open && old_gates.iter().any(|(l, o)| *l == g.label && !*o))
                .map(|g| g.label)
                .collect();
            for k in &view.keys {
                if k.owned > self.last_owned.get(k.def.config).copied().unwrap_or(0) {
                    let sub = if !opened.is_empty() {
                        format!("{} is now open", opened.join(", "))
                    } else if k.copies > 1 {
                        format!("{} of {}", k.owned, k.copies)
                    } else {
                        String::new()
                    };
                    self.history.push(popout::Found {
                        config: k.def.config,
                        name: k.def.name.to_string(),
                        region: view.current_region.clone(),
                        at: std::time::SystemTime::now(),
                    });
                    if !self.settings.pickup_toasts {
                        continue;
                    }
                    self.toasts.push(ui::Toast { config: k.def.config, title: k.def.name.to_string(), sub, born: Instant::now() });
                }
            }
        }
        if self.snapshot.is_some() {
            self.last_owned = owned;
        } else {
            // Main menu or loading: the next save loaded may be a different character.
            self.last_owned.clear();
        }
        if let (Some(p), Some(seed)) = (&self.popout, &self.seed) {
            p.update(seed, self.snapshot.as_ref(), &self.history, self.settings.show_dlc);
        }
        self.view = Some(view);
    }

    fn save_settings(&mut self) {
        self.settings.save(&self.settings_path);
        if let Some(seed) = self.seed.clone() {
            self.refresh_view(&seed);
        }
    }

    fn hotkeys(&mut self, ui: &Ui) {
        let pressed = |name: &str| key_of(name).map_or(false, |k| ui.is_key_pressed_no_repeat(k));
        let mut save = false;
        if pressed(&self.settings.key_toggle) {
            self.settings.mode = if self.settings.mode == Mode::Hidden { Mode::Compact } else { Mode::Hidden };
            save = true;
        }
        if pressed(&self.settings.key_expand) {
            self.settings.mode = if self.settings.mode == Mode::Expanded { Mode::Compact } else { Mode::Expanded };
            save = true;
        }
        if pressed(&self.settings.key_interact) {
            self.interact.fetch_xor(true, Ordering::Relaxed);
        }
        if pressed(&self.settings.key_settings) {
            self.show_settings = !self.show_settings;
            self.interact.store(self.show_settings, Ordering::Relaxed);
        }
        if save {
            self.settings.save(&self.settings_path);
        }
    }
}

impl ImguiRenderLoop for Tracker {
    fn initialize<'a>(&'a mut self, ctx: &mut Context, _render_context: &'a mut dyn RenderContext) {
        // imgui keeps window positions here, so dragged panels stay put.
        ctx.set_ini_filename(Some(self.dll_dir.join("er_key_tracker_layout.ini")));
    }

    fn before_render<'a>(&'a mut self, ctx: &mut Context, render_context: &'a mut dyn RenderContext) {
        self.icons.upload(render_context);
        ctx.io_mut().mouse_draw_cursor = self.interact.load(Ordering::Relaxed);
    }

    fn render(&mut self, ui: &mut Ui) {
        self.update();
        self.hotkeys(ui);
        let interact = self.interact.load(Ordering::Relaxed);
        let layout = ui::Layout {
            cond: if self.reset_layout > 0 { hudhook::imgui::Condition::Always } else { hudhook::imgui::Condition::FirstUseEver },
        };
        self.reset_layout = self.reset_layout.saturating_sub(1);

        if let Some(err) = &self.error {
            ui.window("Key item tracker##tracker_error").build(|| {
                ui.text_colored(ui::DIM, "Could not load the seed:");
                ui.text_wrapped(err);
                ui.text_wrapped("Set randomizer_dir in er_key_tracker.toml next to the DLL.");
            });
            return;
        }

        if let Some(view) = &self.view {
            if self.settings.mode != Mode::Hidden {
                ui::compact(ui, view, &self.settings, &self.icons, interact, &layout);
            }
            if self.settings.mode == Mode::Expanded {
                if let ui::PanelAction::OpenSettings = ui::expanded(ui, view, &self.settings, &self.icons, interact, &layout) {
                    self.show_settings = true;
                }
            }
            if self.snapshot.is_none() && self.settings.mode != Mode::Hidden {
                ui.window("##tracker_waiting")
                    .position([ui.io().display_size[0] - 24.0, 4.0], hudhook::imgui::Condition::Always)
                    .position_pivot([1.0, 0.0])
                    .flags(hudhook::imgui::WindowFlags::NO_DECORATION | hudhook::imgui::WindowFlags::NO_INPUTS)
                    .bg_alpha(0.6)
                    .build(|| ui.text_colored(ui::MUTED, format!("Waiting for {}...", self.source.describe())));
            }
        } else if self.loading.is_some() && self.settings.mode != Mode::Hidden {
            ui.window("##tracker_loading")
                .position([ui.io().display_size[0] - 24.0, 24.0], hudhook::imgui::Condition::Always)
                .position_pivot([1.0, 0.0])
                .flags(hudhook::imgui::WindowFlags::NO_DECORATION | hudhook::imgui::WindowFlags::NO_INPUTS)
                .build(|| ui.text_colored(ui::MUTED, "Key item tracker: loading seed..."));
        }

        self.toasts.retain(|t| t.born.elapsed() < Duration::from_secs(5));
        if self.settings.mode != Mode::Hidden && !self.toasts.is_empty() {
            ui::toasts(ui, &self.toasts, &self.settings, &self.icons);
        }

        if self.show_settings {
            let mut open = true;
            let unknown = self.view.as_ref().map(|v| v.unknown_names.clone()).unwrap_or_default();
            let r = ui::settings_window(ui, &mut self.settings, &mut open, &self.source.describe(), &self.icons.status(), &unknown);
            if r.changed {
                self.save_settings();
            }
            if r.reset_positions {
                self.reset_layout = 2;
            }
            if r.open_popout {
                let url = format!("http://localhost:{}", self.settings.popout_port);
                let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
            }
            if !open {
                self.show_settings = false;
                self.interact.store(false, Ordering::Relaxed);
            }
        }
    }

    fn message_filter(&self, _io: &hudhook::imgui::Io) -> MessageFilter {
        if self.interact.load(Ordering::Relaxed) {
            MessageFilter::InputAll
        } else {
            MessageFilter::empty()
        }
    }
}

fn key_of(name: &str) -> Option<Key> {
    Some(match name.trim().to_ascii_uppercase().as_str() {
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

/// Folder this DLL was loaded from.
fn dll_dir() -> PathBuf {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
        GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    unsafe {
        let mut module = HMODULE::default();
        let ok = GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(dll_dir as *const () as *const u16),
            &mut module,
        );
        if ok.is_ok() {
            let mut buf = [0u16; 1024];
            let n = GetModuleFileNameW(module, &mut buf) as usize;
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
            if let Some(dir) = path.parent() {
                return dir.to_path_buf();
            }
        }
    }
    Path::new(".").to_path_buf()
}


/// Appends a line to `er_key_tracker_log.txt` next to the DLL. Startup problems
/// end up here instead of as a silent failure.
fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dll_dir().join("er_key_tracker_log.txt")) {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

/// Runs off the loader thread: waits for the game to finish starting, then hooks DX12.
fn start(hmodule: hudhook::windows::Win32::Foundation::HINSTANCE) {
    let version = game::game_version().unwrap_or_else(|| "unknown".into());
    log(&format!("loaded into Elden Ring {version}"));

    if game::SUPPORTED_VERSIONS.contains(&version.as_str()) {
        // Hook once the game's task system exists, so its renderer is being set up.
        if let Err(e) = eldenring::cs::CSTaskImp::wait_for_instance(Duration::from_secs(120)) {
            log(&format!("game task system not found ({e:?}); hooking anyway"));
        }
    } else {
        // Unknown build: don't touch game structures, just give the game time to boot.
        std::thread::sleep(Duration::from_secs(10));
    }

    match hudhook::Hudhook::builder().with::<ImguiDx12Hooks>(Tracker::new()).with_hmodule(hmodule).build().apply() {
        Ok(()) => log("overlay hooks applied"),
        Err(e) => {
            log(&format!("could not apply overlay hooks: {e:?}"));
            hudhook::eject();
        }
    }
}

/// DLL entry point. hudhook's own `hudhook!` macro declares DllMain without a return
/// value, so Windows reads garbage and may reject the DLL; this one returns TRUE.
#[no_mangle]
pub unsafe extern "system" fn DllMain(
    hmodule: hudhook::windows::Win32::Foundation::HINSTANCE,
    reason: u32,
    _reserved: *mut std::ffi::c_void,
) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        let raw = hmodule.0 as usize;
        std::thread::spawn(move || {
            let hmodule = hudhook::windows::Win32::Foundation::HINSTANCE(raw as _);
            // A panic here must never take the game down with it.
            if std::panic::catch_unwind(|| start(hmodule)).is_err() {
                log("startup panicked; overlay disabled");
            }
        });
    }
    1
}

/// Folder of the running game exe, which holds the Data*.bdt archives.
fn game_dir() -> PathBuf {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(HMODULE::default(), &mut buf) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(Path::to_path_buf).unwrap_or_default()
}
