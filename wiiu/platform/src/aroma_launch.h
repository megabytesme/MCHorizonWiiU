#ifndef HORIZON_WIIU_AROMA_LAUNCH_H
#define HORIZON_WIIU_AROMA_LAUNCH_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
   HORIZON_ENGINE_VER_CAP = 32,
   HORIZON_ENGINE_PATH_CAP = 256,
   HORIZON_ENGINE_MAX_DISCOVERED = 16,
};

typedef struct HorizonDiscoveredEngine {
   char version[HORIZON_ENGINE_VER_CAP];
   char engine_rel_path[HORIZON_ENGINE_PATH_CAP];
   uint64_t engine_bytes;
   uint64_t data_bytes;
   uint8_t has_engine;
   uint8_t has_data;
   uint8_t reserved[6];
} HorizonDiscoveredEngine;

/* Unmount the currently running .wuhb bundle via Aroma's homebrew_rpx_loader
 * (RL_UnmountCurrentRunningBundle) to release IOSU's wuhbrom: handle before
 * replacing the active .wuhb file on SD. Do NOT read /vol/content afterward.
 * Returns 0 on success, or a negative RPXLoaderStatus / -1 when unavailable. */
int32_t horizon_wiiu_aroma_unmount_current_bundle(void);

/* Normalize a Cafe SD path (/vol/external01/...) to SD-relative and request
 * Aroma's homebrew_rpx_loader to chain-load the target .rpx/.wuhb.
 * Returns 0 on Aroma handoff success, or -1 when Aroma's loader is absent. */
int32_t horizon_wiiu_aroma_launch_rpx(const char *path);

/* Dynamically scan <app_root>/engines/ and <app_root>/.local/horizon-client/
 * to discover all installed versions without hardcoded version lock-in. */
uint32_t horizon_wiiu_discover_engines(const char *app_root,
                                       HorizonDiscoveredEngine *out,
                                       uint32_t max_entries);

/* Write <app_root>/private/launch-ticket.json for launcher -> engine handoff. */
int32_t horizon_wiiu_write_launch_ticket(const char *app_root,
                                         const char *version,
                                         const char *engine_rel,
                                         const char *launcher_rel,
                                         const char *profile_name,
                                         const char *profile_identity,
                                         const char *instance_name,
                                         const char *world_or_null,
                                         const char *server_or_null,
                                         const char *session_token_or_null);

/* Read <app_root>/private/launch-ticket.json into buf (NUL-terminated), then
 * overwrite the ticket file with zero bytes and unlink it so ephemeral tokens
 * are never left on the SD card. Returns byte length > 0 on success, 0 if no
 * ticket exists, or -1 on error. */
int32_t horizon_wiiu_consume_launch_ticket(const char *app_root,
                                           char *buf,
                                           size_t buf_cap);

int32_t horizon_wiiu_read_selected_version(const char *app_root,
                                           char *out_ver,
                                           size_t cap);

int32_t horizon_wiiu_write_selected_version(const char *app_root,
                                            const char *version);

#ifdef __cplusplus
}
#endif

#endif /* HORIZON_WIIU_AROMA_LAUNCH_H */
