#ifndef HORIZON_GX2_STOCK_SKY_H
#define HORIZON_GX2_STOCK_SKY_H

#include <stdint.h>

typedef struct HorizonGx2StockSky HorizonGx2StockSky;

typedef struct HorizonSkyVertex {
   float clip[4];
   float factors[2];
} HorizonSkyVertex;

int horizon_gx2_stock_sky_create(HorizonGx2StockSky **out);
void horizon_gx2_stock_sky_destroy(HorizonGx2StockSky *sky);
int horizon_gx2_stock_sky_draw(HorizonGx2StockSky *sky, uint32_t target,
                              const uint32_t rect[4], const HorizonSkyVertex *vertices,
                              const uint32_t counts[3], const float fog[4], float sky_end,
                              const float top[4], const float sunrise[4]);
int horizon_gx2_stock_sky_draw_base(HorizonGx2StockSky *sky, uint32_t target,
                                   const uint32_t rect[4], const HorizonSkyVertex *vertices,
                                   const uint32_t counts[3], const float fog[4], float sky_end,
                                   const float top[4], const float sunrise[4]);
/* Draw the final disc from the buffer previously uploaded by draw_base. */
int horizon_gx2_stock_sky_draw_dark(HorizonGx2StockSky *sky, uint32_t target,
                                   const uint32_t rect[4], const uint32_t counts[3],
                                   const float fog[4], float sky_end);

#endif
