#!/usr/bin/env python3
"""Summarize recorded terrain coverage in hosted GX2 benchmark reports."""

import argparse
from itertools import groupby
import json
from pathlib import Path
import re
from sys import float_info

import gx2_profile


SCENARIOS = {
    "village": ("village", 12),
    "cafe-diagnostic-village": ("village", 12),
    "cafe-stationary": ("cafe-stationary", 30),
}
COVERAGE = (
    "host_frames",
    "paired_frames",
    "terrain_paired_frames",
    "eligible_intervals",
    "paired_terrain_intervals",
    "longest_ineligible_run_frames",
    "elapsed_ms",
    "eligible_interval_ms",
)
TARGETS = (
    "configured_scale",
    "effective_scale",
    "tv_width",
    "tv_height",
    "gamepad_width",
    "gamepad_height",
    "tv_world_width",
    "tv_world_height",
    "gamepad_world_width",
    "gamepad_world_height",
    "world_surface_bytes",
)
VILLAGE_TRACE = re.compile(
    r"Cafe Village streaming seq=(\d+) elapsed_ms=(\d+) reason=(progress|lost|recovered)"
    r" camera=(-?\d+\.\d+),(-?\d+\.\d+) sections=(\d+)/(\d+)"
    r" columns=(\d+) client_pending=(\d+) uploads=(\d+) remote_pending=(\d+)"
    r" forward_resident=([0-9a-f]) forward_lit=([0-9a-f])\b"
)
VILLAGE_MESH_TAG = "Cafe Village mesh seq="
VILLAGE_MESH_TRACE = re.compile(re.escape(VILLAGE_MESH_TAG) + (
    r"(\d+) reason=(progress|lost|recovered) scheduler_center=\((-?\d+), (-?\d+)\)"
    r" points=(\[\[.+?\]\]) view=([0-9a-f]) region=([0-9a-f]) stable_light=([0-9a-f])"
    r" dirty=(\[[0-9, ]+\]) ready_unserved=(\[[0-9, ]+\]) active=(\[[0-9, ]+\])$"
))
VILLAGE_ADMISSION_TAG = "Cafe Village admission seq="
ADMISSION_OUTCOMES = (
    "published", "empty", "over_budget", "rank_refused", "backoff",
    "heap_refused", "allocation_deferred", "invalid",
)
ADMISSION_FIELDS = (
    "attempts", *ADMISSION_OUTCOMES, "victim_bytes", "victim_without_commit_bytes",
    "released_accounted_bytes", "retry_issued", "retry_heap_refused",
    "resident_bytes", "retired_bytes", "deferred",
)
VILLAGE_ADMISSION_TRACE = re.compile(
    re.escape(VILLAGE_ADMISSION_TAG) + r"(\d+) reason=(progress|lost|recovered) "
    + " ".join(field + r"=(\d+)" for field in ADMISSION_FIELDS)
)
CEMU_OSCONSOLE = re.compile(r"^\[\d{2}:\d{2}:\d{2}\.\d{3}\] \[OSConsole\] (.*)$")


def number(value, *, signed=False):
    minimum = -float_info.max if signed else 0
    if type(value) in (int, float) and minimum <= value <= float_info.max:
        return value
    expected = "a finite number" if signed else "a finite nonnegative number"
    raise ValueError(f"expected {expected}")


def metric(metrics, key, *, signed=False):
    if key not in metrics:
        return None
    summary = metrics[key]
    if not isinstance(summary, dict) or summary.get("n") != 1:
        raise ValueError(f"{key} needs one recorded value")
    try:
        return number(summary.get("mean"), signed=signed)
    except ValueError as error:
        raise ValueError(f"invalid metric {key}") from error


def terrain_coverage(metrics, phase, frame_count):
    values = {key: metric(metrics, f"cafe.{phase}.{key}") for key in COVERAGE}
    missing = [key for key, value in values.items() if value is None]
    if missing:
        return {"evidence": "missing", "missing": missing, **values}

    host, paired, terrain, eligible, retained, gap, elapsed, eligible_ms = values.values()
    if (
        any(int(count) != count for count in (host, paired, terrain, eligible, retained, gap))
        or not 0 < retained == frame_count <= eligible <= max(0, terrain - 1)
        or not terrain <= paired <= host
        or not gap <= host - terrain
        or not 0 < eligible_ms <= elapsed
    ):
        raise ValueError("inconsistent frame and terrain coverage values")
    fraction = eligible_ms / elapsed
    return {
        "evidence": "uninterrupted" if eligible == host - 1 else "gaps",
        "eligible_wall_fraction": fraction,
        **values,
    }


