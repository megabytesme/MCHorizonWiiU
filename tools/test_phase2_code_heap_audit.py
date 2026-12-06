#!/usr/bin/env python3
"""Unit tests for the recalibrated Phase 2/3 Wii U donor code-heap auditor."""

import sys
from pathlib import Path
import unittest

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import phase2_code_heap_audit as audit_mod


class CodeHeapAuditTests(unittest.TestCase):
    def test_phase2_opt2_physical_usb_mic_failure_is_rejected(self) -> None:
        # Exact values from /var/tmp/antigravity-phase2-20261205/build-opt2/code-heap.json
        # Physical result (p2-t5-opt2-boot-fail): FAILED in LiSetupOneRPL(usb_mic) (-470084)
        # with `used 482:67065536, free 1:30976, needed 32896` -> 1,920 B shortfall at [80/84].
        phase2_opt2 = {
            "expanded_executable_bytes": 47_424_764,
            "estimated_text_allocation_bytes": 47_424_768,
            "estimated_relocation_allocation_bytes": 7_799_552,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 11_865_984,
        }
        res = audit_mod.audit_code_heap_report(phase2_opt2)
        self.assertEqual(res.schema_mode, "all_executable_sections")
        self.assertEqual(res.delta_executable_vs_phase2_oz_bytes, 414_912)
        self.assertEqual(res.delta_footprint_vs_phase2_oz_bytes, 439_104)
        self.assertEqual(res.usb_mic_failure_margin_bytes, -1_920)
        self.assertEqual(res.true_physical_headroom_bytes, -439_104)
        self.assertFalse(res.passes_headroom_gate)
        self.assertEqual(
            audit_mod.stepwise_FirstFailure_cos_xml_bytes(-res.usb_mic_failure_margin_bytes),
            0x04020000,
        )

    def test_phase2_oz_booted_anchor_passes_with_zero_uncalibrated_margin(self) -> None:
        # Exact values from /var/tmp/antigravity-phase2-20261205/build-oz/code-heap.json
        # Physical result (p2-t1-control .. p2-t7): BOOTED.
        phase2_oz = {
            "expanded_executable_bytes": 47_009_852,
            "estimated_text_allocation_bytes": 47_009_920,
            "estimated_relocation_allocation_bytes": 7_775_296,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 12_305_088,
        }
        res = audit_mod.audit_code_heap_report(phase2_oz)
        self.assertEqual(res.delta_executable_vs_phase2_oz_bytes, 0)
        self.assertEqual(res.delta_footprint_vs_phase2_oz_bytes, 0)
        self.assertEqual(res.true_physical_headroom_bytes, 0)
        self.assertEqual(res.upper_bound_physical_headroom_bytes, 437_184)
        self.assertTrue(res.passes_headroom_gate)

        # Requiring a strict 64 KiB margin below phase2-oz must reject phase2-oz itself
        # and accept a build >= 64 KiB smaller in both .text and total RPX footprint.
        strict_oz = audit_mod.audit_code_heap_report(phase2_oz, min_headroom_bytes=65_536)
        self.assertFalse(strict_oz.passes_headroom_gate)

        shrunk_candidate = {
            "expanded_executable_bytes": 47_009_852 - 131_072,
            "estimated_text_allocation_bytes": 47_009_920 - 131_072,
            "estimated_relocation_allocation_bytes": 7_775_296,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 12_305_088 + 131_072,
        }
        strict_shrunk = audit_mod.audit_code_heap_report(shrunk_candidate, min_headroom_bytes=65_536)
        self.assertEqual(strict_shrunk.true_physical_headroom_bytes, 131_072)
        self.assertTrue(strict_shrunk.passes_headroom_gate)

    def test_any_uncalibrated_growth_above_phase2_oz_is_rejected(self) -> None:
        # Even +64 B above phase2-oz enters the unmeasured [81..84] (uvc/uvd/vpadbase/vpad)
        # band between phase2-oz and usb_mic failure, so it MUST NOT pass without hardware proof.
        uncalibrated = {
            "expanded_executable_bytes": 47_009_852 + 64,
            "estimated_text_allocation_bytes": 47_009_920 + 64,
            "estimated_relocation_allocation_bytes": 7_775_296,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 12_305_088 - 64,
        }
        res = audit_mod.audit_code_heap_report(uncalibrated)
        self.assertEqual(res.true_physical_headroom_bytes, -64)
        self.assertGreater(res.usb_mic_failure_margin_bytes, 0)
        self.assertFalse(res.passes_headroom_gate)

    def test_phase1_oz_and_phase1_opt2_main_text_only_schema(self) -> None:
        # Exact values from wiiu/builder/rpx.py (`declared_text_bytes` schema)
        phase1_oz = {
            "expanded_executable_bytes": 46_992_404,
            "declared_text_bytes": 46_992_416,
            "estimated_text_allocation_bytes": 46_992_512,
            "estimated_relocation_allocation_bytes": 7_772_160,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 12_325_632,
        }
        oz_res = audit_mod.audit_code_heap_report(phase1_oz)
        self.assertEqual(oz_res.schema_mode, "main_text_only")
        self.assertEqual(oz_res.true_physical_headroom_bytes, 16_832)
        self.assertTrue(oz_res.passes_headroom_gate)

        phase1_opt2 = {
            "expanded_executable_bytes": 52_840_300,
            "declared_text_bytes": 52_840_320,
            "estimated_text_allocation_bytes": 52_840_384,
            "estimated_relocation_allocation_bytes": 8_197_312,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 6_052_608,
        }
        opt2_res = audit_mod.audit_code_heap_report(phase1_opt2)
        self.assertEqual(opt2_res.schema_mode, "main_text_only")
        self.assertLess(opt2_res.true_physical_headroom_bytes, -6_000_000)
        self.assertFalse(opt2_res.passes_headroom_gate)
        # At nn_uds [56/84], single-allocation shortfall was 32,896 - 24,512 = 8,384 B -> 0x04020000
        self.assertEqual(audit_mod.stepwise_FirstFailure_cos_xml_bytes(8_384), 0x04020000)

    def test_parse_crate_handles_generic_v0_instantiations_and_legacy_symbols(self) -> None:
        oz_nm = (
            "00000000 00000100 T _RNvMs_Cs123_12horizon_core4math3foo\n"
            "00000100 00000274 t _RINvNtCs6vr_4core3ptr9drop_glueNtCs7pY_14horizon_client4GameECslrq_25horizon_wiiu_loading_host\n"
            "00000374 00000200 t _ZN21horizon_client_render4draw3barE\n"
        )
        opt2_nm = (
            "00000000 00000180 T _RNvMs_Cs999_12horizon_core4math3foo\n"
            "00000180 000029a8 t _RINvNtCs6vr_4core3ptr9drop_glueNtCs7pY_14horizon_client4GameECsjD3_25horizon_wiiu_loading_host\n"
            "00002b28 00000800 t _ZN21horizon_client_render4draw3barE\n"
        )
        _, oz_def = audit_mod.parse_nm_text_sizes(oz_nm, use_instantiating=False)
        _, opt2_def = audit_mod.parse_nm_text_sizes(opt2_nm, use_instantiating=False)
        self.assertEqual(oz_def["core"], 0x274)
        self.assertEqual(opt2_def["core"], 0x29A8)

        _, oz_inst = audit_mod.parse_nm_text_sizes(oz_nm, use_instantiating=True)
        _, opt2_inst = audit_mod.parse_nm_text_sizes(opt2_nm, use_instantiating=True)
        self.assertEqual(oz_inst["horizon_wiiu_loading_host"], 0x274)
        self.assertEqual(opt2_inst["horizon_wiiu_loading_host"], 0x29A8)

        diff = audit_mod.diff_crate_sizes(oz_inst, opt2_inst)
        self.assertEqual(diff[0]["crate"], "horizon_wiiu_loading_host")
        self.assertEqual(diff[0]["delta_bytes"], 0x29A8 - 0x274)


if __name__ == "__main__":
    unittest.main()
