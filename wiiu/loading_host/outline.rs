//! GX2 block selection using the same world projection and fog as terrain.

use crate::TerrainProjection;
use horizon_client::gfx::{fog_uniform, outline_width, Frame};
use horizon_client_platform::cafe_profile::{Span, Stage};
use std::{ffi::c_void, ptr::NonNull};

#[path = "outline_vertices.rs"]
mod geometry;

unsafe extern "C" {
    fn horizon_gx2_outline_create(out: *mut *mut c_void, capacity: u32) -> i32;
    fn horizon_gx2_outline_destroy(outline: *mut c_void);
    fn horizon_gx2_outline_draw(
        outline: *mut c_void,
        target: u32,
        rect: *const u32,
        vertices: *const geometry::Vertex,
        count: u32,
        secondary_count: u32,
        fog_color: *const f32,
        fog_ranges: *const f32,
    ) -> i32;
    fn horizon_gx2_outline_draw_on_top(
        outline: *mut c_void,
        target: u32,
        rect: *const u32,
        vertices: *const geometry::Vertex,
        count: u32,
        fog_color: *const f32,
        fog_ranges: *const f32,
    ) -> i32;
}

pub(crate) fn exceeds_budget(frame: &Frame<'_>) -> bool {
    frame.outline.len() > geometry::MAX_EDGES
}

#[derive(Default)]
pub(crate) struct Outline {
    native: Option<NonNull<c_void>>,
    vertices: Vec<geometry::Vertex>,
}

impl Outline {
    pub(crate) fn draw(
        &mut self,
        frame: &Frame<'_>,
        projection: &TerrainProjection,
        target: u32,
        rect: [u32; 4],
        output_width: u32,
    ) -> Result<(), &'static str> {
        if frame.outline.is_empty() {
            return Ok(());
        }

        let _span = Span::new([Stage::OutlineTv, Stage::OutlineDrc][target as usize]);
        let [_, _, width, height] = rect;
        let (custom, scale) = frame.look.outline.map_or((None, 1.0), |(c, s)| (Some(c), s));
        let raster_scale = width as f32 / output_width.max(1) as f32;
        let edges = &frame.outline[..frame.outline.len().min(geometry::MAX_EDGES)];
        self.vertices.clear();
        let mut add_stroke = |argb, stroke_width| {
            for &edge in edges {
                geometry::append_edge(
                    &mut self.vertices,
                    edge,
                    projection.camera,
                    |position| projection.clip.transform(position),
                    [width, height],
                    stroke_width * scale * raster_scale,
                    argb,
                );
            }
            self.vertices.len() as u32
        };
        let secondary = if frame.outline_high_contrast {
            add_stroke(0xff00_0000, 7.0)
        } else {
            0
        };
        let default = if frame.outline_high_contrast {
            0xff57_ffe1
        } else {
            0x6600_0000
        };
        let count = add_stroke(custom.unwrap_or(default), outline_width(output_width));
        if count == 0 {
            return Ok(());
        }

        let native = match self.native {
            Some(native) => native,
            None => {
                let mut resource = std::ptr::null_mut();
                let capacity = 2 * geometry::MAX_EDGES * geometry::VERTICES_PER_EDGE;
                if unsafe { horizon_gx2_outline_create(&mut resource, capacity as u32) } != 0 {
                    return Err("could not allocate the GX2 block outline");
                }
                let native = NonNull::new(resource).ok_or("missing GX2 block outline")?;
                self.native = Some(native);
                native
            }
        };
        let (fog_color, fog_ranges) = fog_uniform(frame);
        // WHB retired this output's backing at the end of the previous
        // frame. The upload copies the CPU scratch before it returns.
        if unsafe {
            horizon_gx2_outline_draw(
                native.as_ptr(),
                target,
                rect.as_ptr(),
                self.vertices.as_ptr(),
                count,
                secondary,
                fog_color.as_ptr(),
                fog_ranges.as_ptr(),
            )
        } != 0
        {
            return Err("GX2 block outline draw failed");
        }
        Ok(())
    }

    pub(crate) fn draw_debug_crosshair(
        &mut self,
        frame: &Frame<'_>,
        projection: &TerrainProjection,
        target: u32,
        rect: [u32; 4],
        output_width: u32,
    ) -> Result<(), &'static str> {
        if frame.debug_crosshair.is_empty() {
            return Ok(());
        }
        let [_, _, width, height] = rect;
        let raster_scale = width as f32 / output_width.max(1) as f32;
        self.vertices.clear();
        for &line in frame.debug_crosshair.iter().take(geometry::MAX_EDGES) {
            geometry::append_camera_relative_line(
                &mut self.vertices,
                line,
                |position| projection.clip.transform(position),
                [width, height],
                raster_scale,
            );
        }
        let count = self.vertices.len() as u32;
        if count == 0 {
            return Ok(());
        }
        let native = match self.native {
            Some(native) => native,
            None => {
                let mut resource = std::ptr::null_mut();
                let capacity = 2 * geometry::MAX_EDGES * geometry::VERTICES_PER_EDGE;
                if unsafe { horizon_gx2_outline_create(&mut resource, capacity as u32) } != 0 {
                    return Err("could not allocate the GX2 debug crosshair");
                }
                let native = NonNull::new(resource).ok_or("missing GX2 debug crosshair")?;
                self.native = Some(native);
                native
            }
        };
        let (fog_color, fog_ranges) = fog_uniform(frame);
        if unsafe {
            horizon_gx2_outline_draw_on_top(
                native.as_ptr(),
                target,
                rect.as_ptr(),
                self.vertices.as_ptr(),
                count,
                fog_color.as_ptr(),
                fog_ranges.as_ptr(),
            )
        } != 0
        {
            return Err("GX2 debug crosshair draw failed");
        }
        Ok(())
    }
}

impl Drop for Outline {
    fn drop(&mut self) {
        if let Some(native) = self.native.take() {
            unsafe { horizon_gx2_outline_destroy(native.as_ptr()) };
        }
    }
}
