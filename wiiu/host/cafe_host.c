/* WUT owns GX2 display targets. Rust owns the launcher and session state. */
#include "hud.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <coreinit/debug.h>
#include <coreinit/foreground.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <coreinit/title.h>
#include <gx2/surface.h>
#include <padscore/kpad.h>
#include <padscore/wpad.h>
#include <proc_ui/procui.h>
#include <sysapp/launch.h>
#include <vpad/input.h>
#include <whb/gfx.h>
#include <whb/sdcard.h>
#ifdef HORIZON_WIIU_HOSTED
#include <nn/ac.h>
#include "gx2_profile.h"
#endif

enum { VIEW_WIDTH = 1280, VIEW_HEIGHT = 720, VPAD_CAPACITY = 16 };
typedef struct LauncherSample {
   uint32_t buttons, touch, x, y;
   float lx, ly, rx, ry;
} LauncherSample;
static HorizonGx2Hud *view;
static bool app_exiting;
static bool gx2_foreground_owned = true;
#ifdef HORIZON_WIIU_HOSTED
static bool game_focused;
static bool game_release_pending;
extern void horizon_wiiu_app_entropy_first(void);
extern void horizon_wiiu_init_app_root(const char *argv0);
extern const char *horizon_wiiu_app_root(void);
extern void horizon_wiiu_memory_init(void);
extern void horizon_wiiu_memory_report_display_surfaces(void);
extern int32_t horizon_swkbd_is_open(void);
extern int32_t horizon_swkbd_calc(const void *status);
extern int32_t horizon_swkbd_draw(uint32_t target);
extern void horizon_swkbd_shutdown(void);
extern void horizon_wiiu_audio_claim(void);
extern void horizon_wiiu_audio_shutdown(void);
extern void horizon_loading_host_register_foreground_callbacks(void);
extern void horizon_loading_host_set_gx2_active(bool active);
extern void horizon_loading_host_drain_overlap(void);
extern void horizon_gx2_world_scale_foreground_released(void);
#endif
#ifdef HORIZON_WIIU_UNIFIED_LAUNCHER
extern void horizon_wiiu_init_app_root(const char *argv0);
extern const char *horizon_wiiu_app_root(void);
void shell_destroy_view(void)
{
   horizon_gx2_hud_destroy(view);
   view = NULL;
}
#endif
extern const unsigned char _binary_pregame_gsh_start[];
extern int32_t horizon_pregame_run(void);

void shell_trace(const char *message)
{
   OSReport("Horizon pregame: %s\n", message);
}

void shell_measure(uint32_t tv, uint32_t drc, uint32_t atlas)
{
   OSReport("Horizon pregame metrics: tv_vertices=%u drc_vertices=%u atlas_bytes=%u cpu_quad_bytes=%u\n",
            tv, drc, atlas, (uint32_t)((tv + drc) * sizeof(HorizonHudVertex)));
}

static void saves_ready(void)
{
   OSSavesDone_ReadyToRelease();
}

int32_t shell_process(void)
{
   if (app_exiting)
      return 2;
   switch (ProcUIProcessMessages(TRUE)) {
      case PROCUI_STATUS_IN_FOREGROUND:
         gx2_foreground_owned = true;
         horizon_gx2_hud_set_gx2_active(1);
         return 1;
      case PROCUI_STATUS_EXITING:
         app_exiting = true;
         gx2_foreground_owned = false;
         horizon_gx2_hud_set_gx2_active(0);
         return 2;
      case PROCUI_STATUS_RELEASE_FOREGROUND:
         gx2_foreground_owned = false;
         horizon_gx2_hud_set_gx2_active(0);
         return 3;
      default:
         OSSleepTicks(OSMillisecondsToTicks(16));
         return 0;
   }
}

void shell_release(void)
{
   gx2_foreground_owned = false;
   horizon_gx2_hud_set_gx2_active(0);
   ProcUIDrawDoneRelease();
}

void shell_sleep_ms(uint32_t ms)
{
   OSSleepTicks(OSMillisecondsToTicks(ms));
}

