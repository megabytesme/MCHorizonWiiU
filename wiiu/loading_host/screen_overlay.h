#pragma once

#include <stdbool.h>
#include <stdint.h>

enum { SCREEN_BLUR = 1, SCREEN_CLAMP = 2, SCREEN_MAX_QUADS = 16 };

typedef struct {
    float position[4], uv[2], rect[4], color[4];
} ScreenVertex;

typedef struct {
    ScreenVertex vertices[4];
    uint32_t vignette, sampling;
} ScreenQuad;

typedef struct ScreenOverlay ScreenOverlay;

/* Validate the entire frame before either output uses the shared upload. */
bool screen_overlay_valid(const ScreenQuad *quads, uint32_t count);
ScreenOverlay *screen_overlay_create(void);

/* Previous consumers of the overlay vertices must have positively retired. */
bool screen_overlay_upload_retired(ScreenOverlay *screen, const ScreenQuad *quads,
                                   uint32_t count);

/* Borrow the resident HUD atlas; this call cannot change the atlas or vertices. */
bool screen_overlay_draw(const ScreenOverlay *screen, const void *atlas, uint32_t output,
                         const uint32_t rect[4]);

/* The caller has positively retired every successful or partial draw. */
void screen_overlay_destroy_retired(ScreenOverlay *screen);
