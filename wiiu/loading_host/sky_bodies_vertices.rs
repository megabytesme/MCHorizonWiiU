const MAX_SOURCE_VERTICES: usize = 2 * 4;
pub(super) const MAX_VERTICES: usize = 2 * 6;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Vertex {
    pub(super) clip: [f32; 4],
    pub(super) uv: [f32; 2],
    pub(super) rgba: [u8; 4],
}

const _: () = {
    assert!(std::mem::size_of::<Vertex>() == 28);
    assert!(std::mem::offset_of!(Vertex, uv) == 16);
    assert!(std::mem::offset_of!(Vertex, rgba) == 24);
};

pub(super) fn valid_shape(
    end_sky: bool,
    count: usize,
    layers: impl IntoIterator<Item = u32>,
) -> bool {
    count > 0
        && count <= MAX_SOURCE_VERTICES
        && count.is_multiple_of(4)
        && (!end_sky || count == 4)
        && layers.into_iter().all(|layer| layer & 0xffff == 2)
}

pub(super) fn expand(
    output: &mut [Vertex; MAX_VERTICES],
    source_vertices: usize,
    mut vertex: impl FnMut(usize) -> Vertex,
) -> usize {
    const TRIANGLES: [usize; 6] = [0, 1, 2, 0, 2, 3];
    let count = source_vertices / 4 * 6;
    for (quad, vertices) in output[..count].chunks_exact_mut(6).enumerate() {
        for (destination, corner) in vertices.iter_mut().zip(TRIANGLES) {
            *destination = vertex(quad * 4 + corner);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_complete_sun_and_moon_quads() {
        assert!(valid_shape(false, 4, [2 | 4 << 16; 4]));
        assert!(valid_shape(false, 8, [2; 8]));
        assert!(!valid_shape(false, 7, [2; 7]));
        assert!(!valid_shape(false, 12, [2; 12]));
        assert!(!valid_shape(false, 4, [2, 2, 2, 37]));
    }

    #[test]
    fn expands_one_end_flash_without_changing_intensity_or_uv() {
        assert!(valid_shape(true, 4, [2; 4]));
        assert!(!valid_shape(true, 8, [2; 8]));
        assert!(!valid_shape(true, 4, [2, 2, 2, 37]));
        let uv = [[0.25, 0.5], [0.5, 0.5], [0.5, 0.75], [0.25, 0.75]];
        let mut output = [Vertex::default(); MAX_VERTICES];
        let count = expand(&mut output, 4, |index| Vertex {
            uv: uv[index],
            rgba: [96; 4],
            ..Vertex::default()
        });
        assert_eq!(count, 6);
        let expected = [uv[0], uv[1], uv[2], uv[0], uv[2], uv[3]];
        for (vertex, expected_uv) in output[..count].iter().zip(expected) {
            assert_eq!(vertex.uv, expected_uv);
            assert_eq!(vertex.rgba, [96; 4]);
        }
    }

    #[test]
    fn preserves_sprite_corners_and_rain_alpha_when_expanding_two_quads() {
        let mut output = [Vertex::default(); MAX_VERTICES];
        let count = expand(&mut output, 8, |index| Vertex {
            uv: [index as f32, 0.0],
            rgba: [255, 255, 255, 127],
            ..Vertex::default()
        });
        assert_eq!(count, 12);
        assert_eq!(
            output.map(|vertex| vertex.uv[0]),
            [0.0, 1.0, 2.0, 0.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.0, 6.0, 7.0]
        );
        assert!(output.iter().all(|vertex| vertex.rgba[3] == 127));
    }
}
