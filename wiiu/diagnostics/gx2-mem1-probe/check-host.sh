#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
   echo "Usage: $0 ASSEMBLED_SOURCE_DIRECTORY" >&2
   exit 2
fi

source_dir=$(cd "$1" && pwd)
diagnostic_dir=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

mkdir -p "$scratch/include/coreinit" \
         "$scratch/include/gx2" \
         "$scratch/include/gx2r" \
         "$scratch/include/proc_ui" \
         "$scratch/include/whb"

cat > "$scratch/include/cafe_stubs.h" <<'H'
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef int32_t BOOL;
typedef int64_t OSTime;
#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif

typedef struct OSThread { uint32_t dummy; } OSThread;
OSThread *OSGetCurrentThread(void);
void OSReport(const char *fmt, ...);

typedef struct MEMMemoryLink {
   void *prev;
   void *next;
} MEMMemoryLink;

typedef struct MEMMemoryList {
   void *head;
   void *tail;
   uint16_t count;
   uint16_t offsetToMemoryLink;
} MEMMemoryList;

typedef enum MEMBaseHeapType {
   MEM_BASE_HEAP_MEM1 = 0,
   MEM_BASE_HEAP_MEM2 = 1,
   MEM_BASE_HEAP_FG   = 8,
} MEMBaseHeapType;

typedef enum MEMHeapTag {
   MEM_EXPANDED_HEAP_TAG = 0x45585048u,
   MEM_FRAME_HEAP_TAG    = 0x46524D48u,
} MEMHeapTag;

typedef enum MEMHeapFlags {
   MEM_HEAP_FLAG_USE_LOCK = 1 << 2,
} MEMHeapFlags;

typedef struct MEMHeapHeader {
   MEMHeapTag tag;
   MEMMemoryLink link;
   MEMMemoryList list;
   void *dataStart;
   void *dataEnd;
   uint8_t lock[16];
   uint32_t flags;
   uint8_t pad[12];
} MEMHeapHeader;
typedef MEMHeapHeader *MEMHeapHandle;

typedef struct MEMExpHeapBlock {
   uint32_t attribs;
   uint32_t blockSize;
   struct MEMExpHeapBlock *prev;
   struct MEMExpHeapBlock *next;
   uint16_t tag;
   uint16_t pad;
} MEMExpHeapBlock;

typedef struct MEMExpHeapBlockList {
   MEMExpHeapBlock *head;
   MEMExpHeapBlock *tail;
} MEMExpHeapBlockList;

typedef struct MEMExpHeap {
   MEMHeapHeader header;
   MEMExpHeapBlockList freeList;
   MEMExpHeapBlockList usedList;
   uint16_t groupId;
   uint16_t attribs;
} MEMExpHeap;

typedef struct MEMFrmHeapState {
   uint32_t tag;
   void *head;
   void *tail;
   struct MEMFrmHeapState *previous;
} MEMFrmHeapState;

typedef struct MEMFrmHeap {
   MEMHeapHeader header;
   void *head;
   void *tail;
   MEMFrmHeapState *previousState;
} MEMFrmHeap;

MEMHeapHandle MEMGetBaseHeapHandle(MEMBaseHeapType type);
MEMBaseHeapType MEMGetArena(MEMHeapHandle handle);
MEMHeapHeader *MEMFindContainHeap(void *block);
MEMHeapHandle MEMFindParentHeap(MEMHeapHandle handle);
uint32_t MEMGetTotalFreeSizeForExpHeap(MEMHeapHandle heap);
uint32_t MEMGetAllocatableSizeForExpHeapEx(MEMHeapHandle heap, int alignment);
uint32_t MEMGetAllocatableSizeForFrmHeapEx(MEMHeapHandle heap, int alignment);
void *MEMAllocFromExpHeapEx(MEMHeapHandle heap, uint32_t size, int alignment);
void MEMFreeToExpHeap(MEMHeapHandle heap, void *block);
uint32_t MEMGetSizeForMBlockExpHeap(void *block);
void *MEMAllocFromDefaultHeapEx(uint32_t size, int alignment);
void MEMFreeToDefaultHeap(void *ptr);

typedef uint32_t (*ProcUICallback)(void *);
typedef enum ProcUICallbackType {
   PROCUI_CALLBACK_ACQUIRE = 0,
   PROCUI_CALLBACK_RELEASE = 1,
} ProcUICallbackType;

BOOL ProcUIIsRunning(void);
BOOL ProcUIInForeground(void);
void ProcUIRegisterCallback(ProcUICallbackType type, ProcUICallback cb, void *param, uint32_t priority);

