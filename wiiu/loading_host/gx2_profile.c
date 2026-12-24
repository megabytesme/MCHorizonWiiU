#include "gx2_profile.h"
#include "loading_host.h"
#include "worker_schedule.h"
#include "../gx2_hud/hud.h"
#include <coreinit/cache.h>
#include <coreinit/debug.h>
#include <coreinit/filesystem.h>
#include <coreinit/filesystem_fsa.h>
#include <coreinit/time.h>
#include <gx2/event.h>
#include <proc_ui/procui.h>
#include <errno.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CAPACITY 8192
#define STAGES 19
#define COUNTERS 9
#define WORKERS 4
#define EXTRA_STAGES 8
#define EXTRA_COUNTERS 14
#define WORLD_STAGES 16
#define WORLD_COUNTERS 8
#define SCREENSHOT_STAGE 16
#define CLIENT_TICK_STAGE 4
#define CLIENT_TICK_GAME_LAP 1
#define PLAYING_PHASE 5
#define CLOSING_PHASE 7

enum {
   TV_SUBMISSIONS = 1,
   DRC_SUBMISSIONS,
   SWAP_DELTA,
   FLIP_DELTA,
   FLIP_INTERVAL_TICKS,
   TV_SECTIONS_DRAWN = 8,
   DRC_SECTIONS_DRAWN,
   TV_WIDTH,
};
#define PROFILE_VOLUME "/vol/external01"
extern const char *horizon_wiiu_app_root(void);
static void app_path(char *buf, size_t cap, const char *name)
{
   snprintf(buf, cap, "%s/%s", horizon_wiiu_app_root(), name);
}
static FILE *app_fopen(const char *name, const char *mode)
{
   char path[320];
   app_path(path, sizeof(path), name);
   return fopen(path, mode);
}
static bool app_marker_exists(const char *name)
{
   FILE *marker = app_fopen(name, "rb");
   if (!marker) return false;
   fclose(marker);
   return true;
}

// WUT exports these Cafe APIs without prototypes. The aligned 64-bit
// destination and 27 MHz counter were qualified in the separate hardware probe.
extern void GX2SampleTopGPUCycle(uint64_t *destination);
extern void GX2SampleBottomGPUCycle(uint64_t *destination);

typedef struct {
   _Alignas(64) uint64_t value;
} GpuCycleSlot;

_Static_assert(sizeof(GpuCycleSlot) == 64, "isolate GPU sample cache lines");

static GpuCycleSlot gpu_slots[2][2];
static bool gpu_cycle_probe, gpu_cycle_rejected;
static OSTime gpu_before;

// These are bottom-of-pipe boundaries within the existing top/bottom pair.
// Separate cache lines keep a CPU sentinel store from touching another sample.
enum { GPU_PASS_COUNT = 7, GPU_PASS_SAMPLE_PERIOD = 120 };
static GpuCycleSlot gpu_pass_slots[2][GPU_PASS_COUNT];
static uint32_t gpu_pass_masks[2];
static bool gpu_pass_enabled, gpu_pass_active;
enum { GROUPED_RETIREMENT_PERIOD = 120, GROUPED_RETIREMENT_CAPACITY = 32 };
static bool grouped_retirement_enabled, grouped_early_flush_enabled, grouped_drc_prepass_enabled;
static bool grouped_drc_no_entry_drain_enabled;
static uint32_t grouped_retirement_count;
static HorizonGx2GroupedRetirement grouped_retirement[GROUPED_RETIREMENT_CAPACITY];

enum { DEADLINE_PERIOD = 60, DEADLINE_CAPACITY = 32, RENDER_TAIL_SECTIONS = 174 };
typedef enum {
   TAIL_NO_EARLY_FLUSH, TAIL_UNCLEAN_PRIOR, TAIL_ARMED, TAIL_NO_RENDER_TOKEN,
   TAIL_FLUSHED, TAIL_FOREGROUND_LOST, TAIL_QUEUE_CHANGED, TAIL_BAD_CLOCK,
   TAIL_ALREADY_RETIRED, TAIL_ZERO_INTERVAL, TAIL_PENDING, TAIL_FINISH_UNVERIFIED,
   TAIL_LOWER_BOUND,
} RenderTailState;

typedef struct {
   int64_t prior, token, retired_at_poll, start_ticks, final;
   uint64_t lower_ticks;
   RenderTailState state;
} RenderTail;
typedef struct {
   uint64_t cpu, vblank, flip_time, submitted, retired;
   uint32_t swaps, flips;
} DeadlinePoint;

typedef struct {
   DeadlinePoint points[GX2_DEADLINE_EDGES];
   uint64_t start;
   uint32_t sequence, mask;
   bool grouped;
   RenderTail tail;
} DeadlineSample;

static bool deadline_enabled, render_tail_enabled;
static uint32_t deadline_count, deadline_sections;
static DeadlineSample deadlines[DEADLINE_CAPACITY], *deadline_current, *deadline_follow;
_Static_assert(sizeof(deadlines) <= 16 * 1024, "bounded present deadline storage");

enum { CLIENT_TICK_PERIOD = 120, CLIENT_TICK_CAPACITY = 32, CLIENT_TICK_STAGES = 6,
       CLIENT_TICK_GAME_STAGES = 4, CLIENT_TICK_MAX_STEPS = 10 };
typedef struct {
   uint64_t start, ticks[CLIENT_TICK_STAGES], game_ticks[CLIENT_TICK_GAME_STAGES];
   uint32_t sequence, steps, unlit_player_steps;
   bool game_complete;
} ClientTickSample;
static ClientTickSample client_tick_pending, client_tick_rows[CLIENT_TICK_CAPACITY];
static uint32_t client_tick_bucket = UINT32_MAX, client_tick_count, client_tick_next;
static bool client_tick_marker, client_tick_ready;
_Static_assert(sizeof(client_tick_rows) <= 4 * 1024, "bounded client tick storage");

_Static_assert(sizeof(HorizonGx2GpuSample) == 72, "CafeGpuSample FFI size");

typedef struct {
   uint32_t sequence, phase, start_hi, start_lo, loop_ticks, pacing_ticks;
   uint32_t stages[STAGES], counters[COUNTERS];
   uint32_t workers[WORKERS][2];
   uint32_t extra_stages[EXTRA_STAGES], extra_counters[EXTRA_COUNTERS];
   uint32_t world_stages[WORLD_STAGES], world_counters[WORLD_COUNTERS];
} ProfileFrame;

_Static_assert(sizeof(ProfileFrame) == 352, "HZP3 record size");

typedef struct {
   uint32_t magic, version, ticks_per_second, frame_size, capacity, count, total;
} ProfileHeader;

static _Atomic bool enabled, worker_capture_active;
static _Atomic uint32_t server_pump_generation;
static uint32_t server_pump_next_generation;
static bool server_pump_requested, server_pump_ordinary_focused;
static bool worker_marker_enabled, worker_playing, worker_schedule_requested;
static _Atomic uint32_t workers[WORKERS][2];
static ProfileFrame current;
static uint64_t started;
static bool marker_enabled, mem1_tv_depth;
static uint32_t mem1_placement_mode;
static bool world_setup_flush, tv_post_submit_flush;
static bool rez_terrain_enabled, frame_overlap_enabled, overlap_defer_flip_enabled, overlap_screen_effects_enabled;
static int marker_mode = EOF, marker_variant = EOF;
static bool recording, legacy_pacing, legacy_terrain_bindings, legacy_terrain_attributes;
static bool legacy_terrain_uniforms, shared_hud_upload, profile_terrain_animation;
static bool shared_model_uploads, guarded_shared_hud, frame_laps_mode;
static uint32_t hud_patch_mode, tv_terrain_wait_mode;
static bool skip_scaled_output_clear, defer_flip, skip_terrain_waits, solid_back_culling;
static bool solid_axis_ranges, opaque_terrain_shader, solid_draw_plan;
#ifdef HORIZON_GX2_SCREEN_OVERLAYS
static bool screen_overlays_marker, screen_overlays;
#endif
#ifdef HORIZON_GX2_HUD_VIEW_LANES
static bool hud_view_lanes_marker, hud_view_lanes;
#endif

typedef struct {
   uint64_t phases[3];
   uint32_t cells, bytes, stores;
} TerrainAnimationSample;

static TerrainAnimationSample animation_sample;
static struct {
   uint64_t begin;
   uint32_t first, pairs, updates;
   TerrainAnimationSample sum;
} animation_window;
typedef struct {
   OSTime flip_time;
   uint32_t swaps, flips, phase, sequence, mask;
   bool known;
} ProfileOutput;

typedef struct {
   uint64_t epoch, previous;
   uint32_t total, previous_phase, phase_frames[8], session_presents;
   uint32_t worker_base[WORKERS][2];
   ProfileOutput previous_output;
   OSTime gpu_report_at;
   HorizonGx2GpuSample gpu_sample;
   ProfileFrame ring[CAPACITY];
} ProfileHistory;

static ProfileHistory process_history;
static ProfileHistory *history = &process_history;
static bool flush_to(const char *path, const char *temporary);

static void deadline_point(DeadlineSample *sample, uint32_t edge, uint32_t swaps, uint32_t flips,
                           OSTime flip_time, OSTime vsync)
{
   if (!ProcUIInForeground()) return;
   const OSTime submitted = GX2GetLastSubmittedTimeStamp();
   const OSTime retired = GX2GetRetiredTimeStamp();
   sample->points[edge] = (DeadlinePoint){
      .cpu = (uint64_t)OSGetSystemTime() - process_history.epoch,
      .vblank = (uint64_t)vsync,
      .flip_time = (uint64_t)flip_time,
      .submitted = (uint64_t)submitted,
      .retired = (uint64_t)retired,
      .swaps = swaps,
      .flips = flips,
   };
   sample->mask |= 1u << edge;
}

static void deadline_poll(DeadlineSample *sample, uint32_t edge)
{
   if (!ProcUIInForeground()) return;
   uint32_t swaps, flips;
   OSTime flip_time, vsync;
   GX2GetSwapStatus(&swaps, &flips, &flip_time, &vsync);
   deadline_point(sample, edge, swaps, flips, flip_time, vsync);
}

void horizon_gx2_profile_deadline_sample(uint32_t edge)
{
   if (!deadline_current || !recording || current.phase != PLAYING_PHASE) return;
   // A retry and fallback in the same HZP3 frame must not share a timeline.
   if (deadline_current->mask & (1u << edge)) {
      deadline_current = NULL;
      return;
   }
   deadline_poll(deadline_current, edge);
}

void horizon_gx2_profile_deadline_ready(bool grouped)
{
   if (!deadline_current) return;
   deadline_current->grouped = grouped;
   horizon_gx2_profile_deadline_sample(GX2_DEADLINE_READY);
}

