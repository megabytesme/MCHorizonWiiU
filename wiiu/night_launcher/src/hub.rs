//! Horizon Night Self-Sufficient Hub Services (Gates P2 & P4):
//! - Startup `releases-v1.json` update checker & direct HTTPS engine/launcher downloader
//!   with SHA-256 verification and CafeOS-safe unlink-before-rename.
//! - On-device streaming `horizon-data.bin` (`HZDATA v2`) Mojang CDN asset preparer
//!   (<= 64 MiB working RAM window, plus PC pre-prepared SD import fallback).
//! - In-launcher `horizon-mods` catalog browser filtered by `horizon_commit` and
//!   engine `capabilities`, downloading `.hmod` packages to `mods/<engine_id>/`.

use crate::engine_registry::{
    ENGINE_CONTRACT_VERSION, EngineCapabilities, EngineManifest, LAUNCHER_ABI, valid_id,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const RELEASES_URL: &str =
    "https://raw.githubusercontent.com/megabytesme/MCHorizonWiiU/master/catalog/releases-v1.json";
pub const LAUNCHER_VERSION: &str = "1.0.0";
const MOJANG_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const HORIZON_MODS_INDEX_URL: &str =
    "https://horizon-rust.github.io/horizon-mods/index.json";
const HZDATA_MAGIC: &[u8; 8] = b"HZDATA\0\0";
const HZDATA_VERSION: u32 = 2;

#[derive(Clone, Debug, Default)]
pub struct ProgressState {
    pub active: bool,
    pub title: String,
    pub detail: String,
    pub received: u64,
    pub total: u64,
    pub done: bool,
    pub error: Option<String>,
    pub result_message: Option<String>,
    pub refresh_engines: bool,
}

impl ProgressState {
    pub fn bar_text(&self) -> String {
        let width = 18usize;
        if self.total > 0 {
            let pct = ((self.received.saturating_mul(100)) / self.total).min(100);
            let filled = ((pct as usize) * width) / 100;
            let mut bar = String::with_capacity(width + 10);
            bar.push('[');
            for i in 0..width {
                bar.push(if i < filled { '#' } else { '-' });
            }
            bar.push_str(&format!("] {pct}%"));
            bar
        } else {
            "[######------------] ...".to_owned()
        }
    }

    pub fn size_text(&self) -> String {
        if self.total > 0 {
            format!(
                "{:.1} / {:.1} MB",
                self.received as f64 / (1024.0 * 1024.0),
                self.total as f64 / (1024.0 * 1024.0)
            )
        } else if self.received > 0 {
            format!("{:.1} MB", self.received as f64 / (1024.0 * 1024.0))
        } else if !self.detail.is_empty() {
            self.detail.clone()
        } else {
            "Connecting...".to_owned()
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LauncherRelease {
    pub version: String,
    pub abi_version: u32,
    pub download_url: String,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CatalogEngineEntry {
    pub id: String,
    pub display_name: String,
    #[serde(default = "default_channel")]
    pub channel: String,
    #[serde(default)]
    pub default: bool,
    pub minecraft_version: String,
    #[serde(default)]
    pub protocol_version: i32,
    #[serde(default)]
    pub data_version: i32,
    #[serde(default)]
    pub horizon_commit: String,
    #[serde(default = "default_abi")]
    pub launcher_abi_min: u32,
    #[serde(default = "default_abi")]
    pub launcher_abi_max: u32,
    #[serde(default = "default_schema")]
    pub resource_schema: u32,
    #[serde(default = "default_archive")]
    pub archive_format: String,
    #[serde(default)]
    pub entrypoint: String,
    pub download_url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub capabilities: EngineCapabilities,
}

impl CatalogEngineEntry {
    pub fn abi_compatible(&self) -> bool {
        self.launcher_abi_min <= LAUNCHER_ABI && LAUNCHER_ABI <= self.launcher_abi_max
    }

    pub fn effective_entrypoint(&self) -> String {
        if self.entrypoint.is_empty() {
            format!("horizon-engine-{}.rpx", self.id)
        } else {
            self.entrypoint.clone()
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReleasesCatalog {
    pub schema_version: u32,
    pub platform: String,
    pub launcher: LauncherRelease,
    pub engines: Vec<CatalogEngineEntry>,
}

#[derive(Clone, Debug)]
pub struct CatalogModEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub summary: String,
    pub description: String,
    pub authors: String,
    pub license: String,
    pub tags: String,
    pub download_url: String,
    pub sha256: String,
    pub installed: bool,
}

/// Folds accented Latin characters and typographic punctuation into clean printable ASCII
/// so the Wii U Night baked ASCII font never renders `?` for accented mod titles/descriptions.
pub fn ascii_fold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            ' '..='~' => out.push(ch),
            '\n' | '\r' | '\t' => out.push(' '),
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => out.push('a'),
            'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' | 'Ā' => out.push('A'),
            'é' | 'è' | 'ê' | 'ë' | 'ē' => out.push('e'),
            'É' | 'È' | 'Ê' | 'Ë' | 'Ē' => out.push('E'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' => out.push('i'),
            'Í' | 'Ì' | 'Î' | 'Ï' | 'Ī' => out.push('I'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' => out.push('o'),
            'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ø' | 'Ō' => out.push('O'),
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => out.push('u'),
            'Ú' | 'Ù' | 'Û' | 'Ü' | 'Ū' => out.push('U'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'Ç' | 'Ć' | 'Č' => out.push('C'),
            'ñ' | 'ń' => out.push('n'),
            'Ñ' | 'Ń' => out.push('N'),
            'ý' | 'ÿ' => out.push('y'),
            'Ý' => out.push('Y'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("AE"),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            '—' | '–' | '−' => out.push('-'),
            '…' => out.push_str("..."),
            '‘' | '’' => out.push('\''),
            '“' | '”' => out.push('"'),
            '•' | '·' => out.push('*'),
            '×' => out.push('x'),
            _ => {}
        }
    }
    out
}

fn default_channel() -> String {
    "latest".to_owned()
}
fn default_abi() -> u32 {
    LAUNCHER_ABI
}
fn default_schema() -> u32 {
    7
}
fn default_archive() -> String {
    "hzdata-v2".to_owned()
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .user_agent("HorizonNight-WiiU/1.0.0")
        .build()
}

/// Runs a network/TLS closure on a dedicated worker thread with a 2 MiB stack
/// so `rustls`/`ring` never overflows the CafeOS main thread stack.
fn with_large_stack<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let handle = std::thread::Builder::new()
        .name("night-net".to_owned())
        .stack_size(2 * 1024 * 1024)
        .spawn(f)
        .map_err(|e| format!("failed to spawn network thread: {e}"))?;
    handle
        .join()
        .map_err(|_| "network worker thread panicked".to_owned())
}

/// Built-in default catalog for instant zero-network startup on a blank SD card.
pub fn builtin_default_catalog() -> ReleasesCatalog {
    ReleasesCatalog {
        schema_version: 1,
        platform: "wiiu".to_owned(),
        launcher: LauncherRelease {
            version: LAUNCHER_VERSION.to_owned(),
            abi_version: LAUNCHER_ABI,
            download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/v1.0.0/MCHorizonWiiU.wuhb".to_owned(),
            sha256: String::new(),
        },
        engines: vec![
            CatalogEngineEntry {
                id: "26.4.1".to_owned(),
                display_name: "Minecraft 26.4.1".to_owned(),
                channel: "latest".to_owned(),
                default: true,
                minecraft_version: "26.4.1".to_owned(),
                protocol_version: 779,
                data_version: 5141,
                horizon_commit: "02ad9d395e".to_owned(),
                launcher_abi_min: LAUNCHER_ABI,
                launcher_abi_max: LAUNCHER_ABI,
                resource_schema: 7,
                archive_format: "hzdata-v2".to_owned(),
                entrypoint: "horizon-engine-26.4.1.rpx".to_owned(),
                download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/v1.0.0/horizon-engine-26.4.1.rpx".to_owned(),
                sha256: "37c5b325bcdf211b68520fc21bef818332ac675deeecf21610dea87469c18cf1".to_owned(),
                size_bytes: 42183831,
                capabilities: EngineCapabilities {
                    content_mods: true,
                    wasm_mods: true,
                    shader_packs: false,
                    baked_native_mods: Vec::new(),
                },
            },
            CatalogEngineEntry {
                id: "26.3".to_owned(),
                display_name: "Minecraft 26.3 (Mod Ecosystem)".to_owned(),
                channel: "legacy-mods".to_owned(),
                default: false,
                minecraft_version: "26.3".to_owned(),
                protocol_version: 777,
                data_version: 5023,
                horizon_commit: "c666da0ce8".to_owned(),
                launcher_abi_min: LAUNCHER_ABI,
                launcher_abi_max: LAUNCHER_ABI,
                resource_schema: 7,
                archive_format: "hzdata-v2".to_owned(),
                entrypoint: "horizon-engine-26.3.rpx".to_owned(),
                download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/v1.0.0/horizon-engine-26.3.rpx".to_owned(),
                sha256: "ce435595c682ec8f8757e18c422785ef07f7a8d743c6aebe44fb26fb0a1bb8d7".to_owned(),
                size_bytes: 40502924,
                capabilities: EngineCapabilities {
                    content_mods: true,
                    wasm_mods: true,
                    shader_packs: false,
                    baked_native_mods: Vec::new(),
                },
            },
        ],
    }
}

/// Loads cached `private/releases-v1.json` or falls back to built-in defaults with zero network I/O.
pub fn load_cached_or_default_catalog(app_root: &Path) -> ReleasesCatalog {
    let cache_path = app_root.join("private").join("releases-v1.json");
    if let Ok(cached) = fs::read_to_string(&cache_path) {
        if let Ok(cat) = serde_json::from_str::<ReleasesCatalog>(&cached) {
            if cat.schema_version == 1 {
                return cat;
            }
        }
    }
    builtin_default_catalog()
}

/// CafeOS-safe atomic replace with optional live progress reporting.
pub fn download_verified_cafe_progress(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    expected_size: u64,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<(u64, String), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let part = dest.with_extension("part");
    let _ = fs::remove_file(&part);

    let agent = http_agent();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("HTTPS GET failed: {e}"))?;
    let content_len = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(expected_size);
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.total = content_len;
            g.received = 0;
        }
    }
    let mut reader = resp.into_reader();
    let mut out = File::create(&part).map_err(|e| format!("create {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let mut last_report = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("download read failed: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])
            .map_err(|e| format!("write failed: {e}"))?;
        hasher.update(&buf[..n]);
        total += n as u64;
        if total - last_report >= 262_144 || (content_len > 0 && total >= content_len) {
            last_report = total;
            if let Some(p) = &progress {
                if let Ok(mut g) = p.lock() {
                    g.received = total;
                    if content_len > 0 {
                        g.total = content_len;
                    }
                }
            }
        }
    }
    out.flush().map_err(|e| format!("flush failed: {e}"))?;
    drop(out);

    let actual_sha = format!("{:x}", hasher.finalize());
    if !expected_sha256.is_empty() && !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "SHA-256 mismatch (expected {}, got {actual_sha})",
            expected_sha256
        ));
    }

    let _ = fs::remove_file(dest);
    fs::rename(&part, dest).map_err(|e| format!("rename to {}: {e}", dest.display()))?;
    Ok((total, actual_sha))
}

