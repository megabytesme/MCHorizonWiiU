#!/usr/bin/env python3
"""Calibrated Wii U donor code-heap auditor for Cafe OS RPX builds.

Reconciled against two physical Cafe OS loader `160-2200` (`err=-470084` /
`0xBAD10021`) failure receipts and two physically booted `-Oz` builds on the
same donor `max_codesize = 0x04000000` (67,108,864 B) environment:

  1. Contiguous code-heap pool:
     - `max_codesize`: 0x04000000 (67,108,864 B)
     - Cafe OS code-heap metadata: 12,352 B (64 B header + 768 * 16 B block descriptors)
     - Managed contiguous pool (`AROMA_CONTIGUOUS_BYTES`): 67,096,512 B
       * `phase1-opt2`: 292 used (67,072,000) + 1 free (24,512) + 475 unused -> 67,096,512 B
       * `phase2-opt2`: 482 used (67,065,536) + 1 free (30,976) + 285 unused -> 67,096,512 B

  2. Why `needed (0x04020000)` is a step-wise first-failure diagnostic, NOT total demand:
     - `HorizonWiiU.rpx` carries 57 `FUNC` `SHT_RPL_IMPORTS` sections (`[13] avm` .. `[84] vpad`).
     - `LiSetupOneRPL` loads imported system RPLs sequentially and allocates transient
       `LiCacheLineCorrectAlloc(32772)` (`needed 32,896 B`) inflate scratch from the code heap.
     - On the FIRST allocation failure, Cafe OS aborts immediately without scanning remaining
       unloaded RPLs and rounds `max_codesize + single_alloc_shortfall` up to 0x20000 (128 KiB):
       * `phase1-opt2` (`52,840,300 B` `.text`, `61,043,904 B` RPX subtotal) failed midway at
         `[56] nn_uds` (shortfall `32,896 - 24,512 = 8,384 B` -> `0x04020000`), omitting 190
         subsequent heap blocks (`[57] nn_vctl` .. `[84] vpad`, ~5.67-6.11 MiB).
       * `phase2-opt2` (`47,424,764 B` `.text`, `+414,912 B` over `phase2-oz`, `55,230,528 B`
         RPX subtotal) failed near the end at `[80] usb_mic` (shortfall `32,896 - 30,976 =
         1,920 B` -> `0x04020000`), with `[81] uvc`, `[82] uvd`, `[83] vpadbase`, `[84] vpad`
         still unloaded.

  3. Calibrated physical bounds on non-RPX system-RPL + scratch + alignment overhead `O_sys`:
     - Proven lower bound at `[80] usb_mic`: `O_sys >= 11,867,904 B` (`67,065,536 + 32,896 - 55,230,528`).
     - Proven bootable anchor (`phase2-oz`, `47,009,852 B` `.text`, `54,791,424 B` RPX subtotal):
       `O_sys <= 12,305,088 B` (`67,096,512 - 54,791,424`).
     - Because `[81..84]` (`uvc`, `uvd`, `vpadbase`, `vpad`) occupy an unmeasured positive slice
       of the `437,184 B` interval `(11,867,904 B, 12,305,088 B]`, any RPX larger than `phase2-oz`
       lies in uncalibrated territory and MUST NOT pass the headroom gate.
"""

from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess

DONOR_CODE_HEAP_BYTES = 0x04000000  # 67,108,864 B
CAFE_CODE_HEAP_METADATA_BYTES = 12_352  # 64 B header + 768 * 16 B block descriptors
AROMA_CONTIGUOUS_BYTES = DONOR_CODE_HEAP_BYTES - CAFE_CODE_HEAP_METADATA_BYTES  # 67,096,512 B
CAFE_CODESIZE_GRANULARITY_BYTES = 0x00020000  # 131,072 B (128 KiB cos.xml step)

RPL_INFLATE_SCRATCH_REQUEST_BYTES = 32_772  # LiCacheLineCorrectAlloc(32772)
RPL_INFLATE_SCRATCH_NEEDED_BYTES = 32_896  # 0x8080 aligned block with 64 B overhead