static void finish_system_close(void)
{
   // Let an existing foreground transition finish before requesting a new
   // title. An OS-triggered exit already has a successor.
   int32_t status = shell_process();
   while (status != 1 && status != 2) {
      if (status == 3) {
         shell_trace("menu.release");
         shell_release();
      }
      status = shell_process();
   }
   if (status == 2) {
      shell_trace("menu.os_exit");
      return;
   }

   // Cemu's raw RPX launcher assigns a placeholder title with an all-ones
   // upper word. It has no installed title lifecycle to return to.
   if ((OSGetTitleID() >> 32) == UINT32_MAX) {
      shell_trace("menu.placeholder_title");
      return;
   }
   shell_trace("menu.requested");
   SYSLaunchMenu();

   // WHB's registered callbacks release its display surfaces when ProcUI
   // advances past RELEASE_FOREGROUND. Continue the system message pump
   // until it permits this application to finish.
   while (status != 2) {
      if (status == 3) {
         shell_trace("menu.release");
         shell_release();
      } else if (status == 1) {
         OSSleepTicks(OSMillisecondsToTicks(16));
      }
      status = shell_process();
   }
   shell_trace("menu.os_exit");
}

#ifdef HORIZON_WIIU_HOSTED
/* Cafe network bridge used by the existing authenticated LAN service. */
int32_t horizon_wiiu_assigned_ipv4(uint32_t *out)
{
   return NNResult_IsSuccess(ACGetAssignedAddress(out)) ? 0 : -1;
}

/* Both front ends use this one application pump, on the same thread. */
int32_t horizon_wiiu_app_is_running(void)
{
   const int32_t status = shell_process();
   game_focused = status == 1;
   game_release_pending = status == 3;
   return status != 2;
}

int32_t horizon_wiiu_app_is_focused(void)
{
   return game_focused;
}

void horizon_wiiu_hosted_ack_release(void)
{
   if (game_release_pending) {
      game_release_pending = false;
      horizon_loading_host_drain_overlap();
      horizon_gx2_world_scale_foreground_released();
      shell_release();
   }
}

void shell_destroy_view(void)
{
   horizon_gx2_hud_destroy(view);
   view = NULL;
}

void shell_stop_loading_music(void)
{
   horizon_wiiu_audio_claim();
}
#endif

static uint32_t map_buttons(uint32_t hold, uint32_t trigger)
{
   return (hold & VPAD_BUTTON_UP ? 1 : 0) |
          (hold & VPAD_BUTTON_DOWN ? 2 : 0) |
          (hold & VPAD_BUTTON_A ? 4 : 0) |
          (hold & VPAD_BUTTON_B ? 8 : 0) |
          (hold & VPAD_BUTTON_LEFT ? 16 : 0) |
          (hold & VPAD_BUTTON_RIGHT ? 32 : 0) |
          (trigger & VPAD_BUTTON_ZL ? 64 : 0) |
          (trigger & VPAD_BUTTON_ZR ? 128 : 0) |
          (trigger & VPAD_BUTTON_Y ? 256 : 0) |
          (trigger & VPAD_BUTTON_L ? 2048 : 0) |
          (trigger & VPAD_BUTTON_R ? 4096 : 0) |
          (trigger & VPAD_BUTTON_X ? 8192 : 0);
}

