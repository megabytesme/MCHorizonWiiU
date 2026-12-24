#include "world_scale.h"
#include "gx2_profile.h"

#include <coreinit/debug.h>
#include <coreinit/memdefaultheap.h>
#include <coreinit/memexpheap.h>
#include <coreinit/memfrmheap.h>
#include <coreinit/memheap.h>
#include <coreinit/memlist.h>
#include <coreinit/thread.h>
#include <gx2/clear.h>
#include <gx2/display.h>
#include <gx2/draw.h>
#include <gx2/event.h>
#include <gx2/mem.h>
#include <gx2/registers.h>
#include <gx2/sampler.h>
#include <gx2/state.h>
#include <gx2/surface.h>
#include <gx2/texture.h>
#include <gx2/utils.h>
#include <gx2r/buffer.h>
#include <gx2r/draw.h>
#include <gx2r/surface.h>
#include <proc_ui/procui.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <whb/gfx.h>

extern const uint8_t _binary_world_scale_gsh_start[];

typedef struct {
   GX2ColorBuffer color;
   GX2DepthBuffer depth;
   GX2Texture texture;
} WorldTarget;

typedef struct {
   float position[2];
   float uv[2];
} CompositeVertex;

enum {
   SURFACE_BUDGET = 24 * 1024 * 1024,
   HEAP_RESERVE = 32 * 1024 * 1024,
   MEM1_ARENA_MAX_SPAN = 32 * 1024 * 1024,
   MEM1_SURFACE_BUDGET = 5 * 1024 * 1024,
   MEM1_MIN_RESERVE = 1536 * 1024,
   MEM1_MAX_CHILD_HEAPS = 8,
};

enum {
   MEM1_SLOT_TV_DEPTH = 0,
   MEM1_SLOT_TV_COLOR = 1,
   MEM1_SLOT_DRC_DEPTH = 2,
   MEM1_SLOT_DRC_COLOR = 3,
   MEM1_SLOT_COUNT = 4,
};

typedef struct {
   MEMHeapHandle base;
   MEMHeapHandle owner;
   MEMHeapHandle owner_parent;
   MEMHeapHandle contain;
   uint32_t base_tag;
   uint32_t owner_tag;
   uint32_t contain_tag;
   int base_arena;
   int owner_arena;
   uint32_t owner_flags;
   uint32_t frm_state_tag;
   const char *reason;
   bool valid;
} Mem1HeapProof;

struct HorizonGx2WorldScale {
   WorldTarget outputs[2];
   WHBGfxShaderGroup shader;
   GX2RBuffer geometry;
   GX2Sampler sampler;
   uint32_t texture_slot;
   GX2ColorBuffer mem1_color[2];
   GX2DepthBuffer mem1_depth[2];
   GX2Texture mem1_texture[2];
   void *mem1_slots[MEM1_SLOT_COUNT];
   GX2Surface mem1_layouts[MEM1_SLOT_COUNT];
   MEMHeapHandle mem1_owner;
   MEMHeapHandle mem1_contain;
   uint32_t mem1_allocated_mask;
   uint32_t mem1_active_mask;
   uint32_t mem1_epoch;
   uint32_t mem1_attempt_epoch;
   uint32_t mem1_attempt_mask;
   bool bound_mem1_color[2];
   bool used_mem1_on_gpu;
};

/* WHB creates sGfxHeapMEM1 with flags=0 (non-thread-safe). All access is
 * strictly serialized on the single GX2 render thread while in foreground. */
static OSThread *render_thread;
static HorizonGx2WorldScale *active_mem1_owner;
static uint32_t foreground_epoch = 1;
static uint32_t released_at_epoch;
static bool procui_callbacks_registered;

static bool on_render_thread(void)
{
   OSThread *self = OSGetCurrentThread();
   return self && self == render_thread;
}

static bool whb_display_surfaces(const GX2Surface *out[4])
{
   GX2ColorBuffer *tv_color = WHBGfxGetTVColourBuffer();
   GX2DepthBuffer *tv_depth = WHBGfxGetTVDepthBuffer();
   GX2ColorBuffer *drc_color = WHBGfxGetDRCColourBuffer();
   GX2DepthBuffer *drc_depth = WHBGfxGetDRCDepthBuffer();
   if (!tv_color || !tv_depth || !drc_color || !drc_depth) return false;
   out[0] = &tv_color->surface;
   out[1] = &tv_depth->surface;
   out[2] = &drc_color->surface;
   out[3] = &drc_depth->surface;
   for (uint32_t i = 0; i < 4; ++i) {
      if (!out[i]->image || !out[i]->imageSize) return false;
      for (uint32_t j = 0; j < i; ++j) {
         if (out[i]->image == out[j]->image) return false;
      }
   }
   return true;
}

static bool whb_display_images_present(void)
{
   const GX2Surface *display[4];
   return whb_display_surfaces(display);
}

static bool mem1_binding_valid(const HorizonGx2WorldScale *scale)
{
   return scale->mem1_epoch &&
          scale->mem1_epoch == foreground_epoch &&
          released_at_epoch != foreground_epoch &&
          on_render_thread() &&
          ProcUIIsRunning() &&
          ProcUIInForeground() &&
          whb_display_images_present();
}

static bool range_contains_surface(uintptr_t start, uintptr_t end, const GX2Surface *surface)
{
   const uintptr_t img = (uintptr_t)surface->image;
   return surface->imageSize > 0 && img >= start && surface->imageSize <= end - img;
}

/* If MEMFindContainHeap returns the parent MEM1 frame heap instead of its
 * nested child expanded heap, walk base_mem1->list with strict bounds checks
 * to locate the unique child EXPH containing all four WHB display surfaces. */
static MEMHeapHandle find_unique_child_exph(MEMHeapHandle base, uintptr_t base_start,
                                            uintptr_t base_end,
                                            const GX2Surface *const display[4])
{
   const MEMMemoryList *list = &base->list;
   if (list->offsetToMemoryLink != offsetof(MEMHeapHeader, link) ||
       list->count == 0 || list->count > MEM1_MAX_CHILD_HEAPS)
      return NULL;

   MEMHeapHandle match = NULL;
   void *obj = list->head;
   for (uint32_t step = 0; step < list->count; ++step) {
      const uintptr_t addr = (uintptr_t)obj;
      if (!obj || addr < base_start || addr > base_end - sizeof(MEMExpHeap))
         return NULL;
      MEMHeapHandle child = (MEMHeapHandle)obj;
      if (child->tag == MEM_EXPANDED_HEAP_TAG) {
         const uintptr_t c_start = (uintptr_t)child->dataStart;
         const uintptr_t c_end = (uintptr_t)child->dataEnd;
         if (c_start >= addr + sizeof(MEMExpHeap) && c_end > c_start && c_end <= base_end) {
            bool all_inside = true;
            for (uint32_t i = 0; i < 4; ++i) {
               if (!range_contains_surface(c_start, c_end, display[i])) {
                  all_inside = false;
                  break;
               }
            }
            if (all_inside) {
               if (match) return NULL;
               match = child;
            }
         }
      }
      obj = child->link.next;
   }
   if (obj != NULL) return NULL;
   return match;
}

/* Verify Cafe OS MEM1 ownership without relying on MEMGetArena(child_heap),
 * which on real Cafe OS coreinit.rpl only identifies handles registered in
 * sBaseHeaps[] (returning non-MEM1 for WHB's nested sGfxHeapMEM1 EXPH). */