static RenderTail *render_tail_current(void)
{
   if (!render_tail_enabled || !deadline_current || history != &process_history ||
       !recording || current.phase != PLAYING_PHASE) return NULL;
   return &deadline_current->tail;
}

bool horizon_gx2_profile_render_tail_arm(int64_t prior, int64_t submitted, int64_t retired)
{
   RenderTail *tail = render_tail_current();
   if (!tail) return false;
   if (tail->state != TAIL_NO_EARLY_FLUSH) {
      tail->state = TAIL_QUEUE_CHANGED;
      return false;
   }

   const DeadlinePoint *start = &deadline_current->points[GX2_DEADLINE_START];
   if (!(deadline_current->mask & (1u << GX2_DEADLINE_START)) || prior <= 0 ||
       start->submitted != (uint64_t)prior || start->retired != (uint64_t)prior ||
       submitted != prior || retired != prior || GX2GetLastSubmittedTimeStamp() != prior) {
      tail->state = TAIL_UNCLEAN_PRIOR;
      return false;
   }
   tail->prior = prior;
   tail->state = TAIL_ARMED;
   return true;
}

void horizon_gx2_profile_render_tail_flushed(void)
{
   RenderTail *tail = render_tail_current();
   if (!tail || tail->state != TAIL_ARMED) return;
   tail->token = GX2GetLastSubmittedTimeStamp();
   tail->start_ticks = OSGetSystemTime();
   tail->state = tail->token > tail->prior && tail->start_ticks > 0
      ? TAIL_FLUSHED : TAIL_NO_RENDER_TOKEN;
}

void horizon_gx2_profile_render_tail_before_scan(void)
{
   RenderTail *tail = render_tail_current();
   if (!tail || tail->state != TAIL_FLUSHED) return;
   if (!horizon_loading_host_guarded_hud_available()) {
      tail->state = TAIL_FOREGROUND_LOST;
      return;
   }

   const DeadlinePoint *waited = &deadline_current->points[GX2_DEADLINE_AFTER_FLIP_WAIT];
   if (!(deadline_current->mask & (1u << GX2_DEADLINE_AFTER_FLIP_WAIT)) ||
       waited->submitted != (uint64_t)tail->token || waited->retired < (uint64_t)tail->prior ||
       waited->retired > (uint64_t)tail->token) {
      tail->state = TAIL_QUEUE_CHANGED;
      return;
   }

   // Stamp before the retired query. A preemption after that read may
   // increase a trailing timestamp without extending proven GPU residence.
   const OSTime poll_begin = OSGetSystemTime();
   const OSTime submitted = GX2GetLastSubmittedTimeStamp();
   tail->retired_at_poll = GX2GetRetiredTimeStamp();
   const OSTime confirmed = GX2GetLastSubmittedTimeStamp();
   if (!horizon_loading_host_guarded_hud_available()) {
      tail->state = TAIL_FOREGROUND_LOST;
   } else if (submitted != tail->token || confirmed != tail->token ||
              tail->retired_at_poll < tail->prior || tail->retired_at_poll > tail->token ||
              (uint64_t)tail->retired_at_poll < waited->retired) {
      tail->state = TAIL_QUEUE_CHANGED;
   } else if (poll_begin < tail->start_ticks) {
      tail->state = TAIL_BAD_CLOCK;
   } else if (tail->retired_at_poll == tail->token) {
      tail->state = TAIL_ALREADY_RETIRED;
   } else if (poll_begin == tail->start_ticks) {
      tail->state = TAIL_ZERO_INTERVAL;
   } else {
      tail->lower_ticks = (uint64_t)(poll_begin - tail->start_ticks);
      tail->state = TAIL_PENDING;
   }
}

void horizon_gx2_profile_render_tail_accepted(int64_t before_finish, int64_t submitted)
{
   RenderTail *tail = render_tail_current();
   if (!tail || tail->state != TAIL_PENDING) return;
   const DeadlinePoint *ready = &deadline_current->points[GX2_DEADLINE_READY];
   if (!horizon_loading_host_guarded_hud_available()) {
      tail->state = TAIL_FOREGROUND_LOST;
   } else if (before_finish < tail->token || submitted <= before_finish ||
              !(deadline_current->mask & (1u << GX2_DEADLINE_READY)) ||
              ready->submitted < (uint64_t)tail->token || ready->submitted > (uint64_t)before_finish ||
              ready->retired < (uint64_t)tail->retired_at_poll || ready->retired > ready->submitted) {
      tail->state = TAIL_FINISH_UNVERIFIED;
   } else {
      tail->final = submitted;
   }
}

static void render_tail_commit(DeadlineSample *sample)
{
   RenderTail *tail = &sample->tail;
   if (tail->state != TAIL_PENDING) return;
   const DeadlinePoint *finish = &sample->points[GX2_DEADLINE_FINISHED];
   if (!sample->grouped || !tail->final || finish->submitted != (uint64_t)tail->final ||
       finish->retired != (uint64_t)tail->final) {
      tail->state = TAIL_FINISH_UNVERIFIED;
   } else if (!horizon_loading_host_guarded_hud_available()) {
      tail->state = TAIL_FOREGROUND_LOST;
   } else {
      tail->state = TAIL_LOWER_BOUND;
   }
}

static bool deadline_matches_frame(const ProfileFrame *frame)
{
   if (frame->phase != PLAYING_PHASE || frame->counters[GX2_PROFILE_PRESENTED] != 1 ||
       frame->stages[SCREENSHOT_STAGE]) return false;
   if (!deadline_sections) return true;
   const uint32_t *extra = frame->extra_counters;
   return extra[TV_SUBMISSIONS] == 1 && extra[DRC_SUBMISSIONS] == 1 &&
      extra[TV_SECTIONS_DRAWN] == deadline_sections && extra[DRC_SECTIONS_DRAWN] == deadline_sections;
}

static void deadline_begin(void)
{
   // The hosted loop starts each row as Loading before the game selects
   // its phase. Retain a sample only if finish confirms ordinary playing.
   const bool after_playing = history->previous_phase == PLAYING_PHASE;
   if (deadline_follow && after_playing && deadline_follow->sequence + 1 == history->total)
      deadline_poll(deadline_follow, GX2_DEADLINE_NEXT_START);
   deadline_follow = NULL;
   if (!after_playing || history->total % DEADLINE_PERIOD != 0 ||
       deadline_count == DEADLINE_CAPACITY) return;
   if (deadline_sections) {
      if (!history->total) return;
      const uint32_t previous = history->total - 1;
      const ProfileFrame *frame = &history->ring[previous % CAPACITY];
      if (frame->sequence != previous || !deadline_matches_frame(frame)) return;
   }
   deadline_current = &deadlines[deadline_count];
   *deadline_current = (DeadlineSample){.start = started - process_history.epoch,
                                        .sequence = history->total};
   deadline_poll(deadline_current, GX2_DEADLINE_START);
}

static void deadline_finish(void)
{
   if (!deadline_current) return;
   const uint32_t required = (1u << GX2_DEADLINE_START) | (1u << GX2_DEADLINE_AFTER_FLIP_WAIT) |
                             (1u << GX2_DEADLINE_READY) | (1u << GX2_DEADLINE_FINISHED);
   if ((deadline_current->mask & required) == required && deadline_matches_frame(&current)) {
      render_tail_commit(deadline_current);
      ++deadline_count;
      deadline_follow = deadline_current;
   }
   deadline_current = NULL;
}

static void report_render_tail(const DeadlineSample *sample)
{
   static const char *const states[] = {
      [TAIL_NO_EARLY_FLUSH] = "no-early-flush", [TAIL_UNCLEAN_PRIOR] = "unclean-prior",
      [TAIL_ARMED] = "incomplete", [TAIL_NO_RENDER_TOKEN] = "no-render-token",
      [TAIL_FLUSHED] = "no-pre-scan-poll", [TAIL_FOREGROUND_LOST] = "foreground-or-keyboard",
      [TAIL_QUEUE_CHANGED] = "queue-changed", [TAIL_BAD_CLOCK] = "bad-clock",
      [TAIL_ALREADY_RETIRED] = "already-retired", [TAIL_ZERO_INTERVAL] = "zero-interval",
      [TAIL_PENDING] = "finish-unverified", [TAIL_FINISH_UNVERIFIED] = "finish-unverified",
      [TAIL_LOWER_BOUND] = "lower-bound",
   };
   const RenderTail *tail = &sample->tail;
   OSReport("Horizon GX2 render tail seq=%u start=%llx state=%s hz=%u "
            "prior=%llx q=%llx r=%llx final=%llx t0=%llx lower=%llx\n",
            sample->sequence, (unsigned long long)sample->start, states[tail->state],
            OSTimerClockSpeed, (unsigned long long)tail->prior, (unsigned long long)tail->token,
            (unsigned long long)tail->retired_at_poll, (unsigned long long)tail->final,
            (unsigned long long)tail->start_ticks,
            (unsigned long long)(tail->state == TAIL_LOWER_BOUND ? tail->lower_ticks : 0));
}

static void report_deadlines(void)
{
   static const char *const names[GX2_DEADLINE_EDGES] = {
      "start", "waited", "ready", "posted", "finished", "next",
   };
   for (uint32_t i = 0; i < deadline_count; ++i) {
      const DeadlineSample *sample = &deadlines[i];
      if (render_tail_enabled && sample->grouped) report_render_tail(sample);
      for (uint32_t edge = 0; edge < GX2_DEADLINE_EDGES; ++edge) {
         if (!(sample->mask & (1u << edge))) continue;
         const DeadlinePoint *point = &sample->points[edge];
         OSReport("Horizon GX2 deadline seq=%u start=%llx mode=%u edge=%s cpu=%llx "
                  "s=%x f=%x v=%llx l=%llx q=%llx r=%llx\n",
                  sample->sequence, (unsigned long long)sample->start, (unsigned)sample->grouped,
                  names[edge], (unsigned long long)point->cpu, point->swaps, point->flips,
                  (unsigned long long)point->vblank, (unsigned long long)point->flip_time,
                  (unsigned long long)point->submitted, (unsigned long long)point->retired);
      }
   }
   deadline_follow = NULL;
   deadline_count = 0;
}

static bool client_tick_playing(void)
{
   return client_tick_marker && recording && history == &process_history &&
      current.phase == PLAYING_PHASE && ProcUIInForeground();
}

bool horizon_gx2_profile_client_tick_begin(uint32_t steps)
{
   if (!steps || steps > CLIENT_TICK_MAX_STEPS || !client_tick_playing()) return false;
   // Use the first advancing tick in each frame bucket. A fixed modulo
   // edge can alias zero-tick frames throughout 60 Hz play at 20 TPS.
   const uint32_t bucket = history->total / CLIENT_TICK_PERIOD;
   if (bucket == client_tick_bucket) return false;
   client_tick_bucket = bucket;
   client_tick_pending = (ClientTickSample){.start = started - history->epoch,
      .sequence = history->total, .steps = steps};
   client_tick_ready = false;
   return true;
}

