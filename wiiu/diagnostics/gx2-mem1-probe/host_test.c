#define HORIZON_MEM1_HOST_STUBS_DEFINED 1
#include "cafe_stubs.h"

#include <assert.h>
#include <inttypes.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Pull in the real production implementation under test. */
#include "world_scale.c"

/* -------------------------------------------------------------------------
 * Simulated Cafe OS / WUT / GX2 / ProcUI host harness
 * ------------------------------------------------------------------------- */

enum {
   SIM_MEM1_BASE_VADDR = 0xF4000000u,
   SIM_MEM1_TOTAL_BYTES = 32 * 1024 * 1024,
   /* Real Cafe OS pre-WHBGfxInit head reservation that yields 13,512,684 B free
    * after WHB's 20,029,440 B display surfaces + 0x54 EXPH header + 4x0x14 MBlocks. */
   SIM_OS_MEM1_HEAD_RESERVE = 12144,
   SIM_MAX_BLOCKS = 32,
   SIM_MAX_CALLBACKS = 16,
};

typedef struct {
   bool in_use;
   bool is_whb_display;
   void *ptr;
   uint32_t size;
   uint32_t mblock_size;
} SimExpBlock;

typedef struct {
   ProcUICallbackType type;
   ProcUICallback cb;
   void *param;
   uint32_t priority;
} SimCallback;

static struct {
   OSThread main_thread;
   OSThread worker_thread;
   OSThread *current_thread;

   bool procui_running;
   bool procui_foreground;
   bool forbid_procui_in_foreground_call;
   SimCallback callbacks[SIM_MAX_CALLBACKS];
   uint32_t callback_count;

   uint8_t *mem1_backing;
   uint8_t *mem2_default_backing;
   MEMFrmHeap base_mem1_storage;
   MEMFrmHeapState frm_state_storage;
   MEMHeapHeader fake_mem2_heap;
   MEMHeapHeader rogue_parent_heap;

   MEMHeapHandle base_mem1_handle;
   int base_mem1_arena;
   MEMExpHeap *gfx_exp_heap;
   int gfx_exp_arena;
   MEMHeapHandle gfx_exp_parent;
   bool contain_returns_base_frmh;

   uint32_t exp_total_span;
   uint32_t exp_cursor_offset;
   uint32_t exp_free_bytes;
   uint32_t exp_free_calls;
   uint32_t exp_alloc_calls;
   SimExpBlock blocks[SIM_MAX_BLOCKS];

   GX2ContextState tv_ctx;
   GX2ContextState drc_ctx;
   GX2ColorBuffer whb_tv_cb;
   GX2DepthBuffer whb_tv_db;
   GX2ColorBuffer whb_drc_cb;
   GX2DepthBuffer whb_drc_db;
   bool whb_gfx_has_foreground;

   GX2PixelShader ps;
   GX2VertexShader vs;
   GX2SamplerVar sampler_var;

   uint32_t flush_calls;
   uint32_t draw_done_calls;
   BOOL draw_done_result;
   OSTime submitted_ts;
   OSTime retired_ts;
   bool advance_retired_on_draw_done;

   const GX2ColorBuffer *bound_cb[2];
   const GX2DepthBuffer *bound_db[2];
   const GX2ColorBuffer *world_pass_cb[2];
   const GX2DepthBuffer *world_pass_db[2];
   const GX2Texture *composited_tex[2];
   const void *last_invalidated_color_tex_ptr[2];
   uint32_t active_ctx_target;

   bool setup_flush_enabled;
   char log_buf[65536];
   size_t log_len;
} G;

const uint8_t _binary_world_scale_gsh_start[16] = {0};

void OSReport(const char *fmt, ...)
{
   va_list ap;
   va_start(ap, fmt);
   int n = vsnprintf(G.log_buf + G.log_len, sizeof(G.log_buf) - G.log_len, fmt, ap);
   va_end(ap);
   if (n > 0) {
      size_t adv = (size_t)n;
      if (G.log_len + adv >= sizeof(G.log_buf)) G.log_len = sizeof(G.log_buf) - 1;
      else G.log_len += adv;
   }
}

OSThread *OSGetCurrentThread(void) { return G.current_thread; }

BOOL ProcUIIsRunning(void) { return G.procui_running ? TRUE : FALSE; }

BOOL ProcUIInForeground(void)
{
   /* Enforce Cafe OS procui.h contract: never call ProcUIInForeground after ProcUIShutdown! */
   assert(!G.forbid_procui_in_foreground_call);
   return G.procui_foreground ? TRUE : FALSE;
}

void ProcUIRegisterCallback(ProcUICallbackType type, ProcUICallback cb, void *param, uint32_t priority)
{
   assert(G.callback_count < SIM_MAX_CALLBACKS);
   G.callbacks[G.callback_count++] = (SimCallback){
      .type = type,
      .cb = cb,
      .param = param,
      .priority = priority,
   };
}

MEMHeapHandle MEMGetBaseHeapHandle(MEMBaseHeapType type)
{
   if (type == MEM_BASE_HEAP_MEM1) return G.base_mem1_handle;
   return NULL;
}

MEMBaseHeapType MEMGetArena(MEMHeapHandle handle)
{
   if (handle && handle == G.base_mem1_handle) return (MEMBaseHeapType)G.base_mem1_arena;
   if (handle && handle == (MEMHeapHandle)G.gfx_exp_heap) return (MEMBaseHeapType)G.gfx_exp_arena;
   return (MEMBaseHeapType)1;
}

MEMHeapHandle MEMFindParentHeap(MEMHeapHandle handle)
{
   if (handle && handle == (MEMHeapHandle)G.gfx_exp_heap) return G.gfx_exp_parent;
   return NULL;
}

static SimExpBlock *find_exp_block(const void *ptr)
{
   for (uint32_t i = 0; i < SIM_MAX_BLOCKS; ++i) {
      if (G.blocks[i].in_use && G.blocks[i].ptr == ptr) return &G.blocks[i];
   }
   return NULL;
}

