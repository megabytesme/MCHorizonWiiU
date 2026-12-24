#include "worker_schedule.h"

#include <coreinit/core.h>
#include <coreinit/debug.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <stdatomic.h>
#include <stdio.h>

enum {
   ROLES = 7,
   WORKERS = 4,
   SAMPLES = 4,
   WORK_STRIDE = 64,
   CORE_COUNT = 3,
   OBSERVE_REPORT_STRIDE = 8,
   MAX_OBSERVE_REPORTS = 4,
};
_Static_assert(ATOMIC_INT_LOCK_FREE == 2 && ATOMIC_BOOL_LOCK_FREE == 2,
               "worker observations require lock-free state");

#ifndef HORIZON_WORKER_OBSERVE_MARKER
extern const char *horizon_wiiu_app_root(void);
static int app_marker_exists(const char *name) {
   char path[320];
   snprintf(path, sizeof(path), "%s/%s", horizon_wiiu_app_root(), name);
   FILE *f = fopen(path, "rb");
   if (!f) return 0;
   fclose(f);
   return 1;
}
#endif

#ifndef HORIZON_CORE_PIN_MARKER
#endif

#ifndef HORIZON_WORKER_NICE_MARKER
#endif

enum { HORIZON_BACKGROUND_PRIORITY = 20 };

typedef struct {
   OSTime start, end;
   uint32_t start_core, end_core, affinity;
   int32_t base_priority;
   unsigned generation;
   atomic_bool complete;
} Sample;

typedef struct {
   atomic_uint visits;
   Sample samples[SAMPLES];
} Lane;

// Odd generations admit sampling. The foreground is the sole writer for
// explicit enable(); lazy marker init may also enable observation once.
static atomic_uint generation;
static atomic_int marker_init_state;
static atomic_bool observe_enabled;
static atomic_bool pin_enabled;
static atomic_bool nice_enabled;
static atomic_uint active_workers;
static atomic_uint max_active_workers;
static atomic_uint observe_completed;
static atomic_uint observe_reports_emitted;
static atomic_uint role_core_visits[ROLES][CORE_COUNT];
static atomic_uint role_migrations[ROLES];
static atomic_uint role_contention[ROLES];
static atomic_uint role_completed[ROLES];
static atomic_uint role_wall_us[ROLES];
static Lane lanes[ROLES][WORKERS];

static const char *const role_names[ROLES] = {
   "stream", "mesh", "integrated-tick", "proto-save", "region-write", "main", "chunk-decode"
};

static uint32_t target_affinity_for_role(uint32_t role)
{
   switch (role) {
      case HORIZON_SCHEDULE_ROLE_MAIN:
         // Main / GX2 render owns Core 1 (2 MiB L2 cache).
         return OS_THREAD_ATTRIB_AFFINITY_CPU1;
      case HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK:
         // horizon-server runs on Core 0.
         return OS_THREAD_ATTRIB_AFFINITY_CPU0;
      case HORIZON_SCHEDULE_ROLE_STREAM:
      case HORIZON_SCHEDULE_ROLE_MESH:
      case HORIZON_SCHEDULE_ROLE_PROTO_SAVE:
      case HORIZON_SCHEDULE_ROLE_REGION_WRITE:
      case HORIZON_SCHEDULE_ROLE_CHUNK_DECODE:
      default:
         // Job workers and chunk decoders share Cores 0 & 2, keeping Core 1
         // uncontended for Main/GX2 and preserving OS/audio/input headroom.
         return OS_THREAD_ATTRIB_AFFINITY_CPU0 | OS_THREAD_ATTRIB_AFFINITY_CPU2;
   }
}

static void ensure_markers_initialized(void)
{
   int state = atomic_load_explicit(&marker_init_state, memory_order_acquire);
   if (state == 2) return;
   int expected = 0;
   if (atomic_compare_exchange_strong_explicit(&marker_init_state, &expected, 1,
                                               memory_order_acq_rel, memory_order_acquire)) {
      const bool obs_on = app_marker_exists("gx2-worker-observe.enable") != 0;
      const bool pin_on = app_marker_exists("gx2-core-pin.disable") == 0;
      const bool nice_on = app_marker_exists("gx2-worker-nice.disable") == 0;
      atomic_store_explicit(&observe_enabled, obs_on, memory_order_relaxed);
      atomic_store_explicit(&pin_enabled, pin_on, memory_order_relaxed);
      atomic_store_explicit(&nice_enabled, nice_on, memory_order_relaxed);
      if (obs_on) {
         unsigned prev = atomic_load_explicit(&generation, memory_order_relaxed);
         if (!(prev & 1u) && prev < UINT32_MAX - 1u) {
            atomic_store_explicit(&generation, prev + 1u, memory_order_release);
         }
         OSReport("Horizon Cafe worker observation enabled\n");
      }
      if (pin_on) {
         OSReport("Horizon Cafe core pinning enabled: main=core1 server=core0 workers=cores0+2\n");
      }
      if (nice_on) {
         OSReport("Horizon Cafe worker priority guard enabled: background_min_priority=%d protected={main,integrated-tick,region-write} demoted={stream,mesh,proto-save,chunk-decode}\n",
                  HORIZON_BACKGROUND_PRIORITY);
      }
      atomic_store_explicit(&marker_init_state, 2, memory_order_release);
      return;
   }
   while (atomic_load_explicit(&marker_init_state, memory_order_acquire) != 2) {
      // Wait briefly for the first caller to finish marker initialization.
   }
}