def summarize(report):
    if (
        not isinstance(report, dict)
        or report.get("format") != "horizon-benchmark-report"
        or report.get("version") != 1
        or report.get("kind") != "game"
    ):
        raise ValueError("expected a version 1 Horizon game benchmark report")
    conditions = report.get("conditions")
    metrics = report.get("metrics")
    if not isinstance(conditions, dict) or not isinstance(metrics, dict):
        raise ValueError("expected benchmark conditions and metrics")
    if conditions.get("backend") != "gx2":
        raise ValueError("expected a hosted GX2 benchmark report")
    scenario = conditions.get("scenario")
    if not isinstance(scenario, str) or scenario not in SCENARIOS:
        raise ValueError(f"unsupported benchmark scenario {scenario!r}")
    phase, duration = SCENARIOS[scenario]
    frames = report.get("frames")
    if not isinstance(frames, list) or len(frames) != 1:
        raise ValueError("expected one measured frame series")
    frame = frames[0]
    if not isinstance(frame, dict) or frame.get("phase") != phase or frame.get("repeat") != 0:
        raise ValueError(f"expected the measured {phase} phase")
    frame_count = frame.get("frames")
    if type(frame_count) is not int or frame_count <= 0:
        raise ValueError("expected a nonempty measured frame series")

    coverage = terrain_coverage(metrics, phase, frame_count)
    if scenario == "cafe-stationary" and coverage["evidence"] != "missing":
        coverage["meets_stationary_coverage"] = (
            coverage["eligible_intervals"] >= 10
            and coverage["eligible_wall_fraction"] >= 0.8
            and coverage["elapsed_ms"] >= duration * 1000
        )
    result = {
        "scenario": scenario,
        "phase": phase,
        "requested_duration_s": duration,
        "conditions": conditions,
        "targets": {key: metric(metrics, f"cafe.{key}") for key in TARGETS},
        "coverage": coverage,
        "frame_series": {
            key: number(frame[key]) for key in (
                "frames", "seconds", "p50_ms", "p95_ms", "p99_ms", "cpu_p50_ms", "gpu_p50_ms",
            ) if frame.get(key) is not None
        },
    }
    if scenario == "cafe-stationary":
        camera = {
            key: metric(metrics, f"cafe.stationary.camera.{key}", signed=True)
            for key in ("x", "y", "z", "yaw", "pitch")
        }
        if any(value is not None for value in camera.values()):
            if any(value is None for value in camera.values()):
                raise ValueError("incomplete stationary camera evidence")
            result["camera"] = camera
        sections = {
            f"{output}_{boundary}": metric(metrics, f"cafe.stationary.{output}_sections_{boundary}")
            for output in ("tv", "gamepad")
            for boundary in ("before", "after")
        }
        if any(value is not None for value in sections.values()):
            result["terrain_sections"] = sections
    return result


def stationary_pacing(summary):
    coverage = summary["coverage"]
    elapsed = coverage["elapsed_ms"]
    paired_interval = elapsed / coverage["paired_frames"]
    frame_series = summary["frame_series"]
    return {
        "wall_ms": elapsed,
        "paired_submissions": coverage["paired_frames"],
        "paired_submissions_per_s": 1000 / paired_interval,
        "elapsed_per_pair_ms": paired_interval,
        "eligible_wall_percent": 100 * coverage["eligible_wall_fraction"],
        "eligible_intervals": coverage["eligible_intervals"],
        "eligible_intervals_per_s": (
            1000 * coverage["eligible_intervals"] / coverage["eligible_interval_ms"]
        ),
        "p50_ms": frame_series["p50_ms"],
        "p95_ms": frame_series["p95_ms"],
        "p99_ms": frame_series["p99_ms"],
        "gap_to_30_hz_ms": paired_interval - 1000 / 30,
    }


def settled_sections(summary):
    sections = summary.get("terrain_sections", {})
    return (
        len(sections) == 4
        and all(value is not None and value > 0 and int(value) == value for value in sections.values())
        and all(sections[f"{output}_before"] == sections[f"{output}_after"] for output in ("tv", "gamepad"))
    )


