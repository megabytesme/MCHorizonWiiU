#pragma once
#include <stdint.h>

typedef int64_t OSTime;

static inline OSTime OSGetSystemTime(void) { return 1000; }
static inline uint64_t OSTicksToMicroseconds(OSTime ticks) { return (uint64_t)ticks; }
