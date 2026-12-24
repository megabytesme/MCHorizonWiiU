//! Hosted Cafe wiring. The HTTP workers never hold or access Game.
use super::{
    local_service, local_wire as wire,
    night_menu::{
        BenchmarkOutcome, BenchmarkProfile, BenchmarkRequest, BookmarkRequest, Launch,
        ProfileSelection, TestWorldRequest, BENCHMARK_SCENES,
    },
};
use horizon_wiiu_mcp::{
    oauth::{self, Principal, Scopes},
    protocol::{text_result, Fault},
    router::Backend,
    service::{Policy, Service},
    session::{self, Session},
};
use serde_json::{json, Value};
use crate::cafe_app_root;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[allow(dead_code)]
#[path = "../../../crates/horizon-ctl/src/commands.rs"]
mod commands;
#[path = "night_mcp_menu.rs"]
mod menu;
#[path = "night_startup.rs"]
mod startup;
pub(crate) use startup::Startup;

static HOME: AtomicBool = AtomicBool::new(false);
static LAUNCHER_ALLOWED: AtomicBool = AtomicBool::new(false);
static GAME_ALLOWED: AtomicBool = AtomicBool::new(false);
static REMOTE_LAUNCH: AtomicBool = AtomicBool::new(false);
static NO_AI: AtomicBool = AtomicBool::new(false);
static GAME_NO_AI: AtomicBool = AtomicBool::new(false);
enum LaunchArgs {
    Game(Value),
    Benchmark(BenchmarkRequest),
    Bookmark(BookmarkRequest),
    TestWorld(TestWorldRequest),
}

struct PendingLaunch {
    principal: Principal,
    args: LaunchArgs,
    startup: Option<Arc<Startup>>,
    cancelled: bool,
    dispatched: bool,
}

pub(super) struct RemoteLaunch {
    pub(super) launch: Launch,
    pub(super) startup: Option<Arc<Startup>>,
}

pub(super) enum LaunchError {
    Cancelled,
    Failed,
}

struct BenchmarkRun {
    id: String,
    owner: String,
}

impl BenchmarkRun {
    fn new(principal: &Principal) -> Result<Self, oauth::Error> {
        Ok(Self {
            id: format!("{:032x}", u128::from_be_bytes(oauth::random_bytes()?)),
            owner: principal.client_id.clone(),
        })
    }

    fn matches(&self, expected: &str, owner: &str) -> bool {
        self.id == expected && self.owner == owner
    }
}

struct Benchmark {
    run: Option<BenchmarkRun>,
    scenario: Option<&'static str>,
    instance: Option<String>,
    phase: &'static str,
    report: Option<String>,
    profile: Option<BenchmarkProfile>,
    capture: Option<String>,
    cancel: Option<Principal>,
}

static LAUNCH: Mutex<Option<PendingLaunch>> = Mutex::new(None);
static STARTUP: Mutex<Option<Arc<Startup>>> = Mutex::new(None);
static BENCHMARK: Mutex<Benchmark> = Mutex::new(Benchmark {
    run: None,
    scenario: None,
    instance: None,
    phase: "idle",
    report: None,
    profile: None,
    capture: None,
    cancel: None,
});
static BENCHMARK_CANCEL: AtomicBool = AtomicBool::new(false);

struct PendingProfile {
    principal: Principal,
    profile: ProfileSelection,
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
    reply: mpsc::SyncSender<Result<&'static str, &'static str>>,
}

static PROFILE: Mutex<Option<PendingProfile>> = Mutex::new(None);
static CLOSE: Mutex<Option<PendingClose>> = Mutex::new(None);
const CLOSE_TOOL: &str = "wiiu_close_to_menu";
const PROFILE_UNAVAILABLE: &str = "Profile selection expired or Night left the home page.";

impl PendingProfile {
    fn active(&self) -> bool {
        HOME.load(Ordering::Acquire)
            && launcher_allowed()
            && !self.cancelled.load(Ordering::Acquire)
            && Instant::now() < self.deadline
            && self.principal.is_active()
    }
}

fn discard_profile() {
    if let Some(request) = PROFILE.lock().unwrap().take() {
        let _ = request.reply.send(Err(PROFILE_UNAVAILABLE));
    }
}

pub(super) fn poll_profile() -> bool {
    let mut pending = PROFILE.lock().unwrap();
    let Some(request) = pending.take() else {
        return false;
    };
    // Keep the slot locked through application so a launch cannot preflight
    // using the previous profile. Recheck after waiting for the owner mutex.
    let mut service = local_service().lock().unwrap();
    let result = if request.active() {
        service.select_agent_profile(request.profile, &request.principal)
    } else {
        Err(PROFILE_UNAVAILABLE)
    };
    drop(service);
    let _ = request.reply.send(result);
    true
}

