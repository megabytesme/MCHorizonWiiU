#!/usr/bin/env bash
# Reconstruct an assembled RC70 native source tree with Antigravity Phase 1,
# Phase 2, and (when present) Phase 3 patches in exact dependency order.
set -euo pipefail

if (( $# < 1 || $# > 3 )); then
    echo "Usage: $0 <assembled-rc70-source-dir> [--multiplayer]" >&2
    exit 2
fi

SRC=$1
INCLUDE_MULTIPLAYER=0
if (( $# == 2 )); then
    if [[ "$2" == "--multiplayer" ]]; then
        INCLUDE_MULTIPLAYER=1
    else
        echo "Unknown option: $2 (supported: --multiplayer)" >&2
        exit 2
    fi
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
apply_series "$REPO_ROOT/patches/antigravity-phase4"
if (( INCLUDE_MULTIPLAYER == 1 )); then
    apply_series "$REPO_ROOT/patches/antigravity-multiplayer"
fi
echo "Antigravity patches applied cleanly to $SRC."
