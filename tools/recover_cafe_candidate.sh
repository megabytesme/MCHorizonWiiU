#!/usr/bin/env bash
# Restore the separately identified, unqualified Cafe 1.1.1 candidate.
set -euo pipefail

if [[ $# != 3 ]]; then
    echo "Usage: $0 STAGE1_ARCHIVE SOURCE_ARCHIVE NEW_DIRECTORY" >&2
    exit 2
fi
stage_archive=$(realpath -e -- "$1")
source_archive=$(realpath -e -- "$2")
destination=$(realpath -m -- "$3")
stage_hash=2af85fed032aed2a2d4dc7f6b70a79363f1ef612ced9469c719e5de0af26c3a3
source_hash=5f44c51d332ad243dca6c24c84524b4ec9268aaf7e31b74785b0b8811b267aef
compiler_hash=37edf984beb618b9efe1ddbddae508b9164b7577d9ac9c5f7e3d9f829404f0f9
target_hash=f13b6900d8f2ed3a042adbf46c4f8a8d1430336e3750103d2c3115cdf65bf724
historical_source=/var/tmp/mchorizon-cafe-source.kok0zpao/rust

check_hash() {
    local actual
    actual=$(sha256sum -- "$1")
    if [[ ${actual%% *} != "$2" ]]; then
        echo "SHA-256 mismatch: $1" >&2
        exit 1
    fi
}
check_hash "$stage_archive" "$stage_hash"
check_hash "$source_archive" "$source_hash"
# Never replace an existing installation. Leave a failed extraction for inspection.
mkdir -- "$destination"
mkdir -- "$destination/source"
tar -xJf "$source_archive" -C "$destination/source"
tar -xJf "$stage_archive" -C "$destination"
for parent in "$destination/stage1/lib/rustlib/src" "$destination/stage1/lib/rustlib/rustc-src"; do
    if [[ ! -L "$parent/rust" || $(readlink -- "$parent/rust") != "$historical_source" ]]; then
        echo "Unexpected candidate source link: $parent/rust" >&2
        exit 1
    fi
    mv -- "$parent/rust" "$parent/rust.original-candidate-link"
    ln -s -- "$destination/source" "$parent/rust"
done
check_hash "$destination/stage1/bin/rustc" "$compiler_hash"
target=$("$destination/stage1/bin/rustc" -Z unstable-options --print target-spec-json --target powerpc-nintendo-cafe | sha256sum)
if [[ ${target%% *} != "$target_hash" ]]; then
    echo "Candidate target specification mismatch" >&2
    exit 1
fi
printf 'Restored candidate sysroot: %s/stage1\n' "$destination"
echo 'This is not the historical 1.1.0 compiler or a release-qualified toolchain.'