# Full executable-section schema (`build-{oz,opt2}/code-heap.json`, includes 0xC00000xx .fimport_* stubs)
PHASE2_OZ_EXPANDED_EXECUTABLE_BYTES = 47_009_852
PHASE2_OZ_TEXT_ALLOCATION_BYTES = 47_009_920
PHASE2_OZ_RELA_ALLOCATION_BYTES = 7_775_296
PHASE2_OZ_PRE_RELA_OVERHEAD_BYTES = 6_208
PHASE2_OZ_RPX_LOADER_BYTES = (
    PHASE2_OZ_TEXT_ALLOCATION_BYTES
    + PHASE2_OZ_RELA_ALLOCATION_BYTES
    + PHASE2_OZ_PRE_RELA_OVERHEAD_BYTES
)  # 54,791,424 B

PHASE2_OPT2_EXPANDED_EXECUTABLE_BYTES = 47_424_764  # +414,912 B vs phase2-oz
PHASE2_OPT2_TEXT_ALLOCATION_BYTES = 47_424_768
PHASE2_OPT2_RELA_ALLOCATION_BYTES = 7_799_552
PHASE2_OPT2_PRE_RELA_OVERHEAD_BYTES = 6_208
PHASE2_OPT2_RPX_LOADER_BYTES = (
    PHASE2_OPT2_TEXT_ALLOCATION_BYTES
    + PHASE2_OPT2_RELA_ALLOCATION_BYTES
    + PHASE2_OPT2_PRE_RELA_OVERHEAD_BYTES
)  # 55,230,528 B (+439,104 B vs phase2-oz)

PHASE2_OPT2_USB_MIC_USED_BYTES = 67_065_536  # 482 blocks used
PHASE2_OPT2_USB_MIC_FREE_BYTES = 30_976  # 1 free block; shortfall = 32,896 - 30,976 = 1,920 B
PHASE2_OPT2_USB_MIC_CUMULATIVE_DEMAND_BYTES = (
    PHASE2_OPT2_USB_MIC_USED_BYTES + RPL_INFLATE_SCRATCH_NEEDED_BYTES
)  # 67,098,432 B

MIN_USB_MIC_SYSTEM_RPL_OVERHEAD_BYTES = (
    PHASE2_OPT2_USB_MIC_CUMULATIVE_DEMAND_BYTES - PHASE2_OPT2_RPX_LOADER_BYTES
)  # 11,867,904 B (strict lower bound; uvc/uvd/vpadbase/vpad still unloaded)

SYSTEM_RPL_AND_LOADER_OVERHEAD_BYTES = (
    AROMA_CONTIGUOUS_BYTES - PHASE2_OZ_RPX_LOADER_BYTES
)  # 12,305,088 B (conservative ceiling anchored to physically booted phase2-oz)

# Main-.text-only schema (`wiiu/builder/rpx.py`, excludes 58 0xC00000xx .fimport_* sections = 3,280 B)
PHASE2_OZ_MAIN_ONLY_EXPANDED_EXECUTABLE_BYTES = 47_006_572
PHASE2_OZ_MAIN_ONLY_RPX_LOADER_BYTES = 54_787_712  # 47,006,656 + 7,774,848 + 6,208
PHASE2_OPT2_MAIN_ONLY_RPX_LOADER_BYTES = 55_226_752  # 47,421,568 + 7,798,976 + 6,208
MIN_USB_MIC_SYSTEM_RPL_OVERHEAD_MAIN_ONLY_BYTES = (
    PHASE2_OPT2_USB_MIC_CUMULATIVE_DEMAND_BYTES - PHASE2_OPT2_MAIN_ONLY_RPX_LOADER_BYTES
)  # 11,871,680 B
SYSTEM_RPL_OVERHEAD_MAIN_ONLY_BYTES = (
    AROMA_CONTIGUOUS_BYTES - PHASE2_OZ_MAIN_ONLY_RPX_LOADER_BYTES
)  # 12,308,800 B

MIN_PHYSICAL_HEADROOM_BYTES = 0  # >= 0 B conservative headroom below proven-bootable phase2-oz

_C_TAG_RE = re.compile(r"C(?:s[0-9a-zA-Z]+_)?(\d+)([a-zA-Z_][a-zA-Z0-9_]*)")


def _uses_main_text_only_schema(report: dict) -> bool:
    """Detect `wiiu/builder/rpx.py` reports that omit 0xC00000xx `.fimport_*` stubs."""
    sections = report.get("code_sections")
    if isinstance(sections, list) and sections:
        return all(int(sec.get("address", 0)) < 0x10000000 for sec in sections)
    return "declared_text_bytes" in report