static bool verify_whb_mem1_heap(Mem1HeapProof *out, bool allow_post_procui_shutdown)
{
   *out = (Mem1HeapProof){
      .base_arena = -1,
      .owner_arena = -1,
      .reason = "unverified",
   };
   if (!on_render_thread()) {
      out->reason = "wrong_thread";
      return false;
   }
   if (ProcUIIsRunning()) {
      if (!ProcUIInForeground()) {
         out->reason = "not_foreground";
         return false;
      }
   } else if (!allow_post_procui_shutdown) {
      out->reason = "procui_not_running";
      return false;
   }
   const GX2Surface *display[4];
   if (!whb_display_surfaces(display)) {
      out->reason = "null_display_surface";
      return false;
   }

   MEMHeapHandle base = MEMGetBaseHeapHandle(MEM_BASE_HEAP_MEM1);
   out->base = base;
   if (!base) {
      out->reason = "null_base_mem1";
      return false;
   }
   out->base_tag = (uint32_t)base->tag;
   out->base_arena = (int)MEMGetArena(base);
   if (base->tag != MEM_FRAME_HEAP_TAG) {
      out->reason = "base_not_frmh";
      return false;
   }
   const uintptr_t base_start = (uintptr_t)base->dataStart;
   const uintptr_t base_end = (uintptr_t)base->dataEnd;
   if (!base_start || base_end <= base_start ||
       (base_end - base_start) > MEM1_ARENA_MAX_SPAN) {
      out->reason = "invalid_base_range";
      return false;
   }

   const MEMFrmHeap *frm = (const MEMFrmHeap *)base;
   const uintptr_t state_addr = (uintptr_t)frm->previousState;
   if (state_addr >= base_start && state_addr <= base_end - sizeof(MEMFrmHeapState))
      out->frm_state_tag = frm->previousState->tag;

   MEMHeapHandle contain0 = NULL;
   for (uint32_t i = 0; i < 4; ++i) {
      if (!range_contains_surface(base_start, base_end, display[i])) {
         out->reason = "display_outside_base_mem1";
         return false;
      }
      MEMHeapHandle c = MEMFindContainHeap(display[i]->image);
      if (i == 0) {
         contain0 = c;
         out->contain = c;
         out->contain_tag = c ? (uint32_t)c->tag : 0;
      }
      if (!c || c != contain0) {
         out->reason = "display_contain_mismatch";
         return false;
      }
   }

   MEMHeapHandle owner = NULL;
   if (contain0->tag == MEM_EXPANDED_HEAP_TAG) {
      owner = contain0;
   } else if (contain0 == base) {
      owner = find_unique_child_exph(base, base_start, base_end, display);
      if (!owner) {
         out->reason = "child_exph_not_unique";
         return false;
      }
   } else {
      out->reason = "contain_not_exph";
      return false;
   }

   out->owner = owner;
   out->owner_parent = MEMFindParentHeap(owner);
   out->owner_tag = (uint32_t)owner->tag;
   out->owner_arena = (int)MEMGetArena(owner);
   out->owner_flags = owner->flags;
   if (owner->tag != MEM_EXPANDED_HEAP_TAG) {
      out->reason = "owner_not_exph";
      return false;
   }
   if (out->owner_parent && out->owner_parent != base) {
      out->reason = "parent_not_base_mem1";
      return false;
   }

   const uintptr_t owner_hdr = (uintptr_t)owner;
   const uintptr_t owner_start = (uintptr_t)owner->dataStart;
   const uintptr_t owner_end = (uintptr_t)owner->dataEnd;
   if (owner_hdr < base_start ||
       owner_hdr > base_end - sizeof(MEMExpHeap) ||
       owner_start < owner_hdr + sizeof(MEMExpHeap) ||
       owner_end <= owner_start ||
       owner_end > base_end) {
      out->reason = "owner_outside_base_mem1";
      return false;
   }

   for (uint32_t i = 0; i < 4; ++i) {
      if (!range_contains_surface(owner_start, owner_end, display[i])) {
         out->reason = "display_outside_owner_exph";
         return false;
      }
   }

   out->reason = "ok";
   out->valid = true;
   return true;
}

static uint32_t slot_mode_bit(uint32_t slot)
{
   switch (slot) {
      case MEM1_SLOT_TV_DEPTH: return HORIZON_MEM1_TV_DEPTH;
      case MEM1_SLOT_TV_COLOR: return HORIZON_MEM1_TV_COLOR;
      case MEM1_SLOT_DRC_DEPTH: return HORIZON_MEM1_DRC_DEPTH;
      case MEM1_SLOT_DRC_COLOR: return HORIZON_MEM1_DRC_COLOR;
      default: return 0;
   }
}

static const char *slot_name(uint32_t slot)
{
   switch (slot) {
      case MEM1_SLOT_TV_DEPTH: return "tv_depth";
      case MEM1_SLOT_TV_COLOR: return "tv_color";
      case MEM1_SLOT_DRC_DEPTH: return "drc_depth";
      case MEM1_SLOT_DRC_COLOR: return "drc_color";
      default: return "unknown";
   }
}

static void restore_whb_attachments_before_free(void)
{
   GX2ContextState *drc_ctx = WHBGfxGetDRCContextState();
   GX2ColorBuffer *drc_cb = WHBGfxGetDRCColourBuffer();
   GX2DepthBuffer *drc_db = WHBGfxGetDRCDepthBuffer();
   if (drc_ctx && drc_cb && drc_db && drc_cb->surface.image && drc_db->surface.image) {
      GX2SetContextState(drc_ctx);
      GX2SetColorBuffer(drc_cb, GX2_RENDER_TARGET_0);
      GX2SetDepthBuffer(drc_db);
   }
   GX2ContextState *tv_ctx = WHBGfxGetTVContextState();
   GX2ColorBuffer *tv_cb = WHBGfxGetTVColourBuffer();
   GX2DepthBuffer *tv_db = WHBGfxGetTVDepthBuffer();
   if (tv_ctx && tv_cb && tv_db && tv_cb->surface.image && tv_db->surface.image) {
      GX2SetContextState(tv_ctx);
      GX2SetColorBuffer(tv_cb, GX2_RENDER_TARGET_0);
      GX2SetDepthBuffer(tv_db);
   }
}

static bool retire_gpu_for_mem1_free(const HorizonGx2WorldScale *scale,
                                     bool *out_draw_done,
                                     OSTime *out_submitted,
                                     OSTime *out_retired)
{
   if (scale->used_mem1_on_gpu) restore_whb_attachments_before_free();
   GX2Flush();
   const OSTime queued = GX2GetLastSubmittedTimeStamp();
   const bool done = GX2DrawDone() != FALSE;
   const OSTime submitted = GX2GetLastSubmittedTimeStamp();
   const OSTime retired = GX2GetRetiredTimeStamp();
   *out_draw_done = done;
   *out_submitted = submitted;
   *out_retired = retired;
   return done && submitted >= 0 && submitted >= queued && retired >= submitted;
}

static void clear_scale_mem1_state(HorizonGx2WorldScale *scale)
{
   memset(scale->mem1_slots, 0, sizeof(scale->mem1_slots));
   memset(scale->mem1_layouts, 0, sizeof(scale->mem1_layouts));
   memset(scale->mem1_color, 0, sizeof(scale->mem1_color));
   memset(scale->mem1_depth, 0, sizeof(scale->mem1_depth));
   memset(scale->mem1_texture, 0, sizeof(scale->mem1_texture));
   scale->mem1_owner = NULL;
   scale->mem1_contain = NULL;
   scale->mem1_allocated_mask = 0;
   scale->mem1_active_mask = 0;
   scale->mem1_epoch = 0;
   scale->bound_mem1_color[0] = false;
   scale->bound_mem1_color[1] = false;
   scale->used_mem1_on_gpu = false;
   if (active_mem1_owner == scale) active_mem1_owner = NULL;
}