MEMHeapHeader *MEMFindContainHeap(void *block)
{
   if (!block) return NULL;
   if (G.gfx_exp_heap) {
      uintptr_t addr = (uintptr_t)block;
      uintptr_t s = (uintptr_t)G.gfx_exp_heap->header.dataStart;
      uintptr_t e = (uintptr_t)G.gfx_exp_heap->header.dataEnd;
      if (addr >= s && addr < e) {
         if (G.contain_returns_base_frmh) return G.base_mem1_handle;
         return &G.gfx_exp_heap->header;
      }
   }
   return &G.fake_mem2_heap;
}

uint32_t MEMGetTotalFreeSizeForExpHeap(MEMHeapHandle heap)
{
   if (heap == &G.fake_mem2_heap) return 128 * 1024 * 1024;
   assert(heap == &G.gfx_exp_heap->header);
   return G.exp_free_bytes;
}

uint32_t MEMGetAllocatableSizeForExpHeapEx(MEMHeapHandle heap, int alignment)
{
   if (heap == &G.fake_mem2_heap) return 64 * 1024 * 1024;
   assert(heap == &G.gfx_exp_heap->header);
   assert(alignment > 0);
   uint32_t overhead = (uint32_t)alignment + sizeof(MEMExpHeapBlock);
   return G.exp_free_bytes > overhead ? (G.exp_free_bytes - overhead) : 0;
}

uint32_t MEMGetAllocatableSizeForFrmHeapEx(MEMHeapHandle heap, int alignment)
{
   (void)heap;
   (void)alignment;
   return 0;
}

void *MEMAllocFromExpHeapEx(MEMHeapHandle heap, uint32_t size, int alignment)
{
   assert(heap == &G.gfx_exp_heap->header);
   assert(G.current_thread == &G.main_thread);
   assert(alignment > 0 && (alignment & (alignment - 1)) == 0);
   G.exp_alloc_calls++;

   uintptr_t data_start = (uintptr_t)G.gfx_exp_heap->header.dataStart;
   uintptr_t data_end = (uintptr_t)G.gfx_exp_heap->header.dataEnd;

   /* Reuse exact freed slot first if available, else bump cursor. */
   uint32_t align_u = (uint32_t)alignment;
   uintptr_t raw = data_start + G.exp_cursor_offset + sizeof(MEMExpHeapBlock);
   uintptr_t aligned = (raw + (align_u - 1u)) & ~(uintptr_t)(align_u - 1u);
   uint32_t cost = size + sizeof(MEMExpHeapBlock);
   if (G.exp_free_bytes < cost || aligned + size > data_end) {
      /* Compact cursor when all non-WHB blocks were freed. */
      bool any_non_whb = false;
      uintptr_t max_whb_end = data_start;
      for (uint32_t i = 0; i < SIM_MAX_BLOCKS; ++i) {
         if (G.blocks[i].in_use) {
            if (!G.blocks[i].is_whb_display) any_non_whb = true;
            uintptr_t end_i = (uintptr_t)G.blocks[i].ptr + G.blocks[i].size;
            if (end_i > max_whb_end) max_whb_end = end_i;
         }
      }
      if (!any_non_whb) {
         G.exp_cursor_offset = (uint32_t)(max_whb_end - data_start);
         raw = data_start + G.exp_cursor_offset + sizeof(MEMExpHeapBlock);
         aligned = (raw + (align_u - 1u)) & ~(uintptr_t)(align_u - 1u);
      }
      if (G.exp_free_bytes < cost || aligned + size > data_end) return NULL;
   }

   for (uint32_t i = 0; i < SIM_MAX_BLOCKS; ++i) {
      if (!G.blocks[i].in_use) {
         G.blocks[i] = (SimExpBlock){
            .in_use = true,
            .is_whb_display = false,
            .ptr = (void *)aligned,
            .size = size,
            .mblock_size = size,
         };
         G.exp_cursor_offset = (uint32_t)((aligned + size) - data_start);
         G.exp_free_bytes -= cost;
         return (void *)aligned;
      }
   }
   return NULL;
}

void MEMFreeToExpHeap(MEMHeapHandle heap, void *block)
{
   assert(heap == &G.gfx_exp_heap->header);
   assert(G.whb_gfx_has_foreground);
   SimExpBlock *b = find_exp_block(block);
   assert(b != NULL);
   b->in_use = false;
   G.exp_free_bytes += b->size + sizeof(MEMExpHeapBlock);
   G.exp_free_calls++;
}

uint32_t MEMGetSizeForMBlockExpHeap(void *block)
{
   SimExpBlock *b = find_exp_block(block);
   return b ? b->mblock_size : 0;
}

void *MEMAllocFromDefaultHeapEx(uint32_t size, int alignment)
{
   (void)alignment;
   return malloc(size);
}

void MEMFreeToDefaultHeap(void *ptr) { free(ptr); }

/* GX2 & WHB stubs matching real Wii U 75% and 100% 2D_THIN1 geometry */
void GX2CalcSurfaceSizeAndAlignment(GX2Surface *s)
{
   s->tileMode = GX2_TILE_MODE_2D_THIN1;
   s->alignment = 2048;
   s->pitch = (s->width + 31u) & ~31u;
   uint32_t aligned_h = (s->height + 7u) & ~7u;
   if (s->width == 1440 && s->height == 809) {
      s->pitch = 1440;
      s->imageSize = 4700160u;
   } else if (s->width == 641 && s->height == 360) {
      s->pitch = 672;
      s->imageSize = 989184u;
   } else if (s->width == 1920 && s->height == 1080) {
      s->pitch = 1920;
      s->imageSize = 8355840u;
   } else if (s->width == 854 && s->height == 480) {
      s->pitch = 864;
      s->imageSize = 1658880u;
   } else {
      s->imageSize = s->pitch * aligned_h * 4u;
   }
}

