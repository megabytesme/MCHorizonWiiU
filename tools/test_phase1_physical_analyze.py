#!/usr/bin/env python3
"""Unit tests for phase1_physical_analyze.py."""

import base64
import json
from pathlib import Path
import struct
import tempfile
import unittest

import gx2_profile
import phase1_physical_analyze as ppa


def write_synthetic_hzp(path: Path, *, capacity: int, count: int, total: int) -> None:
    header = gx2_profile.HEADER.pack(0x485A5033, 3, 1_000_000, gx2_profile.V3_ROW.size, capacity, count, total)
    rows = bytearray()
    n_u32 = gx2_profile.V3_ROW.size // 4
    start_seq = total - count
    for idx in range(count):
        vals = [0] * n_u32
        vals[0] = start_seq + idx
        vals[1] = 5  # playing
        vals[2] = 0
        vals[3] = (idx + 1) * 16_000
        vals[4] = 16_000
        vals[5] = 16_000
        rows.extend(struct.pack(f">{n_u32}I", *vals))
    path.write_bytes(header + bytes(rows))


def write_synthetic_serial(path: Path, *, omitted_passes: str = "0x0", extra_lines: list[str] | None = None) -> None:
    lines = [
        "00;01;00;000: Horizon Wii U startup: hosted game entry",
        "00;02;00;000: Horizon Wii U startup: hosted save barrier completed",
    ]
    if extra_lines:
        lines.extend(extra_lines)
    for idx, t_ms in enumerate((10000, 12000, 14000)):
        sec = 10 + idx * 2
        prefix = f"00;01;{sec:02d};000: "
        lines.extend([
            prefix + f"Horizon GX2 GPU span source=gx2-top-bottom hz=27000000 seq={100 + idx} tv_ticks=540000 drc_ticks=270000 valid=10 unpaired=0",
            prefix + f"Horizon Cafe cadence: t_ms={t_ms} phase=gameplay span_ms=2000.0 paired_hz=20.000 loops=40 built=40 tv=40 gamepad=40 paired=40 partial=0",
            prefix + f"Horizon Cafe pacing: t_ms={t_ms} samples=39 median_ms=50.00 p95_ms=55.00 p99_ms=60.00 max_ms=60.00",
            prefix + f"Horizon Cafe streaming: t_ms={t_ms} ticks=Some(40) flips=Some(40) meshed=0 uploaded=0 upload_bytes=0 tv_sections=180 gamepad_sections=180",
            prefix + f"Horizon Cafe wall game: t_ms={t_ms} game_ms=48.00 idle_ms=0.50 artwork_ms=1.00 other_ms=0.05 invalid_steps=0",
            prefix + f"Horizon Cafe wall render: t_ms={t_ms} redraw_ms=12.00 submit_ms=5.00 gx2_wait_ms=28.00 outside_game_ms=Some(0.40)",
            prefix + f"Horizon Cafe world: t_ms={t_ms} requested=75 effective=75 tv=1440x809 gamepad=641x360 surface_bytes=11378688 omitted_passes={omitted_passes}",
        ])
    lines.append("00;02;01;000: Horizon memory hosted.after_game_drop bulk_free=234880920 bulk_largest=234880896")
    with path.open("w", encoding="utf-8") as out:
        for seq, text in enumerate(lines, 1):
            b64 = base64.b64encode((text + "\r").encode("utf-8")).decode("ascii")
            out.write(json.dumps({
                "seq": seq,
                "time": "2026-12-05T00:00:00Z",
                "kind": "rx",
                "port": "COM6",
                "bytes": b64,
            }) + "\n")


class Phase1PhysicalAnalyzeTests(unittest.TestCase):
    def test_rejects_omitted_passes_0x200_and_ring_rollover(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            write_synthetic_serial(d / "serial-00000001.jsonl", omitted_passes="0x200")
            write_synthetic_hzp(d / "gx2-profile-session.hzp", capacity=4096, count=4096, total=4500)
            res = ppa.analyze_capture(d, "t1-stock", 1, 1000)
            self.assertFalse(res["passes_complete"])
            self.assertFalse(res["world_ok"])
            self.assertTrue(res["hzp_ring"]["rollover_detected"])
            self.assertEqual(res["hzp_ring"]["overwritten_frames"], 404)
            self.assertFalse(res["valid_acceptance_run"])

    def test_rejects_missing_activation_receipt_and_passes_valid_mem1(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            write_synthetic_serial(d / "serial-00000001.jsonl", omitted_passes="0x0")
            write_synthetic_hzp(d / "gx2-profile-session.hzp", capacity=4096, count=120, total=120)
            missing = ppa.analyze_capture(d, "t2-mem1-tv-cbdb", 1, 1000)
            self.assertEqual(missing["missing_markers"], ["mem1"])
            self.assertFalse(missing["valid_acceptance_run"])

            write_synthetic_serial(
                d / "serial-00000001.jsonl",
                omitted_passes="0x0",
                extra_lines=[
                    "00;01;05;000: Horizon GX2 MEM1: mode=tv_cbdb result=active foreground=1 tv_color=mem1 tv_depth=mem1"
                ],
            )
            valid = ppa.analyze_capture(d, "t2-mem1-tv-cbdb", 1, 1000)
            self.assertTrue(valid["valid_acceptance_run"])
            self.assertEqual(valid["gpu_spans"]["tv_median_ms"], 20.0)
            self.assertEqual(valid["gpu_spans"]["drc_median_ms"], 10.0)

    def test_real_rc70_atlas_control_flags_omitted_0x200_and_rollover(self) -> None:
        real_dir = Path(r"C:\dev\personal\MCHorizonWiiU-artifacts\physical-2026-12-04-atlas-control")
        if not real_dir.is_dir():
            self.skipTest("RC70 physical artifact dir not present")
        res = ppa.analyze_capture(real_dir, "t1-stock", 1, 9999999, gameplay_window=(26197, 30286))
        self.assertFalse(res["passes_complete"])
        self.assertIn("0x200", hex(res["matched_gameplay"]["resolution_and_coverage"]["omitted_passes"]))


if __name__ == "__main__":
    unittest.main()