static void release_scale_mem1(HorizonGx2WorldScale *scale, const char *reason)
{
   if (!scale) return;
   if (!scale->mem1_allocated_mask) {
      clear_scale_mem1_state(scale);
      return;
   }

   const uint32_t epoch = scale->mem1_epoch ? scale->mem1_epoch : foreground_epoch;
   const bool allow_post_procui = (strcmp(reason, "destroy") == 0) && (released_at_epoch != epoch);
   Mem1HeapProof proof;
   if (!verify_whb_mem1_heap(&proof, allow_post_procui) ||
       proof.owner != scale->mem1_owner ||
       proof.contain != scale->mem1_contain) {
      const uint32_t prior_slots = scale->mem1_allocated_mask;
      clear_scale_mem1_state(scale);
      OSReport("Horizon GX2 MEM1 release: reason=%s result=arena_unavailable(%s) foreground=%u "
               "draw_done=0 submitted=0 retired=0 slots=0x%x bytes=0 mem1_free_after=0\n",
               reason, proof.reason, (unsigned)epoch, (unsigned)prior_slots);
      return;
   }

   bool draw_done = false;
   OSTime submitted = 0, retired = 0;
   if (!retire_gpu_for_mem1_free(scale, &draw_done, &submitted, &retired)) {
      /* Never return in-flight GPU target memory to the expanded heap. */
      const uint32_t pinned_slots = scale->mem1_allocated_mask;
      clear_scale_mem1_state(scale);
      OSReport("Horizon GX2 MEM1 release: reason=%s result=unretired_pinned foreground=%u "
               "draw_done=%u submitted=%lld retired=%lld slots=0x%x bytes=0 mem1_free_after=%u\n",
               reason, (unsigned)epoch, (unsigned)draw_done, (long long)submitted, (long long)retired,
               (unsigned)pinned_slots, (unsigned)MEMGetTotalFreeSizeForExpHeap(proof.owner));
      return;
   }

   const uintptr_t owner_start = (uintptr_t)proof.owner->dataStart;
   const uintptr_t owner_end = (uintptr_t)proof.owner->dataEnd;
   uint32_t freed_mode_mask = 0;
   uint32_t freed_bytes = 0;
   for (int s = MEM1_SLOT_COUNT - 1; s >= 0; --s) {
      const uint32_t bit = 1u << (uint32_t)s;
      void *ptr = scale->mem1_slots[s];
      if (!(scale->mem1_allocated_mask & bit) || !ptr) continue;
      const uint32_t size = scale->mem1_layouts[s].imageSize;
      const uintptr_t addr = (uintptr_t)ptr;
      if (size > 0 && addr >= owner_start && size <= owner_end - addr &&
          MEMFindContainHeap(ptr) == scale->mem1_contain &&
          MEMGetSizeForMBlockExpHeap(ptr) >= size) {
         MEMFreeToExpHeap(proof.owner, ptr);
         freed_mode_mask |= slot_mode_bit((uint32_t)s);
         freed_bytes += size;
      }
   }
   const uint32_t free_after = MEMGetTotalFreeSizeForExpHeap(proof.owner);
   clear_scale_mem1_state(scale);
   OSReport("Horizon GX2 MEM1 release: reason=%s result=retired_and_freed foreground=%u "
            "draw_done=%u submitted=%lld retired=%lld slots=0x%x bytes=%u mem1_free_after=%u\n",
            reason, (unsigned)epoch, (unsigned)draw_done, (long long)submitted, (long long)retired,
            (unsigned)freed_mode_mask, (unsigned)freed_bytes, (unsigned)free_after);
}

void horizon_gx2_world_scale_foreground_released(void)
{
   if (active_mem1_owner && on_render_thread())
      release_scale_mem1(active_mem1_owner, "procui_release");
   if (released_at_epoch != foreground_epoch) {
      if (foreground_epoch != UINT32_MAX) ++foreground_epoch;
      released_at_epoch = foreground_epoch;
   }
}

/* Register release callbacks on both sides of WHBGfx's priority-100 callback
 * so whichever priority direction proc_ui executes first runs while WHB's
 * sGfxHeapMEM1 and display buffers are still live. */
static uint32_t mem1_procui_release_hi(void *context)
{
   (void)context;
   horizon_gx2_world_scale_foreground_released();
   return 0;
}

static uint32_t mem1_procui_release_lo(void *context)
{
   (void)context;
   horizon_gx2_world_scale_foreground_released();
   return 0;
}

static uint32_t mem1_procui_acquired(void *context)
{
   (void)context;
   released_at_epoch = 0;
   return 0;
}

static void ensure_procui_callbacks_registered(void)
{
   if (procui_callbacks_registered || !ProcUIIsRunning()) return;
   procui_callbacks_registered = true;
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, mem1_procui_release_hi, NULL, 150);
   ProcUIRegisterCallback(PROCUI_CALLBACK_RELEASE, mem1_procui_release_lo, NULL, 50);
   ProcUIRegisterCallback(PROCUI_CALLBACK_ACQUIRE, mem1_procui_acquired, NULL, 50);
}

static const GX2RResourceFlags color_flags = GX2R_RESOURCE_BIND_COLOR_BUFFER |
   GX2R_RESOURCE_BIND_TEXTURE | GX2R_RESOURCE_USAGE_GPU_WRITE |
   GX2R_RESOURCE_USAGE_GPU_READ | GX2R_RESOURCE_USAGE_FORCE_MEM2;
static const GX2RResourceFlags depth_flags = GX2R_RESOURCE_BIND_DEPTH_BUFFER |
   GX2R_RESOURCE_USAGE_GPU_WRITE | GX2R_RESOURCE_USAGE_FORCE_MEM2;

static GX2Surface world_surface(uint32_t width, uint32_t height, GX2SurfaceFormat format)
{
   return (GX2Surface){
      .dim = GX2_SURFACE_DIM_TEXTURE_2D,
      .width = width,
      .height = height,
      .depth = 1,
      .mipLevels = 1,
      .format = format,
      .aa = GX2_AA_MODE1X,
      .tileMode = GX2_TILE_MODE_DEFAULT,
   };
}

