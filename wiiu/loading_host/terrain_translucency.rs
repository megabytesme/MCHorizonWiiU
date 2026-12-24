use super::terrain_translucent_reuse::{ReuseMap, ReusePlan};
use super::*;
use horizon_client::gfx::translucency::{quad_center, SortState, Sorter};
use horizon_client::mesher::{Sides, OPAQUE_LAYER};
use horizon_wiiu_gx2_terrain::{exact_half_positions, TerrainBounds};

enum VertexLayout<'a> {
    Solid,
    HalfSolid(HalfLayout),
    Translucent,
    ReusedTranslucent(ReusePlan, &'a ReuseMap),
}

pub(super) struct SectionLayouts {
    half_solid: Option<HalfLayout>,
    reverse_translucent: Option<ReusePlan>,
}

pub(super) struct TerrainBuffer {
    pub(super) native: NonNull<c_void>,
    pub(super) vertex_count: u32,
    pub(super) opaque_only: bool,
    pub(super) half_layout: Option<HalfLayout>,
    pub(super) vertex_bytes: u32,
    pub(super) gpu_bytes: u32,
    pub(super) bounds: Option<TerrainBounds>,
}

impl TerrainBuffer {
    fn estimate(count: u32, translucent: bool) -> Option<u32> {
        let mut bytes = 0;
        let result = unsafe {
            if translucent {
                horizon_gx2_terrain_section_estimate_sorted(count, &mut bytes)
            } else {
                horizon_gx2_terrain_section_estimate(count, &mut bytes)
            }
        };
        (result == 0).then_some(bytes)
    }

    fn estimate_half(count: u32, layout: HalfLayout) -> Option<u32> {
        let mut bytes = 0;
        let estimate = match layout {
            HalfLayout::Position24 => horizon_gx2_terrain_section_estimate_half,
            HalfLayout::Compact20 => horizon_gx2_terrain_section_estimate_compact,
        };
        let result = unsafe { estimate(count, &mut bytes) };
        (result == 0).then_some(bytes)
    }

    fn upload(
        atlas: &TerrainAtlasLayout,
        source: &[TerrainVertex],
        bounds: Option<TerrainBounds>,
        layout: VertexLayout<'_>,
        encoding: TerrainEncoding,
    ) -> horizon_client::Result<Option<Self>> {
        if source.is_empty() {
            return Ok(None);
        }
        let (translucent, reuse) = match layout {
            VertexLayout::Solid | VertexLayout::HalfSolid(_) => (false, None),
            VertexLayout::Translucent => (true, None),
            VertexLayout::ReusedTranslucent(plan, map) => (true, Some((plan, map))),
        };
        let half_layout = match layout {
            VertexLayout::HalfSolid(layout) => Some(layout),
            _ => None,
        };
        if matches!(encoding, TerrainEncoding::CenteredLight)
            && (half_layout.is_some() || reuse.is_some())
        {
            return Err("GX2 centered-light terrain layout conflicts with its shader".into());
        }
        let vertex_count = match reuse {
            Some((plan, _)) => plan.resident_vertices,
            None => u32::try_from(source.len())?,
        };
        let vertex_bytes = if let Some(layout) = half_layout {
            Self::estimate_half(vertex_count, layout)
        } else {
            Self::estimate(vertex_count, false)
        }
        .ok_or("GX2 vertex allocation estimate overflow")?;
        let mut upload = TerrainUpload {
            atlas,
            encoding,
            source,
            resident_vertices: vertex_count as usize,
            reuse: reuse.map(|(_, map)| map),
            translucent,
            error: None,
        };
        let mut native = std::ptr::null_mut();
        let mut gpu_bytes = 0;
        let create = if translucent {
            horizon_gx2_terrain_section_create_sorted
        } else {
            horizon_gx2_terrain_section_create
        };
        // C borrows the upload during the synchronous callback and unmaps it
        // before returning. This resource is not yet in the retirement queue.
        let context = std::ptr::from_mut(&mut upload).cast();
        let code = unsafe {
            if matches!(half_layout, Some(HalfLayout::Compact20)) {
                horizon_gx2_terrain_section_create_compact(
                    &mut native,
                    vertex_count,
                    fill_terrain_compact_vertices,
                    context,
                    &mut gpu_bytes,
                )
            } else if half_layout.is_some() {
                horizon_gx2_terrain_section_create_half(
                    &mut native,
                    vertex_count,
                    fill_terrain_half_vertices,
                    context,
                    &mut gpu_bytes,
                )
            } else if matches!(encoding, TerrainEncoding::AtlasCells(_)) {
                let draw_quads = if translucent {
                    reuse.map_or(vertex_count / 4, |(plan, _)| plan.logical_quads)
                } else {
                    0
                };
                horizon_gx2_terrain_section_create_atlas_cells(
                    &mut native,
                    vertex_count,
                    draw_quads,
                    fill_terrain_atlas_cell_vertices,
                    context,
                    &mut gpu_bytes,
                )
            } else if let Some((plan, _)) = reuse {
                horizon_gx2_terrain_section_create_sorted_quads(
                    &mut native,
                    vertex_count,
                    plan.logical_quads,
                    fill_terrain_vertices,
                    context,
                    &mut gpu_bytes,
                )
            } else {
                create(
                    &mut native,
                    vertex_count,
                    fill_terrain_vertices,
                    context,
                    &mut gpu_bytes,
                )
            }
        };
        if let Some(error) = upload.error {
            return Err(error.into());
        }
        if code == -2 {
            return Err(horizon_client::presentation::TerrainUploadDeferred.into());
        }
        if code != 0 {
            return Err(format!("GX2 indexed section upload failed ({code})").into());
        }
        Ok(Some(Self {
            native: NonNull::new(native).ok_or("GX2 section returned a null resource")?,
            vertex_count,
            opaque_only: false,
            half_layout,
            vertex_bytes,
            gpu_bytes,
            bounds,
        }))
    }