def stepwise_FirstFailure_cos_xml_bytes(shortfall_bytes: int, max_codesize: int = DONOR_CODE_HEAP_BYTES) -> int:
    """Model Cafe OS's step-wise first-failure `<max_codesize>` suggestion (128 KiB aligned)."""
    if shortfall_bytes <= 0:
        return max_codesize
    step = CAFE_CODESIZE_GRANULARITY_BYTES
    return max_codesize + ((shortfall_bytes + step - 1) // step) * step


@dataclass(frozen=True)
class CodeHeapAudit:
    schema_mode: str
    expanded_executable_bytes: int | None
    estimated_text_allocation_bytes: int
    estimated_relocation_allocation_bytes: int
    observed_pre_relocation_overhead_bytes: int
    rpx_loader_footprint_bytes: int
    min_usb_mic_system_rpl_overhead_bytes: int
    system_rpl_overhead_bytes: int
    calibrated_needed_bytes: int
    contiguous_heap_bytes: int
    old_remaining_bytes: int
    delta_executable_vs_phase2_oz_bytes: int | None
    delta_footprint_vs_phase2_oz_bytes: int
    delta_footprint_vs_phase2_opt2_bytes: int
    usb_mic_failure_margin_bytes: int
    upper_bound_physical_headroom_bytes: int
    true_physical_headroom_bytes: int
    min_physical_headroom_bytes: int
    passes_headroom_gate: bool

    def to_dict(self) -> dict:
        return {
            "schema_mode": self.schema_mode,
            "expanded_executable_bytes": self.expanded_executable_bytes,
            "estimated_text_allocation_bytes": self.estimated_text_allocation_bytes,
            "estimated_relocation_allocation_bytes": self.estimated_relocation_allocation_bytes,
            "observed_pre_relocation_overhead_bytes": self.observed_pre_relocation_overhead_bytes,
            "rpx_loader_footprint_bytes": self.rpx_loader_footprint_bytes,
            "min_usb_mic_system_rpl_overhead_bytes": self.min_system_rpl_overhead_for_json(),
            "system_rpl_overhead_bytes": self.system_rpl_overhead_bytes,
            "calibrated_needed_bytes": self.calibrated_needed_bytes,
            "contiguous_heap_bytes": self.contiguous_heap_bytes,
            "old_remaining_bytes": self.old_remaining_bytes,
            "delta_executable_vs_phase2_oz_bytes": self.delta_executable_vs_phase2_oz_bytes,
            "delta_footprint_vs_phase2_oz_bytes": self.delta_footprint_vs_phase2_oz_bytes,
            "delta_footprint_vs_phase2_opt2_bytes": self.delta_footprint_vs_phase2_opt2_bytes,
            "usb_mic_failure_margin_bytes": self.usb_mic_failure_margin_bytes,
            "upper_bound_physical_headroom_bytes": self.upper_bound_physical_headroom_bytes,
            "upper_bound_physical_headroom_kib": round(self.upper_bound_physical_headroom_bytes / 1024, 2),
            "true_physical_headroom_bytes": self.true_physical_headroom_bytes,
            "true_physical_headroom_kib": round(self.true_physical_headroom_bytes / 1024, 2),
            "true_physical_headroom_mib": round(self.true_physical_headroom_bytes / (1024 * 1024), 3),
            "min_physical_headroom_bytes": self.min_physical_headroom_bytes,
            "passes_headroom_gate": self.passes_headroom_gate,
        }

    def min_system_rpl_overhead_for_json(self) -> int:
        return self.min_usb_mic_system_rpl_overhead_bytes


def audit_code_heap_report(
    report: dict,
    *,
    system_rpl_overhead_bytes: int | None = None,
    min_headroom_bytes: int = MIN_PHYSICAL_HEADROOM_BYTES,
) -> CodeHeapAudit:
    """Apply the Phase 2 physical Cafe OS (`phase2-oz` vs `phase2-opt2`) calibration."""
    main_only = _uses_main_text_only_schema(report)
    schema_mode = "main_text_only" if main_only else "all_executable_sections"

    oz_footprint = PHASE2_OZ_MAIN_ONLY_RPX_LOADER_BYTES if main_only else PHASE2_OZ_RPX_LOADER_BYTES
    opt2_footprint = PHASE2_OPT2_MAIN_ONLY_RPX_LOADER_BYTES if main_only else PHASE2_OPT2_RPX_LOADER_BYTES
    oz_exec = (
        PHASE2_OZ_MAIN_ONLY_EXPANDED_EXECUTABLE_BYTES
        if main_only
        else PHASE2_OZ_EXPANDED_EXECUTABLE_BYTES
    )
    min_usb_mic_overhead = (
        MIN_USB_MIC_SYSTEM_RPL_OVERHEAD_MAIN_ONLY_BYTES
        if main_only
        else MIN_USB_MIC_SYSTEM_RPL_OVERHEAD_BYTES
    )
    default_conservative_overhead = (
        SYSTEM_RPL_OVERHEAD_MAIN_ONLY_BYTES
        if main_only
        else SYSTEM_RPL_AND_LOADER_OVERHEAD_BYTES
    )
    overhead = default_conservative_overhead if system_rpl_overhead_bytes is None else system_rpl_overhead_bytes

    text_alloc = int(report["estimated_text_allocation_bytes"])
    rela_alloc = int(report.get("estimated_relocation_allocation_bytes", 0))
    pre_rela = int(report.get("observed_pre_relocation_overhead_bytes", 0))
    contiguous = int(report.get("observed_contiguous_bytes", AROMA_CONTIGUOUS_BYTES))
    old_remaining = int(report["remaining_bytes"])
    expanded_exec = (
        int(report["expanded_executable_bytes"])
        if report.get("expanded_executable_bytes") is not None
        else None
    )

    footprint = text_alloc + rela_alloc + pre_rela
    calibrated_needed = footprint + overhead
    conservative_headroom = contiguous - calibrated_needed
    usb_mic_margin = contiguous - (footprint + min_usb_mic_overhead)
    delta_exec_oz = (expanded_exec - oz_exec) if expanded_exec is not None else None
    delta_fp_oz = footprint - oz_footprint
    delta_fp_opt2 = footprint - opt2_footprint

    exec_ok = True if delta_exec_oz is None else (oz_exec - expanded_exec) >= min_headroom_bytes
    passes = (
        conservative_headroom >= min_headroom_bytes
        and usb_mic_margin > 0
        and delta_fp_opt2 < 0
        and exec_ok
    )

    return CodeHeapAudit(
        schema_mode=schema_mode,
        expanded_executable_bytes=expanded_exec,
        estimated_text_allocation_bytes=text_alloc,
        estimated_relocation_allocation_bytes=rela_alloc,
        observed_pre_relocation_overhead_bytes=pre_rela,
        rpx_loader_footprint_bytes=footprint,
        min_usb_mic_system_rpl_overhead_bytes=min_usb_mic_overhead,
        system_rpl_overhead_bytes=overhead,
        calibrated_needed_bytes=calibrated_needed,
        contiguous_heap_bytes=contiguous,
        old_remaining_bytes=old_remaining,
        delta_executable_vs_phase2_oz_bytes=delta_exec_oz,
        delta_footprint_vs_phase2_oz_bytes=delta_fp_oz,
        delta_footprint_vs_phase2_opt2_bytes=delta_fp_opt2,
        usb_mic_failure_margin_bytes=usb_mic_margin,
        upper_bound_physical_headroom_bytes=usb_mic_margin,
        true_physical_headroom_bytes=conservative_headroom,
        min_physical_headroom_bytes=min_headroom_bytes,
        passes_headroom_gate=passes,
    )


def extract_symbol_crates(sym: str) -> tuple[str, str]:
    """Return `(defining_crate, instantiating_crate)` from a Rust v0/legacy mangled symbol."""
    if sym.startswith("_R"):
        crates: list[tuple[int, int, str]] = []
        pos = 0
        while True:
            m = _C_TAG_RE.search(sym, pos)
            if not m:
                break
            n = int(m.group(1))
            ident = sym[m.start(2) : m.start(2) + n]
            if len(ident) == n:
                crates.append((m.start(), m.start(2) + n, ident))
            pos = m.start(2) + max(1, n)
        if crates:
            def_crate = crates[0][2]
            base_sym = sym.split(".")[0]
            _, last_end, last_crate = crates[-1]
            inst_crate = last_crate if last_end == len(base_sym) else def_crate
            return def_crate, inst_crate
    elif sym.startswith("_ZN"):
        m = re.match(r"_ZN(\d+)", sym)
        if m:
            n = int(m.group(1))
            comp = sym[m.end() : m.end() + n]
            if not comp.startswith("_$LT$"):
                return comp, comp
            inner = comp[5:]
            candidates = []
            for part in inner.split("$u20$as$u20$"):
                cleaned = re.sub(r"^(?:\$[a-zA-Z0-9]+\$|_)+", "", part)
                m_id = re.match(r"([a-zA-Z_][a-zA-Z0-9_]*)\.\.", cleaned)
                if m_id:
                    candidates.append(m_id.group(1))
            for c in candidates:
                if c not in {"core", "alloc", "std"}:
                    return c, c
            if candidates:
                return candidates[0], candidates[0]
    return "c_or_other", "c_or_other"


def parse_crate_from_symbol(sym: str, *, use_instantiating: bool = False) -> str:
    """Extract the defining (or instantiating/codegen) crate name from a mangled symbol."""
    def_crate, inst_crate = extract_symbol_crates(sym)
    return inst_crate if use_instantiating else def_crate


def parse_nm_text_sizes(nm_output: str, *, use_instantiating: bool = False) -> tuple[int, dict[str, int]]:
    """Sum defined text symbol sizes per crate from `nm -S --defined-only` output."""
    by_crate: dict[str, int] = defaultdict(int)
    total = 0
    for line in nm_output.splitlines():
        parts = line.split()
        if len(parts) == 4 and parts[2] in ("t", "T", "W", "w"):
            sz = int(parts[1], 16)
            crate = parse_crate_from_symbol(parts[3], use_instantiating=use_instantiating)
            by_crate[crate] += sz
            total += sz
    return total, dict(by_crate)


def measure_archive_crates(
    nm_bin: str, archive_path: Path, *, use_instantiating: bool = False
) -> tuple[int, dict[str, int]]:
    out = subprocess.check_output(
        [nm_bin, "-S", "--defined-only", str(archive_path)],
        text=True,
        stderr=subprocess.DEVNULL,
    )
    return parse_nm_text_sizes(out, use_instantiating=use_instantiating)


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
    parser.add_argument(
        "--min-headroom-bytes",
        type=int,
        default=MIN_PHYSICAL_HEADROOM_BYTES,
        help="Minimum required conservative bytes below proven-bootable phase2-oz (default: 0)",
    )
    parser.add_argument("--oz-archive", type=Path, help="Optional -Oz LTO .a archive for crate diff")
    parser.add_argument("--opt2-archive", type=Path, help="Optional -O2 LTO .a archive for crate diff")
    parser.add_argument("--nm-bin", default="powerpc-eabi-nm", help="nm binary for archive inspection")
    parser.add_argument("--top", type=int, default=20, help="Top N crates to include in diff output")
    args = parser.parse_args(argv)

    report = json.loads(args.code_heap.read_text(encoding="utf-8"))
    audit = audit_code_heap_report(report, min_headroom_bytes=args.min_headroom_bytes)
    out = {"audit": audit.to_dict()}

    if args.oz_archive and args.opt2_archive:
        nm_oz = subprocess.check_output(
            [args.nm_bin, "-S", "--defined-only", str(args.oz_archive)],
            text=True,
            stderr=subprocess.DEVNULL,
        )
        nm_opt2 = subprocess.check_output(
            [args.nm_bin, "-S", "--defined-only", str(args.opt2_archive)],
            text=True,
            stderr=subprocess.DEVNULL,
        )
        oz_total, oz_def = parse_nm_text_sizes(nm_oz, use_instantiating=False)
        opt2_total, opt2_def = parse_nm_text_sizes(nm_opt2, use_instantiating=False)
        _, oz_inst = parse_nm_text_sizes(nm_oz, use_instantiating=True)
        _, opt2_inst = parse_nm_text_sizes(nm_opt2, use_instantiating=True)
        out["archive_diff"] = {
            "oz_total_text_bytes": oz_total,
            "opt2_total_text_bytes": opt2_total,
            "delta_text_bytes": opt2_total - oz_total,
            "top_defining_crates": diff_crate_sizes(oz_def, opt2_def)[: args.top],
            "top_instantiating_crates": diff_crate_sizes(oz_inst, opt2_inst)[: args.top],
        }

    print(json.dumps(out, indent=2))
    return 0 if audit.passes_headroom_gate else 2


if __name__ == "__main__":
    raise SystemExit(main())