void horizon_gx2_profile_client_tick_complete(uint32_t steps, const uint64_t ticks[CLIENT_TICK_STAGES],
                                               const uint64_t game_ticks[CLIENT_TICK_GAME_STAGES],
                                               uint32_t unlit_player_steps)
{
   if (!client_tick_playing() || !client_tick_pending.steps ||
       steps != client_tick_pending.steps || history->total != client_tick_pending.sequence ||
       started - history->epoch != client_tick_pending.start) return;
   memcpy(client_tick_pending.ticks, ticks, sizeof(client_tick_pending.ticks));
   client_tick_ready = true;
   client_tick_pending.game_complete = false;
   if (!game_ticks || unlit_player_steps > steps) return;
   uint64_t remaining = ticks[CLIENT_TICK_GAME_LAP];
   for (unsigned i = 0; i < CLIENT_TICK_GAME_STAGES; ++i) {
      if (game_ticks[i] > remaining) return;
      remaining -= game_ticks[i];
   }
   if (remaining == ticks[CLIENT_TICK_GAME_LAP]) return;
   memcpy(client_tick_pending.game_ticks, game_ticks, sizeof(client_tick_pending.game_ticks));
   client_tick_pending.unlit_player_steps = unlit_player_steps;
   client_tick_pending.game_complete = true;
}

static void client_tick_finish(void)
{
   if (!client_tick_pending.steps) return;
   const ClientTickSample sample = client_tick_pending;
   client_tick_pending.steps = 0;
   if (!client_tick_ready || !client_tick_playing() || sample.sequence != history->total ||
       sample.start != started - history->epoch || current.stages[SCREENSHOT_STAGE] ||
       current.counters[GX2_PROFILE_PRESENTED] != 1 || current.counters[GX2_PROFILE_PARTIAL]) return;
   const uint32_t *extra = current.extra_counters;
   if (extra[TV_SUBMISSIONS] != 1 || extra[DRC_SUBMISSIONS] != 1 ||
       !extra[TV_SECTIONS_DRAWN] || !extra[DRC_SECTIONS_DRAWN]) return;

   // The laps run entirely inside Stage::Tick. Reject invalid elapsed
   // values without overflowing a sum and keep the HZP3 format unchanged.
   uint64_t remaining = current.stages[CLIENT_TICK_STAGE];
   for (unsigned i = 0; i < CLIENT_TICK_STAGES; ++i) {
      if (sample.ticks[i] > remaining) return;
      remaining -= sample.ticks[i];
   }
   if (remaining == current.stages[CLIENT_TICK_STAGE]) return;

   client_tick_rows[client_tick_next] = sample;
   client_tick_next = (client_tick_next + 1) % CLIENT_TICK_CAPACITY;
   if (client_tick_count < CLIENT_TICK_CAPACITY) ++client_tick_count;
}

static void report_client_tick_laps(void)
{
   uint32_t index = (client_tick_next + CLIENT_TICK_CAPACITY - client_tick_count) % CLIENT_TICK_CAPACITY;
   for (uint32_t i = 0; i < client_tick_count; ++i, index = (index + 1) % CLIENT_TICK_CAPACITY) {
      const ClientTickSample *sample = &client_tick_rows[index];
      // Long runs can overwrite an earlier sample's HZP3 row.
      if (sample->sequence >= history->total || history->total - sample->sequence > CAPACITY) continue;
      const ProfileFrame *frame = &history->ring[sample->sequence % CAPACITY];
      const uint64_t start = (uint64_t)frame->start_hi << 32 | frame->start_lo;
      if (frame->sequence != sample->sequence || start != sample->start) continue;
      const uint64_t *v = sample->ticks;
      OSReport("Horizon Cafe client tick wall seq=%u start_ticks=%llu clock_hz=%u steps=%u "
               "stages=%llu/%llu/%llu/%llu/%llu/%llu\n", sample->sequence,
               (unsigned long long)sample->start, OSTimerClockSpeed, sample->steps,
               (unsigned long long)v[0], (unsigned long long)v[1], (unsigned long long)v[2],
               (unsigned long long)v[3], (unsigned long long)v[4], (unsigned long long)v[5]);
      if (sample->game_complete) {
         v = sample->game_ticks;
         OSReport("Horizon Cafe client tick game wall seq=%u start_ticks=%llu clock_hz=%u steps=%u "
                  "unlit_player_steps=%u stages=%llu/%llu/%llu/%llu\n", sample->sequence,
                  (unsigned long long)sample->start, OSTimerClockSpeed, sample->steps,
                  sample->unlit_player_steps, (unsigned long long)v[0], (unsigned long long)v[1],
                  (unsigned long long)v[2], (unsigned long long)v[3]);
      }
   }
   client_tick_count = 0;
}

static uint32_t ticks(uint64_t begin, uint64_t end)
{
   uint64_t elapsed = end - begin;
   return elapsed > UINT32_MAX ? UINT32_MAX : (uint32_t)elapsed;
}

static void select_mode(int mode, int variant)
{
   legacy_pacing = mode == '1';
   legacy_terrain_bindings = mode == '2';
   legacy_terrain_attributes = mode == '3';
   gpu_cycle_probe = mode == '4' && !gpu_cycle_rejected;
   legacy_terrain_uniforms = mode == '5' || variant == '5';
   shared_hud_upload = variant == 'h';
   shared_model_uploads = variant == 'm';
   profile_terrain_animation = variant == 'a';
   hud_patch_mode = variant == 'w' ? HORIZON_HUD_PATCH_MEASURE_FULL :
      variant == 'u' ? HORIZON_HUD_PATCH_MEASURE_DIRTY : HORIZON_HUD_PATCH_DEFAULT;
   skip_scaled_output_clear = variant == 'c';
   guarded_shared_hud = variant == 'j';
   defer_flip = variant == 'q';
   skip_terrain_waits = variant == 't';
   solid_axis_ranges = variant == 'r';
   solid_draw_plan = variant == 'v';
   opaque_terrain_shader = variant == 'o';
   solid_back_culling = variant == 'b' || solid_axis_ranges;
#ifdef HORIZON_GX2_SCREEN_OVERLAYS
   screen_overlays = screen_overlays_marker && mode == '4' &&
      (variant == EOF || variant == '\r' || variant == '\n');
#endif
#ifdef HORIZON_GX2_HUD_VIEW_LANES
   hud_view_lanes = hud_view_lanes_marker && mode == '4' &&
      (variant == EOF || variant == '\r' || variant == '\n');
#endif
}

static bool marker_end(FILE *file, int next)
{
   const bool ended = next == EOF || (next == '\n' && fgetc(file) == EOF) ||
      (next == '\r' && fgetc(file) == '\n' && fgetc(file) == EOF);
   return ended && !ferror(file);
}

static bool read_deadline_sections(FILE *file, uint32_t *sections)
{
   uint32_t value = 0;
   bool digits = false, trailing = false;
   for (unsigned length = 0;; ++length) {
      const int ch = fgetc(file);
      if (ch == EOF) break;
      if (length == 32) return false;
      if (ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r') {
         trailing = digits;
         continue;
      }
      if (trailing || ch < '0' || ch > '9') return false;
      const uint32_t digit = (uint32_t)(ch - '0');
      if (value > (UINT32_MAX - digit) / 10) return false;
      value = value * 10 + digit;
      digits = true;
   }
   if (ferror(file)) return false;
   *sections = value;
   return true;
}

static void init_tv_terrain_wait_trial(void)
{
   FILE *marker = app_fopen("gx2-tv-terrain-wait.enable", "rb");
   if (!marker) return;
   const int mode = fgetc(marker), tail = fgetc(marker);
   if ((mode == '0' || mode == '1') && marker_end(marker, tail)) {
      tv_terrain_wait_mode = mode == '0' ? 1 : 2;
      OSReport("Horizon GX2 TV terrain wait trial: %s\n",
               mode == '0' ? "forced slow" : "verified skip");
   }
   fclose(marker);
}

uint32_t horizon_gx2_profile_tv_terrain_wait(bool playing_only)
{
   if (playing_only && (history != &process_history || !recording || current.phase != PLAYING_PHASE))
      return 0;
   return tv_terrain_wait_mode;
}

static bool reverse_translucent_quads, atlas_cell_vertices, solid_list_census;
static bool prepared_solid_frustum, solid_list_replay;

bool horizon_gx2_profile_prepared_solid_frustum(void)
{
#ifdef HORIZON_GX2_CLEAR_FOG
   if (horizon_gx2_profile_near_fog_requested()) return false;
#endif
   return prepared_solid_frustum && !atlas_cell_vertices && !mem1_tv_depth &&
      !reverse_translucent_quads && !tv_terrain_wait_mode && history == &process_history;
}

bool horizon_gx2_profile_solid_list_replay(void)
{
#ifdef HORIZON_GX2_CLEAR_FOG
   if (horizon_gx2_profile_near_fog_requested()) return false;
#endif
   return solid_list_replay && !deadline_enabled && !solid_list_census && !prepared_solid_frustum &&
          !atlas_cell_vertices && !mem1_tv_depth && !reverse_translucent_quads &&
          history == &process_history;
}

enum { SOLID_REPLAY_PAIRS = 120, SOLID_REPLAY_WINDOWS = 64 };
typedef struct {
   uint32_t first, last, cold[2], warm[2], warm_both, min_sections[2], max_sections[2];
} SolidReplayReport;
typedef struct {
   uint64_t start, end;
   SolidReplayReport report;
} SolidReplaySample;
static uint32_t solid_replay_count;
static SolidReplaySample solid_replays[SOLID_REPLAY_WINDOWS];
_Static_assert(sizeof(SolidReplayReport) == 44, "Rust solid replay report FFI size");
_Static_assert(sizeof(solid_replays) <= 4 * 1024, "bounded solid replay storage");

static uint64_t solid_replay_row_start(const ProfileFrame *frame)
{
   return ((uint64_t)frame->start_hi << 32) | frame->start_lo;
}

void horizon_gx2_profile_record_solid_replay(const SolidReplayReport *report)
{
   if (!report || !horizon_gx2_profile_solid_list_replay() || !recording ||
       current.phase != PLAYING_PHASE || solid_replay_count >= SOLID_REPLAY_WINDOWS ||
       report->last != history->total || report->first > report->last ||
       report->last - report->first != SOLID_REPLAY_PAIRS - 1) return;
   const ProfileFrame *first = &history->ring[report->first % CAPACITY];
   if (first->sequence != report->first || first->phase != PLAYING_PHASE) return;
   solid_replays[solid_replay_count++] = (SolidReplaySample){
      .start = solid_replay_row_start(first),
      .end = started - history->epoch,
      .report = *report,
   };
}

