#!/usr/bin/env python3
"""Analyze and compare bounded physical Wii U captures for Phase 1 qualification."""

import argparse
import json
from pathlib import Path
import re
from statistics import median
import sys

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import gx2_physical_report  # noqa: E402
import gx2_profile  # noqa: E402


EXPECTED_WORLD = {
    "requested": 75,
    "effective": 75,
    "tv": "1440x809",
    "gamepad": "641x360",
    "surface_bytes": 11378688,
    "omitted_passes": 0,
}

PHASE1_MARKER_PATTERNS = {
    "mem1": re.compile(r"Horizon GX2 MEM1: mode=\S+ result=active\b"),
    "grouped_opaque": re.compile(r"Horizon GX2 grouped opaque state: grouped=1 opaque_shader=1\b"),
    "opaque_backcull": re.compile(r"Horizon GX2 grouped opaque state:.*\bopaque_backcull=1\b"),
    "tiled_atlas": re.compile(r"Horizon GX2 tiled terrain atlas active: mode=1d_thin1\b"),
    "visgraph_cull": re.compile(r"Horizon GX2 visgraph culling enabled: mode=connectivity_only\b"),
    "world_setup_flush": re.compile(r"Horizon GX2 world-setup flush: active\b"),
    "tv_post_submit_flush": re.compile(r"Horizon GX2 TV post-submit flush: active\b"),
    "core_pin": re.compile(r"Horizon Cafe core pinning enabled:"),
    "worker_observe": re.compile(r"Horizon Cafe worker observe role="),
    "forward_stream": re.compile(r"Horizon Cafe forward-cone .* enabled:"),
}

ARM_REQUIRED = {
    "t1-stock": (),
    "t2-mem1-tv-cbdb": ("mem1",),
    "t3-opt2": (),
    "t4-grouped-opaque-only": ("grouped_opaque",),
    "t5-grouped-opaque-backcull": ("grouped_opaque", "opaque_backcull"),
    "t6-tiled-atlas": ("tiled_atlas",),
    "t7-visgraph-cull": ("visgraph_cull",),
    "t8-flushes": ("world_setup_flush", "tv_post_submit_flush"),
    "t9-cpu-affinity": ("core_pin", "worker_observe"),
    "t10-combined": (),
    "forward-stream": ("forward_stream",),
}

GPU_SPAN_RE = re.compile(
    r"Horizon GX2 GPU span source=gx2-top-bottom hz=(\d+) seq=(\d+) tv_ticks=(\d+) drc_ticks=(\d+)\b"
)


def read_serial_text_lines(capture_dir: Path, first_seq: int, last_seq: int) -> list[str]:
    return list(gx2_profile.uwp_serial_lines(capture_dir, first_seq, last_seq))


def detect_rollover(hzp_path: Path) -> dict:
    if not hzp_path.is_file():
        return {"present": False, "rollover_detected": None, "playing_rollover_detected": None}
    raw = hzp_path.read_bytes()
    _, version, _, _, capacity, count, total = gx2_profile.HEADER.unpack_from(raw)
    _, frames = gx2_profile.read(raw)
    overwritten = total - count
    playing = [f for f in frames if f["phase"] == "playing"]
    first_phase = frames[0]["phase"] if frames else None
    playing_rollover = overwritten > 0 and first_phase not in ("night", "loading")
    return {
        "present": True,
        "version": version,
        "capacity": capacity,
        "count": count,
        "total": total,
        "overwritten_frames": overwritten,
        "first_retained_phase": first_phase,
        "rollover_detected": overwritten > 0,
        "playing_rollover_detected": playing_rollover,
        "playing_frames_retained": len(playing),
    }


