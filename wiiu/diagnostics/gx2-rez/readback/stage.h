#pragma once

#include "completion.h"

#include <coreinit/cache.h>
#include <coreinit/debug.h>
#include <gx2/event.h>
#include <gx2/mem.h>
#include <gx2/state.h>
#include <gx2/surface.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

enum {
   CACHE_LINE = 32,
   STAGE_ALIGN = 4096,
   STAGE_CAP = 9 * 1024 * 1024,
   RGBA_CAP = 1920 * 1080 * 4,
   GUARD = 0xa5,
};

// The pinned OS export and RC70's native profiler use this signature.
extern void GX2SampleBottomGPUCycle(uint64_t *destination);

typedef struct {
   _Alignas(CACHE_LINE) uint64_t value;
} CompletionMarker;

typedef struct {
   uint8_t *storage;
   CompletionMarker marker;
   bool copy_pending;
   uint64_t last_cycle;
} Stage;

enum ReadStatus {
   READ_OK, READ_SOURCE, READ_LENGTH, READ_LAYOUT, READ_BUSY, READ_PRODUCER,
   READ_COPY_FENCE, READ_COPY_GUARD,
};

static bool guard_matches(const uint8_t *bytes)
{
   for (unsigned i = 0; i < CACHE_LINE; ++i)
      if (bytes[i] != GUARD) return false;
   return true;
}

typedef struct {
   OSTime before_submit, before_retire, after_flush, submitted, retired;
   uint64_t cycle;
   bool wait_ok, complete;
} TailReceipt;

static TailReceipt queue_tail(CompletionMarker *marker, uint64_t previous_cycle)
{
   TailReceipt receipt = {
      .before_submit = GX2GetLastSubmittedTimeStamp(),
      .before_retire = GX2GetRetiredTimeStamp(),
   };
   marker->value = UINT64_MAX;
   DCFlushRange(marker, sizeof(*marker));
   GX2SampleBottomGPUCycle(&marker->value);
   GX2Flush();
   receipt.after_flush = GX2GetLastSubmittedTimeStamp();
   receipt.wait_ok = GX2DrawDone() != FALSE;
   receipt.submitted = GX2GetLastSubmittedTimeStamp();
   receipt.retired = GX2GetRetiredTimeStamp();
   DCInvalidateRange(marker, sizeof(*marker));
   OSMemoryBarrier();
   receipt.cycle = *(volatile uint64_t *)&marker->value;
   receipt.complete = completed_tail(receipt.wait_ok, receipt.cycle, previous_cycle,
                                     receipt.submitted, receipt.retired, receipt.before_retire,
                                     receipt.before_submit, receipt.after_flush);
   return receipt;
}

static void report_tail(const char *lane, TailReceipt r)
{
   OSReport("GX2 HiZ fence lane=%s before=%lld before_retire=%lld flush_submit=%lld "
            "after_submit=%lld retired=%lld cycle=%llu wait=%u complete=%u\n",
            lane, (long long)r.before_submit, (long long)r.before_retire, (long long)r.after_flush,
            (long long)r.submitted, (long long)r.retired, (unsigned long long)r.cycle,
            (unsigned)r.wait_ok, (unsigned)r.complete);
}

static inline enum ReadStatus stage_read_with_receipt(Stage *stage, const GX2ColorBuffer *color,
                                                      uint8_t *rgba, size_t length, OSTime *receipt)
{
   if (receipt) *receipt = 0;
   if (stage->copy_pending) return READ_BUSY;
   const GX2Surface *src = &color->surface;
   if (!src->image || !src->width || !src->height ||
       src->width > 1920 || src->height > 1080 ||
       src->dim != GX2_SURFACE_DIM_TEXTURE_2D ||
       src->depth != 1 || src->pitch < src->width ||
       src->aa != GX2_AA_MODE1X || color->viewMip || color->viewFirstSlice ||
       color->viewNumSlices != 1 ||
       src->format != GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8 ||
       (uint64_t)src->pitch * src->height * 4 > src->imageSize) return READ_SOURCE;
   const size_t row_bytes = src->width * 4;
   if (!rgba || length < row_bytes * src->height) return READ_LENGTH;

   GX2Surface dst = {
      .dim = GX2_SURFACE_DIM_TEXTURE_2D, .width = src->width, .height = src->height,
      .depth = 1, .mipLevels = 1, .format = src->format, .aa = GX2_AA_MODE1X,
      .use = GX2_SURFACE_USE_TEXTURE, .tileMode = GX2_TILE_MODE_LINEAR_SPECIAL,
   };
   GX2CalcSurfaceSizeAndAlignment(&dst);
   if (!dst.alignment || STAGE_ALIGN % dst.alignment ||
       dst.tileMode != GX2_TILE_MODE_LINEAR_SPECIAL || dst.mipmapSize ||
       dst.pitch < dst.width || (uint64_t)dst.pitch * dst.height * 4 > dst.imageSize ||
       dst.imageSize > STAGE_CAP - STAGE_ALIGN - 2 * CACHE_LINE) return READ_LAYOUT;

   uint8_t *pixels = stage->storage + STAGE_ALIGN;
   dst.image = pixels;
   const uint32_t cache_span = (dst.imageSize + CACHE_LINE - 1) & ~(CACHE_LINE - 1);
   uint8_t *guard_start = pixels - CACHE_LINE;
   uint8_t *guard_end = pixels + cache_span;
   const uint32_t checked_span = cache_span + 2 * CACHE_LINE;
   memset(guard_start, GUARD, checked_span);
   DCFlushRange(guard_start, checked_span);
   // Prime one cached line so the post-copy invalidation is exercised.
   const volatile uint8_t old_first_byte = *(volatile uint8_t *)pixels;
   if (old_first_byte != GUARD) return READ_COPY_GUARD;

   // Either wait can fail. Keep the shared marker and copy staging memory
   // unavailable until a separate teardown fence proves their retirement.
   stage->copy_pending = true;
   GX2Invalidate(GX2_INVALIDATE_MODE_COLOR_BUFFER, src->image, src->imageSize);
   const TailReceipt producer = queue_tail(&stage->marker, stage->last_cycle);
   report_tail("producer", producer);
   if (!producer.complete) return READ_PRODUCER;
   stage->last_cycle = producer.cycle;

   GX2CopySurface(src, 0, 0, &dst, 0, 0);
   const TailReceipt copy = queue_tail(&stage->marker, stage->last_cycle);
   report_tail("copy", copy);
   if (!copy.complete) return READ_COPY_FENCE;
   stage->last_cycle = copy.cycle;
   stage->copy_pending = false;

   DCInvalidateRange(guard_start, checked_span);
   OSMemoryBarrier();
   if (!guard_matches(guard_start) || !guard_matches(guard_end)) return READ_COPY_GUARD;
   for (uint32_t y = 0; y < dst.height; ++y)
      memcpy(rgba + y * row_bytes, pixels + (size_t)y * dst.pitch * 4, row_bytes);
   if (receipt) *receipt = copy.retired;
   return READ_OK;
}

static inline enum ReadStatus stage_read(Stage *stage, const GX2ColorBuffer *color,
                                         uint8_t *rgba, size_t length)
{
   return stage_read_with_receipt(stage, color, rgba, length, NULL);
}
