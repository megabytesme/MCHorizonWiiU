#include "screen_overlay.h"

#include <math.h>
#include <stddef.h>

_Static_assert(sizeof(ScreenVertex) == 56, "screen vertex ABI");
_Static_assert(offsetof(ScreenVertex, uv) == 16 && offsetof(ScreenVertex, color) == 40,
               "screen vertex fetch offsets");
_Static_assert(sizeof(ScreenQuad) == 232, "normalized screen command ABI");

bool screen_overlay_valid(const ScreenQuad *quads, uint32_t count)
{
    if (count > SCREEN_MAX_QUADS || (count && !quads)) return false;
    for (uint32_t quad = 0; quad < count; ++quad) {
        const ScreenQuad *q = &quads[quad];
        if (q->vignette > 1 || q->sampling & ~(SCREEN_BLUR | SCREEN_CLAMP)) return false;
        const float *rect = q->vertices[0].rect;
        if (!(rect[0] >= 0.0f && rect[1] >= 0.0f && rect[2] <= 1.0f && rect[3] <= 1.0f &&
              rect[0] < rect[2] && rect[1] < rect[3])) return false;
        for (unsigned corner = 0; corner < 4; ++corner) {
            const ScreenVertex *v = &q->vertices[corner];
            if (!(isfinite(v->position[0]) && isfinite(v->position[1]) &&
                  v->position[2] == 0.0f && v->position[3] == 1.0f &&
                  isfinite(v->uv[0]) && isfinite(v->uv[1]))) return false;
            for (unsigned i = 0; i < 4; ++i)
                if (v->rect[i] != rect[i] || !isfinite(v->color[i])) return false;
        }
    }
    return true;
}
