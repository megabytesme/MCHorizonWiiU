#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
typedef int64_t OSTime;
enum {
   FALSE, GX2_SURFACE_DIM_TEXTURE_2D, GX2_AA_MODE1X,
   GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8, GX2_SURFACE_USE_TEXTURE,
   GX2_TILE_MODE_LINEAR_SPECIAL, GX2_INVALIDATE_MODE_COLOR_BUFFER,
};
typedef struct {
   void *image;
   uint32_t dim, width, height, depth, mipLevels, format, aa, use, tileMode;
   uint32_t pitch, alignment, mipmapSize, imageSize;
} GX2Surface;
typedef struct {
   GX2Surface surface;
   uint32_t viewMip, viewFirstSlice, viewNumSlices;
} GX2ColorBuffer;
void DCFlushRange(void *p, size_t size);
void DCInvalidateRange(void *p, size_t size);
void OSMemoryBarrier(void);
void OSReport(const char *message, ...);
void GX2Flush(void);
int GX2DrawDone(void);
OSTime GX2GetLastSubmittedTimeStamp(void);
OSTime GX2GetRetiredTimeStamp(void);
void GX2CalcSurfaceSizeAndAlignment(GX2Surface *dst);
void GX2Invalidate(unsigned flags, void *p, uint32_t size);
void GX2CopySurface(const GX2Surface *src, unsigned, unsigned,
                    const GX2Surface *dst, unsigned, unsigned);