static bool preflight_targets(WorldTarget targets[2], const uint32_t dimensions[4])
{
   GX2Surface *surfaces[] = {&targets[0].color.surface, &targets[0].depth.surface,
                            &targets[1].color.surface, &targets[1].depth.surface};
   uint64_t bytes = 0;
   for (uint32_t i = 0; i < 2; ++i) {
      const uint32_t width = dimensions[i * 2], height = dimensions[i * 2 + 1];
      if (!width || !height || width > 1920 || height > 1080) return false;
      targets[i].color.surface = world_surface(width, height, GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8);
      targets[i].color.surface.use = GX2_SURFACE_USE_COLOR_BUFFER | GX2_SURFACE_USE_TEXTURE;
      targets[i].depth.surface = world_surface(width, height, GX2_SURFACE_FORMAT_FLOAT_R32);
      targets[i].depth.surface.use = GX2_SURFACE_USE_DEPTH_BUFFER;
   }
   for (uint32_t i = 0; i < 4; ++i) {
      GX2Surface *surface = surfaces[i];
      GX2CalcSurfaceSizeAndAlignment(surface);
      if (!surface->imageSize || !surface->alignment || surface->alignment > INT32_MAX)
         return false;
      bytes += (uint64_t)surface->imageSize + surface->alignment;
   }
   if (bytes > SURFACE_BUDGET) return false;

   // WHB's forced MEM2 surfaces use the aligned default allocator. A small
   // allocation finds the serving heap, which need not be MEM2's base heap.
   void *probe = MEMAllocFromDefaultHeapEx(64, 64);
   if (!probe) return false;
   MEMHeapHandle heap = MEMFindContainHeap(probe);
   MEMFreeToDefaultHeap(probe);
   if (heap && heap->tag == MEM_EXPANDED_HEAP_TAG && (heap->flags & MEM_HEAP_FLAG_USE_LOCK)) {
      const uint32_t free_bytes = MEMGetTotalFreeSizeForExpHeap(heap);
      // Cemu 2.6 and WUT's sbrk-drained base MEM2 heap can report zero here.
      // The size cap and the allocation results remain in effect in that case.
      if (free_bytes) {
         if (free_bytes < bytes + HEAP_RESERVE) return false;
         for (uint32_t i = 0; i < 4; ++i) {
            GX2Surface *surface = surfaces[i];
            uint32_t largest = MEMGetAllocatableSizeForExpHeapEx(heap, (int32_t)surface->alignment);
            if (largest < surface->imageSize) return false;
         }
      }
   }
   return true;
}

static bool world_memory_profile_enabled(void)
{
   static bool checked, enabled;
   if (!checked) {
      extern const char *horizon_wiiu_app_root(void);
      char marker_path[320];
      snprintf(marker_path, sizeof(marker_path), "%s/gx2-mem1-profile.enable", horizon_wiiu_app_root());
      FILE *marker = fopen(marker_path, "rb");
      checked = true;
      if (marker) {
         enabled = true;
         fclose(marker);
      }
   }
   return enabled;
}

static uint32_t heap_span(MEMHeapHandle heap)
{
   if (!heap) return 0;
   const uintptr_t begin = (uintptr_t)heap->dataStart, end = (uintptr_t)heap->dataEnd;
   return end >= begin && end - begin <= UINT32_MAX ? (uint32_t)(end - begin) : 0;
}

static void log_mem1_heap_proof(const Mem1HeapProof *proof, uint32_t align)
{
   const uint32_t free_bytes = proof->valid ? MEMGetTotalFreeSizeForExpHeap(proof->owner) : 0;
   const int32_t query_align = align > 0 && align <= INT32_MAX ? (int32_t)align : 2048;
   const uint32_t largest = proof->valid
      ? MEMGetAllocatableSizeForExpHeapEx(proof->owner, query_align)
      : 0;
   OSReport("Horizon GX2 MEM1 heap: verified=%u reason=%s base=%p base_tag=0x%08x base_arena=%d "
            "base_range=%p..%p frm_state=0x%08x owner=%p owner_parent=%p owner_tag=0x%08x owner_arena=%d "
            "owner_flags=0x%x owner_range=%p..%p contain=%p contain_tag=0x%08x "
            "free=%u largest_aligned=%u align=%d\n",
            (unsigned)proof->valid, proof->reason,
            (const void *)proof->base, (unsigned)proof->base_tag, proof->base_arena,
            proof->base ? (const void *)proof->base->dataStart : NULL,
            proof->base ? (const void *)proof->base->dataEnd : NULL,
            (unsigned)proof->frm_state_tag,
            (const void *)proof->owner, (const void *)proof->owner_parent,
            (unsigned)proof->owner_tag, proof->owner_arena,
            (unsigned)proof->owner_flags,
            proof->owner ? (const void *)proof->owner->dataStart : NULL,
            proof->owner ? (const void *)proof->owner->dataEnd : NULL,
            (const void *)proof->contain, (unsigned)proof->contain_tag,
            (unsigned)free_bytes, (unsigned)largest, (int)query_align);
}

/* WHB 1.9.2 selects one of these fixed scan modes for its color buffer. */
static GX2TVRenderMode whb_tv_scan_mode(const GX2Surface *tv)
{
   if (tv->width == 1920 && tv->height == 1080) return GX2_TV_RENDER_MODE_WIDE_1080P;
   if (tv->width == 1280 && tv->height == 720) return GX2_TV_RENDER_MODE_WIDE_720P;
   if (tv->width == 854 && tv->height == 480) return GX2_TV_RENDER_MODE_WIDE_480P;
   if (tv->width == 640 && tv->height == 480) return GX2_TV_RENDER_MODE_STANDARD_480P;
   return GX2_TV_RENDER_MODE_DISABLED;
}

static void report_world_memory(const WorldTarget targets[2])
{
   if (!world_memory_profile_enabled() || !ProcUIIsRunning() || !ProcUIInForeground()) return;
   const GX2Surface *display[4];
   if (!whb_display_surfaces(display)) return;

   Mem1HeapProof proof;
   const bool ok = verify_whb_mem1_heap(&proof, false);
   log_mem1_heap_proof(&proof, targets[0].depth.surface.alignment);
   MEMHeapHandle mem1 = ok ? proof.owner : NULL;
   OSReport("Horizon GX2 MEM1: verified=%u span=%u free=%u whb_tv_color=%u whb_tv_depth=%u whb_drc_color=%u whb_drc_depth=%u\n",
            (unsigned)ok, (unsigned)(mem1 ? heap_span(mem1) : 0),
            (unsigned)(mem1 ? MEMGetTotalFreeSizeForExpHeap(mem1) : 0),
            (unsigned)display[0]->imageSize, (unsigned)display[1]->imageSize,
            (unsigned)display[2]->imageSize, (unsigned)display[3]->imageSize);

   const uint32_t scan_align = GX2_SCAN_BUFFER_ALIGNMENT;
   MEMHeapHandle foreground = MEMGetBaseHeapHandle(MEM_BASE_HEAP_FG);
   if (foreground && foreground->tag != MEM_FRAME_HEAP_TAG) foreground = NULL;
   uint32_t tv_scan = 0, drc_scan = 0, ignored = 0;
   const GX2TVRenderMode tv_mode = whb_tv_scan_mode(display[0]);
   if (tv_mode != GX2_TV_RENDER_MODE_DISABLED)
      GX2CalcTVSize(tv_mode, display[0]->format, GX2_BUFFERING_MODE_DOUBLE, &tv_scan, &ignored);
   const GX2DrcRenderMode drc_mode = GX2GetSystemDRCMode();
   if (display[2]->width == 854 && display[2]->height == 480 &&
       (drc_mode == GX2_DRC_RENDER_MODE_SINGLE || drc_mode == GX2_DRC_RENDER_MODE_DOUBLE))
      GX2CalcDRCSize(drc_mode, display[2]->format, GX2_BUFFERING_MODE_DOUBLE, &drc_scan, &ignored);
   OSReport("Horizon GX2 foreground: base_known=%u base_span=%u base_unclaimed_aligned=%u scan_align=%u tv_scan_bytes=%u drc_scan_bytes=%u\n",
            (unsigned)(foreground != NULL), (unsigned)(foreground ? heap_span(foreground) : 0),
            (unsigned)(foreground ? MEMGetAllocatableSizeForFrmHeapEx(foreground, (int32_t)scan_align) : 0),
            (unsigned)scan_align, (unsigned)tv_scan, (unsigned)drc_scan);

   const GX2Surface *world[] = {&targets[0].color.surface, &targets[0].depth.surface,
                               &targets[1].color.surface, &targets[1].depth.surface};
   for (uint32_t i = 0; i < 4; ++i) {
      const GX2Surface *surface = world[i];
      MEMHeapHandle heap = MEMFindContainHeap(surface->image);
      OSReport("Horizon GX2 world surface: target=%u depth=%u size=%ux%u pitch=%u aa=%u tile=%u bytes=%u align=%u arena=%d mem1_largest_aligned=%u\n",
               (unsigned)(i / 2), (unsigned)(i % 2), (unsigned)surface->width, (unsigned)surface->height,
               (unsigned)surface->pitch, (unsigned)surface->aa, (unsigned)surface->tileMode,
               (unsigned)surface->imageSize, (unsigned)surface->alignment,
               heap ? (int)MEMGetArena(heap) : -1,
               (unsigned)(mem1 ? MEMGetAllocatableSizeForExpHeapEx(mem1, (int32_t)surface->alignment) : 0));
   }
}