/// CafeOS-safe atomic replace: write to `.part`, verify SHA-256 (if non-empty),
/// unlink destination, then rename `.part` -> destination.
pub fn download_verified_cafe(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
) -> Result<(u64, String), String> {
    let url = url.to_owned();
    let dest = dest.to_path_buf();
    let expected = expected_sha256.to_owned();
    with_large_stack(move || download_verified_cafe_progress(&url, &dest, &expected, 0, None))?
}

/// Fetches `releases-v1.json` over HTTPS on a 2 MiB stack worker thread with graceful cache fallback.
pub fn fetch_releases_catalog(app_root: &Path) -> Option<ReleasesCatalog> {
    let root = app_root.to_path_buf();
    with_large_stack(move || {
        let cache_path = root.join("private").join("releases-v1.json");
        let agent = http_agent();
        if let Ok(resp) = agent.get(RELEASES_URL).call() {
            if let Ok(body) = resp.into_string() {
                if let Ok(cat) = serde_json::from_str::<ReleasesCatalog>(&body) {
                    if cat.schema_version == 1 {
                        let _ = fs::create_dir_all(root.join("private"));
                        let _ = fs::write(&cache_path, &body);
                        return Some(cat);
                    }
                }
            }
        }
        Some(load_cached_or_default_catalog(&root))
    })
    .ok()
    .flatten()
}

