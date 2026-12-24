/* Host regression: cc -std=c11 -Wall -Wextra -Werror rez.c -o rez && ./rez */
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "../terrain_rez.h"

typedef struct MockPsRegs {
   uint32_t sq_pgm_resources_ps;
   uint32_t sq_pgm_exports_ps;
   uint32_t spi_ps_in_control_0;
   uint32_t spi_ps_in_control_1;
   uint32_t num_spi_ps_input_cntl;
   uint32_t spi_ps_input_cntls[32];
   uint32_t cb_shader_mask;
   uint32_t cb_shader_control;
   uint32_t db_shader_control;
   uint32_t spi_input_z;
} MockPsRegs;

_Static_assert(offsetof(MockPsRegs, db_shader_control) == 0x9c,
               "mock register block must mirror WUT GX2PixelShader.regs");

static void check_descriptor_bit_verification(void)
{
   uint32_t out = 0;
   assert(horizon_terrain_rez_patch_db_shader_control(0x50u, &out));
   assert(out == 0x70u);
   assert((out & HORIZON_DB_SHADER_KILL_ENABLE) != 0);
   assert((out & HORIZON_DB_SHADER_Z_EXPORT_ENABLE) == 0);
   assert(((out & HORIZON_DB_SHADER_Z_ORDER_MASK) >> HORIZON_DB_SHADER_Z_ORDER_SHIFT) == 3u);

   /* Exact register block match outside db_shader_control. */
   MockPsRegs stock = {0};
   stock.sq_pgm_resources_ps = 0x10000004u;
   stock.sq_pgm_exports_ps = 0x00000002u;
   stock.spi_ps_in_control_0 = 0x10000003u;
   stock.num_spi_ps_input_cntl = 3u;
   stock.spi_ps_input_cntls[0] = 0x00000080u;
   stock.spi_ps_input_cntls[1] = 0x0000008cu;
   stock.spi_ps_input_cntls[2] = 0x00000090u;
   stock.cb_shader_mask = 0x0000000fu;
   stock.cb_shader_control = 0x00000001u;
   stock.db_shader_control = HORIZON_DB_SHADER_STOCK_CUTOUT;
   stock.spi_input_z = 0x00000000u;

   MockPsRegs rez = stock;
   rez.db_shader_control = out;
   assert(horizon_terrain_rez_regs_verified(
      &stock, &rez, sizeof(stock), offsetof(MockPsRegs, db_shader_control),
      stock.db_shader_control, rez.db_shader_control));

   /* Negative control: mutation before db_shader_control must be rejected. */
   MockPsRegs bad_head = rez;
   bad_head.cb_shader_control ^= 1u;
   assert(!horizon_terrain_rez_regs_verified(
      &stock, &bad_head, sizeof(stock), offsetof(MockPsRegs, db_shader_control),
      stock.db_shader_control, bad_head.db_shader_control));

   /* Negative control: mutation after db_shader_control must be rejected. */
   MockPsRegs bad_tail = rez;
   bad_tail.spi_input_z = 1u;
   assert(!horizon_terrain_rez_regs_verified(
      &stock, &bad_tail, sizeof(stock), offsetof(MockPsRegs, db_shader_control),
      stock.db_shader_control, bad_tail.db_shader_control));

   /* Negative control: unpatched db_shader_control (0x50) must be rejected. */
   assert(!horizon_terrain_rez_regs_verified(
      &stock, &stock, sizeof(stock), offsetof(MockPsRegs, db_shader_control),
      stock.db_shader_control, stock.db_shader_control));
}

static void check_wrong_kill_and_invalid_control_rejection(void)
{
   uint32_t out = 0xdeadbeefu;
   /* Negative control: opaque_pixel (0x10, KILL_ENABLE=0) must be rejected. */
   assert(!horizon_terrain_rez_patch_db_shader_control(HORIZON_DB_SHADER_OPAQUE_EARLY_Z, &out));
   assert(out == 0xdeadbeefu);

   /* Negative control: no-KILL LATE_Z / RE_Z / EARLY_Z_THEN_RE_Z rejected. */
   assert(!horizon_terrain_rez_patch_db_shader_control(0x00u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0x20u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0x30u, &out));

   /* Negative control: Z_EXPORT_ENABLE (shader depth write) rejected. */
   assert(!horizon_terrain_rez_patch_db_shader_control(0x51u, &out));

   /* Negative control: non-stock Z_ORDER or already-ReZ or extra bits rejected. */
   assert(!horizon_terrain_rez_patch_db_shader_control(0x40u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0x60u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0x70u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0xd0u, &out));
   assert(!horizon_terrain_rez_patch_db_shader_control(0x50u, NULL));
}

