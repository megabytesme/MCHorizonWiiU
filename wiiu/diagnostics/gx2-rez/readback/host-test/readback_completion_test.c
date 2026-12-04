#include <assert.h>
#include <stdio.h>
#ifndef READBACK_STAGE_HEADER
#define READBACK_STAGE_HEADER "../stage.h"
#endif
#include READBACK_STAGE_HEADER

enum Fault { NONE, NO_MARKER, DRAW_DONE_TIMEOUT, STALE_RETIREMENT, LAGGING_RETIREMENT };
static enum Fault fault;
static unsigned phase, copied;
static OSTime submitted, retired;
static uint64_t *marker;
static uint8_t *destination;
static uint8_t storage[STAGE_CAP];

void DCFlushRange(void *p, size_t size) { (void)p; (void)size; }
void DCInvalidateRange(void *p, size_t size) { (void)p; (void)size; }
void OSMemoryBarrier(void) {}
void OSReport(const char *message, ...) { (void)message; }
OSTime GX2GetLastSubmittedTimeStamp(void) { return submitted; }
OSTime GX2GetRetiredTimeStamp(void) { return retired; }
void GX2Flush(void) {} // Physical failing sample: this need not advance submitted.
void GX2SampleBottomGPUCycle(uint64_t *value)
{
   assert(*value == UINT64_MAX && !marker);
   marker = value;
}
void GX2CalcSurfaceSizeAndAlignment(GX2Surface *dst)
{
   dst->pitch = dst->width;
   dst->alignment = CACHE_LINE;
   dst->imageSize = dst->pitch * dst->height * 4;
}
void GX2Invalidate(unsigned flags, void *p, uint32_t size)
{
   assert(flags == GX2_INVALIDATE_MODE_COLOR_BUFFER && p && size);
}
void GX2CopySurface(const GX2Surface *src, unsigned src_mip, unsigned src_slice,
                    const GX2Surface *dst, unsigned dst_mip, unsigned dst_slice)
{
   assert(src->image && phase == 1 && !marker);
   assert(!src_mip && !src_slice && !dst_mip && !dst_slice);
   destination = dst->image;
   assert(*destination == GUARD);
}
int GX2DrawDone(void)
{
   assert(marker);
   if (++phase == 1) {
      *marker = 100;
      submitted = retired = 6;
   } else {
      assert(phase == 2 && destination);
      if (fault != NO_MARKER) *marker = 200;
      switch (fault) {
         case DRAW_DONE_TIMEOUT: break;
         case STALE_RETIREMENT: break;
         case LAGGING_RETIREMENT: submitted = 8; retired = 7; break;
         default:
            assert(submitted == 6);
            retired = 7; // Preserve the exact hardware pre-snapshot and retired tuple.
            memset(destination, 42, 16);
            ++copied;
      }
   }
   marker = NULL;
   return fault != DRAW_DONE_TIMEOUT || phase == 1;
}

static void check(enum Fault injected)
{
   uint8_t source[16] = {0}, rgba[16] = {0};
   const GX2ColorBuffer color = {
      .surface = {.dim = GX2_SURFACE_DIM_TEXTURE_2D, .width = 2, .height = 2,
                  .pitch = 2, .depth = 1, .aa = GX2_AA_MODE1X,
                  .format = GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8, .image = source,
                  .imageSize = sizeof(source)},
      .viewNumSlices = 1,
   };
   Stage stage = {.storage = storage};
   fault = injected;
   phase = copied = 0;
   submitted = retired = 5;
   destination = NULL;
   const enum ReadStatus result = stage_read(&stage, &color, rgba, sizeof(rgba));
   assert(phase == 2);
   if (fault == NONE) {
      assert(result == READ_OK && !stage.copy_pending && copied == 1);
      for (unsigned i = 0; i < sizeof(rgba); ++i) assert(rgba[i] == 42);
   } else {
      assert(result == READ_COPY_FENCE && stage.copy_pending);
      assert(stage_read(&stage, &color, rgba, sizeof(rgba)) == READ_BUSY);
      for (unsigned i = 0; i < sizeof(rgba); ++i) assert(!rgba[i]);
   }
}

int main(void)
{
   for (enum Fault fault = NONE; fault <= LAGGING_RETIREMENT; ++fault) check(fault);
   assert(!completed_tail(true, 100, 100, 6, 7, 6, 6, 6));
   assert(!completed_tail(true, UINT64_MAX, 0, 6, 7, 6, 6, 6));
   assert(completed_tail(true, UINT64_MAX, 0, 8, 8, 6, 6, 7));
   assert(!completed_tail(false, UINT64_MAX, 0, 8, 8, 6, 6, 7));
   puts("GX2 readback completion tests passed");
}
