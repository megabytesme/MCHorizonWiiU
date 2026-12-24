//! Selection strokes expanded to clip-space triangles for GX2.

pub const MAX_EDGES: usize = 256;
pub const VERTICES_PER_EDGE: usize = 6;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub clip: [f32; 4],
    pub fog_distance: [f32; 2],
    pub rgba: [u8; 4],
}

const _: () = {
    assert!(std::mem::size_of::<Vertex>() == 28);
    assert!(std::mem::offset_of!(Vertex, fog_distance) == 16);
    assert!(std::mem::offset_of!(Vertex, rgba) == 24);
};

fn fog_distance([x, y, z]: [f32; 3]) -> [f32; 2] {
    [(x * x + y * y + z * z).sqrt(), x.hypot(z).max(y.abs())]
}

fn push_clip_segment(
    vertices: &mut Vec<Vertex>,
    mut clip: [[f32; 4]; 2],
    mut fog: [[f32; 2]; 2],
    [width, height]: [u32; 2],
    stroke_width: f32,
    argb: u32,
) {
    if !clip.iter().flatten().all(|value| value.is_finite()) {
        return;
    }

    // Clip before dividing by W. The terrain projection maps the near plane
    // to Z=0, so a segment crossing it has one visible endpoint at most.
    if clip[0][2] < 0.0 && clip[1][2] < 0.0 {
        return;
    }
    for i in 0..2 {
        if clip[i][2] < 0.0 {
            let other = 1 - i;
            let t = clip[i][2] / (clip[i][2] - clip[other][2]);
            for axis in [0, 1, 3] {
                clip[i][axis] += (clip[other][axis] - clip[i][axis]) * t;
            }
            clip[i][2] = 0.0;
            for axis in 0..2 {
                fog[i][axis] += (fog[other][axis] - fog[i][axis]) * t;
            }
        }
    }
    if clip.iter().any(|position| position[3] <= 0.0) {
        return;
    }

    let screen = [width as f32, height as f32];
    let ndc = clip.map(|[x, y, _, w]| [x / w, y / w]);
    let dx = (ndc[1][0] - ndc[0][0]) * screen[0];
    let dy = (ndc[1][1] - ndc[0][1]) * screen[1];
    let length = dx.hypot(dy);
    if !length.is_finite() || length == 0.0 {
        return;
    }
    let [a, r, g, b] = argb.to_be_bytes();
    let perpendicular = [-dy / length, dx / length];
    let corners: [Vertex; 4] = std::array::from_fn(|i| {
        let end = i / 2;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let mut position = clip[end];
        for axis in 0..2 {
            position[axis] +=
                perpendicular[axis] * stroke_width / screen[axis] * side * position[3];
        }
        Vertex {
            clip: position,
            fog_distance: fog[end],
            rgba: [r, g, b, a],
        }
    });
    vertices.extend([0, 1, 2, 2, 1, 3].map(|i| corners[i]));
}

pub fn append_edge(
    vertices: &mut Vec<Vertex>,
    edge: [f64; 6],
    camera: [f64; 3],
    project: impl Fn([f32; 3]) -> [f32; 4],
    viewport: [u32; 2],
    stroke_width: f32,
    argb: u32,
) {
    // Keep the reference line shader's perspective layering and view shrink.
    let shrink = (1.0 - 1.0 / 4096.0) * (1.0 - 1.0 / 256.0);
    let relative: [[f32; 3]; 2] = std::array::from_fn(|end| {
        std::array::from_fn(|axis| (edge[end * 3 + axis] - camera[axis]) as f32)
    });
    let clip = relative.map(|position| project(position.map(|value| value * shrink)));
    let fog = relative.map(fog_distance);
    push_clip_segment(vertices, clip, fog, viewport, stroke_width, argb);
}

pub fn append_camera_relative_line(
    vertices: &mut Vec<Vertex>,
    line: [f32; 8],
    project: impl Fn([f32; 3]) -> [f32; 4],
    viewport: [u32; 2],
    raster_scale: f32,
) {
    let relative = [[line[0], line[1], line[2]], [line[3], line[4], line[5]]];
    let clip = relative.map(project);
    let fog = relative.map(fog_distance);
    let argb = line[6].to_bits();
    let stroke_width = (line[7].max(1.0)) * raster_scale;
    push_clip_segment(vertices, clip, fog, viewport, stroke_width, argb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_stroke_has_requested_pixel_width_and_stock_color() {
        let mut vertices = Vec::new();
        let x = 30_000_000.0;
        append_edge(
            &mut vertices,
            [x - 0.5, 0.0, 0.5, x + 0.5, 0.0, 0.5],
            [x, 0.0, 0.0],
            |[x, y, z]| [x, y, z, 1.0],
            [854, 480],
            2.5,
            0x6657_ffe1,
        );
        assert_eq!(vertices.len(), 6);
        let pixel_width = (vertices[0].clip[1] - vertices[1].clip[1]) * 240.0;
        assert!((pixel_width - 2.5).abs() < 0.00001);
        assert!(vertices[2].clip[0] > vertices[0].clip[0]);
        assert_eq!(vertices[0].rgba, [0x57, 0xff, 0xe1, 0x66]);
    }

    #[test]
    fn clips_a_crossing_segment_and_skips_near_plane_rejections() {
        let mut vertices = Vec::new();
        let project = |[x, y, z]: [f32; 3]| [x, y, z - 0.05, z];
        let camera = [0.0; 3];
        let viewport = [1920, 1080];
        append_edge(
            &mut vertices,
            [-0.1, 0.0, -0.1, 0.1, 0.0, 0.5],
            camera,
            project,
            viewport,
            2.5,
            0xff00_0000,
        );
        assert_eq!(vertices.len(), 6);
        assert_eq!(vertices[0].clip[2], 0.0);
        assert!((vertices[0].clip[3] - 0.05).abs() < 0.00001);
        append_edge(
            &mut vertices,
            [-0.1, 0.0, -0.1, 0.1, 0.0, 0.0],
            camera,
            project,
            viewport,
            2.5,
            0xff00_0000,
        );
        assert_eq!(vertices.len(), 6);
    }
}
