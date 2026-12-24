#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <gx2/draw.h>
#include <gx2/event.h>
#include <gx2/registers.h>
#include <gx2/shaders.h>
#include <gx2/utils.h>
#include <gx2r/buffer.h>
#include <gx2r/draw.h>
#include <whb/gfx.h>

extern const uint8_t _binary_outline_gsh_start[];

typedef struct OutlineVertex {
   float clip[4];
   float fog_distance[2];
   uint8_t rgba[4];
} OutlineVertex;

_Static_assert(sizeof(OutlineVertex) == 28, "outline vertex ABI changed");
_Static_assert(offsetof(OutlineVertex, fog_distance) == 16, "outline fog offset changed");
_Static_assert(offsetof(OutlineVertex, rgba) == 24, "outline color offset changed");

typedef struct HorizonGx2Outline {
   WHBGfxShaderGroup shader;
   GX2RBuffer vertices[2];
   uint32_t fog_color_offset;
   uint32_t fog_ranges_offset;
} HorizonGx2Outline;

static bool uniform_offset(const GX2PixelShader *shader, const char *name, uint32_t *offset)
{
   const GX2UniformVar *var = GX2GetPixelUniformVar(shader, name);
   if (!var || var->type != GX2_SHADER_VAR_TYPE_FLOAT4 || var->count != 1 || var->block >= 0)
      return false;
   *offset = var->offset;
   return true;
}

static void release(HorizonGx2Outline *outline)
{
   for (unsigned i = 0; i < 2; ++i)
      if (GX2RBufferExists(&outline->vertices[i])) GX2RDestroyBufferEx(&outline->vertices[i], 0);
   if (outline->shader.vertexShader) WHBGfxFreeShaderGroup(&outline->shader);
   free(outline);
}

int horizon_gx2_outline_create(HorizonGx2Outline **out, uint32_t capacity)
{
   if (!out || !capacity || capacity > UINT32_MAX / sizeof(OutlineVertex)) return -1;
   *out = NULL;
   HorizonGx2Outline *outline = calloc(1, sizeof(*outline));
   if (!outline) return -2;

   WHBGfxShaderGroup *shader = &outline->shader;
   if (!WHBGfxLoadGFDShaderGroup(shader, 0, _binary_outline_gsh_start) ||
       !shader->vertexShader || !shader->pixelShader ||
       shader->vertexShader->mode != GX2_SHADER_MODE_UNIFORM_REGISTER ||
       shader->pixelShader->mode != GX2_SHADER_MODE_UNIFORM_REGISTER ||
       !uniform_offset(shader->pixelShader, "uFogColor", &outline->fog_color_offset) ||
       !uniform_offset(shader->pixelShader, "uFogRanges", &outline->fog_ranges_offset) ||
       !WHBGfxInitShaderAttribute(shader, "aClip", 0, offsetof(OutlineVertex, clip), GX2_ATTRIB_FORMAT_FLOAT_32_32_32_32) ||
       !WHBGfxInitShaderAttribute(shader, "aFogDistance", 0, offsetof(OutlineVertex, fog_distance), GX2_ATTRIB_FORMAT_FLOAT_32_32) ||
       !WHBGfxInitShaderAttribute(shader, "aColor", 0, offsetof(OutlineVertex, rgba), GX2_ATTRIB_FORMAT_UNORM_8_8_8_8) ||
       !WHBGfxInitFetchShader(shader)) {
      release(outline);
      return -3;
   }
   const GX2RResourceFlags flags = GX2R_RESOURCE_BIND_VERTEX_BUFFER |
      GX2R_RESOURCE_USAGE_CPU_WRITE | GX2R_RESOURCE_USAGE_GPU_READ;
   for (unsigned i = 0; i < 2; ++i) {
      GX2RBuffer *buffer = &outline->vertices[i];
      *buffer = (GX2RBuffer){ .flags = flags, .elemSize = sizeof(OutlineVertex), .elemCount = capacity };
      if (!GX2RCreateBuffer(buffer)) {
         release(outline);
         return -2;
      }
   }
   *out = outline;
   return 0;
}

void horizon_gx2_outline_destroy(HorizonGx2Outline *outline)
{
   if (!outline) return;
   GX2DrawDone();
   release(outline);
}

