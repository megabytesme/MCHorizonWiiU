/* Lightweight stubs and CafeOS AX audio lifecycle for standalone Night. */
#include <coreinit/debug.h>
#include <proc_ui/procui.h>
#include <sndcore2/core.h>
#include <stdbool.h>
#include <stdint.h>

static bool s_night_ax_claimed = false;
static bool s_night_owns_ax = false;

void horizon_wiiu_audio_claim(void) {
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

static uint32_t night_procui_release(void *context) {
   (void)context;
   horizon_wiiu_audio_shutdown();
   return 0;
}

static uint32_t night_procui_acquire(void *context) {
   (void)context;
   if (s_night_ax_claimed && !AXIsInit()) {
      AXInit();
      s_night_owns_ax = AXIsInit();
      OSReport("Horizon Night: AXInit() re-acquired after foreground resume (owns=%u)\n",
               (unsigned)s_night_owns_ax);
   }
   return 0;
}

void horizon_loading_host_register_foreground_callbacks(void) {
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, night_procui_release, NULL, 100);
   ProcUIRegisterCallback(PROCUI_CALLBACK_ACQUIRE, night_procui_acquire, NULL, 100);
}

void horizon_loading_host_set_gx2_active(bool active) { (void)active; }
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