    fn destroy_after_wait(self) {
        let section = std::mem::ManuallyDrop::new(self);
        unsafe { horizon_gx2_terrain_section_destroy_after_wait(section.native.as_ptr()) }
    }
}

impl Drop for TerrainBuffer {
    fn drop(&mut self) {
        unsafe { horizon_gx2_terrain_section_destroy(self.native.as_ptr()) }
    }
}

struct SortedSection {
    buffer: TerrainBuffer,
    sort: SortState,
    reuse: Option<ReuseMap>,
}

impl SortedSection {
    fn logical_quads(&self) -> usize {
        self.reuse.as_ref().map_or(
            self.buffer.vertex_count as usize / 4,
            ReuseMap::logical_quads,
        )
    }

    fn map_bytes(&self) -> usize {
        self.reuse.as_ref().map_or(0, ReuseMap::bytes)
    }
}

pub(super) struct SolidRanges {
    // At most seven disjoint runs can come from the 14 ordered Sides parts.
    pub(super) ranges: [[u32; 2]; 7],
    pub(super) len: usize,
    pub(super) quads: u32,
}

impl SolidRanges {
    pub(super) fn visible(sides: &Sides, eye: [f32; 3]) -> Option<Self> {
        if !eye.iter().all(|coordinate| coordinate.is_finite()) {
            return None;
        }
        let mut visible = Self {
            ranges: [[0; 2]; 7],
            len: 0,
            quads: 0,
        };
        sides.visible(eye, |first, count| {
            if let Some(range) = visible.ranges.get_mut(visible.len) {
                *range = [first, count];
                visible.quads += count;
            }
            visible.len += 1;
        });
        // Keep coverage accounting comparable with the full-section control.
        // A wholly back-facing section keeps its existing GPU-only cull path.
        (visible.len > 0 && visible.len <= visible.ranges.len() && visible.quads < sides.quads())
            .then_some(visible)
    }
}

pub(super) struct TerrainSection {
    pub(super) solid: Option<TerrainBuffer>,
    pub(super) solid_sides: Option<Box<Sides>>,
    translucent: Option<SortedSection>,
    pub(super) bounds: Option<TerrainBounds>,
    pub(super) budget_bytes: usize,
    pub(super) animated_layers: u64,
}

