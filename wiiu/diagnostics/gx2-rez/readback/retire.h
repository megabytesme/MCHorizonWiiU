#pragma once

#include "stage.h"
#include <coreinit/thread.h>

static void retire_for_teardown(Stage *stage, const char *fixture)
{
   // Keep this separate from the stage's possibly in-flight marker and issue
   // the tail after all previous work, including a failed readback copy.
   static CompletionMarker teardown_marker;
   const TailReceipt receipt = queue_tail(&teardown_marker, stage->last_cycle);
   report_tail("teardown", receipt);
   if (receipt.complete) {
      stage->last_cycle = receipt.cycle;
      stage->copy_pending = false;
      return;
   }
   OSReport("%s teardown retaining GPU resources pending_copy=%u\n",
            fixture, (unsigned)stage->copy_pending);
   // No reuse, teardown or further GPU command submissions without proof.
   for (;;) OSSleepTicks(OSMillisecondsToTicks(16));
}
