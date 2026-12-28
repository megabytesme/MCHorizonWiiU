/* Standalone Unified Horizon Night Launcher backend (no horizon-client linked).
 * Dynamically discovers installed per-version engines and prepared data packs
 * under <app_root>/engines/ and <app_root>/.local/horizon-client/, persists
 * version selection, writes zeroizable launch tickets, and chain-loads via
 * Aroma's homebrew_rpx_loader. */
#include "../platform/src/aroma_launch.h"

#include <coreinit/debug.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

enum {
   WIRE_ROWS = 6,
   WIRE_ACTIVE = 0,
   WIRE_SELECTED = 1,
   WIRE_DISABLED = 2,
   WIRE_SWAP_AB = 1,
   WIRE_TOUCH = 4,

   CMD_REFRESH = 0,
   CMD_OPEN_PROFILES = 1,
   CMD_OPEN_LIBRARY = 2,
   CMD_OPEN_VERSIONS = 3,
   CMD_OPEN_SETTINGS = 4,
   CMD_BACK = 5,
   CMD_LEFT = 6,
   CMD_RIGHT = 7,
   CMD_ACTIVATE = 8,
   CMD_TICK = 12,
   CMD_SHUTDOWN = 13,
   CMD_OPEN_AGENT = 14,
};

typedef struct WireRow {
   char label[46];
   char detail[64];
   uint8_t state;
} WireRow;

typedef struct WireMenu {
   char title[30];
   char description[100];
   char profile[28];
   char play_detail[52];
   WireRow rows[WIRE_ROWS];
   uint8_t count;
   uint8_t mode;
   uint8_t ready;
   uint8_t settings;
   char input[253];
   uint16_t input_limit;
} WireMenu;

typedef enum UnifiedPage {
   UPAGE_HOME = 0,
   UPAGE_VERSIONS = 1,
   UPAGE_PROFILES = 2,
   UPAGE_SETTINGS = 3,
   UPAGE_LIBRARY = 4,
   UPAGE_AGENT = 5,
} UnifiedPage;

static char g_app_root[256] = "/vol/external01/wiiu/apps/MCHorizonWiiU";
static HorizonDiscoveredEngine g_engines[HORIZON_ENGINE_MAX_DISCOVERED];
static uint32_t g_engine_count = 0;
static uint32_t g_selected_engine = 0;
static uint32_t g_selected_profile = 0;
static bool g_swap_ab = false;
static bool g_touch = true;
static UnifiedPage g_page = UPAGE_HOME;
static bool g_initialized = false;
static char g_status_note[100] = "";

static const char *const kProfiles[2] = {"Player", "Guest"};

void horizon_wiiu_init_app_root(const char *argv0)
{
   if (argv0 && strncmp(argv0, "/vol/external01/", 16) == 0) {
      const char *slash = strrchr(argv0, '/');
      if (slash && slash > argv0) {
         size_t len = (size_t)(slash - argv0);
         if (len >= sizeof(g_app_root))
            len = sizeof(g_app_root) - 1;
         memcpy(g_app_root, argv0, len);
         g_app_root[len] = '\0';
      }
   }
   OSReport("Horizon unified: app_root=%s\n", g_app_root);
}

const char *horizon_wiiu_app_root(void)
{
   return g_app_root;
}

static void copy_fixed(char *dst, size_t cap, const char *src)
{
   memset(dst, 0, cap);
   if (!src)
      return;
   size_t len = strlen(src);
   if (len >= cap)
      len = cap - 1;
   memcpy(dst, src, len);
}

