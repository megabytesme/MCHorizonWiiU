#include "aroma_launch.h"

#include <coreinit/debug.h>
#include <coreinit/dynload.h>
#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

typedef int32_t (*RpxLoaderLaunchFn)(const char *path);
typedef int32_t (*RpxLoaderUnmountFn)(void);
typedef int32_t (*RpxLoaderGetVersionFn)(uint32_t *out_version);

int32_t horizon_wiiu_aroma_unmount_current_bundle(void)
{
   OSDynLoad_Module handle = NULL;
   OSDynLoad_Error err = OSDynLoad_Acquire("homebrew_rpx_loader", &handle);
   if (err != OS_DYNLOAD_OK || !handle) {
      OSReport("Horizon aroma: homebrew_rpx_loader unavailable for unmount (err=%d)\n",
               (int)err);
      return -1;
   }

   RpxLoaderGetVersionFn ver_fn = NULL;
   if (OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC,
                            "RL_GetVersion", (void **)&ver_fn) == OS_DYNLOAD_OK && ver_fn) {
      uint32_t api_ver = 0;
      int32_t vrc = ver_fn(&api_ver);
      OSReport("Horizon aroma: homebrew_rpx_loader API version=%u (rc=%d)\n",
               (unsigned)api_ver, (int)vrc);
   }

   RpxLoaderUnmountFn unmount_fn = NULL;
   err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC,
                              "RL_UnmountCurrentRunningBundle", (void **)&unmount_fn);
   if (err != OS_DYNLOAD_OK || !unmount_fn) {
      err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC,
                                 "RPXLoader_UnmountCurrentRunningBundle", (void **)&unmount_fn);
   }
   if (err != OS_DYNLOAD_OK || !unmount_fn) {
      OSReport("Horizon aroma: RL_UnmountCurrentRunningBundle export missing (err=%d)\n",
               (int)err);
      OSDynLoad_Release(handle);
      return -1;
   }

   const int32_t rc = unmount_fn();
   OSReport("Horizon aroma: RL_UnmountCurrentRunningBundle() rc=%d\n", (int)rc);
   OSDynLoad_Release(handle);
   return rc;
}

static const char *strip_sd_prefix(const char *path)
{
   if (!path)
      return "";
   static const char *const prefixes[] = {
      "/vol/external01/",
      "fs:/vol/external01/",
      "sd:/",
      "sd:",
   };
   for (size_t i = 0; i < sizeof(prefixes) / sizeof(prefixes[0]); ++i) {
      const size_t len = strlen(prefixes[i]);
      if (strncmp(path, prefixes[i], len) == 0)
         return path + len;
   }
   while (*path == '/')
      ++path;
   return path;
}

int32_t horizon_wiiu_aroma_launch_rpx(const char *path)
{
   if (!path || !path[0])
      return -1;
   const char *rel = strip_sd_prefix(path);
   OSDynLoad_Module handle = NULL;
   OSDynLoad_Error err = OSDynLoad_Acquire("homebrew_rpx_loader", &handle);
   if (err != OS_DYNLOAD_OK || !handle) {
      OSReport("Horizon aroma: homebrew_rpx_loader unavailable (err=%d) for %s\n",
               (int)err, rel);
      return -1;
   }

   RpxLoaderLaunchFn launch_fn = NULL;
   err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC,
                              "RL_LaunchHomebrew", (void **)&launch_fn);
   if (err != OS_DYNLOAD_OK || !launch_fn) {
      err = OSDynLoad_FindExport(handle, OS_DYNLOAD_EXPORT_FUNC,
                                 "RPXLoader_LaunchHomebrew", (void **)&launch_fn);
   }
   if (err != OS_DYNLOAD_OK || !launch_fn) {
      OSReport("Horizon aroma: launch export missing in homebrew_rpx_loader (err=%d)\n",
               (int)err);
      OSDynLoad_Release(handle);
      return -1;
   }

   const int32_t rc = launch_fn(rel);
   OSReport("Horizon aroma: chain-load requested path=%s rc=%d\n", rel, (int)rc);
   OSDynLoad_Release(handle);
   return rc == 0 ? 0 : -1;
}

static bool valid_version_name(const char *name)
{
   if (!name || !name[0] || name[0] == '.')
      return false;
   const size_t len = strlen(name);
   if (len >= HORIZON_ENGINE_VER_CAP)
      return false;
   for (size_t i = 0; i < len; ++i) {
      const char c = name[i];
      const bool ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') ||
                      (c >= 'A' && c <= 'Z') || c == '.' || c == '-' || c == '_';
      if (!ok)
         return false;
   }
   return true;
}

static bool file_size_if_regular(const char *path, uint64_t *out_bytes)
{
   struct stat st;
   if (stat(path, &st) != 0 || !S_ISREG(st.st_mode) || st.st_size <= 0)
      return false;
   if (out_bytes)
      *out_bytes = (uint64_t)st.st_size;
   return true;
}

