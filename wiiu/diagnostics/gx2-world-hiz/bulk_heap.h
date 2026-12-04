#ifndef HORIZON_GX2_WORLD_HIZ_BULK_HEAP_H
#define HORIZON_GX2_WORLD_HIZ_BULK_HEAP_H

#include <stdbool.h>
#include <stdint.h>

/* The app owns this heap for its entire lifetime. Do not call these after
 * app shutdown or release an allocation from any other source. */
void *horizon_wiiu_hiz_alloc(uint32_t bytes, uint32_t alignment);
void horizon_wiiu_hiz_free(void *allocation);
bool horizon_wiiu_hiz_has_reserve(void);

#endif