static void report_solid_replay(void)
{
   for (uint32_t i = 0; i < solid_replay_count; ++i) {
      const SolidReplaySample *sample = &solid_replays[i];
      const SolidReplayReport *row = &sample->report;
      if (row->last >= history->total || history->total - row->first > CAPACITY) continue;
      const ProfileFrame *last = &history->ring[row->last % CAPACITY];
      if (last->sequence != row->last || last->phase != PLAYING_PHASE ||
          solid_replay_row_start(last) != sample->end) continue;
      OSReport("Horizon GX2 solid list replay first=%u last=%u start=%llx end=%llx "
               "tv_cold=%u drc_cold=%u tv_warm=%u drc_warm=%u warm_both=%u "
               "tv_min=%u drc_min=%u tv_max=%u drc_max=%u\n", row->first, row->last,
               (unsigned long long)sample->start, (unsigned long long)sample->end,
               row->cold[0], row->cold[1], row->warm[0], row->warm[1], row->warm_both,
               row->min_sections[0], row->min_sections[1], row->max_sections[0], row->max_sections[1]);
   }
   solid_replay_count = 0;
}

bool horizon_gx2_profile_solid_list_census(void)
{
#ifdef HORIZON_GX2_CLEAR_FOG
   if (horizon_gx2_profile_near_fog_requested()) return false;
#endif
   return solid_list_census && !atlas_cell_vertices && !mem1_tv_depth;
}



static void init_flush_experiments(void)
{
   world_setup_flush = !app_marker_exists("gx2-world-setup-flush.disable");
   tv_post_submit_flush = !app_marker_exists("gx2-tv-post-submit-flush.disable");
   if (world_setup_flush)
      OSReport("Horizon GX2 flush experiment: world_setup_flush=enabled\n");
   if (tv_post_submit_flush)
      OSReport("Horizon GX2 flush experiment: tv_post_submit_flush=enabled\n");
}

static void init_phase2_experiments(void)
{
   rez_terrain_enabled = !app_marker_exists("gx2-rez-terrain.disable");
   frame_overlap_enabled = !app_marker_exists("gx2-frame-overlap.disable");
   if (rez_terrain_enabled)
      OSReport("Horizon GX2 Phase 2: rez_terrain=enabled\n");
   if (frame_overlap_enabled)
      OSReport("Horizon GX2 Phase 2: frame_overlap=enabled\n");
   overlap_defer_flip_enabled = app_marker_exists("gx2-overlap-defer-flip.enable");
   if (overlap_defer_flip_enabled)
      OSReport("Horizon GX2 Phase 3: overlap_defer_flip=enabled\n");
   overlap_screen_effects_enabled = !app_marker_exists("gx2-overlap-screen-effects.disable");
   if (overlap_screen_effects_enabled)
      OSReport("Horizon GX2 Phase 3: overlap_screen_effects=enabled\n");
}

static void init_mem1_placement(void)
{
   uint32_t requested = HORIZON_MEM1_NONE;
   if (app_marker_exists("gx2-mem1-tv-depth.enable"))
      requested |= HORIZON_MEM1_TV_DEPTH;
   if (app_marker_exists("gx2-mem1-tv-color.enable"))
      requested |= HORIZON_MEM1_TV_COLOR;
   if (!app_marker_exists("gx2-mem1-tv-cbdb.disable"))
      requested |= HORIZON_MEM1_TV_CBDB;
   if (app_marker_exists("gx2-mem1-drc-cbdb.enable"))
      requested |= HORIZON_MEM1_DRC_CBDB;
   if (app_marker_exists("gx2-mem1-all-cbdb.enable"))
      requested |= HORIZON_MEM1_ALL_CBDB;
   if (!requested) return;

   const char *const incompatible[] = {
      "gx2-grouped-present.enable",
      "gx2-hud-view-lanes.enable",
      "gx2-scaled-color-clear.enable",
      "gx2-clear-fog.enable",
      "gx2-clear-fog-vertex.enable",
      "gx2-half-position.enable",
      "gx2-tv-terrain-wait.enable",
   };
   for (size_t i = 0; i < sizeof(incompatible) / sizeof(incompatible[0]); ++i) {
      if (app_marker_exists(incompatible[i])) {
         OSReport("Horizon GX2 MEM1 placement: separate renderer trial is enabled (mask=0x%x)\n",
                  requested);
         return;
      }
   }
   if (reverse_translucent_quads) {
      OSReport("Horizon GX2 MEM1 placement: separate renderer trial is enabled (mask=0x%x)\n",
               requested);
      return;
   }
   mem1_placement_mode = requested;
   mem1_tv_depth = true;
   OSReport("Horizon GX2 MEM1 placement: requested for fixed 75 (mask=0x%x tv_color=%u tv_depth=%u drc_color=%u drc_depth=%u)\n",
            mem1_placement_mode,
            (mem1_placement_mode & HORIZON_MEM1_TV_COLOR) != 0,
            (mem1_placement_mode & HORIZON_MEM1_TV_DEPTH) != 0,
            (mem1_placement_mode & HORIZON_MEM1_DRC_COLOR) != 0,
            (mem1_placement_mode & HORIZON_MEM1_DRC_DEPTH) != 0);
}

uint32_t horizon_gx2_profile_mem1_mode(void)
{
   if (!mem1_placement_mode) return HORIZON_MEM1_NONE;
   if (marker_enabled && (history != &process_history || !recording || current.phase != PLAYING_PHASE))
      return HORIZON_MEM1_NONE;
   return mem1_placement_mode;
}

bool horizon_gx2_profile_mem1_tv_depth(void)
{
   return (horizon_gx2_profile_mem1_mode() & HORIZON_MEM1_TV_DEPTH) != 0;
}

bool horizon_gx2_profile_world_setup_flush(void)
{
   return world_setup_flush;
}

bool horizon_gx2_profile_tv_post_submit_flush(void)
{
   return tv_post_submit_flush;
}

bool horizon_gx2_profile_rez_terrain(void)
{
   return rez_terrain_enabled;
}

bool horizon_gx2_profile_frame_overlap(void)
{
   return frame_overlap_enabled;
}

bool horizon_gx2_profile_overlap_defer_flip(void)
{
   return overlap_defer_flip_enabled;
}

bool horizon_gx2_profile_overlap_screen_effects(void)
{
   return overlap_screen_effects_enabled;
}

#ifdef HORIZON_GX2_CLEAR_FOG
static bool near_fog_requested;

bool horizon_gx2_profile_near_fog_requested(void)
{
   return near_fog_requested && history == &process_history;
}
#endif

static bool centered_light;

static void init_centered_light(void)
{
   FILE *marker = app_fopen("gx2-centered-light.enable", "rb");
   if (!marker) return;
   fclose(marker);

   // Preserve existing trial precedence. Passive pass/deadline observations
   // are allowed with the same settings in both A/B arms.
   const char *const incompatible[] = {
      "gx2-atlas-cells.enable",
      "gx2-half-position.enable",
      "gx2-clear-fog.enable",
      "gx2-clear-fog-vertex.enable",
      "gx2-near-fog.enable",
      "gx2-solid-list-replay.enable",
      "gx2-solid-list-census.enable",
      "gx2-prepared-solid-frustum.enable",
      "gx2-reverse-translucent.enable",
      "gx2-mem1-tv-depth.enable",
      "gx2-mem1-tv-color.enable",
      "gx2-mem1-tv-cbdb.enable",
      "gx2-mem1-drc-cbdb.enable",
      "gx2-mem1-all-cbdb.enable",
      "gx2-tv-terrain-wait.enable",
      "gx2-grouped-present.enable",
      "gx2-hud-view-lanes.enable",
      "gx2-screen-overlays.enable",
      "gx2-scaled-color-clear.enable",
      "gx2-opaque-tiles.enable",
      "gx2-cave-visibility.enable",
   };
   for (size_t i = 0; i < sizeof(incompatible) / sizeof(incompatible[0]); ++i) {
      marker = fopen(incompatible[i], "rb");
      if (marker) {
         fclose(marker);
         OSReport("Horizon GX2 centered light skipped: separate renderer trial is enabled\n");
         return;
      }
   }
   centered_light = true;
}

bool horizon_gx2_profile_centered_light(void)
{
   return centered_light && history == &process_history;
}

static bool compact_half;

static void init_compact_half(void)
{
   FILE *marker = app_fopen("gx2-half20-light.enable", "rb");
   if (!marker) return;
   fclose(marker);
   const char *const incompatible[] = {
      "gx2-centered-light.enable",
      "gx2-atlas-cells.enable",
      "gx2-clear-fog.enable",
      "gx2-clear-fog-vertex.enable",
      "gx2-near-fog.enable",
      "gx2-solid-list-replay.enable",
      "gx2-solid-list-census.enable",
      "gx2-prepared-solid-frustum.enable",
      "gx2-reverse-translucent.enable",
      "gx2-mem1-tv-depth.enable",
      "gx2-mem1-tv-color.enable",
      "gx2-mem1-tv-cbdb.enable",
      "gx2-mem1-drc-cbdb.enable",
      "gx2-mem1-all-cbdb.enable",
      "gx2-tv-terrain-wait.enable",
      "gx2-grouped-present.enable",
      "gx2-hud-view-lanes.enable",
      "gx2-screen-overlays.enable",
      "gx2-scaled-color-clear.enable",
      "gx2-opaque-tiles.enable",
      "gx2-cave-visibility.enable",
   };
   for (size_t i = 0; i < sizeof(incompatible) / sizeof(incompatible[0]); ++i) {
      marker = fopen(incompatible[i], "rb");
      if (marker) {
         fclose(marker);
         OSReport("Horizon GX2 half20 skipped: separate renderer trial is enabled\n");
         return;
      }
   }
   compact_half = true;
}

bool horizon_gx2_profile_compact_half(void)
{
   return compact_half && history == &process_history;
}