static void refresh_engines(void)
{
   g_engine_count = horizon_wiiu_discover_engines(
       g_app_root, g_engines, HORIZON_ENGINE_MAX_DISCOVERED);
   char saved[HORIZON_ENGINE_VER_CAP] = {0};
   if (horizon_wiiu_read_selected_version(g_app_root, saved, sizeof(saved)) > 0) {
      for (uint32_t i = 0; i < g_engine_count; ++i) {
         if (strcmp(g_engines[i].version, saved) == 0) {
            g_selected_engine = i;
            return;
         }
      }
   }
   /* Default to the newest ready version (engine + data), else first discovered. */
   g_selected_engine = 0;
   for (uint32_t i = 0; i < g_engine_count; ++i) {
      if (g_engines[i].has_engine && g_engines[i].has_data) {
         g_selected_engine = i;
         return;
      }
   }
}

static void ensure_init(void)
{
   if (!g_initialized) {
      g_initialized = true;
      refresh_engines();
   }
}

static void format_mib(char *out, size_t cap, uint64_t bytes)
{
   const unsigned whole = (unsigned)(bytes / (1024ULL * 1024ULL));
   const unsigned tenths = (unsigned)(((bytes % (1024ULL * 1024ULL)) * 10ULL) / (1024ULL * 1024ULL));
   snprintf(out, cap, "%u.%u MB", whole, tenths);
}