static void check_pass_eligibility_and_exclusions(void)
{
   const HorizonTerrainRezPassState valid = {
      .depth_test_enable = true,
      .depth_write_enable = true,
      .depth_compare_func = HORIZON_GX2_COMPARE_LEQUAL,
      .alpha_test_enable = false,
      .translucent = false,
      .opaque_only = false,
      .db_shader_control = HORIZON_DB_SHADER_REZ_CUTOUT,
   };
   assert(horizon_terrain_rez_pass_eligible(&valid));
   assert(!horizon_terrain_rez_pass_eligible(NULL));

   /* Negative control: NOT_EQUAL depth writes MUST be excluded. */
   HorizonTerrainRezPassState not_equal = valid;
   not_equal.depth_compare_func = HORIZON_GX2_COMPARE_NOT_EQUAL;
   assert(!horizon_terrain_rez_pass_eligible(&not_equal));

   /* Negative control: every compare func other than LEQUAL is excluded. */
   const uint32_t excluded_funcs[] = {
      HORIZON_GX2_COMPARE_NEVER, HORIZON_GX2_COMPARE_LESS,
      HORIZON_GX2_COMPARE_EQUAL, HORIZON_GX2_COMPARE_GREATER,
      HORIZON_GX2_COMPARE_NOT_EQUAL, HORIZON_GX2_COMPARE_GEQUAL,
      HORIZON_GX2_COMPARE_ALWAYS, 99u,
   };
   for (size_t i = 0; i < sizeof(excluded_funcs) / sizeof(excluded_funcs[0]); ++i) {
      HorizonTerrainRezPassState s = valid;
      s.depth_compare_func = excluded_funcs[i];
      assert(!horizon_terrain_rez_pass_eligible(&s));
   }

   /* Negative control: fixed-function alpha testing MUST be excluded (R6xx/R7xx lockup). */
   HorizonTerrainRezPassState alpha_test = valid;
   alpha_test.alpha_test_enable = true;
   assert(!horizon_terrain_rez_pass_eligible(&alpha_test));

   /* Negative control: translucent pass MUST be excluded. */
   HorizonTerrainRezPassState translucent = valid;
   translucent.translucent = true;
   assert(!horizon_terrain_rez_pass_eligible(&translucent));

   /* Negative control: no-depth-write and no-depth-test passes MUST be excluded. */
   HorizonTerrainRezPassState no_zwrite = valid;
   no_zwrite.depth_write_enable = false;
   assert(!horizon_terrain_rez_pass_eligible(&no_zwrite));

   HorizonTerrainRezPassState no_ztest = valid;
   no_ztest.depth_test_enable = false;
   assert(!horizon_terrain_rez_pass_eligible(&no_ztest));

   /* Negative control: opaque-only pass stays on KILL=0 pure Early-Z (0x10). */
   HorizonTerrainRezPassState opaque_only = valid;
   opaque_only.opaque_only = true;
   assert(!horizon_terrain_rez_pass_eligible(&opaque_only));

   /* Negative control: wrong DB_SHADER_CONTROL (stock 0x50 or opaque 0x10) rejected. */
   HorizonTerrainRezPassState stock_ctrl = valid;
   stock_ctrl.db_shader_control = HORIZON_DB_SHADER_STOCK_CUTOUT;
   assert(!horizon_terrain_rez_pass_eligible(&stock_ctrl));

   HorizonTerrainRezPassState opaque_ctrl = valid;
   opaque_ctrl.db_shader_control = HORIZON_DB_SHADER_OPAQUE_EARLY_Z;
   assert(!horizon_terrain_rez_pass_eligible(&opaque_ctrl));
}

int main(void)
{
   check_descriptor_bit_verification();
   check_wrong_kill_and_invalid_control_rejection();
   check_pass_eligibility_and_exclusions();
   puts("GX2 Re-Z terrain descriptor & eligibility tests passed");
   return 0;
}