/// Downloads an engine from `releases-v1.json` straight to `engines/<id>/` with live progress.
pub fn download_engine_with_progress(
    app_root: &Path,
    entry: &CatalogEngineEntry,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    if !valid_id(&entry.id) {
        return Err("invalid engine id".to_owned());
    }
    if !entry.abi_compatible() {
        return Err("Launcher Update Required".to_owned());
    }
    if entry.sha256.is_empty() {
        return Err("Missing expected SHA-256 for engine package".to_owned());
    }
    let dir = app_root.join("engines").join(&entry.id);
    let rpx_name = entry.effective_entrypoint();
    let dest = dir.join(&rpx_name);
    let (bytes, sha256) = download_verified_cafe_progress(
        &entry.download_url,
        &dest,
        &entry.sha256,
        entry.size_bytes,
        progress,
    )?;

    let manifest = EngineManifest {
        contract_version: ENGINE_CONTRACT_VERSION,
        launcher_abi_min: entry.launcher_abi_min,
        launcher_abi_max: entry.launcher_abi_max,
        id: entry.id.clone(),
        display_name: entry.display_name.clone(),
        channel: entry.channel.clone(),
        minecraft_version: entry.minecraft_version.clone(),
        protocol_version: entry.protocol_version,
        data_version: entry.data_version,
        horizon_commit: entry.horizon_commit.clone(),
        resource_schema: entry.resource_schema,
        archive_format: entry.archive_format.clone(),
        entrypoint: rpx_name,
        sha256: Some(sha256),
        resources_rel_path: Some(format!(".local/horizon-client/{}", entry.minecraft_version)),
        capabilities: entry.capabilities.clone(),
        supports_content_mods: None,
        supports_wasm_mods: None,
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|e| format!("serialize manifest: {e}"))?;
    let manifest_path = dir.join("engine.json");
    let manifest_part = dir.join("engine.json.part");
    fs::write(&manifest_part, manifest_json).map_err(|e| format!("write engine.json: {e}"))?;
    let _ = fs::remove_file(&manifest_path);
    fs::rename(&manifest_part, &manifest_path).map_err(|e| format!("rename engine.json: {e}"))?;

    let mb = bytes as f64 / (1024.0 * 1024.0);
    Ok(format!("Installed {} ({mb:.1} MB)", entry.display_name))
}

