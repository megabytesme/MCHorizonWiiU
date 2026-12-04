/* Included once by the app memory owner, after bulk_heap is declared. */
#include "bulk_heap_policy.h"

#define HIZ_BULK_RESERVE (48u * 1024u * 1024u)

bool horizon_wiiu_hiz_has_reserve(void)
{
   return bulk_heap && bulk_heap->tag == MEM_EXPANDED_HEAP_TAG &&
      (bulk_heap->flags & MEM_HEAP_FLAG_USE_LOCK) &&
      MEMGetArena(bulk_heap) == MEM_BASE_HEAP_MEM2 &&
      MEMGetTotalFreeSizeForExpHeap(bulk_heap) >= HIZ_BULK_RESERVE;
}

void *horizon_wiiu_hiz_alloc(uint32_t bytes, uint32_t alignment)
{
   if (!alignment || alignment > INT32_MAX || (alignment & (alignment - 1)) ||
       !horizon_wiiu_hiz_has_reserve()) return NULL;
   uint32_t free_bytes = MEMGetTotalFreeSizeForExpHeap(bulk_heap);
   uint32_t largest = MEMGetAllocatableSizeForExpHeapEx(bulk_heap, (int32_t)alignment);
   if (!hiz_bulk_admissible(bytes, alignment, free_bytes, largest, HIZ_BULK_RESERVE)) return NULL;
   void *p = MEMAllocFromExpHeapEx(bulk_heap, bytes, (int32_t)alignment);
   if (p && !horizon_wiiu_hiz_has_reserve()) { MEMFreeToExpHeap(bulk_heap, p); return NULL; }
   return p;
}

void horizon_wiiu_hiz_free(void *allocation)
{
   if (allocation) MEMFreeToExpHeap(bulk_heap, allocation);
}
