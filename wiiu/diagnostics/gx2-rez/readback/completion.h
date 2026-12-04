#pragma once

#include <stdbool.h>
#include <stdint.h>

static bool completed_tail(bool wait_ok, uint64_t gpu_cycle, uint64_t prior_cycle,
                           int64_t submitted, int64_t retired, int64_t prior_retired,
                           int64_t prior_submitted, int64_t after_flush)
{
   const bool common = wait_ok && submitted > 0 && retired >= submitted &&
                       retired > prior_retired;
   if (gpu_cycle != UINT64_MAX) return common && gpu_cycle > prior_cycle;
   /* Emulators without this GPU-cycle export can use only an independently
    * advanced, fully retired flushed submission. Never accept a stale counter. */
   return common && after_flush > prior_submitted && submitted >= after_flush;
}
