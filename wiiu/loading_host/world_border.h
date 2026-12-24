#pragma once

#include <stdint.h>

typedef struct HorizonGx2WorldBorder HorizonGx2WorldBorder;
typedef struct {
   float position[3];
   float uv[2];
} HorizonGx2WorldBorderVertex;

int horizon_gx2_world_border_create(HorizonGx2WorldBorder **out);
void horizon_gx2_world_border_destroy(HorizonGx2WorldBorder *border);
int horizon_gx2_world_border_texture(HorizonGx2WorldBorder *border, const uint8_t *rgba, uint32_t side);
int horizon_gx2_world_border_upload(HorizonGx2WorldBorder *border,
                                   const HorizonGx2WorldBorderVertex *vertices, uint32_t count);
int horizon_gx2_world_border_draw(HorizonGx2WorldBorder *border, const uint32_t rect[4],
                                 const float clip_rows[4][4], const float offset[4], const float tint[4]);
