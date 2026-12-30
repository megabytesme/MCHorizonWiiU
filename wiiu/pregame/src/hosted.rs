//! Launcher side of the in-process Cafe game handoff.
use crate::config::{Instance, LaunchConfig, PreparedResources, Resources, WorldOrServer};
use crate::local_wire::LocalMenu;
use crate::session::{
    ExitWork, LiveEvent, PreparePoll, ReturnTo, SaveError, SavePoll, SessionDriver, SessionFactory,
    StartError, StartMode,
};

use core::ffi::CStr;

const DEFAULT_ROOT: &str = "/vol/external01/wiiu/apps/MCHorizonWiiU";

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
    unsafe {
        let ptr = horizon_wiiu_app_root();
        if ptr.is_null() {
            DEFAULT_ROOT
        } else {
            CStr::from_ptr(ptr).to_str().unwrap_or(DEFAULT_ROOT)
        }
    }
}

fn mc_version() -> &'static str {
    match option_env!("HORIZON_NIGHT_MINECRAFT") {
        Some(v) if !v.is_empty() => v,
        _ => "26.3",
    }
}

fn resource_dir() -> &'static str {
    const PREFIX: &[u8] = b"/.local/horizon-client/";
    const FALLBACK: &str = "/vol/external01/wiiu/apps/MCHorizonWiiU/.local/horizon-client/26.3";
    static mut BUF: [u8; 320] = [0; 320];
    static mut LEN: usize = 0;
    static ONCE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
    if ONCE.load(core::sync::atomic::Ordering::Acquire) != 2 {
        if ONCE
            .compare_exchange(
                0,
                1,
                core::sync::atomic::Ordering::AcqRel,
                core::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
        {
            let root = app_root().as_bytes();
            let ver = mc_version().as_bytes();
            let total = root.len() + PREFIX.len() + ver.len();
            unsafe {
                if total <= 320 {
                    let dst = core::ptr::addr_of_mut!(BUF).cast::<u8>();
                    core::ptr::copy_nonoverlapping(root.as_ptr(), dst, root.len());
                    core::ptr::copy_nonoverlapping(
                        PREFIX.as_ptr(),
                        dst.add(root.len()),
                        PREFIX.len(),
                    );
                    core::ptr::copy_nonoverlapping(
                        ver.as_ptr(),
                        dst.add(root.len() + PREFIX.len()),
                        ver.len(),
                    );
                    core::ptr::addr_of_mut!(LEN).write(total);
                }
            }
            ONCE.store(2, core::sync::atomic::Ordering::Release);
        } else {
            while ONCE.load(core::sync::atomic::Ordering::Acquire) != 2 {
                core::hint::spin_loop();
            }
        }
    }
    unsafe {
        let len = core::ptr::addr_of!(LEN).read();
        if len == 0 {
            FALLBACK
        } else {
            let slice = core::slice::from_raw_parts(core::ptr::addr_of!(BUF).cast::<u8>(), len);
            core::str::from_utf8(slice).unwrap_or(FALLBACK)
        }
    }
}

pub(crate) fn hosted_instance() -> Instance<'static> {
    Instance {
        game_directory: app_root(),
        target: WorldOrServer::GameMenu,
        resources: Resources::Prepared(PreparedResources {
            directory: resource_dir(),
            game_version: mc_version(),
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
    // Returns raw host code: 6 = Aroma RPX handoff in progress, 4 = fatal exit.
    pub(crate) fn run(&mut self) -> i32 {
        let code = unsafe { horizon_hosted_game_run() };
        self.outcome = Some(match code {
            0 | 6 => ReturnTo::Cancelled,
            1 => ReturnTo::Saved,
            2 => ReturnTo::StartError(StartError::Resources),
            5 => ReturnTo::StartError(StartError::Target),
            _ => ReturnTo::StartError(StartError::Engine),
        });
        code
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
