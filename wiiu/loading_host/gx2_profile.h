#pragma once
#include <stdbool.h>
#include <stdint.h>

enum {
   GX2_PROFILE_NIGHT = 1,
   GX2_PROFILE_INPUT = 0,
   GX2_PROFILE_SUBMIT_TV = 11,
   GX2_PROFILE_SUBMIT_DRC = 12,
   GX2_PROFILE_WAIT_FLIP = 13,
   GX2_PROFILE_FINISH = 14,
   GX2_PROFILE_CLEAR_TV = 19,
   GX2_PROFILE_CLEAR_DRC,
   GX2_PROFILE_SCAN_COPY_TV,
   GX2_PROFILE_SCAN_COPY_DRC,
   GX2_PROFILE_PRESENTED = 0,
   GX2_PROFILE_PARTIAL = 1,
   GX2_PROFILE_HUD_VERTICES = 5
};

enum {
   GX2_GPU_NO_SAMPLE,
   GX2_GPU_VALID,
   GX2_GPU_UNPAIRED,
   GX2_GPU_NOT_RETIRED,
   GX2_GPU_INVALID_ENDPOINTS,
   GX2_GPU_SCREENSHOT,
};

typedef struct {
   uint64_t endpoints[2][2]; // TV and DRC, top and bottom.
   uint64_t submitted, retired;
   uint32_t sequence, status;
   uint32_t valid, unpaired, rejected;
   uint32_t reserved;
} HorizonGx2GpuSample;

enum {
   HORIZON_MEM1_NONE      = 0u,
   HORIZON_MEM1_TV_DEPTH  = 1u << 0,
   HORIZON_MEM1_TV_COLOR  = 1u << 1,
   HORIZON_MEM1_DRC_DEPTH = 1u << 2,
   HORIZON_MEM1_DRC_COLOR = 1u << 3,
   HORIZON_MEM1_TV_CBDB   = HORIZON_MEM1_TV_COLOR | HORIZON_MEM1_TV_DEPTH,
   HORIZON_MEM1_DRC_CBDB  = HORIZON_MEM1_DRC_COLOR | HORIZON_MEM1_DRC_DEPTH,
   HORIZON_MEM1_ALL_CBDB  = HORIZON_MEM1_TV_CBDB | HORIZON_MEM1_DRC_CBDB,
};

