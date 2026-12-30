/* Lightweight stubs and CafeOS AX audio lifecycle for standalone Night. */
#include <coreinit/core.h>
#include <coreinit/debug.h>
#include <coreinit/thread.h>
#include <proc_ui/procui.h>
#include <sndcore2/core.h>
#include <stdbool.h>
#include <stdint.h>

static bool s_night_ax_claimed = false;
static bool s_night_owns_ax = false;
static volatile uint32_t s_night_seen_cores = 0;
static volatile uint32_t s_night_worker_rr = 0;

uint32_t horizon_cafe_spread_worker_core(uint32_t slot) {
   uint32_t idx = (slot == 0xFFFFFFFFu)
      ? __atomic_fetch_add(&s_night_worker_rr, 1u, __ATOMIC_RELAXED)
      : slot;
   OSThread *cur = OSGetCurrentThread();
   if (cur) {
      uint32_t mask = (idx & 1u) == 0u ? OS_THREAD_ATTRIB_AFFINITY_CPU0
                                       : OS_THREAD_ATTRIB_AFFINITY_CPU2;
      OSSetThreadAffinity(cur, mask);
      OSYieldThread();
   }
   uint32_t core = OSGetCoreId();
   uint32_t bit = 1u << (core & 7u);
   uint32_t prev = __atomic_fetch_or(&s_night_seen_cores, bit, __ATOMIC_ACQ_REL);
   if ((prev & bit) == 0u) {
      OSReport("Horizon Night 3-core active: core=%u slot=%u (seen_mask=0x%x)\n",
               (unsigned)core, (unsigned)idx, (unsigned)(prev | bit));
   }
   return core;
}

uint32_t horizon_cafe_pin_compile_worker(uint32_t worker_idx) {
   OSThread *cur = OSGetCurrentThread();
   if (cur) {
      uint32_t mask;
      int32_t prio = 16;
      switch (worker_idx % 3u) {
         case 0u:
            mask = OS_THREAD_ATTRIB_AFFINITY_CPU0;
            break;
         case 1u:
            mask = OS_THREAD_ATTRIB_AFFINITY_CPU2;
            break;
         default:
            /* Core 1 runs the 60 FPS GX2 UI at priority 16; pin worker 2 to
             * Core 1 at lower priority 20 so UI VSync always preempts cleanly. */
            mask = OS_THREAD_ATTRIB_AFFINITY_CPU1;
            prio = 20;
            break;
      }
      OSSetThreadAffinity(cur, mask);
      OSSetThreadPriority(cur, prio);
      OSYieldThread();
   }
   uint32_t core = OSGetCoreId();
   uint32_t bit = 1u << (core & 7u);
   uint32_t prev = __atomic_fetch_or(&s_night_seen_cores, bit, __ATOMIC_ACQ_REL);
   if ((prev & bit) == 0u) {
      OSReport("Horizon Night 3-core compile worker: core=%u idx=%u (seen_mask=0x%x)\n",
               (unsigned)core, (unsigned)worker_idx, (unsigned)(prev | bit));
   }
   return core;
}

void horizon_wiiu_audio_claim(void) {
   uint32_t main_core = OSGetCoreId();
   uint32_t main_bit = 1u << (main_core & 7u);
   uint32_t prev = __atomic_fetch_or(&s_night_seen_cores, main_bit, __ATOMIC_ACQ_REL);
   if ((prev & main_bit) == 0u) {
      OSReport("Horizon Night 3-core active: core=%u role=main-gx2 (seen_mask=0x%x)\n",
               (unsigned)main_core, (unsigned)(prev | main_bit));
   }
   s_night_ax_claimed = true;
   if (!AXIsInit()) {
      AXInit();
      s_night_owns_ax = AXIsInit();
      OSReport("Horizon Night: AXInit() claimed to stop CafeOS boot transition audio (owns=%u)\n",
               (unsigned)s_night_owns_ax);
   } else {
      OSReport("Horizon Night: AX already initialized\n");
   }
}

void horizon_wiiu_audio_shutdown(void) {
   if (s_night_owns_ax && AXIsInit()) {
      AXQuit();
      s_night_owns_ax = false;
      OSReport("Horizon Night: AXQuit() released cleanly\n");
   }
}

#include "hud.h"

static uint32_t night_procui_release_before_whb(void *context) {
   (void)context;
   horizon_wiiu_audio_shutdown();
   return 0;
}

static uint32_t night_procui_release_after_whb(void *context) {
   (void)context;
   horizon_gx2_hud_set_gx2_active(0);
   horizon_wiiu_audio_shutdown();
   return 0;
}

static uint32_t night_procui_acquire(void *context) {
   (void)context;
   horizon_gx2_hud_set_gx2_active(1);
   if (s_night_ax_claimed && !AXIsInit()) {
      AXInit();
      s_night_owns_ax = AXIsInit();
      OSReport("Horizon Night: AXInit() re-acquired after foreground resume (owns=%u)\n",
               (unsigned)s_night_owns_ax);
   }
   return 0;
}

void horizon_loading_host_register_foreground_callbacks(void) {
   horizon_gx2_hud_set_gx2_active(1);
   /* Flanking WHBGfx's priority-100 release callback ensures audio shuts down
    * before foreground loss and GX2 is marked inactive before ProcUI exits. */
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, night_procui_release_before_whb, NULL, 150);
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, night_procui_release_after_whb, NULL, 50);
   ProcUIRegisterCallback(PROCUI_CALLBACK_ACQUIRE, night_procui_acquire, NULL, 50);
}

void horizon_loading_host_set_gx2_active(bool active) {
   horizon_gx2_hud_set_gx2_active(active ? 1 : 0);
}
void horizon_loading_host_drain_overlap(void) {}
void horizon_gx2_world_scale_foreground_released(void) {}

void horizon_gx2_profile_init(void) {}
void horizon_gx2_profile_flush(void) {}
void horizon_gx2_profile_begin(uint32_t lane) { (void)lane; }
uint64_t horizon_gx2_profile_stamp(void) { return 0; }
void horizon_gx2_profile_end(uint32_t stage, uint64_t stamp) {
   (void)stage;
   (void)stamp;
}
void horizon_gx2_profile_outputs(uint32_t mask, const uint32_t *dims) {
   (void)mask;
   (void)dims;
}
void horizon_gx2_profile_count(uint32_t counter, uint32_t value) {
   (void)counter;
   (void)value;
}
void horizon_gx2_profile_finish(void) {}

extern int32_t horizon_swkbd_request(const uint16_t *initial_text,
                                     int32_t max_utf16_units);
extern void horizon_swkbd_close(void);

int32_t horizon_swkbd_request_private(const uint16_t *initial_text,
                                      int32_t max_utf16_units) {
   return horizon_swkbd_request(initial_text, max_utf16_units);
}
void horizon_swkbd_shutdown(void) { horizon_swkbd_close(); }
