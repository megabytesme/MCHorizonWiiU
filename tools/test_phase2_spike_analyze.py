#!/usr/bin/env python3
"""Unit tests for phase2_spike_analyze.py."""

import unittest

import phase2_spike_analyze as spike_mod


class SpikeAnalyzeTests(unittest.TestCase):
    def test_parse_serial_windows_flags_no_upload_cpu_spike(self) -> None:
        lines = [
            "00;03;16;917: Horizon Cafe cadence: t_ms=73361 phase=gameplay span_ms=2055.8 paired_hz=23.349 loops=48 built=48 tv=48 gamepad=48 paired=48 partial=0",
            "00;03;16;924: Horizon Cafe pacing: t_ms=73361 samples=47 median_ms=37.24 p95_ms=64.06 p99_ms=72.58 max_ms=72.58",
            "00;03;16;925: Horizon Cafe streaming: t_ms=73361 ticks=Some(39) flips=Some(48) meshed=0 uploaded=0 upload_bytes=0 tv_sections=210 gamepad_sections=210",
            "00;03;16;926: Horizon Cafe CPU per frame: t_ms=73361 redraw_ms=5.50 submit_ms=6.50 gx2_wait_ms=23.89 hud_wait_ms=0.00",
            "00;03;18;940: Horizon Cafe cadence: t_ms=75384 phase=gameplay span_ms=2022.9 paired_hz=15.819 loops=32 built=32 tv=32 gamepad=32 paired=32 partial=0",
            "00;03;18;941: Horizon Cafe pacing: t_ms=75384 samples=31 median_ms=63.50 p95_ms=74.48 p99_ms=76.97 max_ms=76.97",
            "00;03;18;942: Horizon Cafe streaming: t_ms=75384 ticks=Some(42) flips=Some(32) meshed=0 uploaded=0 upload_bytes=0 tv_sections=210 gamepad_sections=210",
            "00;03;18;943: Horizon Cafe CPU per frame: t_ms=75384 redraw_ms=19.15 submit_ms=17.00 gx2_wait_ms=23.75 hud_wait_ms=0.00",
        ]
        windows = spike_mod.parse_serial_windows(lines)
        self.assertEqual(len(windows), 2)
        self.assertEqual(windows[1]["t_ms"], 75384)
        self.assertEqual(windows[1]["redraw_ms"], 19.15)
        self.assertEqual(windows[1]["submit_ms"], 17.00)

    def test_analyze_playing_frames_steady_vs_elevated_and_isolated(self) -> None:
        frames = []
        t = 1000.0
        # 5s steady bucket
        for seq in range(10):
            frames.append({
                "sequence": seq,
                "phase": "playing",
                "start_ms": t,
                "loop_ms": 33.0,
                "tick_ms": 3.5,
                "submit_tv_ms": 4.5,
                "submit_drc_ms": 16.0,
                "terrain_wait_ms": 14.5,
                "terrain_upload_bytes": 0,
                "section_draws": 388,
                "indices": 964392,
            })
            t += 33.0
        # 5s elevated bucket (t + 5000)
        t = 6500.0
        for seq in range(10, 20):
            loop = 120.0 if seq == 15 else 60.0
            frames.append({
                "sequence": seq,
                "phase": "playing",
                "start_ms": t,
                "loop_ms": loop,
                "tick_ms": 45.0 if seq == 15 else 11.0,
                "submit_tv_ms": 10.5,
                "submit_drc_ms": 22.0,
                "terrain_wait_ms": 15.5,
                "terrain_upload_bytes": 0,
                "section_draws": 388,
                "indices": 964392,
            })
            t += loop

        res = spike_mod.analyze_playing_frames(frames, elevated_bucket_ms=50.0)
        self.assertEqual(res["playing_frames"], 20)
        self.assertEqual(res["frame_time_buckets"]["between_16_7_33_4ms"], 10)
        self.assertEqual(res["frame_time_buckets"]["gt_33_4ms"], 10)
        self.assertGreaterEqual(res["isolated_spike_count"], 1)
        sve = res["steady_vs_elevated"]
        self.assertIsNotNone(sve)
        self.assertEqual(sve["steady_section_draws"], 388)
        self.assertEqual(sve["elevated_section_draws"], 388)
        top_stages = {d["stage"]: d for d in sve["stage_deltas"]}
        self.assertGreater(top_stages["tick"]["delta_ms"], 5.0)
        self.assertGreater(top_stages["submit_tv"]["delta_ms"], 5.0)


if __name__ == "__main__":
    unittest.main()