def compare_stationary(control, trial):
    """Compare two stationaries with equal settings and settled workload."""
    first, second = map(summarize, (control, trial))
    if first["scenario"] != "cafe-stationary" or second["scenario"] != first["scenario"]:
        raise ValueError("comparison requires two stationary GX2 reports")
    if control == trial:
        raise ValueError("comparison requires two distinct captures")
    for name, summary in (("control", first), ("trial", second)):
        if not summary["coverage"].get("meets_stationary_coverage"):
            raise ValueError(f"{name} did not meet the stationary coverage gate")
        targets = summary["targets"]
        if (
            any(value is None or int(value) != value for value in targets.values())
            or any(not value for key, value in targets.items() if key != "world_surface_bytes")
            or targets["configured_scale"] != targets["effective_scale"]
        ):
            raise ValueError(f"{name} requires complete fixed-scale target evidence")
        if not settled_sections(summary):
            raise ValueError(f"{name} needs stable nonzero section counts on both displays")
        if "camera" not in summary:
            raise ValueError(f"{name} requires recorded camera evidence")
        if not all(key in summary["frame_series"] for key in ("p50_ms", "p95_ms", "p99_ms")):
            raise ValueError(f"{name} requires the frame pacing percentiles")
    for key in ("app", "hardware", "conditions"):
        if not isinstance(control.get(key), dict) or not control[key] or control[key] != trial.get(key):
            raise ValueError(f"mismatched or missing {key}")
    for key in ("targets", "camera", "terrain_sections"):
        if first[key] != second[key]:
            raise ValueError(f"mismatched {key}")
    for key in ("cafe.entity_distance_percent", "cafe.omitted_pass_mask"):
        a, b = (metric(report["metrics"], key) for report in (control, trial))
        if a is None or a != b:
            raise ValueError(f"mismatched or missing {key}")

    control_pacing, trial_pacing = map(stationary_pacing, (first, second))
    return {
        "conditions": first["conditions"],
        "targets": first["targets"],
        "camera": first["camera"],
        "terrain_sections": first["terrain_sections"],
        "control": {name: round(value, 3) for name, value in control_pacing.items()},
        "trial": {name: round(value, 3) for name, value in trial_pacing.items()},
        "trial_minus_control": {
            name: round(trial_pacing[name] - value, 3)
            for name, value in control_pacing.items()
        },
    }


def load_report(path):
    with path.open(encoding="utf-8-sig") as file:
        return json.load(file)


def village_window(frames, coverage, first_sequence=None, trace_range=None):
    count = int(coverage["host_frames"])
    if count <= 0:
        raise ValueError("Village profile correlation requires measured host frames")
    matched = None
    for start in range(len(frames) - count + 1):
        if first_sequence is not None and frames[start]["sequence"] != first_sequence:
            continue
        if trace_range is not None and (
            frames[start]["sequence"] > trace_range[0]
            or frames[start + count - 1]["sequence"] < trace_range[1]
        ):
            continue
        rows = frames[start:start + count]
        if any(row["phase"] != "playing" for row in rows):
            continue
        paired = [row["tv_submissions"] == row["gamepad_submissions"] == 1 for row in rows]
        if sum(paired) != coverage["paired_frames"]:
            continue
        eligible = [pair and min(row["tv_sections_drawn"], row["drc_sections_drawn"]) > 0
                    for pair, row in zip(paired, rows)]
        if sum(eligible) != coverage["terrain_paired_frames"]:
            continue
        intervals = []
        gaps = []
        start_slack = end_slack = 0.0
        for terrain, group in groupby(zip(eligible, rows), key=lambda pair: pair[0]):
            run = [row for _, row in group]
            if not terrain:
                gaps.append(run)
            elif len(run) > 1:
                intervals.extend(b["start_ms"] - a["start_ms"] for a, b in zip(run, run[1:]))
                # The Game starts inside each host frame. Over a continuous
                # run the offset cancels except at the first and last frame.
                start_slack += run[0]["loop_ms"]
                end_slack += run[-1]["loop_ms"]
        elapsed = sum(intervals)
        reported_ms = coverage["eligible_interval_ms"]
        rounding_ms = 0.001
        if (len(intervals) == coverage["eligible_intervals"]
                and max(map(len, gaps), default=0) == coverage["longest_ineligible_run_frames"]
                and elapsed - start_slack - rounding_ms <= reported_ms
                <= elapsed + end_slack + rounding_ms):
            if matched is not None:
                raise ValueError("multiple Village windows match. Use --profile-first-frame")
            matched = rows, intervals, gaps
    if matched is None:
        raise ValueError("no retained gameplay window matches the Village frame coverage")
    return matched