typedef enum GX2SurfaceDim { GX2_SURFACE_DIM_TEXTURE_2D = 1 } GX2SurfaceDim;
typedef enum GX2SurfaceFormat {
   GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8 = 0x01au,
   GX2_SURFACE_FORMAT_FLOAT_R32 = 0x80eu,
} GX2SurfaceFormat;
typedef enum GX2AAMode { GX2_AA_MODE1X = 0 } GX2AAMode;
typedef enum GX2TileMode {
   GX2_TILE_MODE_DEFAULT = 0,
   GX2_TILE_MODE_2D_THIN1 = 4,
} GX2TileMode;
typedef enum GX2SurfaceUse {
   GX2_SURFACE_USE_TEXTURE = 1 << 0,
   GX2_SURFACE_USE_COLOR_BUFFER = 1 << 1,
   GX2_SURFACE_USE_DEPTH_BUFFER = 1 << 2,
} GX2SurfaceUse;
typedef uint32_t GX2RResourceFlags;
enum {
   GX2R_RESOURCE_BIND_TEXTURE = 1u << 0,
   GX2R_RESOURCE_BIND_COLOR_BUFFER = 1u << 1,
   GX2R_RESOURCE_BIND_DEPTH_BUFFER = 1u << 2,
   GX2R_RESOURCE_BIND_VERTEX_BUFFER = 1u << 3,
   GX2R_RESOURCE_USAGE_CPU_WRITE = 1u << 10,
   GX2R_RESOURCE_USAGE_GPU_READ = 1u << 11,
   GX2R_RESOURCE_USAGE_GPU_WRITE = 1u << 12,
   GX2R_RESOURCE_USAGE_FORCE_MEM2 = 1u << 14,
};

typedef struct GX2Surface {
   GX2SurfaceDim dim;
   uint32_t width;
   uint32_t height;
   uint32_t depth;
   uint32_t mipLevels;
   GX2SurfaceFormat format;
   GX2AAMode aa;
   GX2SurfaceUse use;
   uint32_t imageSize;
   void *image;
   uint32_t mipmapSize;
   void *mipmaps;
   GX2TileMode tileMode;
   uint32_t swizzle;
   uint32_t alignment;
   uint32_t pitch;
   uint32_t mipLevelOffset[13];
} GX2Surface;

typedef struct GX2ColorBuffer {
   GX2Surface surface;
   uint32_t viewMip;
   uint32_t viewFirstSlice;
   uint32_t viewNumSlices;
   void *aaBuffer;
   uint32_t aaSize;
   uint32_t regs[5];
} GX2ColorBuffer;

typedef struct GX2DepthBuffer {
   GX2Surface surface;
   uint32_t viewMip;
   uint32_t viewFirstSlice;
   uint32_t viewNumSlices;
   void *hiZPtr;
   uint32_t hiZSize;
   float depthClear;
   uint32_t stencilClear;
   uint32_t regs[7];
} GX2DepthBuffer;

typedef struct GX2Texture {
   GX2Surface surface;
   uint32_t viewFirstMip;
   uint32_t viewNumMips;
   uint32_t viewFirstSlice;
   uint32_t viewNumSlices;
   uint32_t compMap;
   uint32_t regs[5];
} GX2Texture;

enum {
   GX2_SQ_SEL_R = 0,
   GX2_SQ_SEL_G = 1,
   GX2_SQ_SEL_B = 2,
   GX2_SQ_SEL_A = 3,
   GX2_SCAN_BUFFER_ALIGNMENT = 0x1000,
   GX2_ATTRIB_FORMAT_FLOAT_32_32 = 0x806,
};
#define GX2_COMP_MAP(r, g, b, a) (((r) << 24) | ((g) << 16) | ((b) << 8) | (a))

typedef enum GX2SamplerVarType { GX2_SAMPLER_VAR_TYPE_SAMPLER_2D = 1 } GX2SamplerVarType;
typedef enum GX2ShaderMode { GX2_SHADER_MODE_UNIFORM_REGISTER = 0 } GX2ShaderMode;
typedef struct GX2SamplerVar {
   const char *name;
   GX2SamplerVarType type;
   uint32_t location;
} GX2SamplerVar;
typedef struct GX2PixelShader {
   GX2ShaderMode mode;
   uint32_t samplerVarCount;
   const GX2SamplerVar *samplerVars;
} GX2PixelShader;
typedef struct GX2VertexShader { GX2ShaderMode mode; } GX2VertexShader;
typedef struct GX2FetchShader { uint32_t dummy; } GX2FetchShader;
typedef struct WHBGfxShaderGroup {
   GX2FetchShader fetchShader;
   GX2VertexShader *vertexShader;
   GX2PixelShader *pixelShader;
} WHBGfxShaderGroup;
typedef struct GX2RBuffer {
   GX2RResourceFlags flags;
   uint32_t elemSize;
   uint32_t elemCount;
   void *buffer;
} GX2RBuffer;
typedef struct GX2Sampler { uint32_t regs[3]; } GX2Sampler;
typedef struct GX2ContextState { uint32_t dummy; } GX2ContextState;