static int draw_outline_ex(HorizonGx2Outline *outline, uint32_t target, const uint32_t rect[4],
                           const OutlineVertex *vertices, uint32_t count, uint32_t secondary_count,
                           const float fog_color[4], const float fog_ranges[4], bool depth_test)
{
   if (!outline || target > 1 || !rect || !rect[2] || !rect[3] || !vertices ||
       !count || count % 6 || secondary_count % 6 || secondary_count > count ||
       !fog_color || !fog_ranges) return -1;
   GX2RBuffer *buffer = &outline->vertices[target];
   if (count > buffer->elemCount) return -1;
   void *mapped = GX2RLockBufferEx(buffer, 0);
   if (!mapped) return -2;
   memcpy(mapped, vertices, count * sizeof(*vertices));
   GX2RUnlockBufferEx(buffer, 0);

   WHBGfxShaderGroup *shader = &outline->shader;
   GX2SetViewport(rect[0], rect[1], rect[2], rect[3], 0, 1);
   GX2SetScissor(rect[0], rect[1], rect[2], rect[3]);
   GX2SetShaderMode(shader->vertexShader->mode);
   GX2SetFetchShader(&shader->fetchShader);
   GX2SetVertexShader(shader->vertexShader);
   GX2SetPixelShader(shader->pixelShader);
   GX2SetPixelUniformReg(outline->fog_color_offset, 4, fog_color);
   GX2SetPixelUniformReg(outline->fog_ranges_offset, 4, fog_ranges);
   GX2RSetAttributeBuffer(buffer, 0, sizeof(OutlineVertex), 0);
   GX2SetCullOnlyControl(GX2_FRONT_FACE_CCW, FALSE, FALSE);
   GX2SetRasterizerClipControlEx(TRUE, TRUE, TRUE);
   GX2SetAlphaTest(FALSE, GX2_COMPARE_FUNC_ALWAYS, 0.0f);
   GX2SetColorControl(GX2_LOGIC_OP_COPY, 1, FALSE, TRUE);
   GX2SetTargetChannelMasks(GX2_CHANNEL_MASK_RGBA, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0);
   GX2SetBlendControl(GX2_RENDER_TARGET_0, GX2_BLEND_MODE_SRC_ALPHA, GX2_BLEND_MODE_INV_SRC_ALPHA,
                      GX2_BLEND_COMBINE_MODE_ADD, TRUE, GX2_BLEND_MODE_ONE,
                      GX2_BLEND_MODE_INV_SRC_ALPHA, GX2_BLEND_COMBINE_MODE_ADD);
   if (secondary_count) {
      GX2SetDepthOnlyControl(depth_test ? TRUE : FALSE, FALSE,
                             depth_test ? GX2_COMPARE_FUNC_LEQUAL : GX2_COMPARE_FUNC_ALWAYS);
      GX2DrawEx(GX2_PRIMITIVE_MODE_TRIANGLES, secondary_count, 0, 1);
   }
   if (count > secondary_count) {
      GX2SetDepthOnlyControl(depth_test ? TRUE : FALSE, depth_test ? TRUE : FALSE,
                             depth_test ? GX2_COMPARE_FUNC_LEQUAL : GX2_COMPARE_FUNC_ALWAYS);
      GX2DrawEx(GX2_PRIMITIVE_MODE_TRIANGLES, count - secondary_count, secondary_count, 1);
   }
   return 0;
}

int horizon_gx2_outline_draw(HorizonGx2Outline *outline, uint32_t target, const uint32_t rect[4],
                             const OutlineVertex *vertices, uint32_t count, uint32_t secondary_count,
                             const float fog_color[4], const float fog_ranges[4])
{
   return draw_outline_ex(outline, target, rect, vertices, count, secondary_count,
                          fog_color, fog_ranges, true);
}

int horizon_gx2_outline_draw_on_top(HorizonGx2Outline *outline, uint32_t target, const uint32_t rect[4],
                                    const OutlineVertex *vertices, uint32_t count,
                                    const float fog_color[4], const float fog_ranges[4])
{
   return draw_outline_ex(outline, target, rect, vertices, count, 0,
                          fog_color, fog_ranges, false);
}
