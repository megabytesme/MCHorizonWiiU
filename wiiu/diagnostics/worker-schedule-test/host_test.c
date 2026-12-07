#include <assert.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define HORIZON_WORKER_OBSERVE_MARKER "/tmp/horizon_ws_test_observe.enable"
#define HORIZON_CORE_PIN_MARKER "/tmp/horizon_ws_test_pin.enable"
#define HORIZON_WORKER_NICE_MARKER "/tmp/horizon_ws_test_nice.enable"

#include "worker_schedule.c"

static OSThread g_sim_thread = { .priority = 16, .affinity = 7 };
static uint32_t g_set_priority_calls = 0;
static char g_report_buf[4096];
static size_t g_report_len = 0;

void OSReport(const char *fmt, ...)
{
   va_list ap;
   va_start(ap, fmt);
   int n = vsnprintf(g_report_buf + g_report_len,
                     sizeof(g_report_buf) - g_report_len, fmt, ap);
   va_end(ap);
   if (n > 0) {
      size_t added = (size_t)n;
      if (g_report_len + added >= sizeof(g_report_buf)) {
         g_report_len = sizeof(g_report_buf) - 1;
      } else {
         g_report_len += added;
      }
   }
}

OSThread *OSGetCurrentThread(void) { return &g_sim_thread; }
int32_t OSGetThreadPriority(OSThread *thread) { return thread ? thread->priority : -1; }
int OSSetThreadPriority(OSThread *thread, int32_t priority)
{
   if (!thread) return 0;
   thread->priority = priority;
   g_set_priority_calls++;
   return 1;
}
uint32_t OSGetThreadAffinity(OSThread *thread) { return thread ? thread->affinity : 0; }
int OSSetThreadAffinity(OSThread *thread, uint32_t affinity)
{
   if (!thread) return 0;
   thread->affinity = affinity;
   return 1;
}

static int g_checks_passed = 0;
#define CHECK(cond) do { \
   if (!(cond)) { \
      fprintf(stderr, "FAIL at %s:%d: %s\n", __FILE__, __LINE__, #cond); \
      exit(1); \
   } \
   g_checks_passed++; \
} while (0)

