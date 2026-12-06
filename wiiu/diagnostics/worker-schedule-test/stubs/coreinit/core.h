#pragma once
#include <stdint.h>

enum {
   OS_THREAD_ATTRIB_AFFINITY_CPU0 = 1u << 0,
   OS_THREAD_ATTRIB_AFFINITY_CPU1 = 1u << 1,
   OS_THREAD_ATTRIB_AFFINITY_CPU2 = 1u << 2,
};

static inline uint32_t OSGetCoreId(void) { return 0; }