static void merge_kpad_input(uint32_t *buttons, float *lx, float *ly, float *rx, float *ry)
{
   KPADStatus kpad;
   memset(&kpad, 0, sizeof(kpad));
   if (KPADRead(WPAD_CHAN_0, &kpad, 1) <= 0)
      return;
   if (kpad.extensionType == WPAD_EXT_PRO_CONTROLLER) {
      const uint32_t hold = kpad.pro.hold;
      const uint32_t trig = kpad.pro.trigger;
      *buttons |= (hold & WPAD_PRO_BUTTON_UP ? 1 : 0) |
                  (hold & WPAD_PRO_BUTTON_DOWN ? 2 : 0) |
                  (hold & WPAD_PRO_BUTTON_A ? 4 : 0) |
                  (hold & WPAD_PRO_BUTTON_B ? 8 : 0) |
                  (hold & WPAD_PRO_BUTTON_LEFT ? 16 : 0) |
                  (hold & WPAD_PRO_BUTTON_RIGHT ? 32 : 0) |
                  (trig & WPAD_PRO_TRIGGER_ZL ? 64 : 0) |
                  (trig & WPAD_PRO_TRIGGER_ZR ? 128 : 0) |
                  (trig & WPAD_PRO_BUTTON_Y ? 256 : 0) |
                  (trig & WPAD_PRO_TRIGGER_L ? 2048 : 0) |
                  (trig & WPAD_PRO_TRIGGER_R ? 4096 : 0) |
                  (trig & WPAD_PRO_BUTTON_X ? 8192 : 0);
      if (fabsf(kpad.pro.leftStick.x) > fabsf(*lx)) *lx = kpad.pro.leftStick.x;
      if (fabsf(kpad.pro.leftStick.y) > fabsf(*ly)) *ly = kpad.pro.leftStick.y;
      if (fabsf(kpad.pro.rightStick.x) > fabsf(*rx)) *rx = kpad.pro.rightStick.x;
      if (fabsf(kpad.pro.rightStick.y) > fabsf(*ry)) *ry = kpad.pro.rightStick.y;
   } else if (kpad.extensionType == WPAD_EXT_CLASSIC ||
              kpad.extensionType == WPAD_EXT_MPLUS_CLASSIC) {
      const uint32_t hold = kpad.classic.hold;
      const uint32_t trig = kpad.classic.trigger;
      *buttons |= (hold & WPAD_CLASSIC_BUTTON_UP ? 1 : 0) |
                  (hold & WPAD_CLASSIC_BUTTON_DOWN ? 2 : 0) |
                  (hold & WPAD_CLASSIC_BUTTON_A ? 4 : 0) |
                  (hold & WPAD_CLASSIC_BUTTON_B ? 8 : 0) |
                  (hold & WPAD_CLASSIC_BUTTON_LEFT ? 16 : 0) |
                  (hold & WPAD_CLASSIC_BUTTON_RIGHT ? 32 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_ZL ? 64 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_ZR ? 128 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_Y ? 256 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_L ? 2048 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_R ? 4096 : 0) |
                  (trig & WPAD_CLASSIC_BUTTON_X ? 8192 : 0);
      if (fabsf(kpad.classic.leftStick.x) > fabsf(*lx)) *lx = kpad.classic.leftStick.x;
      if (fabsf(kpad.classic.leftStick.y) > fabsf(*ly)) *ly = kpad.classic.leftStick.y;
      if (fabsf(kpad.classic.rightStick.x) > fabsf(*rx)) *rx = kpad.classic.rightStick.x;
      if (fabsf(kpad.classic.rightStick.y) > fabsf(*ry)) *ry = kpad.classic.rightStick.y;
   }
}

int32_t shell_poll_input(LauncherSample *samples)
{
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_begin(GX2_PROFILE_NIGHT);
   const uint64_t input_stamp = horizon_gx2_profile_stamp();
#endif
   VPADStatus batch[VPAD_CAPACITY];
   VPADReadError error = VPAD_READ_SUCCESS;
   const int32_t count = VPADRead(VPAD_CHAN_0, batch, VPAD_CAPACITY, &error);
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_INPUT, input_stamp);
   if (horizon_swkbd_is_open()) {
      /* Back out even if the system keyboard accepts no input in the emulator. */
      if (error == VPAD_READ_SUCCESS && count > 0 && (batch[0].trigger & VPAD_BUTTON_MINUS)) {
         samples[0] = (LauncherSample){.buttons = 64};
         return 1;
      }
      horizon_swkbd_calc(error == VPAD_READ_SUCCESS && count > 0 ? &batch[0] : NULL);
      return 0;
   }
#endif
   if (error == VPAD_READ_NO_SAMPLES || error == VPAD_READ_BUSY) {
      LauncherSample kpad_only = {0};
      merge_kpad_input(&kpad_only.buttons, &kpad_only.lx, &kpad_only.ly,
                       &kpad_only.rx, &kpad_only.ry);
      if (kpad_only.buttons != 0 || fabsf(kpad_only.lx) > 0.05f || fabsf(kpad_only.ly) > 0.05f ||
          fabsf(kpad_only.rx) > 0.05f || fabsf(kpad_only.ry) > 0.05f) {
         samples[0] = kpad_only;
         return 1;
      }
      return 0;
   }
   if (error != VPAD_READ_SUCCESS || count < 0 || count > VPAD_CAPACITY)
      return -1;

   /* WUT supplies newest first. Process all hardware samples in order. */
   for (int32_t index = 0; index < count; ++index) {
      const VPADStatus *sample = &batch[count - 1 - index];
      LauncherSample out = {
         .buttons = map_buttons(sample->hold, sample->trigger),
         .lx = sample->leftStick.x,
         .ly = sample->leftStick.y,
         .rx = sample->rightStick.x,
         .ry = sample->rightStick.y,
      };
      if (index == count - 1) {
         merge_kpad_input(&out.buttons, &out.lx, &out.ly, &out.rx, &out.ry);
      }
      if (sample->tpNormal.touched) {
         VPADTouchData calibrated = {0};
         VPADGetTPCalibratedPointEx(VPAD_CHAN_0, VPAD_TP_1280X720, &calibrated, &sample->tpNormal);
         out.touch = 2;
         if (calibrated.touched && calibrated.validity == VPAD_VALID &&
             calibrated.x < VIEW_WIDTH && calibrated.y < VIEW_HEIGHT) {
            out.touch = 1;
            out.x = calibrated.x;
            out.y = calibrated.y;
         }
      }
      samples[index] = out;
   }
   return count;
}

