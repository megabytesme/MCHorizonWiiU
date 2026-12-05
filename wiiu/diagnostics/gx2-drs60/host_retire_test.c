#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

#include "../gx2-rez/readback/stage.h"

enum Fault {
   NONE_HARDWARE_STALE_SUBMIT,
   NONE_EMULATOR_FLUSH,
   NO_MARKER,
   WAIT_TIMEOUT,
   STALE_RETIREMENT,
   LAGGING_RETIREMENT,
   STALE_CYCLE,
};

static enum Fault g_fault;
static OSTime g_submitted;
static OSTime g_retired;
static uint64_t *g_marker;
static uint64_t g_next_cycle;

void DCFlushRange(void *p, size_t size) { (void)p; (void)size; }
void DCInvalidateRange(void *p, size_t size) { (void)p; (void)size; }
void OSMemoryBarrier(void) {}
void OSReport(const char *message, ...) { (void)message; }
OSTime GX2GetLastSubmittedTimeStamp(void) { return g_submitted; }
OSTime GX2GetRetiredTimeStamp(void) { return g_retired; }
void GX2SampleBottomGPUCycle(uint64_t *value) { g_marker = value; }
void GX2CalcSurfaceSizeAndAlignment(GX2Surface *dst) { (void)dst; }
void GX2Invalidate(unsigned flags, void *p, uint32_t size) { (void)flags; (void)p; (void)size; }
void GX2CopySurface(const GX2Surface *src, unsigned sm, unsigned ss,
                    const GX2Surface *dst, unsigned dm, unsigned ds)
{
   (void)src; (void)sm; (void)ss; (void)dst; (void)dm; (void)ds;
}
int GX2DrawDone(void) { return g_fault != WAIT_TIMEOUT; }

void GX2Flush(void)
{
   if (g_fault == NONE_EMULATOR_FLUSH) {
      g_submitted = 5;
   }
   /* For NONE_HARDWARE_STALE_SUBMIT, submitted intentionally stays at 4. */
}

static void WHBGfxFinishRender(void)
{
   if (g_marker && g_fault != NO_MARKER && g_fault != WAIT_TIMEOUT) {
      *g_marker = (g_fault == STALE_CYCLE) ? 100 : g_next_cycle;
   }
   switch (g_fault) {
      case NONE_HARDWARE_STALE_SUBMIT:
         /* Exact real hardware failure signature: before=4, submitted=4, retired=5. */
         g_retired = 5;
         break;
      case NONE_EMULATOR_FLUSH:
         g_retired = 5;
         break;
      case NO_MARKER:
         /* Marker remains UINT64_MAX and submitted did not advance on flush. */
         g_retired = 5;
         break;
      case WAIT_TIMEOUT:
         break;
      case STALE_RETIREMENT:
         /* retired stays at before_retire (4). */
         break;
      case LAGGING_RETIREMENT:
         g_submitted = 8;
         g_retired = 7;
         break;
      case STALE_CYCLE:
         g_retired = 5;
         break;
   }
   g_marker = NULL;
}

static TailReceipt run_finish_pair_tail(Stage *stage, bool wait_ok_override)
{
   TailReceipt receipt = {
      .before_submit = GX2GetLastSubmittedTimeStamp(),
      .before_retire = GX2GetRetiredTimeStamp(),
   };
   stage->marker.value = UINT64_MAX;
   DCFlushRange(&stage->marker, sizeof(stage->marker));
   GX2SampleBottomGPUCycle(&stage->marker.value);
   GX2Flush();
   receipt.after_flush = GX2GetLastSubmittedTimeStamp();
   WHBGfxFinishRender();
   receipt.wait_ok = wait_ok_override && (g_fault != WAIT_TIMEOUT);
   receipt.submitted = GX2GetLastSubmittedTimeStamp();
   receipt.retired = GX2GetRetiredTimeStamp();
   DCInvalidateRange(&stage->marker, sizeof(stage->marker));
   OSMemoryBarrier();
   receipt.cycle = *(volatile uint64_t *)&stage->marker.value;
   receipt.complete = completed_tail(receipt.wait_ok, receipt.cycle, stage->last_cycle,
                                     receipt.submitted, receipt.retired, receipt.before_retire,
                                     receipt.before_submit, receipt.after_flush);
   if (receipt.complete && receipt.cycle != UINT64_MAX)
      stage->last_cycle = receipt.cycle;
   return receipt;
}

typedef struct {
   bool unsubmitted;
   OSTime before_use, before_retire, last_use;
} TestList;

static bool test_can_record(const TestList *list, OSTime retired)
{
   return !list->unsubmitted && (!list->last_use || retired >= list->last_use);
}

static bool test_retire_use(TestList *list, const TailReceipt *tail, uint64_t prior_cycle)
{
   if (!list->unsubmitted || tail->retired < list->last_use ||
       !completed_tail(tail->wait_ok, tail->cycle, prior_cycle,
                       tail->submitted, tail->retired, list->before_retire,
                       list->before_use, tail->after_flush))
      return false;
   list->unsubmitted = false;
   list->last_use = tail->retired;
   return true;
}

int main(void)
{
   /* 1. Real Wii U hardware: before=4, submitted=4, retired=5 with valid bottom cycle. */
   {
      Stage stage = {.last_cycle = 100};
      TestList list = {.unsubmitted = true, .before_use = 4, .before_retire = 4, .last_use = 4};
      g_fault = NONE_HARDWARE_STALE_SUBMIT;
      g_submitted = 4;
      g_retired = 4;
      g_next_cycle = 200;
      const uint64_t prior_cycle = stage.last_cycle;
      const TailReceipt tail = run_finish_pair_tail(&stage, true);
      assert(tail.before_submit == 4 && tail.submitted == 4 && tail.retired == 5);
      assert(tail.complete);
      assert(stage.last_cycle == 200);
      assert(!test_can_record(&list, 5));
      assert(test_retire_use(&list, &tail, prior_cycle));
      assert(list.last_use == 5);
      assert(!test_can_record(&list, list.last_use - 1));
      assert(test_can_record(&list, tail.retired));
   }

   /* 2. Emulator fallback without GPU cycle: flush advances submitted. */
   {
      Stage stage = {.last_cycle = 100};
      g_fault = NONE_EMULATOR_FLUSH;
      g_submitted = 4;
      g_retired = 4;
      g_next_cycle = UINT64_MAX;
      const TailReceipt tail = run_finish_pair_tail(&stage, true);
      assert(tail.after_flush == 5 && tail.submitted == 5 && tail.retired == 5);
      assert(tail.complete);
   }

   /* 3. Negative controls: missing marker, timeout, stale retirement, lagging retirement, stale cycle. */
   const enum Fault faults[] = {
      NO_MARKER, WAIT_TIMEOUT, STALE_RETIREMENT, LAGGING_RETIREMENT, STALE_CYCLE,
   };
   for (size_t i = 0; i < sizeof(faults) / sizeof(faults[0]); ++i) {
      Stage stage = {.last_cycle = 100};
      TestList list = {.unsubmitted = true, .before_use = 4, .before_retire = 4, .last_use = 4};
      g_fault = faults[i];
      g_submitted = 4;
      g_retired = 4;
      g_next_cycle = 200;
      const uint64_t prior_cycle = stage.last_cycle;
      const TailReceipt tail = run_finish_pair_tail(&stage, true);
      assert(!tail.complete);
      assert(!test_retire_use(&list, &tail, prior_cycle));
      assert(list.unsubmitted);
      assert(!test_can_record(&list, 10));
   }

   puts("M0 diagnostic retirement host tests passed (7/7 cases)");
   return 0;
}