void horizon_gx2_profile_init(void)
{
   FILE *reverse = app_fopen("gx2-reverse-translucent.enable", "rb");
   reverse_translucent_quads = reverse != NULL;
   if (reverse) {
      fclose(reverse);
      OSReport("Horizon GX2 reverse translucent quad reuse requested\n");
   }
#ifdef HORIZON_GX2_HUD_VIEW_LANES
   hud_view_lanes_marker = !app_marker_exists("gx2-hud-view-lanes.disable");
#endif
#ifdef HORIZON_GX2_SCREEN_OVERLAYS
   screen_overlays_marker = !app_marker_exists("gx2-screen-overlays.disable");
#endif
   init_flush_experiments();
   init_mem1_placement();
   init_phase2_experiments();
   FILE *marker = app_fopen("gx2-profile.enable", "rb");
   if (!marker) return;
   marker_mode = fgetc(marker);
   marker_variant = marker_mode == '4' ? fgetc(marker) : EOF;
   const bool plain_profile = marker_mode == '4' && marker_end(marker, marker_variant);
   frame_laps_mode = marker_mode == '4' && marker_variant == 'f' && marker_end(marker, fgetc(marker));
   fclose(marker);
   marker_enabled = true;
#ifdef HORIZON_GX2_HUD_VIEW_LANES
   marker = app_fopen("gx2-hud-view-lanes.enable", "rb");
   if (marker) {
      hud_view_lanes_marker = true;
      fclose(marker);
   }
#endif
#ifdef HORIZON_GX2_SCREEN_OVERLAYS
   if (plain_profile) {
      marker = app_fopen("gx2-screen-overlays.enable", "rb");
      if (marker) {
         screen_overlays_marker = true;
         fclose(marker);
      }
   }
#endif
   select_mode(marker_mode, marker_variant);
   if (plain_profile) {
      FILE *deadline_marker = app_fopen("gx2-present-deadlines.enable", "rb");
      deadline_enabled = deadline_marker && read_deadline_sections(deadline_marker, &deadline_sections);
      if (deadline_marker) {
         fclose(deadline_marker);
         if (!deadline_enabled)
            OSReport("Horizon GX2 present deadlines ignored: expected an optional decimal section count\n");
         else if (deadline_sections)
            OSReport("Horizon GX2 present deadlines require %u sections on each output\n", deadline_sections);
      }
      if (deadline_enabled && deadline_sections == RENDER_TAIL_SECTIONS) {
         FILE *render_tail = app_fopen("gx2-render-tail-lower-bound.enable", "rb");
         if (render_tail) {
            fclose(render_tail);
            render_tail_enabled = true;
         }
      }
      FILE *client_tick = app_fopen("gx2-client-tick-profile.enable", "rb");
      client_tick_marker = client_tick != NULL;
      if (client_tick) {
         fclose(client_tick);
         OSReport("Horizon Cafe client tick wall laps requested\n");
      }
      FILE *census = app_fopen("gx2-solid-list-census.enable", "rb");
      solid_list_census = census != NULL;
      if (census) fclose(census);
      FILE *list = app_fopen("gx2-solid-list-replay.enable", "rb");
      solid_list_replay = list != NULL;
      if (list) fclose(list);
      if (solid_list_replay && deadline_enabled)
         OSReport("Horizon GX2 solid list replay skipped during present-deadline capture\n");
      init_tv_terrain_wait_trial();
#ifdef HORIZON_GX2_CLEAR_FOG
      FILE *near_fog = app_fopen("gx2-near-fog.enable", "rb");
      if (near_fog) {
         fclose(near_fog);
         near_fog_requested = !mem1_tv_depth && !tv_terrain_wait_mode && !reverse_translucent_quads;
      }
#endif
      FILE *cells = app_fopen("gx2-atlas-cells.enable", "rb");
      atlas_cell_vertices = cells != NULL;
      if (cells) fclose(cells);
      FILE *frustum = app_fopen("gx2-prepared-solid-frustum.enable", "rb");
      prepared_solid_frustum = frustum != NULL;
      if (frustum) fclose(frustum);
      init_centered_light();
      init_compact_half();
      FILE *pump = app_fopen("gx2-server-pump-profile.enable", "rb");
      server_pump_requested = pump != NULL;
      if (pump) {
         fclose(pump);
         OSReport("Horizon Cafe server pump capture requested\n");
      }
      FILE *schedule = app_fopen("gx2-worker-schedule.enable", "rb");
      worker_schedule_requested = schedule != NULL;
      if (schedule) {
         fclose(schedule);
         OSReport("Horizon Cafe worker schedule samples requested\n");
      }
   }
   if (gpu_cycle_probe) {
      FILE *passes = app_fopen("gx2-gpu-pass-profile.enable", "rb");
      if (passes) {
         gpu_pass_enabled = true;
         fclose(passes);
      }
   }
   process_history.epoch = (uint64_t)OSGetSystemTime();
   atomic_store_explicit(&enabled, true, memory_order_release);
   OSReport("Horizon GX2 capture enabled, clock_hz=%u\n", OSTimerClockSpeed);
   if (legacy_terrain_attributes) OSReport("Horizon GX2 capture terrain attributes: legacy\n");
   if (gpu_cycle_probe) OSReport("Horizon GX2 capture GPU cycle probe enabled\n");
   if (legacy_terrain_uniforms) OSReport("Horizon GX2 capture terrain uniforms: legacy\n");
   if (profile_terrain_animation) OSReport("Horizon GX2 capture terrain animation split enabled\n");
   if (guarded_shared_hud) OSReport("Horizon GX2 deferred flip with guarded shared HUD requested\n");
#ifdef HORIZON_GX2_HUD_VIEW_LANES
   if (hud_view_lanes) OSReport("Horizon GX2 independent HUD upload trial requested\n");
#endif
   if (shared_model_uploads) OSReport("Horizon GX2 shared model uploads enabled\n");
   if (skip_terrain_waits) OSReport("Horizon GX2 frame-boundary terrain retirement requested\n");
   if (solid_back_culling) OSReport("Horizon GX2 solid terrain back-face culling trial enabled\n");
   if (solid_draw_plan) OSReport("Horizon GX2 solid draw plan trial enabled\n");
   if (solid_axis_ranges) OSReport("Horizon GX2 solid terrain axis ranges trial enabled\n");
   if (opaque_terrain_shader) OSReport("Horizon GX2 opaque terrain shader trial requested\n");
   if (frame_laps_mode) OSReport("Horizon Cafe frame-thread wall lap capture enabled\n");
   OSReport("Horizon GX2 hosted HUD submission: %s\n", shared_hud_upload ? "shared" : "direct");
   if (hud_patch_mode) OSReport("Horizon GX2 HUD patch profile mode=%u\n", hud_patch_mode);
   horizon_worker_schedule_pin_role(HORIZON_SCHEDULE_ROLE_MAIN);
   FILE *worker_marker = app_fopen("gx2-worker-profile.enable", "rb");
   if (worker_marker) {
      fclose(worker_marker);
      worker_marker_enabled = true;
      OSReport("Horizon GX2 gameplay worker spans enabled\n");
   }
}

bool horizon_gx2_profile_process_history(void)
{
   return history == &process_history;
}

bool horizon_gx2_profile_legacy_pacing(void)
{
   return legacy_pacing;
}

bool horizon_gx2_profile_legacy_terrain_bindings(void)
{
   return legacy_terrain_bindings;
}

bool horizon_gx2_profile_legacy_terrain_attributes(void)
{
   return legacy_terrain_attributes;
}

bool horizon_gx2_profile_legacy_terrain_uniforms(void)
{
   return legacy_terrain_uniforms;
}

#ifdef HORIZON_GX2_HUD_VIEW_LANES
bool horizon_gx2_profile_view_hud(void)
{
   return hud_view_lanes;
}
#endif

#ifdef HORIZON_GX2_SCREEN_OVERLAYS
bool horizon_gx2_profile_screen_overlays(void)
{
   // The ordinary foreground may query between frame records during resize.
   // An isolated benchmark always keeps its selected stock overlay behavior.
   return history == &process_history && screen_overlays && tv_terrain_wait_mode == 0;
}
#endif

bool horizon_gx2_profile_shared_hud_upload(void)
{
   return shared_hud_upload;
}

bool horizon_gx2_profile_guarded_shared_hud(void)
{
   return guarded_shared_hud;
}

uint32_t horizon_gx2_profile_hud_patch_mode(void)
{
   return hud_patch_mode;
}

bool horizon_gx2_profile_shared_model_uploads(void)
{
   return shared_model_uploads;
}

bool horizon_gx2_profile_skip_scaled_output_clear(void)
{
   return skip_scaled_output_clear;
}

bool horizon_gx2_profile_defer_flip(void)
{
   return defer_flip;
}

bool horizon_gx2_profile_grouped_present(bool screenshot)
{
   if (!marker_enabled || marker_mode != '4' ||
       (marker_variant != EOF && marker_variant != '\r' && marker_variant != '\n') ||
       history != &process_history || !recording || current.phase != PLAYING_PHASE)
      return false;
   static bool checked, requested;
   if (!checked) {
      checked = true;
      FILE *file = app_fopen("gx2-grouped-present.enable", "rb");
      if (file) {
         fclose(file);
         file = app_fopen("gx2-profile.enable", "rb");
         if (file) {
            const int mode = fgetc(file), next = fgetc(file);
            requested = mode == '4' && (next == EOF ||
               (next == '\n' && fgetc(file) == EOF) ||
               (next == '\r' && fgetc(file) == '\n' && fgetc(file) == EOF));
            requested = requested && !ferror(file);
            fclose(file);
         }
      }
      if (requested) {
         OSReport("Horizon GX2 grouped pair trial requested\n");
         file = app_fopen("gx2-grouped-retirement.enable", "rb");
         if (file) {
            grouped_retirement_enabled = true;
            fclose(file);
         }
         file = app_fopen("gx2-grouped-early-flush.enable", "rb");
         if (file) {
            grouped_early_flush_enabled = true;
            fclose(file);
         } else {
            file = app_fopen("gx2-grouped-drc-prepass.enable", "rb");
            if (file) {
               grouped_drc_prepass_enabled = true;
               fclose(file);
            } else {
               file = app_fopen("gx2-grouped-drc-no-entry-drain.enable", "rb");
               if (file) {
                  grouped_drc_no_entry_drain_enabled = true;
                  fclose(file);
               }
            }
         }
      }
   }

   static bool reported_screenshot;
   if (requested && screenshot && !reported_screenshot) {
      reported_screenshot = true;
      OSReport("Horizon GX2 grouped pair used stock screenshot ordering\n");
   }
   return requested && !screenshot;
}

bool horizon_gx2_profile_grouped_early_flush(void)
{
   return grouped_early_flush_enabled && history == &process_history && recording &&
          current.phase == PLAYING_PHASE;
}

bool horizon_gx2_profile_grouped_drc_prepass(void)
{
   return grouped_drc_prepass_enabled && history == &process_history && recording &&
          current.phase == PLAYING_PHASE;
}

bool horizon_gx2_profile_grouped_drc_no_entry_drain(void)
{
   return grouped_drc_no_entry_drain_enabled && history == &process_history && recording &&
          current.phase == PLAYING_PHASE;
}

HorizonGx2GroupedRetirement *horizon_gx2_profile_grouped_retirement_sample(void)
{
   if (!grouped_retirement_enabled || history != &process_history || !recording ||
       current.phase != PLAYING_PHASE || history->total % GROUPED_RETIREMENT_PERIOD != 0 ||
       grouped_retirement_count >= GROUPED_RETIREMENT_CAPACITY)
      return NULL;
   HorizonGx2GroupedRetirement *sample = &grouped_retirement[grouped_retirement_count++];
   *sample = (HorizonGx2GroupedRetirement){
      .sequence = history->total,
      .start_ticks = started - history->epoch,
   };
   return sample;
}

