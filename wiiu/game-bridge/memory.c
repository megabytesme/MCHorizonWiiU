#include <coreinit/debug.h>
#include <coreinit/memdefaultheap.h>
#include <coreinit/memexpheap.h>
#include <coreinit/memheap.h>
#include <gx2/surface.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <whb/gfx.h>

static MEMHeapHandle default_heap;
static char s_app_root[256] = "/vol/external01/wiiu/apps/MCHorizonWiiU";

static bool ascii_ieq_prefix(const char *s, const char *prefix, size_t n)
{
   for (size_t i = 0; i < n; ++i) {
      char a = s[i];
      char b = prefix[i];
      if (!a) return false;
      if (a >= 'A' && a <= 'Z') a = (char)(a + ('a' - 'A'));
      if (b >= 'A' && b <= 'Z') b = (char)(b + ('a' - 'A'));
      if (a != b) return false;
   }
   return true;
}

void horizon_wiiu_init_app_root(const char *argv0)
{
   static const char kNeedle[] = "/wiiu/apps/";
   static const char kBase[] = "/vol/external01/wiiu/apps/";
   const size_t needle_len = sizeof(kNeedle) - 1;
   const size_t base_len = sizeof(kBase) - 1;
   if (!argv0 || !argv0[0]) return;

   const char *found = NULL;
   for (const char *p = argv0; *p; ++p) {
      if (ascii_ieq_prefix(p, kNeedle, needle_len)) {
         found = p + needle_len;
      }
   }
   if (!found || !*found) return;

   size_t dir_len = 0;
   while (found[dir_len] && found[dir_len] != '/' && found[dir_len] != '\\') {
      ++dir_len;
   }
   if ((found[dir_len] != '/' && found[dir_len] != '\\') ||
       dir_len == 0 || (dir_len == 1 && found[0] == '.') ||
       (dir_len == 2 && found[0] == '.' && found[1] == '.')) {
      return;
   }
   if (base_len + dir_len >= sizeof(s_app_root)) return;

   memcpy(s_app_root, kBase, base_len);
   memcpy(s_app_root + base_len, found, dir_len);
   s_app_root[base_len + dir_len] = '\0';
}

const char *horizon_wiiu_app_root(void)
{
   return s_app_root;
}

void horizon_wiiu_memory_init(void)
{
   /* MEM2's base heap can have zero free bytes while a child heap serves
    * default allocations. Accept the containing heap only after a known
    * allocation changes its free count. Do this before workers are started. */
   void *small = MEMAllocFromDefaultHeapEx(64, 64);
   if (!small) return;
   MEMHeapHandle heap = MEMFindContainHeap(small);
   uint32_t before = 0, during = 0, same_heap = 0;
   if (heap && heap->tag == MEM_EXPANDED_HEAP_TAG &&
       (heap->flags & MEM_HEAP_FLAG_USE_LOCK)) {
      before = MEMGetTotalFreeSizeForExpHeap(heap);
      const uint32_t probe_bytes = 64 * 1024;
      void *probe = MEMAllocFromDefaultHeapEx(probe_bytes, 64);
      if (probe) {
         during = MEMGetTotalFreeSizeForExpHeap(heap);
         same_heap = MEMFindContainHeap(probe) == heap;
         if (same_heap && before >= during && before - during >= probe_bytes)
            default_heap = heap;
         MEMFreeToDefaultHeap(probe);
      }
   }
   MEMFreeToDefaultHeap(small);
   if (default_heap) {
      uint32_t span = (uint32_t)((uintptr_t)default_heap->dataEnd - (uintptr_t)default_heap->dataStart);
      OSReport("Horizon memory default_heap arena=%u span=%u free=%u largest_64=%u\n",
               (unsigned)MEMGetArena(default_heap), span,
               MEMGetTotalFreeSizeForExpHeap(default_heap),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, 64));
   } else {
      OSReport("Horizon memory default_heap=unverified found=%u tag=%08x flags=%08x probe_before=%u probe_during=%u probe_same_heap=%u\n",
               heap != NULL, heap ? (unsigned)heap->tag : 0, heap ? heap->flags : 0,
               before, during, same_heap);
   }
}

void horizon_wiiu_memory_report(const char *label, uint32_t len, uint32_t live,
                               uint32_t peak, uint32_t blocks)
{
   if (default_heap) {
      OSReport("Horizon memory %.*s rust_live=%u rust_peak=%u rust_blocks=%u heap_free=%u largest_4=%u largest_64=%u\n",
               (int)len, label, live, peak, blocks, MEMGetTotalFreeSizeForExpHeap(default_heap),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, 4),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, 64));
   } else {
      OSReport("Horizon memory %.*s rust_live=%u rust_peak=%u rust_blocks=%u heap_free=unverified\n",
               (int)len, label, live, peak, blocks);
   }
}

void horizon_wiiu_memory_alloc_failure(uint32_t bytes, uint32_t align, uint32_t live,
                                      uint32_t peak, uint32_t blocks)
{
   /* System has returned from the failed allocation and released its heap lock. */
   if (default_heap) {
      OSReport("Horizon memory alloc_failed bytes=%u align=%u rust_live=%u rust_peak=%u rust_blocks=%u heap_free=%u largest_aligned=%u\n",
               bytes, align, live, peak, blocks, MEMGetTotalFreeSizeForExpHeap(default_heap),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, align < 4 ? 4 : (int)align));
   } else {
      OSReport("Horizon memory alloc_failed bytes=%u align=%u rust_live=%u rust_peak=%u rust_blocks=%u heap_free=unverified\n",
               bytes, align, live, peak, blocks);
   }
}

void horizon_wiiu_memory_report_display_surfaces(void)
{
   const GX2ColorBuffer *tv = WHBGfxGetTVColourBuffer();
   const GX2ColorBuffer *drc = WHBGfxGetDRCColourBuffer();
   const GX2DepthBuffer *tv_depth = WHBGfxGetTVDepthBuffer();
   const GX2DepthBuffer *drc_depth = WHBGfxGetDRCDepthBuffer();
   OSReport("Horizon memory gx2_display tv_color=%u tv_depth=%u drc_color=%u drc_depth=%u\n",
            tv ? tv->surface.imageSize : 0, tv_depth ? tv_depth->surface.imageSize : 0,
            drc ? drc->surface.imageSize : 0, drc_depth ? drc_depth->surface.imageSize : 0);
}

void horizon_wiiu_memory_snapshot(uint32_t *heap_span, uint32_t *heap_free,
                                  uint32_t *heap_largest64, uint32_t *mem1_free)
{
   if (heap_span) *heap_span = 0;
   if (heap_free) *heap_free = 0;
   if (heap_largest64) *heap_largest64 = 0;
   if (mem1_free) *mem1_free = 0;
   if (default_heap) {
      if (heap_span) {
         *heap_span = (uint32_t)((uintptr_t)default_heap->dataEnd - (uintptr_t)default_heap->dataStart);
      }
      if (heap_free) {
         *heap_free = MEMGetTotalFreeSizeForExpHeap(default_heap);
      }
      if (heap_largest64) {
         *heap_largest64 = MEMGetAllocatableSizeForExpHeapEx(default_heap, 64);
      }
   }
   MEMHeapHandle mem1 = MEMGetBaseHeapHandle(MEM_BASE_HEAP_MEM1);
   if (mem1 && mem1_free) {
      *mem1_free = MEMGetTotalFreeSizeForExpHeap(mem1);
   }
}
