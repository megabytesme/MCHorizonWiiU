#include "terrain.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <gx2/draw.h>
#include <gx2/event.h>
#include <gx2/registers.h>
#include <gx2/sampler.h>
#include <gx2/shaders.h>
#include <gx2/texture.h>
#include <gx2/utils.h>
#include <gx2r/buffer.h>
#include <gx2r/draw.h>
#include <whb/gfx.h>

extern const uint8_t _binary_hand_gsh_start[];
extern const uint8_t _binary_model_overlay_gsh_start[];
extern const uint8_t _binary_water_mask_gsh_start[];

typedef struct HandVertex {
   float position_light[4], uv[2];
   uint8_t color[4];
   int8_t normal[4];
} HandVertex;

_Static_assert(sizeof(HandVertex) == 32, "hand vertex ABI changed");
_Static_assert(offsetof(HandVertex, uv) == 16, "hand UV offset changed");
_Static_assert(offsetof(HandVertex, color) == 24, "hand color offset changed");
_Static_assert(offsetof(HandVertex, normal) == 28, "hand normal offset changed");

enum {
   DEPTH_TRIANGLE_VERTICES = 3,
   HAND_MAX_VERTICES = 4096 * 6,
   WORLD_MAX_VERTICES = 8192 * 4,
   PARTICLE_MAX_VERTICES = 2048 * 4,
   WORLD_PASS = 0,
   HAND_PASS = 1,
   PARTICLE_PASS = 2,
   WATER_MASK_PASS = 3,
   PASS_COUNT = WATER_MASK_PASS + 1,
   BUFFER_COUNT = 2 * PASS_COUNT,
};

typedef struct ModelShader {
   WHBGfxShaderGroup group;
   uint32_t vertex_uniforms[5];
   uint32_t pixel_uniforms[2];
   uint32_t hurt_uniform;
   uint32_t lightmap_slot, atlas_slot;
} ModelShader;

typedef struct HorizonGx2Hand {
   ModelShader base, overlays;
   WHBGfxShaderGroup water_mask;
   uint32_t water_mask_clip[4];
   /* Each pass retains its backing until WHB retires both outputs. */
   GX2RBuffer vertices[BUFFER_COUNT];
   bool share_uploads;
   const HandVertex *shared_sources[PASS_COUNT];
   uint32_t shared_counts[PASS_COUNT];
   GX2Sampler sampler;
} HorizonGx2Hand;

static bool uniform_offset(const GX2UniformVar *var, uint32_t *offset)
{
   if (!var || var->type != GX2_SHADER_VAR_TYPE_FLOAT4 || var->count != 1 || var->block >= 0)
      return false;
   *offset = var->offset;
   return true;
}

static bool sampler_slot(const GX2SamplerVar *vars, unsigned count, const char *name, uint32_t *out)
{
   for (unsigned i = 0; vars && i < count; ++i) {
      if (vars[i].type == GX2_SAMPLER_VAR_TYPE_SAMPLER_2D && vars[i].name &&
          !strcmp(vars[i].name, name)) {
         *out = vars[i].location;
         return true;
      }
   }
   return false;
}