void GX2InitColorBufferRegs(GX2ColorBuffer *cb)
{
   cb->regs[0] = cb->surface.width ^ (cb->surface.height << 16);
   cb->regs[1] = cb->surface.pitch ^ ((uint32_t)cb->surface.format << 8);
   cb->regs[2] = ((uint32_t)cb->surface.tileMode << 16) | cb->viewNumSlices;
}

void GX2InitDepthBufferRegs(GX2DepthBuffer *db)
{
   db->regs[0] = db->surface.width ^ (db->surface.height << 16);
   db->regs[1] = db->surface.pitch ^ ((uint32_t)db->surface.format << 8);
   db->regs[2] = ((uint32_t)db->surface.tileMode << 16) | db->viewNumSlices;
}

void GX2InitTextureRegs(GX2Texture *tex)
{
   tex->regs[0] = tex->surface.width ^ (tex->surface.height << 16);
   tex->regs[1] = tex->surface.pitch ^ ((uint32_t)tex->surface.format << 8);
   tex->regs[2] = tex->compMap ^ tex->viewNumMips;
}

BOOL GX2RCreateSurface(GX2Surface *surface, GX2RResourceFlags flags)
{
   (void)flags;
   GX2CalcSurfaceSizeAndAlignment(surface);
   surface->image = calloc(1, surface->imageSize);
   return surface->image ? TRUE : FALSE;
}

void GX2RDestroySurfaceEx(GX2Surface *surface, GX2RResourceFlags flags)
{
   (void)flags;
   free(surface->image);
   surface->image = NULL;
}

BOOL GX2RCreateBuffer(GX2RBuffer *buffer)
{
   buffer->buffer = calloc(buffer->elemCount, buffer->elemSize);
   return buffer->buffer ? TRUE : FALSE;
}

BOOL GX2RBufferExists(const GX2RBuffer *buffer) { return buffer && buffer->buffer != NULL; }
void GX2RDestroyBufferEx(GX2RBuffer *buffer, uint32_t flags)
{
   (void)flags;
   free(buffer->buffer);
   buffer->buffer = NULL;
}
void *GX2RLockBufferEx(GX2RBuffer *buffer, uint32_t flags) { (void)flags; return buffer->buffer; }
void GX2RUnlockBufferEx(GX2RBuffer *buffer, uint32_t flags) { (void)buffer; (void)flags; }
void GX2RSetAttributeBuffer(GX2RBuffer *b, uint32_t idx, uint32_t stride, uint32_t off)
{
   (void)b; (void)idx; (void)stride; (void)off;
}

BOOL WHBGfxLoadGFDShaderGroup(WHBGfxShaderGroup *group, uint32_t index, const void *file)
{
   (void)index; (void)file;
   group->pixelShader = &G.ps;
   group->vertexShader = &G.vs;
   return TRUE;
}
BOOL WHBGfxInitShaderAttribute(WHBGfxShaderGroup *g, const char *n, uint32_t b, uint32_t o, uint32_t f)
{
   (void)g; (void)n; (void)b; (void)o; (void)f;
   return TRUE;
}
BOOL WHBGfxInitFetchShader(WHBGfxShaderGroup *g) { (void)g; return TRUE; }
void WHBGfxFreeShaderGroup(WHBGfxShaderGroup *g) { memset(g, 0, sizeof(*g)); }

GX2ColorBuffer *WHBGfxGetTVColourBuffer(void) { return &G.whb_tv_cb; }
GX2DepthBuffer *WHBGfxGetTVDepthBuffer(void) { return &G.whb_tv_db; }
GX2ColorBuffer *WHBGfxGetDRCColourBuffer(void) { return &G.whb_drc_cb; }
GX2DepthBuffer *WHBGfxGetDRCDepthBuffer(void) { return &G.whb_drc_db; }
GX2ContextState *WHBGfxGetTVContextState(void) { return &G.tv_ctx; }
GX2ContextState *WHBGfxGetDRCContextState(void) { return &G.drc_ctx; }

void GX2Flush(void)
{
   G.flush_calls++;
   G.submitted_ts += 10;
}

BOOL GX2DrawDone(void)
{
   G.draw_done_calls++;
   if (G.draw_done_result && G.advance_retired_on_draw_done) {
      G.retired_ts = G.submitted_ts;
   }
   return G.draw_done_result;
}

OSTime GX2GetLastSubmittedTimeStamp(void) { return G.submitted_ts; }
OSTime GX2GetRetiredTimeStamp(void) { return G.retired_ts; }

void GX2SetContextState(const GX2ContextState *ctx)
{
   G.active_ctx_target = (ctx == &G.drc_ctx) ? 1u : 0u;
}

void GX2SetColorBuffer(const GX2ColorBuffer *cb, GX2RenderTarget rt)
{
   (void)rt;
   G.bound_cb[G.active_ctx_target] = cb;
   if (cb != &G.whb_tv_cb && cb != &G.whb_drc_cb) {
      G.world_pass_cb[G.active_ctx_target] = cb;
   }
}

void GX2SetDepthBuffer(const GX2DepthBuffer *db)
{
   G.bound_db[G.active_ctx_target] = db;
   if (db != &G.whb_tv_db && db != &G.whb_drc_db) {
      G.world_pass_db[G.active_ctx_target] = db;
   }
}

void GX2ClearBuffersEx(GX2ColorBuffer *cb, GX2DepthBuffer *db, float r, float g, float b, float a,
                       float depth, uint8_t stencil, GX2ClearFlags flags)
{
   (void)cb; (void)db; (void)r; (void)g; (void)b; (void)a; (void)depth; (void)stencil; (void)flags;
}

void GX2Invalidate(GX2InvalidateMode mode, void *buffer, uint32_t size)
{
   assert(buffer != NULL && size > 0);
   if (mode & GX2_INVALIDATE_MODE_TEXTURE) {
      G.last_invalidated_color_tex_ptr[G.active_ctx_target] = buffer;
   }
}

