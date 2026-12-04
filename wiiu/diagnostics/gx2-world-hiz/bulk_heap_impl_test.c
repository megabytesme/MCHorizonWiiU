#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>

enum { MEM_EXPANDED_HEAP_TAG = 123, MEM_HEAP_FLAG_USE_LOCK = 4, MEM_BASE_HEAP_MEM2 = 1 };
typedef struct { uint32_t tag, flags; } Heap;
static Heap storage = {MEM_EXPANDED_HEAP_TAG, MEM_HEAP_FLAG_USE_LOCK};
static Heap *bulk_heap = &storage;
static uint32_t available, largest, arena = MEM_BASE_HEAP_MEM2, allocated, released;
static bool fail_alloc, consume_after_alloc;
static unsigned char object;
static uint32_t MEMGetArena(Heap *h) { assert(h == bulk_heap); return arena; }
static uint32_t MEMGetTotalFreeSizeForExpHeap(Heap *h) { assert(h == bulk_heap); return available; }
static uint32_t MEMGetAllocatableSizeForExpHeapEx(Heap *h, int32_t a)
{ assert(h == bulk_heap && a == 512); return largest; }
static void *MEMAllocFromExpHeapEx(Heap *h, uint32_t n, int32_t a)
{
   assert(h == bulk_heap && a == 512); ++allocated;
   if (fail_alloc) return NULL;
   available -= n;
   if (consume_after_alloc) --available;
   return &object;
}
static void MEMFreeToExpHeap(Heap *h, void *p)
{ assert(h == bulk_heap && p == &object); ++released; }

#include "bulk_heap_impl.h"

int main(void)
{
   const uint32_t n = 98304;
   available = HIZ_BULK_RESERVE + n; largest = n;
   assert(horizon_wiiu_hiz_alloc(n, 512) == &object);
   horizon_wiiu_hiz_free(&object);
   assert(allocated == 1 && released == 1);
   available = HIZ_BULK_RESERVE + n - 1;
   assert(!horizon_wiiu_hiz_alloc(n, 512) && allocated == 1);
   available = HIZ_BULK_RESERVE + n; largest = n - 1;
   assert(!horizon_wiiu_hiz_alloc(n, 512) && allocated == 1);
   largest = n; fail_alloc = true;
   assert(!horizon_wiiu_hiz_alloc(n, 512) && allocated == 2 && released == 1);
   fail_alloc = false; consume_after_alloc = true;
   assert(!horizon_wiiu_hiz_alloc(n, 512) && allocated == 3 && released == 2);
   arena = 0; assert(!horizon_wiiu_hiz_has_reserve());
   arena = MEM_BASE_HEAP_MEM2; storage.flags = 0; assert(!horizon_wiiu_hiz_has_reserve());
   bulk_heap = NULL; assert(!horizon_wiiu_hiz_has_reserve());
   puts("HiZ bulk allocation lifecycle passed");
}