static const char *grouped_retirement_class(const HorizonGx2GroupedRetirement *sample)
{
   if (!sample->draw_done) return "invalid-draw-done";
   if (sample->before_flush <= 0 || sample->submitted <= sample->before_flush)
      return "invalid-flush-token";
   if (sample->retired_after_flush < 0 || sample->retired_after_flush > sample->submitted ||
       sample->submitted_after_draw_done < sample->submitted ||
       sample->retired_after_draw_done < sample->retired_after_flush ||
       sample->retired_after_draw_done != sample->submitted_after_draw_done)
      return "invalid-retirement";
   if (!sample->accepted) return "invalid-pair-rejected";
   return sample->retired_after_flush < sample->submitted ? "pending-after-flush" : "retired-after-flush";
}

static void report_grouped_retirement(void)
{
   if (history != &process_history) return;
   for (uint32_t i = 0; i < grouped_retirement_count; ++i) {
      const HorizonGx2GroupedRetirement *sample = &grouped_retirement[i];
      // Match the existing serial convention for 64-bit fields.
      char line[384];
      snprintf(line, sizeof(line),
               "Horizon GX2 grouped queue retirement seq=%u start_ticks=%llu class=%s "
               "before_flush=%lld submitted=%lld retired_at_flush=%lld "
               "submitted_after_draw_done=%lld retired_after_draw_done=%lld "
               "draw_done=%u paired_accept=%u\n",
               sample->sequence, (unsigned long long)sample->start_ticks,
               grouped_retirement_class(sample), (long long)sample->before_flush,
               (long long)sample->submitted, (long long)sample->retired_after_flush,
               (long long)sample->submitted_after_draw_done, (long long)sample->retired_after_draw_done,
               (unsigned)sample->draw_done, (unsigned)sample->accepted);
      OSReport("%s", line);
   }
   grouped_retirement_count = 0;
}

bool horizon_gx2_profile_skip_terrain_waits(void)
{
   if (!skip_terrain_waits) return false;
   // WHB calls GX2DrawDone but does not expose its success status.
   const OSTime submitted = GX2GetLastSubmittedTimeStamp();
   if (submitted > 0 && GX2GetRetiredTimeStamp() >= submitted) return true;
   static bool reported_unverified_retirement;
   if (!reported_unverified_retirement) {
      reported_unverified_retirement = true;
      OSReport("Horizon GX2 frame-boundary terrain retirement unverified; using per-output waits\n");
   }
   return false;
}

bool horizon_gx2_profile_solid_back_culling(void)
{
   return solid_back_culling;
}

bool horizon_gx2_profile_solid_draw_plan(void)
{
   return solid_draw_plan;
}

bool horizon_gx2_profile_solid_axis_ranges(void)
{
   return solid_axis_ranges;
}

bool horizon_gx2_profile_atlas_cells(void)
{
#ifdef HORIZON_GX2_CLEAR_FOG
   if (near_fog_requested) return false;
#endif
   return atlas_cell_vertices && !mem1_tv_depth && history == &process_history;
}

bool horizon_gx2_profile_reverse_translucent_quads(void)
{
   return reverse_translucent_quads;
}

bool horizon_gx2_profile_opaque_terrain_shader(void)
{
   return opaque_terrain_shader;
}

bool horizon_gx2_profile_gpu_begin(void)
{
   history->gpu_sample.status = GX2_GPU_NO_SAMPLE;
   gpu_pass_active = false;
   if (!gpu_cycle_probe || !recording || current.phase != PLAYING_PHASE) return false;
   gpu_before = GX2GetLastSubmittedTimeStamp();
   if (gpu_pass_enabled && history->total % GPU_PASS_SAMPLE_PERIOD == 0) {
      gpu_pass_masks[0] = gpu_pass_masks[1] = 0;
      gpu_pass_active = true;
   }
   return true;
}

void horizon_gx2_profile_gpu_marker(uint32_t target, bool end)
{
   GpuCycleSlot *slot = &gpu_slots[target][end];
   slot->value = UINT64_MAX;
   DCFlushRange(slot, sizeof(*slot));
   if (end) GX2SampleBottomGPUCycle(&slot->value);
   else GX2SampleTopGPUCycle(&slot->value);
}

bool horizon_gx2_profile_gpu_pass_active(void)
{
   return gpu_pass_active;
}

void horizon_gx2_profile_gpu_pass_boundary(uint32_t target, uint32_t boundary)
{
   if (!gpu_pass_active || target > 1 || boundary >= GPU_PASS_COUNT) return;
   uint32_t bit = 1u << boundary;
   if (gpu_pass_masks[target] & bit) return;
   gpu_pass_masks[target] |= bit;
   GpuCycleSlot *slot = &gpu_pass_slots[target][boundary];
   slot->value = UINT64_MAX;
   DCFlushRange(slot, sizeof(*slot));
   GX2SampleBottomGPUCycle(&slot->value);
}

static uint64_t gpu_slot_read(GpuCycleSlot *slot)
{
   DCInvalidateRange(slot, sizeof(*slot));
   return *(volatile uint64_t *)&slot->value;
}

static void gpu_reject(uint32_t status)
{
   history->gpu_sample.status = status;
   ++history->gpu_sample.rejected;
}

static bool gpu_report_passes(const HorizonGx2GpuSample *sample)
{
   uint64_t times[2][GPU_PASS_COUNT];
   for (unsigned target = 0; target < 2; ++target) {
      if (gpu_pass_masks[target] != (1u << GPU_PASS_COUNT) - 1) return false;
      uint64_t prior = sample->endpoints[target][0];
      const uint64_t end = sample->endpoints[target][1];
      for (unsigned boundary = 0; boundary < GPU_PASS_COUNT; ++boundary) {
         uint64_t value = gpu_slot_read(&gpu_pass_slots[target][boundary]);
         if (value == UINT64_MAX || value < prior || value > end) return false;
         times[target][boundary] = prior = value;
      }
   }
   for (unsigned target = 0; target < 2; ++target) {
      const uint64_t *t = times[target];
      OSReport("Horizon GX2 GPU passes seq=%u target=%u hz=27000000 cycles=%016llx/%016llx/%016llx/%016llx/%016llx/%016llx/%016llx/%016llx/%016llx\n",
               sample->sequence, target, (unsigned long long)sample->endpoints[target][0],
               (unsigned long long)t[0], (unsigned long long)t[1], (unsigned long long)t[2],
               (unsigned long long)t[3], (unsigned long long)t[4], (unsigned long long)t[5],
               (unsigned long long)t[6], (unsigned long long)sample->endpoints[target][1]);
   }
   return true;
}

void horizon_gx2_profile_gpu_finish(uint32_t outputs)
{
   const bool report_passes = gpu_pass_active;
   gpu_pass_active = false;
   // WHB has already flushed and called GX2DrawDone for the presented frame.
   const OSTime submitted = GX2GetLastSubmittedTimeStamp();
   const OSTime retired = GX2GetRetiredTimeStamp();
   history->gpu_sample.sequence = history->total;
   history->gpu_sample.submitted = submitted;
   history->gpu_sample.retired = retired;
   memset(history->gpu_sample.endpoints, 0, sizeof(history->gpu_sample.endpoints));
   if (submitted <= gpu_before || retired < submitted) {
      // Leave the static slots alone for the rest of this process.
      gpu_cycle_probe = false;
      gpu_cycle_rejected = true;
      gpu_reject(GX2_GPU_NOT_RETIRED);
      OSReport("Horizon GX2 GPU samples unavailable: submission not verified retired\n");
      return;
   }
   if (outputs != 3) {
      ++history->gpu_sample.unpaired;
      gpu_reject(GX2_GPU_UNPAIRED);
      return;
   }

   // Readback uses its own drain and copy between these markers.
   if (current.stages[SCREENSHOT_STAGE]) {
      gpu_reject(GX2_GPU_SCREENSHOT);
      return;
   }

   bool valid = true;
   for (unsigned target = 0; target < 2; ++target) {
      const uint64_t top = gpu_slot_read(&gpu_slots[target][0]);
      const uint64_t bottom = gpu_slot_read(&gpu_slots[target][1]);
      valid &= top != 0 && bottom != UINT64_MAX && bottom > top;
      history->gpu_sample.endpoints[target][0] = top;
      history->gpu_sample.endpoints[target][1] = bottom;
   }
   if (!valid) {
      gpu_cycle_probe = false;
      gpu_cycle_rejected = true;
      gpu_reject(GX2_GPU_INVALID_ENDPOINTS);
      OSReport("Horizon GX2 GPU samples unavailable: invalid GPU cycle pair\n");
      return;
   }
   history->gpu_sample.status = GX2_GPU_VALID;
   ++history->gpu_sample.valid;
   const bool pass_record = report_passes && gpu_report_passes(&history->gpu_sample);

   const OSTime now = OSGetSystemTime();
   if (now >= history->gpu_report_at)
      history->gpu_report_at = now + OSMillisecondsToTicks(2000);
   else if (!pass_record)
      return;
   const uint64_t (*endpoints)[2] = history->gpu_sample.endpoints;
   OSReport("Horizon GX2 GPU span source=gx2-top-bottom hz=27000000 seq=%u tv_ticks=%llu drc_ticks=%llu valid=%u unpaired=%u\n",
            history->total, (unsigned long long)(endpoints[0][1] - endpoints[0][0]),
            (unsigned long long)(endpoints[1][1] - endpoints[1][0]),
            history->gpu_sample.valid, history->gpu_sample.unpaired);
   OSReport("Horizon GX2 GPU endpoints seq=%u tv=%016llx/%016llx drc=%016llx/%016llx\n",
            history->total, (unsigned long long)endpoints[0][0], (unsigned long long)endpoints[0][1],
            (unsigned long long)endpoints[1][0], (unsigned long long)endpoints[1][1]);
}

bool horizon_gx2_profile_take_gpu_sample(HorizonGx2GpuSample *sample)
{
   if (history->gpu_sample.status == GX2_GPU_NO_SAMPLE) return false;
   *sample = history->gpu_sample;
   history->gpu_sample.status = GX2_GPU_NO_SAMPLE;
   return true;
}

bool horizon_gx2_profile_begin(uint32_t phase)
{
   if (!atomic_load_explicit(&enabled, memory_order_acquire)) return false;
   started = (uint64_t)OSGetSystemTime();
   current = (ProfileFrame){.phase = phase};
   if (profile_terrain_animation) animation_sample = (TerrainAnimationSample){0};
   recording = true;
   if (deadline_enabled) {
      deadline_current = NULL;
      if (history == &process_history) deadline_begin();
      else deadline_follow = NULL;
   }
   return true;
}