void GX2InitSampler(GX2Sampler *s, GX2TexClampMode c, GX2TexXYFilterMode f) { (void)s; (void)c; (void)f; }
void GX2SetViewport(float x, float y, float w, float h, float zn, float zf) { (void)x; (void)y; (void)w; (void)h; (void)zn; (void)zf; }
void GX2SetScissor(uint32_t x, uint32_t y, uint32_t w, uint32_t h) { (void)x; (void)y; (void)w; (void)h; }
void GX2SetShaderMode(GX2ShaderMode m) { (void)m; }
void GX2SetVertexShader(const GX2VertexShader *vs) { (void)vs; }
void GX2SetPixelShader(const GX2PixelShader *ps) { (void)ps; }
void GX2SetFetchShader(const GX2FetchShader *fs) { (void)fs; }
void GX2SetPixelTexture(const GX2Texture *tex, uint32_t slot) { (void)slot; G.composited_tex[G.active_ctx_target] = tex; }
void GX2SetPixelSampler(const GX2Sampler *s, uint32_t slot) { (void)s; (void)slot; }
void GX2SetDepthOnlyControl(BOOL dt, BOOL dw, GX2CompareFunction fn) { (void)dt; (void)dw; (void)fn; }
void GX2SetAlphaTest(BOOL at, GX2CompareFunction fn, float ref) { (void)at; (void)fn; (void)ref; }
void GX2SetCullOnlyControl(GX2FrontFace ff, BOOL cf, BOOL cb) { (void)ff; (void)cf; (void)cb; }
void GX2SetRasterizerClipControlEx(BOOL r, BOOL z, BOOL h) { (void)r; (void)z; (void)h; }
void GX2SetColorControl(GX2LogicOp op, uint8_t b, BOOL m, BOOL cw) { (void)op; (void)b; (void)m; (void)cw; }
void GX2SetTargetChannelMasks(GX2ChannelMask m0, GX2ChannelMask m1, GX2ChannelMask m2, GX2ChannelMask m3,
                              GX2ChannelMask m4, GX2ChannelMask m5, GX2ChannelMask m6, GX2ChannelMask m7)
{
   (void)m0; (void)m1; (void)m2; (void)m3; (void)m4; (void)m5; (void)m6; (void)m7;
}
void GX2DrawEx(GX2PrimitiveMode m, uint32_t cnt, uint32_t off, uint32_t inst) { (void)m; (void)cnt; (void)off; (void)inst; }
void GX2CalcTVSize(GX2TVRenderMode m, GX2SurfaceFormat f, GX2BufferingMode b, uint32_t *sz, uint32_t *unk)
{
   (void)m; (void)f; (void)b; *sz = 16711680u; *unk = 0;
}
void GX2CalcDRCSize(GX2DrcRenderMode m, GX2SurfaceFormat f, GX2BufferingMode b, uint32_t *sz, uint32_t *unk)
{
   (void)m; (void)f; (void)b; *sz = 3317760u; *unk = 0;
}
GX2DrcRenderMode GX2GetSystemDRCMode(void) { return GX2_DRC_RENDER_MODE_SINGLE; }

bool horizon_gx2_profile_world_setup_flush(void) { return G.setup_flush_enabled; }

/* Simulated WHBGfx ProcUI callbacks (priority 100, registered before app/world_scale) */
static void whb_allocate_display_surfaces_in_mem1(void)
{
   uintptr_t frm_alloc = (uintptr_t)G.base_mem1_storage.header.dataStart + SIM_OS_MEM1_HEAD_RESERVE;
   uintptr_t frm_end = (uintptr_t)G.base_mem1_storage.header.dataEnd;
   G.gfx_exp_heap = (MEMExpHeap *)frm_alloc;
   memset(G.gfx_exp_heap, 0, sizeof(*G.gfx_exp_heap));
   G.gfx_exp_heap->header.tag = MEM_EXPANDED_HEAP_TAG;
   G.gfx_exp_heap->header.flags = 0; /* WHB GfxHeapInitMEM1 creates EXPH with flags=0! */
   G.gfx_exp_heap->header.dataStart = (void *)((frm_alloc + sizeof(MEMExpHeap) + 3u) & ~(uintptr_t)3u);
   G.gfx_exp_heap->header.dataEnd = (void *)frm_end;

   G.base_mem1_storage.header.list.head = G.gfx_exp_heap;
   G.base_mem1_storage.header.list.tail = G.gfx_exp_heap;
   G.base_mem1_storage.header.list.count = 1;
   G.base_mem1_storage.header.list.offsetToMemoryLink = offsetof(MEMHeapHeader, link);
   G.gfx_exp_heap->header.link.prev = NULL;
   G.gfx_exp_heap->header.link.next = NULL;

   G.exp_total_span = (uint32_t)((uintptr_t)G.gfx_exp_heap->header.dataEnd -
                                 (uintptr_t)G.gfx_exp_heap->header.dataStart);
   G.exp_cursor_offset = 0;
   G.exp_free_bytes = G.exp_total_span;
   memset(G.blocks, 0, sizeof(G.blocks));

   G.whb_tv_cb.surface = world_surface(1920, 1080, GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8);
   G.whb_tv_db.surface = world_surface(1920, 1080, (GX2SurfaceFormat)0x80e);
   G.whb_drc_cb.surface = world_surface(854, 480, GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8);
   G.whb_drc_db.surface = world_surface(854, 480, (GX2SurfaceFormat)0x80e);
   GX2Surface *surfs[4] = {
      &G.whb_tv_cb.surface, &G.whb_tv_db.surface,
      &G.whb_drc_cb.surface, &G.whb_drc_db.surface,
   };
   for (uint32_t i = 0; i < 4; ++i) {
      GX2CalcSurfaceSizeAndAlignment(surfs[i]);
      surfs[i]->image = MEMAllocFromExpHeapEx(&G.gfx_exp_heap->header,
                                              surfs[i]->imageSize,
                                              (int)surfs[i]->alignment);
      assert(surfs[i]->image != NULL);
      SimExpBlock *b = find_exp_block(surfs[i]->image);
      assert(b != NULL);
      b->is_whb_display = true;
   }
   G.whb_gfx_has_foreground = true;
}

