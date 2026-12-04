#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    printf 'Usage: %s ASSEMBLED_SOURCE NEW_BUILD_DIRECTORY [ordered]\n' "$0" >&2
    exit 2
fi
fixture="$(cd "$(dirname "$0")" && pwd -P)"
case "${3:-basic}" in
    basic) fixture_source="$fixture/fixture.c" ;;
    ordered) fixture_source="$fixture/ordered_fixture.c" ;;
    *) echo 'Unknown fixture mode' >&2; exit 2 ;;
esac
terrain="$(realpath "$1")/wiiu/gx2_terrain"
readback="$fixture/../gx2-explicit-readback"
clear="$fixture/../gx2-tiled-terrain-atlas"
mkdir "$2"
cd "$2"

export DEVKITPRO="${DEVKITPRO:-/opt/devkitpro}"
export DEVKITPPC="${DEVKITPPC:-$DEVKITPRO/devkitPPC}"
export PATH="$DEVKITPRO/tools/bin:$DEVKITPPC/bin:$PATH"
compiler="${CAFEGLSL_COMPILER_EXECUTABLE:-glslcompiler}"
wut="$DEVKITPRO/wut"

sed '1a #define HORIZON_TERRAIN_OPAQUE 1' "$terrain/terrain.frag" > opaque.frag
"$compiler" -vs "$terrain/terrain.vert" -ps "$terrain/terrain.frag" -o stock.gsh
"$compiler" -vs "$terrain/terrain.vert" -ps opaque.frag -o opaque.gsh
sha256sum -c <<'SHADERS'
c07d3b7557e55341a3bfcd3e36cf2dbd048f8473514a8ac26d400878503f7133  stock.gsh
f1f3c06afd7790c23acdc62801e2212620a3488da2367631bde3c5ba0f0ad52f  opaque.gsh
SHADERS
"$compiler" -vs "$clear/draw_clear.vert" -ps "$clear/draw_clear.frag" -o test_color.gsh
for shader in stock opaque test_color; do
    powerpc-eabi-objcopy -I binary -O elf32-powerpc -B powerpc:common "$shader.gsh" "$shader.o"
done
powerpc-eabi-gcc -std=gnu11 -O2 -Wall -Wextra -Werror -D__WIIU__ -mcpu=750 -meabi -mhard-float \
    -ffunction-sections -fdata-sections -I"$wut/include" -I"$terrain" -I"$readback" \
    -specs="$wut/share/wut.specs" -L"$wut/lib" -Wl,--gc-sections \
    "$fixture_source" stock.o opaque.o test_color.o -lwut -o opaque-parity.elf
elf2rpl opaque-parity.elf opaque-parity.rpx
readrpl -h -c -f opaque-parity.rpx >readrpl.txt
sha256sum opaque-parity.rpx stock.gsh opaque.gsh test_color.gsh
