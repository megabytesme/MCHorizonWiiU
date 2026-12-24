#ifndef HORIZON_GX2_END_SKY_H
#define HORIZON_GX2_END_SKY_H

#include <stdint.h>
#include <gx2/texture.h>

enum { HORIZON_END_SKY_VERTICES = 36 };
typedef struct HorizonGx2EndSky HorizonGx2EndSky;

/* The 36 shared stock cube vertices, with xyz followed by local tile uv. */
int horizon_gx2_end_sky_create(HorizonGx2EndSky **out,
                             const float vertices[HORIZON_END_SKY_VERTICES][5]);
void horizon_gx2_end_sky_destroy(HorizonGx2EndSky *sky);
int horizon_gx2_end_sky_draw(HorizonGx2EndSky *sky, const uint32_t rect[4],
                           const GX2Texture *atlas, const float sprite[4],
                           const float clip_rows[4][4]);

#endif
