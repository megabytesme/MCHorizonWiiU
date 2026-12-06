extern crate self as horizon_client;

pub mod presentation {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct WorldResolution {
        pub requested_scale: u32,
        pub effective_scale: u32,
        pub dimensions: [[u32; 2]; 2],
        pub surface_bytes: u32,
    }
}

#[path = "source/wiiu/loading_host/world_scale.rs"]
mod world_scale;

use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

static SERIAL: Mutex<()> = Mutex::new(());
static PROFILE_MASK: AtomicU32 = AtomicU32::new(0);
static LAST_TRY_MEM1_MASK: AtomicU32 = AtomicU32::new(0);
static LAST_BEGIN_MASK_TV: AtomicU32 = AtomicU32::new(0);
static LAST_BEGIN_MASK_DRC: AtomicU32 = AtomicU32::new(0);
static CREATES: AtomicUsize = AtomicUsize::new(0);
static TRY_MEM1_CALLS: AtomicUsize = AtomicUsize::new(0);
static DESTROYS: AtomicUsize = AtomicUsize::new(0);
static BEGINS: AtomicUsize = AtomicUsize::new(0);
static COMPOSITES: AtomicUsize = AtomicUsize::new(0);
static RESTORES: AtomicUsize = AtomicUsize::new(0);
static FAIL_CREATE: AtomicBool = AtomicBool::new(false);