static void populate_menu(WireMenu *out)
{
   memset(out, 0, sizeof(*out));
   out->settings = (g_swap_ab ? WIRE_SWAP_AB : 0) | (g_touch ? WIRE_TOUCH : 0);
   copy_fixed(out->profile, sizeof(out->profile), kProfiles[g_selected_profile]);

   if (g_engine_count > 0 && g_selected_engine < g_engine_count) {
      const HorizonDiscoveredEngine *e = &g_engines[g_selected_engine];
      char detail[64];
      if (e->has_engine && e->has_data) {
         snprintf(detail, sizeof(detail), "Minecraft %s (Engine + Data ready)", e->version);
         out->ready = 1;
      } else if (e->has_engine) {
         snprintf(detail, sizeof(detail), "Minecraft %s (Data pack missing)", e->version);
         out->ready = 0;
      } else {
         snprintf(detail, sizeof(detail), "Minecraft %s (Engine RPX missing)", e->version);
         out->ready = 0;
      }
      copy_fixed(out->play_detail, sizeof(out->play_detail), detail);
   } else {
      copy_fixed(out->play_detail, sizeof(out->play_detail), "No engines found in engines/");
      out->ready = 0;
   }

   if (g_page == UPAGE_HOME) {
      if (g_status_note[0]) {
         copy_fixed(out->description, sizeof(out->description), g_status_note);
      } else if (g_engine_count > 0) {
         char desc[100];
         snprintf(desc, sizeof(desc), "Unified Horizon Night: %u version(s) discovered on SD.",
                  (unsigned)g_engine_count);
         copy_fixed(out->description, sizeof(out->description), desc);
      } else {
         copy_fixed(out->description, sizeof(out->description),
                    "Install engine RPX under engines/<ver>/ and data under .local/horizon-client/<ver>/.");
      }
      return;
   }

   if (g_page == UPAGE_VERSIONS) {
      copy_fixed(out->title, sizeof(out->title), "Version & resources");
      copy_fixed(out->description, sizeof(out->description),
                 "Select which installed Minecraft engine to chain-load.");
      uint8_t n = (uint8_t)(g_engine_count < WIRE_ROWS ? g_engine_count : WIRE_ROWS);
      out->count = n;
      for (uint8_t i = 0; i < n; ++i) {
         const HorizonDiscoveredEngine *e = &g_engines[i];
         char label[46];
         char detail[64];
         snprintf(label, sizeof(label), "Minecraft %.31s", e->version);
         if (e->has_engine && e->has_data) {
            char sz[24];
            format_mib(sz, sizeof(sz), e->engine_bytes);
            snprintf(detail, sizeof(detail), "Engine OK (%s) | Data OK", sz);
         } else if (e->has_engine) {
            snprintf(detail, sizeof(detail), "Engine OK | Data Missing");
         } else {
            snprintf(detail, sizeof(detail), "Engine Missing | Data OK");
         }
         copy_fixed(out->rows[i].label, sizeof(out->rows[i].label), label);
         copy_fixed(out->rows[i].detail, sizeof(out->rows[i].detail), detail);
         out->rows[i].state = (i == g_selected_engine)
                                  ? WIRE_SELECTED
                                  : (e->has_engine ? WIRE_ACTIVE : WIRE_DISABLED);
      }
      if (n == 0) {
         out->count = 1;
         copy_fixed(out->rows[0].label, sizeof(out->rows[0].label), "No versions discovered");
         copy_fixed(out->rows[0].detail, sizeof(out->rows[0].detail),
                    "Add engines/<ver>/horizon-engine-<ver>.rpx");
         out->rows[0].state = WIRE_DISABLED;
      }
      return;
   }

   if (g_page == UPAGE_PROFILES) {
      copy_fixed(out->title, sizeof(out->title), "Offline profiles");
      copy_fixed(out->description, sizeof(out->description),
                 "Choose the profile passed in launch-ticket.json.");
      out->count = 2;
      for (uint8_t i = 0; i < 2; ++i) {
         copy_fixed(out->rows[i].label, sizeof(out->rows[i].label), kProfiles[i]);
         copy_fixed(out->rows[i].detail, sizeof(out->rows[i].detail),
                    i == g_selected_profile ? "Active profile" : "Offline profile");
         out->rows[i].state = (i == g_selected_profile) ? WIRE_SELECTED : WIRE_ACTIVE;
      }
      return;
   }

   if (g_page == UPAGE_SETTINGS) {
      copy_fixed(out->title, sizeof(out->title), "Settings");
      copy_fixed(out->description, sizeof(out->description),
                 "Unified launcher preferences.");
      out->count = 2;
      copy_fixed(out->rows[0].label, sizeof(out->rows[0].label), "Swap A and B");
      copy_fixed(out->rows[0].detail, sizeof(out->rows[0].detail), g_swap_ab ? "On" : "Off");
      out->rows[0].state = g_swap_ab ? WIRE_SELECTED : WIRE_ACTIVE;
      copy_fixed(out->rows[1].label, sizeof(out->rows[1].label), "GamePad touch");
      copy_fixed(out->rows[1].detail, sizeof(out->rows[1].detail), g_touch ? "On" : "Off");
      out->rows[1].state = g_touch ? WIRE_SELECTED : WIRE_ACTIVE;
      return;
   }

   if (g_page == UPAGE_LIBRARY) {
      copy_fixed(out->title, sizeof(out->title), "Worlds & servers");
      copy_fixed(out->description, sizeof(out->description),
                 "Launch an engine to browse worlds (DataVersion protected).");
      out->count = 1;
      copy_fixed(out->rows[0].label, sizeof(out->rows[0].label), "Rescan SD card engines");
      copy_fixed(out->rows[0].detail, sizeof(out->rows[0].detail),
                 "Refresh engines/ and .local/horizon-client/");
      out->rows[0].state = WIRE_ACTIVE;
      return;
   }

   copy_fixed(out->title, sizeof(out->title), "About Horizon Wii U");
   copy_fixed(out->description, sizeof(out->description),
              "Standalone Unified Night Launcher (Aroma RPX chain-loader).");
   out->count = 1;
   copy_fixed(out->rows[0].label, sizeof(out->rows[0].label), "Back");
   copy_fixed(out->rows[0].detail, sizeof(out->rows[0].detail), "Return to Play");
   out->rows[0].state = WIRE_ACTIVE;
}

