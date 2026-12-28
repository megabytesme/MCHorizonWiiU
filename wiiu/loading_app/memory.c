#include <coreinit/debug.h>
#include <coreinit/memdefaultheap.h>
#include <coreinit/memexpheap.h>
#include <coreinit/memheap.h>
#include <coreinit/memlist.h>
#include <gx2/surface.h>
#include <stdint.h>
#include <string.h>
#include <stdbool.h>
#include <string.h>
#include <whb/gfx.h>

#ifndef HORIZON_WIIU_DEFAULT_APP_DIR
#define HORIZON_WIIU_DEFAULT_APP_DIR "MCHorizonWiiU"
#endif
static char s_app_root[256] = "/vol/external01/wiiu/apps/" HORIZON_WIIU_DEFAULT_APP_DIR;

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

static MEMHeapHandle default_heap;

// Keep large transient Rust blocks together in process-owned backing.
// Small persistent allocations in the default heap can't split these blocks.
enum { BULK_HEAP_BYTES = 224 * 1024 * 1024 };
static MEMHeapHandle bulk_heap;
static uintptr_t bulk_start;
static MEMAllocFromDefaultHeapExFn original_alloc;
static MEMFreeToDefaultHeapFn original_free;

static void *alloc_for_default_heap(uint32_t bytes, int32_t alignment)
{
   if (alignment <= 0) return original_alloc(bytes, alignment);
   const int32_t bulk_alignment = alignment < 4 ? 4 : alignment;
   const int large = bytes >= 8 * 1024 * 1024;
   if (large) {
      void *bulk = MEMAllocFromExpHeapEx(bulk_heap, bytes, bulk_alignment);
      if (bulk) return bulk;
   }
   void *data = original_alloc(bytes, alignment);
   if (data || large) return data;
   return MEMAllocFromExpHeapEx(bulk_heap, bytes, -bulk_alignment);
}

static void free_to_default_heap(void *data)
{
   const uintptr_t address = (uintptr_t)data;
   if (address >= bulk_start && address - bulk_start < BULK_HEAP_BYTES)
      MEMFreeToExpHeap(bulk_heap, data);
   else
      original_free(data);
}

static void init_bulk_heap(void)
{
   if (bulk_heap) return;
   void *buffer = MEMAllocFromDefaultHeapEx(BULK_HEAP_BYTES, 64);
   if (!buffer) {
      OSReport("Horizon memory bulk_heap unavailable\n");
      return;
   }
   bulk_heap = MEMCreateExpHeapEx(buffer, BULK_HEAP_BYTES, MEM_HEAP_FLAG_USE_LOCK);
   if (!bulk_heap) {
      MEMFreeToDefaultHeap(buffer);
      OSReport("Horizon memory bulk_heap initialization failed\n");
      return;
   }
   bulk_start = (uintptr_t)buffer;
   // WUT initializes these pointers before main. Replace the aligned pair
   // before creating workers so Cafe std's raw stack allocations see it too.
   original_alloc = MEMAllocFromDefaultHeapEx;
   original_free = MEMFreeToDefaultHeap;
   MEMFreeToDefaultHeap = free_to_default_heap;
   MEMAllocFromDefaultHeapEx = alloc_for_default_heap;
   OSReport("Horizon memory bulk_heap capacity=%u\n", BULK_HEAP_BYTES);
}