#define SHELL_ATLAS_WIDTH  1024u
#define SHELL_ATLAS_HEIGHT 1024u
#define MAX_ATLAS_PATCHES  16u

static HorizonHudPatch pending_patches[MAX_ATLAS_PATCHES];
static uint32_t pending_patch_count = 0;

void shell_queue_atlas_patch(uint32_t x, uint32_t y, uint32_t w, uint32_t h, const uint8_t *rgba)
{
   if (!rgba || !w || !h || pending_patch_count >= MAX_ATLAS_PATCHES) return;
   if (x + w > SHELL_ATLAS_WIDTH || y + h > SHELL_ATLAS_HEIGHT) return;
   pending_patches[pending_patch_count++] = (HorizonHudPatch){
      .x = x, .y = y, .width = w, .height = h, .rgba = rgba, .length = (size_t)w * h * 4,
   };
}

bool shell_create_view(const uint8_t *atlas, uint32_t width, uint32_t height, uint32_t capacity)
{
   if (!atlas || width > SHELL_ATLAS_WIDTH || height > SHELL_ATLAS_HEIGHT) return false;
   const size_t full_bytes = (size_t)SHELL_ATLAS_WIDTH * SHELL_ATLAS_HEIGHT * 4;
   uint8_t *expanded = calloc(1, full_bytes);
   if (!expanded) return false;
   for (uint32_t y = 0; y < height; ++y) {
      memcpy(expanded + ((size_t)y * SHELL_ATLAS_WIDTH) * 4,
             atlas + ((size_t)y * width) * 4, (size_t)width * 4);
   }
   const HorizonHudResult res = horizon_gx2_hud_create(
      &view, _binary_pregame_gsh_start, SHELL_ATLAS_WIDTH, SHELL_ATLAS_HEIGHT,
      expanded, full_bytes, capacity);
   free(expanded);
   return res == HORIZON_HUD_OK;
}

static void clear_night(uint32_t color)
{
   WHBGfxClearColor((color & 255) / 255.0f, ((color >> 8) & 255) / 255.0f,
                    ((color >> 16) & 255) / 255.0f, 1.0f);
}

static bool draw(const HorizonHudVertex *vertices, uint32_t count,
                 const GX2ColorBuffer *target, uint32_t output)
{
   const uint32_t w = target->surface.width;
   const uint32_t h = target->surface.height;
   /* Integer 16:9 fit also works on a 4:3 TV and the 854x480 DRC. */
   const uint32_t scale = (w / 16 < h / 9) ? w / 16 : h / 9;
   const uint32_t width = 16 * scale;
   const uint32_t height = 9 * scale;
   if (!count) return true;
   const HorizonHudRun run = {.end = count, .blend = HORIZON_HUD_ALPHA};
   const HorizonHudFrame frame = {
      .vertices = vertices, .vertex_count = count, .runs = &run, .run_count = 1,
      .patches = (output == 0 && pending_patch_count > 0) ? pending_patches : NULL,
      .patch_count = (output == 0) ? pending_patch_count : 0,
      .viewport_width = VIEW_WIDTH, .viewport_height = VIEW_HEIGHT, .scale = 1.0f,
   };
   const bool ok = horizon_gx2_hud_draw_to_output(view, &frame, (w - width) / 2, (h - height) / 2,
                                                  width, height, output) == HORIZON_HUD_OK;
   if (output == 0) pending_patch_count = 0;
   return ok;
}

bool shell_present(const HorizonHudVertex *tv_vertices, uint32_t tv_count, uint32_t tv_color,
                   const HorizonHudVertex *drc_vertices, uint32_t drc_count, uint32_t drc_color)
{
   GX2ColorBuffer *tv = WHBGfxGetTVColourBuffer();
   GX2ColorBuffer *drc = WHBGfxGetDRCColourBuffer();
   if (!tv || !drc || !tv->surface.image || !drc->surface.image)
      return false;

#ifdef HORIZON_WIIU_HOSTED
   uint64_t stamp = horizon_gx2_profile_stamp();
   uint64_t stage_stamp;
#endif
   WHBGfxBeginRender();
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_WAIT_FLIP, stamp);
   stamp = horizon_gx2_profile_stamp();
   stage_stamp = stamp;
