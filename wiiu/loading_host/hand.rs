//! Atlas-backed models in the world and first-person passes.

use horizon_client::{
    camera,
    gfx::{
        fog_uniform, Frame, OIT_ENTITY, TRANSLUCENT_GLINT_ITEM_OVERLAY, TRANSLUCENT_ITEM_OVERLAY,
        TRANSLUCENT_PARTICLE_OVERLAY, WATER_MASK_OVERLAY,
    },
    mesher::Vertex as SharedVertex,
    overlay,
};
use horizon_wiiu_gx2_terrain::{terrain_view_rows, TerrainClipRows};
use horizon_wiiu_platform::hud::horizon::HorizonPresenter;
use std::{ffi::c_void, ptr::NonNull};

const MAX_HAND_QUADS: usize = 4096;
const MAX_WORLD_QUADS: usize = 8192;
const MAX_PARTICLE_QUADS: usize = 2048;
const CORNERS: [usize; 6] = [0, 1, 2, 0, 2, 3];

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position_light: [f32; 4],
    uv: [f32; 2],
    color: [u8; 4],
    normal: [i8; 4],
}

const _: () = {
    assert!(std::mem::size_of::<Vertex>() == 32);
    assert!(std::mem::offset_of!(Vertex, uv) == 16);
    assert!(std::mem::offset_of!(Vertex, color) == 24);
    assert!(std::mem::offset_of!(Vertex, normal) == 28);
};

impl From<SharedVertex> for Vertex {
    fn from(vertex: SharedVertex) -> Self {
        let [x, y, z] = vertex.pos;
        Self {
            position_light: [x, y, z, (vertex.light & 0xffff) as f32],
            uv: vertex.uv,
            color: vertex.color.to_le_bytes(),
            normal: vertex.normal,
        }
    }
}

/// The low word keeps the lightmap coordinates. The exact high byte is
/// zero for the original shader, 255 for the hurt texel, or a white-row alpha.
fn overlay_byte(layer: u32) -> u8 {
    match layer {
        1 | 8 => 255,
        5 => overlay::white_alpha(15),
        17..=31 => overlay::white_alpha(layer - overlay::WHITE),
        _ => 0,
    }
}

