# Horizon Upstream Maintenance & Conflict Assessment

> **Scope:** Bounded offline compatibility assessment on `antigravity/native-performance-phase3` (without migrating the active performance branch).

## 1. Authoritative Revisions

| Component | Revision / Identity | Role |
|---|---|---|
| `MCHorizonWiiU` canonical `main` | `2d420f904` | Canonical Wii U wrapper/patch repo baseline |
| `antigravity/native-performance-phase3` | `440266b9f`+ | Active Phase 3 native performance branch |
| Pinned upstream Horizon source tree | `0a875da91dbb0fdcb7ba8c42c11341aa229af51a` | Base Horizon commit targeted by `patches/0a875da91dbb0fdcb7ba8c42c11341aa229af51a/` and `patches/antigravity-phase{1,2,3}/` |
| Local `HorizonWiiU` workspace (`C:\dev\personal\HorizonWiiU`) | `46620395d91` | Local Horizon checkout (`baseline`) |

## 2. Classification of Engineering Changes

### A. Portable Engine & Build Improvements (Upstream-Compatible)
These changes live in Rust engine/workspace logic or Cargo profiles and do not depend on Cafe GX2 internals:
- **Dedicated-server DCE on non-server targets** (`patches/antigravity-phase3/05-cafe-dce-dedicated-server.patch`): `#[cfg(not(target_os = "cafe"))]` around unreachable `run_dedicated()` in `crates/horizon-client/src/game/runtime/loading_window.rs`.
- **Conservative VisGraph visibility culling & regression suite** (`patches/antigravity-phase1/02-grouped-opaque-visgraph-tiled.patch` VisGraph parts + `83b624c7f` `29/29` fixtures): portable BFS/face-visibility logic.
- **Worker-role priority classification** (`horizon_worker_schedule_should_demote_role` in `patches/antigravity-phase3/01-worker-nice-protect-server-and-save.patch`): role taxonomy separating `MAIN` / `INTEGRATED_TICK` / `REGION_WRITE` from background `STREAM` / `MESH` / `PROTO_SAVE` / `CHUNK_DECODE`.
- **Same-view grouped solid draw cache key & invalidation model** (`wiiu/loading_host/grouped_solid_cache.rs`): portable `CacheKey` + epoch invalidation structure (sections + visibility epochs).

### B. Native Wii U / Cafe-Specific Optimisation Paths
These paths are strictly tied to CafeOS, GX2, MEM1/MEM2, WUT, and `wiiu/loading_host/`:
- **GX2 MEM1 surface placement & retirement** (`tv_cbdb` and atomic `all_cbdb` in `world_scale.{c,rs}`): Cafe `MEMExpHeap` probing (`0xF4000000..0xF6000000`), 2 KiB alignment, and GX2 timestamp retirement.
- **GX2 Re-Z (`DB_SHADER_CONTROL` `0x70`) & grouped two-pass opaque/cutout split** (`wiiu/gx2_terrain/`, `wiiu/loading_host/lib.rs`).
- **GX2 frame overlap (`timestamp_waits`), `overlap_defer_flip`, and `GX2WaitTimeStamp`** (`wiiu/loading_host/loading_host.c`).
- **Cafe core pinning (`main=core1`, `server=core0`, `workers=cores0+2`) and `OSSetThreadPriority` (`worker-nice`)** (`wiiu/loading_host/worker_schedule.c`).
- **Cafe narrow `opt-level=2` Cargo profile (`02-cargo-phase3-render-host-opt2-profile.toml`) & `64 MiB` (`0x04000000`) code-heap budget**.

## 3. Likely Upstream Integration Conflicts
If migrating `patches/0a875da91dbb0fdcb7ba8c42c11341aa229af51a/` + `patches/antigravity-phase{1,2,3}/` to a newer upstream Horizon revision, the primary conflict surfaces are:
1. **`crates/horizon-client/src/game/runtime/loading_window.rs` & `platform/cafe.rs`**: startup/loop refactors, timing-accounting spans (`cafe_performance.rs`), and `run_dedicated` gating.
2. **Terrain & Visibility Pipelines (`horizon-client-render` / `mesher` / `streaming`)**: any upstream change to `TerrainSection`, `SolidPartSplit`, section mesh vertex/index layouts, or `ChunkMesh::visibility` directly impacts `02-grouped-opaque-visgraph-tiled.patch` and `04-grouped-solid-cache-and-lib-hooks.patch`.
3. **`Cargo.toml` / `Cargo.lock` Workspace Member & Dependency Splits**: crate splits (e.g., `horizon-client-render`, `horizon-client-core`) or dependency updates require re-verifying the `64 MiB` physical Cafe code-heap ceiling (`phase3-opt2` currently holds `+215.38 KiB` conservative headroom below `phase2-oz`).
4. **Thread Spawning & Integrated Server Loops**: changes to worker pool creation or `integrated` server tick scheduling affect `worker_schedule.c` role registration.