#endif
   WHBGfxBeginRenderTV();
   clear_night(tv_color);
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_CLEAR_TV, stage_stamp);
#endif
   const bool tv_ok = draw(tv_vertices, tv_count, tv, 0);
#ifdef HORIZON_WIIU_HOSTED
   horizon_swkbd_draw(0);
   stage_stamp = horizon_gx2_profile_stamp();
#endif
   WHBGfxFinishRenderTV();
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_SCAN_COPY_TV, stage_stamp);
   horizon_gx2_profile_end(GX2_PROFILE_SUBMIT_TV, stamp);
   stamp = horizon_gx2_profile_stamp();
   stage_stamp = stamp;
#endif
   WHBGfxBeginRenderDRC();
   clear_night(drc_color);
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_CLEAR_DRC, stage_stamp);
#endif
   const bool drc_ok = draw(drc_vertices, drc_count, drc, 1);
#ifdef HORIZON_WIIU_HOSTED
   horizon_swkbd_draw(1);
   stage_stamp = horizon_gx2_profile_stamp();
#endif
   WHBGfxFinishRenderDRC();
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_SCAN_COPY_DRC, stage_stamp);
   horizon_gx2_profile_end(GX2_PROFILE_SUBMIT_DRC, stamp);
   stamp = horizon_gx2_profile_stamp();
#endif
   WHBGfxFinishRender();
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_end(GX2_PROFILE_FINISH, stamp);
   const uint32_t dimensions[] = {tv->surface.width, tv->surface.height,
                                   drc->surface.width, drc->surface.height};
   horizon_gx2_profile_outputs((tv_ok ? 1u : 0u) | (drc_ok ? 2u : 0u), dimensions);
   if (tv_ok && drc_ok) horizon_gx2_profile_count(GX2_PROFILE_PRESENTED, 1);
   horizon_gx2_profile_count(GX2_PROFILE_HUD_VERTICES, tv_count + drc_count);
   horizon_gx2_profile_finish();
#endif
   return tv_ok && drc_ok;
}

int main(int argc, char **argv)
{
#ifdef HORIZON_WIIU_HOSTED
   horizon_wiiu_app_entropy_first();
   const char *argv0 = (argc > 0 && argv) ? argv[0] : NULL;
   horizon_wiiu_init_app_root(argv0);
   OSReport("Horizon Wii U startup: argv0=%s app_root=%s\n",
            argv0 ? argv0 : "<null>", horizon_wiiu_app_root());
   horizon_wiiu_memory_init();
#elif defined(HORIZON_WIIU_UNIFIED_LAUNCHER)
   const char *argv0 = (argc > 0 && argv) ? argv[0] : NULL;
   horizon_wiiu_init_app_root(argv0);
   OSReport("Horizon Wii U Unified Launcher startup: argv0=%s app_root=%s\n",
            argv0 ? argv0 : "<null>", horizon_wiiu_app_root());
#else
   (void)argc;
   (void)argv;
#endif
   ProcUIInit(saves_ready);
   KPADInit();
   WPADEnableURCC(TRUE);
   if (!WHBGfxInit()) {
      shell_trace("gx2.init_failed");
      ProcUIShutdown();
      return 1;
   }

#ifdef HORIZON_WIIU_HOSTED
   horizon_loading_host_register_foreground_callbacks();
   WHBMountSdCard();
   horizon_wiiu_memory_report_display_surfaces();
   horizon_gx2_profile_init();
#elif defined(HORIZON_WIIU_UNIFIED_LAUNCHER)
   WHBMountSdCard();
#endif
   const int32_t result = horizon_pregame_run();
#ifdef HORIZON_WIIU_HOSTED
   horizon_gx2_profile_flush();
#endif
   if (app_exiting || !gx2_foreground_owned) {
      horizon_gx2_hud_set_gx2_active(0);
   }
   horizon_gx2_hud_destroy(view);
   view = NULL;
   shell_trace("view.released");
   finish_system_close();
#ifdef HORIZON_WIIU_HOSTED
   horizon_swkbd_shutdown();
   horizon_wiiu_audio_shutdown();
   horizon_loading_host_set_gx2_active(false);
#endif
   horizon_gx2_hud_set_gx2_active(0);
   WHBGfxShutdown();
   shell_trace("gx2.closed");
   ProcUIShutdown();
   shell_trace("procui.closed");
   return result;
}
