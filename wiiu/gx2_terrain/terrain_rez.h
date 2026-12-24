#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Latte (R6xx/R7xx) DB_SHADER_CONTROL bit definitions matching GFD byte 0x697
 * and Mesa r600_state.c:
 *   bit 0      : Z_EXPORT_ENABLE (0x01)
 *   bits 5..4  : Z_ORDER (0=LATE_Z, 1=EARLY_Z_THEN_LATE_Z, 2=RE_Z, 3=EARLY_Z_THEN_RE_Z)
 *   bit 6      : KILL_ENABLE (0x40)
 */
enum {
   HORIZON_DB_SHADER_Z_EXPORT_ENABLE         = 1u << 0,
   HORIZON_DB_SHADER_Z_ORDER_SHIFT           = 4u,
   HORIZON_DB_SHADER_Z_ORDER_MASK            = 3u << 4,
   HORIZON_DB_SHADER_Z_ORDER_LATE_Z          = 0u << 4,
   HORIZON_DB_SHADER_Z_ORDER_EARLY_THEN_LATE = 1u << 4,
   HORIZON_DB_SHADER_Z_ORDER_RE_Z            = 2u << 4,
   HORIZON_DB_SHADER_Z_ORDER_EARLY_THEN_RE_Z = 3u << 4,
   HORIZON_DB_SHADER_KILL_ENABLE             = 1u << 6,

   /* Stock terrain pixel shader (terrain.gsh): KILL_ENABLE | EARLY_Z_THEN_LATE_Z */
   HORIZON_DB_SHADER_STOCK_CUTOUT            = 0x50u,
   /* Verified Re-Z descriptor: KILL_ENABLE | EARLY_Z_THEN_RE_Z (Z_ORDER = 3) */
   HORIZON_DB_SHADER_REZ_CUTOUT              = 0x70u,
   /* Opaque terrain shader (terrain_opaque.gsh): pure Early-Z, KILL_ENABLE = 0 */
   HORIZON_DB_SHADER_OPAQUE_EARLY_Z          = 0x10u,
};

/* Mirror of WUT GX2CompareFunction values (verified via _Static_assert in terrain.c). */
enum {
   HORIZON_GX2_COMPARE_NEVER     = 0u,
   HORIZON_GX2_COMPARE_LESS      = 1u,
   HORIZON_GX2_COMPARE_EQUAL     = 2u,
   HORIZON_GX2_COMPARE_LEQUAL    = 3u,
   HORIZON_GX2_COMPARE_GREATER   = 4u,
   HORIZON_GX2_COMPARE_NOT_EQUAL = 5u,
   HORIZON_GX2_COMPARE_GEQUAL    = 6u,
   HORIZON_GX2_COMPARE_ALWAYS    = 7u,
};

typedef struct HorizonTerrainRezPassState {
   bool depth_test_enable;
   bool depth_write_enable;
   uint32_t depth_compare_func;
   bool alpha_test_enable;
   bool translucent;
   bool opaque_only;
   uint32_t db_shader_control;
} HorizonTerrainRezPassState;

/* Validate a stock pixel shader's DB_SHADER_CONTROL and compute its Re-Z value.
 * Rejects no-KILL shaders (e.g. opaque 0x10), depth-export shaders, already-ReZ
 * descriptors, or any unexpected control bits. */
static inline bool horizon_terrain_rez_patch_db_shader_control(uint32_t stock_ctrl,
                                                               uint32_t *out_ctrl)
{
   if (!out_ctrl) return false;
   if (stock_ctrl & HORIZON_DB_SHADER_Z_EXPORT_ENABLE) return false;
   if (!(stock_ctrl & HORIZON_DB_SHADER_KILL_ENABLE)) return false;
   if (stock_ctrl != HORIZON_DB_SHADER_STOCK_CUTOUT) return false;
   *out_ctrl = (stock_ctrl & ~HORIZON_DB_SHADER_Z_ORDER_MASK) |
               HORIZON_DB_SHADER_Z_ORDER_EARLY_THEN_RE_Z;
   return *out_ctrl == HORIZON_DB_SHADER_REZ_CUTOUT;
}

/* Verify that a candidate Re-Z register block matches stock byte-for-byte
 * outside DB_SHADER_CONTROL and transitions strictly 0x50 -> 0x70. */
static inline bool horizon_terrain_rez_regs_verified(const void *stock_regs,
                                                     const void *rez_regs,
                                                     size_t regs_size,
                                                     size_t db_offset,
                                                     uint32_t stock_db,
                                                     uint32_t rez_db)
{
   if (!stock_regs || !rez_regs || regs_size < sizeof(uint32_t) ||
       db_offset > regs_size - sizeof(uint32_t))
      return false;
   uint32_t expected_rez = 0;
   if (!horizon_terrain_rez_patch_db_shader_control(stock_db, &expected_rez) ||
       rez_db != expected_rez)
      return false;
   const uint8_t *a = (const uint8_t *)stock_regs;
   const uint8_t *b = (const uint8_t *)rez_regs;
   const size_t tail = db_offset + sizeof(uint32_t);
   if (db_offset > 0 && memcmp(a, b, db_offset) != 0) return false;
   if (tail < regs_size && memcmp(a + tail, b + tail, regs_size - tail) != 0) return false;
   return true;
}

/* Enforce Latte / R6xx-R7xx Re-Z pass-level safety requirements:
 *  - Depth test ON, depth write ON, compare == LEQUAL (NEVER NOT_EQUAL).
 *  - Fixed-function alpha test OFF (Mesa records R6xx/R7xx lockup with Re-Z + alpha test).
 *  - Never on translucent passes (blended / no-depth-write semantics).
 *  - Never on opaque-only passes (opaque already uses KILL=0 pure Early-Z 0x10).
 *  - Descriptor must carry verified DB_SHADER_CONTROL == 0x70. */
static inline bool horizon_terrain_rez_pass_eligible(const HorizonTerrainRezPassState *state)
{
   if (!state) return false;
   if (!state->depth_test_enable || !state->depth_write_enable) return false;
   if (state->depth_compare_func != HORIZON_GX2_COMPARE_LEQUAL) return false;
   if (state->alpha_test_enable) return false;
   if (state->translucent || state->opaque_only) return false;
   if (state->db_shader_control != HORIZON_DB_SHADER_REZ_CUTOUT) return false;
   return true;
}