#ifndef HORIZON_GX2_SKY_BODIES_H
#define HORIZON_GX2_SKY_BODIES_H

#include <stdint.h>

typedef struct HorizonGx2SkyBodies HorizonGx2SkyBodies;
typedef struct GX2Texture GX2Texture;

typedef struct HorizonSkyBodyVertex {
   float clip[4], uv[2];
   uint8_t rgba[4];
} HorizonSkyBodyVertex;

int horizon_gx2_sky_bodies_create(HorizonGx2SkyBodies **out);
void horizon_gx2_sky_bodies_destroy(HorizonGx2SkyBodies *bodies);
int horizon_gx2_sky_bodies_draw(HorizonGx2SkyBodies *bodies, uint32_t target, const uint32_t rect[4],
                                const GX2Texture *atlas, const HorizonSkyBodyVertex *vertices,
                                uint32_t count);

#endif