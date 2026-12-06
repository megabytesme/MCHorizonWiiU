#!/usr/bin/env python3
"""Analyze CPU frame-time spikes and sustained slowdown windows in Cafe HZP + serial captures."""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
from statistics import median
import sys

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import gx2_profile  # noqa: E402

STAGE_KEYS = (
    "input_ms",
    "idle_ms",
    "world_update_ms",
    "streaming_ms",
    "tick_ms",
    "entities_ms",
    "particles_ms",
    "hud_ms",
    "stage_artwork_ms",
    "terrain_upload_ms",
    "texture_upload_ms",
    "submit_tv_ms",
    "submit_drc_ms",
    "wait_flip_ms",
    "finish_present_ms",
    "terrain_wait_ms",
    "solid_terrain_tv_ms",
    "solid_terrain_drc_ms",
    "translucent_terrain_tv_ms",
    "translucent_terrain_drc_ms",
)

SERIAL_WINDOW_RE = re.compile(
    r"Horizon Cafe (cadence|pacing|streaming|CPU per frame|wall render): t_ms=(\d+) (.*)"
)


def percentile(sorted_values: list[float], pct: float) -> float | None:
    if not sorted_values:
        return None
    idx = min(len(sorted_values) - 1, max(0, int((len(sorted_values) * pct + 99.9999) // 100) - 1))
    return sorted_values[idx]


def parse_serial_windows(lines: list[str]) -> list[dict]:
    """Parse 2-second Horizon Cafe serial telemetry windows."""
    by_t: dict[int, dict] = {}
    for line in lines:
        m = SERIAL_WINDOW_RE.search(line)
        if not m:
            continue
        kind, t_ms, rest = m.group(1), int(m.group(2)), m.group(3)
        entry = by_t.setdefault(t_ms, {"t_ms": t_ms})
        entry[kind] = rest

    windows = []
    for t_ms in sorted(by_t):
        raw = by_t[t_ms]
        cad = raw.get("cadence", "")
        if "phase=gameplay" not in cad:
            continue
        pac = raw.get("pacing", "")
        cpu = raw.get("CPU per frame", "")
        str_ = raw.get("streaming", "")

        def grab_float(text: str, key: str) -> float | None:
            hit = re.search(rf"\b{key}=([0-9.]+)", text)
            return float(hit.group(1)) if hit else None

        def grab_int(text: str, key: str) -> int | None:
            hit = re.search(rf"\b{key}=(\d+)", text)
            return int(hit.group(1)) if hit else None

        windows.append({
            "t_ms": t_ms,
            "median_ms": grab_float(pac, "median_ms"),
            "p95_ms": grab_float(pac, "p95_ms"),
            "max_ms": grab_float(pac, "max_ms"),
            "redraw_ms": grab_float(cpu, "redraw_ms"),
            "submit_ms": grab_float(cpu, "submit_ms"),
            "gx2_wait_ms": grab_float(cpu, "gx2_wait_ms"),
            "meshed": grab_int(str_, "meshed"),
            "uploaded": grab_int(str_, "uploaded"),
        })
    return windows


def parse_gpu_spans_by_seq(lines: list[str]) -> dict[int, dict]:
    spans: dict[int, dict] = {}
    for line in lines:
        m = gx2_profile.GPU_SPAN.search(line)
        if not m:
            continue
        hz, seq, tv_ticks, drc_ticks = map(int, m.groups())
        if hz <= 0 or seq in spans:
            continue
        spans[seq] = {
            "tv_ms": round(tv_ticks * 1000.0 / hz, 3),
            "drc_ms": round(drc_ticks * 1000.0 / hz, 3),
        }
    return spans


def analyze_playing_frames(
    frames: list[dict],
    *,
    spike_threshold_ms: float = 80.0,
    elevated_bucket_ms: float = 28.0,
    bucket_ms: float = 5000.0,
) -> dict:
    """Attribute isolated frame spikes and sustained CPU slowdown windows."""
    playing = [f for f in frames if f.get("phase") == "playing"]
    if not playing:
        return {"playing_frames": 0, "isolated_spikes": [], "steady_vs_elevated": None}

    loops = sorted(f["loop_ms"] for f in playing)
    n_playing = len(loops)
    le_16_7 = sum(1 for v in loops if v <= 16.7)
    between_16_7_33_4 = sum(1 for v in loops if 16.7 < v <= 33.4)
    gt_33_4 = sum(1 for v in loops if v > 33.4)
    gaps = [
        playing[i]["start_ms"] - playing[i - 1]["start_ms"]
        for i in range(1, len(playing))
    ]
    isolated = []
    for i, f in enumerate(playing):
        gap = (f["start_ms"] - playing[i - 1]["start_ms"]) if i > 0 else f["loop_ms"]
        if f["loop_ms"] >= spike_threshold_ms or gap >= spike_threshold_ms:
            top = sorted(
                ((f.get(k) or 0.0, k[:-3]) for k in STAGE_KEYS if (f.get(k) or 0.0) >= 1.0),
                reverse=True,
            )[:5]
            isolated.append({
                "sequence": f["sequence"],
                "start_ms": round(f["start_ms"], 2),
                "loop_ms": round(f["loop_ms"], 2),
                "gap_ms": round(gap, 2),
                "terrain_upload_bytes": f.get("terrain_upload_bytes", 0),
                "section_draws": f.get("section_draws", 0),
                "top_stages": [{"stage": s, "ms": round(v, 2)} for v, s in top],
            })
    isolated.sort(key=lambda item: (-item["gap_ms"], -item["loop_ms"]))

    t0 = playing[0]["start_ms"]
    buckets: dict[int, list[dict]] = {}
    for f in playing:
        b = int((f["start_ms"] - t0) // bucket_ms)
        buckets.setdefault(b, []).append(f)

    steady_frames: list[dict] = []
    elevated_frames: list[dict] = []
    for b in sorted(buckets):
        fs = buckets[b]
        med_loop = median(f["loop_ms"] for f in fs)
        total_up = sum(f.get("terrain_upload_bytes") or 0 for f in fs)
        if total_up == 0 and med_loop < elevated_bucket_ms:
            steady_frames.extend(fs)
        elif total_up == 0 and med_loop >= elevated_bucket_ms:
            elevated_frames.extend(fs)

    steady_vs_elevated = None
    if steady_frames and elevated_frames:
        stage_deltas = []
        for k in ("loop_ms", *STAGE_KEYS):
            s_med = median(f.get(k) or 0.0 for f in steady_frames)
            e_med = median(f.get(k) or 0.0 for f in elevated_frames)
            if s_med >= 0.2 or e_med >= 0.2:
                stage_deltas.append({
                    "stage": k[:-3],
                    "steady_ms": round(s_med, 2),
                    "elevated_ms": round(e_med, 2),
                    "delta_ms": round(e_med - s_med, 2),
                    "ratio": round(e_med / s_med, 2) if s_med > 0.05 else None,
                })
        stage_deltas.sort(key=lambda r: (-r["delta_ms"], r["stage"]))
        steady_vs_elevated = {
            "steady_frame_count": len(steady_frames),
            "elevated_frame_count": len(elevated_frames),
            "steady_section_draws": median(f.get("section_draws") or 0 for f in steady_frames),
            "elevated_section_draws": median(f.get("section_draws") or 0 for f in elevated_frames),
            "steady_indices": median(f.get("indices") or 0 for f in steady_frames),
            "elevated_indices": median(f.get("indices") or 0 for f in elevated_frames),
            "stage_deltas": stage_deltas,
        }

    return {
        "playing_frames": len(playing),
        "frame_time_buckets": {
            "le_16_7ms": le_16_7,
            "le_16_7ms_pct": round(le_16_7 * 100.0 / n_playing, 1),
            "between_16_7_33_4ms": between_16_7_33_4,
            "between_16_7_33_4ms_pct": round(between_16_7_33_4 * 100.0 / n_playing, 1),
            "gt_33_4ms": gt_33_4,
            "gt_33_4ms_pct": round(gt_33_4 * 100.0 / n_playing, 1),
        },
        "loop_ms": {
            "median": round(median(loops), 2),
            "p95": round(percentile(loops, 95) or 0.0, 2),
            "p99": round(percentile(loops, 99) or 0.0, 2),
            "max": round(loops[-1], 2),
        },
        "max_gap_ms": round(max(gaps), 2) if gaps else 0.0,
        "isolated_spike_count": len(isolated),
        "top_isolated_spikes": isolated[:10],
        "steady_vs_elevated": steady_vs_elevated,
    }


def analyze_capture(capture_dir: Path) -> dict:
    hzp_path = capture_dir / "gx2-profile.hzp"
    _, frames = gx2_profile.read(hzp_path.read_bytes())
    hzp_report = analyze_playing_frames(frames)

    serial_windows: list[dict] = []
    gpu_spans: dict[int, dict] = {}
    if (capture_dir / "serial-00000001.jsonl").is_file():
        lines = list(gx2_profile.uwp_serial_lines(capture_dir, 0, 999_999_999))
        serial_windows = parse_serial_windows(lines)
        gpu_spans = parse_gpu_spans_by_seq(lines)

    no_upload_spikes = [
        w
        for w in serial_windows
        if (w.get("meshed") == 0 and w.get("uploaded") == 0)
        and ((w.get("redraw_ms") or 0.0) >= 12.0 or (w.get("submit_ms") or 0.0) >= 12.0)
    ]

    return {
        "capture": capture_dir.name,
        "hzp": hzp_report,
        "serial_gameplay_windows": len(serial_windows),
        "no_upload_cpu_spike_windows": no_upload_spikes,
        "gpu_span_samples": len(gpu_spans),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", nargs="+", type=Path, help="Capture directories containing gx2-profile.hzp")
    args = parser.parse_args(argv)
    results = [analyze_capture(c) for c in args.captures]
    print(json.dumps(results, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
