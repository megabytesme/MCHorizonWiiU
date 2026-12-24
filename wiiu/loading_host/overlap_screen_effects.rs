//! Frame-overlap compatibility plan for scaled screen-effect overlays
//! (`gx2-overlap-screen-effects.enable`, default-off).
//!
//! When `frame_overlap_active` is enabled, `horizon_loading_host_retire_overlap`
//! retires the previous overlapped pair at the top of `present()` before any
//! GPU-read buffer (`screen_overlays.geometry`, `hud` batch/atlas) is mutated,
//! and `horizon_loading_host_present_overlap` submits both TV and GamePad
//! targets without blocking on `WHBGfxFinishRender()`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OverlapScreenInputs {
    pub(crate) title: bool,
    pub(crate) has_terrain: bool,
    pub(crate) screenshot_pending: bool,
    pub(crate) view_hud_requested: bool,
    pub(crate) guarded_hud: bool,
    pub(crate) scaled_color_clear: bool,
    pub(crate) profile_frame_overlap: bool,
    pub(crate) guarded_hud_available: bool,
    pub(crate) use_guarded_upload: bool,
    pub(crate) shared_hud_upload: bool,
    pub(crate) screen_trial: bool,
    pub(crate) overlap_screen_effects: bool,
    pub(crate) overlap_retired_pair: u64,
    pub(crate) guarded_hud_reuse_prior_pair: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OverlapScreenPlan {
    pub(crate) overlap_blocked_by_screen: bool,
    pub(crate) frame_overlap_active: bool,
    pub(crate) prepared_retired_for_upload: bool,
    pub(crate) needs_bootstrap_terrain_wait: bool,
    pub(crate) screen_can_preupload: bool,
    pub(crate) use_overlap_present: bool,
    pub(crate) use_legacy_screen_present: bool,
}

impl OverlapScreenPlan {
    pub(crate) fn decide(i: OverlapScreenInputs) -> Self {
        let overlap_blocked_by_screen = i.screen_trial && !i.overlap_screen_effects;
        let frame_overlap_active = !i.title
            && i.has_terrain
            && !i.screenshot_pending
            && !i.view_hud_requested
            && !i.guarded_hud
            && !overlap_blocked_by_screen
            && !i.scaled_color_clear
            && i.profile_frame_overlap
            && i.guarded_hud_available;
        let prepared_retired_for_upload =
            i.use_guarded_upload || frame_overlap_active || i.shared_hud_upload;
        let needs_bootstrap_terrain_wait = prepared_retired_for_upload
            && frame_overlap_active
            && i.overlap_retired_pair == 0
            && !i.guarded_hud_reuse_prior_pair;
        let screen_can_preupload =
            i.screen_trial && (frame_overlap_active || i.guarded_hud_reuse_prior_pair);
        let use_overlap_present = frame_overlap_active;
        let use_legacy_screen_present = i.screen_trial && !frame_overlap_active;
        Self {
            overlap_blocked_by_screen,
            frame_overlap_active,
            prepared_retired_for_upload,
            needs_bootstrap_terrain_wait,
            screen_can_preupload,
            use_overlap_present,
            use_legacy_screen_present,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_inputs() -> OverlapScreenInputs {
        OverlapScreenInputs {
            title: false,
            has_terrain: true,
            screenshot_pending: false,
            view_hud_requested: false,
            guarded_hud: false,
            scaled_color_clear: false,
            profile_frame_overlap: true,
            guarded_hud_available: true,
            use_guarded_upload: false,
            shared_hud_upload: false,
            screen_trial: true,
            overlap_screen_effects: true,
            overlap_retired_pair: 42,
            guarded_hud_reuse_prior_pair: false,
        }
    }

    #[test]
    fn default_off_blocks_overlap_when_screen_trial_active() {
        let mut i = base_inputs();
        i.overlap_screen_effects = false;
        let plan = OverlapScreenPlan::decide(i);
        assert!(plan.overlap_blocked_by_screen);
        assert!(!plan.frame_overlap_active);
        assert!(!plan.use_overlap_present);
        assert!(plan.use_legacy_screen_present);
        assert!(!plan.screen_can_preupload);
    }

    #[test]
    fn enabled_keeps_overlap_active_during_screen_effects() {
        let plan = OverlapScreenPlan::decide(base_inputs());
        assert!(!plan.overlap_blocked_by_screen);
        assert!(plan.frame_overlap_active);
        assert!(plan.prepared_retired_for_upload);
        assert!(!plan.needs_bootstrap_terrain_wait);
        assert!(plan.screen_can_preupload);
        assert!(plan.use_overlap_present);
        assert!(!plan.use_legacy_screen_present);
    }

    #[test]
    fn bootstrap_frame_requires_terrain_wait_before_screen_upload() {
        let mut i = base_inputs();
        i.overlap_retired_pair = 0;
        i.guarded_hud_reuse_prior_pair = false;
        let plan = OverlapScreenPlan::decide(i);
        assert!(plan.frame_overlap_active);
        assert!(plan.needs_bootstrap_terrain_wait);
        assert!(plan.screen_can_preupload);
    }

    #[test]
    fn screenshot_or_title_disables_overlap_and_falls_back_cleanly() {
        for mutate in [
            (|i: &mut OverlapScreenInputs| i.screenshot_pending = true) as fn(&mut OverlapScreenInputs),
            |i| i.title = true,
            |i| i.view_hud_requested = true,
            |i| i.scaled_color_clear = true,
            |i| i.guarded_hud = true,
        ] {
            let mut i = base_inputs();
            mutate(&mut i);
            let plan = OverlapScreenPlan::decide(i);
            assert!(!plan.frame_overlap_active);
            assert!(!plan.use_overlap_present);
            assert!(plan.use_legacy_screen_present);
        }
    }

    #[test]
    fn unavailable_guarded_hud_or_disabled_overlap_uses_legacy_reuse_check() {
        let mut i = base_inputs();
        i.profile_frame_overlap = false;
        i.guarded_hud_reuse_prior_pair = true;
        let plan = OverlapScreenPlan::decide(i);
        assert!(!plan.frame_overlap_active);
        assert!(plan.screen_can_preupload);
        assert!(plan.use_legacy_screen_present);

        i.guarded_hud_reuse_prior_pair = false;
        let plan2 = OverlapScreenPlan::decide(i);
        assert!(!plan2.screen_can_preupload);
    }
}