static bool prepare_shader(ModelShader *model, bool overlays)
{
   WHBGfxShaderGroup *shader = &model->group;
   const uint8_t *binary = overlays ? _binary_model_overlay_gsh_start : _binary_hand_gsh_start;
   if (!WHBGfxLoadGFDShaderGroup(shader, 0, binary)) return false;
   GX2VertexShader *vs = shader->vertexShader;
   GX2PixelShader *ps = shader->pixelShader;
   if (!vs || !ps || vs->mode != GX2_SHADER_MODE_UNIFORM_REGISTER ||
       ps->mode != GX2_SHADER_MODE_UNIFORM_REGISTER) goto fail;
   const char *vertex_names[] = {"uClipX", "uClipY", "uClipZ", "uClipW", "uOptions"};
   const char *pixel_names[] = {"uFogColor", "uFogRanges"};
   for (unsigned i = 0; i < 5; ++i)
      if (!uniform_offset(GX2GetVertexUniformVar(vs, vertex_names[i]), &model->vertex_uniforms[i]))
         goto fail;
   for (unsigned i = 0; i < 2; ++i)
      if (!uniform_offset(GX2GetPixelUniformVar(ps, pixel_names[i]), &model->pixel_uniforms[i]))
         goto fail;
   if (overlays && !uniform_offset(GX2GetPixelUniformVar(ps, "uHurtOverlay"), &model->hurt_uniform))
      goto fail;
   if (!sampler_slot(vs->samplerVars, vs->samplerVarCount, "uLightmap", &model->lightmap_slot) ||
       !sampler_slot(ps->samplerVars, ps->samplerVarCount, "uAtlas", &model->atlas_slot) ||
       !WHBGfxInitShaderAttribute(shader, "aPositionLight", 0, offsetof(HandVertex, position_light), GX2_ATTRIB_FORMAT_FLOAT_32_32_32_32) ||
       !WHBGfxInitShaderAttribute(shader, "aUv", 0, offsetof(HandVertex, uv), GX2_ATTRIB_FORMAT_FLOAT_32_32) ||
       !WHBGfxInitShaderAttribute(shader, "aColor", 0, offsetof(HandVertex, color), GX2_ATTRIB_FORMAT_UNORM_8_8_8_8) ||
       !WHBGfxInitShaderAttribute(shader, "aNormal", 0, offsetof(HandVertex, normal), GX2_ATTRIB_FORMAT_SNORM_8_8_8_8) ||
       !WHBGfxInitFetchShader(shader)) goto fail;
   return true;

fail:
   WHBGfxFreeShaderGroup(shader);
   memset(model, 0, sizeof(*model));
   return false;
}

int horizon_gx2_hand_create(HorizonGx2Hand **out)
{
   if (!out) return -1;
   *out = NULL;
   HorizonGx2Hand *hand = calloc(1, sizeof(*hand));
   if (!hand) return -2;
   if (!prepare_shader(&hand->base, false)) {
      free(hand);
      return -3;
   }
   GX2InitSampler(&hand->sampler, GX2_TEX_CLAMP_MODE_CLAMP, GX2_TEX_XY_FILTER_MODE_POINT);
   *out = hand;
   return 0;
}

void horizon_gx2_hand_destroy(HorizonGx2Hand *hand)
{
   if (!hand) return;
   GX2DrawDone();
   for (unsigned i = 0; i < BUFFER_COUNT; ++i) {
      GX2RBuffer *buffer = &hand->vertices[i];
      if (GX2RBufferExists(buffer)) GX2RDestroyBufferEx(buffer, 0);
   }
   if (hand->overlays.group.vertexShader) WHBGfxFreeShaderGroup(&hand->overlays.group);
   if (hand->water_mask.vertexShader) WHBGfxFreeShaderGroup(&hand->water_mask);
   WHBGfxFreeShaderGroup(&hand->base.group);
   free(hand);
}

/* Called once per presented frame, after the preceding WHB finish. */
void horizon_gx2_hand_begin_frame(HorizonGx2Hand *hand, bool share_uploads)
{
   hand->share_uploads = share_uploads;
   if (share_uploads) memset(hand->shared_sources, 0, sizeof(hand->shared_sources));
}

static int upload(GX2RBuffer *buffer, const HandVertex *vertices, uint32_t count,
                  uint32_t first, uint32_t limit)
{
   const uint32_t needed = count + first;
   if (needed > buffer->elemCount) {
      uint32_t capacity = buffer->elemCount ? buffer->elemCount : 64;
      while (capacity < needed) capacity *= 2;
      if (capacity > limit + first) capacity = limit + first;
      GX2RBuffer replacement = {
         .flags = GX2R_RESOURCE_BIND_VERTEX_BUFFER | GX2R_RESOURCE_USAGE_CPU_WRITE |
                  GX2R_RESOURCE_USAGE_GPU_READ,
         .elemSize = sizeof(HandVertex), .elemCount = capacity,
      };
      if (!GX2RCreateBuffer(&replacement)) return -2;
      if (GX2RBufferExists(buffer)) GX2RDestroyBufferEx(buffer, 0);
      *buffer = replacement;
   }
   HandVertex *mapped = GX2RLockBufferEx(buffer, 0);
   if (!mapped) return -2;
   const HandVertex reset[DEPTH_TRIANGLE_VERTICES] = {
      {.position_light = {-1.0f, -1.0f, 1.0f, 0}},
      {.position_light = { 3.0f, -1.0f, 1.0f, 0}},
      {.position_light = {-1.0f,  3.0f, 1.0f, 0}},
   };
   if (first) memcpy(mapped, reset, sizeof(reset));
   memcpy(mapped + first, vertices, count * sizeof(*mapped));
   GX2RUnlockBufferEx(buffer, 0);
   return 0;
}