/// Downloads an engine from `releases-v1.json` straight to `engines/<id>/` and writes `engine.json`.
pub fn download_engine_from_catalog(
    app_root: &Path,
    entry: &CatalogEngineEntry,
) -> Result<String, String> {
    let root = app_root.to_path_buf();
    let entry = entry.clone();
    with_large_stack(move || download_engine_with_progress(&root, &entry, None))?
}

/// Optional self-update of `HorizonWiiU.wuhb` via CafeOS-safe unlink-before-rename.
pub fn download_launcher_update(
    app_root: &Path,
    release: &LauncherRelease,
) -> Result<String, String> {
    if release.sha256.is_empty() {
        return Err("Missing expected SHA-256 for launcher update".to_owned());
    }
    let dest = app_root.join("MCHorizonWiiU.wuhb");
    let (bytes, _) = download_verified_cafe(&release.download_url, &dest, &release.sha256)?;
    let mb = bytes as f64 / (1024.0 * 1024.0);
    Ok(format!(
        "Updated MCHorizonWiiU to v{} ({mb:.1} MB). Restart to apply.",
        release.version
    ))
}

fn pad8(len: u64) -> u64 {
    (len + 7) & !7
}

fn holds_hzdata_file(name: &str) -> bool {
    (name.starts_with("data/") || name.starts_with("assets/") || name.starts_with("worldgen/structure/"))
        && !name.ends_with(".ogg")
}