typedef enum GX2TVRenderMode {
   GX2_TV_RENDER_MODE_DISABLED = 0,
   GX2_TV_RENDER_MODE_STANDARD_480P = 1,
   GX2_TV_RENDER_MODE_WIDE_480P = 2,
   GX2_TV_RENDER_MODE_WIDE_720P = 3,
   GX2_TV_RENDER_MODE_WIDE_1080P = 5,
} GX2TVRenderMode;
typedef enum GX2DrcRenderMode {
   GX2_DRC_RENDER_MODE_SINGLE = 1,
   GX2_DRC_RENDER_MODE_DOUBLE = 2,
} GX2DrcRenderMode;
typedef enum GX2BufferingMode { GX2_BUFFERING_MODE_DOUBLE = 2 } GX2BufferingMode;
typedef enum GX2RenderTarget { GX2_RENDER_TARGET_0 = 0 } GX2RenderTarget;
typedef enum GX2ClearFlags { GX2_CLEAR_FLAGS_DEPTH = 1 } GX2ClearFlags;
typedef enum GX2InvalidateMode {
   GX2_INVALIDATE_MODE_TEXTURE = 1 << 1,
   GX2_INVALIDATE_MODE_COLOR_BUFFER = 1 << 2,
   GX2_INVALIDATE_MODE_CPU = 1 << 6,
} GX2InvalidateMode;
typedef enum GX2TexClampMode { GX2_TEX_CLAMP_MODE_CLAMP = 2 } GX2TexClampMode;
typedef enum GX2TexXYFilterMode { GX2_TEX_XY_FILTER_MODE_LINEAR = 1 } GX2TexXYFilterMode;
typedef enum GX2CompareFunction { GX2_COMPARE_FUNC_ALWAYS = 7 } GX2CompareFunction;
typedef enum GX2FrontFace { GX2_FRONT_FACE_CCW = 0 } GX2FrontFace;
typedef enum GX2LogicOp { GX2_LOGIC_OP_COPY = 0xCC } GX2LogicOp;
typedef enum GX2ChannelMask { GX2_CHANNEL_MASK_RGBA = 0xF } GX2ChannelMask;
typedef enum GX2PrimitiveMode { GX2_PRIMITIVE_MODE_TRIANGLES = 4 } GX2PrimitiveMode;

void GX2CalcSurfaceSizeAndAlignment(GX2Surface *surface);
void GX2InitColorBufferRegs(GX2ColorBuffer *cb);
void GX2InitDepthBufferRegs(GX2DepthBuffer *db);
void GX2InitTextureRegs(GX2Texture *tex);
BOOL GX2RCreateSurface(GX2Surface *surface, GX2RResourceFlags flags);
void GX2RDestroySurfaceEx(GX2Surface *surface, GX2RResourceFlags flags);
BOOL GX2RCreateBuffer(GX2RBuffer *buffer);
BOOL GX2RBufferExists(const GX2RBuffer *buffer);
void GX2RDestroyBufferEx(GX2RBuffer *buffer, uint32_t flags);
void *GX2RLockBufferEx(GX2RBuffer *buffer, uint32_t flags);
void GX2RUnlockBufferEx(GX2RBuffer *buffer, uint32_t flags);
void GX2RSetAttributeBuffer(GX2RBuffer *b, uint32_t idx, uint32_t stride, uint32_t off);

BOOL WHBGfxLoadGFDShaderGroup(WHBGfxShaderGroup *group, uint32_t index, const void *file);
BOOL WHBGfxInitShaderAttribute(WHBGfxShaderGroup *g, const char *n, uint32_t b, uint32_t o, uint32_t f);
BOOL WHBGfxInitFetchShader(WHBGfxShaderGroup *g);
void WHBGfxFreeShaderGroup(WHBGfxShaderGroup *g);
GX2ColorBuffer *WHBGfxGetTVColourBuffer(void);
GX2DepthBuffer *WHBGfxGetTVDepthBuffer(void);
GX2ColorBuffer *WHBGfxGetDRCColourBuffer(void);
GX2DepthBuffer *WHBGfxGetDRCDepthBuffer(void);
GX2ContextState *WHBGfxGetTVContextState(void);
GX2ContextState *WHBGfxGetDRCContextState(void);

void GX2Flush(void);
BOOL GX2DrawDone(void);
OSTime GX2GetLastSubmittedTimeStamp(void);
OSTime GX2GetRetiredTimeStamp(void);
void GX2SetContextState(const GX2ContextState *ctx);
void GX2SetColorBuffer(const GX2ColorBuffer *cb, GX2RenderTarget rt);
void GX2SetDepthBuffer(const GX2DepthBuffer *db);
void GX2ClearBuffersEx(GX2ColorBuffer *cb, GX2DepthBuffer *db, float r, float g, float b, float a,
                       float depth, uint8_t stencil, GX2ClearFlags flags);
