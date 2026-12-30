/* Lightweight stubs and CafeOS AX audio lifecycle for standalone Night. */
#include <coreinit/core.h>
#include <coreinit/debug.h>
#include <coreinit/launch.h>
#include <coreinit/mcp.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <proc_ui/procui.h>
#include <sndcore2/core.h>
#include <sysapp/launch.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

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

int32_t horizon_wiiu_reboot_console(void) {
   OSReport("Horizon Night: requesting full console reboot (OSLaunchTitlel(OS_TITLE_ID_REBOOT, 0))\n");
   horizon_wiiu_audio_shutdown();
   horizon_gx2_hud_set_gx2_active(0);
   OSLaunchTitlel(OS_TITLE_ID_REBOOT, 0);
   return 0;
}

int32_t horizon_wup_has_usb(void) {
   int32_t mcp = MCP_Open();
   if (mcp < 0) return 0;
   MCPDevice __attribute__((aligned(0x40))) devs[8];
   memset(devs, 0, sizeof(devs));
   int num_devs = 8;
   int has_usb = 0;
   if (MCP_DeviceList(mcp, &num_devs, devs, sizeof(devs)) >= 0) {
      for (int i = 0; i < num_devs && i < 8; ++i) {
         if (strncmp(devs[i].type, "usb", 3) == 0) {
            has_usb = 1;
            break;
         }
      }
   }
   MCP_Close(mcp);
   return has_usb;
}

int32_t horizon_wup_is_title_installed(uint64_t tid) {
   if (tid == 0) return 0;
   int32_t mcp = MCP_Open();
   if (mcp < 0) return 0;
   MCPTitleListType __attribute__((aligned(0x40))) ti;
   memset(&ti, 0, sizeof(ti));
   MCPError rc = MCP_GetTitleInfo(mcp, tid, &ti);
   MCP_Close(mcp);
   return (rc == 0) ? 1 : 0;
}

int32_t horizon_wup_install_title(
   const char *wup_sd_dir,
   int32_t use_usb,
   uint64_t expected_tid,
   void (*progress_cb)(uint64_t done, uint64_t total),
   char *err_buf,
   uint32_t err_buf_len)
{
   if (err_buf && err_buf_len > 0) err_buf[0] = '\0';
   if (!wup_sd_dir || !wup_sd_dir[0]) {
      if (err_buf && err_buf_len > 0) {
         snprintf(err_buf, err_buf_len, "Invalid WUP path");
      }
      return -10;
   }
   int32_t mcp = MCP_Open();
   if (mcp < 0) {
      OSReport("Horizon WUP: MCP_Open failed rc=0x%08x\n", (unsigned)mcp);
      if (err_buf && err_buf_len > 0) {
         snprintf(err_buf, err_buf_len, "MCP_Open rc=0x%08x", (unsigned)mcp);
      }
      return mcp;
   }

   MCPInstallInfo __attribute__((aligned(0x40))) iinfo;
   memset(&iinfo, 0, sizeof(iinfo));
   MCPError irc = MCP_InstallGetInfo(mcp, wup_sd_dir, &iinfo);
   OSReport("Horizon WUP: MCP_InstallGetInfo(%s) rc=0x%08x\n", wup_sd_dir, (unsigned)irc);
   if (irc < 0) {
      if (err_buf && err_buf_len > 0) {
         snprintf(err_buf, err_buf_len, "irc=0x%08x (MCP_InstallGetInfo)", (unsigned)irc);
      }
      MCP_Close(mcp);
      return (int32_t)irc;
   }

   MCPInstallTarget target = use_usb ? MCP_INSTALL_TARGET_USB : MCP_INSTALL_TARGET_MLC;
   MCPError trc = MCP_InstallSetTargetDevice(mcp, target);
   MCPError urc = MCP_InstallSetTargetUsb(mcp, use_usb ? 1 : 0);
   OSReport("Horizon WUP: target=%d SetTargetDevice=0x%08x SetTargetUsb=0x%08x\n",
            (int)target, (unsigned)trc, (unsigned)urc);

   MCPInstallTitleInfo __attribute__((aligned(0x40))) tinfo;
   memset(&tinfo, 0, sizeof(tinfo));
   MCPError arc = MCP_InstallTitleAsync(mcp, wup_sd_dir, &tinfo);
   OSReport("Horizon WUP: MCP_InstallTitleAsync(%s, usb=%d) rc=0x%08x\n",
            wup_sd_dir, (int)use_usb, (unsigned)arc);
   if (arc != 0) {
      if (err_buf && err_buf_len > 0) {
         snprintf(err_buf, err_buf_len,
                  "irc=0x%08x arc=0x%08x (MCP_InstallTitleAsync)",
                  (unsigned)irc, (unsigned)arc);
      }
      MCP_Close(mcp);
      return (int32_t)arc;
   }

   uint64_t last_total = 0;
   uint64_t last_done = 0;
   uint32_t last_contents_done = 0;
   uint32_t last_contents_total = 0;
   MCPError last_prc = 0;
   int saw_in_progress = 0;
   /* Wait briefly for IOSU MCP worker to start before checking !inProgress,
    * otherwise poll[0] (1 ms after MCP_InstallTitleAsync) exits early while
    * MCP is still installing and the caller deletes stage_dir mid-copy. */
   OSSleepTicks(OSMillisecondsToTicks(200));
   for (int i = 0; i < 6000; ++i) {
      MCPInstallProgress __attribute__((aligned(0x40))) prog;
      memset(&prog, 0, sizeof(prog));
      MCPError prc = MCP_InstallGetProgress(mcp, &prog);
      last_prc = prc;
      if (prog.sizeTotal > 0) last_total = prog.sizeTotal;
      if (prog.sizeProgress > 0) last_done = prog.sizeProgress;
      if (prog.contentsTotal > 0) last_contents_total = prog.contentsTotal;
      if (prog.contentsProgress > 0) last_contents_done = prog.contentsProgress;
      if (prog.inProgress || prog.sizeTotal > 0 || prog.contentsTotal > 0) {
         saw_in_progress = 1;
      }
      if (progress_cb && prog.sizeTotal > 0) {
         progress_cb(prog.sizeProgress, prog.sizeTotal);
      }
      if (i % 20 == 0 || prc < 0 || (saw_in_progress && !prog.inProgress)) {
         OSReport("Horizon WUP: poll[%d] prc=0x%08x inProg=%u saw=%d contents=%u/%u bytes=%llu/%llu\n",
                  i, (unsigned)prc, (unsigned)prog.inProgress, saw_in_progress,
                  (unsigned)prog.contentsProgress, (unsigned)prog.contentsTotal,
                  (unsigned long long)prog.sizeProgress,
                  (unsigned long long)prog.sizeTotal);
      }
      if (prc < 0) {
         break;
      }
      if (saw_in_progress && !prog.inProgress) {
         break;
      }
      if (!saw_in_progress && i >= 100) {
         /* 5 seconds elapsed with no progress; check if already finished or failed. */
         OSReport("Horizon WUP: startup grace expired at poll[%d] with inProg=0\n", i);
         break;
      }
      OSSleepTicks(OSMillisecondsToTicks(50));
   }

   int32_t result = 0;
   MCPError gti = 0;
   if (expected_tid != 0) {
      MCPTitleListType __attribute__((aligned(0x40))) ti;
      for (int retry = 0; retry < 40; ++retry) {
         memset(&ti, 0, sizeof(ti));
         gti = MCP_GetTitleInfo(mcp, expected_tid, &ti);
         if (gti == 0) break;
         OSSleepTicks(OSMillisecondsToTicks(50));
      }
      OSReport("Horizon WUP: post-install MCP_GetTitleInfo(%016llx) rc=0x%08x path=%s\n",
               (unsigned long long)expected_tid, (unsigned)gti, ti.path);
      if (gti != 0) {
         result = (int32_t)gti;
      }
   } else if (last_prc < 0) {
      result = (int32_t)last_prc;
   }

   if (result != 0 && err_buf && err_buf_len > 0) {
      snprintf(err_buf, err_buf_len,
               "irc=0x%08x arc=0x%08x prc=0x%08x gti=0x%08x cnt=%u/%u bytes=%llu/%llu",
               (unsigned)irc, (unsigned)arc, (unsigned)last_prc, (unsigned)gti,
               (unsigned)last_contents_done, (unsigned)last_contents_total,
               (unsigned long long)last_done, (unsigned long long)last_total);
      OSReport("Horizon WUP: FAIL %s\n", err_buf);
   }

   MCP_Close(mcp);
   return result;
}