/// On-device streaming Mojang CDN asset preparer (`HZDATA v2` `horizon-data.bin` + `horizon-resources.json`).
/// Keeps working RAM bounded well under 64 MiB by streaming `client.jar` to SD and packing
/// entries sequentially into `horizon-data.bin`.
pub fn prepare_assets_with_progress(
    app_root: &Path,
    minecraft_version: &str,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    if !valid_id(minecraft_version) {
        return Err("invalid minecraft version".to_owned());
    }
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("Fetching Mojang manifest for {minecraft_version}...");
        }
    }
    let agent = http_agent();
    let manifest_text = agent
        .get(MOJANG_MANIFEST_URL)
        .call()
        .map_err(|e| format!("Mojang manifest fetch failed: {e}"))?
        .into_string()
        .map_err(|e| format!("Mojang manifest read failed: {e}"))?;
    let manifest_json: serde_json::Value =
        serde_json::from_str(&manifest_text).map_err(|e| format!("parse manifest: {e}"))?;
    let ver_url = manifest_json
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|v| v.get("id").and_then(|s| s.as_str()) == Some(minecraft_version))
        })
        .and_then(|v| v.get("url").and_then(|s| s.as_str()))
        .ok_or_else(|| format!("Minecraft {minecraft_version} not found in Mojang manifest"))?;

    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("Downloading {minecraft_version} metadata...");
        }
    }
    let ver_text = agent
        .get(ver_url)
        .call()
        .map_err(|e| format!("version json fetch failed: {e}"))?
        .into_string()
        .map_err(|e| format!("version json read failed: {e}"))?;
    let ver_json: serde_json::Value =
        serde_json::from_str(&ver_text).map_err(|e| format!("parse version json: {e}"))?;
    let client_url = ver_json
        .pointer("/downloads/client/url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing downloads.client.url".to_owned())?;
    let client_sha1 = ver_json
        .pointer("/downloads/client/sha1")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let client_size = ver_json
        .pointer("/downloads/client/size")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let resources_dir = app_root
        .join(".local")
        .join("horizon-client")
        .join(minecraft_version);
    fs::create_dir_all(&resources_dir).map_err(|e| format!("mkdir resources: {e}"))?;

    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("Downloading Minecraft {minecraft_version} client.jar...");
            g.total = client_size;
            g.received = 0;
        }
    }
    let jar_path = resources_dir.join("client.jar.part");
    let (_, client_sha256) = download_verified_cafe_progress(
        client_url,
        &jar_path,
        "",
        client_size,
        progress.clone(),
    )?;

    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("Packing HZDATA v2 archive for {minecraft_version}...");
            g.received = 0;
            g.total = 0;
        }
    }

    let resources_manifest = serde_json::json!({
        "schema": 7,
        "minecraft": minecraft_version,
        "client_sha1": client_sha1,
        "client_sha256": client_sha256,
        "archive": "horizon-data.bin",
        "archive_format": "hzdata-v2"
    });
    let manifest_bytes = serde_json::to_vec_pretty(&resources_manifest)
        .map_err(|e| format!("serialize resources manifest: {e}"))?;

    // Pass 1: collect sorted entry names and uncompressed sizes from client.jar.
    let jar_file = File::open(&jar_path).map_err(|e| format!("open client.jar: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(jar_file).map_err(|e| format!("open client.jar zip: {e}"))?;
    let mut entries: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    for i in 0..zip.len() {
        if let Ok(entry) = zip.by_index_raw(i) {
            if let Ok(name_cow) = entry.name() {
                let name = name_cow.into_owned();
                if !entry.is_dir() && holds_hzdata_file(&name) {
                    entries.insert(name, (i, entry.size()));
                }
            }
        }
    }

    let root_bytes = b"portable";
    let mut name_pool = Vec::<u8>::new();
    let mut name_spans = Vec::<(u32, u32)>::with_capacity(entries.len());
    for name in entries.keys() {
        let off = name_pool.len() as u32;
        name_pool.extend_from_slice(name.as_bytes());
        name_spans.push((off, name.len() as u32));
    }

    let count = entries.len() as u32;
    let header_size = 40u64;
    let index_bytes = count as u64 * 24;
    let payload_start = header_size
        + pad8(root_bytes.len() as u64)
        + pad8(manifest_bytes.len() as u64)
        + index_bytes
        + pad8(name_pool.len() as u64);

    let data_part = resources_dir.join("horizon-data.bin.part");
    let _ = fs::remove_file(&data_part);
    let mut out = File::create(&data_part).map_err(|e| format!("create horizon-data.bin: {e}"))?;
    out.seek(SeekFrom::Start(payload_start))
        .map_err(|e| format!("seek payload: {e}"))?;

    let mut table = Vec::<(u32, u32, u64, u64)>::with_capacity(entries.len());
    let mut copy_buf = vec![0u8; 64 * 1024];
    let mut cur_offset = payload_start;
    for ((_, (zip_idx, _)), (name_off, name_len)) in entries.iter().zip(name_spans.iter()) {
        let mut zentry = zip
            .by_index(*zip_idx)
            .map_err(|e| format!("read zip entry {zip_idx}: {e}"))?;
        let mut written = 0u64;
        loop {
            let n = zentry
                .read(&mut copy_buf)
                .map_err(|e| format!("inflate entry: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&copy_buf[..n])
                .map_err(|e| format!("write payload: {e}"))?;
            written += n as u64;
        }
        table.push((*name_off, *name_len, cur_offset, written));
        cur_offset += written;
    }

    // Write HZDATA v2 header + root + manifest + entries + name pool at offset 0.
    out.seek(SeekFrom::Start(0))
        .map_err(|e| format!("seek header: {e}"))?;
    out.write_all(HZDATA_MAGIC).map_err(|e| e.to_string())?;
    out.write_all(&HZDATA_VERSION.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&count.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(root_bytes.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(manifest_bytes.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(name_pool.len() as u64).to_le_bytes())
        .map_err(|e| e.to_string())?;

    let write_padded = |f: &mut File, bytes: &[u8]| -> std::io::Result<()> {
        f.write_all(bytes)?;
        let rem = (8 - (bytes.len() % 8)) % 8;
        if rem > 0 {
            f.write_all(&[0u8; 8][..rem])?;
        }
        Ok(())
    };
    write_padded(&mut out, root_bytes).map_err(|e| e.to_string())?;
    write_padded(&mut out, &manifest_bytes).map_err(|e| e.to_string())?;
    for (name_off, name_len, data_off, data_len) in &table {
        out.write_all(&name_off.to_le_bytes())
            .map_err(|e| e.to_string())?;
        out.write_all(&name_len.to_le_bytes())
            .map_err(|e| e.to_string())?;
        out.write_all(&data_off.to_le_bytes())
            .map_err(|e| e.to_string())?;
        out.write_all(&data_len.to_le_bytes())
            .map_err(|e| e.to_string())?;
    }
    write_padded(&mut out, &name_pool).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    drop(zip);
    let _ = fs::remove_file(&jar_path);

    let data_dest = resources_dir.join("horizon-data.bin");
    let _ = fs::remove_file(&data_dest);
    fs::rename(&data_part, &data_dest).map_err(|e| format!("rename horizon-data.bin: {e}"))?;

    let manifest_dest = resources_dir.join("horizon-resources.json");
    let manifest_part = resources_dir.join("horizon-resources.json.part");
    fs::write(&manifest_part, &manifest_bytes).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&manifest_dest);
    fs::rename(&manifest_part, &manifest_dest).map_err(|e| e.to_string())?;

    Ok(format!(
        "Prepared {} ({} files in HZDATA v2)",
        minecraft_version, count
    ))
}

fn parse_toml_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                let val = val.trim();
                if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
                    return Some(&val[1..val.len() - 1]);
                }
            }
        }
    }
    None
}

