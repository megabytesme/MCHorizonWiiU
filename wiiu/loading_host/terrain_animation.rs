//! Update padded terrain cells in place using Horizon's decoded animation clips.

use horizon_client::sprites::{FrameBlend, SpriteAnimation};
use horizon_client_platform::cafe_profile::{Span, Stage};
use horizon_wiiu_gx2_terrain::TerrainAtlasLayout;
use std::{ffi::c_void, ptr::NonNull};

const ATLAS_BYTES_PER_UPDATE: usize = 1024 * 1024;

fn atlas_update_limit(layout: &TerrainAtlasLayout) -> usize {
    let cell_bytes = (layout.cell_size as usize).pow(2) * 4;
    (ATLAS_BYTES_PER_UPDATE / cell_bytes).max(1)
}

/// The atlas is sampled only by native terrain. Keep clips current whenever any
/// published section uses them, including sections outside either view.
pub(super) struct ResidentAnimations {
    pub(super) clips: Box<[SpriteAnimation]>,
    layer_bits: Vec<u64>,
    active_layers: Option<u64>,
    tick: Option<u64>,
    playing: bool,
}

impl ResidentAnimations {
    pub(super) fn new(layout: &TerrainAtlasLayout, clips: &[SpriteAnimation]) -> Option<Self> {
        // Only select layers when the ordinary path can finish every changed
        // clip this tick. Larger packs retain their budgeted update order.
        if clips.is_empty()
            || clips.len() > u64::BITS as usize
            || clips.len() > atlas_update_limit(layout)
        {
            return None;
        }
        let mut layer_bits = vec![0; layout.layers as usize];
        for (index, clip) in clips.iter().enumerate() {
            let slot = layer_bits.get_mut(clip.layer as usize)?;
            if *slot != 0 {
                return None; // Two clips sharing a layer depend on write order.
            }
            *slot = 1_u64 << index;
        }
        Some(Self {
            clips: clips.into(),
            layer_bits,
            active_layers: None,
            tick: None,
            playing: false,
        })
    }

    pub(super) fn layers(&self, sprites: impl Iterator<Item = u16>) -> u64 {
        sprites.fold(0, |used, layer| {
            let bit = self
                .layer_bits
                .get(usize::from(layer))
                .copied()
                .unwrap_or(0);
            used | bit
        })
    }

    pub(super) fn residency_changed(&mut self) {
        self.active_layers = None;
    }

    pub(super) fn artwork_tick(&mut self, tick: Option<u64>) {
        self.playing = tick.is_some();
        if tick.is_some() {
            self.tick = tick;
        }
    }

    pub(super) fn selection(
        &mut self,
        sections: impl Iterator<Item = u64>,
    ) -> Option<(u64, Option<u64>)> {
        let tick = self.tick?;
        // Disabling animation freezes all clips at the most recent tick, even
        // those a later section might start using while animation stays off.
        let layers = self.playing.then(|| {
            *self
                .active_layers
                .get_or_insert_with(|| sections.fold(0, |a, b| a | b))
        });
        Some((tick, layers))
    }
}

unsafe extern "C" {
    fn horizon_gx2_terrain_patch_atlas_profiled(
        terrain: *mut c_void,
        fill: unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32,
        context: *mut c_void,
        rects: *const [u32; 4],
        count: usize,
        phases: *mut [u64; 3],
    ) -> i32;
    fn horizon_gx2_profile_terrain_animation_enabled() -> bool;
    fn horizon_gx2_profile_terrain_animation(
        phases: *const [u64; 3],
        cells: u32,
        bytes: u32,
        stores: u32,
    );
}

#[derive(Clone, Copy)]
struct Job {
    animation: usize,
    blend: FrameBlend,
}

#[derive(Default)]
pub(super) struct TerrainAnimation {
    shown: Vec<Option<FrameBlend>>,
    settled: Option<(u64, Option<u64>)>,
    cursor: usize,
    jobs: Vec<Job>,
    rects: Vec<[u32; 4]>,
    current: Vec<u8>,
    next: Vec<u8>,
}

impl TerrainAnimation {
    pub(super) fn reset(&mut self) {
        self.shown.clear();
        self.settled = None;
        self.cursor = 0;
    }

