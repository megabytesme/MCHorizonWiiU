//! Horizon Night `pulley32be` WASM Precompiler (Gate P3).
//!
//! Moves Cranelift (`.wasm -> pulley32be` `.cwasm`) out of the memory-tight game
//! engine `.rpx`s into `HorizonWiiU.wuhb`, which has >55 MiB of free code heap.
//! Before chain-loading `horizon-engine-<id>.rpx`, Night scans `mods/<id>/*.hmod`
//! and `horizon-wasm-std.wasm`, precompiling any new or changed `.wasm` module
//! into `<app_root>/cache/pulley32be/<sha256>.cwasm`.

use crate::hub::ProgressState;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use wasmtime::{Config, Engine, Inlining, OptLevel};

unsafe extern "C" {
    fn horizon_cafe_pin_compile_worker(worker_idx: u32) -> u32;
}

fn pin_worker_cb(worker_idx: u32) {
    unsafe {
        horizon_cafe_pin_compile_worker(worker_idx);
    }
}

#[cfg(target_os = "cafe")]
mod cafe_wasmtime_tls {
    use std::cell::Cell;
    thread_local! {
        static SLOTS: [Cell<*mut u8>; 2] = const {
            [Cell::new(core::ptr::null_mut()), Cell::new(core::ptr::null_mut())]
        };
    }

    #[no_mangle]
    pub extern "C" fn wasmtime_tls_get(slot: usize) -> *mut u8 {
        SLOTS.with(|slots| slots.get(slot).map_or(core::ptr::null_mut(), Cell::get))
    }

    #[no_mangle]
    pub extern "C" fn wasmtime_tls_set(slot: usize, ptr: *mut u8) {
        SLOTS.with(|slots| {
            if let Some(cell) = slots.get(slot) {
                cell.set(ptr);
            }
        });
    }
}

#[derive(Default, Debug)]
pub struct PrecompileReport {
    pub scanned: usize,
    pub compiled: usize,
    pub cached: usize,
    pub errors: Vec<String>,
}

fn build_pulley32be_engine() -> Result<Engine, String> {
    const CAFE_WASM_STACK_BYTES: usize = 512 * 1024;
    const CAFE_HOST_HEADROOM_BYTES: usize = 128 * 1024;
    wasmtime::set_compile_worker_hook(pin_worker_cb);
    let mut config = Config::new();
    config.shared_memory(false);
    config.cranelift_opt_level(OptLevel::None);
    config.compiler_inlining(Inlining::No);
    config.debug_info(false);
    config.generate_address_map(false);
    config
        .target("pulley32be")
        .map_err(|e| format!("target pulley32be: {e}"))?;
    config.signals_based_traps(false);
    config.memory_init_cow(false);
    config.memory_reservation(0);
    config.memory_guard_size(0);
    config.max_wasm_stack(CAFE_WASM_STACK_BYTES);
    config.async_stack_size(CAFE_WASM_STACK_BYTES + CAFE_HOST_HEADROOM_BYTES);
    Engine::new(&config).map_err(|e| format!("wasmtime engine init: {e}"))
}

fn atomic_write_cafe(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("cwasm.tmp");
    let _ = fs::remove_file(&tmp);
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
    }
    // CafeOS SD filesystem requires unlinking destination before rename.
    let _ = fs::remove_file(dest);
    fs::rename(&tmp, dest)?;
    Ok(())
}

fn precompile_one(
    engine: &Engine,
    cache_dir: &Path,
    label: &str,
    digest: &str,
    wasm_bytes: &[u8],
    idx: usize,
    total_uncached: usize,
    progress: Option<&Arc<Mutex<ProgressState>>>,
    report: &mut PrecompileReport,
) {
    let dest = cache_dir.join(format!("{digest}.cwasm"));
    let kb = (wasm_bytes.len() / 1024).max(1);
    wasmtime::reset_compile_progress();
    crate::report(&format!(
        "Horizon Night pulley32be [{}/{}] (3-core): compiling {} ({} KB wasm)...",
        idx + 1,
        total_uncached,
        label,
        kb
    ));
    if let Some(p) = progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!(
                "[{}/{}] Compiling {} ({} KB, 3 cores)...",
                idx + 1,
                total_uncached,
                label,
                kb
            );
            g.is_compiling = true;
            g.compile_mod_index = idx + 1;
            g.compile_mod_total = total_uncached;
            g.compile_mod_label = label.to_owned();
            g.received = 0;
            g.total = 0;
            g.speed_bps = 0;
            if g.started_at.is_none() {
                g.started_at = Some(Instant::now());
            }
        }
    }
    let started = Instant::now();
    match engine.precompile_module(wasm_bytes) {
        Ok(cwasm) => match atomic_write_cafe(&dest, &cwasm) {
            Ok(()) => {
                report.compiled += 1;
                let secs = started.elapsed().as_secs_f32();
                crate::report(&format!(
                    "Horizon Night pulley32be [{}/{}] (3-core): compiled {} -> {} KB .cwasm in {:.1}s",
                    idx + 1,
                    total_uncached,
                    label,
                    cwasm.len() / 1024,
                    secs
                ));
            }
            Err(e) => {
                report
                    .errors
                    .push(format!("{label}: write cache failed: {e}"));
            }
        },
        Err(e) => {
            report
                .errors
                .push(format!("{label}: precompile failed: {e}"));
        }
    }
    wasmtime::reset_compile_progress();
    if let Some(p) = progress {
        if let Ok(mut g) = p.lock() {
            g.is_compiling = false;
            g.received = (idx + 1) as u64;
            g.total = total_uncached as u64;
        }
    }
}