impl TerrainSection {
    pub(super) fn estimate(
        mesh: &SectionMesh,
        half_layout: Option<HalfLayout>,
        allow_reuse: bool,
    ) -> Option<(DeferredTerrain, [Option<TerrainBounds>; 2], SectionLayouts)> {
        let solid_count = u32::try_from(mesh.solid.len()).ok()?;
        let translucent_count = u32::try_from(mesh.translucent.len()).ok()?;
        let stock_solid_bytes = TerrainBuffer::estimate(solid_count, false)?;
        let half = half_layout.filter(|_| solid_count != 0).and_then(|layout| {
            // Keep both experimental strides on the qualified half24 workload.
            let half24 = TerrainBuffer::estimate_half(solid_count, HalfLayout::Position24)
                .filter(|&bytes| bytes < stock_solid_bytes && exact_half_positions(&mesh.solid))?;
            let bytes = match layout {
                HalfLayout::Position24 => half24,
                HalfLayout::Compact20 => TerrainBuffer::estimate_half(solid_count, layout)
                    .filter(|&bytes| bytes <= half24)?,
            };
            Some((layout, bytes))
        });
        let solid_bytes = half.map_or(stock_solid_bytes, |(_, bytes)| bytes) as usize;
        let stock_sorted_bytes = TerrainBuffer::estimate(translucent_count, true)? as usize;
        let reuse = if allow_reuse {
            ReusePlan::estimate(
                &mesh.translucent,
                stock_sorted_bytes,
                |vertices, logical_quads| {
                    let mut bytes = 0;
                    let status = unsafe {
                        horizon_gx2_terrain_section_estimate_sorted_quads(
                            vertices,
                            logical_quads,
                            &mut bytes,
                        )
                    };
                    (status == 0).then_some(bytes)
                },
            )
        } else {
            None
        };
        let sorted_bytes = reuse.map_or(stock_sorted_bytes, |(_, bytes)| bytes);
        let center_bytes =
            (translucent_count as usize / 4).checked_mul(std::mem::size_of::<[f32; 3]>())?;
        let bytes = solid_bytes
            .checked_add(sorted_bytes)?
            .checked_add(center_bytes)?;
        let solid_bounds = TerrainBounds::from_vertices(&mesh.solid);
        let translucent_bounds = TerrainBounds::from_vertices(&mesh.translucent);
        let bounds = match (solid_count != 0, translucent_count != 0) {
            (true, true) => solid_bounds
                .zip(translucent_bounds)
                .map(|(a, b)| a.union(b)),
            (true, false) => solid_bounds,
            (false, true) => translucent_bounds,
            (false, false) => None,
        };
        Some((
            DeferredTerrain { bytes, bounds },
            [solid_bounds, translucent_bounds],
            SectionLayouts {
                half_solid: half.map(|(layout, _)| layout),
                reverse_translucent: reuse.map(|(plan, _)| plan),
            },
        ))
    }

