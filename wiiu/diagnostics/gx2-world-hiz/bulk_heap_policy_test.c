#include "bulk_heap_policy.h"
#include <assert.h>
#include <stdio.h>

int main(void)
{
   const uint32_t reserve = 48u * 1024u * 1024u;
   assert(hiz_bulk_admissible(98304, 512, reserve + 98304, 98304, reserve));
   assert(!hiz_bulk_admissible(98304, 512, reserve + 98303, 98304, reserve));
   assert(!hiz_bulk_admissible(98304, 512, reserve - 1, UINT32_MAX, reserve));
   assert(!hiz_bulk_admissible(98304, 512, UINT32_MAX, 98303, reserve));
   assert(!hiz_bulk_admissible(98304, 0, UINT32_MAX, UINT32_MAX, reserve));
   assert(!hiz_bulk_admissible(98304, 513, UINT32_MAX, UINT32_MAX, reserve));
   assert(!hiz_bulk_admissible(0, 512, UINT32_MAX, UINT32_MAX, reserve));
   assert(!hiz_bulk_admissible(98304, 0x80000000u, UINT32_MAX, UINT32_MAX, reserve));
   puts("HiZ bulk admission boundaries passed");
}
