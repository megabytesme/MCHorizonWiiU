#!/usr/bin/env python3
"""Unit tests for phase2_code_heap_audit.py."""

import unittest

import phase2_code_heap_audit as audit_mod


class CodeHeapAuditTests(unittest.TestCase):
    def test_calibrated_against_physical_opt2_160_2200_receipt(self) -> None:
        # Exact values from build-opt2/code-heap.json (w1-t3-opt2-160-2200)
        opt2_report = {
            "estimated_text_allocation_bytes": 52_840_384,
            "estimated_relocation_allocation_bytes": 8_197_312,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 6_052_608,
        }
        res = audit_mod.audit_code_heap_report(opt2_report)
        self.assertEqual(res.calibrated_needed_bytes, 0x04020000)
        self.assertEqual(res.true_physical_headroom_bytes, -143_424)
        self.assertFalse(res.passes_headroom_gate)

    def test_oz_passes_4mib_physical_headroom_gate(self) -> None:
        # Exact values from build-oz/code-heap.json
        oz_report = {
            "estimated_text_allocation_bytes": 46_992_512,
            "estimated_relocation_allocation_bytes": 7_772_160,
            "observed_pre_relocation_overhead_bytes": 6_208,
            "observed_contiguous_bytes": 67_096_512,
            "remaining_bytes": 12_325_632,
        }
        res = audit_mod.audit_code_heap_report(oz_report)
        self.assertEqual(res.true_physical_headroom_bytes, 6_129_600)
        self.assertTrue(res.passes_headroom_gate)

    def test_parse_crate_from_symbol_and_nm_diff(self) -> None:
        oz_nm = (
            "00000000 00000100 T _RNvMs_Cs123_12horizon_core4math3foo\n"
            "00000100 00000200 t _ZN21horizon_client_render4draw3barE\n"
        )
        opt2_nm = (
            "00000000 00000180 T _RNvMs_Cs123_12horizon_core4math3foo\n"
            "00000180 00000800 t _ZN21horizon_client_render4draw3barE\n"
        )
        _, oz_c = audit_mod.parse_nm_text_sizes(oz_nm)
        _, opt2_c = audit_mod.parse_nm_text_sizes(opt2_nm)
        diff = audit_mod.diff_crate_sizes(oz_c, opt2_c)
        self.assertEqual(diff[0]["crate"], "horizon_client_render")
        self.assertEqual(diff[0]["delta_bytes"], 0x600)
        self.assertEqual(diff[1]["crate"], "horizon_core")
        self.assertEqual(diff[1]["delta_bytes"], 0x80)


if __name__ == "__main__":
    unittest.main()
