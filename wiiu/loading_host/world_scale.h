#pragma once

#include <stdbool.h>
#include <stdint.h>

typedef struct HorizonGx2WorldScale HorizonGx2WorldScale;

/* All calls belong to the GX2 render thread. Creation and destruction occur
 * between WHB frames, after WHBGfxFinishRender drained the previous draws. */
HorizonGx2WorldScale *horizon_gx2_world_scale_create(const uint32_t dimensions[4],
                                                    uint32_t *surface_bytes);
void horizon_gx2_world_scale_destroy(HorizonGx2WorldScale *scale);

/* ProcUI release callback. Drains GPU work and frees owned MEM1 world surfaces
 * back to WHB's foreground expanded heap while WHB's arena is still live. */
void horizon_gx2_world_scale_foreground_released(void);
/* Prepare optional MEM1 world attachments between frames. Stock attachments remain live. */
void horizon_gx2_world_scale_try_mem1(HorizonGx2WorldScale *scale, uint32_t mem1_mask);
/* Legacy entry point for TV depth only. */
void horizon_gx2_world_scale_try_mem1_tv_depth(HorizonGx2WorldScale *scale);

/* With the selected WHB output active, clear and bind its offscreen target. */
void horizon_gx2_world_scale_begin(HorizonGx2WorldScale *scale, uint32_t target,
                                   const float clear[4], uint32_t mem1_mask);

/* Restore the WHB output. Upscale the world to the viewport on success. */
void horizon_gx2_world_scale_end(HorizonGx2WorldScale *scale, uint32_t target,
                                  const uint32_t viewport[4], bool composite);
