#ifndef HORIZON_GX2_HIZ_BULK_HEAP_POLICY_H
#define HORIZON_GX2_HIZ_BULK_HEAP_POLICY_H

#include <limits.h>
#include <stdbool.h>
#include <stdint.h>

static bool hiz_bulk_admissible(uint32_t bytes, uint32_t alignment,
                                uint32_t free_bytes, uint32_t largest,
                                uint32_t reserve)
{
   return bytes && alignment && alignment <= INT32_MAX &&
      !(alignment & (alignment - 1)) && free_bytes >= reserve &&
      bytes <= free_bytes - reserve && bytes <= largest;
}

#endif
