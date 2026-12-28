#include "../audio/audio.h"
#include "../loading_host/loading_host.h"
#include "../loading_host/world_scale.h"

#include <coreinit/debug.h>
#include <nn/ac.h>
#include <stdint.h>
#include <proc_ui/procui.h>
#include <whb/gfx.h>
#include <whb/proc.h>

extern void horizon_wiiu_app_entropy_first(void);
extern void horizon_wiiu_init_app_root(const char *argv0);
extern const char *horizon_wiiu_app_root(void);
extern int32_t horizon_wiiu_app_run(void);
extern void horizon_wiiu_memory_init(void);
extern void horizon_wiiu_memory_report_display_surfaces(void);
extern void horizon_swkbd_shutdown(void);

static volatile int32_t sFocused = 1;

int32_t horizon_wiiu_assigned_ipv4(uint32_t *out)
{
   return NNResult_IsSuccess(ACGetAssignedAddress(out)) ? 0 : -1;
}

static uint32_t app_acquired(void *context)
{
   (void)context;
   sFocused = 1;
   horizon_wiiu_audio_foreground_acquired();
   return 0;
}

static uint32_t app_released(void *context)
{
   (void)context;
   sFocused = 0;
   horizon_wiiu_audio_foreground_released();
   horizon_loading_host_drain_overlap();
   horizon_gx2_world_scale_foreground_released();
   return 0;
}

int32_t horizon_wiiu_app_is_running(void)
{
   return WHBProcIsRunning() ? 1 : 0;
}

int32_t horizon_wiiu_app_is_focused(void)
{
   return sFocused;
}

int main(int argc, char **argv)
{
   /* This must be the first platform operation: it anchors Cafe std entropy. */
   horizon_wiiu_app_entropy_first();
   const char *argv0 = (argc > 0 && argv) ? argv[0] : NULL;
   horizon_wiiu_init_app_root(argv0);
   OSReport("Horizon Wii U startup: argv0=%s app_root=%s\n", argv0 ? argv0 : "<null>", horizon_wiiu_app_root());
   OSReport("Horizon Wii U startup: entropy ready\n");

   OSReport("Horizon Wii U startup: WHBProcInit begin\n");
   WHBProcInit();
   OSReport("Horizon Wii U startup: WHBProcInit complete\n");
   horizon_wiiu_memory_init();
   OSReport("Horizon Wii U startup: WHBGfxInit begin\n");
   if (!WHBGfxInit()) {
      OSReport("Horizon Wii U: WHBGfxInit failed\n");
      horizon_swkbd_shutdown();
   WHBProcShutdown();
      return 3;
   }
   OSReport("Horizon Wii U startup: WHBGfxInit complete\n");
   horizon_wiiu_memory_report_display_surfaces();
   /* WHB owns target allocation callbacks. These callbacks only publish the
    * lifecycle state after WHB's ProcUI pump has processed each transition. */
   OSReport("Horizon Wii U startup: ProcUI callback registration begin\n");
   ProcUIRegisterCallback(PROCUI_CALLBACK_ACQUIRE, app_acquired, NULL, 100);
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, app_released, NULL, 100);
   horizon_loading_host_register_foreground_callbacks();
   OSReport("Horizon Wii U startup: ProcUI callback registration complete\n");

   OSReport("Horizon Wii U startup: Rust app entry begin\n");
   const int32_t result = horizon_wiiu_app_run();
   OSReport("Horizon Wii U startup: Rust app entry returned\n");
   switch (result) {
   case 0:
      OSReport("Horizon Wii U: Cafe entry finished\n");
      break;
   case 1:
      OSReport("Horizon Wii U: original title is ready; Game handoff API is unavailable\n");
      break;
   case 2:
      OSReport("Horizon Wii U: original Loading failed\n");
      break;
   case 4:
      OSReport("Horizon Wii U: cannot enter /vol/external01/wiiu/apps/HorizonWiiU; check that the SD card is mounted and the app is installed there\n");
      break;
   case 5:
      OSReport("Horizon Wii U: original local world startup failed; inspect the Cafe log\n");
      break;
   case 6:
      OSReport("Horizon Wii U: original remote server startup failed; inspect the Cafe log\n");
      break;
   default:
      OSReport("Horizon Wii U: native loading presenter setup failed\n");
      break;
   }

   /* Rust drops the presenter and session streams before returning here. */
   horizon_wiiu_audio_shutdown();
   WHBGfxShutdown();
   horizon_swkbd_shutdown();
   WHBProcShutdown();
   return result == 0 ? 0 : 1;
}
