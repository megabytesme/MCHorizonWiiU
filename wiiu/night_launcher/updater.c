/* Minimal standalone Aroma RPX helper for Horizon Night self-update.
 *
 * When Horizon Night is running from MCHorizonWiiU.wuhb, Aroma's WUHBLoader /
 * content_redirection can keep MCHorizonWiiU.wuhb open on IOSU FSA across raw
 * RPX chain-loads (cache/updater.rpx). In that case remove(target) fails and
 * rename(pending, target) repeatedly returns errno=17 (EEXIST).
 *
 * Strategy:
 *   1. Probe optional Aroma exports (homebrew_wuhb_utils /
 *      homebrew_content_redirection) to unmount wuhbrom: if available.
 *   2. Attempt normal remove(target) + rename(pending, target) with full
 *      logging of both return codes and errno values.
 *   3. If remove(target) fails (locked open handle), fall back to an in-place
 *      64-byte-aligned 512 KiB streaming overwrite + ftruncate + fsync, then
 *      verify byte-for-byte equality against .pending before deleting .pending.
 */

#include <coreinit/debug.h>
#include <coreinit/dynload.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <coreinit/title.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sysapp/launch.h>
#include <unistd.h>
#include <whb/proc.h>
#include <whb/sdcard.h>

#define COPY_CHUNK_BYTES (512U * 1024U)
#define VERIFY_CHUNK_BYTES (256U * 1024U)

static __attribute__((aligned(64))) uint8_t g_copy_buf[COPY_CHUNK_BYTES];
static __attribute__((aligned(64))) uint8_t g_verify_buf_a[VERIFY_CHUNK_BYTES];
static __attribute__((aligned(64))) uint8_t g_verify_buf_b[VERIFY_CHUNK_BYTES];

static FILE *g_log_file = NULL;

static void ulog(const char *fmt, ...) {
    char line[512];
    va_list args;
    va_start(args, fmt);
    int n = vsnprintf(line, sizeof(line), fmt, args);
    va_end(args);
    if (n <= 0) {
        return;
    }
    OSReport("%s", line);
    if (g_log_file) {
        fwrite(line, 1, (size_t)((n < (int)sizeof(line)) ? n : (int)sizeof(line) - 1), g_log_file);
        fflush(g_log_file);
    }
}

typedef int32_t (*RpxLoaderLaunchFn)(const char *path);
typedef int32_t (*VoidIntFn)(void);
typedef int32_t (*StrIntFn)(const char *name);

static void try_unmount_wuhbrom(void) {
    OSDynLoad_Module handle = NULL;
    OSDynLoad_Error err = OSDynLoad_Acquire("homebrew_wuhb_utils", &handle);
    if (err == OS_DYNLOAD_OK && handle) {
        static const char *const kWuhbUnmounts[] = {
            "WUHBUtils_UnmountBundle",
            "WUHBUtils_UnMountBundle",
            "WUHB_Unmount",
            NULL
        };
        bool found = false;
        for (int i = 0; kWuhbUnmounts[i]; ++i) {
            StrIntFn fn = NULL;
            if (OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, kWuhbUnmounts[i], (void **)&fn) == OS_DYNLOAD_OK && fn) {
                int32_t rc = fn("wuhbrom");
                ulog("Horizon updater: %s(\"wuhbrom\") rc=%d\n", kWuhbUnmounts[i], (int)rc);
                found = true;
                break;
            }
        }
        if (!found) {
            ulog("Horizon updater: homebrew_wuhb_utils loaded (no unmount export)\n");
        }
        OSDynLoad_Release(handle);
    } else {
        ulog("Horizon updater: homebrew_wuhb_utils unavailable (err=%d)\n", (int)err);
    }

    handle = NULL;
    err = OSDynLoad_Acquire("homebrew_content_redirection", &handle);
    if (err == OS_DYNLOAD_OK && handle) {
        static const char *const kCrExports[] = {
            "CR_RemoveContentLayer",
            "CRLayer_Remove",
            NULL
        };
        bool found = false;
        for (int i = 0; kCrExports[i]; ++i) {
            VoidIntFn fn = NULL;
            if (OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, kCrExports[i], (void **)&fn) == OS_DYNLOAD_OK && fn) {
                ulog("Horizon updater: found %s in homebrew_content_redirection (skipping blind invoke)\n", kCrExports[i]);
                found = true;
                break;
            }
        }
        if (!found) {
            ulog("Horizon updater: homebrew_content_redirection loaded (no remove export)\n");
        }
        OSDynLoad_Release(handle);
    } else {
        ulog("Horizon updater: homebrew_content_redirection unavailable (err=%d)\n", (int)err);
    }
}

static uint64_t fnv1a_update(uint64_t hash, const uint8_t *data, size_t len) {
    for (size_t i = 0; i < len; ++i) {
        hash ^= (uint64_t)data[i];
        hash *= 1099511628211ULL;
    }
    return hash;
}