static int compare_versions_desc(const void *a, const void *b)
{
   const HorizonDiscoveredEngine *ea = (const HorizonDiscoveredEngine *)a;
   const HorizonDiscoveredEngine *eb = (const HorizonDiscoveredEngine *)b;
   /* Numeric dot-separated comparison, newest first (e.g. 26.4.1 before 26.3). */
   const char *pa = ea->version;
   const char *pb = eb->version;
   while (*pa || *pb) {
      if (*pa >= '0' && *pa <= '9' && *pb >= '0' && *pb <= '9') {
         char *enda = NULL;
         char *endb = NULL;
         const unsigned long va = strtoul(pa, &enda, 10);
         const unsigned long vb = strtoul(pb, &endb, 10);
         if (va != vb)
            return (vb > va) ? 1 : -1;
         pa = enda;
         pb = endb;
      } else {
         if (*pa != *pb)
            return ((unsigned char)*pb) - ((unsigned char)*pa);
         if (*pa) ++pa;
         if (*pb) ++pb;
      }
   }
   return 0;
}

static void add_or_update_version(const char *app_root,
                                  const char *version,
                                  HorizonDiscoveredEngine *out,
                                  uint32_t *count,
                                  uint32_t max_entries)
{
   if (!valid_version_name(version))
      return;
   for (uint32_t i = 0; i < *count; ++i) {
      if (strcmp(out[i].version, version) == 0)
         return;
   }
   if (*count >= max_entries)
      return;

   HorizonDiscoveredEngine entry;
   memset(&entry, 0, sizeof(entry));
   snprintf(entry.version, sizeof(entry.version), "%.31s", version);

   char engine_full[640];
   snprintf(engine_full, sizeof(engine_full), "%.255s/engines/%.31s/horizon-engine-%.31s.rpx",
            app_root, version, version);
   if (file_size_if_regular(engine_full, &entry.engine_bytes)) {
      entry.has_engine = 1;
      snprintf(entry.engine_rel_path, sizeof(entry.engine_rel_path), "%.255s",
               strip_sd_prefix(engine_full));
   }

   char data_bin[640];
   snprintf(data_bin, sizeof(data_bin), "%.255s/.local/horizon-client/%.31s/horizon-data.bin",
            app_root, version);
   if (file_size_if_regular(data_bin, &entry.data_bytes)) {
      entry.has_data = 1;
   } else {
      char manifest[640];
      snprintf(manifest, sizeof(manifest), "%.255s/.local/horizon-client/%.31s/horizon-resources.json",
               app_root, version);
      if (file_size_if_regular(manifest, &entry.data_bytes))
         entry.has_data = 1;
   }

   if (entry.has_engine || entry.has_data) {
      out[*count] = entry;
      (*count)++;
   }
}

static void scan_dir_versions(const char *app_root,
                              const char *subdir,
                              HorizonDiscoveredEngine *out,
                              uint32_t *count,
                              uint32_t max_entries)
{
   char dir_path[384];
   snprintf(dir_path, sizeof(dir_path), "%s/%s", app_root, subdir);
   DIR *dir = opendir(dir_path);
   if (!dir)
      return;
   struct dirent *ent;
   while ((ent = readdir(dir)) != NULL) {
      add_or_update_version(app_root, ent->d_name, out, count, max_entries);
   }
   closedir(dir);
}

uint32_t horizon_wiiu_discover_engines(const char *app_root,
                                       HorizonDiscoveredEngine *out,
                                       uint32_t max_entries)
{
   if (!app_root || !out || max_entries == 0)
      return 0;
   uint32_t count = 0;
   scan_dir_versions(app_root, "engines", out, &count, max_entries);
   scan_dir_versions(app_root, ".local/horizon-client", out, &count, max_entries);
   if (count > 1)
      qsort(out, count, sizeof(HorizonDiscoveredEngine), compare_versions_desc);
   OSReport("Horizon unified: discovered %u version(s) under %s\n",
            (unsigned)count, app_root);
   for (uint32_t i = 0; i < count; ++i) {
      OSReport("Horizon unified:   [%u] ver=%s engine=%u (%llu B) data=%u (%llu B)\n",
               (unsigned)i, out[i].version, (unsigned)out[i].has_engine,
               (unsigned long long)out[i].engine_bytes,
               (unsigned)out[i].has_data,
               (unsigned long long)out[i].data_bytes);
   }
   return count;
}

static void write_json_escaped(FILE *fp, const char *s)
{
   fputc('"', fp);
   for (; s && *s; ++s) {
      if (*s == '"' || *s == '\\') {
         fputc('\\', fp);
         fputc(*s, fp);
      } else if ((unsigned char)*s >= 0x20) {
         fputc(*s, fp);
      }
   }
   fputc('"', fp);
}

static void ensure_private_dir(const char *app_root)
{
   char priv[384];
   snprintf(priv, sizeof(priv), "%s/private", app_root);
   (void)mkdir(priv, 0777);
}