static bool create_target(WorldTarget *target)
{
   if (!GX2RCreateSurface(&target->color.surface, color_flags)) return false;
   target->color.viewNumSlices = 1;
   GX2InitColorBufferRegs(&target->color);

   if (!GX2RCreateSurface(&target->depth.surface, depth_flags)) return false;
   target->depth.viewNumSlices = 1;
   target->depth.depthClear = 1.0f;
   GX2InitDepthBufferRegs(&target->depth);

   // The sampled image is the color surface itself. Only the color view owns it.
   target->texture.surface = target->color.surface;
   target->texture.viewNumMips = 1;
   target->texture.viewNumSlices = 1;
   target->texture.compMap = GX2_COMP_MAP(GX2_SQ_SEL_R, GX2_SQ_SEL_G, GX2_SQ_SEL_B, GX2_SQ_SEL_A);
   GX2InitTextureRegs(&target->texture);
   return true;
}

static bool same_surface_layout(const GX2Surface *a, const GX2Surface *b)
{
   return a->width == b->width && a->height == b->height && a->format == b->format &&
          a->imageSize == b->imageSize && a->alignment == b->alignment &&
          a->pitch == b->pitch && a->swizzle == b->swizzle && a->tileMode == b->tileMode &&
          memcmp(a->mipLevelOffset, b->mipLevelOffset, sizeof(a->mipLevelOffset)) == 0;
}

static bool validate_mem1_surface(const GX2Surface *image, GX2SurfaceFormat expected_format)
{
   return image->dim == GX2_SURFACE_DIM_TEXTURE_2D && image->format == expected_format &&
          image->aa == GX2_AA_MODE1X && image->depth == 1 && image->mipLevels == 1 &&
          !image->mipmapSize && !image->mipmaps &&
          image->imageSize > 0 && image->imageSize <= MEM1_SURFACE_BUDGET &&
          image->alignment > 0 && image->alignment <= INT32_MAX &&
          (image->alignment & (image->alignment - 1)) == 0;
}

static bool acquire_mem1_slot(HorizonGx2WorldScale *scale, const Mem1HeapProof *proof,
                              uint32_t slot, GX2Surface *image, uint64_t *budget_bytes,
                              bool *out_reused, const char **out_reason)
{
   const uint32_t bit = 1u << slot;
   const uintptr_t owner_start = (uintptr_t)proof->owner->dataStart;
   const uintptr_t owner_end = (uintptr_t)proof->owner->dataEnd;

   if ((scale->mem1_allocated_mask & bit) != 0) {
      void *existing = scale->mem1_slots[slot];
      if (!existing ||
          scale->mem1_owner != proof->owner ||
          scale->mem1_contain != proof->contain ||
          !same_surface_layout(&scale->mem1_layouts[slot], image) ||
          (uintptr_t)existing < owner_start ||
          image->imageSize > owner_end - (uintptr_t)existing ||
          MEMFindContainHeap(existing) != proof->contain ||
          MEMGetSizeForMBlockExpHeap(existing) < image->imageSize) {
         *out_reason = "lease_mismatch";
         return false;
      }
      image->image = existing;
      *out_reused = true;
      return true;
   }

   if (*budget_bytes + (uint64_t)image->imageSize + image->alignment > SURFACE_BUDGET) {
      *out_reason = "surface_budget";
      return false;
   }
   if (MEMGetTotalFreeSizeForExpHeap(proof->owner) < image->imageSize + MEM1_MIN_RESERVE ||
       MEMGetAllocatableSizeForExpHeapEx(proof->owner, (int32_t)image->alignment) < image->imageSize) {
      *out_reason = "capacity_or_reserve";
      return false;
   }
   void *ptr = MEMAllocFromExpHeapEx(proof->owner, image->imageSize, (int32_t)image->alignment);
   if (!ptr) {
      *out_reason = "alloc_failed";
      return false;
   }
   const uintptr_t addr = (uintptr_t)ptr;
   if ((addr & (image->alignment - 1)) != 0 ||
       addr < owner_start ||
       image->imageSize > owner_end - addr ||
       MEMFindContainHeap(ptr) != proof->contain ||
       MEMGetSizeForMBlockExpHeap(ptr) < image->imageSize) {
      MEMFreeToExpHeap(proof->owner, ptr);
      *out_reason = "alloc_identity";
      return false;
   }
   if (MEMGetTotalFreeSizeForExpHeap(proof->owner) < MEM1_MIN_RESERVE) {
      MEMFreeToExpHeap(proof->owner, ptr);
      *out_reason = "reserve_after_alloc";
      return false;
   }

   image->image = ptr;
   *out_reused = false;
   *budget_bytes += (uint64_t)image->imageSize + image->alignment;
   return true;
}