fn extract_mod_wasm_from_hmod(hmod_path: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = File::open(hmod_path).map_err(|e| format!("open {}: {e}", hmod_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("zip {}: {e}", hmod_path.display()))?;
    let mut entry = match archive.by_name("mod.wasm") {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(format!("read mod.wasm in {}: {e}", hmod_path.display())),
    };
    let mut bytes = Vec::with_capacity(entry.size().min(16 * 1024 * 1024) as usize);
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| format!("extract mod.wasm in {}: {e}", hmod_path.display()))?;
    Ok(Some(bytes))
}

fn collect_engine_wasm_targets(
    app_root: &Path,
    engine_id: &str,
    report: &mut PrecompileReport,
) -> Vec<(String, String, Vec<u8>)> {
    let mut targets: Vec<(String, String, Vec<u8>)> = Vec::new();
    let cache_dir = app_root.join("cache").join("pulley32be");

    let mut check_and_push = |label: String, bytes: Vec<u8>| {
        report.scanned += 1;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let dest = cache_dir.join(format!("{digest}.cwasm"));
        if fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() > 0) {
            report.cached += 1;
        } else {
            targets.push((label, digest, bytes));
        }
    };

    // 1. Optional shared Rust std wasm next to engine or app root.
    let std_candidates: [PathBuf; 2] = [
        app_root
            .join("engines")
            .join(engine_id)
            .join("horizon-wasm-std.wasm"),
        app_root.join("horizon-wasm-std.wasm"),
    ];
    for std_path in &std_candidates {
        if let Ok(bytes) = fs::read(std_path) {
            if !bytes.is_empty() {
                check_and_push("horizon-wasm-std.wasm".to_owned(), bytes);
                break;
            }
        }
    }

    // 2. Scan mods/<engine_id>/*.hmod for mod.wasm payloads.
    let mods_dir = app_root.join("mods").join(engine_id);
    if let Ok(entries) = fs::read_dir(&mods_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("hmod"))
            {
                let label = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("mod.hmod")
                    .to_owned();
                match extract_mod_wasm_from_hmod(&path) {
                    Ok(Some(bytes)) => check_and_push(label, bytes),
                    Ok(None) => {}
                    Err(e) => report.errors.push(e),
                }
            }
        }
    }

    targets
}

/// Fast check returning how many WASM mods in `mods/<engine_id>/` lack a cached `.cwasm`.
/// Never constructs `wasmtime::Engine`.
pub fn count_uncached_engine_mods(app_root: &Path, engine_id: &str) -> usize {
    let mut report = PrecompileReport::default();
    collect_engine_wasm_targets(app_root, engine_id, &mut report).len()
}

/// Precompiles a single `.hmod` right after installation (with live UI progress).
pub fn precompile_single_hmod(
    app_root: &Path,
    hmod_path: &Path,
    label: &str,
    progress: Option<Arc<Mutex<ProgressState>>>,
) {
    let Ok(Some(bytes)) = extract_mod_wasm_from_hmod(hmod_path) else {
        return;
    };
    let cache_dir = app_root.join("cache").join("pulley32be");
    let _ = fs::create_dir_all(&cache_dir);
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let dest = cache_dir.join(format!("{digest}.cwasm"));
    if fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return;
    }
    let Ok(engine) = build_pulley32be_engine() else {
        return;
    };
    let mut report = PrecompileReport::default();
    precompile_one(
        &engine,
        &cache_dir,
        label,
        &digest,
        &bytes,
        0,
        1,
        progress.as_ref(),
        &mut report,
    );
}

/// Precompile `horizon-wasm-std.wasm` and all uncached `mod.wasm` entries inside
/// `<app_root>/mods/<engine_id>/*.hmod` into `<app_root>/cache/pulley32be/<sha256>.cwasm`.
pub fn precompile_engine_mods_with_progress(
    app_root: &Path,
    engine_id: &str,
    progress: Option<Arc<Mutex<ProgressState>>>,
) -> PrecompileReport {
    let mut report = PrecompileReport::default();
    let cache_dir = app_root.join("cache").join("pulley32be");
    let _ = fs::create_dir_all(&cache_dir);

    let uncached = collect_engine_wasm_targets(app_root, engine_id, &mut report);
    if uncached.is_empty() {
        return report;
    }

    let engine = match build_pulley32be_engine() {
        Ok(engine) => engine,
        Err(e) => {
            report.errors.push(e);
            return report;
        }
    };

    let total = uncached.len();
    for (idx, (label, digest, bytes)) in uncached.into_iter().enumerate() {
        precompile_one(
            &engine,
            &cache_dir,
            &label,
            &digest,
            &bytes,
            idx,
            total,
            progress.as_ref(),
            &mut report,
        );
    }

    report
}

pub fn precompile_engine_mods(app_root: &Path, engine_id: &str) -> PrecompileReport {
    precompile_engine_mods_with_progress(app_root, engine_id, None)
}

/// Removes the precompiled `cache/pulley32be/<sha256>.cwasm` artifact associated
/// with a `.hmod` archive's `mod.wasm` (if present). Must be called before
/// deleting the `.hmod` file.
pub fn remove_mod_cwasm(app_root: &Path, hmod_path: &Path) {
    let Ok(Some(wasm_bytes)) = extract_mod_wasm_from_hmod(hmod_path) else {
        return;
    };
    let digest = format!("{:x}", Sha256::digest(&wasm_bytes));
    let cwasm = app_root
        .join("cache")
        .join("pulley32be")
        .join(format!("{digest}.cwasm"));
    let _ = fs::remove_file(&cwasm);
    let _ = fs::remove_file(cwasm.with_extension("cwasm.tmp"));
}