    pub(super) fn upload(
        atlas: &TerrainAtlasLayout,
        mesh: &SectionMesh,
        info: DeferredTerrain,
        [solid_bounds, translucent_bounds]: [Option<TerrainBounds>; 2],
        opaque_shader: bool,
        encoding: TerrainEncoding,
        layouts: SectionLayouts,
    ) -> horizon_client::Result<Self> {
        // Plan and source both come from the same immutable borrowed mesh.
        // Build only after the foreground upload admission. A failed map
        // allocation uses the normal deferred upload and backoff path.
        let mapping = layouts
            .reverse_translucent
            .map(|plan| {
                plan.build(&mesh.translucent)
                    .ok_or(horizon_client::presentation::TerrainUploadDeferred)
            })
            .transpose()?;
        // Reserve CPU storage before either native section exists. CPU
        // allocation may fail even when the bulk upload budget admits it.
        let mut centers = Vec::new();
        let logical_quads = mesh.translucent.len() / 4;
        centers
            .try_reserve_exact(logical_quads)
            .map_err(|_| horizon_client::presentation::TerrainUploadDeferred)?;
        if centers.capacity() != logical_quads {
            return Err(horizon_client::presentation::TerrainUploadDeferred.into());
        }
        centers.extend(
            mesh.translucent
                .chunks_exact(4)
                .map(|quad| quad_center(quad[0].pos, quad[2].pos)),
        );
        let solid_layout = layouts.half_solid.map_or(VertexLayout::Solid, VertexLayout::HalfSolid);
        let solid =
            TerrainBuffer::upload(atlas, &mesh.solid, solid_bounds, solid_layout, encoding)?
                .map(|mut buffer| {
                    // Match the native solid conversion. Inspect every vertex
                    // because the fragment shader interpolates the cutout value.
                    buffer.opaque_only = opaque_shader
                        && mesh
                            .solid
                            .iter()
                            .all(|vertex| vertex.layer & OPAQUE_LAYER != 0);
                    buffer
                });
        let translucent_layout = layouts
            .reverse_translucent
            .zip(mapping.as_ref())
            .map_or(VertexLayout::Translucent, |(plan, map)| {
                VertexLayout::ReusedTranslucent(plan, map)
            });
        let translucent = match TerrainBuffer::upload(
            atlas,
            &mesh.translucent,
            translucent_bounds,
            translucent_layout,
            encoding,
        ) {
            Ok(buffer) => buffer.map(|buffer| SortedSection {
                buffer,
                sort: SortState::new(centers),
                reuse: mapping,
            }),
            Err(error) => {
                // The opaque side of this pair has never been submitted.
                if let Some(solid) = solid {
                    solid.destroy_after_wait();
                }
                return Err(error);
            }
        };
        let solid_sides = solid.as_ref().and_then(|buffer| {
            let sides = mesh.sides;
            (unsafe { horizon_gx2_profile_solid_axis_ranges() }
                && buffer.bounds.is_some()
                && sides.quads() == buffer.vertex_count / 4
                && (0..13).all(|i| sides.part_end(i) <= sides.part_end(i + 1))
                && (0..7).all(|i| sides.bucket_plane(i).is_finite()))
            .then(|| Box::new(sides))
        });
        let section = Self {
            solid,
            solid_sides,
            translucent,
            bounds: info.bounds,
            budget_bytes: info.bytes,
            animated_layers: 0,
        };
        let map_bytes = section
            .translucent
            .as_ref()
            .map_or(0, SortedSection::map_bytes);
        if section.gpu_bytes() + section.center_bytes() + map_bytes != info.bytes {
            section.destroy_after_wait();
            return Err(
                "GX2 reported a different allocation size from the checked estimate".into(),
            );
        }
        Ok(section)
    }

    pub(super) fn gpu_bytes(&self) -> usize {
        self.buffers().map(|buffer| buffer.gpu_bytes as usize).sum()
    }

    pub(super) fn uploaded_vertex_bytes(&self) -> usize {
        self.buffers()
            .map(|buffer| {
                let stride = buffer.half_layout.map_or(
                    std::mem::size_of::<IndexedTerrainVertex>(),
                    HalfLayout::stride,
                );
                buffer.vertex_count as usize * stride
            })
            .sum()
    }

    pub(super) fn center_bytes(&self) -> usize {
        self.translucent.as_ref().map_or(0, |section| {
            section.logical_quads() * std::mem::size_of::<[f32; 3]>()
        })
    }

    pub(super) fn buffers(&self) -> impl Iterator<Item = &TerrainBuffer> {
        self.solid
            .iter()
            .chain(self.translucent.iter().map(|section| &section.buffer))
    }

    pub(super) fn destroy_after_wait(self) {
        if let Some(buffer) = self.solid {
            buffer.destroy_after_wait();
        }
        if let Some(section) = self.translucent {
            section.buffer.destroy_after_wait();
        }
    }
}

/// Both outputs share terrain and sorted indices. A display culls against its
/// own frustum, but the upstream quad sort depends only on the common camera.
#[derive(Default)]
pub(super) struct TranslucentTerrain {
    visible: Vec<(f64, SectionKey)>,
    sorter: Sorter,
}