static uint32_t try_mem1_target(HorizonGx2WorldScale *scale, const Mem1HeapProof *proof,
                                uint32_t target, uint32_t target_mask, uint64_t *budget_bytes,
                                uint32_t *max_align, const char **out_reason)
{
   const uint32_t depth_bit = target == 0 ? HORIZON_MEM1_TV_DEPTH : HORIZON_MEM1_DRC_DEPTH;
   const uint32_t color_bit = target == 0 ? HORIZON_MEM1_TV_COLOR : HORIZON_MEM1_DRC_COLOR;
   const uint32_t depth_slot = target == 0 ? MEM1_SLOT_TV_DEPTH : MEM1_SLOT_DRC_DEPTH;
   const uint32_t color_slot = target == 0 ? MEM1_SLOT_TV_COLOR : MEM1_SLOT_DRC_COLOR;
   const bool want_depth = (target_mask & depth_bit) != 0;
   const bool want_color = (target_mask & color_bit) != 0;
   if (!want_depth && !want_color) return 0;

   const GX2ColorBuffer *stock_color = &scale->outputs[target].color;
   const GX2DepthBuffer *stock_depth = &scale->outputs[target].depth;
   const GX2Texture *stock_tex = &scale->outputs[target].texture;
   /* Invariant: color and depth attachment dimensions must always match. */
   if (stock_color->surface.width != stock_depth->surface.width ||
       stock_color->surface.height != stock_depth->surface.height) {
      *out_reason = "dimension_mismatch";
      return 0;
   }

   GX2DepthBuffer cand_depth = *stock_depth;
   GX2ColorBuffer cand_color = *stock_color;
   GX2Texture cand_tex = *stock_tex;
   if (want_depth) {
      if (!validate_mem1_surface(&cand_depth.surface, GX2_SURFACE_FORMAT_FLOAT_R32) ||
          cand_depth.hiZPtr || cand_depth.hiZSize || cand_depth.viewMip ||
          cand_depth.viewFirstSlice || cand_depth.viewNumSlices != 1) {
         *out_reason = "unsupported_depth_layout";
         return 0;
      }
   }
   if (want_color) {
      if (!validate_mem1_surface(&cand_color.surface, GX2_SURFACE_FORMAT_UNORM_R8_G8_B8_A8) ||
          cand_color.aaBuffer || cand_color.aaSize || cand_color.viewMip ||
          cand_color.viewFirstSlice || cand_color.viewNumSlices != 1) {
         *out_reason = "unsupported_color_layout";
         return 0;
      }
   }

   const uint64_t saved_budget = *budget_bytes;
   bool depth_reused = false, color_reused = false;
   bool depth_acquired = false, color_acquired = false;

   if (want_depth) {
      if (!acquire_mem1_slot(scale, proof, depth_slot, &cand_depth.surface, budget_bytes,
                             &depth_reused, out_reason))
         goto rollback;
      depth_acquired = true;
      cand_depth.surface.use = GX2_SURFACE_USE_DEPTH_BUFFER;
      GX2InitDepthBufferRegs(&cand_depth);
      if (memcmp(cand_depth.regs, stock_depth->regs, sizeof(cand_depth.regs)) != 0) {
         *out_reason = "depth_register_layout";
         goto rollback;
      }
   }

   if (want_color) {
      if (!acquire_mem1_slot(scale, proof, color_slot, &cand_color.surface, budget_bytes,
                             &color_reused, out_reason))
         goto rollback;
      color_acquired = true;
      cand_color.surface.use = GX2_SURFACE_USE_COLOR_BUFFER | GX2_SURFACE_USE_TEXTURE;
      GX2InitColorBufferRegs(&cand_color);
      cand_tex.surface = cand_color.surface;
      GX2InitTextureRegs(&cand_tex);
      if (memcmp(cand_color.regs, stock_color->regs, sizeof(cand_color.regs)) != 0 ||
          memcmp(cand_tex.regs, stock_tex->regs, sizeof(cand_tex.regs)) != 0) {
         *out_reason = "color_register_layout";
         goto rollback;
      }
   }

   scale->mem1_owner = proof->owner;
   scale->mem1_contain = proof->contain;
   active_mem1_owner = scale;

   if (want_depth) {
      if (!depth_reused) {
         GX2Invalidate(GX2_INVALIDATE_MODE_CPU, cand_depth.surface.image, cand_depth.surface.imageSize);
         scale->mem1_slots[depth_slot] = cand_depth.surface.image;
         scale->mem1_layouts[depth_slot] = cand_depth.surface;
         scale->mem1_allocated_mask |= (1u << depth_slot);
      }
      scale->mem1_depth[target] = cand_depth;
      if (cand_depth.surface.alignment > *max_align) *max_align = cand_depth.surface.alignment;
   }
   if (want_color) {
      if (!color_reused) {
         GX2Invalidate(GX2_INVALIDATE_MODE_CPU, cand_color.surface.image, cand_color.surface.imageSize);
         scale->mem1_slots[color_slot] = cand_color.surface.image;
         scale->mem1_layouts[color_slot] = cand_color.surface;
         scale->mem1_allocated_mask |= (1u << color_slot);
      }
      scale->mem1_color[target] = cand_color;
      scale->mem1_texture[target] = cand_tex;
      if (cand_color.surface.alignment > *max_align) *max_align = cand_color.surface.alignment;
   }
   return target_mask;

rollback:
   if (color_acquired && !color_reused) MEMFreeToExpHeap(proof->owner, cand_color.surface.image);
   if (depth_acquired && !depth_reused) MEMFreeToExpHeap(proof->owner, cand_depth.surface.image);
   *budget_bytes = saved_budget;
   return 0;
}

static const char *mem1_mode_name(uint32_t mask)
{
   switch (mask) {
      case HORIZON_MEM1_NONE: return "mem2";
      case HORIZON_MEM1_TV_DEPTH: return "tv_depth";
      case HORIZON_MEM1_TV_COLOR: return "tv_color";
      case HORIZON_MEM1_TV_CBDB: return "tv_cbdb";
      case HORIZON_MEM1_DRC_CBDB: return "drc_cbdb";
      case HORIZON_MEM1_TV_DEPTH | HORIZON_MEM1_DRC_CBDB: return "tv_depth+drc_cbdb";
      case HORIZON_MEM1_TV_COLOR | HORIZON_MEM1_DRC_CBDB: return "tv_color+drc_cbdb";
      case HORIZON_MEM1_ALL_CBDB: return "all_cbdb";
      default: return "custom";
   }
}

static void log_mem1_surface_receipts(const HorizonGx2WorldScale *scale, uint32_t requested_mask,
                                      uint32_t active_mask)
{
   const GX2Surface *stock_surfaces[MEM1_SLOT_COUNT] = {
      &scale->outputs[0].depth.surface,
      &scale->outputs[0].color.surface,
      &scale->outputs[1].depth.surface,
      &scale->outputs[1].color.surface,
   };
   const GX2Surface *mem1_surfaces[MEM1_SLOT_COUNT] = {
      &scale->mem1_depth[0].surface,
      &scale->mem1_color[0].surface,
      &scale->mem1_depth[1].surface,
      &scale->mem1_color[1].surface,
   };
   for (uint32_t s = 0; s < MEM1_SLOT_COUNT; ++s) {
      const uint32_t mode_bit = slot_mode_bit(s);
      if (!((requested_mask | active_mask) & mode_bit)) continue;
      const bool in_mem1 = (active_mask & mode_bit) != 0;
      const GX2Surface *surf = in_mem1 ? mem1_surfaces[s] : stock_surfaces[s];
      const uint32_t mblock = in_mem1 && surf->image ? MEMGetSizeForMBlockExpHeap(surf->image) : 0;
      OSReport("Horizon GX2 MEM1 surface: slot=%s placement=%s addr=%p bytes=%u align=%u "
               "size=%ux%u pitch=%u tile=%u format=0x%x mblock_bytes=%u\n",
               slot_name(s), in_mem1 ? "mem1" : "mem2", (const void *)surf->image,
               (unsigned)surf->imageSize, (unsigned)surf->alignment,
               (unsigned)surf->width, (unsigned)surf->height, (unsigned)surf->pitch,
               (unsigned)surf->tileMode, (unsigned)surf->format, (unsigned)mblock);
   }
}

/* Keeping the stock attachments makes a skipped, partial or stale trial use the
 * same scaled output without replacing any in-flight stock allocation. */