static uint32_t sim_whb_gfx_proc_acquired(void *ctx)
{
   (void)ctx;
   if (!G.whb_gfx_has_foreground) {
      whb_allocate_display_surfaces_in_mem1();
   }
   return 0;
}

static uint32_t sim_whb_gfx_proc_released(void *ctx)
{
   (void)ctx;
   if (!G.whb_gfx_has_foreground) return 0;
   /* CRITICAL CONTRACT: Every non-WHB MEM1 allocation MUST already be freed
    * BEFORE WHB's GfxProcCallbackReleased destroys sGfxHeapMEM1! */
   for (uint32_t i = 0; i < SIM_MAX_BLOCKS; ++i) {
      if (G.blocks[i].in_use) {
         assert(G.blocks[i].is_whb_display &&
                "Foreign world_scale MEM1 block still live when GfxHeapDestroyMEM1 ran!");
      }
   }
   MEMFreeToExpHeap(&G.gfx_exp_heap->header, G.whb_tv_cb.surface.image);
   MEMFreeToExpHeap(&G.gfx_exp_heap->header, G.whb_tv_db.surface.image);
   MEMFreeToExpHeap(&G.gfx_exp_heap->header, G.whb_drc_cb.surface.image);
   MEMFreeToExpHeap(&G.gfx_exp_heap->header, G.whb_drc_db.surface.image);
   G.whb_tv_cb.surface.image = NULL;
   G.whb_tv_db.surface.image = NULL;
   G.whb_drc_cb.surface.image = NULL;
   G.whb_drc_db.surface.image = NULL;
   G.gfx_exp_heap = NULL;
   G.base_mem1_storage.header.list.head = NULL;
   G.base_mem1_storage.header.list.tail = NULL;
   G.base_mem1_storage.header.list.count = 0;
   G.whb_gfx_has_foreground = false;
   return 0;
}

static void reset_sim(void)
{
   /* Reset world_scale.c module-static state for clean isolated test cases. */
   render_thread = NULL;
   active_mem1_owner = NULL;
   foreground_epoch = 1;
   released_at_epoch = 0;
   procui_callbacks_registered = false;

   free(G.mem1_backing);
   memset(&G, 0, sizeof(G));
   G.mem1_backing = calloc(1, SIM_MEM1_TOTAL_BYTES);
   assert(G.mem1_backing != NULL);

   G.current_thread = &G.main_thread;
   G.procui_running = true;
   G.procui_foreground = true;
   G.draw_done_result = TRUE;
   G.advance_retired_on_draw_done = true;
   G.submitted_ts = 100;
   G.retired_ts = 100;

   /* Base MEM1 frame heap ('FRMH') with WHB's 0x123DECAF state tag */
   G.base_mem1_storage.header.tag = MEM_FRAME_HEAP_TAG;
   G.base_mem1_storage.header.dataStart = G.mem1_backing;
   G.base_mem1_storage.header.dataEnd = G.mem1_backing + SIM_MEM1_TOTAL_BYTES;
   G.frm_state_storage.tag = 0x123DECAFu;
   G.frm_state_storage.head = G.mem1_backing + SIM_OS_MEM1_HEAD_RESERVE;
   G.frm_state_storage.tail = G.mem1_backing + SIM_MEM1_TOTAL_BYTES;
   G.base_mem1_storage.previousState = (MEMFrmHeapState *)((uintptr_t)G.mem1_backing + 64u);
   memcpy(G.base_mem1_storage.previousState, &G.frm_state_storage, sizeof(MEMFrmHeapState));

   G.base_mem1_handle = &G.base_mem1_storage.header;
   G.base_mem1_arena = MEM_BASE_HEAP_MEM1;
   /* Real Cafe OS coreinit.rpl returns non-MEM1 for nested sGfxHeapMEM1 EXPH! */
   G.gfx_exp_arena = 9;
   G.gfx_exp_parent = G.base_mem1_handle;

   G.fake_mem2_heap.tag = MEM_EXPANDED_HEAP_TAG;
   G.fake_mem2_heap.flags = MEM_HEAP_FLAG_USE_LOCK;
   G.rogue_parent_heap.tag = MEM_FRAME_HEAP_TAG;

   G.sampler_var.name = "uWorld";
   G.sampler_var.type = GX2_SAMPLER_VAR_TYPE_SAMPLER_2D;
   G.sampler_var.location = 0;
   G.ps.samplerVarCount = 1;
   G.ps.samplerVars = &G.sampler_var;
   G.ps.mode = GX2_SHADER_MODE_UNIFORM_REGISTER;
   G.vs.mode = GX2_SHADER_MODE_UNIFORM_REGISTER;

   /* Register WHB's own ProcUI callbacks at priority 100, just like WHBGfxInit */
   ProcUIRegisterCallback(PROCUI_CALLBACK_ACQUIRE, sim_whb_gfx_proc_acquired, NULL, 100);
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, sim_whb_gfx_proc_released, NULL, 100);
   whb_allocate_display_surfaces_in_mem1();
   G.exp_alloc_calls = 0;
   G.exp_free_calls = 0;
}

static void dispatch_procui(ProcUICallbackType type, bool descending_priority)
{
   SimCallback order[SIM_MAX_CALLBACKS];
   uint32_t n = 0;
   for (uint32_t i = 0; i < G.callback_count; ++i) {
      if (G.callbacks[i].type == type) order[n++] = G.callbacks[i];
   }
   for (uint32_t i = 0; i < n; ++i) {
      for (uint32_t j = i + 1; j < n; ++j) {
         bool swap = descending_priority
            ? (order[j].priority > order[i].priority)
            : (order[j].priority < order[i].priority);
         if (swap) {
            SimCallback tmp = order[i];
            order[i] = order[j];
            order[j] = tmp;
         }
      }
   }
   for (uint32_t i = 0; i < n; ++i) {
      order[i].cb(order[i].param);
   }
}

