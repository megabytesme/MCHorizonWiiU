//! Opt-in passive observer of the stock native terrain candidate lists.
use horizon_client::{
    chunk::ColumnLayout,
    gfx::{Frame, SectionKey, SectionOcclusion},
    mesher::ALL_VISIBLE,
};

const MAX_COLUMNS: usize = 512;
const INTERVAL: u32 = 120;
const STILL_FRAMES: u8 = 8;

#[derive(Default)]
struct Counts {
    pre: u32,
    eligible: u32,
    unknown: u32,
}

impl Counts {
    fn record(&mut self, visible: Option<bool>) {
        self.pre += 1;
        self.eligible += u32::from(visible != Some(false));
        self.unknown += u32::from(visible.is_none());
    }
}

pub(super) struct Sample {
    origin: SectionKey,
    generation: u64,
    radius: i32,
    solid: [Counts; 2],
    translucent: [Counts; 2],
}

pub(super) struct Probe {
    enabled: bool,
    supported_layout: bool,
    graph: Option<Box<SectionOcclusion>>,
    eye: Option<[f64; 3]>,
    searched_eye: Option<[f64; 3]>,
    still_frames: u8,
    pairs: u32,
    remaining: u32,
}

impl Probe {
    pub(super) fn new() -> Self {
        let enabled = crate::app_root_path("gx2-cave-visibility.enable").is_file();
        if enabled {
            unsafe {
                super::OSReport(c"Horizon GX2 cave visibility observation requested\n".as_ptr())
            };
        }
        Self {
            enabled,
            supported_layout: false,
            graph: None,
            eye: None,
            searched_eye: None,
            still_frames: 0,
            pairs: 0,
            remaining: 0,
        }
    }

