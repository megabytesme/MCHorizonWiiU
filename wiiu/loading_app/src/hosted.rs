//! Game side of the launcher-owned Cafe session.
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use super::{CafeLoadingStatus, CafeRunOutcome, Gx2LoadingPresenter, LoadingHost, cafe_app_root};

unsafe extern "C" {
    fn horizon_gx2_profile_checkpoint_session();
    fn horizon_gx2_profile_begin_trial(mode: u32) -> bool;
    fn horizon_gx2_profile_end_trial(path: *const std::ffi::c_char) -> bool;
}

#[path = "night_mcp.rs"]
pub(super) mod mcp;

#[path = "local_wire.rs"]
mod local_wire;
#[path = "night_menu.rs"]
mod night_menu;
pub(super) use night_menu::BenchmarkOutcome;
#[path = "night_online.rs"]
mod night_online;
#[path = "night_store.rs"]
mod night_store;

// C/Pregame consume these statuses only after the native game and renderer drop.
const RETURNED: i32 = 0;
const SAVED: i32 = 1;
const RESOURCES: i32 = 2;
const FAILED: i32 = 3;
const OS_SAVE_FAILED: i32 = 4;

static MOB_SEED: OnceLock<horizon_client::game::NightMobSeedOwner> = OnceLock::new();

fn clear_parked_mob_seed() {
    if let Some(owner) = MOB_SEED.get() {
        owner.clear();
    }
}

fn mob_seed_request(
    launch: &night_menu::Launch,
) -> Option<Arc<horizon_client::game::CafeMobSeedRequest>> {
    if launch.world.is_none()
        || launch.server.is_some()
        || launch.benchmark.is_some()
        || !Path::new(cafe_app_root()).join("mob-data-warm.enable").is_file()
    {
        clear_parked_mob_seed();
        return None;
    }
    let owner = MOB_SEED.get_or_init(Default::default);
    Some(Arc::new(owner.begin(launch.resources.clone())))
}

#[cfg(feature = "stock-hud-seed")]
static STOCK_HUD: OnceLock<horizon_client::hud::stock_seed::NightStockHudOwner> = OnceLock::new();

#[cfg(feature = "stock-hud-seed")]
fn clear_parked_stock_hud() {
    if let Some(owner) = STOCK_HUD.get() {
        owner.clear_parked();
    }
}

#[cfg(feature = "stock-hud-seed")]
fn stock_hud_request(launch: &night_menu::Launch) -> Option<Arc<horizon_client::game::CafeStockHudRequest>> {
    let app = Path::new(cafe_app_root());
    let receipt = app.join(".local/installed-stock-hud.json");
    if launch.world.is_none()
        || launch.server.is_some()
        || launch.benchmark.is_some()
        || !app.join("stock-hud-seed.enable").is_file()
        || !receipt.is_file()
    {
        clear_parked_stock_hud();
        return None;
    }
    let request = horizon_client::game::CafeStockHudRequest::new(
        STOCK_HUD.get_or_init(Default::default),
        launch.resources.clone(),
        receipt,
    )
    .with_warm_replay(app.join("stock-hud-warm.enable").is_file());
    Some(Arc::new(request))
}

// Optional command and reply bit shared with pregame/src/cafe.rs. The
// fixed LocalMenu layout and the frozen host's existing modes stay intact.
const POLL_AGENT_QUIT: u8 = 15;
const AGENT_QUIT_REQUESTED: u8 = 8;

struct NativeFiles;

impl night_menu::GameFiles for NativeFiles {
    fn world_tree_safe(&self, saves: &Path, folder: &str) -> bool {
        horizon_client::title::world_management::symlinks(saves, folder)
            .is_ok_and(|links| links.is_empty())
    }

    fn world(
        &self,
        path: &Path,
        identity: &str,
        online_uuid: Option<u128>,
    ) -> Option<night_menu::World> {
        use horizon_client::save::{self, Level, SessionLock};
        let Some(level) = Level::read_summary(path) else {
            return Some(night_menu::World {
                name: path.file_name()?.to_str()?.to_owned(),
                detail: "Unreadable world metadata".into(),
                unavailable: Some("Open recovery in the game menu"),
            });
        };
        let unavailable = if SessionLock::is_locked(path) {
            Some("World is locked or inaccessible")
        } else if save::incompatible_version(path).is_some() {
            Some("Incompatible save version")
        } else if save::newer_data_version_message(path).is_some() {
            Some("Saved in a newer Minecraft version (cannot open without corruption)")
        } else if save::needs_file_fixes(path) || save::downgraded_from(path).is_some() {
            Some("Open in the game menu for upgrade or backup")
        } else if !horizon_client::game::hosted_world_profile_matches(
            level.player_uuid,
            identity,
            online_uuid,
        ) {
            Some("Select the world's owner profile")
        } else {
            None
        };
        let mode = if level.hardcore {
            "Hardcore"
        } else {
            match level.mode() {
                1 => "Creative",
                2 => "Adventure",
                3 => "Spectator",
                _ => "Survival",
            }
        };
        let version = horizon_client::game::hosted_world_version(path)
            .unwrap_or_else(|| "Version unknown".into());
        Some(night_menu::World {
            name: level.name,
            detail: format!("{mode} / {version}"),
            unavailable,
        })
    }
}

