#!/usr/bin/env bash
# Reconstruct an assembled RC70 native source tree with Antigravity Phase 1,
# Phase 2, and (when present) Phase 3 patches in exact dependency order.
set -euo pipefail

if (( $# < 1 || $# > 2 )); then
    echo "Usage: $0 <assembled-rc70-source-dir> [--phase 1|2|3]" >&2
    exit 2
fi

SRC=$1
PHASE=3
if (( $# == 2 )); then
    echo "Pass --phase <1|2|3> as two arguments." >&2
    exit 2
fi

REPO_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)

apply_series() {
    local dir=$1
    if [[ ! -d "$dir" ]]; then
        return 0
    fi
    shopt -s nullglob
    local patches=("$dir"/*.patch)
    shopt -u nullglob
    for p in "${patches[@]}"; do
        echo "Applying ${p#$REPO_ROOT/}..."
        git -C "$SRC" apply --check "$p"
        git -C "$SRC" apply "$p"
    done
}

apply_series "$REPO_ROOT/patches/antigravity-phase1"
apply_series "$REPO_ROOT/patches/antigravity-phase2"
apply_series "$REPO_ROOT/patches/antigravity-phase3"
apply_series "$REPO_ROOT/patches/antigravity-functional"
echo "Antigravity patches applied cleanly to $SRC."