int main(void)
{
   /* Create temporary nice marker so ensure_markers_initialized enables it. */
   unlink(HORIZON_WORKER_OBSERVE_MARKER);
   unlink(HORIZON_CORE_PIN_MARKER);
   FILE *f = fopen(HORIZON_WORKER_NICE_MARKER, "wb");
   CHECK(f != NULL);
   fclose(f);

   /* 1. Policy helper checks for all defined roles. */
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_MAIN) == false);
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK) == false);
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_REGION_WRITE) == false);

   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_STREAM) == true);
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_MESH) == true);
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_PROTO_SAVE) == true);
   CHECK(horizon_worker_schedule_should_demote_role(HORIZON_SCHEDULE_ROLE_CHUNK_DECODE) == true);

   /* 2. Boundary / invalid roles must NOT be demoted. */
   CHECK(horizon_worker_schedule_should_demote_role(ROLES) == false);
   CHECK(horizon_worker_schedule_should_demote_role(ROLES + 1) == false);
   CHECK(horizon_worker_schedule_should_demote_role(100u) == false);
   CHECK(horizon_worker_schedule_should_demote_role(UINT32_MAX) == false);

   /* 3. Runtime behavior via pin_role() and begin()/end(). */
   CHECK(horizon_worker_schedule_nice_enabled() == true);
   CHECK(horizon_worker_schedule_is_settled() == false);
   CHECK(strstr(g_report_buf, "protected={main,integrated-tick,region-write}") != NULL);
   CHECK(strstr(g_report_buf, "demoted={stream,mesh,proto-save,chunk-decode}") != NULL);

   const uint32_t protected_roles[] = {
      HORIZON_SCHEDULE_ROLE_MAIN,
      HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK,
      HORIZON_SCHEDULE_ROLE_REGION_WRITE,
   };
   const uint32_t background_roles[] = {
      HORIZON_SCHEDULE_ROLE_STREAM,
      HORIZON_SCHEDULE_ROLE_MESH,
      HORIZON_SCHEDULE_ROLE_PROTO_SAVE,
      HORIZON_SCHEDULE_ROLE_CHUNK_DECODE,
   };

   /* 3a. Initial loading (settled == false): all roles stay at 16, zero syscalls. */
   g_sim_thread.priority = 16;
   uint32_t calls_before_loading = g_set_priority_calls;
   for (size_t i = 0; i < sizeof(protected_roles) / sizeof(protected_roles[0]); ++i) {
      horizon_worker_schedule_pin_role(protected_roles[i]);
      uint32_t ticket = horizon_worker_schedule_begin(protected_roles[i], 0);
      horizon_worker_schedule_end(ticket);
      CHECK(g_sim_thread.priority == 16);
   }
   for (size_t i = 0; i < sizeof(background_roles) / sizeof(background_roles[0]); ++i) {
      horizon_worker_schedule_pin_role(background_roles[i]);
      uint32_t ticket = horizon_worker_schedule_begin(background_roles[i], 0);
      horizon_worker_schedule_end(ticket);
      CHECK(g_sim_thread.priority == 16);
   }
   CHECK(g_set_priority_calls == calls_before_loading);

   /* 3b. Settled gameplay (settled == true): protected stay 16, demotable drop 16 -> 20 once. */
   horizon_worker_schedule_set_settled(true);
   CHECK(horizon_worker_schedule_is_settled() == true);

   for (size_t i = 0; i < sizeof(protected_roles) / sizeof(protected_roles[0]); ++i) {
      uint32_t before_calls = g_set_priority_calls;
      horizon_worker_schedule_pin_role(protected_roles[i]);
      uint32_t ticket = horizon_worker_schedule_begin(protected_roles[i], 0);
      horizon_worker_schedule_end(ticket);
      CHECK(g_sim_thread.priority == 16);
      CHECK(g_set_priority_calls == before_calls);
   }

   uint32_t calls_before_demote = g_set_priority_calls;
   {
      uint32_t ticket = horizon_worker_schedule_begin(HORIZON_SCHEDULE_ROLE_STREAM, 0);
      horizon_worker_schedule_end(ticket);
   }
   CHECK(g_sim_thread.priority == HORIZON_BACKGROUND_PRIORITY);
   CHECK(g_set_priority_calls == calls_before_demote + 1);

   /* Repeated begin() calls while settled must make zero priority syscalls (TLS fast path). */
   for (size_t i = 0; i < sizeof(background_roles) / sizeof(background_roles[0]); ++i) {
      uint32_t ticket = horizon_worker_schedule_begin(background_roles[i], 0);
      horizon_worker_schedule_end(ticket);
      CHECK(g_sim_thread.priority == HORIZON_BACKGROUND_PRIORITY);
   }
   CHECK(g_set_priority_calls == calls_before_demote + 1);

   /* 3c. World exit / reload (settled == false): demoted thread restores 20 -> 16 once. */
   horizon_worker_schedule_set_settled(false);
   CHECK(horizon_worker_schedule_is_settled() == false);

   uint32_t calls_before_restore = g_set_priority_calls;
   {
      uint32_t ticket = horizon_worker_schedule_begin(HORIZON_SCHEDULE_ROLE_MESH, 0);
      horizon_worker_schedule_end(ticket);
   }
   CHECK(g_sim_thread.priority == 16);
   CHECK(g_set_priority_calls == calls_before_restore + 1);

   /* Subsequent loading calls stay at 16 with zero syscalls. */
   for (size_t i = 0; i < sizeof(background_roles) / sizeof(background_roles[0]); ++i) {
      uint32_t ticket = horizon_worker_schedule_begin(background_roles[i], 0);
      horizon_worker_schedule_end(ticket);
      CHECK(g_sim_thread.priority == 16);
   }
   CHECK(g_set_priority_calls == calls_before_restore + 1);

   /* 3d. Re-settling (second world): pin_role demotes 16 -> 20, then steady-state is zero syscalls. */
   horizon_worker_schedule_set_settled(true);
   CHECK(horizon_worker_schedule_is_settled() == true);
   uint32_t calls_before_resettled = g_set_priority_calls;
   horizon_worker_schedule_pin_role(HORIZON_SCHEDULE_ROLE_CHUNK_DECODE);
   CHECK(g_sim_thread.priority == HORIZON_BACKGROUND_PRIORITY);
   CHECK(g_set_priority_calls == calls_before_resettled + 1);

   {
      uint32_t ticket = horizon_worker_schedule_begin(HORIZON_SCHEDULE_ROLE_CHUNK_DECODE, 0);
      horizon_worker_schedule_end(ticket);
   }
   CHECK(g_set_priority_calls == calls_before_resettled + 1);

   /* Reset back to unsettled and restore priority before invalid-role checks. */
   horizon_worker_schedule_set_settled(false);
   {
      uint32_t ticket = horizon_worker_schedule_begin(HORIZON_SCHEDULE_ROLE_STREAM, 0);
      horizon_worker_schedule_end(ticket);
   }
   CHECK(g_sim_thread.priority == 16);

   /* Invalid role runtime guard. */
   uint32_t before_calls = g_set_priority_calls;
   horizon_worker_schedule_pin_role(ROLES);
   horizon_worker_schedule_pin_role(UINT32_MAX);
   CHECK(g_sim_thread.priority == 16);
   CHECK(g_set_priority_calls == before_calls);

   unlink(HORIZON_WORKER_NICE_MARKER);
   printf("PASS: %d/%d worker_schedule host checks passed\n", g_checks_passed, g_checks_passed);
   return 0;
}
