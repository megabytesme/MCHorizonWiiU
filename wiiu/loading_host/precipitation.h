#ifndef HORIZON_GX2_PRECIPITATION_H
#define HORIZON_GX2_PRECIPITATION_H

#include "terrain.h"
#include <stdint.h>

typedef struct HorizonGx2Precipitation HorizonGx2Precipitation;
typedef struct GX2Texture GX2Texture;

typedef struct HorizonPrecipitationVertex {
   float position_light[4];
   float uv[2], rect[4];
   uint8_t rgba[4];
} HorizonPrecipitationVertex;

int horizon_gx2_precipitation_create(HorizonGx2Precipitation **out);
void horizon_gx2_precipitation_destroy(HorizonGx2Precipitation *weather);
int horizon_gx2_precipitation_upload(HorizonGx2Precipitation *weather,
                                    const HorizonPrecipitationVertex *vertices, uint32_t count);
int horizon_gx2_precipitation_draw(HorizonGx2Precipitation *weather, const uint32_t rect[4],
                                  const GX2Texture *atlas, HorizonGx2Terrain *terrain,
                                  const float clip_rows[16], const float fog_color[4],
                                  const float fog_ranges[4]);

#endif