static int prepare_vertices(HorizonGx2Hand *hand, uint32_t target, uint32_t pass,
                            const HandVertex *vertices, uint32_t count, uint32_t first,
                            uint32_t limit, GX2RBuffer **prepared)
{
   GX2RBuffer *buffer = &hand->vertices[pass * 2 + (hand->share_uploads ? 0 : target)];
   if (hand->share_uploads && hand->shared_sources[pass]) {
      // The Rust model batches are immutable for both output callbacks.
      if (hand->shared_sources[pass] != vertices || hand->shared_counts[pass] != count)
         return -1;
   } else {
      const int result = upload(buffer, vertices, count, first, limit);
      if (result) return result;
      if (hand->share_uploads) {
         hand->shared_sources[pass] = vertices;
         hand->shared_counts[pass] = count;
      }
   }
   *prepared = buffer;
   return 0;
}

static bool prepare_water_mask(HorizonGx2Hand *hand)
{
   WHBGfxShaderGroup *shader = &hand->water_mask;
   if (!WHBGfxLoadGFDShaderGroup(shader, 0, _binary_water_mask_gsh_start)) return false;
   GX2VertexShader *vs = shader->vertexShader;
   GX2PixelShader *ps = shader->pixelShader;
   if (!vs || !ps || vs->mode != GX2_SHADER_MODE_UNIFORM_REGISTER ||
       ps->mode != GX2_SHADER_MODE_UNIFORM_REGISTER) goto fail;

   const char *names[] = {"uClipX", "uClipY", "uClipZ", "uClipW"};
   for (unsigned row = 0; row < 4; ++row)
      if (!uniform_offset(GX2GetVertexUniformVar(vs, names[row]), &hand->water_mask_clip[row]))
         goto fail;
   if (!WHBGfxInitShaderAttribute(shader, "aPosition", 0, offsetof(HandVertex, position_light),
                                   GX2_ATTRIB_FORMAT_FLOAT_32_32_32) ||
       !WHBGfxInitFetchShader(shader)) goto fail;
   return true;

fail:
   WHBGfxFreeShaderGroup(shader);
   memset(shader, 0, sizeof(*shader));
   return false;
}