static const uint32_t DIMS_75[4] = {1440, 809, 641, 360};

/* 1. Exact physical Cafe OS topology (MEMGetArena(sGfxHeapMEM1) != 0) across all 5 modes */
static void test_physical_cafe_os_nested_exph_all_modes(void)
{
   reset_sim();
   const uint32_t mblk = (uint32_t)sizeof(MEMExpHeapBlock);
   const uint32_t baseline_free = MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header);
   assert(baseline_free == G.exp_total_span - 20029440u - 4u * mblk);
   assert(baseline_free > 13500000u && baseline_free < 13525000u);

   const struct {
      uint32_t mask;
      const char *expect_line;
      uint32_t expected_used_bytes;
      uint32_t expected_slots;
   } cases[] = {
      {HORIZON_MEM1_TV_DEPTH, "Horizon GX2 MEM1: mode=tv_depth result=active ", 4700160u + 1u * mblk, 1u},
      {HORIZON_MEM1_TV_COLOR, "Horizon GX2 MEM1: mode=tv_color result=active ", 4700160u + 1u * mblk, 1u},
      {HORIZON_MEM1_TV_CBDB, "Horizon GX2 MEM1: mode=tv_cbdb result=active ", 9400320u + 2u * mblk, 2u},
      {HORIZON_MEM1_DRC_CBDB, "Horizon GX2 MEM1: mode=drc_cbdb result=active ", 1978368u + 2u * mblk, 2u},
      {HORIZON_MEM1_ALL_CBDB,
       "Horizon GX2 MEM1: mode=all_cbdb result=active ", 11378688u + 4u * mblk, 4u},
   };

   for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
      G.log_len = 0;
      G.log_buf[0] = '\0';
      uint32_t surface_bytes = 0;
      HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
      assert(scale != NULL);
      assert(surface_bytes == 11378688u);

      horizon_gx2_world_scale_try_mem1(scale, cases[i].mask);
      assert(strstr(G.log_buf, "Horizon GX2 MEM1 heap: verified=1 reason=ok") != NULL);
      assert(strstr(G.log_buf, "owner_arena=9") != NULL);
      assert(strstr(G.log_buf, "frm_state=0x123decaf") != NULL);
      assert(strstr(G.log_buf, cases[i].expect_line) != NULL);
      assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) ==
             baseline_free - cases[i].expected_used_bytes);
      assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) >= MEM1_MIN_RESERVE);

      /* Calling try_mem1 again in same epoch with same mask is a no-op. */
      uint32_t allocs_before = G.exp_alloc_calls;
      horizon_gx2_world_scale_try_mem1(scale, cases[i].mask);
      assert(G.exp_alloc_calls == allocs_before);

      horizon_gx2_world_scale_destroy(scale);
      assert(strstr(G.log_buf, "Horizon GX2 MEM1 release: reason=destroy result=retired_and_freed") != NULL);
      assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) == baseline_free);
   }
}

/* 2. Parent FRMH MEMFindContainHeap fallback via base_mem1->list */
static void test_parent_frmh_contain_fallback(void)
{
   reset_sim();
   G.contain_returns_base_frmh = true;
   uint32_t surface_bytes = 0;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   assert(scale != NULL);

   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == HORIZON_MEM1_TV_CBDB);
   assert(strstr(G.log_buf, "Horizon GX2 MEM1: mode=tv_cbdb result=active ") != NULL);

   /* Corrupt child count -> must reject if tried fresh */
   horizon_gx2_world_scale_destroy(scale);

   G.log_len = 0;
   G.log_buf[0] = '\0';
   G.base_mem1_storage.header.list.count = 2; /* dangling second child */
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(child_exph_not_unique)") != NULL);
   horizon_gx2_world_scale_destroy(scale);
}

/* 3. Strict ownership rejections (never treat raw MEM1 addresses as permission) */
static void test_strict_ownership_rejections(void)
{
   uint32_t surface_bytes = 0;

   /* 3a: Null base_mem1 handle even with display addresses inside MEM1 backing */
   reset_sim();
   G.base_mem1_handle = NULL;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(null_base_mem1)") != NULL);
   horizon_gx2_world_scale_destroy(scale);

   /* 3b: Base heap tag != FRMH */
   reset_sim();
   G.base_mem1_storage.header.tag = MEM_EXPANDED_HEAP_TAG;
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(base_not_frmh)") != NULL);
   horizon_gx2_world_scale_destroy(scale);

   /* 3c: Parent heap mismatch */
   reset_sim();
   G.gfx_exp_parent = &G.rogue_parent_heap;
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(parent_not_base_mem1)") != NULL);
   horizon_gx2_world_scale_destroy(scale);

   /* 3d: Owner EXPH dataEnd extends 4 bytes past base_mem1->dataEnd */
   reset_sim();
   G.gfx_exp_heap->header.dataEnd = (uint8_t *)G.base_mem1_storage.header.dataEnd + 4;
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(owner_outside_base_mem1)") != NULL);
   horizon_gx2_world_scale_destroy(scale);

   /* 3e: Display surface relocated outside base_mem1 (e.g., MEM2) */
   reset_sim();
   uint8_t *mem2_surf = calloc(1, G.whb_drc_db.surface.imageSize);
   void *saved_drc_db = G.whb_drc_db.surface.image;
   G.whb_drc_db.surface.image = mem2_surf;
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   assert(strstr(G.log_buf, "result=unverified_arena(display_outside_base_mem1)") != NULL);
   horizon_gx2_world_scale_destroy(scale);
   G.whb_drc_db.surface.image = saved_drc_db;
   free(mem2_surf);

   /* 3f: Off-render-thread access rejected (flags=0 non-thread-safe EXPH) */
   reset_sim();
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   G.current_thread = &G.worker_thread;
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   G.current_thread = &G.main_thread;
   horizon_gx2_world_scale_destroy(scale);

   /* 3g: Background state rejected */
   reset_sim();
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   G.procui_foreground = false;
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);
   assert(scale->mem1_active_mask == 0 && G.exp_alloc_calls == 0);
   G.procui_foreground = true;
   horizon_gx2_world_scale_destroy(scale);
}

