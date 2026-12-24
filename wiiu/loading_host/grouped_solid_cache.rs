//! Per-output cached sorted visible draw list for `grouped_two_pass` when
//! camera projection, resident sections, and VisGraph state are unchanged.
//! Guarded by default-off `gx2-grouped-solid-cache.enable`.


#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CacheKey {
    pub(crate) sections_epoch: u64,
    pub(crate) visgraph_epoch: u64,
    pub(crate) visgraph_enabled: bool,
    pub(crate) vis_allow_culling: bool,
    pub(crate) vis_radius: i32,
    pub(crate) vis_active: bool,
    pub(crate) vis_seeds: u32,
    pub(crate) vis_camera_bits: [u64; 3],
    pub(crate) vis_eye_bits: Option<[u64; 3]>,
    pub(crate) vis_near_margin_bits: u64,
    pub(crate) opaque_backcull: bool,
}

impl CacheKey {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        sections_epoch: u64,
        visgraph_epoch: u64,
        visgraph_enabled: bool,
        vis_allow_culling: bool,
        vis_radius: i32,
        vis_active: bool,
        vis_seeds: u32,
        camera: [f64; 3],
        vis_eye: Option<[f64; 3]>,
        vis_near_margin: f64,
        opaque_backcull: bool,
    ) -> Self {
        Self {
            sections_epoch,
            visgraph_epoch,
            visgraph_enabled,
            vis_allow_culling,
            vis_radius,
            vis_active,
            vis_seeds,
            vis_camera_bits: camera.map(f64::to_bits),
            vis_eye_bits: vis_eye.map(|eye| eye.map(f64::to_bits)),
            vis_near_margin_bits: vis_near_margin.to_bits(),
            opaque_backcull,
        }
    }
}

struct CachedOutput<Draw, Vis> {
    key: CacheKey,
    draws: Vec<Draw>,
    sections_tested: usize,
    sections_drawn: usize,
    vis_sample: Vis,
}

pub(crate) struct GroupedSolidCache<Draw, Vis> {
    enabled: bool,
    slots: [Option<CachedOutput<Draw, Vis>>; 2],
    sections_epoch: u64,
    visgraph_epoch: u64,
    reported_first_hit: [bool; 2],
}

impl<Draw: Copy, Vis: Copy + Default> GroupedSolidCache<Draw, Vis> {
    pub(crate) fn new() -> Self {
        let enabled = !crate::app_root_path("gx2-grouped-solid-cache.disable").is_file();
        Self::with_enabled(enabled)
    }

