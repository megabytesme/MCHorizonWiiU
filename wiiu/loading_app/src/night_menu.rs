use std::fs;
use std::path::{Path, PathBuf};

use super::local_wire::*;
use super::night_online::{self, Online};
use super::night_store::{self as store, Preferences, Profile, Server, Store};
use horizon_wiiu_mcp::oauth::Principal;
use horizon_wiiu_microsoft::{Identity, ProfileId, Provider};

#[path = "night_benchmark_reports.rs"]
mod benchmark_reports;

const MANIFEST: &str = "horizon-resources.json";
const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_- .:[]";
const LIST_ROWS: usize = 3;
// Public client ID verified by the existing UWP port.
const MICROSOFT_CLIENT_ID: &str = "331e08f8-172d-43b9-835a-3108c2fcdbf3";
const ACCOUNT_FIXTURE: bool = option_env!("HORIZON_NIGHT_ACCOUNT_FIXTURE").is_some();

pub(super) const BENCHMARK_SCENES: [(&str, &str); 7] = [
    ("standard", "benchmark_standard"),
    ("village", "benchmark_village"),
    ("forest", "benchmark_forest"),
    ("ocean", "benchmark_ocean"),
    ("mountain", "benchmark_mountain"),
    ("travel", "benchmark_travel"),
    (
        horizon_client::benchmark::CAFE_STATIONARY_SCENARIO,
        "benchmark_stationary",
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BenchmarkOutcome {
    Completed,
    Cancelled,
    Failed,
}

enum BenchmarkOrigin {
    Local,
    AgentControl,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub(super) enum BenchmarkProfile {
    Cycles,
    EarlyTv,
    AxisRanges,
}

impl BenchmarkProfile {
    pub(super) const LABELS: [&'static str; 3] = ["4", "4q", "4r"];

    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "4" => Some(Self::Cycles),
            "4q" => Some(Self::EarlyTv),
            "4r" => Some(Self::AxisRanges),
            _ => None,
        }
    }

    pub(super) fn label(self) -> &'static str {
        Self::LABELS[self as usize]
    }
}

pub struct BenchmarkLaunch {
    pub scenario: &'static str,
    pub instance: String,
    pub reports: PathBuf,
    origin: BenchmarkOrigin,
    pub(super) profile: Option<BenchmarkProfile>,
}

pub(super) struct BenchmarkRequest {
    pub(super) scenario: &'static str,
    pub(super) instance: String,
    pub(super) profile: Option<BenchmarkProfile>,
}

pub(super) struct BookmarkRequest {
    address: String,
    instance: String,
}

pub(super) enum ProfileSelection {
    Offline(String),
    Online(ProfileId),
}

impl ProfileSelection {
    pub(super) fn parse(value: &str) -> Option<Self> {
        let (kind, id) = value.split_once(':')?;
        match kind {
            "offline" if store::identity(id) => Some(Self::Offline(id.to_owned())),
            "online" => ProfileId::parse(id).map(Self::Online),
            _ => None,
        }
    }
}

pub struct ResourcePin<'a> {
    pub version: &'a str,
    pub schema: u64,
    pub client: &'a str,
    pub server: &'a str,
    pub exporter: &'a str,
}

#[derive(serde::Deserialize)]
struct PreparedManifest<'a> {
    schema: u64,
    minecraft: &'a str,
    client_sha256: &'a str,
    server_sha256: &'a str,
    exporter_sha256: &'a str,
}

#[derive(Clone)]
pub struct World {
    pub name: String,
    pub detail: String,
    pub unavailable: Option<&'static str>,
}

pub trait GameFiles {
    fn world(&self, path: &Path, identity: &str, online_uuid: Option<u128>) -> Option<World>;
    fn world_tree_safe(&self, saves: &Path, folder: &str) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResourceStatus {
    Ready,
    Missing,
    Corrupt,
    Incompatible,
}

impl ResourceStatus {
    fn text(self) -> &'static str {
        match self {
            Self::Ready => "Prepared files ready",
            Self::Missing => "Prepared files missing",
            Self::Corrupt => "Prepared manifest or files invalid",
            Self::Incompatible => "Preparation differs from the client pin",
        }
    }
}

fn plain(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        if directory {
            metadata.is_dir()
        } else {
            metadata.is_file() && metadata.len() > 0
        }
    })
}

pub fn resources(path: &Path, pin: &ResourcePin<'_>) -> ResourceStatus {
    let manifest = path.join(MANIFEST);
    if !manifest.exists() {
        return ResourceStatus::Missing;
    }
    if !plain(&manifest, false) {
        return ResourceStatus::Corrupt;
    }
    let Ok(data) = store::read_limited(&manifest, 64 * 1024) else {
        return ResourceStatus::Corrupt;
    };
    let Ok(value) = serde_json::from_slice::<PreparedManifest<'_>>(&data) else {
        return ResourceStatus::Corrupt;
    };
    let PreparedManifest {
        schema,
        minecraft: version,
        client_sha256: client,
        server_sha256: server,
        exporter_sha256: exporter,
    } = value;
    if [client, server, exporter].iter().any(|value| {
        value.len() != 64
            || !value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return ResourceStatus::Corrupt;
    }
    if (schema, version, client, server, exporter)
        != (
            pin.schema,
            pin.version,
            pin.client,
            pin.server,
            pin.exporter,
        )
    {
        return ResourceStatus::Incompatible;
    }
    if ["facts.json", "registries.json", "asset-index.json"]
        .iter()
        .any(|relative| !plain(&path.join(relative), false))
        || !plain(&path.join("assets"), true)
        || !plain(&path.join("data"), true)
    {
        return ResourceStatus::Corrupt;
    }
    ResourceStatus::Ready
}

#[derive(Clone)]
enum Target {
    Menu,
    World(String),
    Server(String),
}

pub enum WorldLaunch {
    Existing(String),
    CreateTest(i64),
}