void horizon_night_local(WireMenu *output,
                         uint8_t command,
                         uint8_t index,
                         const uint8_t *input,
                         size_t len)
{
   (void)input;
   (void)len;
   if (!output)
      return;
   ensure_init();

   switch (command) {
   case CMD_OPEN_VERSIONS:
      refresh_engines();
      g_page = UPAGE_VERSIONS;
      break;
   case CMD_OPEN_PROFILES:
      g_page = UPAGE_PROFILES;
      break;
   case CMD_OPEN_SETTINGS:
      g_page = UPAGE_SETTINGS;
      break;
   case CMD_OPEN_LIBRARY:
      g_page = UPAGE_LIBRARY;
      break;
   case CMD_OPEN_AGENT:
      g_page = UPAGE_AGENT;
      break;
   case CMD_BACK:
      g_page = UPAGE_HOME;
      break;
   case CMD_ACTIVATE:
      if (g_page == UPAGE_VERSIONS && index < g_engine_count) {
         if (g_engines[index].has_engine) {
            g_selected_engine = index;
            horizon_wiiu_write_selected_version(g_app_root, g_engines[index].version);
            snprintf(g_status_note, sizeof(g_status_note),
                     "Selected Minecraft %s.", g_engines[index].version);
            OSReport("Horizon unified: selected version=%s\n", g_engines[index].version);
            g_page = UPAGE_HOME;
         }
      } else if (g_page == UPAGE_PROFILES && index < 2) {
         g_selected_profile = index;
         g_page = UPAGE_HOME;
      } else if (g_page == UPAGE_SETTINGS) {
         if (index == 0)
            g_swap_ab = !g_swap_ab;
         else if (index == 1)
            g_touch = !g_touch;
      } else if (g_page == UPAGE_LIBRARY) {
         refresh_engines();
         g_page = UPAGE_HOME;
      } else {
         g_page = UPAGE_HOME;
      }
      break;
   case CMD_REFRESH:
   case CMD_TICK:
   case CMD_SHUTDOWN:
   default:
      break;
   }
   populate_menu(output);
}

int32_t horizon_hosted_game_run(void)
{
   ensure_init();
   if (g_engine_count == 0 || g_selected_engine >= g_engine_count) {
      OSReport("Horizon unified: cannot launch, no engines discovered\n");
      return 2;
   }
   const HorizonDiscoveredEngine *e = &g_engines[g_selected_engine];
   if (!e->has_engine || !e->has_data) {
      OSReport("Horizon unified: version %s incomplete (engine=%u data=%u)\n",
               e->version, (unsigned)e->has_engine, (unsigned)e->has_data);
      return 2;
   }
   char launcher_rel[300];
   snprintf(launcher_rel, sizeof(launcher_rel), "%.255s/HorizonWiiU.wuhb", g_app_root);
   if (horizon_wiiu_write_launch_ticket(
           g_app_root, e->version, e->engine_rel_path, launcher_rel,
           kProfiles[g_selected_profile], kProfiles[g_selected_profile],
           "default", NULL, NULL, NULL) != 0) {
      return 3;
   }
   const int32_t rc = horizon_wiiu_aroma_launch_rpx(e->engine_rel_path);
   if (rc == 0) {
      OSReport("Horizon unified: Aroma chain-load initiated for %s (%s)\n",
               e->version, e->engine_rel_path);
      return 0;
   }
   snprintf(g_status_note, sizeof(g_status_note),
            "Ticket written for %s (boot engine RPX directly in Cemu).", e->version);
   OSReport("Horizon unified: Aroma loader absent; ticket ready at %s/private/launch-ticket.json\n",
            g_app_root);
   return 0;
}

/* Stubs for optional symbols referenced by pregame/cafe.rs when hosted. */
bool horizon_night_mcp_tick(bool on_home)
{
   (void)on_home;
   return false;
}

int32_t horizon_swkbd_request(const uint16_t *initial, int32_t max_units)
{
   (void)initial;
   (void)max_units;
   return -1;
}

int32_t horizon_swkbd_request_private(int32_t max_units)
{
   (void)max_units;
   return -1;
}

int32_t horizon_swkbd_take_result(uint8_t *text, size_t capacity, size_t *length)
{
   (void)text;
   (void)capacity;
   if (length)
      *length = 0;
   return 0;
}

void horizon_swkbd_close(void) {}
void shell_stop_loading_music(void) {}