/* 4. Tight MEM1 free budget: atomic all-or-nothing rollback for all_cbdb */
static void test_all_cbdb_atomic_rollback_on_partial_fit(void)
{
   const float clear[4] = {0.1f, 0.2f, 0.3f, 1.0f};
   const uint32_t tv_vp[4] = {0, 0, 1920, 1080};
   const uint32_t drc_vp[4] = {0, 0, 854, 480};

   /* 4a: 11.50 MiB free -> TV CB+DB fits (8.965 MiB + 1.50 MiB reserve = 10.465 MiB),
    * DRC depth fails reserve. Must roll back TV slots cleanly (zero leak, no partial_fallback). */
   reset_sim();
   G.exp_free_bytes = 11500u * 1024u;
   uint32_t surface_bytes = 0;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);

   assert(scale->mem1_active_mask == 0);
   assert(scale->mem1_allocated_mask == 0);
   assert(scale->mem1_epoch == 0);
   assert(active_mem1_owner == NULL);
   assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) == 11500u * 1024u);
   assert(strstr(G.log_buf,
                 "Horizon GX2 MEM1: mode=all_cbdb result=capacity_or_reserve foreground=1 "
                 "tv_color=mem2 tv_depth=mem2 drc_color=mem2 drc_depth=mem2") != NULL);
   assert(strstr(G.log_buf, "fallback_reason=capacity_or_reserve") != NULL);
   assert(strstr(G.log_buf, "partial_fallback") == NULL);
   assert(strstr(G.log_buf, "result=active") == NULL);

   /* Failed all_cbdb must bind stock MEM2 attachments for both outputs. */
   horizon_gx2_world_scale_begin(scale, 0, clear, HORIZON_MEM1_ALL_CBDB);
   assert(G.world_pass_cb[0] == &scale->outputs[0].color);
   assert(G.world_pass_db[0] == &scale->outputs[0].depth);
   horizon_gx2_world_scale_end(scale, 0, tv_vp, true);
   horizon_gx2_world_scale_begin(scale, 1, clear, HORIZON_MEM1_ALL_CBDB);
   assert(G.world_pass_cb[1] == &scale->outputs[1].color);
   assert(G.world_pass_db[1] == &scale->outputs[1].depth);
   horizon_gx2_world_scale_end(scale, 1, drc_vp, true);
   horizon_gx2_world_scale_destroy(scale);

   /* 4b: 12,300 KiB free -> TV CB+DB (9,400,320 B) + DRC depth (989,184 B) + reserve (1,572,864 B)
    * fits, but DRC color (+989,184 B) fails reserve. Must roll back ALL 3 allocated slots. */
   reset_sim();
   G.exp_free_bytes = 12300u * 1024u;
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);

   assert(scale->mem1_active_mask == 0);
   assert(scale->mem1_allocated_mask == 0);
   assert(scale->mem1_epoch == 0);
   assert(active_mem1_owner == NULL);
   assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) == 12300u * 1024u);
   assert(strstr(G.log_buf,
                 "Horizon GX2 MEM1: mode=all_cbdb result=capacity_or_reserve foreground=1 "
                 "tv_color=mem2 tv_depth=mem2 drc_color=mem2 drc_depth=mem2") != NULL);
   assert(strstr(G.log_buf, "partial_fallback") == NULL);
   horizon_gx2_world_scale_destroy(scale);
}

/* 5. Attachment & composite texture binding verification */
static void test_begin_end_attachment_and_composite_bindings(void)
{
   reset_sim();
   uint32_t surface_bytes = 0;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB);

   const float clear[4] = {0.1f, 0.2f, 0.3f, 1.0f};
   const uint32_t tv_vp[4] = {0, 0, 1920, 1080};
   const uint32_t drc_vp[4] = {0, 0, 854, 480};

   /* TV pass uses MEM1 color + MEM1 depth + MEM1 composite texture */
   horizon_gx2_world_scale_begin(scale, 0, clear, HORIZON_MEM1_TV_CBDB);
   assert(G.world_pass_cb[0] == &scale->mem1_color[0]);
   assert(G.world_pass_db[0] == &scale->mem1_depth[0]);
   horizon_gx2_world_scale_end(scale, 0, tv_vp, true);
   assert(G.bound_cb[0] == &G.whb_tv_cb);
   assert(G.bound_db[0] == &G.whb_tv_db);
   assert(G.composited_tex[0] == &scale->mem1_texture[0]);
   assert(G.last_invalidated_color_tex_ptr[0] == scale->mem1_color[0].surface.image);

   /* DRC pass uses stock MEM2 color + stock MEM2 depth + stock MEM2 texture */
   horizon_gx2_world_scale_begin(scale, 1, clear, HORIZON_MEM1_TV_CBDB);
   assert(G.world_pass_cb[1] == &scale->outputs[1].color);
   assert(G.world_pass_db[1] == &scale->outputs[1].depth);
   horizon_gx2_world_scale_end(scale, 1, drc_vp, true);
   assert(G.bound_cb[1] == &G.whb_drc_cb);
   assert(G.bound_db[1] == &G.whb_drc_db);
   assert(G.composited_tex[1] == &scale->outputs[1].texture);
   assert(G.last_invalidated_color_tex_ptr[1] == scale->outputs[1].color.surface.image);

   horizon_gx2_world_scale_destroy(scale);

   /* 5b: Both-output all_cbdb binds MEM1 color, depth, and composite texture on both TV and DRC */
   reset_sim();
   scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);
   assert(scale->mem1_active_mask == HORIZON_MEM1_ALL_CBDB);

   horizon_gx2_world_scale_begin(scale, 0, clear, HORIZON_MEM1_ALL_CBDB);
   assert(G.world_pass_cb[0] == &scale->mem1_color[0]);
   assert(G.world_pass_db[0] == &scale->mem1_depth[0]);
   horizon_gx2_world_scale_end(scale, 0, tv_vp, true);
   assert(G.bound_cb[0] == &G.whb_tv_cb);
   assert(G.bound_db[0] == &G.whb_tv_db);
   assert(G.composited_tex[0] == &scale->mem1_texture[0]);
   assert(G.last_invalidated_color_tex_ptr[0] == scale->mem1_color[0].surface.image);

   horizon_gx2_world_scale_begin(scale, 1, clear, HORIZON_MEM1_ALL_CBDB);
   assert(G.world_pass_cb[1] == &scale->mem1_color[1]);
   assert(G.world_pass_db[1] == &scale->mem1_depth[1]);
   horizon_gx2_world_scale_end(scale, 1, drc_vp, true);
   assert(G.bound_cb[1] == &G.whb_drc_cb);
   assert(G.bound_db[1] == &G.whb_drc_db);
   assert(G.composited_tex[1] == &scale->mem1_texture[1]);
   assert(G.last_invalidated_color_tex_ptr[1] == scale->mem1_color[1].surface.image);

   horizon_gx2_world_scale_destroy(scale);
}