void horizon_wiiu_memory_init(void)
{
   init_bulk_heap();
   /* MEM2's base heap can have zero free bytes while a child heap serves
    * default allocations. Accept the containing heap only after a known
    * allocation changes its free count. Do this before workers are started. */
   void *small = MEMAllocFromDefaultHeapEx(64, 64);
   if (!small) return;
   MEMHeapHandle top_heap = MEMFindContainHeap(small);
   MEMHeapHandle heap = top_heap;
   /* Walk child heaps recursively to find the innermost ExpHeap containing small. */
   for (int depth = 0; depth < 8 && heap; ++depth) {
      MEMHeapHandle child = NULL;
      MEMHeapHandle next_match = NULL;
      while ((child = (MEMHeapHandle)MEMGetNextListObject(&heap->list, child)) != NULL) {
         if (child->tag == MEM_EXPANDED_HEAP_TAG &&
             (uintptr_t)small >= (uintptr_t)child->dataStart &&
             (uintptr_t)small < (uintptr_t)child->dataEnd) {
            next_match = child;
            break;
         }
      }
      if (!next_match) break;
      heap = next_match;
   }
   uint32_t before = 0, during = 0, same_heap = 0;
   if (heap && heap->tag == MEM_EXPANDED_HEAP_TAG &&
       (heap->flags & MEM_HEAP_FLAG_USE_LOCK)) {
      before = MEMGetTotalFreeSizeForExpHeap(heap);
      const uint32_t probe_bytes = 64 * 1024;
      void *probe = MEMAllocFromDefaultHeapEx(probe_bytes, 64);
      if (probe) {
         during = MEMGetTotalFreeSizeForExpHeap(heap);
         same_heap = (MEMFindContainHeap(probe) == top_heap || MEMFindContainHeap(probe) == heap);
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
   char name[96];
   if (len >= sizeof(name)) len = sizeof(name) - 1;
   memcpy(name, label, len);
   name[len] = 0;
   if (default_heap) {
      OSReport("Horizon memory %s rust_live=%u rust_peak=%u rust_blocks=%u heap_free=%u largest_4=%u largest_64=%u\n",
               name, live, peak, blocks, MEMGetTotalFreeSizeForExpHeap(default_heap),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, 4),
               MEMGetAllocatableSizeForExpHeapEx(default_heap, 64));
   } else {
      OSReport("Horizon memory %s rust_live=%u rust_peak=%u rust_blocks=%u heap_free=unverified\n",
               name, live, peak, blocks);
   }
   if (bulk_heap) {
      OSReport("Horizon memory %s bulk_free=%u bulk_largest=%u\n", name,
               MEMGetTotalFreeSizeForExpHeap(bulk_heap),
               MEMGetAllocatableSizeForExpHeapEx(bulk_heap, 64));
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
   if (bulk_heap) {
      OSReport("Horizon memory alloc_failed bulk_free=%u bulk_largest=%u\n",
               MEMGetTotalFreeSizeForExpHeap(bulk_heap),
               MEMGetAllocatableSizeForExpHeapEx(bulk_heap, 64));
   }
}

/* Leave room for the region writer, heaps shared with native libraries,
 * and textures that are outside the terrain vertex residency meter. */
int horizon_wiiu_memory_can_upload_terrain(uint32_t bytes)
{
   const uint32_t reserve = 48u * 1024 * 1024;
   if (!bulk_heap) return 1;
   const uint32_t free = MEMGetTotalFreeSizeForExpHeap(bulk_heap);
   const uint32_t largest = MEMGetAllocatableSizeForExpHeapEx(bulk_heap, 64);
   return free >= reserve && bytes <= free - reserve && bytes <= largest;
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
   if (bulk_heap) {
      if (!default_heap && heap_span) {
         *heap_span = BULK_HEAP_BYTES;
      }
      if (heap_free) {
         *heap_free += MEMGetTotalFreeSizeForExpHeap(bulk_heap);
      }
      if (heap_largest64) {
         uint32_t bulk_largest = MEMGetAllocatableSizeForExpHeapEx(bulk_heap, 64);
         if (bulk_largest > *heap_largest64) {
            *heap_largest64 = bulk_largest;
         }
      }
   }
   MEMHeapHandle mem1 = MEMGetBaseHeapHandle(MEM_BASE_HEAP_MEM1);
   if (mem1 && mem1_free) {
      *mem1_free = MEMGetTotalFreeSizeForExpHeap(mem1);
   }
}
