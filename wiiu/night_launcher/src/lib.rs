//! Standalone Full Horizon Night Launcher for Wii U (no `horizon-client` linked).
//! Runs the real Horizon Night GX2 TV+DRC interface with offline & Microsoft
//! OAuth/PIN profiles, HTTPS Native MCP Agent Control, world/server management,
//! version-agnostic `engines/<id>/engine.json` discovery, and Aroma RPX
//! chain-loading via zeroizable `private/launch-ticket.json`.

use std::ffi::{CStr, CString};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

#[path = "../../loading_app/src/local_wire.rs"]
mod local_wire;
#[path = "../../loading_app/src/night_store.rs"]
mod night_store;
#[path = "../../loading_app/src/night_online.rs"]
mod night_online;
mod engine_registry;
mod hub;
mod mod_media;
mod wasm_precompile;

mod mcp {
    pub fn launcher_allowed() -> bool {
        true
    }
}

use engine_registry::{
    DiscoveredEngine, discover_engines, read_selected_engine, write_selected_engine,
};
use horizon_wiiu_mcp::{
    oauth::{Principal, Scopes},
    protocol::{Fault, text_result},
    router::Backend,
    service::Service,
};
use horizon_wiiu_microsoft::{Identity, Provider};
use local_wire::*;
use night_online::Online;
use night_store::{Preferences, Profile, Server, Store};
use serde_json::{Value, json};

#[cfg(target_os = "cafe")]
#[global_allocator]
static CAFE_ALLOCATOR: horizon_client_platform::cafe_memory::MeasuredSystem =
    horizon_client_platform::cafe_memory::MeasuredSystem;

const DEFAULT_APP_ROOT: &str = "/vol/external01/wiiu/apps/MCHorizonWiiU";
const MICROSOFT_CLIENT_ID: &str = "331e08f8-172d-43b9-835a-3108c2fcdbf3";
const RETURNED: i32 = 0;
const RESOURCES: i32 = 2;
const FAILED: i32 = 3;
const AROMA_HANDOFF: i32 = 6;

unsafe extern "C" {
    fn OSReport(format: *const std::ffi::c_char, ...);
    fn horizon_wiiu_app_root() -> *const std::ffi::c_char;
    fn horizon_wiiu_audio_claim();
    fn horizon_wiiu_audio_shutdown();
    fn horizon_wiiu_reboot_console() -> i32;
    fn horizon_wup_has_usb() -> i32;
    fn horizon_wup_uninstall_title(tid: u64) -> i32;
    fn horizon_wup_launch_title(tid: u64) -> i32;
    fn horizon_wiiu_aroma_unmount_current_bundle() -> i32;
    fn horizon_wiiu_aroma_launch_rpx(path: *const std::ffi::c_char) -> i32;
    fn horizon_wiiu_write_launch_ticket(
        app_root: *const std::ffi::c_char,
        version: *const std::ffi::c_char,
        engine_rel: *const std::ffi::c_char,
        launcher_rel: *const std::ffi::c_char,
        profile_name: *const std::ffi::c_char,
        profile_identity: *const std::ffi::c_char,
        instance_name: *const std::ffi::c_char,
        world_or_null: *const std::ffi::c_char,
        server_or_null: *const std::ffi::c_char,
        session_token_or_null: *const std::ffi::c_char,
    ) -> i32;
}

fn app_root() -> &'static str {
    unsafe {
        let ptr = horizon_wiiu_app_root();
        if ptr.is_null() {
            DEFAULT_APP_ROOT
        } else {
            CStr::from_ptr(ptr).to_str().unwrap_or(DEFAULT_APP_ROOT)
        }
    }
}

fn report(msg: &str) {
    if let Ok(c) = CString::new(msg) {
        unsafe { OSReport(c"%s\n".as_ptr(), c.as_ptr()) };
    }
}

#[no_mangle]
pub extern "C" fn horizon_wiiu_app_entropy_first() {
    horizon_wiiu_entropy::link();
}

#[derive(Clone)]
struct NightMcpBackend;

impl Backend for NightMcpBackend {
    fn list(&self, _principal: &Principal) -> Vec<Value> {
        vec![
            json!({
                "name": "wiiu_launcher_engines",
                "description": "List discovered Wii U Horizon game engines from engines/*/engine.json",
                "inputSchema": { "type": "object", "properties": {} }
            }),
            json!({
                "name": "wiiu_select_engine",
                "description": "Select the active Wii U Horizon engine id for launch",
                "inputSchema": {
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }
            }),
        ]
    }

    fn required(&self, name: &str) -> Option<Scopes> {
        match name {
            "wiiu_launcher_engines" | "wiiu_select_engine" => Some(Scopes::LAUNCHER_READ),
            _ => None,
        }
    }