def parse_gpu_spans(lines: list[str]) -> dict:
    tv_ms, drc_ms, total_ms = [], [], []
    seen_seqs = set()
    for line in lines:
        m = GPU_SPAN_RE.search(line)
        if not m:
            continue
        hz, seq, tv_ticks, drc_ticks = map(int, m.groups())
        if seq in seen_seqs or hz <= 0:
            continue
        seen_seqs.add(seq)
        tv = tv_ticks * 1000.0 / hz
        drc = drc_ticks * 1000.0 / hz
        tv_ms.append(tv)
        drc_ms.append(drc)
        total_ms.append(tv + drc)
    if not total_ms:
        return {"samples": 0, "tv_median_ms": None, "drc_median_ms": None, "total_median_ms": None}
    return {
        "samples": len(total_ms),
        "tv_median_ms": round(median(tv_ms), 3),
        "drc_median_ms": round(median(drc_ms), 3),
        "total_median_ms": round(median(total_ms), 3),
    }


def analyze_capture(
    capture_dir: Path,
    arm: str,
    serial_first_seq: int,
    serial_last_seq: int,
    gameplay_window: tuple[int, int] | None = None,
    expect: tuple[str, ...] | None = None,
) -> dict:
    if arm not in ARM_REQUIRED:
        raise ValueError(f"unknown arm {arm!r}")
    lines = read_serial_text_lines(capture_dir, serial_first_seq, serial_last_seq)
    session = gx2_physical_report.read_session(lines)

    if gameplay_window is None:
        gp_windows = [
            w for w in session["cafe_windows"]
            if w.get("cadence", {}).get("phase") == "gameplay"
            and w.get("cadence", {}).get("paired", 0) > 0
            and w.get("streaming", {}).get("tv_sections", 0) > 0
        ]
        if not gp_windows:
            raise ValueError("no paired gameplay Cafe windows found")
        gameplay_window = (gp_windows[0]["session_ms"], gp_windows[-1]["session_ms"])

    matched = gx2_physical_report.matched_windows(
        session["cafe_windows"], gameplay_window[0], gameplay_window[1], phase="gameplay"
    )
    world = matched["resolution_and_coverage"]
    world_ok = all(world.get(k) == v for k, v in EXPECTED_WORLD.items())

    active_markers = {
        key for key, pat in PHASE1_MARKER_PATTERNS.items()
        if any(pat.search(line) for line in lines)
    }
    required = set(expect if expect is not None else ARM_REQUIRED[arm])
    missing_markers = sorted(required - active_markers)
    unexpected_markers = (
        sorted(active_markers - required) if arm != "t10-combined" or expect is not None else []
    )

    mem = session.get("memory_after_game_drop", {})
    bulk_free_ok = mem.get("bulk_free") == 234880920
    save_ok = "hosted save barrier completed" in session.get("guest_elapsed_milestones_ms", {})

    hzp_info = detect_rollover(capture_dir / "gx2-profile-session.hzp")
    gpu_info = parse_gpu_spans(lines)

    valid = (
        world_ok
        and not missing_markers
        and not unexpected_markers
        and bulk_free_ok
        and save_ok
        and hzp_info.get("playing_rollover_detected") is False
    )

    return {
        "arm": arm,
        "capture_dir": str(capture_dir),
        "valid_acceptance_run": valid,
        "world_ok": world_ok,
        "passes_complete": world.get("omitted_passes") == 0,
        "active_markers": sorted(active_markers),
        "missing_markers": missing_markers,
        "unexpected_markers": unexpected_markers,
        "bulk_free_ok": bulk_free_ok,
        "save_barrier_ok": save_ok,
        "hzp_ring": hzp_info,
        "matched_gameplay": matched,
        "gpu_spans": gpu_info,
    }