impl TranslucentTerrain {
    pub(super) fn visible_keys(&self) -> impl Iterator<Item = SectionKey> + '_ {
        self.visible.iter().map(|&(_, key)| key)
    }

    pub(super) fn prepare_visible(
        &mut self,
        sections: &HashMap<SectionKey, TerrainSection>,
        projection: &TerrainProjection,
        allow_growth: bool,
    ) -> Option<[usize; 2]> {
        self.visible.clear();
        let mut additional_tested = 0;
        let mut additional_drawn = 0;
        let candidates = sections.iter().filter_map(|(&key, entry)| {
            let section = entry.translucent.as_ref()?;
            additional_tested += usize::from(entry.solid.is_none());
            let origin = projection.section_origin(key);
            let clip = projection.clip_rows(origin);
            if section
                .buffer
                .bounds
                .is_some_and(|bound| !clip.may_intersect(bound))
            {
                return None;
            }
            additional_drawn += usize::from(entry.solid.as_ref().is_none_or(|solid| {
                solid.bounds.is_some_and(|bound| !clip.may_intersect(bound))
            }));
            let distance = origin.into_iter().map(|v| (v + 8.0).powi(2)).sum::<f64>();
            Some((distance, key))
        });
        if allow_growth {
            self.visible.extend(candidates);
        } else {
            for candidate in candidates {
                if self.visible.len() == self.visible.capacity() {
                    return None;
                }
                self.visible.push(candidate);
            }
        }
        self.visible
            .sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Some([additional_tested, additional_drawn])
    }

    pub(super) fn draw(
        &mut self,
        target: u32,
        legacy_bindings: bool,
        sections: &mut HashMap<SectionKey, TerrainSection>,
        terrain: NonNull<c_void>,
        projection: &TerrainProjection,
        size: [u32; 2],
        rect: [u32; 4],
        fog_color: &[f32; 4],
        fog_ranges: &[f32; 4],
        prepared: Option<[usize; 2]>,
    ) -> Result<[usize; 2], &'static str> {
        let _span = cafe_profile::Span::new(
            [cafe_profile::Stage::TranslucentTerrainTv, cafe_profile::Stage::TranslucentTerrainDrc][target as usize],
        );
        let [additional_tested, additional_drawn] = prepared.unwrap_or_else(|| {
            self.prepare_visible(sections, projection, true).unwrap()
        });
        let mut index_upload_bytes = 0;

        let mut indices_drawn = 0usize;
        let mut bound = false;
        for &(_, key) in &self.visible {
            let section = sections
                .get_mut(&key)
                .unwrap()
                .translucent
                .as_mut()
                .unwrap();
            let world_origin = [key.0 * 16, projection.min_y + key.1 * 16, key.2 * 16];
            let indices = if let Some(reuse) = &section.reuse {
                section.sort.update_with_indices(
                    projection.camera,
                    world_origin,
                    &mut self.sorter,
                    |quad| reuse.indices(quad),
                )
            } else {
                section
                    .sort
                    .update(projection.camera, world_origin, &mut self.sorter)
            };
            if let Some(indices) = indices {
                // The previous WHB frame retired earlier consumers. A section
                // drawn by both outputs sorts once for their common camera.
                // A section first visible on this output has no earlier reader.
                let status = unsafe {
                    horizon_gx2_terrain_section_update_indices(
                        section.buffer.native.as_ptr(),
                        indices.as_ptr(),
                        indices.len() as u32,
                    )
                };
                if status != 0 {
                    section.sort.retry_upload();
                    return Err("GX2 translucent terrain index upload failed");
                }
                // Match the native section width. The sorter still holds a U32 scratch list.
                let index_width = if section.buffer.vertex_count <= u32::from(u16::MAX) + 1 {
                    std::mem::size_of::<u16>()
                } else {
                    std::mem::size_of::<u32>()
                };
                index_upload_bytes += indices.len() * index_width;
            }
            let origin = projection.section_origin(key);
            let rows = projection.clip_rows(origin);
            let [x, y, z] = origin.map(|v| v as f32);
            if !bound || legacy_bindings {
                if unsafe {
                    horizon_gx2_terrain_bind(
                        terrain.as_ptr(), size[0], size[1], rect[0], rect[1], rect[2], rect[3],
                        fog_color.as_ptr(), fog_ranges.as_ptr(), true,
                    )
                } != 0
                {
                    return Err("GX2 translucent terrain state failed");
                }
                bound = true;
            }
            if unsafe {
                horizon_gx2_terrain_draw_bound(
                    terrain.as_ptr(),
                    section.buffer.native.as_ptr(),
                    rows.rows.as_ptr().cast(),
                    [x, y, z, 0.0].as_ptr(),
                )
            } != 0
            {
                return Err("GX2 translucent terrain draw failed");
            }
            indices_drawn += section.logical_quads() * 6;
        }
        cafe_profile::sorted_index_bytes(index_upload_bytes);
        cafe_profile::count(Counter::Indices, indices_drawn);
        cafe_profile::count(Counter::SectionDraws, self.visible.len());
        Ok([additional_tested, additional_drawn])
    }
}