impl WorldLaunch {
    pub(super) fn append_args(self, options: &mut Vec<String>) {
        match self {
            Self::Existing(world) => options.extend(["--quickPlaySingleplayer".into(), world]),
            Self::CreateTest(seed) => options.extend([
                "--world".into(),
                night_test_world::FOLDER.into(),
                "--seed".into(),
                seed.to_string(),
            ]),
        }
    }
}

pub struct Launch {
    pub game: PathBuf,
    pub resources: PathBuf,
    pub player: String,
    pub world: Option<WorldLaunch>,
    pub server: Option<String>,
    pub swap_ab: bool,
    pub swap_xy: bool,
    pub identity: Option<Identity>,
    pub benchmark: Option<BenchmarkLaunch>,
}

#[derive(Clone, Copy)]
enum List {
    Profiles,
    Instances,
    Worlds,
    Servers,
    Reports,
}

#[derive(Clone)]
enum Edit {
    NewProfile,
    Profile(usize),
    NewServerName,
    ServerName(usize),
    Address { index: Option<usize>, name: String },
}

impl Edit {
    fn caption(&self) -> &'static str {
        match self {
            Self::NewProfile => "New offline identity",
            Self::Profile(_) => "Edit profile label",
            Self::NewServerName | Self::ServerName(_) => "Server name",
            Self::Address { .. } => "Server address",
        }
    }
    fn limit(&self) -> u16 {
        match self {
            Self::NewProfile => 16,
            Self::Address { .. } => 253,
            _ => 24,
        }
    }
    fn list(&self) -> List {
        match self {
            Self::NewProfile | Self::Profile(_) => List::Profiles,
            _ => List::Servers,
        }
    }
}

#[derive(Clone)]
enum Page {
    Home,
    Online,
    Library,
    Settings,
    Versions,
    About(usize),
    Items(List, usize),
    Profile(usize),
    Server(usize),
    Confirm { profile: bool, index: usize },
    Edit(Edit),
    Report(usize, usize),
    Benchmark(usize),
}

struct Item {
    key: String,
    label: String,
    detail: String,
    state: u8,
}

impl Item {
    fn plain(key: &str, label: &str, detail: &str, state: u8) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            detail: detail.into(),
            state,
        }
    }
}

enum Command {
    Back,
    Online,
    Show(Page),
    Profile(usize),
    Server(usize),
    Instance(String),
    World(String),
    Remove { profile: bool, index: usize },
    Toggle(u8),
    Edit(Edit, String),
    Keyboard,
    AddCharacter,
    EraseCharacter,
    FinishEdit,
    ClearTarget,
    Benchmark(usize),
}

pub struct LocalService<G> {
    base: PathBuf,
    pin: ResourcePin<'static>,
    pub preferences: Preferences,
    store: Store,
    game: G,
    about: &'static [(&'static str, &'static str)],
    page: Page,
    target: Target,
    benchmark: Option<usize>,
    commands: Vec<Command>,
    items: Vec<Item>,
    message: &'static str,
    edited: String,
    character: usize,
    keyboard: bool,
    online: Online,
    bookmark_changed: bool,
}

impl<G: GameFiles> LocalService<G> {
    pub fn new(
        base: PathBuf,
        pin: ResourcePin<'static>,
        game: G,
        about: &'static [(&'static str, &'static str)],
    ) -> Self {
        let (store, preferences) = Store::open(base.join("launcher"));
        let message = store.notice;
        let target = preferences
            .server
            .map(|i| Target::Server(preferences.servers[i].address.clone()))
            .unwrap_or(Target::Menu);
        let online = Online::new(
            &base.join("private"),
            Provider::for_night(Some(MICROSOFT_CLIENT_ID), ACCOUNT_FIXTURE),
        );
        Self {
            base,
            pin,
            game,
            about,
            store,
            preferences,
            page: Page::Home,
            target,
            benchmark: None,
            commands: Vec::new(),
            items: Vec::new(),
            message,
            edited: String::new(),
            character: 0,
            keyboard: false,
            online,
            bookmark_changed: false,
        }
    }

    fn game_dir(&self, instance: &str) -> PathBuf {
        if instance == "default" {
            self.base.clone()
        } else {
            self.base.join("instances").join(instance)
        }
    }

    fn resource_dir(&self, game: &Path) -> PathBuf {
        game.join(".local")
            .join("horizon-client")
            .join(self.pin.version)
    }

    fn installed(&self, name: &str) -> ResourceStatus {
        if !store::identifier(name) {
            return ResourceStatus::Missing;
        }
        let game = self.game_dir(name);
        if (name != "default"
            && (!plain(&self.base.join("instances"), true) || !plain(&game, true)))
            || !plain(&game.join(".local"), true)
            || !plain(&game.join(".local/horizon-client"), true)
            || !plain(&self.resource_dir(&game), true)
        {
            return ResourceStatus::Missing;
        }
        resources(&self.resource_dir(&game), &self.pin)
    }

    fn world(&self, id: &str) -> Option<World> {
        self.world_in(&self.game_dir(&self.preferences.instance), id)
    }

    fn world_in(&self, game: &Path, id: &str) -> Option<World> {
        let saves = game.join("saves");
        let path = saves.join(id);
        if !store::identifier(id) || !plain(&saves, true) || !plain(&path, true) {
            return None;
        }
        let saved = path.join("level.dat");
        if !plain(&saved, false) {
            return plain(&path.join("level.dat_old"), false).then(|| World {
                name: id.into(),
                detail: "Recovery required".into(),
                unavailable: Some("Open recovery in the game menu"),
            });
        }
        if self.online.selected().is_some() {
            let account = self.online.active()?;
            self.game.world(&path, &account.name, Some(account.id.0))
        } else {
            self.game.world(
                &path,
                &self.preferences.profiles[self.preferences.profile].identity,
                None,
            )
        }
    }