static void apply_pin_if_enabled(uint32_t role)
{
   if (!atomic_load_explicit(&pin_enabled, memory_order_acquire)) return;
   if (role >= ROLES) return;
   OSThread *self = OSGetCurrentThread();
   if (!self) return;
   const uint32_t desired = target_affinity_for_role(role);
   if (OSGetThreadAffinity(self) != desired) {
      OSSetThreadAffinity(self, desired);
   }
}

bool horizon_worker_schedule_should_demote_role(uint32_t role)
{
   switch (role) {
      case HORIZON_SCHEDULE_ROLE_STREAM:
      case HORIZON_SCHEDULE_ROLE_MESH:
      case HORIZON_SCHEDULE_ROLE_PROTO_SAVE:
      case HORIZON_SCHEDULE_ROLE_CHUNK_DECODE:
         return true;
      case HORIZON_SCHEDULE_ROLE_MAIN:
      case HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK:
      case HORIZON_SCHEDULE_ROLE_REGION_WRITE:
      default:
         return false;
   }
}

static void apply_priority_if_enabled(uint32_t role)
{
   if (!atomic_load_explicit(&nice_enabled, memory_order_acquire)) return;
   if (!horizon_worker_schedule_should_demote_role(role)) return;
   OSThread *self = OSGetCurrentThread();
   if (!self) return;
   const int32_t current = OSGetThreadPriority(self);
   if (current >= 0 && current < HORIZON_BACKGROUND_PRIORITY) {
      OSSetThreadPriority(self, HORIZON_BACKGROUND_PRIORITY);
   }
}

bool horizon_worker_schedule_observe_enabled(void)
{
   ensure_markers_initialized();
   return atomic_load_explicit(&observe_enabled, memory_order_relaxed);
}

bool horizon_worker_schedule_nice_enabled(void)
{
   ensure_markers_initialized();
   return atomic_load_explicit(&nice_enabled, memory_order_relaxed);
}

void horizon_worker_schedule_pin_role(uint32_t role)
{
   ensure_markers_initialized();
   apply_pin_if_enabled(role);
   apply_priority_if_enabled(role);
}

void horizon_worker_schedule_enable(bool active)
{
   ensure_markers_initialized();
   if (!active && atomic_load_explicit(&observe_enabled, memory_order_relaxed)) return;
   const unsigned previous = atomic_load_explicit(&generation, memory_order_relaxed);
   if (active == ((previous & 1u) != 0)) return;
   // Stop sampling at the last even value rather than reusing an epoch.
   if (previous >= UINT32_MAX - 1u) return;
   atomic_store_explicit(&generation, previous + 1u, memory_order_release);
}

static void emit_observe_summary(void)
{
   const unsigned max_act = atomic_load_explicit(&max_active_workers, memory_order_relaxed);
   for (uint32_t role = 0; role < ROLES; ++role) {
      const unsigned count = atomic_load_explicit(&role_completed[role], memory_order_relaxed);
      if (!count) continue;
      const unsigned c0 = atomic_load_explicit(&role_core_visits[role][0], memory_order_relaxed);
      const unsigned c1 = atomic_load_explicit(&role_core_visits[role][1], memory_order_relaxed);
      const unsigned c2 = atomic_load_explicit(&role_core_visits[role][2], memory_order_relaxed);
      const unsigned mig = atomic_load_explicit(&role_migrations[role], memory_order_relaxed);
      const unsigned cont = atomic_load_explicit(&role_contention[role], memory_order_relaxed);
      const unsigned wall_us = atomic_load_explicit(&role_wall_us[role], memory_order_relaxed);
      OSReport("Horizon Cafe worker observe role=%s samples=%u cores=%u/%u/%u migrations=%u contention=%u max_active=%u wall_us=%u\n",
               role_names[role], count, c0, c1, c2, mig, cont, max_act, wall_us);
   }
}