    pub(super) fn set_layout(&mut self, layout: ColumnLayout) {
        // The first observer has stock Overworld-sized storage only.
        self.supported_layout = layout.min_y() == -64 && layout.sections() == 24;
        if self.enabled && self.supported_layout && self.graph.is_none() {
            self.graph = SectionOcclusion::new_async(-64, 24).map(Box::new);
            if self.graph.is_none() {
                self.disable(c"worker");
            }
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some(graph) = &mut self.graph {
            graph.clear();
        }
        self.eye = None;
        self.searched_eye = None;
        self.still_frames = 0;
        self.remaining = 0;
    }

    pub(super) fn forget(&mut self, key: SectionKey) {
        if let Some(graph) = self.graph.as_mut().filter(|_| self.supported_layout) {
            graph.set(key, ALL_VISIBLE);
        }
    }

    pub(super) fn publish(&mut self, key: SectionKey, visibility: u64) {
        if let Some(graph) = self.graph.as_mut().filter(|_| self.supported_layout) {
            if !graph.set_bounded(key, visibility, MAX_COLUMNS) {
                self.disable(c"topology-cap");
            }
        }
    }

    pub(super) fn prepare(&mut self, frame: &Frame<'_>) -> Option<Sample> {
        if !self.enabled {
            return None;
        }
        let eye = frame.camera.to_array();
        if !self.supported_layout
            || frame.title
            || !frame.cave_culling
            || !(16.0..=96.0).contains(&frame.detail_distance)
            || frame.distance > frame.detail_distance
            || !eye
                .iter()
                .all(|v| (-30_000_000.0..=30_000_000.0).contains(v))
            || !(-64.0..320.0).contains(&eye[1])
        {
            self.eye = None;
            self.still_frames = 0;
            return None;
        }
        if self.eye != Some(eye) {
            self.eye = Some(eye);
            self.still_frames = 0;
            return None;
        }
        self.still_frames = self.still_frames.saturating_add(1);
        if self.remaining != 0 || self.still_frames < STILL_FRAMES {
            return None;
        }

        let graph = self.graph.as_mut()?;
        if self.searched_eye != Some(eye) {
            graph.invalidate_view();
            self.searched_eye = Some(eye);
        }
        let radius = (frame.detail_distance / 16.0) as i32 + 2;
        if !graph.update_async(frame.camera, radius) {
            self.disable(c"worker");
            return None;
        }
        let (origin, generation) = graph.fresh_origin(frame.camera, radius)?;
        Some(Sample {
            origin,
            generation,
            radius,
            solid: Default::default(),
            translucent: Default::default(),
        })
    }

    fn visible(&self, key: SectionKey, origin: SectionKey) -> Option<bool> {
        self.graph.as_ref()?.visible_for_camera(key, origin)
    }

    pub(super) fn solid(&self, sample: &mut Sample, output: usize, key: SectionKey) {
        sample.solid[output].record(self.visible(key, sample.origin));
    }

    pub(super) fn translucent(&self, sample: &mut Sample, output: usize, key: SectionKey) {
        sample.translucent[output].record(self.visible(key, sample.origin));
    }

    pub(super) fn paired(&mut self, sample: Option<Sample>) {
        if !self.enabled {
            return;
        }
        self.pairs = self.pairs.wrapping_add(1);
        self.remaining = self.remaining.saturating_sub(1);
        let Some(sample) = sample else { return };
        self.remaining = INTERVAL;
        let (x, y, z) = sample.origin;
        // Keep each line independently parseable and short enough for OSReport.
        for (output, (solid, translucent)) in
            sample.solid.iter().zip(&sample.translucent).enumerate()
        {
            unsafe {
                super::OSReport(
                    c"Horizon GX2 cave visibility pair=%u graph=%llu origin=%d,%d,%d radius=%d output=%u solid=%u,%u,%u translucent=%u,%u,%u\n".as_ptr(),
                    self.pairs, sample.generation, x, y, z, sample.radius, output as u32,
                    solid.pre, solid.eligible, solid.unknown,
                    translucent.pre, translucent.eligible, translucent.unknown,
                );
            }
        }
    }

    fn disable(&mut self, reason: &std::ffi::CStr) {
        self.enabled = false;
        self.graph = None;
        unsafe {
            super::OSReport(
                c"Horizon GX2 cave visibility observation disabled reason=%s\n".as_ptr(),
                reason.as_ptr(),
            );
        }
    }
}


const CULL_MAX_COLUMNS: usize = 4096;

#[derive(Clone, Copy, Default)]
pub(super) struct OutputCull {
    pub(super) active: bool,
    pub(super) candidates: u32,
    pub(super) kept: u32,
    pub(super) culled: u32,
    pub(super) overhang_exempt: u32,
    pub(super) seeds: u32,
    pub(super) fallback: u32,
}

/// Active opt-in conservative connectivity-only `VisGraph` portal culler
/// (`sees_camera` >60m corner-ray heuristic explicitly disabled).
pub(super) struct Culler {
    enabled: bool,
    graph: Option<Box<SectionOcclusion>>,
    pairs: u32,
    reported_first: bool,
}

impl Culler {
    pub(super) fn new() -> Self {
        let enabled = !crate::app_root_path("gx2-visgraph-cull.disable").is_file();
        if enabled {
            unsafe {
                super::OSReport(
                    c"Horizon GX2 visgraph culling enabled: mode=connectivity_only sees_camera=0\n"
                        .as_ptr(),
                );
            }
        }
        Self {
            enabled,
            graph: None,
            pairs: 0,
            reported_first: false,
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn set_layout(&mut self, layout: ColumnLayout) {
        if !self.enabled {
            return;
        }
        let min_y = layout.min_y();
        let sections = layout.sections() as i32;
        if (1..=64).contains(&sections) {
            if self
                .graph
                .as_ref()
                .is_none_or(|graph| graph.layout() != (min_y, sections))
            {
                self.graph = Some(Box::new(SectionOcclusion::new_conservative(min_y, sections)));
            } else if let Some(graph) = &mut self.graph {
                graph.clear_conservative();
            }
        } else {
            self.graph = None;
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some(graph) = &mut self.graph {
            graph.clear_conservative();
        }
    }

    pub(super) fn forget(&mut self, key: SectionKey) {
        if let Some(graph) = &mut self.graph {
            graph.set_conservative(key, ALL_VISIBLE, CULL_MAX_COLUMNS);
        }
    }

    pub(super) fn publish(&mut self, key: SectionKey, visibility: u64) {
        if let Some(graph) = &mut self.graph {
            graph.set_conservative(key, visibility, CULL_MAX_COLUMNS);
        }
    }

    pub(super) fn remove_columns<'a>(
        &mut self,
        columns: impl IntoIterator<Item = &'a (i32, i32)>,
    ) {
        if let Some(graph) = &mut self.graph {
            for &(x, z) in columns {
                graph.remove_column_conservative(x, z);
            }
        }
    }

    pub(super) fn prepare_output(
        &mut self,
        output: usize,
        frame: &Frame<'_>,
        camera: [f64; 3],
        posed_eye: Option<[f64; 3]>,
        near_margin: f64,
    ) -> OutputCull {
        if !self.enabled {
            return OutputCull::default();
        }
        let allow_culling = !frame.title
            && frame.cave_culling
            && frame.detail_distance.is_finite()
            && frame.distance.is_finite()
            && frame.detail_distance >= 16.0;
        let max_distance = frame.distance.max(frame.detail_distance).clamp(16.0, 256.0);
        let radius = ((max_distance / 16.0).ceil() as i32 + 2).clamp(4, 18);
        let Some(graph) = &mut self.graph else {
            return OutputCull {
                fallback: 1,
                ..Default::default()
            };
        };
        match graph.prepare_conservative_output(
            output,
            allow_culling,
            camera,
            posed_eye,
            near_margin,
            radius,
        ) {
            Some(seeds) => OutputCull {
                active: true,
                seeds: seeds as u32,
                ..Default::default()
            },
            None => OutputCull {
                fallback: 1,
                ..Default::default()
            },
        }
    }

    #[inline]
    pub(super) fn keep_section(
        &self,
        output: usize,
        stats: &mut OutputCull,
        key: SectionKey,
        bounds_within_cube: bool,
    ) -> bool {
        if !self.enabled {
            return true;
        }
        stats.candidates += 1;
        if !bounds_within_cube {
            stats.overhang_exempt += 1;
            stats.kept += 1;
            return true;
        }
        if !stats.active {
            stats.kept += 1;
            return true;
        }
        let visible = self
            .graph
            .as_ref()
            .is_none_or(|graph| graph.is_conservative_visible(output, key, true));
        if visible {
            stats.kept += 1;
        } else {
            stats.culled += 1;
        }
        visible
    }

    pub(super) fn paired(&mut self, outputs: [OutputCull; 2]) {
        if !self.enabled || (outputs[0].candidates == 0 && outputs[1].candidates == 0) {
            return;
        }
        self.pairs = self.pairs.wrapping_add(1);
        if !self.reported_first || self.pairs.is_multiple_of(120) {
            self.reported_first = true;
            for (output, sample) in outputs.iter().enumerate() {
                unsafe {
                    super::OSReport(
                        c"Horizon GX2 visgraph cull pair=%u output=%u candidates=%u kept=%u culled=%u overhang_exempt=%u seeds=%u fallback=%u\n".as_ptr(),
                        self.pairs,
                        output as u32,
                        sample.candidates,
                        sample.kept,
                        sample.culled,
                        sample.overhang_exempt,
                        sample.seeds,
                        sample.fallback,
                    );
                }
            }
        }
    }
}
