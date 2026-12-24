use horizon_client::presentation::WorldResolution;
use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

const ALLOCATION_RETRY_DELAY: Duration = Duration::from_secs(2);

const MEM1_TV_DEPTH: u32 = 1 << 0;
const MEM1_TV_COLOR: u32 = 1 << 1;
const MEM1_DRC_DEPTH: u32 = 1 << 2;
const MEM1_DRC_COLOR: u32 = 1 << 3;
const MEM1_ALL_CBDB: u32 = MEM1_TV_DEPTH | MEM1_TV_COLOR | MEM1_DRC_DEPTH | MEM1_DRC_COLOR;
const MEM1_VALID_MASK: u32 = MEM1_ALL_CBDB;

unsafe extern "C" {
    fn horizon_gx2_world_scale_create(
        dimensions: *const u32,
        surface_bytes: *mut u32,
    ) -> *mut c_void;
    fn horizon_gx2_profile_mem1_mode() -> u32;
    fn horizon_gx2_world_scale_try_mem1(scale: *mut c_void, mem1_mask: u32);
    fn horizon_gx2_world_scale_destroy(scale: *mut c_void);
    fn horizon_gx2_world_scale_begin(
        scale: *mut c_void,
        target: u32,
        clear: *const f32,
        mem1_mask: u32,
    );
    fn horizon_gx2_world_scale_end(
        scale: *mut c_void,
        target: u32,
        viewport: *const u32,
        composite: bool,
    );
    fn OSReport(format: *const std::ffi::c_char, ...);
}

fn select_mem1_mask(requested_scale: u32, is_retry: bool, profile_mask: u32) -> u32 {
    if requested_scale == 75 && !is_retry {
        profile_mask & MEM1_VALID_MASK
    } else {
        0
    }
}

/// Owns the TV and GamePad world surfaces on the same thread as WHB.
#[derive(Default)]
pub(super) struct WorldScale {
    native: Option<NonNull<c_void>>,
    request: Option<(u32, [[u32; 2]; 2])>,
    mem1_mask: u32,
    resolution: Option<WorldResolution>,
    retry_not_before: Option<Instant>,
}

impl WorldScale {
    pub(super) fn resolution(&self) -> Option<WorldResolution> {
        self.resolution
    }

    pub(super) fn prepare(
        &mut self,
        requested_scale: u32,
        viewports: [[u32; 4]; 2],
        retry_at: Option<Instant>,
    ) {
        let base = viewports.map(|[_, _, w, h]| [w, h]);
        let profile_mask = unsafe { horizon_gx2_profile_mem1_mode() };
        self.mem1_mask = select_mem1_mask(requested_scale, retry_at.is_some(), profile_mask);
        let request = Some((requested_scale, base));
        let percent = requested_scale.clamp(50, 100);
        if self.request == request {
            // A failed pair leaves only the direct WHB output. A retry
            // has no previous scaled allocation to destroy.
            let retry = self.native.is_none()
                && percent < 100
                && retry_at.is_some_and(|now| {
                    self.retry_not_before.is_none_or(|deadline| now >= deadline)
                });
            if !retry {
                self.prepare_mem1();
                return;
            }
        }
        // The preceding WHB frame ended with GX2DrawDone. Release the old pair
        // before allocating the replacement to avoid peaking at two live pairs.
        self.release();
        self.request = request;
        let mut resolution = WorldResolution {
            requested_scale,
            effective_scale: 100,
            dimensions: base,
            surface_bytes: 0,
        };
        let mut mode = c"direct";
        if percent < 100 {
            mode = c"direct_allocation_fallback";
            let dimensions = base.map(|size| size.map(|n| scaled_dimension(n, percent)));
            let native = unsafe {
                horizon_gx2_world_scale_create(
                    dimensions.as_flattened().as_ptr(),
                    &mut resolution.surface_bytes,
                )
            };
            self.native = NonNull::new(native);
            if self.native.is_some() {
                mode = c"fixed";
                resolution.effective_scale = percent;
                resolution.dimensions = dimensions;
            } else {
                self.retry_not_before = retry_at.map(|now| now + ALLOCATION_RETRY_DELAY);
            }
        }
        self.resolution = Some(resolution);
        self.prepare_mem1();
        let [[tv_w, tv_h], [drc_w, drc_h]] = resolution.dimensions;
        unsafe {
            OSReport(
                c"Horizon GX2 world resolution requested_scale=%u effective_scale=%u tv=%ux%u drc=%ux%u surface_bytes=%u mode=%s\n".as_ptr(),
                resolution.requested_scale,
                resolution.effective_scale,
                tv_w, tv_h, drc_w, drc_h,
                resolution.surface_bytes,
                mode.as_ptr(),
            );
        }
    }