/* 6. ProcUI release ordering (both priority directions) + HOME resume re-acquisition */
static void test_procui_release_orders_before_whb_both_priority_directions(void)
{
   for (int dir = 0; dir < 2; ++dir) {
      const bool descending = (dir == 1);
      reset_sim();
      uint32_t surface_bytes = 0;
      HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
      horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_CBDB | HORIZON_MEM1_DRC_CBDB);
      assert(scale->mem1_active_mask == (HORIZON_MEM1_TV_CBDB | HORIZON_MEM1_DRC_CBDB));

      const float clear[4] = {0, 0, 0, 1};
      const uint32_t vp[4] = {0, 0, 1920, 1080};
      horizon_gx2_world_scale_begin(scale, 0, clear, HORIZON_MEM1_TV_CBDB);
      horizon_gx2_world_scale_end(scale, 0, vp, true);

      /* Simulate HOME button press -> PROCUI_STATUS_RELEASE_FOREGROUND (ProcUIInForeground is still TRUE)
       * sim_whb_gfx_proc_released at priority 100 asserts NO world_scale MEM1 blocks remain! */
      dispatch_procui(PROCUI_CALLBACK_RELEASE, descending);
      G.procui_foreground = false;
      assert(!G.whb_gfx_has_foreground);
      assert(scale->mem1_allocated_mask == 0);
      assert(scale->mem1_active_mask == 0);
      assert(strstr(G.log_buf, "Horizon GX2 MEM1 release: reason=procui_release result=retired_and_freed") != NULL);

      /* Simulate closing HOME menu -> PROCUI_CALLBACK_ACQUIRE -> epoch 2 re-allocation */
      G.procui_foreground = true;
      dispatch_procui(PROCUI_CALLBACK_ACQUIRE, descending);
      assert(G.whb_gfx_has_foreground);

      horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);
      assert(scale->mem1_active_mask == HORIZON_MEM1_ALL_CBDB);
      assert(scale->mem1_epoch == 2);

      horizon_gx2_world_scale_destroy(scale);
   }
}

/* 7. Unretired GPU hang safety: never free in-flight MEM1 target memory */
static void test_unretired_gpu_pins_instead_of_freeing_inflight(void)
{
   reset_sim();
   uint32_t surface_bytes = 0;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);
   assert(scale->mem1_active_mask == HORIZON_MEM1_ALL_CBDB);

   G.advance_retired_on_draw_done = false;
   G.submitted_ts = 500;
   G.retired_ts = 450; /* GPU has NOT retired submitted commands! */
   uint32_t frees_before = G.exp_free_calls;

   horizon_gx2_world_scale_destroy(scale);
   assert(G.exp_free_calls == frees_before);
   assert(strstr(G.log_buf, "result=unretired_pinned") != NULL);
   assert(strstr(G.log_buf, "slots=0xf") != NULL);
}

/* 8. Post-ProcUIShutdown destroy path (WHBProcStopRunning -> ProcUIShutdown before WHBGfxShutdown) */
static void test_post_procui_shutdown_destroy_path(void)
{
   reset_sim();
   const uint32_t baseline_free = MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header);
   uint32_t surface_bytes = 0;
   HorizonGx2WorldScale *scale = horizon_gx2_world_scale_create(DIMS_75, &surface_bytes);
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_ALL_CBDB);
   assert(scale->mem1_active_mask == HORIZON_MEM1_ALL_CBDB);

   /* WHBProcIsRunning() calls ProcUIShutdown() when sRunning==0 while still in foreground! */
   G.procui_running = false;
   G.forbid_procui_in_foreground_call = true;

   horizon_gx2_world_scale_destroy(scale);
   assert(strstr(G.log_buf, "Horizon GX2 MEM1 release: reason=destroy result=retired_and_freed") != NULL);
   assert(MEMGetTotalFreeSizeForExpHeap(&G.gfx_exp_heap->header) == baseline_free);

   /* And now WHBGfxShutdown() runs GfxProcCallbackReleased with zero leaked foreign blocks! */
   sim_whb_gfx_proc_released(NULL);
   assert(!G.whb_gfx_has_foreground);
}

int main(void)
{
   test_physical_cafe_os_nested_exph_all_modes();
   test_parent_frmh_contain_fallback();
   test_strict_ownership_rejections();
   test_all_cbdb_atomic_rollback_on_partial_fit();
   test_begin_end_attachment_and_composite_bindings();
   test_procui_release_orders_before_whb_both_priority_directions();
   test_unretired_gpu_pins_instead_of_freeing_inflight();
   test_post_procui_shutdown_destroy_path();
   free(G.mem1_backing);
   printf("gx2-mem1-probe C host suite: 8/8 test groups passed.\n");
   return 0;
}