void GX2Invalidate(GX2InvalidateMode mode, void *buffer, uint32_t size);
void GX2InitSampler(GX2Sampler *s, GX2TexClampMode c, GX2TexXYFilterMode f);
void GX2SetViewport(float x, float y, float w, float h, float zn, float zf);
void GX2SetScissor(uint32_t x, uint32_t y, uint32_t w, uint32_t h);
void GX2SetShaderMode(GX2ShaderMode m);
void GX2SetVertexShader(const GX2VertexShader *vs);
void GX2SetPixelShader(const GX2PixelShader *ps);
void GX2SetFetchShader(const GX2FetchShader *fs);
void GX2SetPixelTexture(const GX2Texture *tex, uint32_t slot);
void GX2SetPixelSampler(const GX2Sampler *s, uint32_t slot);
void GX2SetDepthOnlyControl(BOOL dt, BOOL dw, GX2CompareFunction fn);
void GX2SetAlphaTest(BOOL at, GX2CompareFunction fn, float ref);
void GX2SetCullOnlyControl(GX2FrontFace ff, BOOL cf, BOOL cb);
void GX2SetRasterizerClipControlEx(BOOL r, BOOL z, BOOL h);
void GX2SetColorControl(GX2LogicOp op, uint8_t b, BOOL m, BOOL cw);
void GX2SetTargetChannelMasks(GX2ChannelMask m0, GX2ChannelMask m1, GX2ChannelMask m2, GX2ChannelMask m3,
                              GX2ChannelMask m4, GX2ChannelMask m5, GX2ChannelMask m6, GX2ChannelMask m7);
void GX2DrawEx(GX2PrimitiveMode m, uint32_t cnt, uint32_t off, uint32_t inst);
void GX2CalcTVSize(GX2TVRenderMode m, GX2SurfaceFormat f, GX2BufferingMode b, uint32_t *sz, uint32_t *unk);
void GX2CalcDRCSize(GX2DrcRenderMode m, GX2SurfaceFormat f, GX2BufferingMode b, uint32_t *sz, uint32_t *unk);
GX2DrcRenderMode GX2GetSystemDRCMode(void);
H

for hdr in \
   coreinit/debug.h coreinit/memdefaultheap.h coreinit/memexpheap.h \
   coreinit/memfrmheap.h coreinit/memheap.h coreinit/memlist.h coreinit/thread.h \
   gx2/clear.h gx2/display.h gx2/draw.h gx2/event.h gx2/mem.h gx2/registers.h \
   gx2/sampler.h gx2/state.h gx2/surface.h gx2/texture.h gx2/utils.h \
   gx2r/buffer.h gx2r/draw.h gx2r/surface.h \
   proc_ui/procui.h whb/gfx.h
do
   printf '#pragma once\n#include "cafe_stubs.h"\n' > "$scratch/include/$hdr"
done

"${CC:-gcc}" -std=gnu11 -O2 -Wall -Wextra -Werror \
   -I"$scratch/include" \
   -I"$source_dir/wiiu/loading_host" \
   "$diagnostic_dir/host_test.c" \
   -o "$scratch/host_test"
"$scratch/host_test"

cp "$diagnostic_dir/host_tests.rs" "$scratch/host_tests.rs"
ln -s "$source_dir" "$scratch/source"
cat > "$scratch/report.c" <<'C'
void OSReport(const char *format, ...) { (void)format; }
C
"${CC:-gcc}" -std=gnu11 -Wall -Wextra -Werror -c "$scratch/report.c" -o "$scratch/report.o"
"${RUSTC:-rustc}" --edition 2021 -D warnings --test "$scratch/host_tests.rs" \
   -C link-arg="$scratch/report.o" -o "$scratch/host_tests"
"$scratch/host_tests"

if [ -n "${DEVKITPPC:-}" ] && [ -x "$DEVKITPPC/bin/powerpc-eabi-gcc" ] && [ -n "${DEVKITPRO:-}" ]; then
   "$DEVKITPPC/bin/powerpc-eabi-gcc" -std=gnu11 -mcpu=750 -meabi -mhard-float \
      -DESPRESSO -D__WIIU__ -D__WUT__ -O2 -Wall -Wextra -Werror \
      -I"$DEVKITPRO/wut/include" \
      -I"$source_dir/wiiu/loading_host" \
      -c "$source_dir/wiiu/loading_host/world_scale.c" \
      -o "$scratch/world_scale_ppc.o"
   echo "gx2-mem1-probe PowerPC Cafe compile check: OK"
fi