fn local_service() -> &'static Mutex<night_menu::LocalService<NativeFiles>> {
    static LOCAL: OnceLock<Mutex<night_menu::LocalService<NativeFiles>>> = OnceLock::new();
    LOCAL.get_or_init(|| {
        Mutex::new(night_menu::LocalService::new(
            Path::new(cafe_app_root()).to_owned(),
            night_menu::ResourcePin {
                version: env!("HORIZON_NIGHT_MINECRAFT"),
                schema: env!("HORIZON_NIGHT_PREP_SCHEMA")
                    .parse()
                    .expect("verified resource schema"),
                client: env!("HORIZON_NIGHT_CLIENT_JAR"),
                server: env!("HORIZON_NIGHT_SERVER_JAR"),
                exporter: env!("HORIZON_NIGHT_EXPORTER"),
            },
            NativeFiles,
            &[
                ("Horizon source", env!("HORIZON_NIGHT_UPSTREAM")),
                ("Wii U client", env!("HORIZON_NIGHT_CLIENT")),
                ("Wii U patch series", env!("HORIZON_NIGHT_PATCH")),
                ("Builder", env!("HORIZON_NIGHT_BUILDER")),
                ("Prepared Minecraft", env!("HORIZON_NIGHT_MINECRAFT")),
                ("Application", "Horizon Night / Wii U"),
                ("Build input SHA-256", env!("HORIZON_NIGHT_BUILD_ID")),
            ],
        ))
    })
}

#[no_mangle]
pub unsafe extern "C" fn horizon_night_local(
    output: *mut local_wire::LocalMenu,
    command: u8,
    index: u8,
    input: *const u8,
    len: usize,
) {
    if output.is_null() || input.is_null() || len > 1024 {
        return;
    }
    let Ok(input) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(input, len) }) else {
        return;
    };
    if command == local_wire::SHUTDOWN {
        #[cfg(feature = "stock-hud-seed")]
        if let Some(owner) = STOCK_HUD.get() {
            owner.shutdown();
        }
        local_service()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown();
        mcp::horizon_night_mcp_shutdown();
        return;
    }
    if command == POLL_AGENT_QUIT {
        let mut reply = local_wire::LocalMenu::default();
        if mcp::take_close() {
            reply.mode = AGENT_QUIT_REQUESTED;
        }
        unsafe { output.write(reply) };
        return;
    }
    let agent_menu = command == local_wire::OPEN_AGENT || mcp::menu_open();
    let profile_changed = command == local_wire::TICK && !agent_menu && mcp::poll_profile();
    let mut service = local_service().lock().unwrap_or_else(|e| e.into_inner());
    if command == local_wire::TICK {
        if !service.tick() && !agent_menu && !profile_changed {
            let mut unchanged = local_wire::LocalMenu::default();
            unchanged.mode = local_wire::NO_UPDATE;
            unsafe { output.write(unchanged) };
            return;
        }
    } else if command != 0 && !agent_menu {
        let time = std::time::Instant::now();
        service.command(command, index, input);
        if option_env!("HORIZON_NIGHT_ACCOUNT_FIXTURE").is_some()
            && command == local_wire::TEXT_ACCEPTED
        {
            let ms = time.elapsed().as_millis().min(u32::MAX as u128) as u32;
            unsafe {
                super::OSReport(
                    c"Horizon Night fixture keyboard operation: %u ms\n".as_ptr(),
                    ms,
                );
            }
        }
    }
    let model = service.model();
    drop(service);
    let model = if agent_menu {
        mcp::local_menu(command, index, model).unwrap_or(model)
    } else {
        model
    };
    unsafe { output.write(model) };
}