fn reset_mocks() {
    PROFILE_MASK.store(0, SeqCst);
    LAST_TRY_MEM1_MASK.store(0, SeqCst);
    LAST_BEGIN_MASK_TV.store(0, SeqCst);
    LAST_BEGIN_MASK_DRC.store(0, SeqCst);
    for c in [&CREATES, &TRY_MEM1_CALLS, &DESTROYS, &BEGINS, &COMPOSITES, &RESTORES] {
        c.store(0, SeqCst);
    }
    FAIL_CREATE.store(false, SeqCst);
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_profile_mem1_mode() -> u32 {
    PROFILE_MASK.load(SeqCst)
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_world_scale_create(
    dimensions: *const u32,
    surface_bytes: *mut u32,
) -> *mut c_void {
    CREATES.fetch_add(1, SeqCst);
    if FAIL_CREATE.load(SeqCst) {
        return std::ptr::null_mut();
    }
    let dims = unsafe { std::slice::from_raw_parts(dimensions, 4) };
    unsafe {
        *surface_bytes = if dims == [1440, 809, 641, 360] {
            11_378_688
        } else {
            8 * (dims[0] * dims[1] + dims[2] * dims[3])
        };
    }
    Box::into_raw(Box::new(0xDEC0_DE01u32)).cast()
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_world_scale_try_mem1(scale: *mut c_void, mem1_mask: u32) {
    assert!(!scale.is_null() && mem1_mask != 0);
    TRY_MEM1_CALLS.fetch_add(1, SeqCst);
    LAST_TRY_MEM1_MASK.store(mem1_mask, SeqCst);
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_world_scale_destroy(scale: *mut c_void) {
    assert!(!scale.is_null());
    DESTROYS.fetch_add(1, SeqCst);
    unsafe { drop(Box::from_raw(scale.cast::<u32>())) };
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_world_scale_begin(
    scale: *mut c_void,
    target: u32,
    clear: *const f32,
    mem1_mask: u32,
) {
    assert!(!scale.is_null() && target < 2 && !clear.is_null());
    BEGINS.fetch_add(1, SeqCst);
    if target == 0 {
        LAST_BEGIN_MASK_TV.store(mem1_mask, SeqCst);
    } else {
        LAST_BEGIN_MASK_DRC.store(mem1_mask, SeqCst);
    }
}

#[no_mangle]
unsafe extern "C" fn horizon_gx2_world_scale_end(
    scale: *mut c_void,
    target: u32,
    viewport: *const u32,
    composite: bool,
) {
    assert!(!scale.is_null() && target < 2 && !viewport.is_null());
    RESTORES.fetch_add(1, SeqCst);
    if composite {
        COMPOSITES.fetch_add(1, SeqCst);
    }
}

#[test]
fn default_off_never_requests_mem1() {
    let _guard = SERIAL.lock().unwrap();
    reset_mocks();
    let viewports = [[0, 0, 1920, 1079], [0, 0, 854, 480]];
    let clear = [0.0, 0.0, 0.0, 1.0];

    let mut scale = world_scale::WorldScale::default();
    scale.prepare(75, viewports, None);
    assert_eq!(CREATES.load(SeqCst), 1);
    assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 0);
    let res = scale.resolution().unwrap();
    assert_eq!(res.dimensions, [[1440, 809], [641, 360]]);
    assert_eq!(res.surface_bytes, 11_378_688);

    let tv = scale.bind(0, viewports[0], &clear).unwrap();
    assert_eq!(tv.size, [1440, 809]);
    let tv_id = tv.identity();
    tv.composite();
    let drc = scale.bind(1, viewports[1], &clear).unwrap();
    assert_eq!(drc.size, [641, 360]);
    assert_eq!(drc.identity(), tv_id);
    drc.composite();
    assert_eq!(LAST_BEGIN_MASK_TV.load(SeqCst), 0);
    assert_eq!(COMPOSITES.load(SeqCst), 2);
    assert_eq!(RESTORES.load(SeqCst), 2);
}

#[test]
fn mem1_arms_forward_masks_on_75_and_gate_on_other_scales_or_retry() {
    let _guard = SERIAL.lock().unwrap();
    let viewports = [[0, 0, 1920, 1079], [0, 0, 854, 480]];
    let clear = [0.0, 0.0, 0.0, 1.0];

    for mask in [0x1u32, 0x2, 0x3, 0xC, 0xF] {
        reset_mocks();
        PROFILE_MASK.store(mask | 0xDEAD_0000, SeqCst);
        let mut scale = world_scale::WorldScale::default();
        scale.prepare(75, viewports, None);
        assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 1);
        assert_eq!(LAST_TRY_MEM1_MASK.load(SeqCst), mask);

        let tv = scale.bind(0, viewports[0], &clear).unwrap();
        tv.composite();
        let drc = scale.bind(1, viewports[1], &clear).unwrap();
        drop(drc); /* Non-composite drop still restores WHB output! */
        assert_eq!(LAST_BEGIN_MASK_TV.load(SeqCst), mask);
        assert_eq!(LAST_BEGIN_MASK_DRC.load(SeqCst), mask);
        assert_eq!(COMPOSITES.load(SeqCst), 1);
        assert_eq!(RESTORES.load(SeqCst), 2);

        /* Retry frame suppresses MEM1 mask without destroying scaled MEM2 pair. */
        scale.prepare(75, viewports, Some(Instant::now()));
        assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 1);
        let tv_retry = scale.bind(0, viewports[0], &clear).unwrap();
        drop(tv_retry);
        assert_eq!(LAST_BEGIN_MASK_TV.load(SeqCst), 0);

        /* Scale transition 75 -> 100 destroys native surfaces before switching to direct. */
        scale.prepare(100, viewports, None);
        assert_eq!(DESTROYS.load(SeqCst), 1);
        assert!(scale.bind(0, viewports[0], &clear).is_none());
    }
}

#[test]
fn failed_allocation_honors_two_second_retry_backoff() {
    let _guard = SERIAL.lock().unwrap();
    reset_mocks();
    FAIL_CREATE.store(true, SeqCst);
    PROFILE_MASK.store(0x3, SeqCst);

    let viewports = [[0, 0, 1920, 1079], [0, 0, 854, 480]];
    let t0 = Instant::now();
    let mut scale = world_scale::WorldScale::default();

    scale.prepare(75, viewports, Some(t0));
    assert_eq!(CREATES.load(SeqCst), 1);
    assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 0);
    assert_eq!(scale.resolution().unwrap().effective_scale, 100);

    /* Before 2s backoff expires: no new create call. */
    FAIL_CREATE.store(false, SeqCst);
    scale.prepare(75, viewports, Some(t0 + Duration::from_millis(1500)));
    assert_eq!(CREATES.load(SeqCst), 1);

    /* At 2s backoff deadline: retries create and recovers 75% scale. */
    scale.prepare(75, viewports, Some(t0 + Duration::from_secs(2)));
    assert_eq!(CREATES.load(SeqCst), 2);
    assert_eq!(scale.resolution().unwrap().effective_scale, 75);

    /* Next normal non-retry frame activates MEM1 on the recovered 75% pair. */
    scale.prepare(75, viewports, None);
    assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 1);
    assert_eq!(LAST_TRY_MEM1_MASK.load(SeqCst), 0x3);
}

#[test]
fn all_cbdb_mode_forwards_full_four_slot_mask_on_75_only() {
    let _guard = SERIAL.lock().unwrap();
    reset_mocks();
    PROFILE_MASK.store(0xF, SeqCst);

    let viewports = [[0, 0, 1920, 1079], [0, 0, 854, 480]];
    let clear = [0.0, 0.0, 0.0, 1.0];
    let mut scale = world_scale::WorldScale::default();

    scale.prepare(75, viewports, None);
    assert_eq!(TRY_MEM1_CALLS.load(SeqCst), 1);
    assert_eq!(LAST_TRY_MEM1_MASK.load(SeqCst), 0xF);
    let tv = scale.bind(0, viewports[0], &clear).unwrap();
    tv.composite();
    let drc = scale.bind(1, viewports[1], &clear).unwrap();
    drc.composite();
    assert_eq!(LAST_BEGIN_MASK_TV.load(SeqCst), 0xF);
    assert_eq!(LAST_BEGIN_MASK_DRC.load(SeqCst), 0xF);
    assert_eq!(COMPOSITES.load(SeqCst), 2);
}