int horizon_gx2_draw_water_mask(HorizonGx2Hand *hand, uint32_t target, const uint32_t rect[4],
                               HorizonGx2Terrain *terrain, const HandVertex *vertices,
                               uint32_t count, const float clip_rows[16])
{
   if (!hand || target > 1 || !rect || !rect[2] || !rect[3] || !terrain ||
       !vertices || !count || count % 4 || count > WORLD_MAX_VERTICES || !clip_rows) return -1;
   if (!hand->water_mask.vertexShader && !prepare_water_mask(hand)) return -3;
   GX2RBuffer *buffer;
   const int result = prepare_vertices(hand, target, WATER_MASK_PASS, vertices, count, 0,
                                       WORLD_MAX_VERTICES, &buffer);
   if (result) return result;

   WHBGfxShaderGroup *shader = &hand->water_mask;
   GX2SetViewport(rect[0], rect[1], rect[2], rect[3], 0, 1);
   GX2SetScissor(rect[0], rect[1], rect[2], rect[3]);
   GX2SetShaderMode(shader->vertexShader->mode);
   GX2SetFetchShader(&shader->fetchShader);
   GX2SetVertexShader(shader->vertexShader);
   GX2SetPixelShader(shader->pixelShader);
   for (unsigned row = 0; row < 4; ++row)
      GX2SetVertexUniformReg(hand->water_mask_clip[row], 4, clip_rows + 4 * row);
   GX2RSetAttributeBuffer(buffer, 0, sizeof(HandVertex), 0);
   GX2SetCullOnlyControl(GX2_FRONT_FACE_CCW, FALSE, FALSE);
   GX2SetRasterizerClipControlEx(TRUE, TRUE, TRUE);
   GX2SetAlphaTest(FALSE, GX2_COMPARE_FUNC_ALWAYS, 0.0f);
   GX2SetDepthOnlyControl(TRUE, TRUE, GX2_COMPARE_FUNC_LEQUAL);
   GX2SetTargetChannelMasks((GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0);
   horizon_gx2_terrain_draw_quads(terrain, count);
   GX2SetTargetChannelMasks(GX2_CHANNEL_MASK_RGBA, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0);
   return 0;
}

static int draw_models(HorizonGx2Hand *hand, uint32_t target, const uint32_t rect[4],
                       const GX2Texture *atlas, HorizonGx2Terrain *terrain,
                       const HandVertex *vertices, uint32_t count, const float clip_rows[16],
                       const float fog_color[4], const float fog_ranges[4], uint32_t nether,
                       uint32_t pass, const float *hurt_overlay)
{
   const uint32_t first_person = pass == HAND_PASS;
   const uint32_t limit = first_person ? HAND_MAX_VERTICES :
      pass == PARTICLE_PASS ? PARTICLE_MAX_VERTICES : WORLD_MAX_VERTICES;
   const uint32_t first = first_person ? DEPTH_TRIANGLE_VERTICES : 0;
   if (!hand || target > 1 || pass > PARTICLE_PASS || !rect || !rect[2] || !rect[3] ||
       !atlas || !atlas->surface.image || !terrain || !vertices || !count ||
       count % (first_person ? 6 : 4) || count > limit ||
       !clip_rows || !fog_color || !fog_ranges) return -1;
   GX2RBuffer *buffer;
   const int result = prepare_vertices(hand, target, pass, vertices, count, first, limit, &buffer);
   if (result) return result;

   ModelShader *model = &hand->base;
   if (hurt_overlay) {
      model = &hand->overlays;
      if (!model->group.vertexShader && !prepare_shader(model, true)) return -3;
   }
   WHBGfxShaderGroup *shader = &model->group;
   GX2SetViewport(rect[0], rect[1], rect[2], rect[3], 0, 1);
   GX2SetScissor(rect[0], rect[1], rect[2], rect[3]);
   GX2SetShaderMode(shader->vertexShader->mode);
   GX2SetFetchShader(&shader->fetchShader);
   GX2SetVertexShader(shader->vertexShader);
   GX2SetPixelShader(shader->pixelShader);
   for (unsigned row = 0; row < 4; ++row)
      GX2SetVertexUniformReg(model->vertex_uniforms[row], 4, clip_rows + 4 * row);
   GX2SetPixelUniformReg(model->pixel_uniforms[0], 4, fog_color);
   GX2SetPixelUniformReg(model->pixel_uniforms[1], 4, fog_ranges);
   if (hurt_overlay) GX2SetPixelUniformReg(model->hurt_uniform, 4, hurt_overlay);
   horizon_gx2_terrain_bind_lightmap(terrain, model->lightmap_slot);
   GX2SetPixelTexture(atlas, model->atlas_slot);
   GX2SetPixelSampler(&hand->sampler, model->atlas_slot);
   GX2RSetAttributeBuffer(buffer, 0, sizeof(HandVertex), 0);
   if (first_person) {
      GX2SetCullOnlyControl(GX2_FRONT_FACE_CCW, FALSE, FALSE);
   } else {
      /* The stock entity bias breaks ties with terrain; GX2 uses forward depth. */
      GX2SetPolygonOffset(-128.0f, 0.0f, -128.0f, 0.0f, 0.0f);
      GX2SetPolygonControl(GX2_FRONT_FACE_CCW, FALSE, FALSE, FALSE, GX2_POLYGON_MODE_TRIANGLE,
                           GX2_POLYGON_MODE_TRIANGLE, TRUE, TRUE, FALSE);
   }
   GX2SetRasterizerClipControlEx(TRUE, TRUE, TRUE);
   GX2SetAlphaTest(FALSE, GX2_COMPARE_FUNC_ALWAYS, 0.0f);
   GX2SetColorControl(GX2_LOGIC_OP_COPY, 1, FALSE, TRUE);

   float options[4] = {(float)(nether != 0), 0, 0, 0};
   if (first_person) {
      /* Clear the bound world depth without changing attachments or colour. */
      options[1] = 1.0f;
      GX2SetVertexUniformReg(model->vertex_uniforms[4], 4, options);
      GX2SetDepthOnlyControl(TRUE, TRUE, GX2_COMPARE_FUNC_ALWAYS);
      GX2SetTargetChannelMasks((GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                               (GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                               (GX2ChannelMask)0, (GX2ChannelMask)0);
      GX2DrawEx(GX2_PRIMITIVE_MODE_TRIANGLES, first, 0, 1);
      options[1] = 0.0f;
   }
   GX2SetVertexUniformReg(model->vertex_uniforms[4], 4, options);
   GX2SetDepthOnlyControl(TRUE, TRUE, GX2_COMPARE_FUNC_LEQUAL);
   GX2SetTargetChannelMasks(GX2_CHANNEL_MASK_RGBA, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0, (GX2ChannelMask)0,
                            (GX2ChannelMask)0, (GX2ChannelMask)0);
   GX2SetBlendControl(GX2_RENDER_TARGET_0, GX2_BLEND_MODE_SRC_ALPHA, GX2_BLEND_MODE_INV_SRC_ALPHA,
                      GX2_BLEND_COMBINE_MODE_ADD, TRUE, GX2_BLEND_MODE_ONE,
                      GX2_BLEND_MODE_INV_SRC_ALPHA, GX2_BLEND_COMBINE_MODE_ADD);
   if (first_person)
      GX2DrawEx(GX2_PRIMITIVE_MODE_TRIANGLES, count, first, 1);
   else
      horizon_gx2_terrain_draw_quads(terrain, count);
   return 0;
}

int horizon_gx2_draw_models(HorizonGx2Hand *hand, uint32_t target, const uint32_t rect[4],
                             const GX2Texture *atlas, HorizonGx2Terrain *terrain,
                             const HandVertex *vertices, uint32_t count, const float clip_rows[16],
                             const float fog_color[4], const float fog_ranges[4], uint32_t nether,
                             uint32_t pass)
{
   return draw_models(hand, target, rect, atlas, terrain, vertices, count,
                      clip_rows, fog_color, fog_ranges, nether, pass, NULL);
}

int horizon_gx2_draw_models_overlay(HorizonGx2Hand *hand, uint32_t target, const uint32_t rect[4],
                                     const GX2Texture *atlas, HorizonGx2Terrain *terrain,
                                     const HandVertex *vertices, uint32_t count, const float clip_rows[16],
                                     const float fog_color[4], const float fog_ranges[4], uint32_t nether,
                                     const float hurt_overlay[4])
{
   if (!hurt_overlay) return -1;
   return draw_models(hand, target, rect, atlas, terrain, vertices, count,
                      clip_rows, fog_color, fog_ranges, nether, WORLD_PASS, hurt_overlay);
}

int horizon_gx2_hand_draw(HorizonGx2Hand *hand, uint32_t target, const uint32_t rect[4],
                          const GX2Texture *atlas, HorizonGx2Terrain *terrain,
                          const HandVertex *vertices, uint32_t count, const float clip_rows[16],
                          const float fog_color[4], const float fog_ranges[4], uint32_t nether)
{
   return horizon_gx2_draw_models(hand, target, rect, atlas, terrain, vertices, count,
                                  clip_rows, fog_color, fog_ranges, nether, HAND_PASS);
}