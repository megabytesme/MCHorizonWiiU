//! Horizon Night `pulley32be` WASM Precompiler (Gate P3).
//!
//! Moves Cranelift (`.wasm -> pulley32be` `.cwasm`) out of the memory-tight game
//! engine `.rpx`s into `HorizonWiiU.wuhb`, which has >55 MiB of free code heap.
//! Before chain-loading `horizon-engine-<id>.rpx`, Night scans `mods/<id>/*.hmod`
//! and `horizon-wasm-std.wasm`, precompiling any new or changed `.wasm` module
//! into `<app_root>/cache/pulley32be/<sha256>.cwasm`.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use wasmtime::{Config, Engine};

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
    let mut config = Config::new();
    config.shared_memory(false);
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
    wasm_bytes: &[u8],
    report: &mut PrecompileReport,
) {
    report.scanned += 1;
    let digest = format!("{:x}", Sha256::digest(wasm_bytes));
    let dest = cache_dir.join(format!("{digest}.cwasm"));
    if fs::metadata(&dest).is_ok_and(|m| m.is_file() && m.len() > 0) {
        report.cached += 1;
        return;
    }
    match engine.precompile_module(wasm_bytes) {
        Ok(cwasm) => match atomic_write_cafe(&dest, &cwasm) {
            Ok(()) => {
                report.compiled += 1;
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

/// Precompile `horizon-wasm-std.wasm` and all `mod.wasm` entries inside
/// `<app_root>/mods/<engine_id>/*.hmod` into `<app_root>/cache/pulley32be/<sha256>.cwasm`.
pub fn precompile_engine_mods(app_root: &Path, engine_id: &str) -> PrecompileReport {
    let mut report = PrecompileReport::default();
    let cache_dir = app_root.join("cache").join("pulley32be");
    let _ = fs::create_dir_all(&cache_dir);

    let mut targets: Vec<(String, Vec<u8>)> = Vec::new();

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
                targets.push(("horizon-wasm-std.wasm".to_owned(), bytes));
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
                    Ok(Some(bytes)) => targets.push((label, bytes)),
                    Ok(None) => {}
                    Err(e) => report.errors.push(e),
                }
            }
        }
    }

    if targets.is_empty() {
        return report;
    }

    let engine = match build_pulley32be_engine() {
        Ok(engine) => engine,
        Err(e) => {
            report.errors.push(e);
            return report;
        }
    };

    for (label, bytes) in targets {
        precompile_one(&engine, &cache_dir, &label, &bytes, &mut report);
    }

    report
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