    fn call(
        &self,
        _principal: &Principal,
        name: &str,
        args: &Value,
        _disconnected: &dyn Fn() -> bool,
    ) -> Result<Value, Fault> {
        let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
        match name {
            "wiiu_launcher_engines" => {
                guard.refresh_engines();
                let list: Vec<Value> = guard
                    .engines
                    .iter()
                    .enumerate()
                    .map(|(i, e)| {
                        json!({
                            "id": e.manifest.id,
                            "display_name": e.manifest.display_name,
                            "minecraft_version": e.manifest.minecraft_version,
                            "data_version": e.manifest.data_version,
                            "has_engine": e.has_engine,
                            "has_data": e.has_data,
                            "selected": i == guard.selected_engine,
                        })
                    })
                    .collect();
                Ok(text_result(&serde_json::to_string(&list).unwrap_or_default(), false))
            }
            "wiiu_select_engine" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                if let Some(idx) = guard.engines.iter().position(|e| e.manifest.id == id) {
                    guard.selected_engine = idx;
                    let _ = write_selected_engine(&guard.base, id);
                    Ok(text_result(&format!("Selected engine {id}"), false))
                } else {
                    Err(Fault::new(200, -32602, "Unknown engine id"))
                }
            }
            _ => Err(Fault::new(200, -32602, "Unknown tool")),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Profiles,
    Microsoft,
    Versions,
    Mods,
    ModDetail,
    Library,
    Worlds,
    Servers,
    Settings,
    AgentControl,
    Progress,
    UpdateModal,
    SigpatchesModal,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextPrompt {
    None,
    NewProfile,
    NewServerAddress,
    ModSearch,
}

struct NightLauncherState {
    base: PathBuf,
    store: Store,
    prefs: Preferences,
    online: Online,
    engines: Vec<DiscoveredEngine>,
    catalog: Option<hub::ReleasesCatalog>,
    catalog_bg: Arc<Mutex<Option<hub::ReleasesCatalog>>>,
    catalog_mods: Vec<hub::CatalogModEntry>,
    mods_page: usize,
    mods_search: String,
    selected_mod: Option<hub::CatalogModEntry>,
    mods_loading: Arc<Mutex<Option<Vec<hub::CatalogModEntry>>>>,
    mods_fetching: bool,
    media: mod_media::ModMediaManager,
    progress: Arc<Mutex<hub::ProgressState>>,
    selected_engine: usize,
    mods_need_precompile: usize,
    worlds: Vec<String>,
    selected_world: Option<String>,
    page: Page,
    prompt: TextPrompt,
    status_note: String,
    body_buf: String,
    scroll_y: i32,
    update_modal_dismissed: bool,
    sigpatches_modal_dismissed: bool,
    sigpatches_reboot_only: bool,
    wup_has_usb: bool,
    wup_target_usb: bool,
    mcp_service: Option<Service<NightMcpBackend>>,
}

impl NightLauncherState {
    fn new(base: PathBuf) -> Self {
        let _ = fs::create_dir_all(&base);
        let (store, prefs) = Store::open(base.clone());
        let provider = Provider::new(Some(MICROSOFT_CLIENT_ID));
        let online = Online::new(&base, provider);
        let media = mod_media::ModMediaManager::new(&base);
        let catalog_bg = Arc::new(Mutex::new(None));
        let has_usb = unsafe { horizon_wup_has_usb() != 0 };
        let wup_target_usb = hub::read_wup_target_usb(&base, has_usb);
        let mut state = Self {
            base: base.clone(),
            store,
            prefs,
            online,
            engines: Vec::new(),
            catalog: None,
            catalog_bg: catalog_bg.clone(),
            catalog_mods: Vec::new(),
            mods_page: 0,
            mods_search: String::new(),
            selected_mod: None,
            mods_loading: Arc::new(Mutex::new(None)),
            mods_fetching: false,
            media,
            progress: Arc::new(Mutex::new(hub::ProgressState::default())),
            selected_engine: 0,
            mods_need_precompile: 0,
            worlds: Vec::new(),
            selected_world: None,
            page: Page::Home,
            prompt: TextPrompt::None,
            status_note: String::new(),
            body_buf: String::new(),
            scroll_y: 0,
            update_modal_dismissed: false,
            sigpatches_modal_dismissed: false,
            sigpatches_reboot_only: false,
            wup_has_usb: has_usb,
            wup_target_usb,
            mcp_service: None,
        };
        // Clean up any leftover staging artifacts from prior updates.
        report(&format!(
            "Horizon Night startup version: v{}",
            hub::LAUNCHER_VERSION
        ));
        let _ = fs::remove_file(state.base.join("MCHorizonWiiU.part"));
        let _ = fs::remove_file(state.base.join("MCHorizonWiiU.wuhb.pending"));
        let _ = fs::remove_file(state.base.join("cache").join("updater.rpx"));
        let _ = fs::remove_file(state.base.join("cache").join("updater.log"));
        Self::ensure_aroma_home_menu_ignore(&state.base);
        // Stage bundled SVOX PicoTTS en-GB lingware from /vol/content/tts/en-GB/ to SD if missing/mismatched.
        Self::stage_bundled_tts_lingware(&state.base);
        // Avoid synchronous HTTPS/TLS or MCP vault init on the CafeOS main thread during boot.
        state.catalog = Some(hub::load_cached_or_default_catalog(&state.base));
        // Fetch live releases-v1.json catalog asynchronously in the background on startup.
        let _ = std::thread::Builder::new()
            .name("night-catalog".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                if let Some(cat) = hub::fetch_releases_catalog(&base) {
                    report(&format!(
                        "Horizon Night: fetched live releases-v1.json ({} engines)",
                        cat.engines.len()
                    ));
                    if let Ok(mut g) = catalog_bg.lock() {
                        *g = Some(cat);
                    }
                }
            });
        state.refresh_engines();
        state.refresh_worlds();
        state.refresh_precompile_status();
        if !hub::sigpatches_installed() {
            report("Horizon Night: 01_sigpatches.rpx missing -> prompting user");
            state.sigpatches_reboot_only = false;
            state.page = Page::SigpatchesModal;
        }
        state
    }

    fn ensure_aroma_home_menu_ignore(base: &PathBuf) {
        let Some(apps_dir) = base.parent() else {
            return;
        };
        if apps_dir.file_name().and_then(|s| s.to_str()) != Some("apps") {
            return;
        }
        let app_folder = base
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("MCHorizonWiiU");
        let pattern = format!("{app_folder}/engines/*");
        let ignore_path = apps_dir.join(".ignore");
        let existing = fs::read_to_string(&ignore_path).unwrap_or_default();
        if existing
            .lines()
            .any(|line| line.trim().eq_ignore_ascii_case(&pattern))
        {
            return;
        }
        let mut updated = existing;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(&pattern);
        updated.push('\n');
        if fs::write(&ignore_path, updated).is_ok() {
            report(&format!(
                "Horizon Night: added '{pattern}' to {} for Wii U Home Menu hygiene",
                ignore_path.display()
            ));
        }
    }

    fn stage_bundled_tts_lingware(base: &PathBuf) {
        let src_dir = std::path::Path::new("/vol/content/tts/en-GB");
        if !src_dir.is_dir() {
            return;
        }
        let dst_dir = base.join("resources").join("tts").join("en-GB");
        let _ = fs::create_dir_all(&dst_dir);
        for name in ["en-GB_ta.bin", "en-GB_kh0_sg.bin"] {
            let src = src_dir.join(name);
            let dst = dst_dir.join(name);
            let Ok(src_meta) = fs::metadata(&src) else {
                continue;
            };
            let need_copy = match fs::metadata(&dst) {
                Ok(dst_meta) => dst_meta.len() != src_meta.len(),
                Err(_) => true,
            };
            if need_copy {
                match fs::copy(&src, &dst) {
                    Ok(n) => report(&format!(
                        "Horizon Night: staged PicoTTS lingware {} ({} B)",
                        name, n
                    )),
                    Err(e) => report(&format!(
                        "Horizon Night: failed staging PicoTTS lingware {}: {}",
                        name, e
                    )),
                }
            }
        }
    }

    fn try_start_mcp(&mut self) {
        if self.mcp_service.is_some() {
            return;
        }
        let base = self.base.clone();
        let res = std::thread::Builder::new()
            .name("night-mcp-init".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || Service::open(&base, NightMcpBackend))
            .ok()
            .and_then(|h| h.join().ok());
        match res {
            Some(Ok(service)) => {
                report("Horizon Night: Native MCP vault initialized");
                self.mcp_service = Some(service);
                self.status_note = "Agent Control MCP vault initialized.".to_owned();
            }
            Some(Err(e)) => {
                self.status_note = format!("MCP init failed: {e:?}");
            }
            None => {
                self.status_note = "Failed to spawn MCP init thread.".to_owned();
            }
        }
    }

    fn start_async_mods_fetch(&mut self) {
        if self.mods_fetching {
            return;
        }
        let Some(eng) = self.active_engine().cloned() else {
            return;
        };
        self.mods_fetching = true;
        if let Ok(mut slot) = self.mods_loading.lock() {
            *slot = None;
        }
        let base = self.base.clone();
        let eid = eng.manifest.id.clone();
        let commit = eng.manifest.horizon_commit.clone();
        let caps = eng.manifest.capabilities.clone();
        let slot = Arc::clone(&self.mods_loading);
        let _ = std::thread::Builder::new()
            .name("night-mods".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let fetched = hub::fetch_compatible_mods(&base, &eid, &commit, &caps);
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(fetched);
                }
            });
    }

    fn start_async_engine_download(&mut self, entry: hub::CatalogEngineEntry) {
        let is_wup = entry.install_format.eq_ignore_ascii_case("wup")
            && !entry.wup_zip_url.is_empty();
        if is_wup && !hub::sigpatches_installed() {
            report("Horizon Night: pre-flight check failed -> 01_sigpatches.rpx missing; skipping download");
            self.sigpatches_reboot_only = false;
            self.sigpatches_modal_dismissed = false;
            self.scroll_y = 0;
            self.page = Page::SigpatchesModal;
            return;
        }
        let total = if is_wup && entry.wup_zip_size_bytes > 0 {
            entry.wup_zip_size_bytes
        } else {
            entry.size_bytes
        };
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Downloading {}", entry.display_name),
                detail: "Connecting to GitHub Releases...".to_owned(),
                total,
                refresh_engines: true,
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let use_usb = self.wup_target_usb && self.wup_has_usb;
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-dl-eng".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                let res = hub::download_engine_with_progress_target(
                    &base,
                    &entry,
                    use_usb,
                    Some(Arc::clone(&prog)),
                );
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => {
                            if msg != "SIGPATCHES_NEEDED" {
                                let _ = write_selected_engine(&base, &entry.id);
                            }
                            g.result_message = Some(msg);
                        }
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn start_async_asset_prepare(&mut self, mc_ver: String) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Preparing Minecraft {mc_ver}"),
                detail: "Fetching Mojang manifest...".to_owned(),
                refresh_engines: true,
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-prep".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let res = hub::prepare_assets_with_progress(&base, &mc_ver, Some(Arc::clone(&prog)));
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => g.result_message = Some(msg),
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn start_async_sound_download(&mut self, mc_ver: String) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Downloading Minecraft {mc_ver} Audio"),
                detail: "Reading sound index...".to_owned(),
                refresh_engines: true,
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-sounds".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                let res = hub::download_game_sounds_with_progress(&base, &mc_ver, Some(Arc::clone(&prog)));
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => g.result_message = Some(msg),
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn start_async_sigpatches_install(&mut self) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: "Installing Aroma Sigpatches".to_owned(),
                detail: "Downloading 01_sigpatches.rpx v1.2...".to_owned(),
                total: hub::SIGPATCHES_SIZE,
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-dl-sigp".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                let res = hub::download_sigpatches_progress(Some(Arc::clone(&prog)));
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => g.result_message = Some(msg),
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn start_async_launcher_update(&mut self, release: hub::LauncherRelease) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Updating Horizon Night to v{}", release.version),
                detail: "Connecting to GitHub Releases...".to_owned(),
                total: release.size_bytes,
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-dl-self".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                let res = hub::download_launcher_update_progress(&base, &release, Some(Arc::clone(&prog)));
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => g.result_message = Some(msg),
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn refresh_precompile_status(&mut self) {
        self.mods_need_precompile = if let Some(e) = self.active_engine() {
            if e.is_ready() {
                wasm_precompile::count_uncached_engine_mods(&self.base, &e.manifest.id)
            } else {
                0
            }
        } else {
            0
        };
    }

    fn start_async_mod_precompile(&mut self, engine_id: String, count: usize) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Compiling {count} Mod(s) for Wii U"),
                detail: "Preparing 3-core pulley32be WASM cache...".to_owned(),
                refresh_engines: true,
                started_at: Some(std::time::Instant::now()),
                is_compiling: true,
                compile_mod_total: count,
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-precompile".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                let rep = wasm_precompile::precompile_engine_mods_with_progress(
                    &base,
                    &engine_id,
                    Some(Arc::clone(&prog)),
                );
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    if rep.errors.is_empty() {
                        g.result_message = Some(format!(
                            "Compiled {} mod(s) ({} cached). Press [A] PLAY!",
                            rep.compiled, rep.cached
                        ));
                    } else {
                        g.result_message = Some(format!(
                            "Compiled {} mod(s) with {} warning(s). Press [A] PLAY!",
                            rep.compiled,
                            rep.errors.len()
                        ));
                    }
                }
            });
    }

    fn start_async_mod_install(&mut self, engine_id: String, entry: hub::CatalogModEntry) {
        if let Ok(mut g) = self.progress.lock() {
            *g = hub::ProgressState {
                active: true,
                title: format!("Installing {}", entry.name),
                detail: format!("Downloading {} v{}...", entry.name, entry.version),
                started_at: Some(std::time::Instant::now()),
                ..Default::default()
            };
        }
        self.page = Page::Progress;
        let base = self.base.clone();
        let prog = Arc::clone(&self.progress);
        let _ = std::thread::Builder::new()
            .name("night-dl-mod".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let res = hub::install_mod_to_engine_progress(&base, &engine_id, &entry, Some(Arc::clone(&prog)));
                if let Ok(mut g) = prog.lock() {
                    g.active = false;
                    g.done = true;
                    match res {
                        Ok(msg) => g.result_message = Some(msg),
                        Err(e) => g.error = Some(e),
                    }
                }
            });
    }

    fn has_available_update(&self) -> bool {
        let Some(cat) = &self.catalog else {
            return false;
        };
        if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION)
            && !cat.launcher.download_url.is_empty()
        {
            return true;
        }
        self.engines.iter().any(|e| {
            e.has_engine
                && e.manifest.channel != "custom"
                && cat.engines.iter().any(|ce| {
                    ce.id == e.manifest.id
                        && engine_registry::is_newer_version(&ce.engine_version, &e.manifest.engine_version)
                })
        })
    }

    fn poll_background_jobs(&mut self) {
        let fetched_cat = self.catalog_bg.lock().ok().and_then(|mut slot| slot.take());
        if let Some(cat) = fetched_cat {
            self.catalog = Some(cat);
            self.refresh_engines();
            if self.page == Page::Home
                && !self.update_modal_dismissed
                && self.has_available_update()
            {
                self.scroll_y = 0;
                self.page = Page::UpdateModal;
            }
        }
        if self.mods_fetching {
            if let Ok(mut slot) = self.mods_loading.lock() {
                if let Some(mods) = slot.take() {
                    self.catalog_mods = mods;
                    self.mods_fetching = false;
                }
            }
        }
        if self.page == Page::Progress {
            let finished = self.progress.lock().ok().and_then(|mut g| {
                g.spinner_tick = g.spinner_tick.wrapping_add(1);
                if g.active && g.is_compiling {
                    let (done_funcs, total_funcs) = wasmtime::compile_progress();
                    if total_funcs > 0 {
                        g.received = done_funcs as u64;
                        g.total = total_funcs as u64;
                    }
                }
                if g.done && g.error.is_none() {
                    let msg = g.result_message.take().unwrap_or_else(|| "Done.".to_owned());
                    let refresh = g.refresh_engines;
                    g.done = false;
                    Some((msg, refresh))
                } else {
                    None
                }
            });
            if let Some((msg, need_refresh)) = finished {
                if msg == "SIGPATCHES_NEEDED" {
                    let installed = hub::sigpatches_installed();
                    report(&format!(
                        "Horizon Night: WUP install aborted (0/0 bytes) -> sigpatches modal (reboot_only={installed})"
                    ));
                    self.sigpatches_reboot_only = installed;
                    self.sigpatches_modal_dismissed = false;
                    self.scroll_y = 0;
                    self.page = Page::SigpatchesModal;
                } else if msg == "REBOOT_FOR_SIGPATCHES" {
                    report("Horizon Night: 01_sigpatches.rpx verified & installed -> rebooting Wii U");
                    self.media.shutdown();
                    unsafe { horizon_wiiu_audio_shutdown() };
                    let rc = unsafe { horizon_wiiu_reboot_console() };
                    if rc != 0 {
                        unsafe { horizon_wiiu_audio_claim() };
                        self.status_note =
                            "01_sigpatches.rpx installed! Please restart your Wii U manually."
                                .to_owned();
                    } else {
                        self.status_note =
                            "01_sigpatches.rpx installed! Restarting Wii U into Aroma..."
                                .to_owned();
                    }
                    self.page = Page::Home;
                } else if let Some(rest) = msg.strip_prefix("APPLY_SELF_UPDATE:") {
                    let mut parts = rest.splitn(2, ':');
                    let ver = parts.next().unwrap_or("new");
                    let mb = parts.next().unwrap_or("?");
                    report(&format!(
                        "Horizon Night: verified v{ver} ({mb} MB) -> unmounting bundle & swapping in-process"
                    ));
                    // Release Aroma's wuhbrom: lock on MCHorizonWiiU.wuhb; do NOT read /vol/content after this!
                    let unmount_rc = unsafe { horizon_wiiu_aroma_unmount_current_bundle() };
                    report(&format!(
                        "Horizon Night: RPXLoader_UnmountCurrentRunningBundle rc={unmount_rc}"
                    ));
                    let pending = self.base.join("MCHorizonWiiU.wuhb.pending");
                    let dest = self.base.join("MCHorizonWiiU.wuhb");
                    let rm_res = fs::remove_file(&dest);
                    if let Err(ref e) = rm_res {
                        report(&format!("Horizon Night: remove old .wuhb err={e}"));
                    }
                    match fs::rename(&pending, &dest) {
                        Ok(()) => {
                            if let Ok(f) = fs::File::open(&dest) {
                                let _ = f.sync_all();
                            }
                            report(&format!(
                                "Horizon Night: swapped MCHorizonWiiU.wuhb -> v{ver} ({mb} MB); relaunching"
                            ));
                            self.media.shutdown();
                            unsafe { horizon_wiiu_audio_shutdown() };
                            let c_wuhb =
                                CString::new("wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb").unwrap();
                            let launch_rc =
                                unsafe { horizon_wiiu_aroma_launch_rpx(c_wuhb.as_ptr()) };
                            if launch_rc == 0 {
                                self.status_note =
                                    format!("Restarting into Horizon Night v{ver}...");
                                self.page = Page::Home;
                            } else {
                                unsafe { horizon_wiiu_audio_claim() };
                                self.status_note = format!(
                                    "Updated Horizon Night to v{ver} ({mb} MB). Restart to apply."
                                );
                                self.page = Page::Home;
                            }
                        }
                        Err(e) => {
                            report(&format!(
                                "Horizon Night: rename .pending -> .wuhb failed: {e} (unmount_rc={unmount_rc})"
                            ));
                            self.status_note = format!(
                                "Update swap failed ({e}); .wuhb.pending kept on SD."
                            );
                            self.page = Page::Home;
                        }
                    }
                } else {
                    self.status_note = msg;
                    if need_refresh {
                        self.refresh_engines();
                        self.refresh_precompile_status();
                        self.page = Page::Home;
                    } else {
                        self.refresh_precompile_status();
                        self.start_async_mods_fetch();
                        self.page = Page::Mods;
                    }
                }
            }
        }
    }

    fn refresh_engines(&mut self) {
        let mut engines = discover_engines(&self.base);
        // Merge catalog entries from releases-v1.json so uninstalled versions can be selected & downloaded.
        if let Some(cat) = &self.catalog {
            for entry in &cat.engines {
                if !engines.iter().any(|e| e.manifest.id == entry.id) {
                    let resources_rel = format!(".local/horizon-client/{}", entry.minecraft_version);
                    let resources_dir = self.base.join(&resources_rel);
                    let has_data = resources_dir.join("registries.json").is_file();
                    let has_sounds = resources_dir
                        .join("assets")
                        .join("minecraft")
                        .join("sounds.json")
                        .is_file();
                    let engine_rpx_path = self
                        .base
                        .join("engines")
                        .join(&entry.id)
                        .join(entry.effective_entrypoint());
                    let wup_installed = engine_registry::parse_title_id(&entry.title_id)
                        .map(engine_registry::is_wup_title_installed)
                        .unwrap_or(false);
                    engines.push(DiscoveredEngine {
                        manifest: engine_registry::EngineManifest {
                            contract_version: engine_registry::ENGINE_CONTRACT_VERSION,
                            launcher_abi_min: entry.launcher_abi_min,
                            launcher_abi_max: entry.launcher_abi_max,
                            id: entry.id.clone(),
                            engine_version: entry.engine_version.clone(),
                            release_tag: entry.release_tag.clone(),
                            display_name: entry.display_name.clone(),
                            channel: entry.channel.clone(),
                            minecraft_version: entry.minecraft_version.clone(),
                            protocol_version: entry.protocol_version,
                            data_version: entry.data_version,
                            horizon_commit: entry.horizon_commit.clone(),
                            resource_schema: entry.resource_schema,
                            archive_format: entry.archive_format.clone(),
                            entrypoint: entry.effective_entrypoint(),
                            sha256: if entry.sha256.is_empty() {
                                None
                            } else {
                                Some(entry.sha256.clone())
                            },
                            resources_rel_path: Some(resources_rel),
                            oracles_url: entry.oracles_url.clone(),
                            oracles_sha256: entry.oracles_sha256.clone(),
                            changelog: entry.changelog.clone(),
                            capabilities: entry.capabilities.clone(),
                            title_id: entry.title_id.clone(),
                            install_format: entry.install_format.clone(),
                            max_codesize_hex: entry.max_codesize_hex.clone(),
                            wup_zip_url: entry.wup_zip_url.clone(),
                            wup_zip_sha256: entry.wup_zip_sha256.clone(),
                            supports_content_mods: None,
                            supports_wasm_mods: None,
                        },
                        engine_rpx_rel: format!(
                            "wiiu/apps/MCHorizonWiiU/engines/{}/{}",
                            entry.id,
                            entry.effective_entrypoint()
                        ),
                        engine_rpx_path,
                        resources_dir,
                        engine_bytes: 0,
                        data_bytes: 0,
                        has_engine: wup_installed,
                        wup_installed,
                        has_data,
                        has_sounds,
                        abi_compatible: entry.abi_compatible(),
                    });
                }
            }
        }
        engines.sort_by(|a, b| {
            engine_registry::parse_version_key(&b.manifest.minecraft_version)
                .cmp(&engine_registry::parse_version_key(&a.manifest.minecraft_version))
                .then_with(|| a.manifest.id.cmp(&b.manifest.id))
        });
        self.engines = engines;
        report(&format!(
            "Horizon Night: discovered {} engine(s) under {}/engines",
            self.engines.len(),
            self.base.display()
        ));
        for (i, e) in self.engines.iter().enumerate() {
            report(&format!(
                "Horizon Night:   [{i}] id={} ver={} rpx={} data={} sounds={} abi_ok={}",
                e.manifest.id,
                e.manifest.minecraft_version,
                e.has_engine,
                e.has_data,
                e.has_sounds,
                e.abi_compatible
            ));
        }
        if let Some(saved) = read_selected_engine(&self.base) {
            if let Some(idx) = self.engines.iter().position(|e| e.manifest.id == saved) {
                self.selected_engine = idx;
                return;
            }
        }
        // Default to catalog's default engine (26.4.1) if present, else first ready engine.
        if let Some(default_id) = self
            .catalog
            .as_ref()
            .and_then(|c| c.engines.iter().find(|e| e.default))
            .map(|e| e.id.as_str())
        {
            if let Some(idx) = self.engines.iter().position(|e| e.manifest.id == default_id) {
                self.selected_engine = idx;
                return;
            }
        }
        self.selected_engine = self
            .engines
            .iter()
            .position(DiscoveredEngine::is_ready)
            .unwrap_or(0);
    }

    fn installed_mod_count(&self, engine_id: &str) -> usize {
        let dir = self.base.join("mods").join(engine_id);
        fs::read_dir(dir)
            .ok()
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| {
                        e.path()
                            .extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("hmod"))
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    fn refresh_worlds(&mut self) {
        self.worlds.clear();
        let saves = self.base.join("saves");
        if let Ok(entries) = fs::read_dir(&saves) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && p.join("level.dat").is_file() {
                    if let Some(name) = entry.file_name().to_str() {
                        self.worlds.push(name.to_owned());
                    }
                }
            }
        }
        self.worlds.sort();
    }

    fn filtered_mods(&self) -> Vec<&hub::CatalogModEntry> {
        let q = self.mods_search.trim().to_ascii_lowercase();
        self.catalog_mods
            .iter()
            .filter(|m| {
                q.is_empty()
                    || m.name.to_ascii_lowercase().contains(&q)
                    || m.summary.to_ascii_lowercase().contains(&q)
                    || m.authors.to_ascii_lowercase().contains(&q)
                    || m.tags.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    fn active_engine(&self) -> Option<&DiscoveredEngine> {
        self.engines.get(self.selected_engine)
    }

    fn active_profile(&self) -> (String, String, Option<Identity>) {
        if let Some(id) = self.online.active() {
            return (id.name.clone(), id.name.clone(), Some(id.duplicate()));
        }
        let p = &self.prefs.profiles[self.prefs.profile.min(self.prefs.profiles.len().saturating_sub(1))];
        (p.name.clone(), p.identity.clone(), None)
    }

    fn fill_menu(&mut self, out: &mut LocalMenu) {
        *out = LocalMenu::default();
        let mut settings_bits = 0u8;
        if self.prefs.settings.swap_ab {
            settings_bits |= SWAP_AB;
        }
        if self.prefs.settings.swap_xy {
            settings_bits |= SWAP_XY;
        }
        if self.prefs.settings.touch {
            settings_bits |= TOUCH;
        }
        out.settings = settings_bits;

        let (prof_name, _, online_id) = self.active_profile();
        out.profile = Text::new(&prof_name);

        if let Some(engine) = self.active_engine() {
            let ready_to_play =
                engine.is_ready() && engine.has_sounds && self.mods_need_precompile == 0;
            out.ready = u8::from(ready_to_play);
            out.engine_pill = Text::new(&format!("< {} >", engine.manifest.display_name));
            let cta = if !engine.abi_compatible {
                "Update Launcher"
            } else if !engine.has_engine {
                "[A] Download Engine"
            } else if !engine.has_data {
                "[A] Prepare Assets"
            } else if !engine.has_sounds {
                "[A] Download Audio"
            } else if self.mods_need_precompile > 0 {
                "[A] Compile Mods"
            } else {
                "[A] PLAY"
            };
            out.play_cta = Text::new(cta);
            let mod_count = self.installed_mod_count(&engine.manifest.id);
            out.worlds_summary = Text::new(&format!(
                "{} worlds ({})",
                self.worlds.len(),
                engine.manifest.minecraft_version
            ));
            out.mods_summary = Text::new(&format!(
                "{mod_count} mods ({})",
                engine.manifest.minecraft_version
            ));
            let target_suffix = self
                .selected_world
                .as_deref()
                .map(|w| format!(" -> {w}"))
                .unwrap_or_default();
            out.play_detail = Text::new(&format!(
                "{}{}",
                engine.manifest.display_name, target_suffix
            ));
        } else {
            out.ready = 0;
            out.engine_pill = Text::new("< No Engine >");
            out.play_cta = Text::new("[A] Download Engine");
            out.worlds_summary = Text::new(&format!("{} worlds", self.worlds.len()));
            out.mods_summary = Text::new("0 mods");
            out.play_detail = Text::new("No engines found in engines/");
        }

        if self.page == Page::Microsoft {
            self.online.model(out);
            return;
        }

        if self.prompt != TextPrompt::None {
            out.mode |= EDITOR;
            out.input_limit = 64;
        }

        let mut push_row = |label: &str, detail: &str, state: u8| {
            let idx = usize::from(out.count);
            if idx < ROWS {
                out.rows[idx] = LocalRow {
                    label: Text::new(label),
                    detail: Text::new(detail),
                    state,
                };
                out.count += 1;
            }
        };

        match self.page {
            Page::Home => {
                if !self.status_note.is_empty() {
                    out.description = Text::new(&self.status_note);
                } else if let Some(cat) = &self.catalog {
                    if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION) {
                        let first_change = cat
                            .launcher
                            .changelog
                            .first()
                            .map(|s| format!(" ({})", hub::ascii_fold(s)))
                            .unwrap_or_default();
                        out.description = Text::new(&format!(
                            "Launcher Update v{} available{} - Open Versions to Update or play offline",
                            cat.launcher.version, first_change
                        ));
                    } else if let Some(engine) = self.active_engine() {
                        let update_note = if engine.has_engine && engine.manifest.channel != "custom" {
                            cat.engines.iter().find(|ce| {
                                ce.id == engine.manifest.id
                                    && engine_registry::is_newer_version(&ce.engine_version, &engine.manifest.engine_version)
                            })
                        } else {
                            None
                        };
                        if let Some(ce) = update_note {
                            out.description = Text::new(&format!(
                                "Update Minecraft {} Engine (v{} -> v{}) - Open Versions to update",
                                engine.manifest.minecraft_version, engine.manifest.engine_version, ce.engine_version
                            ));
                        } else {
                            out.description = Text::new(&format!(
                                "{} | {}",
                                engine.manifest.display_name,
                                engine.status_detail()
                            ));
                        }
                    } else {
                        out.description =
                            Text::new("Install an engine under engines/<id>/engine.json on the SD card.");
                    }
                } else if let Some(engine) = self.active_engine() {
                    out.description = Text::new(&format!(
                        "{} | {}",
                        engine.manifest.display_name,
                        engine.status_detail()
                    ));
                } else {
                    out.description =
                        Text::new("Install an engine under engines/<id>/engine.json on the SD card.");
                }
            }
            Page::Versions => {
                out.title = Text::new("Engine Picker & Updates");
                out.description =
                    Text::new("Select an installed engine or download/update from releases-v1.json.");
                for (i, e) in self.engines.iter().take(ROWS - 2).enumerate() {
                    let st = if !e.abi_compatible {
                        DISABLED
                    } else if i == self.selected_engine {
                        SELECTED
                    } else {
                        ACTIVE
                    };
                    let cat_update = if e.has_engine && e.manifest.channel != "custom" {
                        self.catalog.as_ref().and_then(|c| {
                            c.engines.iter().find(|ce| {
                                ce.id == e.manifest.id
                                    && engine_registry::is_newer_version(&ce.engine_version, &e.manifest.engine_version)
                            })
                        })
                    } else {
                        None
                    };
                    let detail = if !e.abi_compatible {
                        "Launcher Update Required".to_owned()
                    } else if let Some(ce) = cat_update {
                        let cl = ce.changelog.first().map(|s| format!(" | {}", hub::ascii_fold(s))).unwrap_or_default();
                        format!("Update Engine (v{} -> v{}){cl}", e.manifest.engine_version, ce.engine_version)
                    } else if e.has_engine {
                        e.status_detail()
                    } else {
                        "Tap [A] to Download".to_owned()
                    };
                    push_row(&e.manifest.display_name, &detail, st);
                }
                if self.wup_has_usb {
                    let target = if self.wup_target_usb { "USB" } else { "NAND" };
                    push_row(
                        &format!("Install Target: {target}"),
                        "Press [A] to toggle USB / NAND",
                        ACTIVE,
                    );
                } else if let Some(cat) = &self.catalog {
                    let (label, detail) = if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION) {
                        let cl = cat.launcher.changelog.first().map(|s| hub::ascii_fold(s)).unwrap_or_else(|| "Tap [A] to Update Now".to_owned());
                        (format!("Update Horizon Night to v{}", cat.launcher.version), cl)
                    } else {
                        (format!("Horizon Night v{} (Up to date)", hub::LAUNCHER_VERSION), "Check releases-v1.json".to_owned())
                    };
                    push_row(&label, &detail, ACTIVE);
                } else {
                    push_row("Check for updates", "Fetch releases-v1.json", ACTIVE);
                }
                if let Some(active) = self.active_engine().filter(|e| e.wup_installed) {
                    push_row(
                        &format!("Uninstall {} WUP", active.manifest.minecraft_version),
                        "Removes title; keeps worlds/mods/assets on SD",
                        ACTIVE,
                    );
                } else {
                    push_row("About Horizon Wii U", "Engine contract v1", ACTIVE);
                }
            }
            Page::Mods => {
                let ver = self
                    .active_engine()
                    .map(|e| e.manifest.minecraft_version.clone())
                    .unwrap_or_else(|| "26.4.1".to_owned());
                let filtered: Vec<hub::CatalogModEntry> = self.filtered_mods().into_iter().cloned().collect();
                let per_page = 3usize;
                let total_pages = (filtered.len().max(1) + per_page - 1) / per_page;
                let page = self.mods_page.min(total_pages.saturating_sub(1));
                self.mods_page = page;
                out.title = Text::new(&format!("Mods ({ver}) {}/{total_pages}", page + 1));
                out.description = Text::new(&if self.mods_search.is_empty() {
                    format!("{} compatible non-native mods for Minecraft {ver}.", filtered.len())
                } else {
                    format!("Filter '{}' ({} matches) for Minecraft {ver}.", self.mods_search, filtered.len())
                });
                if self.mods_fetching {
                    push_row(
                        "Loading compatible mods...",
                        &format!("Fetching horizon-mods for {ver}"),
                        DISABLED,
                    );
                } else if filtered.is_empty() {
                    push_row(
                        &format!("No mods match for {ver}"),
                        "Clear search or Refresh",
                        DISABLED,
                    );
                } else {
                    for m in filtered.iter().skip(page * per_page).take(per_page) {
                        let st = if m.installed { SELECTED } else { ACTIVE };
                        let detail = if m.installed {
                            format!("Installed ({}) - [A] Info | [X] Remove", m.kind)
                        } else {
                            format!("{} v{} - [A] Details", m.kind, m.version)
                        };
                        push_row(&m.name, &detail, st);
                    }
                }
                let search_label = if self.mods_search.is_empty() {
                    "Search / Filter Mods".to_owned()
                } else {
                    format!("Filter: '{}' (Edit)", self.mods_search)
                };
                push_row(&search_label, "Open keyboard to filter", ACTIVE);
                push_row(
                    &format!("Next Page ({}/{total_pages})", page + 1),
                    "Cycle pages of mods",
                    if total_pages > 1 { ACTIVE } else { DISABLED },
                );
                push_row("Back", "", ACTIVE);
            }
            Page::ModDetail => {
                if let Some(m) = self.selected_mod.clone() {
                    let ver = self
                        .active_engine()
                        .map(|e| e.manifest.minecraft_version.clone())
                        .unwrap_or_else(|| "26.4.1".to_owned());
                    out.title = Text::new(&format!("{} v{}", m.name, m.version));
                    let header_desc = if !m.summary.is_empty() {
                        m.summary.replace('\r', " ").replace('\n', " ")
                    } else {
                        format!("Compatible {} for Minecraft {ver}", m.kind)
                    };
                    out.description = Text::new(&header_desc);
                    let mut body = String::new();
                    if !m.authors.is_empty() {
                        body.push_str(&format!("By {}", m.authors));
                    }
                    if !m.license.is_empty() {
                        if !body.is_empty() {
                            body.push_str("  |  ");
                        }
                        body.push_str(&format!("License: {}", m.license));
                    }
                    if !m.tags.is_empty() {
                        if !body.is_empty() {
                            body.push('\n');
                        }
                        body.push_str(&m.tags);
                    }
                    let full_desc = if !m.description.is_empty() {
                        m.description.replace('\r', "")
                    } else if !m.summary.is_empty() {
                        m.summary.replace('\r', "")
                    } else {
                        "No description provided.".to_owned()
                    };
                    if !body.is_empty() {
                        body.push_str("\n\n");
                    }
                    body.push_str(&full_desc);
                    self.body_buf = body;
                    out.body = BodySlice::from_str(&self.body_buf);
                    out.scroll_y = self.scroll_y;
                    if m.installed {
                        push_row(
                            "Remove Mod (Uninstall)",
                            &format!("[A]/[X] Delete mods/{ver}/{}.hmod", m.id),
                            ACTIVE,
                        );
                    } else {
                        push_row("Install Mod", &format!("Download for Minecraft {ver}"), ACTIVE);
                    }
                    push_row("Back to Mods", "", ACTIVE);
                } else {
                    self.page = Page::Mods;
                }
            }
            Page::SigpatchesModal => {
                out.modal = 1;
                if self.sigpatches_reboot_only {
                    out.title = Text::new("Reboot Required");
                    out.description =
                        Text::new("01_sigpatches.rpx is present but not active yet.");
                    self.body_buf = "Aroma loads setup modules only at boot.\n\n\
                        A full Wii U reboot is required before WUP engine titles can be installed.\n\n\
                        Choose [A] Reboot Wii U Now to restart into Aroma cleanly."
                        .to_owned();
                    out.body = BodySlice::from_str(&self.body_buf);
                    out.scroll_y = self.scroll_y;
                    push_row("[A] Reboot Wii U Now", "Full restart into Aroma", SELECTED);
                    push_row("[B] Cancel", "Continue to Night", ACTIVE);
                } else {
                    out.title = Text::new("Sigpatches Required");
                    out.description =
                        Text::new("Aroma signature patches are needed to install WUP engines.");
                    self.body_buf = "Missing file:\n\
                        sd:/wiiu/environments/aroma/modules/setup/01_sigpatches.rpx\n\n\
                        Horizon Night can download 01_sigpatches.rpx (v1.2, 14 KB) over HTTPS, \
                        verify its SHA-256 checksum, save it atomically to your SD card, and \
                        perform a full reboot into Aroma.\n\n\
                        Nothing is bundled in Horizon Night."
                        .to_owned();
                    out.body = BodySlice::from_str(&self.body_buf);
                    out.scroll_y = self.scroll_y;
                    push_row(
                        "[A] Install & Reboot",
                        "Download 01_sigpatches.rpx & restart",
                        SELECTED,
                    );
                    push_row("[B] Cancel", "Continue without WUP installs", ACTIVE);
                }
            }
            Page::UpdateModal => {
                out.modal = 1;
                out.title = Text::new("Update Available!");
                out.description = Text::new("A newer Horizon Wii U release is ready to install.");
                let mut body = String::new();
                if let Some(cat) = &self.catalog {
                    if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION) {
                        body.push_str(&format!(
                            "Horizon Night Launcher: v{} -> v{}\n",
                            hub::LAUNCHER_VERSION, cat.launcher.version
                        ));
                        for line in &cat.launcher.changelog {
                            body.push_str(&format!("* {}\n", hub::ascii_fold(line)));
                        }
                        body.push('\n');
                    }
                    for e in &self.engines {
                        if e.has_engine && e.manifest.channel != "custom" {
                            if let Some(ce) = cat.engines.iter().find(|ce| {
                                ce.id == e.manifest.id
                                    && engine_registry::is_newer_version(&ce.engine_version, &e.manifest.engine_version)
                            }) {
                                body.push_str(&format!(
                                    "Minecraft {} Engine: v{} -> v{}\n",
                                    e.manifest.minecraft_version, e.manifest.engine_version, ce.engine_version
                                ));
                                for line in &ce.changelog {
                                    body.push_str(&format!("* {}\n", hub::ascii_fold(line)));
                                }
                                body.push('\n');
                            }
                        }
                    }
                }
                self.body_buf = body.trim().to_owned();
                out.body = BodySlice::from_str(&self.body_buf);
                out.scroll_y = self.scroll_y;
                push_row("[A] Update Now", "Download & install", SELECTED);
                push_row("[B] Remind Me Later", "Continue to Night", ACTIVE);
            }
            Page::Profiles => {
                out.title = Text::new("Profiles");
                out.description = Text::new(if online_id.is_some() {
                    "Microsoft account active; select an offline profile or manage sign-in."
                } else {
                    "Choose an offline profile or sign in with Microsoft."
                });
                for (i, p) in self.prefs.profiles.iter().take(3).enumerate() {
                    let st = if online_id.is_none() && i == self.prefs.profile {
                        SELECTED
                    } else {
                        ACTIVE
                    };
                    push_row(&p.name, &p.identity, st);
                }
                push_row("Add offline profile", "Create a local player name", ACTIVE);
                let ms_detail = self
                    .online
                    .selected_label()
                    .map(|(name, st)| format!("{name} ({st})"))
                    .unwrap_or_else(|| "Sign in with Microsoft".to_owned());
                push_row("Microsoft account", &ms_detail, ACTIVE);
                push_row("Back", "", ACTIVE);
            }
            Page::Microsoft => {}
            Page::Library => {
                out.title = Text::new("Worlds & servers");
                out.description = Text::new("Choose a local world or saved server target.");
                push_row(
                    "Local worlds",
                    &format!("{} world(s) in saves/", self.worlds.len()),
                    ACTIVE,
                );
                push_row(
                    "Saved servers",
                    &format!("{} server(s)", self.prefs.servers.len()),
                    ACTIVE,
                );
                push_row(
                    "Open game menu",
                    "Launch directly to the Minecraft title screen",
                    if self.selected_world.is_none() {
                        SELECTED
                    } else {
                        ACTIVE
                    },
                );
                push_row("Rescan SD card", "Refresh engines/ and saves/", ACTIVE);
                push_row("Back", "", ACTIVE);
            }
            Page::Worlds => {
                out.title = Text::new("Local worlds");
                out.description = Text::new("Select a world to open on launch.");
                for w in self.worlds.iter().take(ROWS - 1) {
                    let st = if self.selected_world.as_deref() == Some(w.as_str()) {
                        SELECTED
                    } else {
                        ACTIVE
                    };
                    push_row(w, "Local save", st);
                }
                push_row("Back", "", ACTIVE);
            }
            Page::Servers => {
                out.title = Text::new("Saved servers");
                out.description = Text::new("Manage multiplayer bookmarks.");
                for (i, s) in self.prefs.servers.iter().take(ROWS - 2).enumerate() {
                    let st = if self.prefs.server == Some(i) {
                        SELECTED
                    } else {
                        ACTIVE
                    };
                    push_row(&s.name, &s.address, st);
                }
                push_row("Add server", "Enter host[:port]", ACTIVE);
                push_row("Back", "", ACTIVE);
            }
            Page::Settings => {
                out.title = Text::new("Settings");
                out.description = Text::new("Input and launcher preferences.");
                push_row(
                    "Swap A and B",
                    if self.prefs.settings.swap_ab { "On" } else { "Off" },
                    if self.prefs.settings.swap_ab { SELECTED } else { ACTIVE },
                );
                push_row(
                    "Swap X and Y",
                    if self.prefs.settings.swap_xy { "On" } else { "Off" },
                    if self.prefs.settings.swap_xy { SELECTED } else { ACTIVE },
                );
                push_row(
                    "GamePad touch",
                    if self.prefs.settings.touch { "On" } else { "Off" },
                    if self.prefs.settings.touch { SELECTED } else { ACTIVE },
                );
                push_row("Back", "", ACTIVE);
            }
            Page::AgentControl => {
                out.title = Text::new("Agent Control");
                let ip = horizon_client_platform::cafe_net::assigned_ipv4()
                    .map(|ip| format!("{ip}"))
                    .unwrap_or_else(|_| "offline".into());
                let mcp_status = if self.mcp_service.is_some() {
                    format!("Native MCP ready ({ip})")
                } else {
                    format!("MCP vault uninitialized ({ip})")
                };
                out.description = Text::new(&mcp_status);
                if self.mcp_service.is_none() {
                    push_row("Initialize Agent Control", "Create local MCP vault on SD", ACTIVE);
                } else {
                    push_row("Agent Control Active", &format!("Listening on {ip}"), SELECTED);
                }
                push_row("Back", "Return to Play", ACTIVE);
            }
            Page::Progress => {
                if let Ok(g) = self.progress.lock() {
                    out.title = Text::new(if g.title.is_empty() { "Working..." } else { &g.title });
                    if let Some(err) = &g.error {
                        out.description = Text::new(&format!("Failed: {err}"));
                        push_row("Back", "Return to menu", ACTIVE);
                    } else {
                        out.description = Text::new(&g.detail);
                        push_row(&g.bar_text(), &g.size_text(), SELECTED);
                        push_row("Please wait...", "Do not power off the Wii U", DISABLED);
                    }
                }
            }
            Page::About => {
                out.title = Text::new("About Horizon Wii U");
                out.description =
                    Text::new("Horizon Night standalone launcher with version-agnostic engine contract.");
                push_row("Engine contract", "engines/<id>/engine.json v1", DISABLED);
                push_row(
                    "Discovered engines",
                    &format!("{} installed", self.engines.len()),
                    DISABLED,
                );
                push_row("Back", "", ACTIVE);
            }
        }
    }

    fn handle_command(&mut self, command: u8, index: u8, input: &str) {
        if self.page == Page::Microsoft {
            if command == TICK {
                let _ = self.online.tick();
                return;
            }
            if command == SHUTDOWN {
                self.online.shutdown();
                self.media.shutdown();
                return;
            }
            if self.online.command(command, index, input) {
                self.page = Page::Profiles;
            }
            return;
        }
        match command {
            OPEN_PROFILES => self.page = Page::Profiles,
            OPEN_LIBRARY => {
                self.refresh_worlds();
                self.page = Page::Library;
            }
            OPEN_VERSIONS => {
                self.refresh_engines();
                if !hub::sigpatches_installed() && !self.sigpatches_modal_dismissed {
                    self.sigpatches_reboot_only = false;
                    self.scroll_y = 0;
                    self.page = Page::SigpatchesModal;
                } else {
                    self.page = Page::Versions;
                }
            }
            OPEN_MODS => {
                self.page = Page::Mods;
                self.start_async_mods_fetch();
            }
            CYCLE_ENGINE_PREV => {
                if !self.engines.is_empty() {
                    self.selected_engine = if self.selected_engine == 0 {
                        self.engines.len() - 1
                    } else {
                        self.selected_engine - 1
                    };
                    if let Some(e) = self.active_engine() {
                        let _ = write_selected_engine(&self.base, &e.manifest.id);
                        self.status_note = format!("Selected {}.", e.manifest.display_name);
                    }
                    self.refresh_precompile_status();
                }
            }
            CYCLE_ENGINE_NEXT => {
                if !self.engines.is_empty() {
                    self.selected_engine = (self.selected_engine + 1) % self.engines.len();
                    if let Some(e) = self.active_engine() {
                        let _ = write_selected_engine(&self.base, &e.manifest.id);
                        self.status_note = format!("Selected {}.", e.manifest.display_name);
                    }
                    self.refresh_precompile_status();
                }
            }
            HOME_CTA => {
                self.handle_home_cta();
            }
            OPEN_SETTINGS => self.page = Page::Settings,
            OPEN_AGENT => self.page = Page::AgentControl,
            BACK => {
                self.prompt = TextPrompt::None;
                self.scroll_y = 0;
                if self.page == Page::UpdateModal {
                    self.update_modal_dismissed = true;
                }
                if self.page == Page::SigpatchesModal {
                    self.sigpatches_modal_dismissed = true;
                }
                self.page = match self.page {
                    Page::Worlds | Page::Servers => Page::Library,
                    Page::About => Page::Versions,
                    Page::ModDetail => Page::Mods,
                    _ => Page::Home,
                };
            }
            SCROLL_UP => {
                self.scroll_y = (self.scroll_y - 16).max(0);
            }
            SCROLL_DOWN => {
                self.scroll_y = self.scroll_y.saturating_add(16);
            }
            PAGE_UP => {
                self.scroll_y = (self.scroll_y - 180).max(0);
            }
            PAGE_DOWN => {
                self.scroll_y = self.scroll_y.saturating_add(180);
            }
            REMOVE_MOD => {
                self.handle_remove_mod(usize::from(index));
            }
            MODS_PREV_PAGE => {
                if self.page == Page::Mods {
                    let filtered_len = self.filtered_mods().len();
                    let total_pages = (filtered_len.max(1) + 2) / 3;
                    if total_pages > 1 {
                        self.mods_page = if self.mods_page == 0 {
                            total_pages - 1
                        } else {
                            self.mods_page - 1
                        };
                    }
                }
            }
            MODS_NEXT_PAGE => {
                if self.page == Page::Mods {
                    let filtered_len = self.filtered_mods().len();
                    let total_pages = (filtered_len.max(1) + 2) / 3;
                    if total_pages > 1 {
                        self.mods_page = (self.mods_page + 1) % total_pages;
                    }
                }
            }
            TEXT_ACCEPTED => {
                let text = input.trim();
                match self.prompt {
                    TextPrompt::NewProfile if night_store::identity(text) => {
                        self.prefs.profiles.push(Profile {
                            name: text.to_owned(),
                            identity: text.to_owned(),
                        });
                        self.prefs.profile = self.prefs.profiles.len() - 1;
                        let _ = self.store.commit(&self.prefs);
                    }
                    TextPrompt::NewServerAddress => {
                        if let Some(addr) = night_store::endpoint(text) {
                            self.prefs.servers.push(Server {
                                name: addr.chars().take(24).collect(),
                                address: addr,
                            });
                            let _ = self.store.commit(&self.prefs);
                        }
                    }
                    TextPrompt::ModSearch => {
                        self.mods_search = hub::ascii_fold(text);
                        self.mods_page = 0;
                    }
                    _ => {}
                }
                self.prompt = TextPrompt::None;
            }
            TEXT_CANCELLED | TEXT_UNAVAILABLE => {
                self.prompt = TextPrompt::None;
            }
            ACTIVATE => self.activate(usize::from(index)),
            TICK => {
                let _ = self.online.tick();
                self.poll_background_jobs();
            }
            SHUTDOWN => {
                self.online.shutdown();
                self.media.shutdown();
            }
            _ => {}
        }
    }

    fn activate(&mut self, idx: usize) {
        match self.page {
            Page::Versions => {
                let shown = self.engines.len().min(ROWS - 2);
                if idx < shown {
                    let chosen = self.engines[idx].clone();
                    let cat_entry = self
                        .catalog
                        .as_ref()
                        .and_then(|c| c.engines.iter().find(|e| e.id == chosen.manifest.id))
                        .cloned();
                    let has_update = chosen.has_engine
                        && chosen.manifest.channel != "custom"
                        && cat_entry.as_ref().is_some_and(|ce| {
                            engine_registry::is_newer_version(&ce.engine_version, &chosen.manifest.engine_version)
                        });
                    if !chosen.abi_compatible {
                        self.status_note = "Launcher Update Required for this engine.".to_owned();
                    } else if has_update {
                        if let Some(ce) = cat_entry {
                            self.start_async_engine_download(ce);
                        }
                    } else if chosen.has_engine {
                        self.selected_engine = idx;
                        let _ = write_selected_engine(&self.base, &chosen.manifest.id);
                        self.refresh_precompile_status();
                        self.status_note = format!("Selected {}.", chosen.manifest.display_name);
                        self.page = Page::Home;
                    } else if let Some(ce) = cat_entry {
                        self.start_async_engine_download(ce);
                    }
                } else if idx == shown {
                    if self.wup_has_usb {
                        self.wup_target_usb = !self.wup_target_usb;
                        hub::write_wup_target_usb(&self.base, self.wup_target_usb);
                        let target = if self.wup_target_usb { "USB" } else { "NAND" };
                        self.status_note = format!("WUP install target set to {target}.");
                    } else {
                        self.catalog = hub::fetch_releases_catalog(&self.base);
                        if let Some(cat) = self.catalog.clone() {
                            if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION)
                                && !cat.launcher.download_url.is_empty()
                            {
                                self.start_async_launcher_update(cat.launcher);
                                return;
                            } else {
                                self.refresh_engines();
                                self.status_note = format!("Catalog refreshed (v{} up to date).", hub::LAUNCHER_VERSION);
                            }
                        } else {
                            self.status_note = "Offline: could not reach releases-v1.json.".to_owned();
                        }
                        self.page = Page::Home;
                    }
                } else {
                    if let Some(active) = self.active_engine().cloned() {
                        if active.wup_installed {
                            if let Some(tid) = active.manifest.parsed_title_id() {
                                let urc = unsafe { horizon_wup_uninstall_title(tid) };
                                if urc == 0 {
                                    self.status_note = format!(
                                        "Uninstalled {} WUP title (worlds/mods/assets kept on SD).",
                                        active.manifest.display_name
                                    );
                                    self.refresh_engines();
                                } else {
                                    self.status_note =
                                        format!("WUP uninstall failed (rc=0x{:08x}).", urc as u32);
                                }
                                return;
                            }
                        }
                    }
                    self.page = Page::About;
                }
            }
            Page::Mods => {
                let filtered: Vec<hub::CatalogModEntry> = self.filtered_mods().into_iter().cloned().collect();
                let per_page = 3usize;
                let total_pages = (filtered.len().max(1) + per_page - 1) / per_page;
                let page = self.mods_page.min(total_pages.saturating_sub(1));
                let page_items: Vec<hub::CatalogModEntry> =
                    filtered.into_iter().skip(page * per_page).take(per_page).collect();
                let shown = if self.mods_fetching || page_items.is_empty() { 1 } else { page_items.len() };
                if !self.mods_fetching && !page_items.is_empty() && idx < page_items.len() {
                    self.selected_mod = Some(page_items[idx].clone());
                    self.scroll_y = 0;
                    self.page = Page::ModDetail;
                } else if idx == shown {
                    self.prompt = TextPrompt::ModSearch;
                } else if idx == shown + 1 {
                    if total_pages > 1 {
                        self.mods_page = (page + 1) % total_pages;
                    }
                } else {
                    self.page = Page::Home;
                }
            }
            Page::SigpatchesModal => {
                if idx == 0 {
                    if self.sigpatches_reboot_only {
                        report("Horizon Night: user confirmed Wii U reboot for sigpatches");
                        self.media.shutdown();
                        unsafe { horizon_wiiu_audio_shutdown() };
                        let rc = unsafe { horizon_wiiu_reboot_console() };
                        if rc != 0 {
                            unsafe { horizon_wiiu_audio_claim() };
                            self.status_note =
                                "Please restart your Wii U manually to activate sigpatches."
                                    .to_owned();
                        } else {
                            self.status_note = "Restarting Wii U into Aroma...".to_owned();
                        }
                        self.sigpatches_modal_dismissed = true;
                        self.page = Page::Home;
                    } else {
                        self.sigpatches_modal_dismissed = true;
                        self.start_async_sigpatches_install();
                    }
                } else {
                    self.sigpatches_modal_dismissed = true;
                    self.page = Page::Home;
                }
            }
            Page::UpdateModal => {
                if idx == 0 {
                    if let Some(cat) = self.catalog.clone() {
                        if engine_registry::is_newer_version(&cat.launcher.version, hub::LAUNCHER_VERSION)
                            && !cat.launcher.download_url.is_empty()
                        {
                            self.update_modal_dismissed = true;
                            self.start_async_launcher_update(cat.launcher);
                            return;
                        }
                        for e in &self.engines {
                            if e.has_engine && e.manifest.channel != "custom" {
                                if let Some(ce) = cat.engines.iter().find(|ce| {
                                    ce.id == e.manifest.id
                                        && engine_registry::is_newer_version(&ce.engine_version, &e.manifest.engine_version)
                                }) {
                                    self.update_modal_dismissed = true;
                                    self.start_async_engine_download(ce.clone());
                                    return;
                                }
                            }
                        }
                    }
                    self.update_modal_dismissed = true;
                    self.page = Page::Home;
                } else {
                    self.update_modal_dismissed = true;
                    self.page = Page::Home;
                }
            }
            Page::ModDetail => {
                if idx == 0 {
                    if let (Some(eng), Some(m)) = (self.active_engine().cloned(), self.selected_mod.clone()) {
                        if m.installed {
                            self.uninstall_mod_by_id(&eng.manifest.id, &m.id, &m.name);
                        } else {
                            self.start_async_mod_install(eng.manifest.id, m);
                        }
                    }
                } else {
                    self.page = Page::Mods;
                }
            }
            Page::Profiles => {
                let n = self.prefs.profiles.len().min(3);
                if idx < n {
                    let _ = self.online.offline();
                    self.prefs.profile = idx;
                    let _ = self.store.commit(&self.prefs);
                    self.page = Page::Home;
                } else if idx == n {
                    self.prompt = TextPrompt::NewProfile;
                } else if idx == n + 1 {
                    self.online.open();
                    self.page = Page::Microsoft;
                } else {
                    self.page = Page::Home;
                }
            }
            Page::Library => match idx {
                0 => self.page = Page::Worlds,
                1 => self.page = Page::Servers,
                2 => {
                    self.selected_world = None;
                    self.page = Page::Home;
                }
                3 => {
                    self.refresh_engines();
                    self.refresh_worlds();
                    self.status_note = format!("Rescanned: {} engine(s).", self.engines.len());
                    self.page = Page::Home;
                }
                _ => self.page = Page::Home,
            },
            Page::Worlds => {
                let shown = self.worlds.len().min(ROWS - 1);
                if idx < shown {
                    self.selected_world = Some(self.worlds[idx].clone());
                    self.page = Page::Home;
                } else {
                    self.page = Page::Library;
                }
            }
            Page::Servers => {
                let n = self.prefs.servers.len().min(ROWS - 2);
                if idx < n {
                    self.prefs.server = Some(idx);
                    let _ = self.store.commit(&self.prefs);
                    self.page = Page::Home;
                } else if idx == n {
                    self.prompt = TextPrompt::NewServerAddress;
                } else {
                    self.page = Page::Library;
                }
            }
            Page::Settings => {
                match idx {
                    0 => self.prefs.settings.swap_ab = !self.prefs.settings.swap_ab,
                    1 => self.prefs.settings.swap_xy = !self.prefs.settings.swap_xy,
                    2 => self.prefs.settings.touch = !self.prefs.settings.touch,
                    _ => {
                        self.page = Page::Home;
                        return;
                    }
                }
                let _ = self.store.commit(&self.prefs);
            }
            Page::AgentControl => {
                if idx == 0 && self.mcp_service.is_none() {
                    self.try_start_mcp();
                } else {
                    self.page = Page::Home;
                }
            }
            Page::Progress => {
                let can_exit = self.progress.lock().map(|g| !g.active).unwrap_or(true);
                if can_exit {
                    self.page = Page::Home;
                }
            }
            Page::About => self.page = Page::Versions,
            Page::Home | Page::Microsoft => self.page = Page::Home,
        }
    }

    fn uninstall_mod_by_id(&mut self, engine_id: &str, mod_id: &str, mod_name: &str) {
        match hub::remove_mod_from_engine(&self.base, engine_id, mod_id) {
            Ok(_) => {
                for entry in &mut self.catalog_mods {
                    if entry.id == mod_id {
                        entry.installed = false;
                    }
                }
                if let Some(sel) = &mut self.selected_mod {
                    if sel.id == mod_id {
                        sel.installed = false;
                    }
                }
                self.status_note = format!("Removed {mod_name}.");
                self.refresh_precompile_status();
                report(&format!("Horizon Night: uninstalled mod {mod_id} from {engine_id}"));
            }
            Err(e) => {
                self.status_note = format!("Remove failed: {e}");
                report(&format!("Horizon Night: uninstall mod {mod_id} failed: {e}"));
            }
        }
    }

    fn handle_remove_mod(&mut self, idx: usize) {
        let Some(eng) = self.active_engine().cloned() else {
            return;
        };
        match self.page {
            Page::Mods => {
                let filtered: Vec<hub::CatalogModEntry> =
                    self.filtered_mods().into_iter().cloned().collect();
                let per_page = 3usize;
                let total_pages = (filtered.len().max(1) + per_page - 1) / per_page;
                let page = self.mods_page.min(total_pages.saturating_sub(1));
                let page_items: Vec<hub::CatalogModEntry> = filtered
                    .into_iter()
                    .skip(page * per_page)
                    .take(per_page)
                    .collect();
                if let Some(m) = page_items.get(idx) {
                    if m.installed {
                        self.uninstall_mod_by_id(&eng.manifest.id, &m.id, &m.name);
                    }
                }
            }
            Page::ModDetail => {
                if let Some(m) = self.selected_mod.clone() {
                    if m.installed {
                        self.uninstall_mod_by_id(&eng.manifest.id, &m.id, &m.name);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_home_cta(&mut self) {
        let Some(engine) = self.active_engine().cloned() else {
            self.page = Page::Versions;
            return;
        };
        if !engine.abi_compatible {
            self.status_note = "Launcher Update Required for this engine.".to_owned();
            return;
        }
        if !engine.has_engine {
            if let Some(cat_entry) = self
                .catalog
                .as_ref()
                .and_then(|c| c.engines.iter().find(|e| e.id == engine.manifest.id))
                .cloned()
            {
                self.start_async_engine_download(cat_entry);
            } else {
                self.status_note = "Engine not in catalog; drop engine.json + .rpx in engines/.".to_owned();
            }
            return;
        }
        if !engine.has_data {
            self.start_async_asset_prepare(engine.manifest.minecraft_version);
            return;
        }
        if !engine.has_sounds {
            self.start_async_sound_download(engine.manifest.minecraft_version);
            return;
        }
        if self.mods_need_precompile > 0 {
            self.start_async_mod_precompile(engine.manifest.id, self.mods_need_precompile);
            return;
        }
    }

    fn launch_selected(&mut self) -> i32 {
        report("Horizon Night: launch_selected() start");
        let Some(engine) = self.active_engine().cloned() else {
            report("Horizon Night: cannot launch, no engines discovered");
            return RESOURCES;
        };
        report(&format!(
            "Horizon Night: launch target id={} rpx_rel={} has_engine={} has_data={} abi_ok={}",
            engine.manifest.id,
            engine.engine_rpx_rel,
            engine.has_engine,
            engine.has_data,
            engine.abi_compatible
        ));
        if !engine.abi_compatible {
            self.status_note = "Launcher Update Required".to_owned();
            report("Horizon Night: Launcher Update Required");
            return RESOURCES;
        }
        if !engine.is_ready() {
            report(&format!(
                "Horizon Night: engine {} not ready ({})",
                engine.manifest.id,
                engine.status_detail()
            ));
            return RESOURCES;
        }
        // Gate P3: Run pulley32be WASM precompiler on a 2 MiB worker thread so
        // Cranelift / ZIP inflation never overflows the small CafeOS main-thread stack.
        let pre_base = self.base.clone();
        let pre_id = engine.manifest.id.clone();
        let pre = std::thread::Builder::new()
            .name("night-precompile".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                hub::spread_worker_core(0);
                wasm_precompile::precompile_engine_mods(&pre_base, &pre_id)
            })
            .ok()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        report(&format!(
            "Horizon Night pulley32be precompile ({}): scanned={} compiled={} cached={} errors={}",
            engine.manifest.id,
            pre.scanned,
            pre.compiled,
            pre.cached,
            pre.errors.len()
        ));
        for err in &pre.errors {
            report(&format!("Horizon Night pulley32be warn: {err}"));
        }
        hub::sync_mods_to_horizon_mods(&self.base, &engine.manifest.id);
        report("Horizon Night: launch step sync_mods_to_horizon_mods done");
        let (prof_name, prof_id, online_id) = self.active_profile();
        let launcher_rel = "wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";
        let c_root = CString::new(self.base.to_string_lossy().as_ref()).unwrap();
        let c_ver = CString::new(engine.manifest.minecraft_version.as_str()).unwrap();
        let c_eng = CString::new(engine.engine_rpx_rel.as_str()).unwrap();
        let c_lch = CString::new(launcher_rel).unwrap();
        let c_pn = CString::new(prof_name.as_str()).unwrap();
        let c_pi = CString::new(prof_id.as_str()).unwrap();
        let c_inst = CString::new(self.prefs.instance.as_str()).unwrap();
        let c_world = self
            .selected_world
            .as_deref()
            .and_then(|w| CString::new(w).ok());
        let c_token = online_id
            .as_ref()
            .and_then(|id| CString::new(id.access_token()).ok());

        let w_rc = unsafe {
            horizon_wiiu_write_launch_ticket(
                c_root.as_ptr(),
                c_ver.as_ptr(),
                c_eng.as_ptr(),
                c_lch.as_ptr(),
                c_pn.as_ptr(),
                c_pi.as_ptr(),
                c_inst.as_ptr(),
                c_world.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                std::ptr::null(),
                c_token.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            )
        };
        report(&format!("Horizon Night: launch step ticket written rc={w_rc}"));
        if w_rc != 0 {
            self.status_note = format!("Failed to write launch ticket (rc={w_rc}).");
            return FAILED;
        }
        Self::stage_bundled_tts_lingware(&self.base);
        // Stop background media worker and release CafeOS sndcore2 (AXQuit) cleanly
        // before Aroma chain-loads the engine RPX.
        self.media.shutdown();
        unsafe { horizon_wiiu_audio_shutdown() };
        if engine.wup_installed {
            if let Some(tid) = engine.manifest.parsed_title_id() {
                report(&format!(
                    "Horizon Night: launch step SYSLaunchTitle({tid:016x}) for {}",
                    engine.manifest.display_name
                ));
                let rc = unsafe { horizon_wup_launch_title(tid) };
                if rc == 0 {
                    return AROMA_HANDOFF;
                }
                unsafe { horizon_wiiu_audio_claim() };
                self.status_note = format!(
                    "WUP launch failed (rc={rc}) for {}.",
                    engine.manifest.display_name
                );
                return FAILED;
            }
        }
        report(&format!(
            "Horizon Night: launch step pre-launch cleanup done -> calling RL_LaunchHomebrew({})",
            engine.engine_rpx_rel
        ));
        let rc = unsafe { horizon_wiiu_aroma_launch_rpx(c_eng.as_ptr()) };
        report(&format!(
            "Horizon Night: launch step RL_LaunchHomebrew({}) rc={rc}",
            engine.engine_rpx_rel
        ));
        if rc == 0 {
            return AROMA_HANDOFF;
        }
        unsafe { horizon_wiiu_audio_claim() };
        if rc == -1001 {
            // homebrew_rpx_loader absent (e.g. Cemu): return cleanly to Home with ticket ready.
            self.status_note = format!(
                "Ticket ready for {} (boot engine RPX directly in Cemu).",
                engine.manifest.display_name
            );
            RETURNED
        } else {
            self.status_note = format!(
                "Engine launch failed (RPXLoader rc={rc}) for {}.",
                engine.manifest.display_name
            );
            FAILED
        }
    }
}

fn state() -> &'static Mutex<Box<NightLauncherState>> {
    static STATE: OnceLock<Mutex<Box<NightLauncherState>>> = OnceLock::new();
    STATE.get_or_init(|| {
        let base = PathBuf::from(app_root());
        // Construct NightLauncherState on a 2 MiB worker thread so it never overflows
        // the small CafeOS main-thread stack during boot.
        let boxed = std::thread::Builder::new()
            .name("night-init".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || Box::new(NightLauncherState::new(base)))
            .ok()
            .and_then(|h| h.join().ok())
            .unwrap_or_else(|| Box::new(NightLauncherState::new(PathBuf::from(app_root()))));
        Mutex::new(boxed)
    })
}

#[no_mangle]
pub unsafe extern "C" fn horizon_night_local(
    output: *mut LocalMenu,
    command: u8,
    index: u8,
    input: *const u8,
    len: usize,
) {
    if output.is_null() || input.is_null() || len > 1024 {
        return;
    }
    let Ok(text) = std::str::from_utf8(std::slice::from_raw_parts(input, len)) else {
        return;
    };
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    guard.handle_command(command, index, text);
    guard.fill_menu(&mut *output);
}

#[no_mangle]
pub extern "C" fn horizon_hosted_game_run() -> i32 {
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    guard.launch_selected()
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NightMediaOverlay {
    pub icon_mask: u8,
    pub is_detail: u8,
    pub shot_count: u8,
    pub shot_base: u8,
    pub shot_mask: u16,
    pub _pad: u16,
}

#[no_mangle]
pub unsafe extern "C" fn horizon_night_poll_media(
    out_overlay: *mut NightMediaOverlay,
    scroll_y: i32,
    upload_cb: unsafe extern "C" fn(u32, u32, u32, u32, *const u8),
) {
    if out_overlay.is_null() {
        return;
    }
    let Ok(mut guard) = state().try_lock() else {
        *out_overlay = NightMediaOverlay::default();
        return;
    };
    let fresh_cat = guard
        .catalog_bg
        .try_lock()
        .ok()
        .and_then(|mut bg| bg.take());
    if let Some(cat) = fresh_cat {
        guard.catalog = Some(cat);
    }
    let mut overlay = NightMediaOverlay::default();
    match guard.page {
        Page::Mods => {
            let per_page = 3usize;
            let page = guard.mods_page;
            let urls: Vec<String> = guard
                .filtered_mods()
                .into_iter()
                .skip(page * per_page)
                .take(per_page)
                .map(|m| m.icon_url.clone())
                .collect();
            let u0 = urls.first().map(String::as_str).unwrap_or("");
            let u1 = urls.get(1).map(String::as_str).unwrap_or("");
            let u2 = urls.get(2).map(String::as_str).unwrap_or("");
            let (mask, _) = guard.media.sync_slots([u0, u1, u2], &[], 0, upload_cb);
            overlay.icon_mask = mask;
        }
        Page::ModDetail => {
            overlay.is_detail = 1;
            if let Some(m) = guard.selected_mod.clone() {
                let total = m.screenshots.len().min(255);
                // If a mod has > 12 screenshots, slide the 12-slot window along scroll_y.
                let shot_base = if total > mod_media::MAX_SHOT_SLOTS {
                    let row_est = (scroll_y.max(0) as usize) / 210;
                    let approx_idx = row_est.saturating_mul(2);
                    approx_idx.min(total - mod_media::MAX_SHOT_SLOTS) & !1usize
                } else {
                    0
                };
                let (mask, shot_mask) = guard.media.sync_slots(
                    [m.icon_url.as_str(), "", ""],
                    &m.screenshots,
                    shot_base,
                    upload_cb,
                );
                overlay.icon_mask = mask & 1;
                overlay.shot_count = total as u8;
                overlay.shot_base = shot_base as u8;
                overlay.shot_mask = shot_mask;
            }
        }
        _ => {}
    }
    *out_overlay = overlay;
}

#[no_mangle]
pub extern "C" fn horizon_night_mcp_tick(_on_home: bool) -> bool {
    false
}