void horizon_gx2_world_scale_try_mem1(HorizonGx2WorldScale *scale, uint32_t mem1_mask)
{
   mem1_mask &= HORIZON_MEM1_ALL_CBDB;
   if (!scale || !mem1_mask) return;
   if (!on_render_thread() || foreground_epoch == UINT32_MAX ||
       !ProcUIIsRunning() || !ProcUIInForeground())
      return;
   released_at_epoch = 0;
   if (scale->mem1_attempt_epoch == foreground_epoch && scale->mem1_attempt_mask == mem1_mask)
      return;
   scale->mem1_attempt_epoch = foreground_epoch;
   scale->mem1_attempt_mask = mem1_mask;

   if (active_mem1_owner && active_mem1_owner != scale) {
      OSReport("Horizon GX2 MEM1: mode=%s result=owner_busy foreground=%u tv_color=mem2 tv_depth=mem2 drc_color=mem2 drc_depth=mem2 align=0 mem1_free_before=0 mem1_free_after=0 mem1_largest_after=0\n",
               mem1_mode_name(mem1_mask), (unsigned)foreground_epoch);
      return;
   }

   ensure_procui_callbacks_registered();

   Mem1HeapProof proof;
   const uint32_t probe_align = scale->outputs[0].depth.surface.alignment;
   const bool verified = verify_whb_mem1_heap(&proof, false);
   log_mem1_heap_proof(&proof, probe_align);
   if (!verified) {
      OSReport("Horizon GX2 MEM1: mode=%s result=unverified_arena(%s) foreground=%u tv_color=mem2 tv_depth=mem2 drc_color=mem2 drc_depth=mem2 align=0 mem1_free_before=0 mem1_free_after=0 mem1_largest_after=0\n",
               mem1_mode_name(mem1_mask), proof.reason, (unsigned)foreground_epoch);
      return;
   }

   const uint32_t free_before = MEMGetTotalFreeSizeForExpHeap(proof.owner);
   uint64_t budget_bytes = 0;
   for (uint32_t i = 0; i < 2; ++i) {
      const WorldTarget *target = &scale->outputs[i];
      budget_bytes += (uint64_t)target->color.surface.imageSize + target->color.surface.alignment;
      budget_bytes += (uint64_t)target->depth.surface.imageSize + target->depth.surface.alignment;
   }
   for (uint32_t s = 0; s < MEM1_SLOT_COUNT; ++s) {
      if (scale->mem1_allocated_mask & (1u << s)) {
         budget_bytes += (uint64_t)scale->mem1_layouts[s].imageSize +
                         scale->mem1_layouts[s].alignment;
      }
   }

   const bool atomic_all = (mem1_mask == HORIZON_MEM1_ALL_CBDB);
   const uint32_t prev_allocated_mask = scale->mem1_allocated_mask;
   const MEMHeapHandle prev_owner = scale->mem1_owner;
   const MEMHeapHandle prev_contain = scale->mem1_contain;
   const HorizonGx2WorldScale *prev_active_owner = active_mem1_owner;
   uint32_t active = 0;
   uint32_t max_align = 0;
   const char *reason = "active";
   const uint32_t tv_req = mem1_mask & HORIZON_MEM1_TV_CBDB;
   const uint32_t drc_req = mem1_mask & HORIZON_MEM1_DRC_CBDB;
   if (tv_req) active |= try_mem1_target(scale, &proof, 0, tv_req, &budget_bytes, &max_align, &reason);
   if (drc_req && (!atomic_all || active == tv_req))
      active |= try_mem1_target(scale, &proof, 1, drc_req, &budget_bytes, &max_align, &reason);

   if (atomic_all && active != HORIZON_MEM1_ALL_CBDB) {
      /* Atomic all-or-nothing activation: roll back every newly allocated slot. */
      const uint32_t newly_allocated = scale->mem1_allocated_mask & ~prev_allocated_mask;
      for (int s = MEM1_SLOT_COUNT - 1; s >= 0; --s) {
         const uint32_t bit = 1u << (uint32_t)s;
         if ((newly_allocated & bit) && scale->mem1_slots[s]) {
            MEMFreeToExpHeap(proof.owner, scale->mem1_slots[s]);
            scale->mem1_slots[s] = NULL;
            memset(&scale->mem1_layouts[s], 0, sizeof(scale->mem1_layouts[s]));
            scale->mem1_allocated_mask &= ~bit;
         }
      }
      memset(scale->mem1_color, 0, sizeof(scale->mem1_color));
      memset(scale->mem1_depth, 0, sizeof(scale->mem1_depth));
      memset(scale->mem1_texture, 0, sizeof(scale->mem1_texture));
      if (!scale->mem1_allocated_mask) {
         scale->mem1_owner = prev_owner;
         scale->mem1_contain = prev_contain;
         if (active_mem1_owner == scale && prev_active_owner != scale) active_mem1_owner = NULL;
      }
      active = 0;
      max_align = 0;
   }

   scale->mem1_active_mask = active;
   scale->mem1_epoch = active ? foreground_epoch : 0;
   const uint32_t free_after = MEMGetTotalFreeSizeForExpHeap(proof.owner);
   const int32_t align_query = max_align > 0 && max_align <= INT32_MAX
      ? (int32_t)max_align
      : (probe_align > 0 && probe_align <= INT32_MAX ? (int32_t)probe_align : 2048);
   const uint32_t largest_after = MEMGetAllocatableSizeForExpHeapEx(proof.owner, align_query);
   const char *status = active == mem1_mask ? "active" : (active ? "partial_fallback" : reason);
   log_mem1_surface_receipts(scale, mem1_mask, active);
   OSReport("Horizon GX2 MEM1: mode=%s result=%s foreground=%u tv_color=%s tv_depth=%s "
            "drc_color=%s drc_depth=%s align=%u mem1_free_before=%u mem1_free_after=%u "
            "mem1_largest_after=%u fallback_reason=%s\n",
            mem1_mode_name(mem1_mask), status, (unsigned)foreground_epoch,
            (active & HORIZON_MEM1_TV_COLOR) ? "mem1" : "mem2",
            (active & HORIZON_MEM1_TV_DEPTH) ? "mem1" : "mem2",
            (active & HORIZON_MEM1_DRC_COLOR) ? "mem1" : "mem2",
            (active & HORIZON_MEM1_DRC_DEPTH) ? "mem1" : "mem2",
            (unsigned)max_align, (unsigned)free_before, (unsigned)free_after,
            (unsigned)largest_after, active == mem1_mask ? "none" : reason);
}

void horizon_gx2_world_scale_try_mem1_tv_depth(HorizonGx2WorldScale *scale)
{
   horizon_gx2_world_scale_try_mem1(scale, HORIZON_MEM1_TV_DEPTH);
}

void horizon_gx2_world_scale_destroy(HorizonGx2WorldScale *scale)
{
   if (!scale) return;
   if (scale->mem1_allocated_mask || active_mem1_owner == scale)
      release_scale_mem1(scale, "destroy");
   for (uint32_t i = 0; i < 2; ++i) {
      WorldTarget *output = &scale->outputs[i];
      if (output->depth.surface.image) GX2RDestroySurfaceEx(&output->depth.surface, depth_flags);
      if (output->color.surface.image) GX2RDestroySurfaceEx(&output->color.surface, color_flags);
   }
   if (GX2RBufferExists(&scale->geometry)) GX2RDestroyBufferEx(&scale->geometry, 0);
   WHBGfxFreeShaderGroup(&scale->shader);
   free(scale);
}