    pub fn launch(&mut self) -> Result<Launch, u8> {
        if self.installed(&self.preferences.instance) != ResourceStatus::Ready {
            return Err(2);
        }
        if let Some(scene) = self.benchmark.take() {
            return self.launch_benchmark(BENCHMARK_SCENES[scene].0, BenchmarkOrigin::Local, None);
        }
        self.launch_game()
    }

    pub(super) fn benchmark_request(
        &self,
        scenario: &str,
        profile: Option<BenchmarkProfile>,
    ) -> Result<BenchmarkRequest, &'static str> {
        let scenario = BENCHMARK_SCENES
            .iter()
            .find(|(name, _)| *name == scenario)
            .map(|&(name, _)| name)
            .ok_or("Choose a supported Wii U benchmark scenario.")?;
        if self.installed(&self.preferences.instance) != ResourceStatus::Ready {
            return Err("The selected installation is missing or incompatible.");
        }
        if self.benchmark.is_none()
            && self.online.selected().is_some()
            && (self.online.active().is_none() || ACCOUNT_FIXTURE)
        {
            return Err("The Night Play action is unavailable for the selected profile.");
        }
        Ok(BenchmarkRequest {
            scenario,
            instance: self.preferences.instance.clone(),
            profile,
        })
    }

    pub(super) fn launch_requested_benchmark(
        &mut self,
        request: BenchmarkRequest,
    ) -> Result<Launch, u8> {
        if request.instance != self.preferences.instance {
            return Err(5);
        }
        self.benchmark_request(request.scenario, request.profile)
            .map_err(|_| 5_u8)?;
        let launch = self.launch_benchmark(
            request.scenario,
            BenchmarkOrigin::AgentControl,
            request.profile,
        )?;
        self.benchmark = None;
        Ok(launch)
    }

    fn launch_benchmark(
        &self,
        scenario: &'static str,
        origin: BenchmarkOrigin,
        profile: Option<BenchmarkProfile>,
    ) -> Result<Launch, u8> {
        let game = self.game_dir(&self.preferences.instance);
        let scratch = game.join(".benchmark-run");
        use horizon_client::benchmark::{CAFE_WORKSPACE_MARKER, CAFE_WORKSPACE_OWNER};
        let owner = scratch.join(CAFE_WORKSPACE_MARKER);
        match fs::create_dir(&scratch) {
            Ok(()) => fs::write(&owner, CAFE_WORKSPACE_OWNER).map_err(|_| 5_u8)?,
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    && plain(&scratch, true)
                    && plain(&owner, false)
                    && store::read_limited(&owner, CAFE_WORKSPACE_OWNER.len() as u64)
                        .is_ok_and(|value| value == CAFE_WORKSPACE_OWNER) => {}
            Err(_) => return Err(5),
        }
        Ok(Launch {
            resources: self.resource_dir(&game),
            game: scratch,
            player: "HorizonBench".into(),
            world: None,
            server: None,
            swap_ab: self.preferences.settings.swap_ab,
            swap_xy: self.preferences.settings.swap_xy,
            identity: None,
            benchmark: Some(BenchmarkLaunch {
                scenario,
                instance: self.preferences.instance.clone(),
                reports: game.join("benchmarks"),
                origin,
                profile,
            }),
        })
    }

    pub(super) fn bookmark_request(&self, address: &str) -> Result<BookmarkRequest, &'static str> {
        let request = BookmarkRequest {
            address: address.to_owned(),
            instance: self.preferences.instance.clone(),
        };
        self.launch_bookmark(&request)?;
        Ok(request)
    }

    pub(super) fn launch_bookmark(
        &self,
        request: &BookmarkRequest,
    ) -> Result<Launch, &'static str> {
        if !matches!(self.page, Page::Home) || self.preferences.instance != request.instance {
            return Err("Return to the same installation's Night home page before joining.");
        }
        let server = self
            .preferences
            .servers
            .iter()
            .find(|server| server.address == request.address)
            .ok_or("Use the exact address of a saved bookmark from multiplayer_list.")?;
        self.launch_game_for_target(&Target::Server(server.address.clone()))
            .map_err(|_| "The installation or selected profile is not ready to join.")
    }

    pub(super) fn launch_game(&self) -> Result<Launch, u8> {
        self.launch_game_for_target(&self.target)
    }

    fn launch_game_for_target(&self, target: &Target) -> Result<Launch, u8> {
        if self.installed(&self.preferences.instance) != ResourceStatus::Ready {
            return Err(2);
        }
        let game = self.game_dir(&self.preferences.instance);
        if self.online.agent_profile_refreshing() {
            return Err(5);
        }
        let identity = self.online.active();
        if self.online.selected().is_some() && (identity.is_none() || ACCOUNT_FIXTURE) {
            return Err(5);
        }
        let (world, server) = match target {
            Target::Menu => (None, None),
            Target::World(id) if self.world(id).is_some_and(|w| w.unavailable.is_none()) => {
                (Some(WorldLaunch::Existing(id.clone())), None)
            }
            Target::World(_) => return Err(5),
            Target::Server(address) if store::endpoint(address).as_ref() == Some(address) => {
                (None, Some(address.clone()))
            }
            Target::Server(_) => return Err(5),
        };
        Ok(Launch {
            resources: self.resource_dir(&game),
            game,
            player: identity.map_or_else(
                || {
                    self.preferences.profiles[self.preferences.profile]
                        .identity
                        .clone()
                },
                |a| a.name.clone(),
            ),
            world,
            server,
            swap_ab: self.preferences.settings.swap_ab,
            swap_xy: self.preferences.settings.swap_xy,
            identity: identity.map(Identity::duplicate),
            benchmark: None,
        })
    }

    pub fn benchmark_finished(
        &mut self,
        run: &BenchmarkLaunch,
        outcome: BenchmarkOutcome,
        report: Option<&str>,
    ) {
        if matches!(run.origin, BenchmarkOrigin::AgentControl) {
            self.show(Page::Home);
            self.message = "";
            return;
        }
        self.show(Page::Items(List::Reports, 0));
        if outcome == BenchmarkOutcome::Completed && run.instance == self.preferences.instance {
            if let Some(index) =
                report.and_then(|name| self.items.iter().position(|item| item.key == name))
            {
                self.show(Page::Report(index, 0));
            }
        }
        self.message = night_online::tr(match outcome {
            BenchmarkOutcome::Completed => "benchmark_completed",
            BenchmarkOutcome::Cancelled => "benchmark_cancelled",
            BenchmarkOutcome::Failed => "benchmark_failed",
        });
    }

    fn save(&mut self, next: Preferences) -> bool {
        if self.store.commit(&next).is_err() {
            self.message =
                "Could not save launcher settings. The previous settings are still active.";
            return false;
        }
        self.preferences = next;
        true
    }

    fn server_record(name: &str, address: &str) -> Result<Server, &'static str> {
        if !store::label(name, 24) {
            return Err("Enter a label with 1-24 bytes and no control characters.");
        }
        let address = store::endpoint(address)
            .ok_or("Enter a hostname or IP and an optional port (1-65535).")?;
        Ok(Server {
            name: name.to_owned(),
            address,
        })
    }

    fn commit_servers(&mut self, next: Preferences) -> Result<(), &'static str> {
        if !self.save(next) {
            return Err(self.message);
        }
        if matches!(self.target, Target::Server(_)) {
            self.target = self
                .preferences
                .server
                .map(|index| Target::Server(self.preferences.servers[index].address.clone()))
                .unwrap_or(Target::Menu);
        }
        Ok(())
    }

    fn save_server(
        &mut self,
        mut next: Preferences,
        index: Option<usize>,
        server: Server,
    ) -> Result<(), &'static str> {
        match index {
            Some(index) => {
                *next
                    .servers
                    .get_mut(index)
                    .ok_or("The saved server is unavailable.")? = server;
            }
            None if next.servers.len() < store::ENTRIES => next.servers.push(server),
            None => return Err("The saved server list is full."),
        }
        self.commit_servers(next)
    }

    fn remove_server(
        &mut self,
        mut next: Preferences,
        index: usize,
    ) -> Result<Server, &'static str> {
        if index >= next.servers.len() {
            return Err("The saved server is unavailable.");
        }
        let removed = next.servers.remove(index);
        next.server = next
            .server
            .filter(|&selected| selected != index)
            .map(|selected| selected - usize::from(selected > index));
        self.commit_servers(next)?;
        Ok(removed)
    }

    fn benchmark_folder(&self, instance: &str) -> Option<PathBuf> {
        if !store::identifier(instance) {
            return None;
        }
        let game = self.game_dir(instance);
        if instance != "default"
            && (!plain(&self.base.join("instances"), true) || !plain(&game, true))
        {
            return None;
        }
        Some(game.join("benchmarks"))
    }

    fn benchmark_report_ids(&self, instance: &str) -> Option<Vec<String>> {
        Some(
            entries(&self.benchmark_folder(instance)?, false)
                .into_iter()
                .filter(|id| id.ends_with(".json"))
                .collect(),
        )
    }

    fn report_json(&self, instance: &str, id: &str) -> Option<serde_json::Value> {
        benchmark_reports::read(&self.benchmark_folder(instance)?, id)
    }

    fn report(&self, key: &str) -> Option<Vec<(String, String)>> {
        let value = self.report_json(&self.preferences.instance, key)?;
        let object = value.as_object()?;
        let mut rows = Vec::new();
        for (key, segment) in object {
            if !matches!(
                key.as_str(),
                "version" | "kind" | "created" | "app" | "conditions" | "metrics" | "label"
            ) {
                continue;
            }
            if let Some(fields) = segment.as_object() {
                for (name, value) in fields {
                    if let Some(text) = scalar(value) {
                        rows.push((format!("{key} / {name}"), text));
                    } else if key == "metrics" {
                        for statistic in ["median", "p95", "mean", "min", "max", "n"] {
                            if let Some(text) = scalar(&value[statistic]) {
                                rows.push((format!("{name} / {statistic}"), text));
                            }
                        }
                    }
                }
            } else if let Some(text) = scalar(segment) {
                rows.push((key.clone(), text));
            }
        }
        Some(rows)
    }

    fn listing(&self, kind: List) -> Vec<Item> {
        let game = self.game_dir(&self.preferences.instance);
        match kind {
            List::Profiles => self
                .preferences
                .profiles
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    Item::plain(
                        "",
                        &p.name,
                        &format!("Identity: {}", p.identity),
                        if i == self.preferences.profile {
                            SELECTED
                        } else {
                            ACTIVE
                        },
                    )
                })
                .collect(),
            List::Servers => self
                .preferences
                .servers
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    Item::plain(
                        "",
                        &s.name,
                        &s.address,
                        if Some(i) == self.preferences.server {
                            SELECTED
                        } else {
                            ACTIVE
                        },
                    )
                })
                .collect(),
            List::Instances => core::iter::once("default".into())
                .chain(
                    directories(&self.base.join("instances"))
                        .into_iter()
                        .filter(|name| !name.eq_ignore_ascii_case("default")),
                )
                .map(|name| {
                    let status = self.installed(&name);
                    Item::plain(
                        &name,
                        &name,
                        status.text(),
                        if status != ResourceStatus::Ready {
                            DISABLED
                        } else if self.preferences.instance == name {
                            SELECTED
                        } else {
                            ACTIVE
                        },
                    )
                })
                .collect(),
            List::Worlds => directories(&game.join("saves"))
                .into_iter()
                .filter_map(|name| {
                    let w = self.world(&name)?;
                    Some(Item::plain(
                        &name,
                        &w.name,
                        w.unavailable.unwrap_or(&w.detail),
                        if w.unavailable.is_some() {
                            DISABLED
                        } else if matches!(&self.target, Target::World(id) if id == &name) {
                            SELECTED
                        } else {
                            ACTIVE
                        },
                    ))
                })
                .collect(),
            List::Reports => self
                .benchmark_report_ids(&self.preferences.instance)
                .unwrap_or_default()
                .into_iter()
                .map(|key| Item::plain(&key, &key, "Local benchmark report", ACTIVE))
                .collect(),
        }
    }

    fn show(&mut self, page: Page) {
        if let Page::Items(kind, 0) = page {
            self.items = self.listing(kind);
        }
        self.page = page;
    }

    pub fn command(&mut self, action: u8, argument: u8, input: &str) {
        self.message = "";
        if matches!(self.page, Page::Online) {
            let selected = self.online.selected();
            if self.online.command(action, argument, input) {
                self.show(Page::Items(List::Profiles, 0));
            }
            self.account_changed(selected);
            return;
        }
        match action {
            OPEN_PROFILES => self.show(Page::Items(List::Profiles, 0)),
            OPEN_LIBRARY => self.show(Page::Library),
            OPEN_VERSIONS => self.show(Page::Versions),
            OPEN_SETTINGS => self.show(Page::Settings),
            BACK => self.back(),
            LEFT | RIGHT if matches!(self.page, Page::Edit(_)) => {
                let offset = if action == LEFT {
                    ALPHABET.len() - 1
                } else {
                    1
                };
                self.character = (self.character + offset) % ALPHABET.len();
            }
            TEXT_ACCEPTED if matches!(self.page, Page::Edit(_)) => {
                self.edited = input.into();
                self.finish_edit();
            }
            TEXT_CANCELLED => {}
            TEXT_UNAVAILABLE => {
                self.message = "System keyboard unavailable. Use the character picker below."
            }
            ACTIVATE if usize::from(argument) < self.commands.len() => {
                let command = self.commands.remove(usize::from(argument));
                self.execute(command);
            }
            _ => {}
        }
    }

    pub fn tick(&mut self) -> bool {
        let selected = self.online.selected();
        let changed = self.online.tick();
        self.account_changed(selected);
        let bookmark_changed = std::mem::take(&mut self.bookmark_changed);
        changed || bookmark_changed
    }

    pub fn shutdown(&mut self) {
        self.online.shutdown();
    }

    pub(super) fn can_agent_close(&self) -> bool {
        matches!(self.page, Page::Home) && !self.online.agent_profile_refreshing()
    }

    fn select_offline_profile(&mut self, index: usize) -> Result<(), &'static str> {
        let prior_online = self.online.selected();
        self.online.offline().map_err(night_online::error_label)?;
        self.account_changed(prior_online);
        if self.preferences.profile != index {
            let mut next = self.preferences.clone();
            next.profile = index;
            if !self.save(next) {
                return Err(self.message);
            }
            if matches!(self.target, Target::World(_)) {
                self.target = Target::Menu;
            }
        }
        Ok(())
    }

    pub(super) fn select_agent_profile(
        &mut self,
        profile: ProfileSelection,
        principal: &Principal,
    ) -> Result<&'static str, &'static str> {
        if !matches!(self.page, Page::Home) {
            return Err("Return to the Night home page before selecting a profile.");
        }
        match profile {
            ProfileSelection::Offline(identity) => {
                let index = self
                    .preferences
                    .profiles
                    .iter()
                    .position(|p| p.identity == identity)
                    .ok_or("The offline profile does not exist.")?;
                self.select_offline_profile(index)?;
                Ok("selected")
            }
            ProfileSelection::Online(id) => {
                let prior = self.online.selected();
                let result = self.online.select_with_agent(id, principal);
                self.account_changed(prior);
                result
            }
        }
    }

    fn account_changed(&mut self, previous: Option<horizon_wiiu_microsoft::ProfileId>) {
        if self.online.selected() != previous && matches!(self.target, Target::World(_)) {
            self.target = Target::Menu;
        }
    }

    fn back(&mut self) {
        let page = match &self.page {
            Page::Items(List::Worlds | List::Servers, _) => Page::Library,
            Page::Items(List::Instances, _) | Page::About(_) => Page::Versions,
            Page::Items(List::Reports, _) | Page::Benchmark(_) => Page::Settings,
            Page::Profile(_) => Page::Items(List::Profiles, 0),
            Page::Server(_) => Page::Items(List::Servers, 0),
            Page::Confirm { profile, index } => {
                if *profile {
                    Page::Profile(*index)
                } else {
                    Page::Server(*index)
                }
            }
            Page::Edit(edit) => Page::Items(edit.list(), 0),
            Page::Report(_, _) => Page::Items(List::Reports, 0),
            _ => Page::Home,
        };
        self.show(page);
    }

    fn execute(&mut self, command: Command) {
        let mut next = self.preferences.clone();
        match command {
            Command::Back => self.back(),
            Command::Benchmark(scene) => {
                self.benchmark = Some(scene);
                self.show(Page::Home);
                self.message =
                    night_online::tr(if BENCHMARK_SCENES[scene].1 == "benchmark_stationary" {
                        "benchmark_stationary_start_help"
                    } else {
                        "benchmark_start_help"
                    });
            }
            Command::Online => {
                self.online.open();
                self.show(Page::Online);
            }
            Command::Show(page) => self.show(page),
            Command::Profile(index) => match self.select_offline_profile(index) {
                Ok(()) => self.show(Page::Items(List::Profiles, 0)),
                Err(message) => self.message = message,
            },
            Command::Server(index) => {
                next.server = Some(index);
                let address = next.servers[index].address.clone();
                if self.save(next) {
                    self.target = Target::Server(address);
                    self.benchmark = None;
                    self.show(Page::Home);
                }
            }
            Command::Instance(id) => {
                if self.installed(&id) != ResourceStatus::Ready {
                    self.message = "The selected installation is no longer available.";
                    return;
                }
                next.instance = id;
                next.server = None;
                if self.save(next) {
                    self.target = Target::Menu;
                    self.benchmark = None;
                    self.show(Page::Home);
                }
            }
            Command::World(id) => {
                if self
                    .world(&id)
                    .is_some_and(|world| world.unavailable.is_none())
                {
                    if next.server.take().is_some() && !self.save(next) {
                        return;
                    }
                    self.target = Target::World(id);
                    self.benchmark = None;
                    self.show(Page::Home);
                } else {
                    self.message = "The selected world is no longer available.";
                }
            }
            Command::ClearTarget => {
                next.server = None;
                if self.save(next) {
                    self.benchmark = None;
                    self.target = Target::Menu;
                    self.show(Page::Home);
                }
            }
            Command::Remove {
                profile: true,
                index,
            } => {
                if next.profiles.len() <= 1 {
                    return;
                }
                next.profiles.remove(index);
                if next.profile == index {
                    next.profile = 0;
                } else if next.profile > index {
                    next.profile -= 1;
                }
                if self.save(next) {
                    self.show(Page::Items(List::Profiles, 0));
                }
            }
            Command::Remove {
                profile: false,
                index,
            } => match self.remove_server(next, index) {
                Ok(_) => self.show(Page::Items(List::Servers, 0)),
                Err(message) => self.message = message,
            },
            Command::Toggle(flag) => {
                match flag {
                    SWAP_AB => next.settings.swap_ab = !next.settings.swap_ab,
                    SWAP_XY => next.settings.swap_xy = !next.settings.swap_xy,
                    _ => next.settings.touch = !next.settings.touch,
                }
                self.save(next);
            }
            Command::Edit(edit, text) => {
                self.edited = text;
                self.character = 0;
                self.show(Page::Edit(edit));
            }
            Command::Keyboard => self.keyboard = true,
            Command::AddCharacter => {
                if let Page::Edit(edit) = &self.page {
                    if self.edited.len() < usize::from(edit.limit()) {
                        self.edited.push(char::from(ALPHABET[self.character]));
                    }
                }
            }
            Command::EraseCharacter => {
                self.edited.pop();
            }
            Command::FinishEdit => self.finish_edit(),
        }
    }

    fn finish_edit(&mut self) {
        let Page::Edit(edit) = self.page.clone() else {
            return;
        };
        let text = self.edited.trim();
        let mut next = self.preferences.clone();
        match &edit {
            Edit::NewProfile => {
                if !store::identity(text)
                    || next.profiles.len() >= store::ENTRIES
                    || next
                        .profiles
                        .iter()
                        .any(|p| p.identity.eq_ignore_ascii_case(text))
                {
                    self.message =
                        "Use a unique identity with 1-16 letters, digits or underscores.";
                    return;
                }
                next.profiles.push(Profile {
                    name: text.into(),
                    identity: text.into(),
                });
                next.profile = next.profiles.len() - 1;
            }
            Edit::Profile(index) if store::label(text, 24) => {
                next.profiles[*index].name = text.into()
            }
            Edit::NewServerName | Edit::ServerName(_) if store::label(text, 24) => {
                let (index, initial) = match edit {
                    Edit::ServerName(index) => (Some(index), next.servers[index].address.clone()),
                    _ => (None, String::new()),
                };
                self.page = Page::Edit(Edit::Address {
                    index,
                    name: text.into(),
                });
                self.edited = initial;
                return;
            }
            Edit::Address { index, name } => {
                let result = Self::server_record(name, text)
                    .and_then(|server| self.save_server(next, *index, server));
                match result {
                    Ok(()) => self.show(Page::Items(List::Servers, 0)),
                    Err(message) => self.message = message,
                }
                return;
            }
            _ => {
                self.message = "Enter a label with 1-24 bytes and no control characters.";
                return;
            }
        }
        if self.save(next) {
            self.show(Page::Items(edit.list(), 0));
        }
    }

    pub fn model(&mut self) -> LocalMenu {
        self.commands.clear();
        let status = self.installed(&self.preferences.instance);
        let online = self.online.selected_label();
        let requires_account = online.is_some() && self.online.active().is_none();
        let profile_refreshing = self.online.agent_profile_refreshing();
        let report = match self.page {
            Page::Report(index, _) => self
                .items
                .get(index)
                .and_then(|item| self.report(&item.key)),
            _ => None,
        };
        let mut menu = LocalMenu {
            profile: Text::new(online.map_or(
                &self.preferences.profiles[self.preferences.profile].name,
                |(name, _)| name,
            )),
            play_detail: Text::new(if status != ResourceStatus::Ready {
                status.text()
            } else if let Some(scene) = self.benchmark {
                night_online::tr(BENCHMARK_SCENES[scene].1)
            } else if profile_refreshing {
                night_online::tr("refreshing")
            } else if requires_account {
                online.map_or("", |(_, status)| status)
            } else {
                match &self.target {
                    Target::Menu => "Native game menu",
                    Target::World(id) => id,
                    Target::Server(address) => address,
                }
            }),
            ready: u8::from(
                status == ResourceStatus::Ready
                    && (self.benchmark.is_some()
                        || (!profile_refreshing
                            && !requires_account
                            && (!ACCOUNT_FIXTURE || online.is_none()))),
            ),
            settings: (if self.preferences.settings.swap_ab {
                SWAP_AB
            } else {
                0
            }) | (if self.preferences.settings.swap_xy {
                SWAP_XY
            } else {
                0
            }) | (if self.preferences.settings.touch {
                TOUCH
            } else {
                0
            }),
            ..LocalMenu::default()
        };
        if matches!(self.page, Page::Online) {
            self.online.model(&mut menu);
            return menu;
        }
        let mut row = |label: &str, detail: &str, state, command| {
            if let Some(dest) = menu.rows.get_mut(self.commands.len()) {
                *dest = LocalRow {
                    label: Text::new(label),
                    detail: Text::new(detail),
                    state,
                };
                self.commands.push(command);
            }
        };
        let (title, description) = match self.page.clone() {
            Page::Home => (
                "",
                if requires_account {
                    self.online.status_message()
                } else {
                    ""
                },
            ),
            Page::Online => unreachable!(),
            Page::Library => {
                row(
                    "Local worlds",
                    "From this installation",
                    ACTIVE,
                    Command::Show(Page::Items(List::Worlds, 0)),
                );
                row(
                    "Saved servers",
                    "Offline identity",
                    ACTIVE,
                    Command::Show(Page::Items(List::Servers, 0)),
                );
                row(
                    "Use game menu",
                    "Clear the direct target",
                    if matches!(self.target, Target::Menu) && self.benchmark.is_none() {
                        SELECTED
                    } else {
                        ACTIVE
                    },
                    Command::ClearTarget,
                );
                row("Back", "", ACTIVE, Command::Back);
                (
                    "Worlds & servers",
                    "Choose a target, then select Start Game on Play.",
                )
            }
            Page::Settings => {
                for (title, flag, on) in [
                    ("Swap A and B", SWAP_AB, self.preferences.settings.swap_ab),
                    ("Swap X and Y", SWAP_XY, self.preferences.settings.swap_xy),
                    ("GamePad touch", TOUCH, self.preferences.settings.touch),
                ] {
                    row(
                        title,
                        if on { "On" } else { "Off" },
                        ACTIVE,
                        Command::Toggle(flag),
                    );
                }
                row(
                    night_online::tr("benchmark"),
                    night_online::tr("benchmark_preset"),
                    if status == ResourceStatus::Ready {
                        ACTIVE
                    } else {
                        DISABLED
                    },
                    Command::Show(Page::Benchmark(0)),
                );
                row(
                    "Reports",
                    "Existing benchmark results",
                    ACTIVE,
                    Command::Show(Page::Items(List::Reports, 0)),
                );
                row("Back", "", ACTIVE, Command::Back);
                (
                    "Settings",
                    "Button swaps apply to the game. Touch controls Night navigation.",
                )
            }
            Page::Versions => {
                row(
                    "Installed resources",
                    status.text(),
                    ACTIVE,
                    Command::Show(Page::Items(List::Instances, 0)),
                );
                row(
                    "About this build",
                    "Verified build identity",
                    ACTIVE,
                    Command::Show(Page::About(0)),
                );
                row("Back", "", ACTIVE, Command::Back);
                (
                    "Version & resources",
                    "Select an existing compatible Horizon preparation.",
                )
            }
            Page::About(page) => {
                for (label, value) in self.about.iter().skip(page * 4).take(4) {
                    row(label, value, DISABLED, Command::Back);
                }
                if (page + 1) * 4 < self.about.len() {
                    row(
                        "More build information",
                        "",
                        ACTIVE,
                        Command::Show(Page::About(page + 1)),
                    );
                }
                if page > 0 {
                    row(
                        "Previous build information",
                        "",
                        ACTIVE,
                        Command::Show(Page::About(page - 1)),
                    );
                }
                row("Back", "", ACTIVE, Command::Back);
                ("About Horizon Wii U", "CafeOS / PowerPC")
            }
            Page::Items(kind, page) => {
                let limit = if matches!(kind, List::Profiles) {
                    2
                } else {
                    LIST_ROWS
                };
                let start = page * limit;
                if matches!(kind, List::Profiles) && page == 0 {
                    row(night_online::tr("accounts"), "", ACTIVE, Command::Online);
                }
                for (index, item) in self.items.iter().enumerate().skip(start).take(limit) {
                    let action = match kind {
                        List::Profiles => Command::Show(Page::Profile(index)),
                        List::Servers => Command::Show(Page::Server(index)),
                        List::Instances => Command::Instance(item.key.clone()),
                        List::Worlds => Command::World(item.key.clone()),
                        List::Reports => Command::Show(Page::Report(index, 0)),
                    };
                    row(&item.label, &item.detail, item.state, action);
                }
                let add = match kind {
                    List::Profiles if self.preferences.profiles.len() < store::ENTRIES => {
                        Some(("Create offline profile", Edit::NewProfile))
                    }
                    List::Servers if self.preferences.servers.len() < store::ENTRIES => {
                        Some(("Add server", Edit::NewServerName))
                    }
                    _ => None,
                };
                // Keep six rows on both displays. A later page can go back
                // through the preceding page before reaching the parent.
                if let Some((label, edit)) = add {
                    row(label, "", ACTIVE, Command::Edit(edit, String::new()));
                }
                if self.items.len() > start + limit {
                    row(
                        "Next page",
                        "",
                        ACTIVE,
                        Command::Show(Page::Items(kind, page + 1)),
                    );
                }
                if page > 0 {
                    row(
                        "Previous page",
                        "",
                        ACTIVE,
                        Command::Show(Page::Items(kind, page - 1)),
                    );
                } else {
                    row("Back", "", ACTIVE, Command::Back);
                }
                match kind {
                    List::Profiles => (
                        "Offline profiles",
                        "Choose an offline identity or manage Microsoft accounts.",
                    ),
                    List::Instances => (
                        "Installed resources",
                        "Only compatible preparations can be selected.",
                    ),
                    List::Worlds => (
                        "Local worlds",
                        if self.items.is_empty() {
                            "No saved worlds in this installation."
                        } else {
                            "Only compatible worlds for the selected identity can start here."
                        },
                    ),
                    List::Servers => (
                        "Saved servers",
                        if self.items.is_empty() {
                            "Add a hostname or IP address to get started."
                        } else {
                            "Select an endpoint to use on Play."
                        },
                    ),
                    List::Reports => (
                        "Diagnostic reports",
                        if self.items.is_empty() {
                            "No benchmark JSON reports in this installation."
                        } else {
                            "Read existing local reports. Nothing is uploaded."
                        },
                    ),
                }
            }
            Page::Profile(index) => {
                let profile = &self.preferences.profiles[index];
                row(
                    "Use this profile",
                    &profile.identity,
                    if index == self.preferences.profile {
                        SELECTED
                    } else {
                        ACTIVE
                    },
                    Command::Profile(index),
                );
                row(
                    "Rename label",
                    &profile.name,
                    ACTIVE,
                    Command::Edit(Edit::Profile(index), profile.name.clone()),
                );
                row(
                    "Remove profile",
                    if self.preferences.profiles.len() > 1 {
                        "Confirm removal"
                    } else {
                        "Keep at least one profile"
                    },
                    if self.preferences.profiles.len() > 1 {
                        ACTIVE
                    } else {
                        DISABLED
                    },
                    Command::Show(Page::Confirm {
                        profile: true,
                        index,
                    }),
                );
                row("Back", "", ACTIVE, Command::Back);
                (
                    "Offline profile",
                    "The login identity stays fixed when the launcher label changes.",
                )
            }
            Page::Server(index) => {
                let server = &self.preferences.servers[index];
                row(
                    "Use this server",
                    &server.address,
                    ACTIVE,
                    Command::Server(index),
                );
                row(
                    "Edit server",
                    &server.name,
                    ACTIVE,
                    Command::Edit(Edit::ServerName(index), server.name.clone()),
                );
                row(
                    "Remove server",
                    "Confirm removal",
                    ACTIVE,
                    Command::Show(Page::Confirm {
                        profile: false,
                        index,
                    }),
                );
                row("Back", "", ACTIVE, Command::Back);
                ("Saved server", "Connections use the selected profile.")
            }
            Page::Confirm { profile, index } => {
                row("Cancel", "Keep this entry", ACTIVE, Command::Back);
                row(
                    "Confirm removal",
                    "Remove from Night",
                    ACTIVE,
                    Command::Remove { profile, index },
                );
                (
                    "Confirm removal",
                    if profile {
                        "This removes the local profile entry. World data and UUIDs are preserved."
                    } else {
                        "This removes the endpoint from Night's saved list."
                    },
                )
            }
            Page::Edit(edit) => {
                menu.mode = EDITOR;
                let initial = self
                    .edited
                    .chars()
                    .rev()
                    .take(56)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>();
                row(
                    "Open system keyboard",
                    "Type text. Press Minus to close.",
                    ACTIVE,
                    Command::Keyboard,
                );
                row(
                    "Append character",
                    &char::from(ALPHABET[self.character]).to_string(),
                    ACTIVE,
                    Command::AddCharacter,
                );
                row("Delete last character", "", ACTIVE, Command::EraseCharacter);
                row("Continue", &initial, ACTIVE, Command::FinishEdit);
                row("Cancel", "", ACTIVE, Command::Back);
                if std::mem::take(&mut self.keyboard) {
                    menu.input = Text::new(&self.edited);
                    menu.input_limit = edit.limit();
                }
                (
                    edit.caption(),
                    "Use the keyboard or choose a character with Left/Right.",
                )
            }
            Page::Benchmark(page) => {
                for (index, (_, key)) in BENCHMARK_SCENES
                    .iter()
                    .enumerate()
                    .skip(page * LIST_ROWS)
                    .take(LIST_ROWS)
                {
                    row(
                        night_online::tr(key),
                        night_online::tr(if *key == "benchmark_stationary" {
                            "benchmark_stationary_detail"
                        } else {
                            "benchmark_preset"
                        }),
                        if self.benchmark == Some(index) {
                            SELECTED
                        } else {
                            ACTIVE
                        },
                        Command::Benchmark(index),
                    );
                }
                if (page + 1) * LIST_ROWS < BENCHMARK_SCENES.len() {
                    row(
                        night_online::tr("next"),
                        "",
                        ACTIVE,
                        Command::Show(Page::Benchmark(page + 1)),
                    );
                }
                if page > 0 {
                    row(
                        night_online::tr("previous"),
                        "",
                        ACTIVE,
                        Command::Show(Page::Benchmark(page - 1)),
                    );
                }
                row(night_online::tr("back"), "", ACTIVE, Command::Back);
                (
                    night_online::tr("benchmark"),
                    night_online::tr("benchmark_select"),
                )
            }
            Page::Report(index, page) => {
                if let Some(fields) = &report {
                    for (label, value) in fields.iter().skip(page * 3).take(3) {
                        row(label, value, DISABLED, Command::Back);
                    }
                    if (page + 1) * 3 < fields.len() {
                        row(
                            "More",
                            "",
                            ACTIVE,
                            Command::Show(Page::Report(index, page + 1)),
                        );
                    }
                    if page > 0 {
                        row(
                            "Previous",
                            "",
                            ACTIVE,
                            Command::Show(Page::Report(index, page - 1)),
                        );
                    }
                }
                row("Back", "", ACTIVE, Command::Back);
                (
                    "Benchmark report",
                    if report.is_some() {
                        "Recorded measurements from the local report."
                    } else {
                        "This file is missing, invalid, or uses an unsupported format."
                    },
                )
            }
        };
        menu.title = Text::new(title);
        menu.description = Text::new(if self.message.is_empty() {
            description
        } else {
            self.message
        });
        menu.count = self.commands.len() as u8;
        menu
    }
}

fn scalar(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => Some(value.to_string()),
        _ => None,
    }
}

fn entries(directory: &Path, directory_entries: bool) -> Vec<String> {
    if !plain(directory, true) {
        return Vec::new();
    }
    let mut names = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| {
                if directory_entries {
                    kind.is_dir()
                } else {
                    kind.is_file()
                }
            })
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| store::identifier(name))
        .take(256)
        .collect::<Vec<_>>();
    names.sort_by_key(|name| name.to_ascii_lowercase());
    names
}

fn directories(path: &Path) -> Vec<String> {
    entries(path, true)
}

#[path = "night_test_world.rs"]
mod night_test_world;
pub(super) use night_test_world::TestWorldRequest;

#[path = "night_tools.rs"]
mod night_tools;
