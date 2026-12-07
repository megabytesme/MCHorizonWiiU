//! Launcher side of the in-process Cafe game handoff.
use crate::config::{Instance, LaunchConfig, PreparedResources, Resources, WorldOrServer};
use crate::local_wire::LocalMenu;
use crate::session::{
    ExitWork, LiveEvent, PreparePoll, ReturnTo, SaveError, SavePoll, SessionDriver, SessionFactory,
    StartError, StartMode,
};

const DEFAULT_ROOT: &str = "/vol/external01/wiiu/apps/HorizonWiiU";

extern "C" {
    fn horizon_wiiu_app_root() -> *const core::ffi::c_char;
    fn horizon_night_local(
        output: *mut LocalMenu,
        command: u8,
        index: u8,
        input: *const u8,
        len: usize,
    );
    fn horizon_hosted_game_run() -> i32;
}

fn app_root() -> &'static str {
    static ROOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| unsafe {
        let ptr = horizon_wiiu_app_root();
        if ptr.is_null() {
            DEFAULT_ROOT.to_owned()
        } else {
            std::ffi::CStr::from_ptr(ptr)
                .to_str()
                .unwrap_or(DEFAULT_ROOT)
                .to_owned()
        }
    })
    .as_str()
}

fn resource_dir() -> &'static str {
    static RES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    RES.get_or_init(|| format!("{}/.local/horizon-client/26.3", app_root()))
        .as_str()
}

pub(crate) fn hosted_instance() -> Instance<'static> {
    Instance {
        game_directory: app_root(),
        target: WorldOrServer::GameMenu,
        resources: Resources::Prepared(PreparedResources {
            directory: resource_dir(),
            game_version: "26.3",
            // The offline builder records the full resource inventory independently.
            // The game validates the installed preparation manifest on startup.
            manifest_sha256: None,
        }),
    }
}

pub(crate) fn local_menu(command: u8, index: u8, input: &str) -> LocalMenu {
    let mut output = LocalMenu::default();
    unsafe { horizon_night_local(&mut output, command, index, input.as_ptr(), input.len()) };
    output
}

pub(crate) struct CafeFactory;

pub(crate) struct CafeDriver {
    outcome: Option<ReturnTo>,
}

impl SessionFactory for CafeFactory {
    type Driver = CafeDriver;

    fn start(&mut self, _: LaunchConfig<'_>, _: StartMode) -> Result<CafeDriver, StartError> {
        Ok(CafeDriver { outcome: None })
    }
}

impl CafeDriver {
    // The caller has released the shell GPU and CPU buffers. The borrowed
    // foreground loop runs until the game acknowledges save and teardown.
    pub(crate) fn run(&mut self) -> bool {
        let code = unsafe { horizon_hosted_game_run() };
        self.outcome = Some(match code {
            0 => ReturnTo::Cancelled,
            1 => ReturnTo::Saved,
            2 => ReturnTo::StartError(StartError::Resources),
            5 => ReturnTo::StartError(StartError::Target),
            _ => ReturnTo::StartError(StartError::Engine),
        });
        code == 4
    }
}

impl SessionDriver for CafeDriver {
    fn poll_prepare(&mut self) -> PreparePoll {
        PreparePoll::Ready
    }

    fn poll_live(&mut self) -> LiveEvent {
        self.outcome
            .take()
            .map_or(LiveEvent::Continue, LiveEvent::Ended)
    }

    fn begin_save(&mut self) {}
    fn poll_save(&mut self) -> SavePoll {
        SavePoll::Failed(SaveError::Shutdown)
    }
    fn begin_stop(&mut self) {}
    fn poll_stop(&mut self) -> bool {
        true
    }
    fn foreground(&mut self, _: bool) {}
    fn shutdown_for_exit(&mut self, _: ExitWork) -> Result<(), SaveError> {
        Ok(())
    }
}
