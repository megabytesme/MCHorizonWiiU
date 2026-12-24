#!/usr/bin/env bash
# Give independent build directories the same compiler-visible path.
set -euo pipefail

original=("$@")
supervise=()
while [[ "${1:-}" == "--supervise" ]]; do
    supervise=(--force)
    shift
done

target=build-game
case "${1:-}" in
    --hosted) target=build-hosted; shift ;;
    --hosted-nightly) target=build-hosted-nightly; shift ;;
esac

if (( $# < 2 )); then
    echo "Usage: $0 [--supervise] [--hosted|--hosted-nightly] <build-directory> (--assembly <path>|--source <path>) --inputs <path> [build options]" >&2
    exit 2
fi

destination=$(realpath -m -- "$1")
shift
workspace=/var/tmp/horizon-wiiu-build
for argument in "$@"; do
    case "$argument" in
        --out*) echo "Pass the build directory as the first argument." >&2; exit 2 ;;
    esac
done

if [[ "$destination" == "$workspace" || "$destination" == "$workspace/"* ]]; then
    echo "The destination must be outside the compiler's mount point." >&2
    exit 2
fi

require_build_space() {
    local path=$1
    local minimum=$((8 * 1024 * 1024 * 1024))
    local probe=$path
    while [[ ! -e "$probe" ]]; do
        probe=$(dirname -- "$probe")
    done

    local available
    if ! available=$(df --output=avail -B1 -- "$probe" | tail -n 1 | tr -d '[:space:]'); then
        echo "Could not determine available space for build destination: $probe" >&2
        return 1
    fi
    if [[ ! "$available" =~ ^[0-9]+$ ]]; then
        echo "Could not parse available space for build destination: $probe" >&2
        return 1
    fi
    if (( available < minimum )); then
        printf 'Build destination volume has %s bytes available; this operation needs at least %s bytes.\n' \
            "$available" "$minimum" >&2
        return 1
    fi
}

project=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
guard="$project/wiiu/builder/build_supervision.py"
python3 -B "$guard" "${supervise[@]}" --path "$destination" || {
    status=$?
    if (( status != 10 )); then
        exit "$status"
    fi
    exec python3 -B "$guard" --start "${supervise[@]}" --path "$destination" \
        -- bash "$project/tools/build_cafe_game_isolated.sh" "${original[@]}"
}

# The build directory is bind-mounted over the compiler path, so output uses
# the destination volume. Check that volume before creating either directory.
require_build_space "$destination"

mkdir -p -- "$workspace" "$destination"
if [[ "$(realpath -- "$workspace")" != "$workspace" || -n "$(ls -A -- "$workspace")" ]]; then
    echo "The compiler mount point must be an empty directory: $workspace" >&2
    exit 2
fi

record=$(
    unshare --user --map-root-user --mount bash -c '
        set -euo pipefail
        mount --bind -- "$1" "$2"
        workspace=$2
        mkdir -p -- "$workspace/.port-source"
        mount --bind -- "$3" "$workspace/.port-source"
        builder="$workspace/.port-source/wiiu/builder/build.py"
        target=$4
        shift 4
        if [[ "$target" == "build-hosted-nightly" ]]; then
            export CC_powerpc_nintendo_cafe=powerpc-eabi-gcc
            export AR_powerpc_nintendo_cafe=powerpc-eabi-ar
            export CFLAGS_powerpc_nintendo_cafe="-O2 -mcpu=750 -meabi -mhard-float -ffunction-sections -fdata-sections"
        fi
        python3 -B "$builder" "$target" --output "$workspace" "$@" |
            awk "{ if (NR > 1) print previous > \"/dev/stderr\"; previous=\$0 } END { print previous }"
    ' -- "$destination" "$workspace" "$project" "$target" "$@"
)
if [[ "$record" != "$workspace/build-record.json" && "$record" != "$workspace/"*/build-record.json ]]; then
    echo "The builder did not emit a verified record." >&2
    exit 1
fi
printf '%s\n' "$destination/${record#"$workspace/"}"