uint32_t horizon_worker_schedule_begin(uint32_t role, uint32_t worker)
{
   ensure_markers_initialized();
   const unsigned active_generation = atomic_load_explicit(&generation, memory_order_acquire);
   const bool pin_on = atomic_load_explicit(&pin_enabled, memory_order_acquire);
   const bool nice_on = atomic_load_explicit(&nice_enabled, memory_order_acquire);
   if (!(active_generation & 1u) && !pin_on && !nice_on) return 0;
   if (role >= ROLES) return 0;

   apply_pin_if_enabled(role);
   apply_priority_if_enabled(role);
   if (!(active_generation & 1u) || worker >= WORKERS) return 0;

   const bool obs_on = atomic_load_explicit(&observe_enabled, memory_order_relaxed);
   if (obs_on) {
      const unsigned now_active = atomic_fetch_add_explicit(&active_workers, 1u, memory_order_relaxed) + 1u;
      unsigned prev_max = atomic_load_explicit(&max_active_workers, memory_order_relaxed);
      while (now_active > prev_max &&
             !atomic_compare_exchange_weak_explicit(&max_active_workers, &prev_max, now_active,
                                                    memory_order_relaxed, memory_order_relaxed)) {}
      if (now_active > CORE_COUNT) {
         atomic_fetch_add_explicit(&role_contention[role], 1u, memory_order_relaxed);
      }
   }

   // The two save roles are intermittent. Sample their first few batches.
   const uint32_t stride = role >= 3 ? 1 : WORK_STRIDE;
   Lane *lane = &lanes[role][worker];
   unsigned seen = atomic_load_explicit(&lane->visits, memory_order_relaxed);
   do {
      if (seen >= SAMPLES * stride) {
         if (obs_on) atomic_fetch_sub_explicit(&active_workers, 1u, memory_order_relaxed);
         return 0;
      }
   } while (!atomic_compare_exchange_weak_explicit(&lane->visits, &seen, seen + 1,
                                                  memory_order_relaxed, memory_order_relaxed));
   if (seen % stride != 0) {
      if (obs_on) atomic_fetch_sub_explicit(&active_workers, 1u, memory_order_relaxed);
      return 0;
   }

   OSThread *self = OSGetCurrentThread();
   if (!self) {
      if (obs_on) atomic_fetch_sub_explicit(&active_workers, 1u, memory_order_relaxed);
      return 0;
   }
   const uint32_t index = seen / stride;
   Sample *sample = &lane->samples[index];
   sample->generation = active_generation;
   sample->affinity = OSGetThreadAffinity(self);
   sample->base_priority = OSGetThreadPriority(self);
   sample->start_core = OSGetCoreId();
   sample->start = OSGetSystemTime();
   return 1 + (role * WORKERS + worker) * SAMPLES + index;
}

void horizon_worker_schedule_end(uint32_t ticket)
{
   if (!ticket || ticket > ROLES * WORKERS * SAMPLES) return;
   const uint32_t index = ticket - 1;
   const uint32_t lane = index / SAMPLES;
   const uint32_t role = lane / WORKERS;
   const uint32_t worker = lane % WORKERS;
   Sample *sample = &lanes[role][worker].samples[index % SAMPLES];
   const bool obs_on = atomic_load_explicit(&observe_enabled, memory_order_relaxed);
   if (obs_on) {
      atomic_fetch_sub_explicit(&active_workers, 1u, memory_order_relaxed);
   }
   if (atomic_load_explicit(&generation, memory_order_acquire) != sample->generation) return;
   sample->end = OSGetSystemTime();
   sample->end_core = OSGetCoreId();
   if (atomic_load_explicit(&generation, memory_order_acquire) != sample->generation) return;
   if (obs_on && sample->start_core < CORE_COUNT && sample->end_core < CORE_COUNT &&
       sample->end >= sample->start) {
      atomic_fetch_add_explicit(&role_core_visits[role][sample->start_core], 1u, memory_order_relaxed);
      if (sample->start_core != sample->end_core) {
         atomic_fetch_add_explicit(&role_migrations[role], 1u, memory_order_relaxed);
      }
      atomic_fetch_add_explicit(&role_completed[role], 1u, memory_order_relaxed);
      const uint32_t us = (uint32_t)OSTicksToMicroseconds(sample->end - sample->start);
      atomic_fetch_add_explicit(&role_wall_us[role], us, memory_order_relaxed);
      const unsigned total = atomic_fetch_add_explicit(&observe_completed, 1u, memory_order_relaxed) + 1u;
      if (total % OBSERVE_REPORT_STRIDE == 0) {
         const unsigned emitted = atomic_fetch_add_explicit(&observe_reports_emitted, 1u, memory_order_relaxed);
         if (emitted < MAX_OBSERVE_REPORTS) emit_observe_summary();
      }
   }
   atomic_store_explicit(&sample->complete, true, memory_order_release);
}

void horizon_worker_schedule_report(void)
{
   for (uint32_t role = 0; role < ROLES; ++role) {
      for (uint32_t worker = 0; worker < WORKERS; ++worker) {
         for (uint32_t index = 0; index < SAMPLES; ++index) {
            Sample *sample = &lanes[role][worker].samples[index];
            if (!atomic_exchange_explicit(&sample->complete, false, memory_order_acquire)) continue;
            if (sample->start_core >= CORE_COUNT || sample->end_core >= CORE_COUNT ||
                sample->start < 0 || sample->end < sample->start)
               continue;
            OSReport("Horizon Cafe worker schedule role=%s pool_index=%u sample=%u core_start=%u core_end=%u allowed_mask=%u base_priority=%d wall_ticks=%llu cpu_time=unavailable\n",
                     role_names[role], worker, index, sample->start_core, sample->end_core,
                     sample->affinity, sample->base_priority,
                     (unsigned long long)(sample->end - sample->start));
         }
      }
   }
   if (atomic_load_explicit(&observe_enabled, memory_order_relaxed)) {
      emit_observe_summary();
   }
}
