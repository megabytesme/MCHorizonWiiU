/* Lightweight stubs for cafe_host.c hooks not needed by standalone Night. */
#include <stdbool.h>
#include <stdint.h>

void horizon_loading_host_register_foreground_callbacks(void) {}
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
void horizon_wiiu_audio_claim(void) {}
void horizon_wiiu_audio_shutdown(void) {}