/// The RPX calls this synchronously on the foreground thread. The caller has
/// released the Night HUD and lends the same ProcUI pump and WHB context.
#[no_mangle]
pub extern "C" fn horizon_hosted_game_run() -> i32 {
    let (launch, startup) = match mcp::take_launch() {
        Ok(Some(remote)) => (remote.launch, remote.startup),
        Ok(None) => match local_service()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .launch()
        {
            Ok(launch) => (launch, None),
            Err(code) => return i32::from(code),
        },
        Err(mcp::LaunchError::Cancelled) => {
            clear_parked_mob_seed();
            #[cfg(feature = "stock-hud-seed")]
            clear_parked_stock_hud();
            return RETURNED;
        }
        Err(mcp::LaunchError::Failed) => {
            clear_parked_mob_seed();
            #[cfg(feature = "stock-hud-seed")]
            clear_parked_stock_hud();
            return FAILED;
        }
    };
    if let Some(startup) = &startup {
        if startup.poll_cancel() {
            startup.finish(true);
            clear_parked_mob_seed();
            #[cfg(feature = "stock-hud-seed")]
            clear_parked_stock_hud();
            return RETURNED;
        }
    }
    let benchmarking = launch.benchmark.is_some();
    if let Some(run) = &launch.benchmark {
        mcp::benchmark_loading(run.scenario, &run.instance, run.profile);
    }
    let _registration = (!benchmarking).then(mcp::prepare_game);
    if std::env::set_current_dir(&launch.game).is_err() {
        if let Some(startup) = &startup {
            startup.finish(false);
        }
        if benchmarking {
            mcp::benchmark_finished(BenchmarkOutcome::Failed, None, None);
        }
        clear_parked_mob_seed();
        #[cfg(feature = "stock-hud-seed")]
        clear_parked_stock_hud();
        return RESOURCES;
    }
    super::enable_cafe_startup_diagnostics();
    let grouped_opaque = Path::new(cafe_app_root())
        .join("gx2-grouped-opaque.enable")
        .is_file();
    horizon_client::mesher::group_parts(grouped_opaque);
    if grouped_opaque {
        unsafe { super::OSReport(c"Horizon GX2 grouped opaque mesher enabled\n".as_ptr()) };
    }
    horizon_client_platform::cafe_memory::report("hosted.before_game");
    #[cfg(feature = "stock-hud-seed")]
    let stock_hud = stock_hud_request(&launch);
    let mob_seed = mob_seed_request(&launch);
    let result = run(
        launch,
        startup.clone(),
        mob_seed.clone(),
        #[cfg(feature = "stock-hud-seed")]
        stock_hud.clone(),
    );
    if benchmarking && result != RETURNED {
        mcp::benchmark_finished(BenchmarkOutcome::Failed, None, None);
    }
    mcp::withdraw();
    let restored_cwd = std::env::set_current_dir(cafe_app_root());
    if let Some(request) = &mob_seed {
        request.finish(result == SAVED && restored_cwd.is_ok());
    }
    #[cfg(feature = "stock-hud-seed")]
    if let Some(stock_hud) = &stock_hud {
        stock_hud.finish(result == SAVED && restored_cwd.is_ok());
    }
    if let Err(error) = restored_cwd {
        log::error!("Cafe did not restore the launcher working directory: {error}");
    }
    horizon_client_platform::cafe_memory::report("hosted.after_game_drop");
    // The foreground thread still owns the recorder. Save the last played
    // session before Night's presentation cadence can fill the ring again.
    unsafe { horizon_gx2_profile_checkpoint_session() };
    if let Some(startup) = &startup {
        startup.finish(matches!(result, RETURNED | SAVED));
    }
    result
}

// This guard must outlive the job owners, hosted game and GX2 presenter.
struct BenchmarkCapture {
    profile: night_menu::BenchmarkProfile,
    active: bool,
}

impl BenchmarkCapture {
    fn begin(profile: night_menu::BenchmarkProfile) -> Option<Self> {
        unsafe { horizon_gx2_profile_begin_trial(profile as u32) }.then(|| Self {
            profile,
            active: true,
        })
    }

    fn publish(mut self, reports: &Path, report: &str) -> Option<String> {
        let stem = Path::new(report).file_stem()?.to_str()?;
        let id = format!("{stem}-{}.hzp", self.profile.label());
        let path = reports.join(&id);
        let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        self.active = false;
        unsafe { horizon_gx2_profile_end_trial(path.as_ptr()) }.then_some(id)
    }
}

impl Drop for BenchmarkCapture {
    fn drop(&mut self) {
        if self.active {
            unsafe { horizon_gx2_profile_end_trial(std::ptr::null()) };
        }
    }
}