def village_admission_samples(lines, frames):
    """Read complete native upload intervals, including split Cemu OSConsole records."""
    records = {}
    for index, line in enumerate(lines):
        start = line.find(VILLAGE_ADMISSION_TAG)
        if start == -1:
            continue
        payload = line[start:]
        match = VILLAGE_ADMISSION_TRACE.fullmatch(payload.rstrip())
        if match is None and CEMU_OSCONSOLE.fullmatch(line) and len(payload) == 270:
            # Cemu emits longer OSReport text as adjacent OSConsole lines.
            following = CEMU_OSCONSOLE.fullmatch(lines[index + 1]) if index + 1 < len(lines) else None
            if following is not None:
                match = VILLAGE_ADMISSION_TRACE.fullmatch((payload + following[1]).rstrip())
        if match is None:
            raise ValueError("malformed Village upload admission record")
        sequence = int(match[1])
        if sequence not in frames:
            continue
        detail = dict(zip(ADMISSION_FIELDS, map(int, match.groups()[2:])))
        if (detail["attempts"] != sum(detail[field] for field in ADMISSION_OUTCOMES)
                or detail["victim_without_commit_bytes"] > detail["victim_bytes"]):
            raise ValueError(f"invalid Village upload admission values at frame {sequence}")
        record = (match[2], detail)
        if records.setdefault(sequence, record) != record:
            raise ValueError(f"conflicting Village upload admission records at frame {sequence}")
    return records


def village_streaming_samples(rows, lines):
    frames = {row["sequence"]: row for row in rows}
    lines = list(lines)
    samples = {}
    meshes = {}
    earliest_flight_start = -float_info.max
    latest_flight_start = float_info.max
    for line in lines:
        if VILLAGE_MESH_TAG in line:
            match = VILLAGE_MESH_TRACE.search(line.rstrip())
            if match is None:
                raise ValueError("malformed Village mesh readiness record")
            seq, reason, center_x, center_z, points, view, region, light, dirty, ready, active = match.groups()
            sequence = int(seq)
            if sequence not in frames:
                continue
            points, dirty, ready, active = map(json.loads, (points, dirty, ready, active))
            if (len(points) != 4 or any(type(point) is not list or len(point) != 2
                                       or any(type(value) is not int for value in point) for point in points)
                or any(len(values) != 4 for values in (dirty, ready, active))):
                raise ValueError(f"invalid Village mesh readiness values at frame {sequence}")
            detail = {
                "scheduler_center_xz": [int(center_x), int(center_z)],
                "points_xz": points,
                "view_mask": int(view, 16),
                "region_mask": int(region, 16),
                "stable_light_mask": int(light, 16),
                "dirty": dirty,
                "ready_unserved": ready,
                "active": active,
            }
            if meshes.setdefault(sequence, (reason, detail)) != (reason, detail):
                raise ValueError(f"conflicting Village mesh readiness records at frame {sequence}")
            continue
        match = VILLAGE_TRACE.search(line)
        if not match:
            continue
        seq, elapsed, reason, x, z, tv, drc, columns, client, uploads, remote, resident, lit = match.groups()
        sequence = int(seq)
        row = frames.get(sequence)
        if row is None:
            continue
        sections = [int(tv), int(drc)]
        if sections != [row["tv_sections_drawn"], row["drc_sections_drawn"]]:
            raise ValueError(f"Village serial and HZP3 sections disagree at frame {sequence}")
        eligible = row["tv_submissions"] == row["gamepad_submissions"] == 1 and min(sections) > 0
        if reason != "progress" and eligible != (reason == "recovered"):
            raise ValueError(f"Village trace reason disagrees with HZP3 coverage at frame {sequence}")
        elapsed_ms = int(elapsed)
        # The trace observation is inside its host row, with elapsed rounded down to ms.
        # All matching observations must admit the same flight start on the HZP clock.
        earliest_flight_start = max(earliest_flight_start, row["start_ms"] - elapsed_ms - 1)
        latest_flight_start = min(latest_flight_start, row["start_ms"] + row["loop_ms"] - elapsed_ms)
        sample = {
            "sequence": sequence,
            "elapsed_ms": elapsed_ms,
            "reason": reason,
            "camera_xz": [float(x), float(z)],
            "drawn_sections": sections,
            "columns": int(columns),
            "client_pending": int(client),
            "uploads": int(uploads),
            "remote_pending": int(remote),
            "forward_resident_mask": int(resident, 16),
            "forward_lit_mask": int(lit, 16),
        }
        if samples.setdefault(sequence, sample) != sample:
            raise ValueError(f"conflicting Village serial reports for frame {sequence}")
    if earliest_flight_start > latest_flight_start + 0.001:
        raise ValueError("Village serial timing does not match the HZP3 frame clock")
    for sequence, (reason, detail) in meshes.items():
        sample = samples.get(sequence)
        if sample is None or sample["reason"] != reason:
            raise ValueError(f"Village mesh readiness has no matching streaming sample at frame {sequence}")
        sample["mesh_readiness"] = detail
    for sequence, (reason, detail) in village_admission_samples(lines, frames).items():
        sample = samples.get(sequence)
        if sample is None or sample["reason"] != reason:
            raise ValueError(f"Village upload admission has no matching streaming sample at frame {sequence}")
        sample["upload_admission"] = detail
    return [samples[seq] for seq in sorted(samples)]