fn select_profile(principal: &Principal, args: &Value, disconnected: &dyn Fn() -> bool) -> Value {
    let requested = args
        .as_object()
        .filter(|args| args.len() == 1)
        .and_then(|args| args.get("id"))
        .and_then(Value::as_str);
    let Some((id, profile)) = requested.and_then(|id| Some((id, ProfileSelection::parse(id)?)))
    else {
        return text_result("An existing Night profile ID is required.", true);
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    let cancelled = Arc::new(AtomicBool::new(false));
    let (reply, result) = mpsc::sync_channel(1);
    let request = PendingProfile {
        principal: principal.clone(),
        profile,
        cancelled: cancelled.clone(),
        deadline,
        reply,
    };
    {
        let launch = LAUNCH.lock().unwrap();
        let mut pending = PROFILE.lock().unwrap();
        if disconnected() || !request.active() {
            return text_result(PROFILE_UNAVAILABLE, true);
        }
        if pending.as_ref().is_some_and(|old| !old.active()) {
            pending.take();
        }
        if launch.is_some() || pending.is_some() {
            return text_result(
                "Night is already starting a game or selecting a profile.",
                true,
            );
        }
        *pending = Some(request);
    }
    while Instant::now() < deadline && !disconnected() {
        match result.recv_timeout(Duration::from_millis(30)) {
            Ok(Ok(state)) => {
                return text_result(&json!({"id": id, "state": state}).to_string(), false)
            }
            Ok(Err(error)) => return text_result(error, true),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    cancelled.store(true, Ordering::Release);
    text_result(PROFILE_UNAVAILABLE, true)
}

struct PendingClose {
    principal: Principal,
    deadline: Instant,
}

impl PendingClose {
    fn active(&self) -> bool {
        HOME.load(Ordering::Acquire)
            && launcher_allowed()
            && Instant::now() < self.deadline
            && self.principal.scopes.contains(Scopes::LAUNCHER_MANAGE)
            && self.principal.is_active()
    }
}

fn queue_close(principal: &Principal, args: &Value, disconnected: &dyn Fn() -> bool) -> Value {
    if !args.as_object().is_some_and(|args| args.is_empty()) {
        return text_result("This tool does not take arguments.", true);
    }
    let request = PendingClose {
        principal: principal.clone(),
        deadline: Instant::now() + Duration::from_secs(3),
    };
    if !request.active() {
        return text_result("Return to idle Night with Agent Control enabled.", true);
    }
    let mut close = CLOSE.lock().unwrap();
    let launch = LAUNCH.lock().unwrap();
    let profile = PROFILE.lock().unwrap();
    if launch.is_some() || profile.is_some() || close.as_ref().is_some_and(PendingClose::active) {
        return text_result("Wait for Night to finish the pending action.", true);
    }
    let service = local_service().lock().unwrap();
    if disconnected() || !request.active() || !service.can_agent_close() {
        return text_result("Return to idle Night before closing Horizon.", true);
    }
    *close = Some(request);
    text_result("Night close requested.", false)
}

pub(super) fn take_close() -> bool {
    let mut close = CLOSE.lock().unwrap();
    let Some(request) = close.take() else {
        return false;
    };
    let launch = LAUNCH.lock().unwrap();
    let profile = PROFILE.lock().unwrap();
    if launch.is_some() || profile.is_some() {
        return false;
    }
    let service = local_service().lock().unwrap();
    if !request.active() || !service.can_agent_close() {
        return false;
    }
    HOME.store(false, Ordering::Release);
    true
}

fn benchmark_state() -> Value {
    benchmark_value(&BENCHMARK.lock().unwrap())
}

fn benchmark_value(state: &Benchmark) -> Value {
    json!({"scenario": state.scenario, "instance": state.instance,
        "phase": state.phase, "report_id": state.report,
        "run_id": state.run.as_ref().map(|run| &run.id),
        "profile": state.profile.map(BenchmarkProfile::label), "capture_id": state.capture,
        "cancel_requested": state.cancel.is_some(),
        "night_home_ready": HOME.load(Ordering::Acquire)})
}

fn benchmark_queued(request: &BenchmarkRequest, run: BenchmarkRun) {
    let mut state = BENCHMARK.lock().unwrap();
    state.run = Some(run);
    state.scenario = Some(request.scenario);
    state.instance = Some(request.instance.clone());
    state.phase = "queued";
    state.profile = request.profile;
    state.capture = None;
    state.report = None;
    state.cancel = None;
    BENCHMARK_CANCEL.store(false, Ordering::Release);
}

fn start_queued_benchmark(request: &BenchmarkRequest, owner: &Principal) -> bool {
    let mut state = BENCHMARK.lock().unwrap();
    if state.phase != "queued"
        || state.run.as_ref().is_none_or(|run| run.owner != owner.client_id)
        || state.scenario != Some(request.scenario)
        || state.instance.as_deref() != Some(&request.instance)
        || state.profile != request.profile
    {
        return false;
    }
    state.phase = "loading";
    true
}

pub(super) fn benchmark_loading(
    scenario: &'static str,
    instance: &str,
    profile: Option<BenchmarkProfile>,
) {
    let mut state = BENCHMARK.lock().unwrap();
    if state.phase != "loading"
        || state.scenario != Some(scenario)
        || state.instance.as_deref() != Some(instance)
        || state.profile != profile
    {
        state.run = None;
        state.scenario = Some(scenario);
        state.instance = Some(instance.to_owned());
        state.phase = "loading";
        state.profile = profile;
        state.capture = None;
        state.report = None;
        state.cancel = None;
        BENCHMARK_CANCEL.store(false, Ordering::Release);
    }
}

pub(crate) fn benchmark_started() {
    let mut state = BENCHMARK.lock().unwrap();
    if state.phase == "loading" {
        state.phase = "running";
    }
}

pub(crate) fn benchmark_closing() {
    let mut state = BENCHMARK.lock().unwrap();
    state.phase = "closing";
    state.cancel = None;
    BENCHMARK_CANCEL.store(false, Ordering::Release);
}

pub(super) fn benchmark_finished(
    outcome: BenchmarkOutcome,
    report: Option<&str>,
    capture: Option<&str>,
) {
    let mut state = BENCHMARK.lock().unwrap();
    state.phase = match outcome {
        BenchmarkOutcome::Completed => "completed",
        BenchmarkOutcome::Cancelled => "cancelled",
        BenchmarkOutcome::Failed => "failed",
    };
    state.report = report.map(str::to_owned);
    state.capture = capture.map(str::to_owned);
    state.cancel = None;
    BENCHMARK_CANCEL.store(false, Ordering::Release);
}

fn cancel_benchmark(principal: &Principal, expected: Option<&str>) -> Option<Value> {
    let mut pending = LAUNCH.lock().unwrap();
    if !REMOTE_LAUNCH.load(Ordering::Acquire) || !principal.is_active() {
        return None;
    }
    let mut state = BENCHMARK.lock().unwrap();
    if expected.is_some_and(|id| {
        !state.run.as_ref().is_some_and(|run| run.matches(id, &principal.client_id))
    }) {
        return None;
    }
    if let Some(request) = pending.as_mut() {
        if matches!(&request.args, LaunchArgs::Benchmark(_)) && !request.cancelled {
            request.cancelled = true;
            if !request.dispatched {
                pending.take();
            }
            state.phase = "cancelled";
            state.report = None;
            state.capture = None;
            state.cancel = None;
            BENCHMARK_CANCEL.store(false, Ordering::Release);
            return Some(benchmark_value(&state));
        }
    }
    if !matches!(state.phase, "loading" | "running") {
        return None;
    }
    state.cancel = Some(principal.clone());
    BENCHMARK_CANCEL.store(true, Ordering::Release);
    Some(benchmark_value(&state))
}

pub(crate) fn take_benchmark_cancel() -> bool {
    if !BENCHMARK_CANCEL.swap(false, Ordering::AcqRel) {
        return false;
    }
    let mut state = BENCHMARK.lock().unwrap();
    state
        .cancel
        .take()
        .is_some_and(|principal| REMOTE_LAUNCH.load(Ordering::Acquire) && principal.is_active())
}

fn discard_launch() {
    let mut launch = LAUNCH.lock().unwrap();
    if let Some(request) = launch.as_mut() {
        if matches!(&request.args, LaunchArgs::Benchmark(_)) {
            benchmark_finished(BenchmarkOutcome::Cancelled, None, None);
        }
        if request.dispatched {
            // Preserve the cancelled handoff so it cannot become normal Play.
            request.cancelled = true;
            return;
        }
        if let Some(startup) = &request.startup {
            startup.finish(true);
        }
    }
    launch.take();
}

fn session() -> &'static Session {
    static SESSION: OnceLock<Session> = OnceLock::new();
    SESSION.get_or_init(Session::default)
}

fn menu() -> &'static Mutex<menu::Menu> {
    static MENU: OnceLock<Mutex<menu::Menu>> = OnceLock::new();
    MENU.get_or_init(|| {
        let menu = menu::Menu::open(Path::new(cafe_app_root()));
        horizon_client::control::install_hosted_mcp(poll_game, || NO_AI.load(Ordering::Acquire));
        Mutex::new(menu)
    })
}

pub(super) fn change_policy(service: &mut Service<NightTools>, policy: Policy) -> bool {
    let written = service.set_policy(policy).is_ok();
    let disabled = policy.no_ai || !policy.enabled;
    if written || disabled {
        load_policy(policy);
    }
    written
}

pub(super) fn launcher_allowed() -> bool {
    LAUNCHER_ALLOWED.load(Ordering::Acquire)
}

fn load_policy(policy: Policy) {
    LAUNCHER_ALLOWED.store(policy.enabled && !policy.no_ai, Ordering::Release);
    GAME_ALLOWED.store(
        policy.enabled && policy.allow_game && !policy.no_ai,
        Ordering::Release,
    );
    REMOTE_LAUNCH.store(
        policy.enabled && policy.allow_game && policy.allow_launch && !policy.no_ai,
        Ordering::Release,
    );
    NO_AI.store(policy.no_ai, Ordering::Release);
    if policy.no_ai || !policy.enabled {
        session().withdraw();
        discard_launch();
        discard_profile();
        CLOSE.lock().unwrap().take();
    }
}

pub(super) fn menu_open() -> bool {
    menu().lock().unwrap().is_open()
}

pub(super) fn local_menu(command: u8, index: u8, base: wire::LocalMenu) -> Option<wire::LocalMenu> {
    menu().lock().unwrap().update(command, index, base)
}

#[no_mangle]
pub extern "C" fn horizon_night_mcp_tick(on_home: bool) -> bool {
    let changed = HOME.swap(on_home, Ordering::AcqRel) != on_home;
    if on_home {
        let mut launch = LAUNCH.lock().unwrap();
        let Some(request) = launch.as_mut() else {
            return false;
        };
        if request.cancelled
            || (!request.dispatched
                && request.startup.as_ref().is_some_and(|startup| {
                    !launch_authorized(&request.principal) || startup.poll_cancel()
                }))
        {
            if let Some(startup) = &request.startup {
                startup.finish(true);
            }
            launch.take();
            return false;
        }
        request.dispatched = true;
        return true;
    }
    if changed {
        discard_launch();
        discard_profile();
        CLOSE.lock().unwrap().take();
    }
    false
}

#[no_mangle]
pub extern "C" fn horizon_night_mcp_shutdown() {
    HOME.store(false, Ordering::Release);
    discard_launch();
    discard_profile();
    CLOSE.lock().unwrap().take();
    session().withdraw();
    if let Some(mut menu) = menu().lock().ok() {
        menu.shutdown();
    }
}

pub(super) fn take_launch() -> Result<Option<RemoteLaunch>, LaunchError> {
    HOME.store(false, Ordering::Release);
    discard_profile();
    let mut pending = LAUNCH.lock().unwrap();
    let Some(request) = pending.take() else {
        return Ok(None);
    };
    let allowed = !request.cancelled && launch_authorized(&request.principal);
    match request.args {
        LaunchArgs::Benchmark(benchmark) => {
            if !request.dispatched {
                // A local Play handoff won the race before MCP dispatched one.
                benchmark_finished(BenchmarkOutcome::Cancelled, None, None);
                return Ok(None);
            }
            if !allowed {
                benchmark_finished(BenchmarkOutcome::Cancelled, None, None);
                return Err(LaunchError::Cancelled);
            }
            if !start_queued_benchmark(&benchmark, &request.principal) {
                return Err(LaunchError::Cancelled);
            }
            drop(pending);
            let mut service = local_service().lock().unwrap();
            if !launch_authorized(&request.principal) {
                drop(service);
                benchmark_finished(BenchmarkOutcome::Cancelled, None, None);
                return Err(LaunchError::Cancelled);
            }
            let launch = service.launch_requested_benchmark(benchmark);
            drop(service);
            if launch.is_err() {
                benchmark_finished(BenchmarkOutcome::Failed, None, None);
            }
            launch
                .map(|launch| {
                    Some(RemoteLaunch {
                        launch,
                        startup: None,
                    })
                })
                .map_err(|_| LaunchError::Failed)
        }
        ordinary => {
            let startup = request
                .startup
                .expect("ordinary remote launch has an owner");
            if !request.dispatched {
                // Local Play got the foreground before the MCP handoff.
                startup.finish(true);
                return Ok(None);
            }
            if !allowed || !startup.begin_loading() {
                startup.finish(true);
                return Err(LaunchError::Cancelled);
            }
            drop(pending);
            let service = local_service().lock().unwrap();
            if !launch_authorized(&request.principal) || startup.poll_cancel() {
                startup.finish(true);
                return Err(LaunchError::Cancelled);
            }
            let launch = match ordinary {
                LaunchArgs::Game(args) => service.tool_launch(&args),
                LaunchArgs::Bookmark(bookmark) => service.launch_bookmark(&bookmark),
                LaunchArgs::TestWorld(world) => service.launch_test_world(&world),
                LaunchArgs::Benchmark(_) => unreachable!("benchmark handled above"),
            };
            match launch {
                Ok(launch) => Ok(Some(RemoteLaunch {
                    launch,
                    startup: Some(startup),
                })),
                Err(_) => {
                    startup.finish(false);
                    Err(LaunchError::Failed)
                }
            }
        }
    }
}

pub(super) fn prepare_game() -> session::Registration {
    GAME_NO_AI.store(false, Ordering::Release);
    session().prepare(GAME_ALLOWED.load(Ordering::Acquire) && !NO_AI.load(Ordering::Acquire))
}

pub(crate) fn withdraw() {
    session().withdraw();
}

fn poll_game(no_ai: bool, ready: bool) -> (Option<horizon_client::control::Request>, bool) {
    let old = GAME_NO_AI.swap(no_ai, Ordering::AcqRel);
    if old != no_ai {
        if let Some(service) = menu().lock().unwrap().service.as_mut() {
            if let Ok(mut policy) = service.policy() {
                policy.no_ai = no_ai;
                change_policy(service, policy);
            }
        }
    }
    let before = session().live();
    let (request, cancelled) =
        session().poll(ready && !no_ai && GAME_ALLOWED.load(Ordering::Acquire));
    (
        request.map(|r| horizon_client::control::Request {
            line: r.line,
            reply: r.reply,
            cancelled: std::sync::Arc::new(AtomicBool::new(false)),
        }),
        cancelled || (before && !session().live()) || (!old && no_ai),
    )
}

#[derive(Clone, Copy)]
pub(super) struct NightTools;

const READ: &[&str] = &[
    "versions",
    "settings",
    "wiiu_profiles_list",
    "wiiu_loading_status",
    "instance_list",
    "worlds_list",
    "wiiu_test_worlds_list",
    "multiplayer_list",
    "wiiu_benchmark_reports",
    "wiiu_benchmark_report",
    "wiiu_benchmark_capture",
    "wiiu_benchmark_status",
];
const MANAGE: &[&str] = &[
    "instance_select",
    "multiplayer_add",
    "wiiu_multiplayer_edit",
    "multiplayer_remove",
    "wiiu_profile_select",
    CLOSE_TOOL,
];
const GAMEPAD_SCREENSHOT: &str = "game_screenshot_gamepad";
// The stock build recipe does not enable this scratch Cemu configuration.
// Physical GamePad readback needs qualification before advertising it.
#[allow(unexpected_cfgs)]
const GAMEPAD_CAPTURE_FIXTURE: bool = cfg!(horizon_wiiu_cemu_global_lock);
const OBSERVE: &[&str] = &[
    "game_hello",
    "game_state",
    "game_status",
    "game_screen",
    "game_inventory",
    "game_looking_at",
    "game_entities",
    "game_block",
    "game_light",
    "game_blocks",
    "game_find_block",
    "game_ui",
    "game_messages",
    "game_narration",
    "game_wait_ready",
    "game_screenshot",
    GAMEPAD_SCREENSHOT,
    "game_options_get",
];
const CONTROL: &[&str] = &[
    "game_move",
    "game_jump",
    "game_look",
    "game_turn",
    "game_look_at",
    "game_look_at_block",
    "game_look_at_entity",
    "game_goto",
    "game_break",
    "game_place",
    "game_interact",
    "game_attack",
    "game_select",
    "game_click_slot",
    "game_close",
    "game_open_inventory",
    "game_pause",
    "game_resume",
    "game_options_set",
    "game_save",
    "game_quit",
];

fn catalog() -> &'static [Value] {
    static CATALOG: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let inventory: Value = serde_json::from_str(include_str!("pinned_tools.json"))
            .expect("verified pinned MCP tool inventory");
        inventory["tools"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row.get("tool").cloned())
            .chain([
                json!({
                    "name": "wiiu_profiles_list",
                    "description": "List existing Night profile IDs, display labels, selection and readiness.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                }),
                json!({
                    "name": "wiiu_profile_select",
                    "description": "Select an existing Night profile from the home page. If an online profile returns refreshing, wait for wiiu_profiles_list to show it selected and ready.",
                    "inputSchema": {
                        "type": "object", "properties": {"id": {"type": "string", "maxLength": 39}},
                        "required": ["id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_test_world_create",
                    "description": "Create and open a disposable stock Survival world in its own Night workspace. Use the returned world_id to reopen it. Starts from Night Home.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"seed": {"type": "integer", "description": "Signed 64-bit seed. Default: 0."}},
                        "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_test_world_open",
                    "description": "Open an existing disposable test world for the selected installation and profile. Use an ID from wiiu_test_worlds_list. Starts from Night Home.",
                    "inputSchema": {
                        "type": "object", "properties": {"id": {"type": "string", "minLength": 32, "maxLength": 32}},
                        "required": ["id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_test_worlds_list",
                    "description": "List disposable world IDs and availability for the selected Night installation and profile.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                }),
                json!({
                    "name": "wiiu_multiplayer_edit",
                    "description": "Edit a saved Night bookmark without connecting. Use its exact address from multiplayer_list and supply current_name when duplicate addresses have different labels.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "instance": {"type": "string"},
                            "address": {"type": "string", "maxLength": 253},
                            "current_name": {"type": "string", "maxLength": 24},
                            "new_address": {"type": "string", "maxLength": 253},
                            "name": {"type": "string", "maxLength": 24},
                        },
                        "required": ["address"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_multiplayer_join",
                    "description": "Join an existing Night multiplayer bookmark with the selected profile and installation. Pass the exact address returned by multiplayer_list. Starts from the Night home page.",
                    "inputSchema": {
                        "type": "object", "properties": {"address": {"type": "string", "maxLength": 253}},
                        "required": ["address"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": CLOSE_TOOL,
                    "description": "Close idle Night using its normal Close Horizon action and return to the Wii U Menu. Request it from the Home page after gameplay and launcher work finish.",
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                }),
                json!({
                    "name": "wiiu_loading_status",
                    "description": "Read the current remote Night game startup or its last result. Use your launch ID from play or wiiu_multiplayer_join.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {
                        "type": "object", "properties": {"launch_id": {"type": "string", "minLength": 32, "maxLength": 32}},
                        "required": ["launch_id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_loading_cancel",
                    "description": "Request cancellation of your remote Night game startup before it hands off to gameplay. Use the launch ID from play or wiiu_multiplayer_join. Check wiiu_loading_status for the result.",
                    "inputSchema": {
                        "type": "object", "properties": {"launch_id": {"type": "string", "minLength": 32, "maxLength": 32}},
                        "required": ["launch_id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_benchmark_reports",
                    "description": "List saved Wii U benchmark report IDs in the requested installation. Omit instance to use the selected installation.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {"type": "object", "properties": {"instance": {"type": "string", "maxLength": 96}}, "additionalProperties": false},
                }),
                json!({
                    "name": "wiiu_benchmark_report",
                    "description": "Read a saved Wii U benchmark report, including frame measurements and conditions. Use the instance and ID from benchmark status or the reports listing.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {
                        "type": "object", "properties": {
                            "instance": {"type": "string", "maxLength": 96},
                            "id": {"type": "string", "maxLength": 96},
                        },
                        "required": ["id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_benchmark_capture",
                    "description": "Read one base64 chunk of a published Wii U benchmark HZP3 capture. Use the instance and capture_id from benchmark status. Start at offset 0, decode each chunk separately, append in order, and follow next_offset until null.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {
                        "type": "object", "properties": {
                            "instance": {"type": "string", "maxLength": 96},
                            "capture_id": {"type": "string", "maxLength": 96},
                            "offset": {"type": "integer", "minimum": 0, "default": 0},
                        },
                        "required": ["instance", "capture_id"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_benchmark_start",
                    "description": "Run a stock Wii U benchmark in the selected installation's isolated benchmark workspace. Starts from the Night home page.",
                    "inputSchema": {
                        "type": "object", "properties": {
                            "scenario": {"type": "string", "enum": BENCHMARK_SCENES.map(|(name, _)| name)},
                            "profile": {"type": "string", "enum": BenchmarkProfile::LABELS,
                                "description": "Optional one-run GX2 capture mode. 4 uses the cycle probe, 4q adds early TV submission, and 4r adds solid terrain back-face culling and axis-facing ranges."},
                        },
                        "required": ["scenario"], "additionalProperties": false,
                    },
                }),
                json!({
                    "name": "wiiu_benchmark_status",
                    "description": "Read the Wii U benchmark lifecycle phase, installation ID, published report ID and selected profile capture ID. Use wiiu_benchmark_capture for the saved capture. Wait for night_home_ready before starting another run.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                }),
                json!({
                    "name": "wiiu_benchmark_cancel",
                    "description": "Cancel a queued or active isolated Wii U benchmark and return to Night. Automated callers should supply the run ID returned by start to cancel only their own matching run.",
                    "inputSchema": {"type": "object", "properties": {
                        "run_id": {"type": "string", "pattern": "^[0-9a-f]{32}$"},
                    }, "additionalProperties": false},
                }),
                json!({
                    "name": GAMEPAD_SCREENSHOT,
                    "description": "Capture the next GamePad frame as a PNG in the scratch Cemu fixture. Use game_screenshot for the TV.",
                    "annotations": {"readOnlyHint": true},
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
                }),
            ])
            .filter_map(|mut tool| {
                let name = tool["name"].as_str()?;
                NightTools.required(name)?;
                if name == "multiplayer_remove" {
                    tool["description"] = "Remove a saved Night bookmark. Pass its exact address from multiplayer_list as server, plus current_name if the address has multiple labels, and confirm the removal.".into();
                    tool["inputSchema"] = json!({
                        "type": "object",
                        "properties": {
                            "instance": {"type": "string"},
                            "server": {"type": "string", "maxLength": 253},
                            "current_name": {"type": "string", "maxLength": 24},
                            "confirm": {"type": "boolean", "description": "Set to true when the player has agreed to remove this bookmark."},
                        },
                        "required": ["server", "confirm"], "additionalProperties": false,
                    });
                    return Some(tool);
                }
                let description = match name {
                    "game_options_get" => Some("Read game option values and valid ranges. Wii U also reports horizonGraphicsPreset, resolutionScale, dynamicResolution and targetFps. Pass a space-separated list of keys or omit keys for all options."),
                    "game_options_set" => Some("Apply and save one supported Wii U graphics option by key and value. Read its current value and allowed range with game_options_get. For fixed-resolution comparisons use resolutionScale with 50 through 100 in steps of 5."),
                    _ => None,
                };
                if let Some(description) = description {
                    tool["description"] = description.into();
                }
                Some(tool)
            })
            .collect()
    })
}

impl Backend for NightTools {
    fn list(&self, principal: &Principal) -> Vec<Value> {
        if !launcher_allowed() || !principal.is_active() {
            return Vec::new();
        }
        let live = session().live();
        catalog()
            .iter()
            .filter(|tool| {
                let name = tool["name"].as_str().unwrap_or_default();
                (!name.starts_with("game_") || live)
                    && (!requires_launch_policy(name) || REMOTE_LAUNCH.load(Ordering::Acquire))
                    && self
                        .required(name)
                        .is_some_and(|scope| principal.scopes.contains(scope))
            })
            .cloned()
            .collect()
    }

    fn required(&self, name: &str) -> Option<Scopes> {
        if name == GAMEPAD_SCREENSHOT && !GAMEPAD_CAPTURE_FIXTURE {
            return None;
        }
        if READ.contains(&name) {
            return Some(Scopes::LAUNCHER_READ);
        }
        if MANAGE.contains(&name) {
            return Some(Scopes::LAUNCHER_MANAGE);
        }
        if requires_launch_policy(name) {
            return Some(LAUNCH_SCOPES);
        }
        if OBSERVE.contains(&name) {
            return Some(Scopes::GAME_OBSERVE);
        }
        if CONTROL.contains(&name) {
            return Some(Scopes::GAME_CONTROL);
        }
        None
    }

    fn call(
        &self,
        principal: &Principal,
        name: &str,
        args: &Value,
        disconnected: &dyn Fn() -> bool,
    ) -> Result<Value, Fault> {
        if disconnected() {
            return Err(Fault::new(400, -32000, "Client disconnected"));
        }
        if !principal.is_active() || NO_AI.load(Ordering::Acquire) {
            return Err(Fault::new(
                403,
                -32000,
                "AI features are off: turn off No AI in the launcher's settings",
            ));
        }
        if name == CLOSE_TOOL {
            return Ok(queue_close(principal, args, disconnected));
        }
        if matches!(name, "wiiu_loading_status" | "wiiu_loading_cancel") {
            return Ok(startup_tool(principal, name, args));
        }
        if name == "wiiu_profile_select" {
            return Ok(select_profile(principal, args, disconnected));
        }
        if name == "wiiu_benchmark_status" {
            if !args.as_object().is_some_and(|args| args.is_empty()) {
                return Ok(text_result("This tool does not take arguments.", true));
            }
            return Ok(text_result(&benchmark_state().to_string(), false));
        }
        if name == "wiiu_benchmark_cancel" {
            let expected = match args.as_object() {
                Some(fields) if fields.is_empty() => None,
                Some(fields) if fields.len() == 1 => fields.get("run_id").and_then(Value::as_str),
                _ => None,
            };
            if !args.as_object().is_some_and(|fields| fields.is_empty())
                && !expected.is_some_and(|id| {
                    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
            {
                return Ok(text_result("Use the benchmark run ID returned by Night.", true));
            }
            let cancelled = if disconnected() {
                None
            } else {
                cancel_benchmark(principal, expected)
            };
            let Some(cancelled) = cancelled else {
                return Ok(text_result(
                    "No matching cancellable Wii U benchmark is queued or running.",
                    true,
                ));
            };
            return Ok(text_result(&cancelled.to_string(), false));
        }
        if matches!(
            name,
            "play"
                | "wiiu_benchmark_start"
                | "wiiu_multiplayer_join"
                | "wiiu_test_world_create"
                | "wiiu_test_world_open"
        ) {
            if !REMOTE_LAUNCH.load(Ordering::Acquire) {
                return Ok(text_result(
                    "The player has disabled remote game launches.",
                    true,
                ));
            }
            if !HOME.load(Ordering::Acquire) {
                return Ok(text_result(
                    "Return to the Night home page before starting a game.",
                    true,
                ));
            }
            let mut request = LAUNCH.lock().unwrap();
            if !HOME.load(Ordering::Acquire) {
                return Ok(text_result(
                    "Return to the Night home page before starting a game.",
                    true,
                ));
            }
            if request.is_some() {
                return Ok(text_result("The game is already starting.", true));
            }
            if PROFILE.lock().unwrap().is_some() {
                return Ok(text_result(
                    "Wait for Night to finish selecting the profile.",
                    true,
                ));
            }
            let service = local_service().lock().unwrap();
            if disconnected() || !HOME.load(Ordering::Acquire) || !launch_authorized(principal) {
                return Ok(text_result(
                    "Agent Control cannot start a game from the current Night session.",
                    true,
                ));
            }
            let start = if name == "wiiu_test_world_create" {
                let seed = args
                    .as_object()
                    .filter(|args| args.keys().all(|key| key == "seed"))
                    .and_then(|args| args.get("seed").map_or(Some(0), Value::as_i64));
                let Some(seed) = seed else {
                    return Ok(text_result(
                        "The seed must be a signed 64-bit integer.",
                        true,
                    ));
                };
                service
                    .test_world_request(None, seed)
                    .map(LaunchArgs::TestWorld)
            } else if name == "wiiu_test_world_open" {
                let id = args
                    .as_object()
                    .filter(|args| args.len() == 1)
                    .and_then(|args| args.get("id"))
                    .and_then(Value::as_str);
                let Some(id) = id else {
                    return Ok(text_result("A disposable test-world ID is required.", true));
                };
                service
                    .test_world_request(Some(id), 0)
                    .map(LaunchArgs::TestWorld)
            } else if name == "wiiu_multiplayer_join" {
                let address = args
                    .as_object()
                    .filter(|args| args.len() == 1)
                    .and_then(|args| args.get("address"))
                    .and_then(Value::as_str)
                    .filter(|address| address.len() <= 253);
                let Some(address) = address else {
                    return Ok(text_result(
                        "A saved multiplayer bookmark address is required.",
                        true,
                    ));
                };
                service.bookmark_request(address).map(LaunchArgs::Bookmark)
            } else if name == "wiiu_benchmark_start" {
                let Some((scenario, profile)) = benchmark_arguments(args) else {
                    return Ok(text_result(
                        "Choose a Wii U benchmark scenario and, optionally, profile 4, 4q or 4r.",
                        true,
                    ));
                };
                service
                    .benchmark_request(scenario, profile)
                    .map(LaunchArgs::Benchmark)
            } else {
                service
                    .tool_launch(args)
                    .map(|_| LaunchArgs::Game(args.clone()))
            };
            drop(service);
            return Ok(match start {
                Ok(args) => {
                    let (startup, result) = if let LaunchArgs::Benchmark(benchmark) = &args {
                        let Ok(run) = BenchmarkRun::new(principal) else {
                            return Ok(text_result("Night could not identify this benchmark.", true));
                        };
                        benchmark_queued(benchmark, run);
                        (None, text_result(&benchmark_state().to_string(), false))
                    } else {
                        let Ok(startup) = Startup::new(principal).map(Arc::new) else {
                            return Ok(text_result("Night could not identify this launch.", true));
                        };
                        let mut message = format!(
                            "Horizon is starting. Use game_wait_ready once the game tools appear.\nLaunch ID: {}",
                            startup.id
                        );
                        let mut status = startup.status();
                        if let LaunchArgs::TestWorld(world) = &args {
                            status["world_id"] = json!(world.id);
                            status["instance"] = json!(world.instance);
                            message.push_str("\nTest world ID: ");
                            message.push_str(&world.id);
                        }
                        let mut result = text_result(&message, false);
                        result["structuredContent"] = status;
                        *STARTUP.lock().unwrap() = Some(startup.clone());
                        (Some(startup), result)
                    };
                    *request = Some(PendingLaunch {
                        principal: principal.clone(),
                        args,
                        startup,
                        cancelled: false,
                        dispatched: false,
                    });
                    result
                }
                Err(err) => text_result(err, true),
            });
        }
        if name.starts_with("game_") {
            return Ok(game_call(principal, name, args, disconnected));
        }
        let mut service = local_service().lock().unwrap();
        if disconnected() {
            return Err(Fault::new(400, -32000, "Client disconnected"));
        }
        // A local revocation may have landed while this request waited for Night.
        if !launcher_allowed()
            || !principal.is_active()
            || !self
                .required(name)
                .is_some_and(|scope| principal.scopes.contains(scope))
        {
            return Err(Fault::new(
                403,
                -32000,
                "This Night tool requires an active grant with its launcher scope.",
            ));
        }
        let result = service.tool(name, args);
        Ok(match result {
            Ok(output) => text_result(&output.to_string(), false),
            Err(error) => text_result(error, true),
        })
    }
}

fn startup_tool(principal: &Principal, name: &str, args: &Value) -> Value {
    let id = args
        .as_object()
        .filter(|args| args.len() == 1)
        .and_then(|args| args.get("launch_id"))
        .and_then(Value::as_str)
        .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let Some(id) = id else {
        return text_result(
            "A launch ID from play or wiiu_multiplayer_join is required.",
            true,
        );
    };
    let tracked = STARTUP.lock().unwrap();
    let Some(startup) = tracked
        .as_ref()
        .filter(|startup| startup.id == id && startup.owner == principal.client_id)
    else {
        return text_result("No startup is available for this launch ID.", true);
    };
    if name == "wiiu_loading_cancel" && !startup.request_cancel(principal) {
        return text_result("This launch cannot be cancelled.", true);
    }
    if name == "wiiu_loading_status"
        && (!principal.is_active() || !principal.scopes.contains(Scopes::LAUNCHER_READ))
    {
        return text_result("Reading launch status requires launcher.read.", true);
    }
    text_result(&startup.status().to_string(), false)
}

fn benchmark_arguments(args: &Value) -> Option<(&str, Option<BenchmarkProfile>)> {
    let args = args.as_object()?;
    let scenario = args.get("scenario")?.as_str()?;
    let profile = match args.len() {
        1 => None,
        2 => Some(BenchmarkProfile::parse(args.get("profile")?.as_str()?)?),
        _ => return None,
    };
    Some((scenario, profile))
}

const LAUNCH_SCOPES: Scopes = Scopes::LAUNCHER_MANAGE.union(Scopes::GAME_CONTROL);

fn launch_authorized(principal: &Principal) -> bool {
    REMOTE_LAUNCH.load(Ordering::Acquire)
        && principal.scopes.contains(LAUNCH_SCOPES)
        && principal.is_active()
}

fn requires_launch_policy(name: &str) -> bool {
    matches!(
        name,
        "play"
            | "wiiu_benchmark_start"
            | "wiiu_benchmark_cancel"
            | "wiiu_multiplayer_join"
            | "wiiu_loading_cancel"
            | "wiiu_test_world_create"
            | "wiiu_test_world_open"
    )
}

fn game_call(
    principal: &Principal,
    full_name: &str,
    args: &Value,
    disconnected: &dyn Fn() -> bool,
) -> Value {
    let no_game = || {
        text_result(
        "No Horizon game is running under Agent Control. Start one with play, or enable game control locally.",
        true,
    )
    };
    if !session().live() {
        return no_game();
    }
    let name = full_name.trim_start_matches("game_");
    let display = match name {
        "screenshot" => Some("tv"),
        "screenshot_gamepad" => {
            if !GAMEPAD_CAPTURE_FIXTURE {
                return text_result(
                    "GamePad capture is available in the scratch Cemu fixture.",
                    true,
                );
            }
            if !args.as_object().is_some_and(|args| args.is_empty()) {
                return text_result("This tool does not take arguments.", true);
            }
            Some("gamepad")
        }
        _ => None,
    };
    if name == "options_set"
        && !matches!(
            args["key"].as_str(),
            Some(
                "horizonGraphicsPreset"
                    | "resolutionScale"
                    | "dynamicResolution"
                    | "targetFps"
                    | "renderDistance"
                    | "simulationDistance"
                    | "entityDistanceScaling"
                    | "renderClouds"
                    | "particles"
                    | "entityShadows"
                    | "mipmapLevels"
                    | "biomeBlendRadius"
                    | "weatherRadius"
                    | "gamma"
            )
        )
    {
        return text_result(
            "Only Wii U graphics options can be changed with this tool.",
            true,
        );
    }
    let Some(cmd) = commands::COMMANDS
        .iter()
        .find(|cmd| cmd.mcp && commands::tool_name(cmd) == display.map_or(name, |_| "screenshot"))
    else {
        return text_result("This game tool is unavailable on Wii U.", true);
    };
    let mut words = match commands::line_for(cmd, args) {
        Ok(words) => words,
        Err(error) => return text_result(&error, true),
    };
    if words
        .iter()
        .any(|word| word.len() > 240 || word.chars().any(char::is_control))
        || (name != "options_get"
            && words
                .iter()
                .skip(1)
                .any(|word| word.chars().any(char::is_whitespace)))
    {
        return text_result("Use one value per game argument.", true);
    }
    if let Some(wire) = cmd.wire {
        words.splice(0..1, wire.split(' ').map(str::to_owned));
    }
    if let Some(output) = display {
        if output == "gamepad" {
            words[0] = "screenshot-gamepad".into();
        }
        words.push("capture.png".into());
    }
    let wire = words.join(" ");
    let seconds = args
        .get("seconds")
        .and_then(Value::as_f64)
        .unwrap_or(10.0)
        .clamp(0.0, 10.0);
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    let mut reply = loop {
        let result = session().call(
            principal,
            if name == "wait_ready" {
                "status".into()
            } else {
                wire.clone()
            },
            disconnected,
        );
        let result = match result {
            Ok(result) => result,
            Err(session::Error::NoGame) => return no_game(),
            Err(_) => return text_result("The game did not accept the request in time.", true),
        };
        let Ok(value) = serde_json::from_str::<Value>(&result) else {
            return text_result("The game returned an invalid control reply.", true);
        };
        if name != "wait_ready"
            || value.get("error").is_some()
            || (!value["player"].is_null()
                && value["pending_chunks"] == 0
                && value["server"]["loaded"] != false)
        {
            break value;
        }
        if Instant::now() >= deadline {
            return text_result(
                "The world is still loading. Call game_wait_ready again.",
                true,
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if let Some(error) = reply.get("error") {
        return text_result(&json!({"error": error}).to_string(), true);
    }
    if let Some(output) = display {
        let image = reply
            .as_object_mut()
            .and_then(|map| map.remove("png_base64"));
        if let Some(image) =
            image.filter(|v| v.as_str().is_some_and(|s| s.len() <= 7 * 1024 * 1024))
        {
            reply["display"] = output.into();
            return json!({
                "content": [{"type": "image", "data": image, "mimeType": "image/png"},
                    {"type": "text", "text": reply.to_string()}],
                "isError": false
            });
        }
        return text_result(
            "The frame was unavailable or exceeded the response limit.",
            true,
        );
    }
    let mut result = text_result(&reply.to_string(), false);
    if commands::reply_schema(cmd).is_some() && reply.is_object() {
        result["structuredContent"] = reply;
    }
    result
}