int32_t horizon_wup_uninstall_title(uint64_t tid) {
   if (tid == 0) return -10;
   int32_t mcp = MCP_Open();
   if (mcp < 0) return mcp;
   MCPTitleListType __attribute__((aligned(0x40))) ti;
   memset(&ti, 0, sizeof(ti));
   MCPError gti = MCP_GetTitleInfo(mcp, tid, &ti);
   if (gti != 0 || !ti.path[0]) {
      MCP_Close(mcp);
      return (int32_t)gti;
   }
   MCPInstallTitleInfo __attribute__((aligned(0x40))) uinfo;
   memset(&uinfo, 0, sizeof(uinfo));
   MCPError urc = MCP_UninstallTitleAsync(mcp, ti.path, &uinfo);
   OSReport("Horizon WUP: MCP_UninstallTitleAsync(%s) rc=0x%08x\n", ti.path, (unsigned)urc);
   if (urc == 0) {
      for (int i = 0; i < 1200; ++i) {
         MCPInstallProgress __attribute__((aligned(0x40))) prog;
         memset(&prog, 0, sizeof(prog));
         MCPError prc = MCP_InstallGetProgress(mcp, &prog);
         if (prc < 0 || !prog.inProgress) break;
         OSSleepTicks(OSMillisecondsToTicks(50));
      }
   }
   MCP_Close(mcp);
   return (int32_t)urc;
}

extern int32_t horizon_wiiu_aroma_unmount_current_bundle(void);

int32_t horizon_wup_launch_title(uint64_t tid) {
   if (tid == 0) return -10;
   OSReport("Horizon WUP: launching engine title %016llx via _SYSLaunchTitleWithStdArgsInNoSplash\n",
            (unsigned long long)tid);
   horizon_wiiu_audio_shutdown();
   horizon_gx2_hud_set_gx2_active(0);
   int32_t um = horizon_wiiu_aroma_unmount_current_bundle();
   OSReport("Horizon WUP: unmount bundle rc=%d\n", (int)um);
   _SYSLaunchTitleWithStdArgsInNoSplash(tid, NULL);
   return 0;
}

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