    pub(super) fn update(
        &mut self,
        terrain: NonNull<c_void>,
        layout: &TerrainAtlasLayout,
        animations: &[SpriteAnimation],
        tick: u64,
        active_layers: Option<u64>,
    ) -> horizon_client::Result<()> {
        let selection = (tick, active_layers);
        if animations.is_empty() || self.settled == Some(selection) {
            return Ok(());
        }
        self.shown.resize(animations.len(), None);
        self.jobs.clear();
        self.rects.clear();
        let cell_bytes = (layout.cell_size as usize).pow(2) * 4;
        let limit = atlas_update_limit(layout);
        let mut remaining = animations.len();
        let mut cursor = self.cursor % animations.len();
        while remaining > 0 && self.jobs.len() < limit {
            if active_layers.is_none_or(|bits| bits & (1_u64 << cursor) != 0) {
                let animation = &animations[cursor];
                let blend = animation.blend(tick);
                if self.shown[cursor] != Some(blend) {
                    self.rects.push(layout.layer_rect(animation.layer)?);
                    self.jobs.push(Job {
                        animation: cursor,
                        blend,
                    });
                }
            }
            cursor = (cursor + 1) % animations.len();
            remaining -= 1;
        }
        if !self.jobs.is_empty() {
            let _upload = Span::new(Stage::TextureUpload);
            let mut update = AtlasPatch {
                layout,
                animations,
                jobs: &self.jobs,
                current: &mut self.current,
                next: &mut self.next,
                error: None,
            };
            // The previous WHB FinishRender retired both outputs' atlas reads.
            // Only the padded cells supplied in rects change during this callback.
            let trace = unsafe { horizon_gx2_profile_terrain_animation_enabled() };
            let mut phases = [0; 3];
            let result = unsafe {
                horizon_gx2_terrain_patch_atlas_profiled(
                    terrain.as_ptr(),
                    write_atlas_patch,
                    std::ptr::from_mut(&mut update).cast(),
                    self.rects.as_ptr(),
                    self.rects.len(),
                    if trace {
                        &mut phases
                    } else {
                        std::ptr::null_mut()
                    },
                )
            };
            if result != 0 {
                return Err(update
                    .error
                    .unwrap_or("GX2 animated terrain upload failed")
                    .into());
            }
            if trace {
                let cells = self.rects.len() as u32;
                unsafe {
                    horizon_gx2_profile_terrain_animation(
                        &phases,
                        cells,
                        cells * cell_bytes as u32,
                        cells * layout.cell_size,
                    );
                }
            }
            for job in &self.jobs {
                self.shown[job.animation] = Some(job.blend);
            }
        }
        self.cursor = cursor;
        if remaining == 0 {
            self.settled = Some(selection);
        }
        Ok(())
    }
}

struct AtlasPatch<'a> {
    layout: &'a TerrainAtlasLayout,
    animations: &'a [SpriteAnimation],
    jobs: &'a [Job],
    current: &'a mut Vec<u8>,
    next: &'a mut Vec<u8>,
    error: Option<&'static str>,
}

unsafe extern "C" fn write_atlas_patch(context: *mut c_void, pixels: *mut u8, pitch: u32) -> i32 {
    let patch = unsafe { &mut *context.cast::<AtlasPatch<'_>>() };
    let pitch = pitch as usize * 4;
    // C validated the backing and ensured the linear surface covers these rows.
    let pixels =
        unsafe { std::slice::from_raw_parts_mut(pixels, pitch * patch.layout.height as usize) };
    for job in patch.jobs {
        let animation = &patch.animations[job.animation];
        let side = patch.layout.sprite_size;
        let result = if let Some((source_side, frame)) =
            animation.blend_smaller_square(job.blend, side, patch.current)
        {
            patch
                .layout
                .write_upsampled_layer(animation.layer, frame, source_side, pixels, pitch)
        } else {
            let frame = animation.blend_at_reusing(job.blend, side, patch.current, patch.next);
            patch
                .layout
                .write_layer(animation.layer, frame, pixels, pitch)
        };
        if let Err(error) = result {
            patch.error = Some(error);
            return -1;
        }
    }
    0
}
