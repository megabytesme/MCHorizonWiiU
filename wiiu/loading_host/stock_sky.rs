use crate::end_sky::EndSky;
use crate::sky_bodies::{SkyBodies, stock_bodies};
use horizon_client::gfx::{
    Frame, SkyVertex, View, fog_uniform, sky_open, star_triangles, stock_sky_mesh,
};
use horizon_wiiu_platform::hud::horizon::HorizonPresenter;
use std::{ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn horizon_gx2_stock_sky_create(out: *mut *mut c_void) -> i32;
    fn horizon_gx2_stock_sky_destroy(sky: *mut c_void);
    fn horizon_gx2_stars_create(
        out: *mut *mut c_void,
        vertices: *const [f32; 3],
        count: u32,
    ) -> i32;
    fn horizon_gx2_stars_destroy(stars: *mut c_void);
    fn horizon_gx2_stars_draw(
        stars: *mut c_void,
        rect: *const u32,
        clip_rows: *const [f32; 4],
        brightness: f32,
    ) -> i32;
    fn horizon_gx2_stock_sky_draw(
        sky: *mut c_void,
        target: u32,
        rect: *const u32,
        vertices: *const SkyVertex,
        counts: *const u32,
        fog: *const f32,
        sky_end: f32,
        top: *const f32,
        sunrise: *const f32,
    ) -> i32;
    fn horizon_gx2_stock_sky_draw_base(
        sky: *mut c_void,
        target: u32,
        rect: *const u32,
        vertices: *const SkyVertex,
        counts: *const u32,
        fog: *const f32,
        sky_end: f32,
        top: *const f32,
        sunrise: *const f32,
    ) -> i32;
    fn horizon_gx2_stock_sky_draw_dark(
        sky: *mut c_void,
        target: u32,
        rect: *const u32,
        counts: *const u32,
        fog: *const f32,
        sky_end: f32,
    ) -> i32;
}

#[derive(Default)]
pub(crate) struct Sky {
    native: Option<NonNull<c_void>>,
    bodies: SkyBodies,
    end: EndSky,
    stars: Option<NonNull<c_void>>,
}

impl Sky {
    pub(crate) fn draw(
        &mut self,
        frame: &Frame<'_>,
        target: u32,
        rect: [u32; 4],
        aspect: f32,
        atlas: Option<&HorizonPresenter<'_>>,
    ) -> Result<(), &'static str> {
        if frame.end_sky {
            self.end.draw(frame, atlas, rect, aspect)?;
            // The End flash uses the same atlas-backed additive draw as
            // the Overworld bodies, after the End sky cube.
            if let Some(atlas) =
                atlas.filter(|_| !frame.title && sky_open(frame) && stock_bodies(frame))
            {
                self.bodies.draw(frame, atlas, target, rect, aspect)?;
            }
            return Ok(());
        }
        let Some(mesh) = stock_sky_mesh(frame, aspect) else {
            return Ok(());
        };
        let native = match self.native {
            Some(native) => native,
            None => {
                let mut native = std::ptr::null_mut();
                if unsafe { horizon_gx2_stock_sky_create(&mut native) } != 0 {
                    return Err("could not create the GX2 stock sky pipeline");
                }
                let native = NonNull::new(native).ok_or("missing GX2 stock sky pipeline")?;
                self.native = Some(native);
                native
            }
        };
        let (fog_color, _) = fog_uniform(frame);
        let sky_end = frame.fog.map_or(frame.distance.min(512.0), |f| f.sky_end);
        let [r, g, b] = frame.sky.sky_color;
        // WHBGfxFinishRender retires both outputs every frame. Each output
        // owns its vertex storage, and GX2 copies the temporary data here.
        let atlas = atlas.filter(|_| stock_bodies(frame));
        let stars = frame.stars.filter(|(_, brightness)| *brightness > 0.0);
        let draw_dark_separately = atlas.is_some() || stars.is_some();
        let draw_sky = if draw_dark_separately {
            horizon_gx2_stock_sky_draw_base
        } else {
            horizon_gx2_stock_sky_draw
        };
        let result = unsafe {
            draw_sky(
                native.as_ptr(),
                target,
                rect.as_ptr(),
                mesh.vertices.as_ptr(),
                mesh.counts.as_ptr(),
                fog_color.as_ptr(),
                sky_end,
                [r, g, b, 1.0].as_ptr(),
                frame.sky.sunrise_color.as_ptr(),
            )
        };
        if result != 0 {
            return Err("GX2 stock sky draw failed");
        }
        if let Some(atlas) = atlas {
            self.bodies.draw(frame, atlas, target, rect, aspect)?;
        }
        if let Some((rotation, brightness)) = stars {
            let view = View::screen(
                frame.yaw,
                frame.pitch,
                frame.fov_degrees,
                aspect,
                frame.depth_far,
            );
            let clip_rows = (view.view_proj(frame.bob * frame.spin) * rotation)
                .transpose()
                .to_cols_array_2d();
            self.draw_stars(rect, &clip_rows, brightness)?;
        }
        if draw_dark_separately
            && mesh.counts[2] != 0
            && unsafe {
                horizon_gx2_stock_sky_draw_dark(
                    native.as_ptr(),
                    target,
                    rect.as_ptr(),
                    mesh.counts.as_ptr(),
                    fog_color.as_ptr(),
                    sky_end,
                )
            } != 0
        {
            return Err("GX2 dark sky disc draw failed");
        }
        Ok(())
    }

    fn draw_stars(
        &mut self,
        rect: [u32; 4],
        clip_rows: &[[f32; 4]; 4],
        brightness: f32,
    ) -> Result<(), &'static str> {
        let stars = match self.stars {
            Some(stars) => stars,
            None => {
                let vertices = star_triangles();
                let mut stars = std::ptr::null_mut();
                if unsafe {
                    horizon_gx2_stars_create(&mut stars, vertices.as_ptr(), vertices.len() as u32)
                } != 0
                {
                    return Err("could not create the GX2 stars pipeline");
                }
                let stars = NonNull::new(stars).ok_or("missing GX2 stars pipeline")?;
                self.stars = Some(stars);
                stars
            }
        };
        if unsafe {
            horizon_gx2_stars_draw(
                stars.as_ptr(),
                rect.as_ptr(),
                clip_rows.as_ptr(),
                brightness,
            )
        } != 0
        {
            return Err("GX2 stars draw failed");
        }
        Ok(())
    }
}

impl Drop for Sky {
    fn drop(&mut self) {
        if let Some(stars) = self.stars.take() {
            unsafe { horizon_gx2_stars_destroy(stars.as_ptr()) };
        }
        if let Some(native) = self.native.take() {
            unsafe { horizon_gx2_stock_sky_destroy(native.as_ptr()) };
        }
    }
}