def village_profile(summary, frames, first_sequence=None, serial=()):
    if summary["scenario"] != "village" or summary["coverage"]["evidence"] == "missing":
        raise ValueError("profile correlation requires a stock Village coverage report")
    trace_seqs = [int(match[1]) for line in serial if (match := VILLAGE_TRACE.search(line))]
    trace_range = (min(trace_seqs), max(trace_seqs)) if trace_seqs else None
    rows, intervals, gaps = village_window(frames, summary["coverage"], first_sequence, trace_range)
    start_ms = rows[0]["start_ms"]
    tested = ("tv_sections_tested", "drc_sections_tested")
    return {
        "first_sequence": rows[0]["sequence"],
        "last_sequence": rows[-1]["sequence"],
        "first_to_last_start_ms": round(rows[-1]["start_ms"] - start_ms, 3),
        "eligible_ms_from_profile_starts": round(sum(intervals), 3),
        "ineligible_runs": [{
            "first_sequence": run[0]["sequence"],
            "last_sequence": run[-1]["sequence"],
            "start_offset_ms": round(run[0]["start_ms"] - start_ms, 3),
            "frames": len(run),
            "sections_tested_at_start": [run[0][field] for field in tested],
            "sections_tested_at_end": [run[-1][field] for field in tested],
            "sections_tested_tv_and_gamepad": [
                gx2_profile.stats([row[field] for row in run]) for field in tested
            ],
            "terrain_upload_vertex_bytes": sum(row["terrain_upload_bytes"] for row in run),
        } for run in gaps],
        "forward_streaming_samples": village_streaming_samples(rows, serial),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path, help="a saved Village or stationary benchmark JSON")
    parser.add_argument("--against", type=Path, metavar="TRIAL",
                        help="compare a control stationary report with a separate trial")
    parser.add_argument("--profile", type=Path, metavar="HZP3",
                        help="correlate a stock Village report with its native capture")
    parser.add_argument("--profile-first-frame", type=int,
                        help="identify the first Village frame when coverage alone is ambiguous")
    serial_source = parser.add_mutually_exclusive_group()
    serial_source.add_argument("--serial-capture", type=Path, help="join Village streaming samples from UWP serial")
    serial_source.add_argument("--serial-log", type=Path, help="join Village streaming samples from a plain same-run log")
    parser.add_argument("--serial-first-seq", type=int)
    parser.add_argument("--serial-last-seq", type=int)
    args = parser.parse_args()
    first, last = args.serial_first_seq, args.serial_last_seq
    if args.profile is not None and args.against is not None:
        parser.error("--profile and --against are mutually exclusive")
    if args.profile is None and any(value is not None for value in
                                    (args.profile_first_frame, args.serial_capture, args.serial_log)):
        parser.error("--profile is required for frame selection or serial correlation")
    if args.serial_capture is not None or first is not None or last is not None:
        if args.serial_capture is None or first is None or last is None or not 1 <= first <= last:
            parser.error("specify --serial-capture with both serial bounds in increasing order")
    try:
        report = load_report(args.report)
        if args.against:
            result = compare_stationary(report, load_report(args.against))
        else:
            result = summarize(report)
            if args.profile is not None:
                metadata, frames = gx2_profile.read(args.profile.read_bytes())
                if metadata["version"] != 3:
                    raise ValueError("Village profile correlation requires HZP3")
                lines = ()
                if args.serial_capture is not None:
                    lines = gx2_profile.uwp_serial_lines(args.serial_capture, first, last)
                elif args.serial_log is not None:
                    lines = gx2_profile.plain_serial_lines(
                        args.serial_log.read_text(encoding="utf-8", errors="replace").splitlines(),
                    )
                result["village_profile"] = village_profile(result, frames, args.profile_first_frame, lines)
        print(json.dumps(result, indent=2, allow_nan=False))
    except (OSError, ValueError) as error:
        parser.exit(2, f"{error}\n")


if __name__ == "__main__":
    main()