    pub(crate) fn with_enabled(enabled: bool) -> Self {
        Self {
            enabled,
            slots: [None, None],
            sections_epoch: 0,
            visgraph_epoch: 0,
            reported_first_hit: [false, false],
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn epochs(&self) -> (u64, u64) {
        (self.sections_epoch, self.visgraph_epoch)
    }

    pub(crate) fn bump_sections(&mut self) {
        self.sections_epoch = self.sections_epoch.wrapping_add(1);
        self.slots = [None, None];
    }

    pub(crate) fn bump_visgraph(&mut self) {
        self.visgraph_epoch = self.visgraph_epoch.wrapping_add(1);
        self.slots = [None, None];
    }

    pub(crate) fn try_get(
        &mut self,
        index: usize,
        same_view: bool,
        key: &CacheKey,
    ) -> Option<(&[Draw], usize, usize, Vis, bool)> {
        if !self.enabled || !same_view || index >= 2 {
            return None;
        }
        let slot = self.slots[index].as_ref()?;
        if &slot.key != key {
            return None;
        }
        let first_hit = !self.reported_first_hit[index];
        self.reported_first_hit[index] = true;
        Some((
            &slot.draws,
            slot.sections_tested,
            slot.sections_drawn,
            slot.vis_sample,
            first_hit,
        ))
    }

    pub(crate) fn store(
        &mut self,
        index: usize,
        key: CacheKey,
        draws: &[Draw],
        sections_tested: usize,
        sections_drawn: usize,
        vis_sample: Vis,
    ) {
        if !self.enabled || index >= 2 {
            return;
        }
        if let Some(slot) = self.slots[index].as_mut() {
            slot.key = key;
            slot.draws.clear();
            slot.draws.extend_from_slice(draws);
            slot.sections_tested = sections_tested;
            slot.sections_drawn = sections_drawn;
            slot.vis_sample = vis_sample;
        } else {
            self.slots[index] = Some(CachedOutput {
                key,
                draws: draws.to_vec(),
                sections_tested,
                sections_drawn,
                vis_sample,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Default, PartialEq, Debug)]
    struct DummyVis(u32);

    fn sample_key(
        cache: &GroupedSolidCache<u32, DummyVis>,
        allow_culling: bool,
        radius: i32,
        vis_active: bool,
        backcull: bool,
    ) -> CacheKey {
        let (sec, vis) = cache.epochs();
        CacheKey::new(
            sec,
            vis,
            true,
            allow_culling,
            radius,
            vis_active,
            1,
            [1.5, 64.0, -3.25],
            Some([1.5, 65.62, -3.25]),
            0.1,
            backcull,
        )
    }

    #[test]
    fn default_off_never_hits_or_stores() {
        let mut cache = GroupedSolidCache::<u32, DummyVis>::with_enabled(false);
        assert!(!cache.is_enabled());
        let key = sample_key(&cache, true, 10, true, false);
        cache.store(0, key, &[10, 20, 30], 50, 3, DummyVis(7));
        assert!(cache.try_get(0, true, &key).is_none());
    }

    #[test]
    fn hits_on_same_view_and_invalidates_on_view_or_epoch_changes() {
        let mut cache = GroupedSolidCache::<u32, DummyVis>::with_enabled(true);
        let key = sample_key(&cache, true, 10, true, false);

        // Initial miss
        assert!(cache.try_get(0, true, &key).is_none());
        cache.store(0, key, &[1, 2, 3], 120, 3, DummyVis(42));

        // First hit reports first_hit=true
        let (draws, tested, drawn, vis, first_hit) = cache.try_get(0, true, &key).unwrap();
        assert_eq!(draws, &[1, 2, 3]);
        assert_eq!(tested, 120);
        assert_eq!(drawn, 3);
        assert_eq!(vis, DummyVis(42));
        assert!(first_hit);

        // Second hit reports first_hit=false
        let (_, _, _, _, first_hit_2) = cache.try_get(0, true, &key).unwrap();
        assert!(!first_hit_2);

        // !same_view misses
        assert!(cache.try_get(0, false, &key).is_none());

        // opaque_backcull toggle misses
        let key_backcull = sample_key(&cache, true, 10, true, true);
        assert!(cache.try_get(0, true, &key_backcull).is_none());

        // bump_sections invalidates
        cache.bump_sections();
        assert!(cache.try_get(0, true, &key).is_none());

        // Re-populate both TV (0) and DRC (1) independently
        let key2 = sample_key(&cache, true, 10, true, false);
        cache.store(0, key2, &[4, 5], 100, 2, DummyVis(11));
        cache.store(1, key2, &[6, 7, 8], 100, 3, DummyVis(22));
        assert_eq!(cache.try_get(0, true, &key2).unwrap().0, &[4, 5]);
        assert_eq!(cache.try_get(1, true, &key2).unwrap().0, &[6, 7, 8]);

        // bump_visgraph invalidates both
        cache.bump_visgraph();
        assert!(cache.try_get(0, true, &key2).is_none());
        assert!(cache.try_get(1, true, &key2).is_none());
    }

    #[test]
    fn invalidates_when_visgraph_frame_inputs_change_on_same_view() {
        let mut cache = GroupedSolidCache::<u32, DummyVis>::with_enabled(true);
        let key = sample_key(&cache, true, 10, true, false);
        cache.store(0, key, &[10, 11], 64, 2, DummyVis(99));
        assert!(cache.try_get(0, true, &key).is_some());

        // cave_culling turned off (allow_culling=false) or vis_active=false must miss!
        let key_cull_off = sample_key(&cache, false, 10, false, false);
        assert!(cache.try_get(0, true, &key_cull_off).is_none());

        // Render distance / BFS radius change must miss!
        let key_radius = sample_key(&cache, true, 12, true, false);
        assert!(cache.try_get(0, true, &key_radius).is_none());
    }
}
