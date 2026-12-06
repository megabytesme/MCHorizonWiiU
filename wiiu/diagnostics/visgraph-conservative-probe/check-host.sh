#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
   echo "Usage: $0 ASSEMBLED_SOURCE_DIRECTORY" >&2
   exit 2
fi

source_dir=$(cd "$1" && pwd)
diagnostic_dir=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

cat > "$scratch/glam.rs" <<'RS'
use std::ops::{Add, AddAssign, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl DVec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }
    pub const fn splat(v: f64) -> Self { Self { x: v, y: v, z: v } }
    pub const fn from_array(a: [f64; 3]) -> Self { Self { x: a[0], y: a[1], z: a[2] } }
    pub const fn to_array(self) -> [f64; 3] { [self.x, self.y, self.z] }
    pub fn is_finite(self) -> bool { self.x.is_finite() && self.y.is_finite() && self.z.is_finite() }
    pub fn min(self, rhs: Self) -> Self { Self::new(self.x.min(rhs.x), self.y.min(rhs.y), self.z.min(rhs.z)) }
    pub fn max(self, rhs: Self) -> Self { Self::new(self.x.max(rhs.x), self.y.max(rhs.y), self.z.max(rhs.z)) }
    pub fn length_squared(self) -> f64 { self.x * self.x + self.y * self.y + self.z * self.z }
}

impl Add for DVec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self { Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z) }
}
impl AddAssign for DVec3 {
    fn add_assign(&mut self, rhs: Self) { self.x += rhs.x; self.y += rhs.y; self.z += rhs.z; }
}
impl Sub for DVec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self { Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z) }
}
impl Mul<f64> for DVec3 {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self { Self::new(self.x * rhs, self.y * rhs, self.z * rhs) }
}
RS

cat > "$scratch/log.rs" <<'RS'
#[macro_export]
macro_rules! warn { ($($arg:tt)*) => {}; }
RS

"${RUSTC:-rustc}" --edition 2024 --crate-type lib --crate-name glam "$scratch/glam.rs" -o "$scratch/libglam.rlib"
"${RUSTC:-rustc}" --edition 2024 --crate-type lib --crate-name log "$scratch/log.rs" -o "$scratch/liblog.rlib"

cp "$diagnostic_dir/host_tests.rs" "$scratch/host_tests.rs"
mkdir -p "$scratch/gfx"
ln -s "$source_dir/crates/horizon-client-render/src/gfx/occlusion.rs" "$scratch/gfx/occlusion.rs"

"${RUSTC:-rustc}" --edition 2024 -O -D warnings --test "$scratch/host_tests.rs" \
   --extern glam="$scratch/libglam.rlib" \
   --extern log="$scratch/liblog.rlib" \
   -o "$scratch/visgraph_host_tests"
"$scratch/visgraph_host_tests"