/* Guest serial traces identify the same row finish() will commit. */
bool horizon_gx2_profile_playing_sequence(uint32_t *sequence)
{
   if (!recording || current.phase != PLAYING_PHASE) return false;
   *sequence = history->total;
   return true;
}

bool horizon_gx2_profile_frame_laps_mode(void)
{
   return frame_laps_mode && history == &process_history;
}

bool horizon_gx2_profile_frame_laps_key(uint32_t *sequence, uint64_t *start_ticks)
{
   if (!horizon_gx2_profile_frame_laps_mode() ||
       !horizon_gx2_profile_playing_sequence(sequence) || *sequence % 120u != 0)
      return false;
   // finish() stores this same relative clock value in the HZP3 record.
   *start_ticks = started - history->epoch;
   return true;
}

/* Only the foreground host changes generations. A sampled server iteration
 * can read the active generation without touching host frame history. */
static void server_pump_set_active(bool active)
{
   if (!server_pump_requested) return;
   const uint32_t previous = atomic_load_explicit(&server_pump_generation, memory_order_relaxed);
   if (!active && previous)
      atomic_store_explicit(&server_pump_generation, 0, memory_order_release);
   else if (active && !previous && server_pump_next_generation != UINT32_MAX) {
      const uint32_t generation = ++server_pump_next_generation;
      if (generation == 1)
         OSReport("Horizon Cafe server pump admitted generation=1\n");
      atomic_store_explicit(&server_pump_generation, generation, memory_order_release);
   }
}

void horizon_gx2_profile_server_pump_scope(bool ordinary_focused)
{
   if (!server_pump_requested) return;
   server_pump_ordinary_focused = ordinary_focused;
   if (!ordinary_focused) server_pump_set_active(false);
}

uint32_t horizon_gx2_profile_server_pump_generation(void)
{
   return atomic_load_explicit(&server_pump_generation, memory_order_relaxed);
}

uint64_t horizon_gx2_profile_server_pump_clock(void)
{
   return (uint64_t)OSGetSystemTime();
}

void horizon_gx2_profile_server_pump_report(uint32_t generation, uint32_t samples,
                                            const uint64_t ticks[6])
{
   if (!generation || !samples ||
       generation != atomic_load_explicit(&server_pump_generation, memory_order_acquire)) return;
   /* The process epoch is initialized before the first enabled generation
    * and remains immutable across hosted sessions. */
   const uint64_t epoch = process_history.epoch;
   if (ticks[0] < epoch || ticks[1] < ticks[0]) return;
   OSReport("Horizon Cafe server pump wall generation=%u samples=%u clock_hz=%u first_ticks=%llu last_ticks=%llu wait_ticks=%llu update_ticks=%llu wait_max_ticks=%llu update_max_ticks=%llu\n",
            generation, samples, OSTimerClockSpeed, (unsigned long long)(ticks[0] - epoch),
            (unsigned long long)(ticks[1] - epoch), (unsigned long long)ticks[2],
            (unsigned long long)ticks[3], (unsigned long long)ticks[4], (unsigned long long)ticks[5]);
}

/* The host owns phase changes. Keep the marker gate open between gameplay
 * loops so worker jobs need no dependency on the frame's recording state. */
static void update_worker_capture_phase(uint32_t phase)
{
   server_pump_set_active(server_pump_ordinary_focused && history == &process_history &&
                          phase == PLAYING_PHASE);
   if (worker_schedule_requested || horizon_worker_schedule_observe_enabled())
      horizon_worker_schedule_enable(history == &process_history &&
                                     (phase == PLAYING_PHASE || phase == CLOSING_PHASE));
   const bool active = worker_marker_enabled && phase == PLAYING_PHASE;
   if (active == worker_playing) return;
   worker_playing = active;
   atomic_store_explicit(&worker_capture_active, active, memory_order_relaxed);
}

void horizon_gx2_profile_phase(uint32_t phase)
{
   if (!recording) return;
   current.phase = phase;
   update_worker_capture_phase(phase);
}

uint64_t horizon_gx2_profile_stamp(void)
{
   return atomic_load_explicit(&enabled, memory_order_relaxed)
      ? (uint64_t)OSGetSystemTime() : 0;
}

uint64_t horizon_gx2_profile_worker_stamp(void)
{
   return atomic_load_explicit(&worker_capture_active, memory_order_relaxed)
      ? (uint64_t)OSGetSystemTime() : 0;
}

/* A render span is host-thread-only. Worker spans use the separate atomics. */
void horizon_gx2_profile_end(uint32_t stage, uint64_t begin)
{
   if (!begin || !recording || stage >= STAGES + EXTRA_STAGES + WORLD_STAGES) return;
   uint32_t *value;
   if (stage < STAGES)
      value = &current.stages[stage];
   else if (stage < STAGES + EXTRA_STAGES)
      value = &current.extra_stages[stage - STAGES];
   else
      value = &current.world_stages[stage - STAGES - EXTRA_STAGES];
   uint32_t cost = ticks(begin, (uint64_t)OSGetSystemTime());
   uint32_t sum = *value + cost;
   *value = sum < cost ? UINT32_MAX : sum;
}

void horizon_gx2_profile_worker_end(uint32_t worker, uint64_t begin)
{
   if (!begin || worker >= WORKERS) return;
   uint32_t cost = ticks(begin, (uint64_t)OSGetSystemTime());
   atomic_fetch_add_explicit(&workers[worker][0], 1, memory_order_relaxed);
   atomic_fetch_add_explicit(&workers[worker][1], cost, memory_order_relaxed);
}

void horizon_gx2_profile_count(uint32_t counter, uint32_t value)
{
   if (!recording || counter >= COUNTERS + EXTRA_COUNTERS) return;
   uint32_t *record = counter < COUNTERS ? &current.counters[counter] :
      &current.extra_counters[counter - COUNTERS];
   uint32_t sum = *record + value;
   *record = sum < value ? UINT32_MAX : sum;
}

void horizon_gx2_profile_outputs(uint32_t mask, const uint32_t dimensions[4])
{
   if (!recording) return;
   uint32_t *extra = current.extra_counters;
   extra[TV_SUBMISSIONS] = (mask & 1) != 0;
   extra[DRC_SUBMISSIONS] = (mask & 2) != 0;
   memcpy(extra + TV_WIDTH, dimensions, sizeof(uint32_t) * 4);

   uint32_t swaps = 0, flips = 0;
   OSTime flip_time = 0, vsync = 0;
   GX2GetSwapStatus(&swaps, &flips, &flip_time, &vsync);
   if (deadline_current && mask == 3 &&
       !(deadline_current->mask & (1u << GX2_DEADLINE_FINISHED)))
      deadline_point(deadline_current, GX2_DEADLINE_FINISHED, swaps, flips, flip_time, vsync);
   if (history->previous_output.known) {
      extra[SWAP_DELTA] = swaps - history->previous_output.swaps;
      extra[FLIP_DELTA] = flips - history->previous_output.flips;
      if (extra[FLIP_DELTA] == 1 && mask == 3 && history->previous_output.mask == 3 &&
          history->previous_output.phase == current.phase &&
          history->previous_output.sequence + 1 == history->total &&
          !current.stages[SCREENSHOT_STAGE] && history->previous_output.flip_time > 0 &&
          flip_time > history->previous_output.flip_time) {
         extra[FLIP_INTERVAL_TICKS] = ticks(history->previous_output.flip_time, flip_time);
      }
   }
   history->previous_output.flip_time = flip_time;
   history->previous_output.swaps = swaps;
   history->previous_output.flips = flips;
   history->previous_output.phase = current.phase;
   history->previous_output.sequence = history->total;
   history->previous_output.mask = current.stages[SCREENSHOT_STAGE] ? 0 : mask;
   history->previous_output.known = true;
}

void horizon_gx2_profile_world(uint32_t requested, uint32_t effective,
                               const uint32_t dimensions[4], uint32_t surface_bytes)
{
   if (!recording) return;
   current.world_counters[0] = requested;
   current.world_counters[1] = effective;
   memcpy(current.world_counters + 2, dimensions, sizeof(uint32_t) * 4);
   current.world_counters[6] = surface_bytes;
}

void horizon_gx2_profile_sorted_index_bytes(uint32_t bytes)
{
   if (!recording) return;
   const uint32_t sum = current.world_counters[7] + bytes;
   current.world_counters[7] = sum < bytes ? UINT32_MAX : sum;
}

bool horizon_gx2_profile_terrain_animation_enabled(void)
{
   return profile_terrain_animation && recording && current.phase == PLAYING_PHASE;
}

void horizon_gx2_profile_terrain_animation(const uint64_t phases[3], uint32_t cells,
                                           uint32_t bytes, uint32_t stores)
{
   animation_sample = (TerrainAnimationSample){
      {phases[0], phases[1], phases[2]}, cells, bytes, stores
   };
}

static void report_animation_window(uint64_t now)
{
   if (current.phase != PLAYING_PHASE || current.stages[SCREENSHOT_STAGE] ||
       !current.extra_counters[TV_SUBMISSIONS] || !current.extra_counters[DRC_SUBMISSIONS] ||
       !current.extra_counters[TV_SECTIONS_DRAWN] || !current.extra_counters[DRC_SECTIONS_DRAWN]) {
      memset(&animation_window, 0, sizeof(animation_window));
      return;
   }
   if (!animation_window.pairs) {
      animation_window.begin = started;
      animation_window.first = current.sequence;
   }
   ++animation_window.pairs;
   animation_window.updates += animation_sample.cells != 0;
   TerrainAnimationSample *sum = &animation_window.sum;
   for (unsigned phase = 0; phase < 3; ++phase)
      sum->phases[phase] += animation_sample.phases[phase];
   sum->cells += animation_sample.cells;
   sum->bytes += animation_sample.bytes;
   sum->stores += animation_sample.stores;
   const uint64_t elapsed = now - animation_window.begin;
   if (elapsed < (uint64_t)OSMillisecondsToTicks(2000)) return;
   // Use libc to format the 64-bit counters before passing text to OSReport.
   char line[256];
   snprintf(line, sizeof(line),
            "Horizon GX2 terrain animation: first_seq=%u last_seq=%u wall_ticks=%llu hz=%u "
            "pairs=%u updates=%u cells=%u bytes=%u store_calls=%u\n",
            animation_window.first, current.sequence, (unsigned long long)elapsed,
            OSTimerClockSpeed, animation_window.pairs, animation_window.updates,
            sum->cells, sum->bytes, sum->stores);
   OSReport("%s", line);
   snprintf(line, sizeof(line),
            "Horizon GX2 terrain animation spans: last_seq=%u fill_ticks=%llu "
            "writeback_ticks=%llu invalidate_ticks=%llu\n", current.sequence,
            (unsigned long long)sum->phases[0], (unsigned long long)sum->phases[1],
            (unsigned long long)sum->phases[2]);
   OSReport("%s", line);
   memset(&animation_window, 0, sizeof(animation_window));
   // The serial write happened after the captured loop. Leave its delay out
   // of the next start-to-start and flip intervals as with file checkpoints.
   history->previous_phase = 0;
   history->previous_output.phase = 0;
}