unsafe extern "C" {
    fn horizon_gx2_hand_create(out: *mut *mut c_void) -> i32;
    fn horizon_gx2_hand_destroy(hand: *mut c_void);
    fn horizon_gx2_hand_begin_frame(hand: *mut c_void, share_uploads: bool);
    fn horizon_gx2_draw_water_mask(
        hand: *mut c_void,
        target: u32,
        rect: *const u32,
        terrain: *const c_void,
        vertices: *const Vertex,
        vertex_count: u32,
        clip_rows: *const f32,
    ) -> i32;
    fn horizon_gx2_draw_models(
        hand: *mut c_void,
        target: u32,
        rect: *const u32,
        atlas: *const c_void,
        terrain: *const c_void,
        vertices: *const Vertex,
        vertex_count: u32,
        clip_rows: *const f32,
        fog_color: *const f32,
        fog_ranges: *const f32,
        nether_lighting: u32,
        pass: u32,
    ) -> i32;
    fn horizon_gx2_draw_models_overlay(
        hand: *mut c_void,
        target: u32,
        rect: *const u32,
        atlas: *const c_void,
        terrain: *const c_void,
        vertices: *const Vertex,
        vertex_count: u32,
        clip_rows: *const f32,
        fog_color: *const f32,
        fog_ranges: *const f32,
        nether_lighting: u32,
        hurt_overlay: *const f32,
    ) -> i32;
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum DrawPass {
    World,
    FirstPerson,
    TranslucentParticles,
}

#[derive(Default)]
pub(crate) struct Coverage {
    pub(crate) world_partial: bool,
    pub(crate) particles_partial: bool,
}

#[derive(Default)]
pub(crate) struct Models {
    native: Option<NonNull<c_void>>,
    share_uploads: bool,
    hand: Vec<Vertex>,
    world: Vec<Vertex>,
    world_overlays: bool,
    particles: Vec<Vertex>,
    water_mask: Vec<Vertex>,
}

impl Models {
    /// Called once before the pair. The preceding WHB finish retired both draws.
    pub(crate) fn begin_frame(&mut self, share_uploads: bool) {
        let was_shared = self.share_uploads;
        self.share_uploads = share_uploads;
        if let Some(native) = self.native.filter(|_| share_uploads || was_shared) {
            unsafe { horizon_gx2_hand_begin_frame(native.as_ptr(), share_uploads) };
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.hand.is_empty()
            && self.world.is_empty()
            && self.particles.is_empty()
            && self.water_mask.is_empty()
    }

    /// Return true if active material effects or geometry exceeded this path.
    pub(crate) fn prepare_hand(&mut self, frame: &Frame<'_>) -> bool {
        self.hand.clear();
        let mut partial = !frame.hand.len().is_multiple_of(4);
        for quad in frame.hand.as_chunks::<4>().0 {
            if self.hand.len() == MAX_HAND_QUADS * CORNERS.len() {
                return true;
            }
            match quad[0].layer & 0xffff {
                0 | TRANSLUCENT_ITEM_OVERLAY => {}
                7 | 8 | TRANSLUCENT_GLINT_ITEM_OVERLAY => {
                    // The unenchanted base still uses the shared item atlas.
                    partial |= frame.glint_alpha > 0.0;
                }
                _ => {
                    partial = true;
                    continue;
                }
            }
            let vertices = quad.map(Vertex::from);
            self.hand.extend(CORNERS.map(|corner| vertices[corner]));
        }
        partial
    }

    /// Preserve the original order of ordinary camera-relative atlas quads.
    /// Draw supported base geometry even when a material effect is omitted.
    pub(crate) fn prepare_world(&mut self, frame: &Frame<'_>) -> Coverage {
        self.prepare_world_geometry(frame.entities, frame.glint_alpha)
    }

    fn prepare_world_geometry(&mut self, entities: &[SharedVertex], glint_alpha: f32) -> Coverage {
        self.world.clear();
        self.world_overlays = false;
        self.particles.clear();
        self.water_mask.clear();
        let mut coverage = Coverage {
            world_partial: !entities.len().is_multiple_of(4),
            ..Coverage::default()
        };
        for quad in entities.as_chunks::<4>().0 {
            let layer = quad[0].layer;
            if crate::crumbling::is_crack(layer) {
                continue;
            }
            if layer & 0xffff == TRANSLUCENT_PARTICLE_OVERLAY {
                if self.particles.len() == MAX_PARTICLE_QUADS * 4 {
                    coverage.particles_partial = true;
                } else {
                    self.particles.extend(quad.map(Vertex::from));
                }
                continue;
            }
            let material = layer & 0xffff;
            if material == WATER_MASK_OVERLAY {
                if self.water_mask.len() == MAX_WORLD_QUADS * 4 {
                    coverage.world_partial = true;
                } else {
                    self.water_mask.extend(quad.map(Vertex::from));
                }
                continue;
            }
            coverage.world_partial |= match material {
                0 | 1 | 5 | 16..=31 => layer & OIT_ENTITY != 0,
                7 | 8 => glint_alpha > 0.0 || layer & OIT_ENTITY != 0,
                _ => {
                    coverage.world_partial = true;
                    continue;
                }
            };
            if self.world.len() == MAX_WORLD_QUADS * 4 {
                coverage.world_partial = true;
                continue;
            }
            let packed_overlay = (u32::from(overlay_byte(material)) << 16) as f32;
            let mut vertices = quad.map(Vertex::from);
            if packed_overlay != 0.0 {
                self.world_overlays = true;
                for vertex in &mut vertices {
                    vertex.position_light[3] += packed_overlay;
                }
            }
            self.world.extend(vertices);
        }
        coverage
    }

    pub(crate) fn draw_hand(
        &mut self,
        frame: &Frame<'_>,
        target: u32,
        rect: [u32; 4],
        aspect: f32,
        hud: &HorizonPresenter<'_>,
        terrain: NonNull<c_void>,
    ) -> Result<(), &'static str> {
        if self.hand.is_empty() {
            return Ok(());
        }
        // The shared hand vertices are in camera-relative world space. Match
        // the hand projection and bob without applying the level's spin.
        let view = frame.bob * camera::view_matrix(frame.yaw, frame.pitch);
        let perspective = camera::perspective(
            frame.hand_fov_degrees,
            aspect,
            1.0,
            0.05,
            frame.depth_far,
            true,
        );
        let projection = terrain_view_rows(
            view.transpose().to_cols_array_2d(),
            perspective[5],
            aspect,
            perspective[10],
            perspective[14],
        );
        self.draw(
            frame,
            target,
            rect,
            &projection,
            hud,
            terrain,
            DrawPass::FirstPerson,
        )
    }

    pub(crate) fn draw_world(
        &mut self,
        frame: &Frame<'_>,
        target: u32,
        rect: [u32; 4],
        projection: &TerrainClipRows,
        hud: &HorizonPresenter<'_>,
        terrain: NonNull<c_void>,
    ) -> Result<(), &'static str> {
        self.draw(
            frame,
            target,
            rect,
            projection,
            hud,
            terrain,
            DrawPass::World,
        )
    }

    pub(crate) fn draw_water_mask(
        &mut self,
        target: u32,
        rect: [u32; 4],
        projection: &TerrainClipRows,
        terrain: NonNull<c_void>,
    ) -> Result<(), &'static str> {
        if self.water_mask.is_empty() {
            return Ok(());
        }
        let native = self.native()?;
        let result = unsafe {
            horizon_gx2_draw_water_mask(
                native.as_ptr(),
                target,
                rect.as_ptr(),
                terrain.as_ptr(),
                self.water_mask.as_ptr(),
                self.water_mask.len() as u32,
                projection.rows.as_ptr().cast(),
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err("GX2 boat water mask draw failed")
        }
    }

    pub(crate) fn draw_translucent_particles(
        &mut self,
        frame: &Frame<'_>,
        target: u32,
        rect: [u32; 4],
        projection: &TerrainClipRows,
        hud: &HorizonPresenter<'_>,
        terrain: NonNull<c_void>,
    ) -> Result<(), &'static str> {
        self.draw(
            frame,
            target,
            rect,
            projection,
            hud,
            terrain,
            DrawPass::TranslucentParticles,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        frame: &Frame<'_>,
        target: u32,
        rect: [u32; 4],
        projection: &TerrainClipRows,
        hud: &HorizonPresenter<'_>,
        terrain: NonNull<c_void>,
        pass: DrawPass,
    ) -> Result<(), &'static str> {
        if self.vertices(pass).is_empty() {
            return Ok(());
        }
        let native = self.native()?;
        let vertices = self.vertices(pass);
        let (fog_color, fog_ranges) = fog_uniform(frame);
        let result = hud.with_native_atlas(|atlas| {
            if matches!(pass, DrawPass::World) && self.world_overlays {
                let packed = frame.look.hurt_texel;
                let hurt = if packed == 0 {
                    overlay::HURT_TEXEL
                } else {
                    packed.to_le_bytes()
                };
                let hurt = hurt.map(|channel| f32::from(channel) / 255.0);
                return unsafe {
                    horizon_gx2_draw_models_overlay(
                        native.as_ptr(),
                        target,
                        rect.as_ptr(),
                        atlas,
                        terrain.as_ptr(),
                        vertices.as_ptr(),
                        vertices.len() as u32,
                        projection.rows.as_ptr().cast(),
                        fog_color.as_ptr(),
                        fog_ranges.as_ptr(),
                        u32::from(frame.nether_lighting),
                        hurt.as_ptr(),
                    )
                };
            }
            // Either upload path keeps the backing until both outputs retire.
            // Only the first-person invocation resets the active depth.
            unsafe {
                horizon_gx2_draw_models(
                    native.as_ptr(),
                    target,
                    rect.as_ptr(),
                    atlas,
                    terrain.as_ptr(),
                    vertices.as_ptr(),
                    vertices.len() as u32,
                    projection.rows.as_ptr().cast(),
                    fog_color.as_ptr(),
                    fog_ranges.as_ptr(),
                    u32::from(frame.nether_lighting),
                    pass as u32,
                )
            }
        });
        if result == 0 {
            Ok(())
        } else {
            Err("GX2 model draw failed")
        }
    }
    fn vertices(&self, pass: DrawPass) -> &[Vertex] {
        match pass {
            DrawPass::World => &self.world,
            DrawPass::FirstPerson => &self.hand,
            DrawPass::TranslucentParticles => &self.particles,
        }
    }

    fn native(&mut self) -> Result<NonNull<c_void>, &'static str> {
        if let Some(native) = self.native {
            return Ok(native);
        }
        let mut resource = std::ptr::null_mut();
        if unsafe { horizon_gx2_hand_create(&mut resource) } != 0 {
            return Err("could not create the GX2 model pipeline");
        }
        let native = NonNull::new(resource).ok_or("missing GX2 model pipeline")?;
        if self.share_uploads {
            unsafe { horizon_gx2_hand_begin_frame(native.as_ptr(), true) };
        }
        self.native = Some(native);
        Ok(native)
    }
}

