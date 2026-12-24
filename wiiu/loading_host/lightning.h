#pragma once

#include "terrain.h"
#include <stdint.h>

typedef struct HorizonGx2Lightning HorizonGx2Lightning;

typedef struct HorizonGx2LightningVertex {
   float position[3];
   uint8_t color[4];
} HorizonGx2LightningVertex;

int horizon_gx2_lightning_create(HorizonGx2Lightning **out);
void horizon_gx2_lightning_destroy(HorizonGx2Lightning *lightning);
int horizon_gx2_lightning_upload(HorizonGx2Lightning *lightning,
                                 const HorizonGx2LightningVertex *vertices, uint32_t count);
int horizon_gx2_lightning_draw(HorizonGx2Lightning *lightning, HorizonGx2Terrain *terrain,
                               const uint32_t rect[4], const float clip_rows[4][4]);