int32_t horizon_wiiu_write_launch_ticket(const char *app_root,
                                         const char *version,
                                         const char *engine_rel,
                                         const char *launcher_rel,
                                         const char *profile_name,
                                         const char *profile_identity,
                                         const char *instance_name,
                                         const char *world_or_null,
                                         const char *server_or_null,
                                         const char *session_token_or_null)
{
   if (!app_root || !version || !engine_rel)
      return -1;
   ensure_private_dir(app_root);
   char path[384];
   snprintf(path, sizeof(path), "%s/private/launch-ticket.json", app_root);
   FILE *fp = fopen(path, "wb");
   if (!fp) {
      OSReport("Horizon unified: failed to open launch ticket %s (errno=%d)\n",
               path, errno);
      return -1;
   }
   fputs("{\n  \"schema\": 1,\n  \"version\": ", fp);
   write_json_escaped(fp, version);
   fputs(",\n  \"engine_rpx\": ", fp);
   write_json_escaped(fp, strip_sd_prefix(engine_rel));
   fputs(",\n  \"launcher_wuhb\": ", fp);
   write_json_escaped(fp, launcher_rel ? strip_sd_prefix(launcher_rel)
                                       : "wiiu/apps/MCHorizonWiiU/MCHorizonWiiU.wuhb");
   fputs(",\n  \"profile_name\": ", fp);
   write_json_escaped(fp, profile_name ? profile_name : "Player");
   fputs(",\n  \"profile_identity\": ", fp);
   write_json_escaped(fp, profile_identity ? profile_identity : "Player");
   fputs(",\n  \"instance\": ", fp);
   write_json_escaped(fp, instance_name ? instance_name : "default");
   fputs(",\n  \"world\": ", fp);
   if (world_or_null && world_or_null[0])
      write_json_escaped(fp, world_or_null);
   else
      fputs("null", fp);
   fputs(",\n  \"server\": ", fp);
   if (server_or_null && server_or_null[0])
      write_json_escaped(fp, server_or_null);
   else
      fputs("null", fp);
   fputs(",\n  \"session_token\": ", fp);
   if (session_token_or_null && session_token_or_null[0])
      write_json_escaped(fp, session_token_or_null);
   else
      fputs("null", fp);
   fputs("\n}\n", fp);
   fflush(fp);
   const int close_rc = fclose(fp);
   OSReport("Horizon unified: wrote launch ticket %s (version=%s rc=%d)\n",
            path, version, close_rc);
   return close_rc == 0 ? 0 : -1;
}

int32_t horizon_wiiu_consume_launch_ticket(const char *app_root,
                                           char *buf,
                                           size_t buf_cap)
{
   if (!app_root || !buf || buf_cap < 2)
      return -1;
   char path[384];
   snprintf(path, sizeof(path), "%s/private/launch-ticket.json", app_root);
   FILE *fp = fopen(path, "rb");
   if (!fp)
      return 0;
   const size_t n = fread(buf, 1, buf_cap - 1, fp);
   buf[n] = '\0';
   fclose(fp);

   /* Zeroize file contents on SD before unlinking so ephemeral tokens do not persist. */
   FILE *zw = fopen(path, "r+b");
   if (zw) {
      uint8_t zeros[256];
      memset(zeros, 0, sizeof(zeros));
      size_t rem = n > 0 ? n : sizeof(zeros);
      while (rem > 0) {
         const size_t chunk = rem < sizeof(zeros) ? rem : sizeof(zeros);
         (void)fwrite(zeros, 1, chunk, zw);
         rem -= chunk;
      }
      fflush(zw);
      fclose(zw);
   }
   (void)unlink(path);
   OSReport("Horizon unified: consumed & zeroized launch ticket (%u B)\n", (unsigned)n);
   return (int32_t)n;
}

int32_t horizon_wiiu_read_selected_version(const char *app_root,
                                           char *out_ver,
                                           size_t cap)
{
   if (!app_root || !out_ver || cap < 2)
      return -1;
   char path[384];
   snprintf(path, sizeof(path), "%s/private/selected-version.txt", app_root);
   FILE *fp = fopen(path, "rb");
   if (!fp)
      return 0;
   const size_t n = fread(out_ver, 1, cap - 1, fp);
   fclose(fp);
   size_t len = n;
   while (len > 0 && (out_ver[len - 1] == '\n' || out_ver[len - 1] == '\r' ||
                      out_ver[len - 1] == ' ' || out_ver[len - 1] == '\t'))
      --len;
   out_ver[len] = '\0';
   return valid_version_name(out_ver) ? (int32_t)len : 0;
}

int32_t horizon_wiiu_write_selected_version(const char *app_root,
                                            const char *version)
{
   if (!app_root || !valid_version_name(version))
      return -1;
   ensure_private_dir(app_root);
   char path[384];
   snprintf(path, sizeof(path), "%s/private/selected-version.txt", app_root);
   FILE *fp = fopen(path, "wb");
   if (!fp)
      return -1;
   fputs(version, fp);
   fputc('\n', fp);
   fflush(fp);
   return fclose(fp) == 0 ? 0 : -1;
}