static bool write_all(int fd, const uint8_t *buf, size_t len) {
    size_t written = 0;
    while (written < len) {
        ssize_t n = write(fd, buf + written, len - written);
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        if (n == 0) return false;
        written += (size_t)n;
    }
    return true;
}

static bool verify_files_identical(const char *path_a, const char *path_b, int64_t expected_size, uint64_t *out_fnv) {
    int fa = open(path_a, O_RDONLY);
    if (fa < 0) {
        ulog("Horizon updater: verify open(%s) failed errno=%d\n", path_a, errno);
        return false;
    }
    int fb = open(path_b, O_RDONLY);
    if (fb < 0) {
        ulog("Horizon updater: verify open(%s) failed errno=%d\n", path_b, errno);
        close(fa);
        return false;
    }

    int64_t total = 0;
    uint64_t hash = 14695981039346656037ULL;
    bool ok = true;
    while (true) {
        ssize_t ra = read(fa, g_verify_buf_a, VERIFY_CHUNK_BYTES);
        ssize_t rb = read(fb, g_verify_buf_b, VERIFY_CHUNK_BYTES);
        if (ra < 0 || rb < 0) {
            ulog("Horizon updater: verify read error ra=%ld rb=%ld errno=%d\n", (long)ra, (long)rb, errno);
            ok = false;
            break;
        }
        if (ra != rb) {
            ulog("Horizon updater: verify size mismatch chunk ra=%ld rb=%ld\n", (long)ra, (long)rb);
            ok = false;
            break;
        }
        if (ra == 0) {
            break;
        }
        if (memcmp(g_verify_buf_a, g_verify_buf_b, (size_t)ra) != 0) {
            ulog("Horizon updater: verify byte mismatch at offset %lld\n", (long long)total);
            ok = false;
            break;
        }
        hash = fnv1a_update(hash, g_verify_buf_a, (size_t)ra);
        total += ra;
    }

    close(fa);
    close(fb);

    if (ok && total != expected_size) {
        ulog("Horizon updater: verify total mismatch %lld != %lld\n", (long long)total, (long long)expected_size);
        ok = false;
    }
    if (out_fnv) {
        *out_fnv = hash;
    }
    return ok;
}

static bool overwrite_in_place(const char *pending, const char *target, int64_t pending_size) {
    ulog("Horizon updater: starting in-place overwrite fallback (%lld B)\n", (long long)pending_size);
    int src = open(pending, O_RDONLY);
    if (src < 0) {
        ulog("Horizon updater: in-place open(pending) failed errno=%d\n", errno);
        return false;
    }

    int dst = open(target, O_RDWR);
    if (dst < 0) {
        int e1 = errno;
        dst = open(target, O_WRONLY | O_TRUNC);
        if (dst < 0) {
            ulog("Horizon updater: in-place open(target) failed O_RDWR=%d O_WRONLY|O_TRUNC=%d\n", e1, errno);
            close(src);
            return false;
        }
    }

    int64_t total = 0;
    bool ok = true;
    while (true) {
        ssize_t n = read(src, g_copy_buf, COPY_CHUNK_BYTES);
        if (n < 0) {
            if (errno == EINTR) continue;
            ulog("Horizon updater: in-place read(pending) failed errno=%d\n", errno);
            ok = false;
            break;
        }
        if (n == 0) {
            break;
        }
        if (!write_all(dst, g_copy_buf, (size_t)n)) {
            ulog("Horizon updater: in-place write(target) failed at %lld errno=%d\n", (long long)total, errno);
            ok = false;
            break;
        }
        total += n;
    }
    close(src);

    if (ok && total != pending_size) {
        ulog("Horizon updater: in-place short copy %lld != %lld\n", (long long)total, (long long)pending_size);
        ok = false;
    }
    if (ok) {
        if (ftruncate(dst, (off_t)pending_size) != 0) {
            ulog("Horizon updater: in-place ftruncate(%lld) warn errno=%d\n", (long long)pending_size, errno);
        }
        if (fsync(dst) != 0) {
            ulog("Horizon updater: in-place fsync warn errno=%d\n", errno);
        }
    }
    if (close(dst) != 0) {
        ulog("Horizon updater: in-place close(target) warn errno=%d\n", errno);
    }

    if (!ok) {
        return false;
    }

    uint64_t fnv = 0;
    if (!verify_files_identical(target, pending, pending_size, &fnv)) {
        ulog("Horizon updater: in-place verify FAILED\n");
        return false;
    }
    ulog("Horizon updater: in-place verify OK (%lld B, fnv1a64=0x%016llx)\n",
         (long long)pending_size, (unsigned long long)fnv);

    int rm_rc = remove(pending);
    if (rm_rc != 0) {
        ulog("Horizon updater: warn remove(pending) rc=%d errno=%d\n", rm_rc, errno);
    }
    return true;
}