void horizon_gx2_profile_init(void);
bool horizon_gx2_profile_mem1_tv_depth(void);
uint32_t horizon_gx2_profile_mem1_mode(void);
bool horizon_gx2_profile_world_setup_flush(void);
bool horizon_gx2_profile_tv_post_submit_flush(void);
bool horizon_gx2_profile_rez_terrain(void);
bool horizon_gx2_profile_frame_overlap(void);
bool horizon_gx2_profile_overlap_defer_flip(void);
bool horizon_gx2_profile_overlap_screen_effects(void);
#ifdef HORIZON_GX2_CLEAR_FOG
bool horizon_gx2_profile_near_fog_requested(void);
#endif
bool horizon_gx2_profile_process_history(void);
bool horizon_gx2_profile_begin_trial(uint32_t mode);
bool horizon_gx2_profile_end_trial(const char *path);
bool horizon_gx2_profile_legacy_pacing(void);
bool horizon_gx2_profile_legacy_terrain_bindings(void);
bool horizon_gx2_profile_legacy_terrain_attributes(void);
bool horizon_gx2_profile_legacy_terrain_uniforms(void);
bool horizon_gx2_profile_shared_hud_upload(void);
bool horizon_gx2_profile_guarded_shared_hud(void);
bool horizon_gx2_profile_shared_model_uploads(void);
uint32_t horizon_gx2_profile_hud_patch_mode(void);
bool horizon_gx2_profile_skip_scaled_output_clear(void);
bool horizon_gx2_profile_defer_flip(void);
bool horizon_gx2_profile_grouped_present(bool screenshot);
bool horizon_gx2_profile_grouped_early_flush(void);
bool horizon_gx2_profile_grouped_drc_prepass(void);
bool horizon_gx2_profile_grouped_drc_no_entry_drain(void);
typedef struct {
   uint32_t sequence;
   uint64_t start_ticks;
   int64_t before_flush, submitted, retired_after_flush;
   int64_t submitted_after_draw_done, retired_after_draw_done;
   bool draw_done, accepted;
} HorizonGx2GroupedRetirement;
HorizonGx2GroupedRetirement *horizon_gx2_profile_grouped_retirement_sample(void);
enum {
   GX2_DEADLINE_START,
   GX2_DEADLINE_AFTER_FLIP_WAIT,
   GX2_DEADLINE_READY,
   GX2_DEADLINE_POSTED,
   GX2_DEADLINE_FINISHED,
   GX2_DEADLINE_NEXT_START,
   GX2_DEADLINE_EDGES,
};
void horizon_gx2_profile_deadline_sample(uint32_t edge);
void horizon_gx2_profile_deadline_ready(bool grouped);
bool horizon_gx2_profile_render_tail_arm(int64_t prior, int64_t submitted, int64_t retired);
void horizon_gx2_profile_render_tail_flushed(void);
void horizon_gx2_profile_render_tail_before_scan(void);
void horizon_gx2_profile_render_tail_accepted(int64_t before_finish, int64_t submitted);
bool horizon_gx2_profile_skip_terrain_waits(void);
/* 0 is off, 1 forces both waits, 2 permits the verified TV-only skip. */
uint32_t horizon_gx2_profile_tv_terrain_wait(bool playing_only);
bool horizon_gx2_profile_solid_back_culling(void);
bool horizon_gx2_profile_solid_axis_ranges(void);
bool horizon_gx2_profile_solid_draw_plan(void);
bool horizon_gx2_profile_solid_list_census(void);
bool horizon_gx2_profile_solid_list_replay(void);
bool horizon_gx2_profile_prepared_solid_frustum(void);
bool horizon_gx2_profile_opaque_terrain_shader(void);
bool horizon_gx2_profile_reverse_translucent_quads(void);
bool horizon_gx2_profile_atlas_cells(void);
bool horizon_gx2_profile_centered_light(void);
bool horizon_gx2_profile_compact_half(void);
bool horizon_gx2_profile_gpu_begin(void);
void horizon_gx2_profile_gpu_marker(uint32_t target, bool end);
bool horizon_gx2_profile_gpu_pass_active(void);
void horizon_gx2_profile_gpu_pass_boundary(uint32_t target, uint32_t boundary);
void horizon_gx2_profile_gpu_finish(uint32_t outputs);
bool horizon_gx2_profile_take_gpu_sample(HorizonGx2GpuSample *sample);
bool horizon_gx2_profile_begin(uint32_t phase);
bool horizon_gx2_profile_playing_sequence(uint32_t *sequence);
bool horizon_gx2_profile_frame_laps_mode(void);
bool horizon_gx2_profile_client_tick_begin(uint32_t steps);
void horizon_gx2_profile_client_tick_complete(uint32_t steps, const uint64_t ticks[6],
                                               const uint64_t game_ticks[4], uint32_t unlit_player_steps);
bool horizon_gx2_profile_frame_laps_key(uint32_t *sequence, uint64_t *start_ticks);
void horizon_gx2_profile_phase(uint32_t phase);
void horizon_gx2_profile_server_pump_scope(bool ordinary_focused);
uint32_t horizon_gx2_profile_server_pump_generation(void);
uint64_t horizon_gx2_profile_server_pump_clock(void);
void horizon_gx2_profile_server_pump_report(uint32_t generation, uint32_t samples,
                                            const uint64_t ticks[6]);
uint64_t horizon_gx2_profile_stamp(void);
uint64_t horizon_gx2_profile_worker_stamp(void);
void horizon_gx2_profile_end(uint32_t stage, uint64_t begin);
void horizon_gx2_profile_worker_end(uint32_t worker, uint64_t begin);
void horizon_gx2_profile_count(uint32_t counter, uint32_t value);
void horizon_gx2_profile_outputs(uint32_t mask, const uint32_t dimensions[4]);
void horizon_gx2_profile_world(uint32_t requested, uint32_t effective,
                               const uint32_t dimensions[4], uint32_t surface_bytes);
void horizon_gx2_profile_sorted_index_bytes(uint32_t bytes);
bool horizon_gx2_profile_terrain_animation_enabled(void);
void horizon_gx2_profile_terrain_animation(const uint64_t phases[3], uint32_t cells,
                                           uint32_t bytes, uint32_t stores);
void horizon_gx2_profile_finish(void);
uint32_t horizon_gx2_profile_snapshot(void *out, uint32_t bytes);
void horizon_gx2_profile_checkpoint_session(void);
void horizon_gx2_profile_flush(void);