fn run(
    launch: night_menu::Launch,
    startup: Option<Arc<mcp::Startup>>,
    mob_seed: Option<Arc<horizon_client::game::CafeMobSeedRequest>>,
    #[cfg(feature = "stock-hud-seed")] stock_hud: Option<Arc<horizon_client::game::CafeStockHudRequest>>,
) -> i32 {
    let mut capture = match launch.benchmark.as_ref().and_then(|bench| bench.profile) {
        Some(profile) => match BenchmarkCapture::begin(profile) {
            Some(capture) => Some(capture),
            None => {
                log::error!("Cafe benchmark capture could not start");
                return FAILED;
            }
        },
        None => None,
    };
    let mut presenter = match unsafe { Gx2LoadingPresenter::new_embedded(32_768) } {
        Ok(presenter) => presenter,
        Err(error) => {
            log::error!("Cafe hosted presenter initialization: {error}");
            return FAILED;
        }
    };
    // Unprofiled benchmarks also keep their existing format and capture.
    if launch.benchmark.is_none() {
        presenter.enable_ordinary_renderer_trials();
    }
    let mut host = LoadingHost::new(&mut presenter);
    #[cfg(feature = "stock-hud-seed")]
    { host.stock_hud = stock_hud; }
    host.mob_seed = mob_seed;
    host.hosted = true;
    host.hosted_benchmark = launch.benchmark.is_some();
    host.hosted_startup = startup;
    host.hosted_swap_ab = launch.swap_ab;
    host.pad_blocked_until_neutral = true;
    unsafe { super::OSReport(c"Horizon Wii U startup: hosted game entry\n".as_ptr()) };
    let mut options = vec![
        "--home".to_owned(),
        cafe_app_root().to_owned(),
        "--resources".to_owned(),
        launch.resources.to_string_lossy().into_owned(),
        "--name".to_owned(),
        launch.player,
    ];
    if let Some(world) = launch.world {
        world.append_args(&mut options);
    }
    if let Some(server) = launch.server {
        options.extend(["--quickPlayMultiplayer".into(), server]);
    }
    if let Some(benchmark) = &launch.benchmark {
        options.extend(["--benchmark".into(), benchmark.scenario.into()]);
    }
    if host
        .hosted_startup
        .as_ref()
        .is_some_and(|startup| startup.poll_cancel())
    {
        return RETURNED;
    }
    let outcome = horizon_client::entry::run_hosted_cafe(
        &mut host,
        options,
        [!launch.swap_ab, !launch.swap_xy],
        launch.identity.as_ref().map(|identity| {
            horizon_client::auth::AuthSession::new(
                &identity.name,
                identity.id.0,
                identity.access_token(),
            )
        }),
    );
    if host.hosted_exit_save_failed {
        return OS_SAVE_FAILED;
    }
    if let Err(error) = &outcome {
        log::error!("Cafe hosted game error: {error}");
        return FAILED;
    }
    if host.failure.is_some()
        || matches!(&outcome, Ok(CafeRunOutcome::Loading(session))
            if session.status() == CafeLoadingStatus::Failed)
    {
        return FAILED;
    }
    if let Some(benchmark) = launch.benchmark {
        let mut outcome = host.hosted_benchmark_outcome;
        let mut report = None;
        if let Some(path) = &host.hosted_benchmark_report {
            if let Err(error) = publish_benchmark(path, &benchmark.reports) {
                log::error!("Cafe benchmark report remains in the isolated game folder: {error}");
                outcome = BenchmarkOutcome::Failed;
            } else {
                report = path.file_name().and_then(|name| name.to_str());
            }
        }
        let report = report.map(str::to_owned);
        drop(host);
        drop(presenter);
        let profile_capture = capture
            .take()
            .and_then(|capture| capture.publish(&benchmark.reports, report.as_deref()?));
        if benchmark.profile.is_some() && report.is_some() && profile_capture.is_none() {
            log::error!("Cafe benchmark report was saved without its GX2 capture");
            outcome = BenchmarkOutcome::Failed;
        }
        local_service()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .benchmark_finished(&benchmark, outcome, report.as_deref());
        mcp::benchmark_finished(outcome, report.as_deref(), profile_capture.as_deref());
        return RETURNED;
    }
    if host.hosted_saved {
        SAVED
    } else {
        RETURNED
    }
}

fn publish_benchmark(path: &Path, reports: &Path) -> std::io::Result<()> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    match fs::create_dir(reports) {
        Ok(()) => {}
        Err(error)
            if error.kind() == ErrorKind::AlreadyExists
                && fs::symlink_metadata(reports).is_ok_and(|metadata| metadata.is_dir()) => {}
        Err(error) => return Err(error),
    }
    let name = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "missing report name"))?;
    let destination = reports.join(name);
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(Error::new(
            ErrorKind::AlreadyExists,
            "report already exists",
        ));
    }
    fs::rename(path, destination)
}