impl Drop for Models {
    fn drop(&mut self) {
        if let Some(native) = self.native.take() {
            unsafe { horizon_gx2_hand_destroy(native.as_ptr()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_mask_keeps_order_and_emits_no_colored_geometry() {
        let mut models = Models::default();
        let mut geometry = Vec::new();
        geometry.extend(quad(WATER_MASK_OVERLAY, 2.0));
        geometry.extend(quad(0, 3.0));
        geometry.extend(quad(WATER_MASK_OVERLAY, 5.0));
        let coverage = models.prepare_world_geometry(&geometry, 0.0);
        assert!(!coverage.world_partial);
        assert_eq!(models.world.len(), 4);
        assert_eq!(models.water_mask.len(), 8);
        assert_eq!(models.water_mask[0].position_light[0], 2.0);
        assert_eq!(models.water_mask[4].position_light[0], 5.0);
        assert!(!models.is_empty());
        assert!(
            !models
                .prepare_world_geometry(&quad(WATER_MASK_OVERLAY, 7.0), 0.0)
                .world_partial
        );
        assert!(models.world.is_empty());
        assert!(!models.is_empty());
        assert!(!models.prepare_world_geometry(&[], 0.0).world_partial);
        assert!(models.is_empty());
    }

    #[test]
    fn water_mask_capacity_reports_omissions_and_preserves_later_models() {
        let mut geometry = quad(WATER_MASK_OVERLAY, 0.0).repeat(MAX_WORLD_QUADS + 1);
        geometry.extend(quad(0, 1.0));
        geometry.extend(quad(TRANSLUCENT_PARTICLE_OVERLAY, 2.0));
        let mut models = Models::default();
        let coverage = models.prepare_world_geometry(&geometry, 0.0);
        assert!(coverage.world_partial);
        assert!(!coverage.particles_partial);
        assert_eq!(models.water_mask.len(), MAX_WORLD_QUADS * 4);
        assert_eq!(models.world.len(), 4);
        assert_eq!(models.particles.len(), 4);
    }

    fn quad(layer: u32, x: f32) -> [SharedVertex; 4] {
        [SharedVertex {
            pos: [x, 0.0, 0.0],
            uv: [0.0; 2],
            layer,
            color: u32::MAX,
            light: 0xfff0,
            normal: [0; 4],
            glint_uv: [0.0; 2],
        }; 4]
    }

    #[test]
    fn world_overlay_keys_preserve_light_and_report_missing_glint() {
        let geometry = [
            quad(0, 0.0),
            quad(1, 1.0),
            quad(5, 2.0),
            quad(23, 3.0),
            quad(8, 4.0),
        ]
        .concat();
        let mut models = Models::default();
        let report = models.prepare_world_geometry(&geometry, 0.0);
        assert!(!report.world_partial && !report.particles_partial);
        assert!(models.world_overlays);
        let encoded: Vec<_> = models
            .world
            .as_chunks::<4>()
            .0
            .iter()
            .map(|quad| quad[0].position_light[3] as u32)
            .collect();
        assert_eq!(encoded, [0xfff0, 0xfffff0, 0x3ffff0, 0xa5fff0, 0xfffff0]);
        assert!(models.prepare_world_geometry(&geometry, 1.0).world_partial);
        assert!(
            !models
                .prepare_world_geometry(&quad(0, 0.0), 0.0)
                .world_partial
        );
        assert!(!models.world_overlays);
    }

    #[test]
    fn separates_the_stock_particle_layer_without_reordering() {
        let geometry = [
            quad(0, 0.0),
            quad(TRANSLUCENT_PARTICLE_OVERLAY | (9 << 16), 1.0),
            quad(0, 2.0),
            quad(TRANSLUCENT_PARTICLE_OVERLAY, 3.0),
        ]
        .concat();
        let mut models = Models::default();
        let report = models.prepare_world_geometry(&geometry, 1.0);
        assert!(!report.world_partial && !report.particles_partial);
        let positions = |vertices: &[Vertex]| {
            vertices
                .as_chunks::<4>()
                .0
                .iter()
                .map(|quad| quad[0].position_light[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(positions(&models.world), [0.0, 2.0]);
        assert_eq!(positions(&models.particles), [1.0, 3.0]);
    }

    #[test]
    fn over_budget_world_models_do_not_hide_later_particles() {
        let mut geometry = quad(0, 0.0).repeat(MAX_WORLD_QUADS + 1);
        geometry.extend(quad(TRANSLUCENT_PARTICLE_OVERLAY, 1.0));
        let mut models = Models::default();
        let report = models.prepare_world_geometry(&geometry, 1.0);
        assert!(report.world_partial && !report.particles_partial);
        assert_eq!(models.world.len(), 4 * MAX_WORLD_QUADS);
        assert_eq!(models.particles.len(), 4);

        let mut geometry = quad(TRANSLUCENT_PARTICLE_OVERLAY, 1.0).repeat(MAX_PARTICLE_QUADS + 1);
        geometry.extend(quad(0, 2.0));
        let report = models.prepare_world_geometry(&geometry, 1.0);
        assert!(!report.world_partial && report.particles_partial);
        assert_eq!(models.world.len(), 4);
        assert_eq!(models.particles.len(), 4 * MAX_PARTICLE_QUADS);
    }
}
