#!/usr/bin/env python3
"""Calibrated Wii U donor code-heap auditor for Phase 2 opt-level=2 profiles.

Calibrated against the physical w1-t3-opt2-160-2200 Cafe OS loader receipt:
  - Donor code heap (max_codesize): 0x04000000 (67,108,864 B)
  - Observed contiguous heap: 67,072,000 used + 24,512 free = 67,096,512 B
  - phase1-opt2 old estimator total: 52,840,384 (text) + 8,197,312 (rela) + 6,208 = 61,043,904 B
  - Physical loader reported needed: 0x04020000 (67,239,936 B) -> overflow by 143,424 B
  - Implied omitted system RPL .text / Aroma loader allocations: 6,196,032 B (~6.20 MB)
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys

DONOR_CODE_HEAP_BYTES = 0x04000000  # 67,108,864 B
AROMA_CONTIGUOUS_BYTES = 67_096_512  # 67,072,000 used + 24,512 free
CALIBRATED_OPT2_NEEDED_BYTES = 0x04020000  # 67,239,936 B
SYSTEM_RPL_AND_LOADER_OVERHEAD_BYTES = 6_196_032  # 67,239,936 - 61,043,904
MIN_PHYSICAL_HEADROOM_BYTES = 4 * 1024 * 1024  # 4.0 MiB


@dataclass(frozen=True)
class CodeHeapAudit:
    estimated_text_allocation_bytes: int
    estimated_relocation_allocation_bytes: int
    observed_pre_relocation_overhead_bytes: int
    system_rpl_overhead_bytes: int
    calibrated_needed_bytes: int
    contiguous_heap_bytes: int
    old_remaining_bytes: int
    true_physical_headroom_bytes: int
    passes_headroom_gate: bool

    def to_dict(self) -> dict:
        return {
            "estimated_text_allocation_bytes": self.estimated_text_allocation_bytes,
            "estimated_relocation_allocation_bytes": self.estimated_relocation_allocation_bytes,
            "observed_pre_relocation_overhead_bytes": self.observed_pre_relocation_overhead_bytes,
            "system_rpl_overhead_bytes": self.system_rpl_overhead_bytes,
            "calibrated_needed_bytes": self.calibrated_needed_bytes,
            "contiguous_heap_bytes": self.contiguous_heap_bytes,
            "old_remaining_bytes": self.old_remaining_bytes,
            "true_physical_headroom_bytes": self.true_physical_headroom_bytes,
            "true_physical_headroom_mib": round(self.true_physical_headroom_bytes / (1024 * 1024), 3),
            "min_physical_headroom_bytes": MIN_PHYSICAL_HEADROOM_BYTES,
            "passes_headroom_gate": self.passes_headroom_gate,
        }


def audit_code_heap_report(
    report: dict,
    *,
    system_rpl_overhead_bytes: int = SYSTEM_RPL_AND_LOADER_OVERHEAD_BYTES,
    min_headroom_bytes: int = MIN_PHYSICAL_HEADROOM_BYTES,
) -> CodeHeapAudit:
    """Apply the physical Cafe OS system-RPL calibration to a code-heap.json report."""
    text_alloc = int(report["estimated_text_allocation_bytes"])
    rela_alloc = int(report.get("estimated_relocation_allocation_bytes", 0))
    pre_rela = int(report.get("observed_pre_relocation_overhead_bytes", 0))
    contiguous = int(report.get("observed_contiguous_bytes", AROMA_CONTIGUOUS_BYTES))
    old_remaining = int(report["remaining_bytes"])

    calibrated_needed = text_alloc + rela_alloc + pre_rela + system_rpl_overhead_bytes
    true_headroom = contiguous - calibrated_needed
    return CodeHeapAudit(
        estimated_text_allocation_bytes=text_alloc,
        estimated_relocation_allocation_bytes=rela_alloc,
        observed_pre_relocation_overhead_bytes=pre_rela,
        system_rpl_overhead_bytes=system_rpl_overhead_bytes,
        calibrated_needed_bytes=calibrated_needed,
        contiguous_heap_bytes=contiguous,
        old_remaining_bytes=old_remaining,
        true_physical_headroom_bytes=true_headroom,
        passes_headroom_gate=true_headroom >= min_headroom_bytes,
    )


def parse_crate_from_symbol(sym: str) -> str:
    """Extract the crate name from a Rust v0/legacy mangled symbol, or c_or_other."""
    if sym.startswith("_RN"):
        m = re.search(r"C(?:s[0-9a-zA-Z]+_)?(\d+)([a-zA-Z_][a-zA-Z0-9_]*)", sym)
        if m:
            n = int(m.group(1))
            return sym[m.start(2) : m.start(2) + n]
        m2 = re.search(r"(\d+)([a-zA-Z_][a-zA-Z0-9_]*)", sym)
        if m2:
            n = int(m2.group(2)) if False else int(m2.group(1))
            return sym[m2.start(2) : m2.start(2) + n]
    elif sym.startswith("_ZN"):
        m = re.match(r"_ZN(\d+)", sym)
        if m:
            n = int(m.group(1))
            return sym[m.end() : m.end() + n]
    return "c_or_other"


def parse_nm_text_sizes(nm_output: str) -> tuple[int, dict[str, int]]:
    """Sum defined text symbol sizes per crate from `nm -S --defined-only` output."""
    by_crate: dict[str, int] = defaultdict(int)
    total = 0
    for line in nm_output.splitlines():
        parts = line.split()
        if len(parts) == 4 and parts[2] in ("t", "T", "W", "w"):
            sz = int(parts[1], 16)
            crate = parse_crate_from_symbol(parts[3])
            by_crate[crate] += sz
            total += sz
    return total, dict(by_crate)


def measure_archive_crates(nm_bin: str, archive_path: Path) -> tuple[int, dict[str, int]]:
    out = subprocess.check_output(
        [nm_bin, "-S", "--defined-only", str(archive_path)],
        text=True,
        stderr=subprocess.DEVNULL,
    )
    return parse_nm_text_sizes(out)


def diff_crate_sizes(oz_crates: dict[str, int], opt2_crates: dict[str, int]) -> list[dict]:
    """Return per-crate size deltas sorted largest-growth first."""
    rows = []
    for crate in set(oz_crates) | set(opt2_crates):
        oz = oz_crates.get(crate, 0)
        opt2 = opt2_crates.get(crate, 0)
        rows.append({
            "crate": crate,
            "oz_bytes": oz,
            "opt2_bytes": opt2,
            "delta_bytes": opt2 - oz,
        })
    rows.sort(key=lambda r: (-r["delta_bytes"], r["crate"]))
    return rows


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code-heap", type=Path, required=True, help="Path to code-heap.json")
    parser.add_argument("--oz-archive", type=Path, help="Optional -Oz LTO .a archive for crate diff")
    parser.add_argument("--opt2-archive", type=Path, help="Optional -O2 LTO .a archive for crate diff")
    parser.add_argument("--nm-bin", default="powerpc-eabi-nm", help="nm binary for archive inspection")
    parser.add_argument("--top", type=int, default=20, help="Top N crates to include in diff output")
    args = parser.parse_args(argv)

    report = json.loads(args.code_heap.read_text(encoding="utf-8"))
    audit = audit_code_heap_report(report)
    out = {"audit": audit.to_dict()}

    if args.oz_archive and args.opt2_archive:
        oz_total, oz_crates = measure_archive_crates(args.nm_bin, args.oz_archive)
        opt2_total, opt2_crates = measure_archive_crates(args.nm_bin, args.opt2_archive)
        out["archive_diff"] = {
            "oz_total_text_bytes": oz_total,
            "opt2_total_text_bytes": opt2_total,
            "delta_text_bytes": opt2_total - oz_total,
            "top_crates": diff_crate_sizes(oz_crates, opt2_crates)[: args.top],
        }

    print(json.dumps(out, indent=2))
    return 0 if audit.passes_headroom_gate else 2


if __name__ == "__main__":
    raise SystemExit(main())