def compare_runs(control: dict, trial: dict) -> dict:
    ctrl_gp = control["matched_gameplay"]
    tr_gp = trial["matched_gameplay"]
    ctrl_wall = ctrl_gp["wall_ms_per_iteration"]
    tr_wall = tr_gp["wall_ms_per_iteration"]

    def delta(a, b):
        return None if a is None or b is None else round(b - a, 3)

    ctrl_fps = ctrl_gp["paired_per_second"]
    tr_fps = tr_gp["paired_per_second"]
    fps_delta = round(tr_fps - ctrl_fps, 3)
    fps_pct = round((tr_fps - ctrl_fps) * 100.0 / ctrl_fps, 2) if ctrl_fps else None

    return {
        "control_arm": control["arm"],
        "trial_arm": trial["arm"],
        "both_valid": control["valid_acceptance_run"] and trial["valid_acceptance_run"],
        "control_sections_tv": ctrl_gp["section_ranges"]["tv_sections"],
        "trial_sections_tv": tr_gp["section_ranges"]["tv_sections"],
        "paired_fps_control": ctrl_fps,
        "paired_fps_trial": tr_fps,
        "paired_fps_delta": fps_delta,
        "paired_fps_pct": fps_pct,
        "frame_median_ms_delta": delta(
            ctrl_gp["median_of_window_pacing_ms"]["median_ms"],
            tr_gp["median_of_window_pacing_ms"]["median_ms"],
        ),
        "tps_delta": delta(ctrl_gp["integrated_server_tps"], tr_gp["integrated_server_tps"]),
        "cpu_redraw_ms_delta": delta(ctrl_wall.get("redraw_ms"), tr_wall.get("redraw_ms")),
        "cpu_submit_ms_delta": delta(ctrl_wall.get("submit_ms"), tr_wall.get("submit_ms")),
        "cpu_gx2_wait_ms_delta": delta(ctrl_wall.get("gx2_wait_ms"), tr_wall.get("gx2_wait_ms")),
        "cpu_game_ms_delta": delta(ctrl_wall.get("game_ms"), tr_wall.get("game_ms")),
        "gpu_tv_median_ms_delta": delta(
            control["gpu_spans"]["tv_median_ms"], trial["gpu_spans"]["tv_median_ms"]
        ),
        "gpu_drc_median_ms_delta": delta(
            control["gpu_spans"]["drc_median_ms"], trial["gpu_spans"]["drc_median_ms"]
        ),
        "gpu_total_median_ms_delta": delta(
            control["gpu_spans"]["total_median_ms"], trial["gpu_spans"]["total_median_ms"]
        ),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    inspect_p = sub.add_parser("inspect")
    inspect_p.add_argument("capture_dir", type=Path)
    inspect_p.add_argument("--arm", required=True, choices=sorted(ARM_REQUIRED))
    inspect_p.add_argument("--serial-first-seq", type=int, default=1)
    inspect_p.add_argument("--serial-last-seq", type=int, default=99999999)
    inspect_p.add_argument("--gameplay-window", type=int, nargs=2)
    inspect_p.add_argument("--expect", nargs="*", default=None)

    cmp_p = sub.add_parser("compare")
    cmp_p.add_argument("control_dir", type=Path)
    cmp_p.add_argument("trial_dir", type=Path)
    cmp_p.add_argument("--control-arm", default="t1-stock", choices=sorted(ARM_REQUIRED))
    cmp_p.add_argument("--trial-arm", required=True, choices=sorted(ARM_REQUIRED))
    cmp_p.add_argument("--serial-first-seq", type=int, default=1)
    cmp_p.add_argument("--serial-last-seq", type=int, default=99999999)

    args = parser.parse_args()
    if args.cmd == "inspect":
        win = tuple(args.gameplay_window) if args.gameplay_window else None
        exp = tuple(args.expect) if args.expect is not None else None
        res = analyze_capture(
            args.capture_dir, args.arm, args.serial_first_seq, args.serial_last_seq, win, exp
        )
        print(json.dumps(res, indent=2))
    else:
        ctrl = analyze_capture(
            args.control_dir, args.control_arm, args.serial_first_seq, args.serial_last_seq
        )
        tr = analyze_capture(
            args.trial_dir, args.trial_arm, args.serial_first_seq, args.serial_last_seq
        )
        print(json.dumps({"comparison": compare_runs(ctrl, tr), "control": ctrl, "trial": tr}, indent=2))


if __name__ == "__main__":
    main()