void horizon_gx2_profile_finish(void)
{
   if (!recording) return;
   deadline_finish();
   client_tick_finish();
   const uint64_t now = (uint64_t)OSGetSystemTime(), offset = started - history->epoch;
   current.sequence = history->total;
   current.start_hi = (uint32_t)(offset >> 32);
   current.start_lo = (uint32_t)offset;
   current.loop_ticks = ticks(started, now);
   if (history->total && current.phase == history->previous_phase)
      current.pacing_ticks = ticks(history->previous, started);
   history->previous = started;
   history->previous_phase = current.phase;
   for (uint32_t i = 0; i < WORKERS; ++i)
      for (uint32_t j = 0; j < 2; ++j)
         current.workers[i][j] = atomic_load_explicit(&workers[i][j], memory_order_relaxed)
                                - history->worker_base[i][j];
   history->ring[history->total++ % CAPACITY] = current;
   update_worker_capture_phase(current.phase);
   recording = false;
   if (profile_terrain_animation) report_animation_window(now);

   // One bounded checkpoint per phase survives a forced emulator stop.
   // Skip the next start-to-start interval so the export I/O is excluded.
   if (history == &process_history && current.phase < 8 &&
       current.counters[GX2_PROFILE_PRESENTED] &&
       ++history->phase_frames[current.phase] == (current.phase == PLAYING_PHASE ? 30u : 300u)) {
      char path[320], temporary[320];
      snprintf(path, sizeof(path), "%s/gx2-profile-phase-%u.hzp", horizon_wiiu_app_root(), current.phase);
      snprintf(temporary, sizeof(temporary), "%s/gx2-profile-phase-%u.tmp", horizon_wiiu_app_root(), current.phase);
      flush_to(path, temporary);
      history->previous_phase = 0;
      history->previous_output.phase = 0;
   }
}

static ProfileHeader header(void)
{
   return (ProfileHeader){0x485A5033, 3, OSTimerClockSpeed, sizeof(ProfileFrame),
                          CAPACITY, history->total < CAPACITY ? history->total : CAPACITY, history->total};
}

/* Calling thread must own the renderer. Copy the newest records in order.
 * Every slot consists of big-endian u32 values on Cafe. */
uint32_t horizon_gx2_profile_snapshot(void *out, uint32_t bytes)
{
   if (!out || bytes < sizeof(ProfileHeader) ||
       !atomic_load_explicit(&enabled, memory_order_acquire)) return 0;
   ProfileHeader info = header();
   uint32_t space = (bytes - sizeof(info)) / sizeof(ProfileFrame);
   if (info.count > space) info.count = space;
   uint8_t *dst = out;
   memcpy(dst, &info, sizeof(info));
   dst += sizeof(info);
   for (uint32_t i = history->total - info.count; i < history->total; ++i) {
      memcpy(dst, &history->ring[i % CAPACITY], sizeof(ProfileFrame));
      dst += sizeof(ProfileFrame);
   }
   return (uint32_t)(dst - (uint8_t *)out);
}

static bool flush_capture_volume(void)
{
   const FSAClientHandle client = FSAAddClient(NULL);
   if (client < 0) {
      OSReport("Horizon GX2 capture volume client failed: status=%d\n", client);
      return false;
   }
   const int flushed = FSAFlushVolume(client, PROFILE_VOLUME);
   const int closed = FSADelClient(client);
   if (flushed || closed) {
      OSReport("Horizon GX2 capture volume flush failed: status=%d close=%d\n", flushed, closed);
      return false;
   }
   return true;
}

static bool publish_capture(const char *path, const char *temporary)
{
   struct stat info;
   bool live = stat(path, &info) == 0;
   if (!live && errno != ENOENT) {
      OSReport("Horizon GX2 capture target stat failed: errno=%d path=%s\n", errno, path);
      return false;
   }
   if (live && !S_ISREG(info.st_mode)) {
      OSReport("Horizon GX2 capture target is not a file: path=%s\n", path);
      return false;
   }
   char previous[FS_MAX_PATH];
   const int length = snprintf(previous, sizeof(previous), "%s.previous", path);
   if (length < 0 || (size_t)length >= sizeof(previous)) return false;

   // Cafe rename requires a vacant destination. Keep the previous complete
   // capture until the new capture is durable, including across a failed move.
   if (live) {
      if ((unlink(previous) != 0 && errno != ENOENT) || rename(path, previous) != 0) {
         OSReport("Horizon GX2 capture backup failed: errno=%d path=%s\n", errno, path);
         return false;
      }
      if (!flush_capture_volume()) {
         if (rename(previous, path) != 0)
            OSReport("Horizon GX2 capture restore failed: errno=%d path=%s\n", errno, previous);
         return false;
      }
   }
   if (rename(temporary, path) != 0) {
      OSReport("Horizon GX2 capture publish failed: errno=%d path=%s\n", errno, path);
      if (live && rename(previous, path) != 0)
         OSReport("Horizon GX2 capture restore failed: errno=%d path=%s\n", errno, previous);
      return false;
   }
   return flush_capture_volume();
}

static bool flush_to(const char *path, const char *temporary)
{
   if (!atomic_load_explicit(&enabled, memory_order_acquire) || !history->total) return false;
   recording = false;
   const ProfileHeader info = header();
   const uint32_t first = (history->total - info.count) % CAPACITY;
   const uint32_t tail = info.count < CAPACITY - first ? info.count : CAPACITY - first;
   FILE *file = fopen(temporary, "wb");
   if (!file) {
      OSReport("Horizon GX2 capture open failed: errno=%d path=%s\n", errno, temporary);
      return false;
   }
   const bool written = fwrite(&info, sizeof(info), 1, file) == 1 &&
      fwrite(&history->ring[first], sizeof(ProfileFrame), tail, file) == tail &&
      fwrite(history->ring, sizeof(ProfileFrame), info.count - tail, file) == info.count - tail;
   const bool closed = fclose(file) == 0;
   if (!written || !closed) {
      OSReport("Horizon GX2 capture stage write failed: errno=%d path=%s\n", errno, temporary);
      return false;
   }
   if (!flush_capture_volume() || !publish_capture(path, temporary)) return false;
   OSReport("Horizon GX2 capture complete: frames=%u total=%u path=%s\n", info.count, history->total, path);
   return true;
}

void horizon_gx2_profile_checkpoint_session(void)
{
   horizon_gx2_profile_server_pump_scope(false);
   if (worker_schedule_requested || horizon_worker_schedule_observe_enabled()) {
      horizon_worker_schedule_enable(false);
      if (history == &process_history) horizon_worker_schedule_report();
   }
   const uint32_t presents = history->phase_frames[PLAYING_PHASE];
   if (grouped_retirement_count != 0) report_grouped_retirement();
   if (history == &process_history && deadline_count != 0) report_deadlines();
   if (history == &process_history && client_tick_count != 0) report_client_tick_laps();
   if (history == &process_history && solid_replay_count != 0) report_solid_replay();
   if (presents == history->session_presents) return;
   history->session_presents = presents;
   char sess_path[320], sess_tmp[320];
   app_path(sess_path, sizeof(sess_path), "gx2-profile-session.hzp");
   app_path(sess_tmp, sizeof(sess_tmp), "gx2-profile-session.tmp");
   flush_to(sess_path, sess_tmp);
   history->previous_phase = 0;
   history->previous_output.phase = 0;
}

void horizon_gx2_profile_flush(void)
{
   char cap_path[320], cap_tmp[320];
   app_path(cap_path, sizeof(cap_path), "gx2-profile.hzp");
   app_path(cap_tmp, sizeof(cap_tmp), "gx2-profile.hzp.tmp");
   flush_to(cap_path, cap_tmp);
}

/* The hosted foreground owns history. Worker activities touch only the atomic
 * process totals; each history records them relative to its own baseline.
 * The numeric mode values match BenchmarkProfile in the Night launcher. */
bool horizon_gx2_profile_begin_trial(uint32_t mode)
{
   if (history != &process_history || recording || mode > 2) return false;
   ProfileHistory *trial = calloc(1, sizeof(*trial));
   if (!trial) return false;
   for (uint32_t i = 0; i < WORKERS; ++i)
      for (uint32_t j = 0; j < 2; ++j)
         trial->worker_base[i][j] = atomic_load_explicit(&workers[i][j], memory_order_relaxed);
   trial->epoch = (uint64_t)OSGetSystemTime();
   if (worker_schedule_requested || horizon_worker_schedule_observe_enabled()) horizon_worker_schedule_enable(false);
   server_pump_set_active(false);
   history = trial;
   select_mode('4', mode == 1 ? 'q' : mode == 2 ? 'r' : EOF);
   atomic_store_explicit(&enabled, true, memory_order_release);
   const char *name = mode == 1 ? "4q" : mode == 2 ? "4r" : "4";
   OSReport("Horizon GX2 benchmark capture begin: mode=%s clock_hz=%u gpu_cycles=%u\n",
            name, OSTimerClockSpeed, (unsigned)gpu_cycle_probe);
   return true;
}

bool horizon_gx2_profile_end_trial(const char *path)
{
   if (history == &process_history) return false;
   char temporary[FS_MAX_PATH];
   bool saved = path == NULL && !recording;
   if (path && !recording) {
      const int length = snprintf(temporary, sizeof(temporary), "%s.tmp", path);
      struct stat existing;
      if (length >= 0 && (size_t)length < sizeof(temporary) &&
          stat(path, &existing) != 0 && errno == ENOENT) {
         saved = flush_to(path, temporary);
      }
   }
   for (uint32_t i = 0; i < WORKERS; ++i)
      for (uint32_t j = 0; j < 2; ++j)
         process_history.worker_base[i][j] +=
            atomic_load_explicit(&workers[i][j], memory_order_relaxed) - history->worker_base[i][j];
   free(history);
   history = &process_history;
   recording = false;
   // Exclude trial time and swaps from the resumed Night capture.
   history->previous_phase = 0;
   history->previous_output = (ProfileOutput){0};
   memset(&animation_window, 0, sizeof(animation_window));
   select_mode(marker_mode, marker_variant);
   atomic_store_explicit(&enabled, marker_enabled, memory_order_release);
   OSReport("Horizon GX2 benchmark capture end: saved=%u marker_enabled=%u\n",
            (unsigned)(saved && path != NULL), (unsigned)marker_enabled);
   return saved;
}
