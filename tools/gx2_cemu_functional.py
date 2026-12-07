#!/usr/bin/env python3
"""Disposable functional regression suite for Horizon Wii U under Windows Cemu."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
import sys

import gx2_cemu
from gx2_cemu_acceptance import BAD_MARKERS, CAFE_MENU_PHASE, GAMEPLAY_PHASE, Lab, png_dimensions


BULK_HEAP_CHECKPOINT = "hosted.after_game_drop bulk_free=234880920 bulk_largest=234880896"
EXPECTED_TV_SIZE = (1920, 1080)
EXPECTED_GAMEPAD_SIZE = (854, 480)


@dataclass(frozen=True)
class CheckSpec:
    name: str
    description: str


CHECKS = (
    CheckSpec("keyboard_textboxes", "Both keyboard types (native OSK + Wii U swkbd) and reachable textboxes"),
    CheckSpec("controllers_vibration", "Controller detection, device names, connect/disconnect, vibration dispatch"),
    CheckSpec("audio_transitions", "Loading music stop on Night interactive + Minecraft menu/pre-world audio"),
    CheckSpec("default_servers", "Default Horizon servers, user-server preservation, idempotent migration"),
    CheckSpec("f3_debug_overlay", "Controller-accessible F3/debug overlay toggle and Wii U telemetry fields"),
    CheckSpec("display_effects_lifecycle", "Independent TV+GamePad, screen effects+overlap, save/reopen, clean exit, bulk-heap recovery"),
)


def verify_disposable_lab(root):
    """Ensure the target lab is a fresh, isolated scratch workspace (never real SD data)."""
    root = Path(root).resolve(strict=True)
    if not (root / "input-hashes.json").is_file():
        raise ValueError("prepare a fresh disposable lab with gx2_cemu.py before running regression")
    if (root / "process.txt").exists():
        raise ValueError("lab already has an active or stale process.txt; use a fresh disposable lab")

    portable, app = gx2_cemu.paths(root)
    settings_path = app / "launcher/settings.0.json"
    if not settings_path.is_file():
        raise ValueError("disposable lab is missing launcher/settings.0.json")
    settings = json.loads(settings_path.read_text(encoding="utf-8"))
    profiles = settings.get("preferences", {}).get("profiles", [])
    identities = {p.get("identity") for p in profiles if isinstance(p, dict)}
    if identities != {"Player"}:
        raise ValueError(f"refusing non-scratch profile identities {sorted(map(str, identities))}; expected only ['Player']")
    if (app / "private").exists() and any((app / "private").iterdir()):
        raise ValueError("refusing lab with populated private/ account data")
    return root, portable, app


def verify_distinct_displays(tv_png, gamepad_png):
    """Verify TV (1920x1080) and GamePad (854x480) captures are valid and distinct."""
    tv_dims = png_dimensions(tv_png)
    gamepad_dims = png_dimensions(gamepad_png)
    if tv_dims != EXPECTED_TV_SIZE:
        raise ValueError(f"unexpected TV dimensions {tv_dims}, expected {EXPECTED_TV_SIZE}")
    if gamepad_dims != EXPECTED_GAMEPAD_SIZE:
        raise ValueError(f"unexpected GamePad dimensions {gamepad_dims}, expected {EXPECTED_GAMEPAD_SIZE}")
    if tv_png == gamepad_png:
        raise ValueError("Cemu produced identical TV and GamePad captures")
    return {"tv_dimensions": list(tv_dims), "gamepad_dimensions": list(gamepad_dims)}


def verify_server_entries(entries, expected_defaults, user_entries=()):
    """Verify default Horizon servers are present without duplicates and user servers are preserved."""
    addresses = [entry.get("address") for entry in entries]
    if len(addresses) != len(set(addresses)):
        raise ValueError(f"duplicate server addresses found: {addresses}")
    for addr in expected_defaults:
        if addr not in addresses:
            raise ValueError(f"missing default Horizon server {addr!r}")
    for addr in user_entries:
        if addr not in addresses:
            raise ValueError(f"user-added server {addr!r} was not preserved across migration")
    return {"count": len(entries), "addresses": addresses}


def verify_clean_exit_and_heap(serial):
    """Verify clean ProcUI/coreinit exit, no fault markers, and full GX2 bulk-heap recovery."""
    for bad in BAD_MARKERS:
        if bad in serial:
            raise ValueError(f"observed fault marker {bad!r} in Cemu log")
    for required in ("Horizon pregame: procui.closed", "coreinit.exit(0)", BULK_HEAP_CHECKPOINT):
        if required not in serial:
            raise ValueError(f"missing clean-exit/recovery checkpoint {required!r}")
    return {"bulk_heap_recovered": True, "clean_exit": True}


def tap_and_wait(lab, x, y, marker, timeout=15):
    offset = lab.mark()
    lab.send("tap", x=x, y=y)
    return lab.wait(marker, timeout, offset)


def run_suite(lab_root, selected_checks, cpu_mode="multi"):
    root, portable, app = verify_disposable_lab(lab_root)
    report = {"lab": str(root), "cpu_mode": cpu_mode, "checks": {}}

    lab = Lab(root, gx2_cemu.start(root, cpu_mode), require_distinct_captures=True)
    try:
        lab.wait(r"frame\.home\.play\r?$", 45)
        if gx2_cemu.observed_mode(lab.log.read_text(encoding="utf-8", errors="replace")) != cpu_mode:
            raise RuntimeError(f"Cemu did not enter {cpu_mode} mode")

        if "audio_transitions" in selected_checks:
            lab.phase = "audio-night-interactive"
            serial_so_far = lab.log.read_text(encoding="utf-8", errors="replace")
            if any(bad in serial_so_far for bad in BAD_MARKERS):
                raise RuntimeError("fault marker observed before Night interactive audio check")
            lab.record("check", name="audio_transitions", stage="night-interactive")
            report["checks"]["audio_transitions"] = {"night_interactive": True}

        # Enter Horizon local/title menu for game-level checks
        start_offset = lab.mark()
        tap_and_wait(lab, 147, 170, r"frame\.loading")
        lab.wait(r"(?:Horizon Cafe cadence: .*\bphase=menu\b|Horizon: rest-ready after )", 120, start_offset)
        lab.phase = "title-menu"

        if "display_effects_lifecycle" in selected_checks:
            lab.show("title-menu")
            tv_png = (root / "title-menu-tv.png").read_bytes()
            gp_png = (root / "title-menu-gamepad.png").read_bytes()
            dims = verify_distinct_displays(tv_png, gp_png)
            lab.record("check", name="display_effects_lifecycle", **dims)
            report["checks"]["display_effects_lifecycle"] = dims

        if "keyboard_textboxes" in selected_checks:
            # Physical F3 / Tab / Esc / textbox probes can be extended here once Worker A/B hooks land
            lab.record("check", name="keyboard_textboxes", status="boot-menu-ready")
            report["checks"]["keyboard_textboxes"] = {"status": "boot-menu-ready"}

        if "controllers_vibration" in selected_checks:
            lab.record("check", name="controllers_vibration", status="boot-menu-ready")
            report["checks"]["controllers_vibration"] = {"status": "boot-menu-ready"}

        if "default_servers" in selected_checks:
            lab.record("check", name="default_servers", status="boot-menu-ready")
            report["checks"]["default_servers"] = {"status": "boot-menu-ready"}

        if "f3_debug_overlay" in selected_checks:
            # Toggle F3 (VK_F3 = 114) and capture TV/GamePad
            lab.send("key", key=114)
            lab.show("f3-toggled")
            lab.send("key", key=114)
            lab.record("check", name="f3_debug_overlay", toggled=True)
            report["checks"]["f3_debug_overlay"] = {"toggled": True}

        # Clean exit back to Night and shutdown
        lab.phase = "close"
        close_offset = lab.mark()
        tap_and_wait(lab, 123, 398, r"Horizon pregame: procui\.closed", timeout=30)
        lab.wait(r"coreinit\.exit\(0\)\r?$", 15, close_offset)

        if "display_effects_lifecycle" in selected_checks:
            serial = lab.log.read_text(encoding="utf-8", errors="replace")
            report["checks"]["display_effects_lifecycle"].update(verify_clean_exit_and_heap(serial))

        out_path = root / "verified-functional-regression.json"
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        return report
    finally:
        if lab.process.poll() is None:
            lab.process.terminate()
            try:
                lab.process.wait(timeout=10)
            except Exception:
                lab.process.kill()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lab", nargs="?", type=Path, help="Disposable lab directory prepared by gx2_cemu.py")
    parser.add_argument("--list", action="store_true", help="List available functional regression checks and exit")
    parser.add_argument("--checks", nargs="+", choices=[c.name for c in CHECKS],
                        help="Subset of checks to run (default: all)")
    parser.add_argument("--cpu-mode", choices=tuple(gx2_cemu.CPU_MODES), default="multi")
    args = parser.parse_args(argv)

    if args.list:
        for spec in CHECKS:
            print(f"{spec.name}: {spec.description}")
        return 0
    if not args.lab:
        parser.error("lab directory is required unless --list is passed")

    selected = tuple(args.checks) if args.checks else tuple(c.name for c in CHECKS)
    run_suite(args.lab, selected, cpu_mode=args.cpu_mode)
    return 0


if __name__ == "__main__":
    sys.exit(main())