HorizonGx2WorldScale *horizon_gx2_world_scale_create(const uint32_t dimensions[4],
                                                    uint32_t *surface_bytes)
{
   OSThread *self = OSGetCurrentThread();
   if (!self) return NULL;
   if (!render_thread) render_thread = self;
   else if (self != render_thread) return NULL;

   HorizonGx2WorldScale *scale = calloc(1, sizeof(*scale));
   if (!scale) return NULL;
   *surface_bytes = 0;
   if (!preflight_targets(scale->outputs, dimensions)) goto failure;
   // Cafe clip space is Y-up. Texture row zero is at the top of the output.
   static const CompositeVertex triangle[] = {
      {{-1.0f,  1.0f}, {0.0f, 0.0f}},
      {{-1.0f, -3.0f}, {0.0f, 2.0f}},
      {{ 3.0f,  1.0f}, {2.0f, 0.0f}},
   };
   if (!WHBGfxLoadGFDShaderGroup(&scale->shader, 0, _binary_world_scale_gsh_start)) goto failure;
   const GX2PixelShader *pixel = scale->shader.pixelShader;
   if (pixel->samplerVarCount != 1 || !pixel->samplerVars || !pixel->samplerVars[0].name ||
       strcmp(pixel->samplerVars[0].name, "uWorld") != 0 ||
       pixel->samplerVars[0].type != GX2_SAMPLER_VAR_TYPE_SAMPLER_2D ||
       pixel->mode != GX2_SHADER_MODE_UNIFORM_REGISTER ||
       scale->shader.vertexShader->mode != GX2_SHADER_MODE_UNIFORM_REGISTER) goto failure;
   scale->texture_slot = pixel->samplerVars[0].location;
   if (!WHBGfxInitShaderAttribute(&scale->shader, "aPosition", 0,
         offsetof(CompositeVertex, position), GX2_ATTRIB_FORMAT_FLOAT_32_32) ||
       !WHBGfxInitShaderAttribute(&scale->shader, "aUv", 0,
         offsetof(CompositeVertex, uv), GX2_ATTRIB_FORMAT_FLOAT_32_32) ||
       !WHBGfxInitFetchShader(&scale->shader)) goto failure;
   scale->geometry.flags = GX2R_RESOURCE_BIND_VERTEX_BUFFER |
      GX2R_RESOURCE_USAGE_CPU_WRITE | GX2R_RESOURCE_USAGE_GPU_READ;
   scale->geometry.elemSize = sizeof(CompositeVertex);
   scale->geometry.elemCount = 3;
   if (!GX2RCreateBuffer(&scale->geometry)) goto failure;
   void *vertices = GX2RLockBufferEx(&scale->geometry, 0);
   if (!vertices) goto failure;
   memcpy(vertices, triangle, sizeof(triangle));
   GX2RUnlockBufferEx(&scale->geometry, 0);
   GX2InitSampler(&scale->sampler, GX2_TEX_CLAMP_MODE_CLAMP, GX2_TEX_XY_FILTER_MODE_LINEAR);

   for (uint32_t i = 0; i < 2; ++i) {
      if (!create_target(&scale->outputs[i])) goto failure;
   }
   for (uint32_t i = 0; i < 2; ++i) {
      const WorldTarget *output = &scale->outputs[i];
      *surface_bytes += output->color.surface.imageSize + output->depth.surface.imageSize;
   }
   report_world_memory(scale->outputs);
   return scale;

failure:
   horizon_gx2_world_scale_destroy(scale);
   return NULL;
}

void horizon_gx2_world_scale_begin(HorizonGx2WorldScale *scale, uint32_t target,
                                   const float clear[4], uint32_t mem1_mask)
{
   WorldTarget *output = &scale->outputs[target];
   const uint32_t color_bit = target == 0 ? HORIZON_MEM1_TV_COLOR : HORIZON_MEM1_DRC_COLOR;
   const uint32_t depth_bit = target == 0 ? HORIZON_MEM1_TV_DEPTH : HORIZON_MEM1_DRC_DEPTH;
   const bool epoch_ok = mem1_binding_valid(scale);
   const bool use_mem1_color = epoch_ok && ((mem1_mask & scale->mem1_active_mask & color_bit) != 0);
   const bool use_mem1_depth = epoch_ok && ((mem1_mask & scale->mem1_active_mask & depth_bit) != 0);
   GX2ColorBuffer *color = use_mem1_color ? &scale->mem1_color[target] : &output->color;
   GX2DepthBuffer *depth = use_mem1_depth ? &scale->mem1_depth[target] : &output->depth;
   scale->bound_mem1_color[target] = use_mem1_color;
   if (use_mem1_color || use_mem1_depth) scale->used_mem1_on_gpu = true;
   GX2ClearBuffersEx(color, depth, clear[0], clear[1], clear[2],
                     clear[3], 1.0f, 0, GX2_CLEAR_FLAGS_DEPTH);
   // Recover draw state changed by the clear before rebinding offscreen attachments.
   GX2SetContextState(target == 0 ? WHBGfxGetTVContextState() : WHBGfxGetDRCContextState());
   GX2SetColorBuffer(color, GX2_RENDER_TARGET_0);
   GX2SetDepthBuffer(depth);
   const uint32_t width = color->surface.width, height = color->surface.height;
   GX2SetViewport(0, 0, width, height, 0.0f, 1.0f);
   GX2SetScissor(0, 0, width, height);
   if (horizon_gx2_profile_world_setup_flush()) {
      static bool reported_setup_flush;
      if (!reported_setup_flush) {
         reported_setup_flush = true;
         OSReport("Horizon GX2 world-setup flush: active (GX2Flush after world_scale_begin)\n");
      }
      GX2Flush();
   }
}

void horizon_gx2_world_scale_end(HorizonGx2WorldScale *scale, uint32_t target,
                                  const uint32_t viewport[4], bool composite)
{
   const bool use_mem1_color = scale->bound_mem1_color[target] && mem1_binding_valid(scale);
   scale->bound_mem1_color[target] = false;
   GX2SetContextState(target == 0 ? WHBGfxGetTVContextState() : WHBGfxGetDRCContextState());
   GX2SetColorBuffer(target == 0 ? WHBGfxGetTVColourBuffer() : WHBGfxGetDRCColourBuffer(),
                     GX2_RENDER_TARGET_0);
   GX2SetDepthBuffer(target == 0 ? WHBGfxGetTVDepthBuffer() : WHBGfxGetDRCDepthBuffer());
   if (!composite) return;

   // Order the render-target writes before sampling the same image.
   WorldTarget *output = &scale->outputs[target];
   const GX2ColorBuffer *color = use_mem1_color ? &scale->mem1_color[target] : &output->color;
   const GX2Texture *texture = use_mem1_color ? &scale->mem1_texture[target] : &output->texture;
   GX2Invalidate(GX2_INVALIDATE_MODE_COLOR_BUFFER | GX2_INVALIDATE_MODE_TEXTURE,
                 color->surface.image, color->surface.imageSize);
   const uint32_t x = viewport[0], y = viewport[1], width = viewport[2], height = viewport[3];
   GX2SetViewport(x, y, width, height, 0.0f, 1.0f);
   GX2SetScissor(x, y, width, height);
   GX2SetShaderMode(scale->shader.pixelShader->mode);
   GX2SetVertexShader(scale->shader.vertexShader);
   GX2SetPixelShader(scale->shader.pixelShader);
   GX2SetFetchShader(&scale->shader.fetchShader);
   GX2RSetAttributeBuffer(&scale->geometry, 0, sizeof(CompositeVertex), 0);
   GX2SetPixelTexture(texture, scale->texture_slot);
   GX2SetPixelSampler(&scale->sampler, scale->texture_slot);
   GX2SetDepthOnlyControl(FALSE, FALSE, GX2_COMPARE_FUNC_ALWAYS);
   GX2SetAlphaTest(FALSE, GX2_COMPARE_FUNC_ALWAYS, 0.0f);
   GX2SetCullOnlyControl(GX2_FRONT_FACE_CCW, FALSE, FALSE);
   GX2SetRasterizerClipControlEx(TRUE, TRUE, TRUE);
   GX2SetColorControl(GX2_LOGIC_OP_COPY, 0, FALSE, TRUE);
   GX2SetTargetChannelMasks(GX2_CHANNEL_MASK_RGBA, 0, 0, 0, 0, 0, 0, 0);
   GX2DrawEx(GX2_PRIMITIVE_MODE_TRIANGLES, 3, 0, 1);
}
