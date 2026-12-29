/* Decoupled Horizon Wii U Engine entry point (no embedded Night pregame UI).
 * Boots directly into horizon_wiiu_app_run(), consumes launch-ticket.json, and
 * chain-loads back to HorizonWiiU.wuhb via Aroma's homebrew_rpx_loader on exit. */
#include "../platform/src/aroma_launch.h"
#include "gx2_profile.h"

#include <coreinit/debug.h>
#include <coreinit/foreground.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <coreinit/title.h>
#include <nn/ac.h>
#include <proc_ui/procui.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sysapp/launch.h>
#include <whb/gfx.h>
#include <whb/sdcard.h>

extern void horizon_wiiu_app_entropy_first(void);
extern void horizon_wiiu_init_app_root(const char *argv0);
extern const char *horizon_wiiu_app_root(void);
extern void horizon_wiiu_memory_init(void);
extern void horizon_wiiu_memory_report_display_surfaces(void);
extern int32_t horizon_wiiu_app_run(void);
extern void horizon_swkbd_shutdown(void);
extern void horizon_wiiu_audio_shutdown(void);
extern void horizon_loading_host_register_foreground_callbacks(void);
extern void horizon_loading_host_set_gx2_active(bool active);
extern void horizon_loading_host_drain_overlap(void);
extern void horizon_gx2_world_scale_foreground_released(void);

static bool g_app_exiting = false;
static bool g_game_focused = true;
static bool g_game_release_pending = false;
static char g_return_wuhb[256] = "wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";

void horizon_wiiu_set_return_launcher(const char *path)
{
   if (path && path[0]) {
      snprintf(g_return_wuhb, sizeof(g_return_wuhb), "%.255s", path);
   }
}

static void saves_ready(void)
{
   OSSavesDone_ReadyToRelease();
}

static int32_t engine_process(void)
{
   if (g_app_exiting)
      return 2;
   switch (ProcUIProcessMessages(TRUE)) {
      case PROCUI_STATUS_IN_FOREGROUND:
         horizon_loading_host_set_gx2_active(true);
         return 1;
      case PROCUI_STATUS_EXITING:
         g_app_exiting = true;
         horizon_loading_host_set_gx2_active(false);
         return 2;
      case PROCUI_STATUS_RELEASE_FOREGROUND:
         horizon_loading_host_set_gx2_active(false);
         return 3;
      default:
         OSSleepTicks(OSMillisecondsToTicks(16));
         return 0;
   }
}

int32_t horizon_wiiu_assigned_ipv4(uint32_t *out)
{
   return NNResult_IsSuccess(ACGetAssignedAddress(out)) ? 0 : -1;
}

int32_t horizon_wiiu_app_is_running(void)
{
   const int32_t status = engine_process();
   g_game_focused = (status == 1);
   g_game_release_pending = (status == 3);
   return status != 2;
}

int32_t horizon_wiiu_app_is_focused(void)
{
   return g_game_focused ? 1 : 0;
}

void horizon_wiiu_hosted_ack_release(void)
{
   if (g_game_release_pending) {
      g_game_release_pending = false;
      horizon_loading_host_drain_overlap();
      horizon_gx2_world_scale_foreground_released();
      ProcUIDrawDoneRelease();
   }
}

static void finish_engine_close(void)
{
   int32_t status = engine_process();
   while (status != 1 && status != 2) {
      if (status == 3)
         ProcUIDrawDoneRelease();
      status = engine_process();
   }
   if (status == 2)
      return;

   if ((OSGetTitleID() >> 32) == UINT32_MAX) {
      OSReport("Horizon engine: placeholder title (Cemu); skipping SYSLaunchMenu\n");
      return;
   }

   /* Prefer returning directly to the Unified Horizon Night launcher on Aroma. */
   if (horizon_wiiu_aroma_launch_rpx(g_return_wuhb) != 0) {
      SYSLaunchMenu();
   }
   while (status != 2) {
      if (status == 3)
         ProcUIDrawDoneRelease();
      else if (status == 1)
         OSSleepTicks(OSMillisecondsToTicks(16));
      status = engine_process();
   }
}

int main(int argc, char **argv)
{
   horizon_wiiu_app_entropy_first();
   const char *argv0 = (argc > 0 && argv) ? argv[0] : NULL;
   horizon_wiiu_init_app_root(argv0);
   OSReport("Horizon Wii U Engine startup: argv0=%s app_root=%s\n",
            argv0 ? argv0 : "<null>", horizon_wiiu_app_root());
   horizon_wiiu_memory_init();

   ProcUIInit(saves_ready);
   if (!WHBGfxInit()) {
      OSReport("Horizon Wii U Engine: WHBGfxInit failed\n");
      ProcUIShutdown();
      return 1;
   }

   horizon_loading_host_register_foreground_callbacks();
   WHBMountSdCard();
   horizon_wiiu_memory_report_display_surfaces();
   horizon_gx2_profile_init();

   const int32_t result = horizon_wiiu_app_run();

   horizon_gx2_profile_flush();
   finish_engine_close();
   horizon_swkbd_shutdown();
   horizon_wiiu_audio_shutdown();
   horizon_loading_host_set_gx2_active(false);
   WHBGfxShutdown();
   ProcUIShutdown();
   return result;
}
