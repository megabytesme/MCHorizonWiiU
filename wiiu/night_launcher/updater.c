/* Minimal standalone Aroma RPX helper for Horizon Night self-update.
 *
 * When Horizon Night is running from MCHorizonWiiU.wuhb, Aroma's WUHBLoader
 * keeps the .wuhb archive mounted/open on IOSU FSA, preventing unlink/rename
 * in place. Night downloads & SHA-256-verifies the new build to
 * MCHorizonWiiU.wuhb.pending, stages this tiny updater.rpx to cache/updater.rpx,
 * shuts down AX, and chain-loads updater.rpx via homebrew_rpx_loader.
 *
 * Once updater.rpx is running, MCHorizonWiiU.wuhb is unmounted; updater.rpx
 * swaps .pending -> .wuhb with retry backoff and immediately relaunches
 * MCHorizonWiiU.wuhb via homebrew_rpx_loader.
 */

#include <coreinit/debug.h>
#include <coreinit/dynload.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <coreinit/title.h>
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/stat.h>
#include <sysapp/launch.h>
#include <unistd.h>
#include <whb/proc.h>
#include <whb/sdcard.h>

typedef int32_t (*RpxLoaderLaunchFn)(const char *path);

static int32_t aroma_launch_rel(const char *rel_path) {
    OSDynLoad_Module handle = NULL;
    OSDynLoad_Error err = OSDynLoad_Acquire("homebrew_rpx_loader", &handle);
    if (err != OS_DYNLOAD_OK || !handle) {
        OSReport("Horizon updater: homebrew_rpx_loader unavailable (err=%d)\n", (int)err);
        return -1;
    }
    RpxLoaderLaunchFn launch_fn = NULL;
    err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, "RL_LaunchHomebrew", (void **)&launch_fn);
    if (err != OS_DYNLOAD_OK || !launch_fn) {
        err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, "RPXLoader_LaunchHomebrew", (void **)&launch_fn);
    }
    if (err != OS_DYNLOAD_OK || !launch_fn) {
        OSReport("Horizon updater: launch export missing (err=%d)\n", (int)err);
        OSDynLoad_Release(handle);
        return -1;
    }
    int32_t rc = launch_fn(rel_path);
    OSReport("Horizon updater: relaunch %s rc=%d\n", rel_path, (int)rc);
    OSDynLoad_Release(handle);
    return rc;
}

int main(int argc, char **argv) {
    (void)argc;
    (void)argv;
    /* Headless ProcUI lifecycle (no WHBGfxInit -> zero GX2 teardown risk). */
    WHBProcInit();
    OSReport("Horizon updater: started (headless ProcUI)\n");

    const char *pending  = "/vol/external01/wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb.pending";
    const char *target   = "/vol/external01/wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";
    const char *rel_wuhb = "wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";

    bool mounted = WHBMountSdCard();
    OSReport("Horizon updater: WHBMountSdCard=%d\n", (int)mounted);

    struct stat st;
    if (stat(pending, &st) == 0 && st.st_size > 0) {
        bool swapped = false;
        int last_err = 0;
        for (int attempt = 1; attempt <= 50; ++attempt) {
            if (remove(target) != 0 && errno != ENOENT) {
                last_err = errno;
            }
            if (rename(pending, target) == 0) {
                swapped = true;
                OSReport("Horizon updater: swapped .pending -> MCHorizonWiiU.wuhb (%lld B) on attempt %d\n",
                         (long long)st.st_size, attempt);
                break;
            }
            last_err = errno;
            OSSleepTicks(OSMillisecondsToTicks(100));
        }
        if (!swapped) {
            OSReport("Horizon updater: swap FAILED after 50 attempts (last errno=%d)\n", last_err);
        }
    } else {
        OSReport("Horizon updater: no .pending payload found (errno=%d)\n", errno);
    }

    if (mounted) {
        WHBUnmountSdCard();
    }

    const bool is_placeholder = (OSGetTitleID() >> 32) == UINT32_MAX;
    const int32_t launch_rc = aroma_launch_rel(rel_wuhb);
    if (launch_rc != 0 && !is_placeholder) {
        SYSLaunchMenu();
    }

    /* Pump ProcUI cleanly until Aroma/CafeOS completes the exit transition. */
    if (!is_placeholder) {
        while (WHBProcIsRunning()) {
            OSSleepTicks(OSMillisecondsToTicks(16));
        }
    }

    WHBProcShutdown();
    OSReport("Horizon updater: WHBProcShutdown complete\n");
    return 0;
}