static int32_t aroma_launch_rel(const char *rel_path) {
    OSDynLoad_Module handle = NULL;
    OSDynLoad_Error err = OSDynLoad_Acquire("homebrew_rpx_loader", &handle);
    if (err != OS_DYNLOAD_OK || !handle) {
        ulog("Horizon updater: homebrew_rpx_loader unavailable (err=%d)\n", (int)err);
        return -1;
    }
    RpxLoaderLaunchFn launch_fn = NULL;
    err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, "RL_LaunchHomebrew", (void **)&launch_fn);
    if (err != OS_DYNLOAD_OK || !launch_fn) {
        err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC, "RPXLoader_LaunchHomebrew", (void **)&launch_fn);
    }
    if (err != OS_DYNLOAD_OK || !launch_fn) {
        ulog("Horizon updater: launch export missing (err=%d)\n", (int)err);
        OSDynLoad_Release(handle);
        return -1;
    }
    int32_t rc = launch_fn(rel_path);
    ulog("Horizon updater: relaunch %s rc=%d\n", rel_path, (int)rc);
    OSDynLoad_Release(handle);
    return rc;
}

int main(int argc, char **argv) {
    (void)argc;
    (void)argv;
    /* Headless ProcUI lifecycle (no WHBGfxInit -> zero GX2 teardown risk). */
    WHBProcInit();

    const char *pending  = "/vol/external01/wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb.pending";
    const char *target   = "/vol/external01/wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";
    const char *log_path = "/vol/external01/wiiu/apps/MCHorizonWiiU/cache/updater.log";
    const char *rel_wuhb = "wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb";

    bool mounted = WHBMountSdCard();
    mkdir("/vol/external01/wiiu/apps/MCHorizonWiiU/cache", 0777);
    g_log_file = fopen(log_path, "w");

    ulog("Horizon updater: started (headless ProcUI, WHBMountSdCard=%d)\n", (int)mounted);
    try_unmount_wuhbrom();

    struct stat st;
    if (stat(pending, &st) == 0 && st.st_size > 0) {
        bool swapped = false;
        int last_rm_rc = 0;
        int last_rm_err = 0;
        int last_rn_rc = 0;
        int last_rn_err = 0;

        /* Brief retry loop for normal unlink + rename first (in case unmount is async). */
        for (int attempt = 1; attempt <= 10; ++attempt) {
            errno = 0;
            int rm_rc = remove(target);
            int rm_err = (rm_rc != 0) ? errno : 0;
            last_rm_rc = rm_rc;
            last_rm_err = rm_err;

            if (rm_rc == 0 || rm_err == ENOENT) {
                errno = 0;
                int rn_rc = rename(pending, target);
                int rn_err = (rn_rc != 0) ? errno : 0;
                last_rn_rc = rn_rc;
                last_rn_err = rn_err;
                if (rn_rc == 0) {
                    swapped = true;
                    ulog("Horizon updater: swapped .pending -> MCHorizonWiiU.wuhb (%lld B) on attempt %d\n",
                         (long long)st.st_size, attempt);
                    break;
                }
                ulog("Horizon updater: attempt %d rename rc=%d errno=%d (rm rc=%d errno=%d)\n",
                     attempt, rn_rc, rn_err, rm_rc, rm_err);
            } else {
                ulog("Horizon updater: attempt %d remove rc=%d errno=%d (target still open?)\n",
                     attempt, rm_rc, rm_err);
                if (attempt >= 3) {
                    /* Target is held open by Aroma wuhbrom:/IOSU FSA; switch to in-place overwrite. */
                    break;
                }
            }
            OSSleepTicks(OSMillisecondsToTicks(100));
        }

        if (!swapped) {
            ulog("Horizon updater: rename path unsuccessful (last rm rc=%d errno=%d, rn rc=%d errno=%d)\n",
                 last_rm_rc, last_rm_err, last_rn_rc, last_rn_err);
            if (overwrite_in_place(pending, target, (int64_t)st.st_size)) {
                swapped = true;
                ulog("Horizon updater: update APPLIED via verified in-place overwrite (%lld B)\n",
                     (long long)st.st_size);
            } else {
                ulog("Horizon updater: update FAILED (both rename and in-place overwrite failed)\n");
            }
        }
    } else {
        ulog("Horizon updater: no .pending payload found (errno=%d)\n", errno);
    }

    if (g_log_file) {
        fclose(g_log_file);
        g_log_file = NULL;
    }

    if (mounted) {
        WHBUnmountSdCard();
    }

    const bool is_placeholder = (OSGetTitleID() >> 32) == UINT32_MAX;
    const int32_t launch_rc = aroma_launch_rel(rel_wuhb);
    if (launch_rc != 0 && !is_placeholder) {
        SYSLaunchMenu();
    }

    if (!is_placeholder) {
        while (WHBProcIsRunning()) {
            OSSleepTicks(OSMillisecondsToTicks(16));
        }
    }

    WHBProcShutdown();
    OSReport("Horizon updater: WHBProcShutdown complete\n");
    return 0;
}