    fn prepare_mem1(&self) {
        if let Some(native) = self.native.filter(|_| self.mem1_mask != 0) {
            unsafe { horizon_gx2_world_scale_try_mem1(native.as_ptr(), self.mem1_mask) };
        }
    }

    pub(super) fn release(&mut self) {
        if let Some(native) = self.native.take() {
            unsafe { horizon_gx2_world_scale_destroy(native.as_ptr()) };
        }
        self.request = None;
        self.resolution = None;
        self.retry_not_before = None;
    }

    pub(super) fn bind(
        &self,
        target: u32,
        viewport: [u32; 4],
        clear: &[f32; 4],
    ) -> Option<WorldTarget<'_>> {
        let native = self.native?;
        let size = self.resolution?.dimensions[target as usize];
        unsafe {
            horizon_gx2_world_scale_begin(native.as_ptr(), target, clear.as_ptr(), self.mem1_mask);
        }
        Some(WorldTarget {
            native,
            target,
            viewport,
            size,
            composite: false,
            _owner: self,
        })
    }
}

fn scaled_dimension(pixels: u32, percent: u32) -> u32 {
    ((u64::from(pixels) * u64::from(percent) + 50) / 100).max(1) as u32
}

impl Drop for WorldScale {
    fn drop(&mut self) {
        self.release();
    }
}

/// Restores the WHB output even if an intervening world pass fails.
pub(super) struct WorldTarget<'a> {
    native: NonNull<c_void>,
    target: u32,
    viewport: [u32; 4],
    pub(super) size: [u32; 2],
    composite: bool,
    _owner: &'a WorldScale,
}

impl WorldTarget<'_> {
    pub(super) fn identity(&self) -> NonNull<c_void> {
        self.native
    }

    pub(super) fn composite(mut self) {
        self.composite = true;
    }
}

impl Drop for WorldTarget<'_> {
    fn drop(&mut self) {
        unsafe {
            horizon_gx2_world_scale_end(
                self.native.as_ptr(),
                self.target,
                self.viewport.as_ptr(),
                self.composite,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem1_mask_defaults_off_and_gates_on_75_non_retry() {
        assert_eq!(select_mem1_mask(75, false, 0), 0);
        assert_eq!(select_mem1_mask(75, false, MEM1_TV_DEPTH), MEM1_TV_DEPTH);
        assert_eq!(select_mem1_mask(75, false, MEM1_TV_COLOR), MEM1_TV_COLOR);
        assert_eq!(
            select_mem1_mask(75, false, MEM1_TV_COLOR | MEM1_TV_DEPTH),
            MEM1_TV_COLOR | MEM1_TV_DEPTH
        );
        assert_eq!(
            select_mem1_mask(75, false, MEM1_DRC_COLOR | MEM1_DRC_DEPTH),
            MEM1_DRC_COLOR | MEM1_DRC_DEPTH
        );
        assert_eq!(
            select_mem1_mask(75, false, MEM1_VALID_MASK),
            MEM1_VALID_MASK
        );
        assert_eq!(
            select_mem1_mask(75, false, MEM1_TV_DEPTH | MEM1_DRC_COLOR | MEM1_DRC_DEPTH),
            MEM1_TV_DEPTH | MEM1_DRC_COLOR | MEM1_DRC_DEPTH
        );
        // Non-75 scales and retry frames stay on stock MEM2.
        for scale in [50, 60, 70, 80, 90, 100] {
            assert_eq!(select_mem1_mask(scale, false, MEM1_VALID_MASK), 0);
        }
        assert_eq!(select_mem1_mask(75, true, MEM1_VALID_MASK), 0);
        // Unknown high bits are masked off.
        assert_eq!(
            select_mem1_mask(75, false, 0xFFFF_FFF0 | MEM1_TV_COLOR),
            MEM1_TV_COLOR
        );
        assert_eq!(select_mem1_mask(75, false, 0xFFFF_FFF0), 0);
    }

    #[test]
    fn scaled_dimensions_match_tv_and_gamepad_targets() {
        assert_eq!(scaled_dimension(1920, 75), 1440);
        assert_eq!(scaled_dimension(1080, 75), 810);
        assert_eq!(scaled_dimension(1079, 75), 809);
        assert_eq!(scaled_dimension(1280, 75), 960);
        assert_eq!(scaled_dimension(720, 75), 540);
        assert_eq!(scaled_dimension(854, 75), 641);
        assert_eq!(scaled_dimension(480, 75), 360);
        assert_eq!(scaled_dimension(854, 50), 427);
        assert_eq!(scaled_dimension(480, 50), 240);
        assert_eq!(scaled_dimension(0, 50), 1);
    }
}