/// Fetches non-native mods from `https://horizon-rust.github.io/horizon-mods/index.json`
/// strictly filtered by `game == engine_id` (per-version aware) and engine capabilities.
pub fn fetch_compatible_mods(
    app_root: &Path,
    engine_id: &str,
    _horizon_commit: &str,
    caps: &EngineCapabilities,
) -> Vec<CatalogModEntry> {
    let mut results = Vec::new();
    let mods_dir = app_root.join("mods").join(engine_id);
    let agent = http_agent();
    let Ok(resp) = agent.get(HORIZON_MODS_INDEX_URL).call() else {
        return results;
    };
    let Ok(body) = resp.into_string() else {
        return results;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&body) else {
        return results;
    };
    let Some(projects) = root.get("projects").and_then(|v| v.as_array()) else {
        return results;
    };
    for proj in projects {
        let Some(id) = proj.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let kind = proj.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let allowed = match kind {
            "mod" => caps.content_mods || caps.wasm_mods,
            "resourcepack" | "datapack" => caps.content_mods,
            "shader" | "shaderpack" => caps.shader_packs,
            _ => false,
        };
        if !allowed {
            continue;
        }
        let Some(versions) = proj.get("versions").and_then(|v| v.as_array()) else {
            continue;
        };
        let matching = versions.iter().find(|v| {
            v.get("game")
                .and_then(|g| g.as_str())
                .is_some_and(|g| g == engine_id)
        });
        let Some(ver_obj) = matching else {
            continue;
        };
        let version = ver_obj
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("latest");
        let Some(file_obj) = ver_obj.get("file").and_then(|v| v.as_object()) else {
            continue;
        };
        let Some(url) = file_obj.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        let sha256 = file_obj
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let name = ascii_fold(proj.get("name").and_then(|v| v.as_str()).unwrap_or(id));
        let summary = ascii_fold(proj.get("summary").and_then(|v| v.as_str()).unwrap_or(""));
        let description = ascii_fold(
            proj.get("description")
                .and_then(|v| v.as_str())
                .unwrap_or(&summary),
        );
        let license = ascii_fold(proj.get("license").and_then(|v| v.as_str()).unwrap_or(""));
        let authors = proj
            .get("authors")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .take(3)
                    .map(ascii_fold)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let tags = proj
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .take(5)
                    .map(|t| format!("#{}", ascii_fold(t)))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let installed = mods_dir.join(format!("{id}.hmod")).is_file();
        results.push(CatalogModEntry {
            id: id.to_owned(),
            name,
            version: ascii_fold(version),
            kind: ascii_fold(kind),
            summary,
            description,
            authors,
            license,
            tags,
            download_url: url.to_owned(),
            sha256: sha256.to_owned(),
            installed,
        });
    }
    results.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    results
}

pub fn install_mod_to_engine_progress(
    app_root: &Path,
    engine_id: &str,
    entry: &CatalogModEntry,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    if entry.sha256.is_empty() {
        return Err(format!("Missing expected SHA-256 for {}", entry.name));
    }
    let dest: PathBuf = app_root
        .join("mods")
        .join(engine_id)
        .join(format!("{}.hmod", entry.id));
    let (bytes, _) =
        download_verified_cafe_progress(&entry.download_url, &dest, &entry.sha256, 0, progress)?;
    let kb = (bytes / 1024).max(1);
    Ok(format!("Installed {} v{} ({kb} KB)", entry.name, entry.version))
}

pub fn install_mod_to_engine(
    app_root: &Path,
    engine_id: &str,
    entry: &CatalogModEntry,
) -> Result<String, String> {
    let root = app_root.to_path_buf();
    let eid = engine_id.to_owned();
    let entry = entry.clone();
    with_large_stack(move || install_mod_to_engine_progress(&root, &eid, &entry, None))?
}
