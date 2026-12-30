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
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub const RELEASES_LATEST_URL: &str =
    "https://github.com/megabytesme/MCHorizonWiiU/releases/latest/download/releases-v1.json";
pub const RELEASES_URL: &str =
    "https://raw.githubusercontent.com/megabytesme/MCHorizonWiiU/master/catalog/releases-v1.json";
pub const LAUNCHER_VERSION: &str = "1.0.9";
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
    pub speed_bps: u64,
    pub done: bool,
    pub error: Option<String>,
    pub result_message: Option<String>,
    pub refresh_engines: bool,
    pub started_at: Option<Instant>,
    pub is_compiling: bool,
    pub compile_mod_index: usize,
    pub compile_mod_total: usize,
    pub compile_mod_label: String,
    pub spinner_tick: u32,
}

fn format_speed(bps: u64) -> String {
    if bps >= 1024 * 1024 {
        format!("{:.2} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{} KB/s", bps / 1024)
    } else {
        String::new()
    }
}

impl ProgressState {
    pub fn elapsed_text(&self) -> String {
        let Some(started) = self.started_at else {
            return String::new();
        };
        let secs = started.elapsed().as_secs();
        format!("{}:{:02}", secs / 60, secs % 60)
    }

    pub fn bar_text(&self) -> String {
        let width = 18usize;
        let spin = match self.spinner_tick % 4 {
            0 => '|',
            1 => '/',
            2 => '-',
            _ => '\\',
        };
        if self.total > 0 {
            let pct = ((self.received.saturating_mul(100)) / self.total).min(100);
            let filled = ((pct as usize) * width) / 100;
            let mut bar = String::with_capacity(width + 14);
            bar.push('[');
            for i in 0..width {
                bar.push(if i < filled { '#' } else { '-' });
            }
            if self.active {
                bar.push_str(&format!("] {pct}% {spin}"));
            } else {
                bar.push_str(&format!("] {pct}%"));
            }
            bar
        } else {
            let pos = (self.spinner_tick as usize) % width;
            let mut bar = String::with_capacity(width + 10);
            bar.push('[');
            for i in 0..width {
                let d = (i + width - pos) % width;
                bar.push(if d < 4 { '#' } else { '-' });
            }
            bar.push_str(&format!("] {spin}"));
            bar
        }
    }

    pub fn size_text(&self) -> String {
        let elapsed = self.elapsed_text();
        if self.is_compiling {
            if self.total > 0 {
                if elapsed.is_empty() {
                    format!("{} / {} funcs (3 cores)", self.received, self.total)
                } else {
                    format!("{} / {} funcs | 3 cores | {elapsed}", self.received, self.total)
                }
            } else if !elapsed.is_empty() {
                format!("Parsing WASM... | 3 cores | {elapsed}")
            } else {
                "Parsing WASM... (3 cores)".to_owned()
            }
        } else {
            let speed = format_speed(self.speed_bps);
            if self.total > 0 && self.total < 65_536 {
                if speed.is_empty() {
                    format!("{} / {}", self.received, self.total)
                } else {
                    format!("{} / {} ({speed})", self.received, self.total)
                }
            } else if self.total > 0 {
                if speed.is_empty() {
                    format!(
                        "{:.1} / {:.1} MB",
                        self.received as f64 / (1024.0 * 1024.0),
                        self.total as f64 / (1024.0 * 1024.0)
                    )
                } else {
                    format!(
                        "{:.1} / {:.1} MB ({speed})",
                        self.received as f64 / (1024.0 * 1024.0),
                        self.total as f64 / (1024.0 * 1024.0)
                    )
                }
            } else if self.received > 0 {
                if speed.is_empty() {
                    format!("{:.1} MB", self.received as f64 / (1024.0 * 1024.0))
                } else {
                    format!(
                        "{:.1} MB ({speed})",
                        self.received as f64 / (1024.0 * 1024.0)
                    )
                }
            } else if !self.detail.is_empty() {
                self.detail.clone()
            } else {
                "Connecting...".to_owned()
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LauncherRelease {
    pub version: String,
    #[serde(default)]
    pub release_tag: String,
    pub abi_version: u32,
    pub download_url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub changelog: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CatalogEngineEntry {
    pub id: String,
    #[serde(default = "default_engine_version")]
    pub engine_version: String,
    #[serde(default)]
    pub release_tag: String,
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
    pub oracles_url: String,
    #[serde(default)]
    pub oracles_sha256: String,
    #[serde(default)]
    pub changelog: Vec<String>,
    #[serde(default)]
    pub capabilities: EngineCapabilities,
    #[serde(default)]
    pub title_id: String,
    #[serde(default)]
    pub install_format: String,
    #[serde(default)]
    pub max_codesize_hex: String,
    #[serde(default)]
    pub wup_zip_url: String,
    #[serde(default)]
    pub wup_zip_sha256: String,
    #[serde(default)]
    pub wup_zip_size_bytes: u64,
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
    pub icon_url: String,
    pub screenshots: Vec<String>,
    pub download_url: String,
    pub sha256: String,
    pub installed: bool,
}

/// Folds accented Latin characters and typographic punctuation into clean printable ASCII
/// while preserving `\n` paragraph breaks for multi-paragraph scrollable descriptions.
pub fn ascii_fold_multiline(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            ' '..='~' => out.push(ch),
            '\n' => out.push('\n'),
            '\r' => {}
            '\t' => out.push(' '),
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

/// Folds accented Latin characters and typographic punctuation into single-line printable ASCII
/// so the Wii U Night baked ASCII font never renders `?` for accented mod titles/labels.
pub fn ascii_fold(input: &str) -> String {
    ascii_fold_multiline(input).replace('\n', " ")
}

/// Extracts `![alt](https://...)` markdown image URLs embedded in mod descriptions/READMEs.
fn extract_markdown_image_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 4 < bytes.len() {
        if bytes[i] == b'!' && bytes[i + 1] == b'[' {
            if let Some(close_bracket) = text[i + 2..].find("](") {
                let url_start = i + 2 + close_bracket + 2;
                if let Some(close_paren) = text[url_start..].find(')') {
                    let raw = text[url_start..url_start + close_paren].trim();
                    let url = raw.split_whitespace().next().unwrap_or("");
                    if url.starts_with("https://") || url.starts_with("http://") {
                        urls.push(url.to_owned());
                    }
                    i = url_start + close_paren + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    urls
}

fn default_channel() -> String {
    "latest".to_owned()
}
fn default_engine_version() -> String {
    "1.0.0".to_owned()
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

/// Builds a shared `rustls::ClientConfig` preferring ChaCha20-Poly1305 ahead of
/// software AES-GCM for PowerPC Espresso (no hardware AES instructions).
fn cafe_tls_config() -> Arc<rustls::ClientConfig> {
    static TLS_CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    Arc::clone(TLS_CONFIG.get_or_init(|| {
        let mut provider = rustls::crypto::ring::default_provider();
        let preferred = [
            rustls::crypto::ring::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
            rustls::crypto::ring::cipher_suite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
            rustls::crypto::ring::cipher_suite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        ];
        let mut ordered = Vec::with_capacity(provider.cipher_suites.len());
        for suite in preferred {
            if !ordered.contains(&suite) {
                ordered.push(suite);
            }
        }
        for suite in provider.cipher_suites {
            if !ordered.contains(&suite) {
                ordered.push(suite);
            }
        }
        provider.cipher_suites = ordered;

        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .expect("default TLS protocol versions")
            .with_root_certificates(root_store)
            .with_no_client_auth();
        Arc::new(cfg)
    }))
}

/// Persistent keep-alive HTTP/HTTPS agent shared across downloads & asset prep
/// so repeat requests to the same host reuse pooled TLS connections.
pub fn http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(120))
            .max_idle_connections(16)
            .max_idle_connections_per_host(8)
            .no_delay(true)
            .tls_config(cafe_tls_config())
            .user_agent("HorizonNight-WiiU/1.0.8")
            .build()
    })
}

fn catalog_http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(5))
            .max_idle_connections(4)
            .max_idle_connections_per_host(2)
            .no_delay(true)
            .tls_config(cafe_tls_config())
            .user_agent("HorizonNight-WiiU/1.0.8")
            .build()
    })
}

fn read_custom_catalog_url(app_root: &Path) -> Option<String> {
    for rel in ["private/custom-catalog-url.txt", "custom-catalog-url.txt"] {
        if let Ok(raw) = fs::read_to_string(app_root.join(rel)) {
            let trimmed = raw.trim();
            if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn fetch_live_catalog_sync(app_root: &Path) -> Option<ReleasesCatalog> {
    let agent = catalog_http_agent();
    let mut urls: Vec<String> = Vec::with_capacity(3);
    if let Some(custom) = read_custom_catalog_url(app_root) {
        urls.push(custom);
    }
    urls.push(RELEASES_LATEST_URL.to_owned());
    urls.push(RELEASES_URL.to_owned());

    let cache_path = app_root.join("private").join("releases-v1.json");
    for url in &urls {
        let Ok(resp) = agent.get(url).call() else {
            continue;
        };
        let Ok(body) = resp.into_string() else {
            continue;
        };
        if !body.trim_start().starts_with('{') {
            continue;
        }
        if let Ok(cat) = serde_json::from_str::<ReleasesCatalog>(&body) {
            if cat.schema_version == 1 && !cat.engines.is_empty() {
                let _ = fs::create_dir_all(app_root.join("private"));
                let _ = fs::write(&cache_path, &body);
                return Some(cat);
            }
        }
    }
    None
}

unsafe extern "C" {
    fn horizon_cafe_spread_worker_core(slot: u32) -> u32;
}

pub fn spread_worker_core(slot: u32) {
    unsafe {
        horizon_cafe_spread_worker_core(slot);
    }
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
        .spawn(move || {
            spread_worker_core(0xFFFF_FFFF);
            f()
        })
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
            release_tag: "v1.0.9".to_owned(),
            abi_version: LAUNCHER_ABI,
            download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/v1.0.9/MCHorizonWiiU.wuhb".to_owned(),
            sha256: String::new(),
            size_bytes: 0,
            changelog: Vec::new(),
        },
        engines: vec![
            CatalogEngineEntry {
                id: "26.4.1".to_owned(),
                engine_version: "1.0.1".to_owned(),
                release_tag: "engine-26.4.1-v1.0.1".to_owned(),
                display_name: "Minecraft 26.4.1 Engine v1.0.1".to_owned(),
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
                download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/engine-26.4.1-v1.0.1/horizon-engine-26.4.1.rpx".to_owned(),
                sha256: String::new(),
                size_bytes: 0,
                oracles_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/engine-26.4.1-v1.0.1/horizon-oracles-26.4.1.zip".to_owned(),
                oracles_sha256: "59621194acfe49f2d3f8c7d852960a4866e6c54fa335368d108b40bd81c3a2dc".to_owned(),
                changelog: Vec::new(),
                capabilities: EngineCapabilities {
                    content_mods: true,
                    wasm_mods: true,
                    shader_packs: false,
                    baked_native_mods: Vec::new(),
                },
                title_id: "00050000104D4301".to_owned(),
                install_format: "wup".to_owned(),
                max_codesize_hex: String::new(),
                wup_zip_url: String::new(),
                wup_zip_sha256: String::new(),
                wup_zip_size_bytes: 0,
            },
            CatalogEngineEntry {
                id: "26.3".to_owned(),
                engine_version: "1.0.1".to_owned(),
                release_tag: "engine-26.3-v1.0.1".to_owned(),
                display_name: "Minecraft 26.3 Engine v1.0.1".to_owned(),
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
                download_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/engine-26.3-v1.0.1/horizon-engine-26.3.rpx".to_owned(),
                sha256: String::new(),
                size_bytes: 0,
                oracles_url: "https://github.com/megabytesme/MCHorizonWiiU/releases/download/engine-26.3-v1.0.1/horizon-oracles-26.3.zip".to_owned(),
                oracles_sha256: "7c94a2565337ecb7278e9f46dd97b0712dddda2a673765f071a09ff90874561b".to_owned(),
                changelog: Vec::new(),
                capabilities: EngineCapabilities {
                    content_mods: true,
                    wasm_mods: true,
                    shader_packs: false,
                    baked_native_mods: Vec::new(),
                },
                title_id: "00050000104D4302".to_owned(),
                install_format: "wup".to_owned(),
                max_codesize_hex: String::new(),
                wup_zip_url: String::new(),
                wup_zip_sha256: String::new(),
                wup_zip_size_bytes: 0,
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

/// CafeOS-safe atomic replace with producer-consumer pipelined HTTPS->SDIO I/O
/// (64 KiB TLS read chunks -> bounded channel -> SHA-256 + 512 KiB `BufWriter`)
/// and live transfer-speed reporting.
pub fn download_verified_cafe_progress(
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    expected_size: u64,
    progress: Option<Arc<Mutex<ProgressState>>>,
) -> Result<(u64, String), String> {
    const CHUNK_SIZE: usize = 64 * 1024;
    const PIPELINE_DEPTH: usize = 12;
    const SD_BUF_CAPACITY: usize = 512 * 1024;

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let part = if dest.extension().and_then(|e| e.to_str()) == Some("part") {
        dest.with_extension("tmp")
    } else {
        dest.with_extension("part")
    };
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
            g.speed_bps = 0;
        }
    }

    let out_file = File::create(&part).map_err(|e| format!("create {}: {e}", part.display()))?;
    let (data_tx, data_rx) = mpsc::sync_channel::<Vec<u8>>(PIPELINE_DEPTH);
    let (free_tx, free_rx) = mpsc::sync_channel::<Vec<u8>>(PIPELINE_DEPTH);
    for _ in 0..PIPELINE_DEPTH {
        let _ = free_tx.send(vec![0u8; CHUNK_SIZE]);
    }

    let writer_progress = progress.clone();
    let writer_handle = std::thread::Builder::new()
        .name("night-sd-writer".to_owned())
        .stack_size(512 * 1024)
        .spawn(move || -> Result<(u64, String), String> {
            spread_worker_core(1);
            let mut out = BufWriter::with_capacity(SD_BUF_CAPACITY, out_file);
            let mut hasher = Sha256::new();
            let mut total = 0u64;
            let mut last_report_bytes = 0u64;
            let started = Instant::now();
            let mut last_report_at = started;

            while let Ok(mut chunk) = data_rx.recv() {
                if !chunk.is_empty() {
                    out.write_all(&chunk)
                        .map_err(|e| format!("write failed: {e}"))?;
                    hasher.update(&chunk);
                    total += chunk.len() as u64;
                }
                chunk.resize(CHUNK_SIZE, 0);
                let _ = free_tx.send(chunk);

                let now = Instant::now();
                let should_report = total - last_report_bytes >= 262_144
                    || now.duration_since(last_report_at) >= Duration::from_millis(250)
                    || (content_len > 0 && total >= content_len);
                if should_report {
                    last_report_bytes = total;
                    last_report_at = now;
                    let elapsed_ms = now.duration_since(started).as_millis().max(1) as u64;
                    let bps = total.saturating_mul(1000) / elapsed_ms;
                    if let Some(p) = &writer_progress {
                        if let Ok(mut g) = p.lock() {
                            g.received = total;
                            if content_len > 0 {
                                g.total = content_len;
                            }
                            g.speed_bps = bps;
                        }
                    }
                }
            }
            out.flush().map_err(|e| format!("flush failed: {e}"))?;
            let actual_sha = format!("{:x}", hasher.finalize());
            Ok((total, actual_sha))
        })
        .map_err(|e| format!("spawn writer thread: {e}"))?;

    let mut reader = resp.into_reader();
    let mut read_err: Option<String> = None;
    loop {
        let mut buf = match free_rx.recv() {
            Ok(b) => b,
            Err(_) => break,
        };
        if buf.len() < CHUNK_SIZE {
            buf.resize(CHUNK_SIZE, 0);
        }
        match reader.read(&mut buf[..CHUNK_SIZE]) {
            Ok(0) => break,
            Ok(n) => {
                buf.truncate(n);
                if data_tx.send(buf).is_err() {
                    break;
                }
            }
            Err(e) => {
                read_err = Some(format!("download read failed: {e}"));
                break;
            }
        }
    }
    drop(data_tx);

    let writer_res = writer_handle
        .join()
        .map_err(|_| "SD writer thread panicked".to_owned())?;
    if let Some(err) = read_err {
        let _ = fs::remove_file(&part);
        return Err(err);
    }
    let (total, actual_sha) = match writer_res {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
    };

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
        fetch_live_catalog_sync(&root).or_else(|| Some(load_cached_or_default_catalog(&root)))
    })
    .ok()
    .flatten()
}

#[cfg(target_os = "cafe")]
unsafe extern "C" {
    fn horizon_wup_install_title(
        wup_sd_dir: *const std::ffi::c_char,
        use_usb: i32,
        expected_tid: u64,
        progress_cb: Option<extern "C" fn(u64, u64)>,
        err_buf: *mut std::ffi::c_char,
        err_buf_len: u32,
    ) -> i32;
}

static WUP_ACTIVE_PROGRESS: Mutex<Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>> =
    Mutex::new(None);

extern "C" fn wup_install_progress_cb(done: u64, total: u64) {
    if let Ok(slot) = WUP_ACTIVE_PROGRESS.lock() {
        if let Some(ref prog) = *slot {
            if let Ok(mut g) = prog.lock() {
                g.received = done;
                g.total = total;
                let pct = if total > 0 {
                    (done.saturating_mul(100) / total).min(100)
                } else {
                    0
                };
                g.detail = format!("Installing WUP title ({pct}%)...");
            }
        }
    }
}

fn sd_to_mcp_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix("/vol/external01/") {
        format!("/vol/app_sd/{rest}")
    } else if let Some(rest) = raw.strip_prefix("fs:/vol/external01/") {
        format!("/vol/app_sd/{rest}")
    } else if let Some(rest) = raw.strip_prefix("sd:/") {
        format!("/vol/app_sd/{rest}")
    } else {
        raw.into_owned()
    }
}

pub fn read_wup_target_usb(app_root: &Path, has_usb: bool) -> bool {
    if !has_usb {
        return false;
    }
    let p = app_root.join("private").join("wup-target.txt");
    match fs::read_to_string(p) {
        Ok(s) => !s.trim().eq_ignore_ascii_case("nand") && !s.trim().eq_ignore_ascii_case("mlc"),
        Err(_) => true, // default to USB when USB is attached
    }
}

pub fn write_wup_target_usb(app_root: &Path, use_usb: bool) {
    let priv_dir = app_root.join("private");
    let _ = fs::create_dir_all(&priv_dir);
    let _ = fs::write(
        priv_dir.join("wup-target.txt"),
        if use_usb { "usb\n" } else { "nand\n" },
    );
}

fn write_engine_manifest_atomic(dir: &Path, manifest: &EngineManifest) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create engine dir: {e}"))?;
    let manifest_json =
        serde_json::to_string_pretty(manifest).map_err(|e| format!("serialize manifest: {e}"))?;
    let manifest_path = dir.join("engine.json");
    let manifest_part = dir.join("engine.json.part");
    fs::write(&manifest_part, manifest_json).map_err(|e| format!("write engine.json: {e}"))?;
    let _ = fs::remove_file(&manifest_path);
    fs::rename(&manifest_part, &manifest_path).map_err(|e| format!("rename engine.json: {e}"))?;
    Ok(())
}

/// Downloads an engine from `releases-v1.json` (preferring WUP zip when available)
/// and installs via `MCP_InstallTitleAsync` or RPX into `engines/<id>/`.
pub fn download_engine_with_progress_target(
    app_root: &Path,
    entry: &CatalogEngineEntry,
    use_usb: bool,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    if !valid_id(&entry.id) {
        return Err("invalid engine id".to_owned());
    }
    let mut live_entry = entry.clone();
    if let Some(cat) = fetch_live_catalog_sync(app_root) {
        if let Some(found) = cat.engines.into_iter().find(|e| e.id == entry.id) {
            live_entry = found;
        }
    }
    let entry = &live_entry;
    if !entry.abi_compatible() {
        return Err("Launcher Update Required".to_owned());
    }

    let dir = app_root.join("engines").join(&entry.id);
    let rpx_name = entry.effective_entrypoint();

    if entry.install_format.eq_ignore_ascii_case("wup")
        && !entry.wup_zip_url.is_empty()
        && !entry.wup_zip_sha256.is_empty()
    {
        // Pre-flight check BEFORE downloading wup.zip or calling MCP_InstallTitleAsync.
        if !sigpatches_installed() {
            return Ok("SIGPATCHES_NEEDED".to_owned());
        }

        let stage_dir = app_root.join("cache").join("wup-stage").join(&entry.id);
        let _ = fs::remove_dir_all(&stage_dir);
        let extract_dir = stage_dir.join("wup");
        fs::create_dir_all(&extract_dir).map_err(|e| format!("create wup stage dir: {e}"))?;
        let zip_path = stage_dir.join("engine.wup.zip");
        let (bytes, _sha) = download_verified_cafe_progress(
            &entry.wup_zip_url,
            &zip_path,
            &entry.wup_zip_sha256,
            entry.wup_zip_size_bytes,
            progress.clone(),
        )?;

        if let Some(ref p) = progress {
            if let Ok(mut g) = p.lock() {
                g.detail = "Extracting WUP package...".to_owned();
                g.received = 0;
                g.total = 0;
            }
        }
        {
            let file = fs::File::open(&zip_path).map_err(|e| format!("open wup zip: {e}"))?;
            let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("read wup zip: {e}"))?;
            for i in 0..archive.len() {
                let mut zf = archive.by_index(i).map_err(|e| format!("zip entry: {e}"))?;
                let Some(rel) = zf.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                if zf.is_dir() {
                    let _ = fs::create_dir_all(extract_dir.join(&rel));
                    continue;
                }
                let out_path = extract_dir.join(&rel);
                if let Some(parent) = out_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut out_f =
                    fs::File::create(&out_path).map_err(|e| format!("extract file: {e}"))?;
                std::io::copy(&mut zf, &mut out_f).map_err(|e| format!("copy zip entry: {e}"))?;
                let _ = out_f.sync_all();
            }
        }
        let _ = fs::remove_file(&zip_path);

        if let Some(ref p) = progress {
            if let Ok(mut g) = p.lock() {
                g.detail = if use_usb {
                    "Installing WUP title to USB..."
                } else {
                    "Installing WUP title to NAND..."
                }
                .to_owned();
            }
            if let Ok(mut slot) = WUP_ACTIVE_PROGRESS.lock() {
                *slot = Some(std::sync::Arc::clone(p));
            }
        }

        let mcp_path = sd_to_mcp_path(&extract_dir);
        let expected_tid = crate::engine_registry::parse_title_id(&entry.title_id).unwrap_or(0);
        let mut err_buf = [0u8; 256];
        #[cfg(target_os = "cafe")]
        let inst_rc = {
            let c_path =
                std::ffi::CString::new(mcp_path.as_str()).map_err(|_| "invalid mcp path".to_owned())?;
            unsafe {
                horizon_wup_install_title(
                    c_path.as_ptr(),
                    if use_usb { 1 } else { 0 },
                    expected_tid,
                    Some(wup_install_progress_cb),
                    err_buf.as_mut_ptr().cast(),
                    err_buf.len() as u32,
                )
            }
        };
        #[cfg(not(target_os = "cafe"))]
        let inst_rc: i32 = {
            let _ = (mcp_path, expected_tid, use_usb, &mut err_buf);
            wup_install_progress_cb(0, 0);
            -1
        };

        if let Ok(mut slot) = WUP_ACTIVE_PROGRESS.lock() {
            *slot = None;
        }
        let _ = fs::remove_dir_all(&stage_dir);

        if inst_rc != 0 {
            let diag = std::ffi::CStr::from_bytes_until_nul(&err_buf)
                .ok()
                .and_then(|s| s.to_str().ok())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_owned())
                .unwrap_or_else(|| format!("MCP rc=0x{:08x}", inst_rc as u32));
            return Err(format!("WUP install failed: {diag}"));
        }

        let manifest = EngineManifest {
            contract_version: ENGINE_CONTRACT_VERSION,
            launcher_abi_min: entry.launcher_abi_min,
            launcher_abi_max: entry.launcher_abi_max,
            id: entry.id.clone(),
            engine_version: entry.engine_version.clone(),
            release_tag: entry.release_tag.clone(),
            display_name: entry.display_name.clone(),
            channel: entry.channel.clone(),
            minecraft_version: entry.minecraft_version.clone(),
            protocol_version: entry.protocol_version,
            data_version: entry.data_version,
            horizon_commit: entry.horizon_commit.clone(),
            resource_schema: entry.resource_schema,
            archive_format: entry.archive_format.clone(),
            entrypoint: rpx_name,
            sha256: if entry.sha256.is_empty() {
                None
            } else {
                Some(entry.sha256.clone())
            },
            resources_rel_path: Some(format!(".local/horizon-client/{}", entry.minecraft_version)),
            oracles_url: entry.oracles_url.clone(),
            oracles_sha256: entry.oracles_sha256.clone(),
            changelog: entry.changelog.clone(),
            capabilities: entry.capabilities.clone(),
            title_id: entry.title_id.clone(),
            install_format: "wup".to_owned(),
            max_codesize_hex: entry.max_codesize_hex.clone(),
            wup_zip_url: entry.wup_zip_url.clone(),
            wup_zip_sha256: entry.wup_zip_sha256.clone(),
            supports_content_mods: None,
            supports_wasm_mods: None,
        };
        write_engine_manifest_atomic(&dir, &manifest)?;
        let mb = bytes as f64 / (1024.0 * 1024.0);
        let target_label = if use_usb { "USB" } else { "NAND" };
        return Ok(format!(
            "Installed {} WUP to {target_label} ({mb:.1} MB)",
            entry.display_name
        ));
    }

    if entry.sha256.is_empty() {
        return Err("Missing expected SHA-256 for engine package".to_owned());
    }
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
        engine_version: entry.engine_version.clone(),
        release_tag: entry.release_tag.clone(),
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
        oracles_url: entry.oracles_url.clone(),
        oracles_sha256: entry.oracles_sha256.clone(),
        changelog: entry.changelog.clone(),
        capabilities: entry.capabilities.clone(),
        title_id: entry.title_id.clone(),
        install_format: entry.install_format.clone(),
        max_codesize_hex: entry.max_codesize_hex.clone(),
        wup_zip_url: entry.wup_zip_url.clone(),
        wup_zip_sha256: entry.wup_zip_sha256.clone(),
        supports_content_mods: None,
        supports_wasm_mods: None,
    };
    write_engine_manifest_atomic(&dir, &manifest)?;

    let mb = bytes as f64 / (1024.0 * 1024.0);
    Ok(format!("Installed {} ({mb:.1} MB)", entry.display_name))
}

/// Downloads an engine from `releases-v1.json` straight to `engines/<id>/` with live progress.
/// Refreshes live `releases-v1.json` first so a stale cached/builtin SHA-256 never fails verification.
pub fn download_engine_with_progress(
    app_root: &Path,
    entry: &CatalogEngineEntry,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    download_engine_with_progress_target(app_root, entry, false, progress)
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

pub const SIGPATCHES_PATH: &str =
    "/vol/external01/wiiu/environments/aroma/modules/setup/01_sigpatches.rpx";
pub const SIGPATCHES_URL: &str =
    "https://github.com/marco-calautti/SigpatchesModuleWiiU/releases/download/1.2/01_sigpatches.rpx";
pub const SIGPATCHES_SHA256: &str =
    "41f9409f0c615cf3276e647bcad44a4723389388342f0e2b8994527651a38776";
pub const SIGPATCHES_SIZE: u64 = 14409;

pub fn sigpatches_installed() -> bool {
    Path::new(SIGPATCHES_PATH).is_file()
}

pub fn download_sigpatches_progress(
    progress: Option<Arc<Mutex<ProgressState>>>,
) -> Result<String, String> {
    let dest = Path::new(SIGPATCHES_PATH);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create Aroma setup dir: {e}"))?;
    }
    let tmp = dest.with_extension("rpx.tmp");
    let _ = fs::remove_file(&tmp);
    let (_bytes, _hash) = download_verified_cafe_progress(
        SIGPATCHES_URL,
        &tmp,
        SIGPATCHES_SHA256,
        SIGPATCHES_SIZE,
        progress,
    )?;
    if let Ok(f) = fs::File::open(&tmp) {
        let _ = f.sync_all();
    }
    // CafeOS FAT requires removing an existing target before rename.
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to install 01_sigpatches.rpx: {e}")
    })?;
    if let Ok(f) = fs::File::open(dest) {
        let _ = f.sync_all();
    }
    Ok("REBOOT_FOR_SIGPATCHES".to_owned())
}

/// Single in-process self-update of `MCHorizonWiiU.wuhb`:
/// 1) Downloads & SHA-256-verifies `MCHorizonWiiU.wuhb.pending` on SD.
/// 2) Caller calls `RL_UnmountCurrentRunningBundle()` via `homebrew_rpx_loader`
///    to release IOSU's `wuhbrom:` handle, swaps `.pending` -> `.wuhb` cleanly,
///    shuts down `AXQuit()`, and calls `RL_LaunchHomebrew()` to restart into
///    the new version in one hop.
pub fn download_launcher_update_progress(
    app_root: &Path,
    release: &LauncherRelease,
    progress: Option<Arc<Mutex<ProgressState>>>,
) -> Result<String, String> {
    if release.sha256.is_empty() {
        return Err("Missing expected SHA-256 for launcher update".to_owned());
    }
    let pending = app_root.join("MCHorizonWiiU.wuhb.pending");
    let (bytes, _) = download_verified_cafe_progress(
        &release.download_url,
        &pending,
        &release.sha256,
        release.size_bytes,
        progress,
    )?;

    let mb = bytes as f64 / (1024.0 * 1024.0);
    Ok(format!("APPLY_SELF_UPDATE:{}:{mb:.1}", release.version))
}

/// Optional self-update of `MCHorizonWiiU.wuhb` via CafeOS-safe unlink-before-rename.
pub fn download_launcher_update(
    app_root: &Path,
    release: &LauncherRelease,
) -> Result<String, String> {
    let root = app_root.to_path_buf();
    let release = release.clone();
    with_large_stack(move || download_launcher_update_progress(&root, &release, None))?
}

fn pad8(len: u64) -> u64 {
    (len + 7) & !7
}

fn holds_hzdata_file(name: &str) -> bool {
    (name.starts_with("data/") || name.starts_with("assets/") || name.starts_with("worldgen/structure/"))
        && !name.ends_with(".ogg")
}

fn oracle_zip_sha256_for(minecraft_version: &str) -> &'static str {
    match minecraft_version {
        "26.4.1" => "59621194acfe49f2d3f8c7d852960a4866e6c54fa335368d108b40bd81c3a2dc",
        "26.3" => "7c94a2565337ecb7278e9f46dd97b0712dddda2a673765f071a09ff90874561b",
        _ => "",
    }
}

fn extract_zip_to_dir<F>(
    zip_path: &Path,
    dest_dir: &Path,
    filter: F,
    progress: Option<&std::sync::Arc<std::sync::Mutex<ProgressState>>>,
    label: &str,
) -> Result<u64, String>
where
    F: Fn(&str) -> bool,
{
    let file = File::open(zip_path).map_err(|e| format!("open zip: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("parse zip: {e}"))?;
    let total = zip.len() as u64;
    let mut extracted = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        let Ok(name_cow) = entry.name() else {
            continue;
        };
        let name = name_cow.into_owned();
        if entry.is_dir() || name.is_empty() || name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
            continue;
        }
        if !filter(&name) {
            continue;
        }
        let out_path = dest_dir.join(&name);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let out_file = File::create(&out_path).map_err(|e| format!("create {name}: {e}"))?;
        let mut out = BufWriter::with_capacity(128 * 1024, out_file);
        loop {
            let n = entry.read(&mut buf).map_err(|e| format!("inflate {name}: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("write {name}: {e}"))?;
        }
        out.flush().map_err(|e| format!("flush {name}: {e}"))?;
        extracted += 1;
        if let Some(p) = progress {
            if extracted % 80 == 0 || (i as u64) + 1 == total {
                if let Ok(mut g) = p.lock() {
                    g.detail = format!("{label} ({}/{total})...", i + 1);
                    g.received = (i as u64) + 1;
                    g.total = total;
                    g.speed_bps = 0;
                }
            }
        }
    }
    Ok(extracted)
}

/// Self-contained one-click on-device asset preparer:
/// 1) Downloads & verifies Horizon parity oracles (`horizon-oracles-<ver>.zip`, ~7.5 MB).
/// 2) Streams Mojang official `client.jar` (~40 MB) and extracts `assets/`, `data/`, `pack.png`.
/// 3) Writes `registries.json` last as an atomic readiness gate.
pub fn prepare_assets_with_progress(
    app_root: &Path,
    minecraft_version: &str,
    progress: Option<std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<String, String> {
    if !valid_id(minecraft_version) {
        return Err("invalid minecraft version".to_owned());
    }
    let resources_dir = app_root
        .join(".local")
        .join("horizon-client")
        .join(minecraft_version);
    fs::create_dir_all(&resources_dir).map_err(|e| format!("mkdir resources: {e}"))?;

    // Phase 1: Download & extract Horizon parity oracles (resolved from catalog, never hardcoded to v1.0.0)
    let cat = fetch_live_catalog_sync(app_root)
        .unwrap_or_else(|| load_cached_or_default_catalog(app_root));
    let cat_match = cat
        .engines
        .iter()
        .find(|e| e.minecraft_version == minecraft_version || e.id == minecraft_version);
    let oracle_url = cat_match
        .filter(|e| !e.oracles_url.is_empty())
        .map(|e| e.oracles_url.clone())
        .unwrap_or_else(|| {
            format!(
                "https://github.com/megabytesme/MCHorizonWiiU/releases/download/engine-{minecraft_version}-v1.0.0/horizon-oracles-{minecraft_version}.zip"
            )
        });
    let expected_oracle_sha = cat_match
        .filter(|e| !e.oracles_sha256.is_empty())
        .map(|e| e.oracles_sha256.clone())
        .unwrap_or_else(|| oracle_zip_sha256_for(minecraft_version).to_owned());
    let oracle_zip = resources_dir.join("horizon-oracles.zip");
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("[1/4] Downloading Minecraft {minecraft_version} parity data...");
            g.received = 0;
            g.total = 0;
        }
    }
    download_verified_cafe_progress(&oracle_url, &oracle_zip, &expected_oracle_sha, 0, progress.clone())?;
    extract_zip_to_dir(
        &oracle_zip,
        &resources_dir,
        |name| name != "registries.json",
        progress.as_ref(),
        "[1/4] Extracting parity data",
    )?;

    // Phase 2: Fetch Mojang official manifest & stream client.jar
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("[2/4] Fetching Mojang manifest for {minecraft_version}...");
            g.received = 0;
            g.total = 0;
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
    let client_size = ver_json
        .pointer("/downloads/client/size")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("[2/4] Downloading Minecraft {minecraft_version} assets...");
            g.total = client_size;
            g.received = 0;
        }
    }
    let jar_path = resources_dir.join("client.jar");
    download_verified_cafe_progress(client_url, &jar_path, "", client_size, progress.clone())?;

    // Phase 3: Download real title panorama faces concurrently into memory, stream client.jar +
    // panorama + worldgen/structure directly into HZDATA v2 `horizon-data.bin` (zero loose
    // assets/data files on SD -> avoids FAT32 waste & Cemu Windows MAX_PATH!), then extract
    // registries.json last.
    let pano_overrides = download_panorama_overrides(&resources_dir, progress.as_ref());
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("[3/4] Packing horizon-data.bin for {minecraft_version}...");
            g.received = 0;
            g.total = 0;
            g.speed_bps = 0;
        }
    }
    let count = build_horizon_data_bin_from_jar(
        &jar_path,
        &resources_dir,
        &pano_overrides,
        progress.as_ref(),
    )?;
    // ResourceSource::list_under("assets"|"data", kinds) discovers namespaces via
    // fs::read_dir(root.join(top)) before walking horizon-data.bin! Ensure the
    // empty `assets/minecraft` and `data/minecraft` namespace directories exist.
    let _ = fs::create_dir_all(resources_dir.join("assets").join("minecraft"));
    let _ = fs::create_dir_all(resources_dir.join("data").join("minecraft"));
    let _ = extract_zip_to_dir(
        &jar_path,
        &resources_dir,
        |name| {
            name == "pack.png"
                || name.starts_with("assets/minecraft/font/")
                || name.starts_with("assets/minecraft/atlases/")
                || name.starts_with("data/minecraft/tags/timeline/")
                || name.starts_with("data/minecraft/timeline/")
                || name.starts_with("data/minecraft/world_clock/")
        },
        None,
        "Extracting font and atlas descriptors",
    );
    extract_zip_to_dir(
        &oracle_zip,
        &resources_dir,
        |name| name == "registries.json",
        None,
        "Finalizing",
    )?;

    let _ = fs::remove_file(&jar_path);
    let _ = fs::remove_file(&oracle_zip);

    // Phase 4: Download Minecraft game sounds & music from Mojang CDN.
    download_game_sounds_with_progress(app_root, minecraft_version, progress.clone())?;

    Ok(format!(
        "Minecraft {minecraft_version} assets & audio ready ({count} entries packed)!"
    ))
}

/// Ensures `.local/horizon-client/<ver>/asset-index.json` exists, fetching it from Mojang
/// if it wasn't already extracted from `horizon-oracles-<ver>.zip`.
fn ensure_asset_index(resources_dir: &Path, minecraft_version: &str) -> Result<PathBuf, String> {
    let idx_path = resources_dir.join("asset-index.json");
    if idx_path.is_file() {
        return Ok(idx_path);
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

    let ver_text = agent
        .get(ver_url)
        .call()
        .map_err(|e| format!("version json fetch failed: {e}"))?
        .into_string()
        .map_err(|e| format!("version json read failed: {e}"))?;
    let ver_json: serde_json::Value =
        serde_json::from_str(&ver_text).map_err(|e| format!("parse version json: {e}"))?;
    let idx_url = ver_json
        .pointer("/assetIndex/url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing assetIndex.url".to_owned())?;
    let idx_text = agent
        .get(idx_url)
        .call()
        .map_err(|e| format!("asset index fetch failed: {e}"))?
        .into_string()
        .map_err(|e| format!("asset index read failed: {e}"))?;
    fs::create_dir_all(resources_dir).map_err(|e| format!("mkdir resources: {e}"))?;
    let part = resources_dir.join("asset-index.json.part");
    fs::write(&part, &idx_text).map_err(|e| format!("write asset-index.json: {e}"))?;
    let _ = fs::remove_file(&idx_path);
    fs::rename(&part, &idx_path).map_err(|e| format!("rename asset-index.json: {e}"))?;
    Ok(idx_path)
}

/// Downloads Minecraft sound effects and music (`minecraft/sounds/*` + `minecraft/sounds.json`)
/// from Mojang's CDN into `.local/horizon-client/<ver>/assets/minecraft/...`.
///
/// - Resumable: skips any `.ogg` already on disk with matching byte size.
/// - Parallel: runs 6 concurrent keep-alive HTTPS workers spread across Core 0 & Core 2.
/// - Atomic readiness gate: writes `assets/minecraft/sounds.json` LAST only after all `.ogg`
///   files are present, matching Horizon's `sounds_present()` check.
pub fn download_game_sounds_with_progress(
    app_root: &Path,
    minecraft_version: &str,
    progress: Option<Arc<Mutex<ProgressState>>>,
) -> Result<String, String> {
    if !valid_id(minecraft_version) {
        return Err("invalid minecraft version".to_owned());
    }
    let resources_dir = app_root
        .join(".local")
        .join("horizon-client")
        .join(minecraft_version);
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("Reading sound index for {minecraft_version}...");
            g.received = 0;
            g.total = 0;
            g.speed_bps = 0;
        }
    }
    let idx_path = ensure_asset_index(&resources_dir, minecraft_version)?;
    let idx_text =
        fs::read_to_string(&idx_path).map_err(|e| format!("read asset-index.json: {e}"))?;
    let idx_json: serde_json::Value =
        serde_json::from_str(&idx_text).map_err(|e| format!("parse asset-index.json: {e}"))?;
    let objects = idx_json
        .get("objects")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "asset-index.json missing objects map".to_owned())?;

    let assets_dir = resources_dir.join("assets");
    let mut pending_jobs: Vec<(String, String, u64)> = Vec::new();
    let mut sounds_json_entry: Option<(String, u64)> = None;
    let mut total_sound_files = 0usize;
    let mut already_present = 0usize;

    for (key, val) in objects {
        let Some(hash) = val.get("hash").and_then(|h| h.as_str()) else {
            continue;
        };
        if hash.len() < 4 {
            continue;
        }
        let size = val.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        if key == "minecraft/sounds.json" {
            sounds_json_entry = Some((hash.to_owned(), size));
            total_sound_files += 1;
        } else if key.starts_with("minecraft/sounds/") {
            total_sound_files += 1;
            let dest = assets_dir.join(key);
            let exists_ok = fs::metadata(&dest)
                .map(|m| m.is_file() && ((size == 0 && m.len() > 0) || m.len() == size))
                .unwrap_or(false);
            if exists_ok {
                already_present += 1;
            } else {
                pending_jobs.push((key.clone(), hash.to_owned(), size));
            }
        }
    }

    if total_sound_files == 0 {
        return Err(format!(
            "No sound entries found in asset-index.json for {minecraft_version}"
        ));
    }

    crate::report(&format!(
        "Horizon Night: audio download {minecraft_version}: total={total_sound_files} cached={already_present} pending={}",
        pending_jobs.len()
    ));

    let started = Instant::now();
    if let Some(p) = &progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!(
                "Downloading audio ({already_present}/{total_sound_files})..."
            );
            g.received = already_present as u64;
            g.total = total_sound_files as u64;
            g.speed_bps = 0;
        }
    }

    let done_count = Arc::new(AtomicUsize::new(already_present));
    let failed_count = Arc::new(AtomicUsize::new(0));
    let downloaded_bytes = Arc::new(Mutex::new(0u64));

    if !pending_jobs.is_empty() {
        let jobs = Arc::new(pending_jobs);
        let next_idx = Arc::new(AtomicUsize::new(0));
        let created_dirs = Arc::new(Mutex::new(HashSet::<PathBuf>::new()));
        let last_report_ms = Arc::new(AtomicUsize::new(0));
        let workers = jobs.len().min(6);
        let mut handles = Vec::with_capacity(workers);

        for worker_idx in 0..workers {
            let jobs = Arc::clone(&jobs);
            let next_idx = Arc::clone(&next_idx);
            let created_dirs = Arc::clone(&created_dirs);
            let done_count = Arc::clone(&done_count);
            let failed_count = Arc::clone(&failed_count);
            let downloaded_bytes = Arc::clone(&downloaded_bytes);
            let last_report_ms = Arc::clone(&last_report_ms);
            let assets_root = assets_dir.clone();
            let prog = progress.clone();

            if let Ok(h) = std::thread::Builder::new()
                .name(format!("night-snd-{worker_idx}"))
                .stack_size(2 * 1024 * 1024)
                .spawn(move || {
                    spread_worker_core(worker_idx as u32);
                    let agent = http_agent();
                    let mut buf = Vec::with_capacity(64 * 1024);
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        let Some((rel, hash, expected_size)) = jobs.get(idx) else {
                            break;
                        };
                        let url = format!(
                            "https://resources.download.minecraft.net/{}/{hash}",
                            &hash[..2]
                        );
                        let dest = assets_root.join(rel);
                        if let Some(parent) = dest.parent() {
                            let need_mkdir = created_dirs
                                .lock()
                                .map(|mut s| s.insert(parent.to_path_buf()))
                                .unwrap_or(true);
                            if need_mkdir {
                                let _ = fs::create_dir_all(parent);
                            }
                        }

                        let mut ok = false;
                        for attempt in 0..3 {
                            buf.clear();
                            let fetch_ok = match agent.get(&url).call() {
                                Ok(resp) => resp.into_reader().read_to_end(&mut buf).is_ok(),
                                Err(_) => false,
                            };
                            if fetch_ok
                                && (*expected_size == 0 || buf.len() as u64 == *expected_size)
                                && !buf.is_empty()
                            {
                                if fs::write(&dest, &buf).is_ok() {
                                    if let Ok(mut b) = downloaded_bytes.lock() {
                                        *b += buf.len() as u64;
                                    }
                                    ok = true;
                                    break;
                                }
                                let _ = fs::remove_file(&dest);
                            }
                            if attempt < 2 {
                                std::thread::sleep(Duration::from_millis(150));
                            }
                        }

                        if ok {
                            let done = done_count.fetch_add(1, Ordering::Relaxed) + 1;
                            let elapsed_ms = started.elapsed().as_millis().max(1) as u64;
                            let elapsed_usize = elapsed_ms.min(usize::MAX as u64) as usize;
                            let prev_ms = last_report_ms.load(Ordering::Relaxed);
                            if done == total_sound_files
                                || elapsed_usize.saturating_sub(prev_ms) >= 250
                            {
                                last_report_ms.store(elapsed_usize, Ordering::Relaxed);
                                let dl_bytes = downloaded_bytes.lock().map(|b| *b).unwrap_or(0);
                                let bps = dl_bytes.saturating_mul(1000) / elapsed_ms;
                                let dl_mb = dl_bytes as f64 / (1024.0 * 1024.0);
                                if let Some(p) = &prog {
                                    if let Ok(mut g) = p.lock() {
                                        g.detail = format!(
                                            "Downloading audio ({done}/{total_sound_files} | {dl_mb:.1} MB)..."
                                        );
                                        g.received = done as u64;
                                        g.total = total_sound_files as u64;
                                        g.speed_bps = bps;
                                    }
                                }
                            }
                        } else {
                            failed_count.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                })
            {
                handles.push(h);
            }
        }
        for h in handles {
            let _ = h.join();
        }
    }

    let failed = failed_count.load(Ordering::Relaxed);
    if failed > 0 {
        return Err(format!(
            "Audio download incomplete ({failed} file(s) failed); press [A] to resume."
        ));
    }

    // Write `assets/minecraft/sounds.json` LAST as the atomic readiness gate.
    if let Some((hash, size)) = sounds_json_entry {
        let dest = assets_dir.join("minecraft").join("sounds.json");
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let url = format!(
            "https://resources.download.minecraft.net/{}/{hash}",
            &hash[..2]
        );
        if let Some(p) = &progress {
            if let Ok(mut g) = p.lock() {
                g.detail = "Finalizing sounds.json...".to_owned();
            }
        }
        let (bytes, _) = download_verified_cafe_progress(&url, &dest, "", size, None)?;
        if let Ok(mut b) = downloaded_bytes.lock() {
            *b += bytes;
        }
        done_count.fetch_add(1, Ordering::Relaxed);
    }

    let total_mb = downloaded_bytes.lock().map(|b| *b).unwrap_or(0) as f64 / (1024.0 * 1024.0);
    let secs = started.elapsed().as_secs();
    crate::report(&format!(
        "Horizon Night: audio ready for {minecraft_version} ({total_sound_files} files, {total_mb:.1} MB downloaded in {secs}s)"
    ));
    Ok(format!(
        "Minecraft {minecraft_version} audio ready ({total_sound_files} files)!"
    ))
}

fn download_panorama_overrides(
    resources_dir: &Path,
    progress: Option<&Arc<Mutex<ProgressState>>>,
) -> BTreeMap<String, Vec<u8>> {
    let idx_path = resources_dir.join("asset-index.json");
    let Ok(text) = fs::read_to_string(&idx_path) else {
        return BTreeMap::new();
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&text) else {
        return BTreeMap::new();
    };
    let Some(objects) = root.get("objects").and_then(|v| v.as_object()) else {
        return BTreeMap::new();
    };
    let names = [
        "panorama_0.png",
        "panorama_1.png",
        "panorama_2.png",
        "panorama_3.png",
        "panorama_4.png",
        "panorama_5.png",
        "panorama_overlay.png",
    ];
    let mut jobs: Vec<(String, String)> = Vec::with_capacity(names.len());
    for name in &names {
        let key = format!("minecraft/textures/gui/title/background/{name}");
        let Some(hash) = objects
            .get(&key)
            .and_then(|o| o.get("hash"))
            .and_then(|h| h.as_str())
        else {
            continue;
        };
        if hash.len() < 4 {
            continue;
        }
        let url = format!(
            "https://resources.download.minecraft.net/{}/{hash}",
            &hash[..2]
        );
        jobs.push((format!("assets/{key}"), url));
    }
    let total_jobs = jobs.len();
    if total_jobs == 0 {
        return BTreeMap::new();
    }
    if let Some(p) = progress {
        if let Ok(mut g) = p.lock() {
            g.detail = format!("[3/3] Downloading title panorama (0/{total_jobs})...");
            g.received = 0;
            g.total = total_jobs as u64;
            g.speed_bps = 0;
        }
    }

    let queue = Arc::new(Mutex::new(jobs));
    let results = Arc::new(Mutex::new(BTreeMap::<String, Vec<u8>>::new()));
    let stats = Arc::new(Mutex::new((0usize, 0u64)));
    let started = Instant::now();
    let workers = total_jobs.min(4);
    let mut handles = Vec::with_capacity(workers);

    for worker_idx in 0..workers {
        let q = Arc::clone(&queue);
        let res = Arc::clone(&results);
        let st = Arc::clone(&stats);
        let prog = progress.cloned();
        if let Ok(h) = std::thread::Builder::new()
            .name("night-pano".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                spread_worker_core(worker_idx as u32);
                let agent = http_agent();
                loop {
                    let next = q.lock().ok().and_then(|mut g| g.pop());
                    let Some((asset_key, url)) = next else {
                        break;
                    };
                    let mut downloaded = 0u64;
                    if let Ok(resp) = agent.get(&url).call() {
                        let mut bytes = Vec::new();
                        if resp.into_reader().read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
                            downloaded = bytes.len() as u64;
                            if let Ok(mut out) = res.lock() {
                                out.insert(asset_key, bytes);
                            }
                        }
                    }
                    let (done_cnt, done_bytes) = if let Ok(mut g) = st.lock() {
                        g.0 += 1;
                        g.1 += downloaded;
                        *g
                    } else {
                        (0, 0)
                    };
                    if let Some(p) = &prog {
                        let elapsed_ms = started.elapsed().as_millis().max(1) as u64;
                        let bps = done_bytes.saturating_mul(1000) / elapsed_ms;
                        if let Ok(mut g) = p.lock() {
                            g.detail = format!(
                                "[3/3] Downloading title panorama ({done_cnt}/{total_jobs})..."
                            );
                            g.received = done_cnt as u64;
                            g.total = total_jobs as u64;
                            g.speed_bps = bps;
                        }
                    }
                }
            })
        {
            handles.push(h);
        }
    }
    for h in handles {
        let _ = h.join();
    }

    Arc::try_unwrap(results)
        .ok()
        .and_then(|m| m.into_inner().ok())
        .unwrap_or_default()
}

enum HzSource<'a> {
    Jar(usize),
    Memory(&'a [u8]),
    Disk(PathBuf),
}

fn collect_hzdata_files<'a>(dir: &Path, prefix: &str, out: &mut Vec<(String, HzSource<'a>, u64)>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(name_os) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        let rel = if prefix.is_empty() {
            name_os
        } else {
            format!("{prefix}/{name_os}")
        };
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                collect_hzdata_files(&path, &rel, out);
            } else if meta.is_file() && holds_hzdata_file(&rel) {
                out.push((rel, HzSource::Disk(path), meta.len()));
            }
        }
    }
}

fn build_horizon_data_bin_from_jar(
    jar_path: &Path,
    resources_dir: &Path,
    overrides: &BTreeMap<String, Vec<u8>>,
    progress: Option<&std::sync::Arc<std::sync::Mutex<ProgressState>>>,
) -> Result<u64, String> {
    let src_bytes = fs::read(resources_dir.join("horizon-resources.json"))
        .map_err(|e| format!("read horizon-resources.json: {e}"))?;
    let jar_file = File::open(jar_path).map_err(|e| format!("open client.jar: {e}"))?;
    let mut zip = zip::ZipArchive::new(jar_file).map_err(|e| format!("parse client.jar: {e}"))?;

    let mut items: Vec<(String, HzSource<'_>, u64)> = Vec::with_capacity(zip.len() + 64);
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| format!("jar entry {i}: {e}"))?;
        let Ok(name_cow) = entry.name() else {
            continue;
        };
        let name = name_cow.into_owned();
        if entry.is_dir() || !holds_hzdata_file(&name) || overrides.contains_key(&name) {
            continue;
        }
        items.push((name, HzSource::Jar(i), entry.size()));
    }
    for (k, v) in overrides {
        items.push((k.clone(), HzSource::Memory(v.as_slice()), v.len() as u64));
    }
    collect_hzdata_files(
        &resources_dir.join("worldgen").join("structure"),
        "worldgen/structure",
        &mut items,
    );
    if items.is_empty() {
        return Err("no files to pack into horizon-data.bin".to_owned());
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));

    let mut pool = Vec::with_capacity(items.len() * 64);
    for (rel, _, _) in &items {
        pool.extend_from_slice(rel.as_bytes());
    }

    let root_str = resources_dir.to_string_lossy();
    let root_tag = root_str.as_bytes();
    let root_len = root_tag.len() as u64;
    let source_len = src_bytes.len() as u64;
    let pool_len = pool.len() as u64;
    let count = items.len() as u32;
    let index_len = (count as u64) * 24;
    let index_end = 40 + pad8(root_len) + pad8(source_len) + index_len + pad8(pool_len);

    let out_path = resources_dir.join("horizon-data.bin");
    let part_path = resources_dir.join("horizon-data.bin.part");
    let _ = fs::remove_file(&part_path);
    let out_file = File::create(&part_path).map_err(|e| format!("create horizon-data.bin: {e}"))?;
    let mut out = BufWriter::with_capacity(512 * 1024, out_file);

    let mut hdr = [0u8; 40];
    hdr[0..8].copy_from_slice(HZDATA_MAGIC);
    hdr[8..12].copy_from_slice(&HZDATA_VERSION.to_le_bytes());
    hdr[12..16].copy_from_slice(&count.to_le_bytes());
    hdr[16..24].copy_from_slice(&root_len.to_le_bytes());
    hdr[24..32].copy_from_slice(&source_len.to_le_bytes());
    hdr[32..40].copy_from_slice(&pool_len.to_le_bytes());

    let zeros = [0u8; 8];
    out.write_all(&hdr).map_err(|e| e.to_string())?;
    out.write_all(root_tag).map_err(|e| e.to_string())?;
    out.write_all(&zeros[..(pad8(root_len) - root_len) as usize])
        .map_err(|e| e.to_string())?;
    out.write_all(&src_bytes).map_err(|e| e.to_string())?;
    out.write_all(&zeros[..(pad8(source_len) - source_len) as usize])
        .map_err(|e| e.to_string())?;

    let mut entry_buf = vec![0u8; index_len as usize];
    let mut name_off = 0u32;
    let mut data_off = index_end;
    for (i, (rel, _, fsz)) in items.iter().enumerate() {
        let nlen = rel.len() as u32;
        let e = &mut entry_buf[i * 24..(i + 1) * 24];
        e[0..4].copy_from_slice(&name_off.to_le_bytes());
        e[4..8].copy_from_slice(&nlen.to_le_bytes());
        e[8..16].copy_from_slice(&data_off.to_le_bytes());
        e[16..24].copy_from_slice(&fsz.to_le_bytes());
        name_off += nlen;
        data_off += *fsz;
    }
    out.write_all(&entry_buf).map_err(|e| e.to_string())?;
    out.write_all(&pool).map_err(|e| e.to_string())?;
    out.write_all(&zeros[..(pad8(pool_len) - pool_len) as usize])
        .map_err(|e| e.to_string())?;

    let mut io_buf = vec![0u8; 64 * 1024];
    let total_items = items.len() as u64;
    for (i, (_, src, fsz)) in items.iter().enumerate() {
        if *fsz > 0 {
            match src {
                HzSource::Jar(idx) => {
                    let mut entry = zip.by_index(*idx).map_err(|e| format!("inflate jar {idx}: {e}"))?;
                    loop {
                        let n = entry.read(&mut io_buf).map_err(|e| e.to_string())?;
                        if n == 0 {
                            break;
                        }
                        out.write_all(&io_buf[..n]).map_err(|e| e.to_string())?;
                    }
                }
                HzSource::Memory(bytes) => {
                    out.write_all(bytes).map_err(|e| e.to_string())?;
                }
                HzSource::Disk(path) => {
                    let mut hi = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
                    loop {
                        let n = hi.read(&mut io_buf).map_err(|e| e.to_string())?;
                        if n == 0 {
                            break;
                        }
                        out.write_all(&io_buf[..n]).map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        if let Some(p) = progress {
            if (i + 1) % 300 == 0 || i + 1 == items.len() {
                if let Ok(mut g) = p.lock() {
                    g.detail = format!("[3/3] Packing horizon-data.bin ({}/{total_items})...", i + 1);
                    g.received = (i + 1) as u64;
                    g.total = total_items;
                }
            }
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    let _ = fs::remove_file(&out_path);
    fs::rename(&part_path, &out_path).map_err(|e| format!("rename horizon-data.bin: {e}"))?;
    Ok(total_items)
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
        let raw_description = proj
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or(&summary);
        let description = ascii_fold_multiline(raw_description);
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
        let icon_url = proj
            .get("icon")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let mut screenshots: Vec<String> = Vec::new();
        for field in ["screenshots", "gallery", "images"] {
            if let Some(arr) = proj.get(field).and_then(|v| v.as_array()) {
                for item in arr {
                    let url = item
                        .as_str()
                        .or_else(|| item.get("url").and_then(|u| u.as_str()));
                    if let Some(u) = url {
                        if !u.is_empty() && !screenshots.iter().any(|s| s == u) {
                            screenshots.push(u.to_owned());
                        }
                    }
                }
            }
        }
        for u in extract_markdown_image_urls(raw_description) {
            if u != icon_url && !screenshots.iter().any(|s| s == &u) {
                screenshots.push(u);
            }
        }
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
            icon_url,
            screenshots,
            download_url: url.to_owned(),
            sha256: sha256.to_owned(),
            installed,
        });
    }
    results.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    results
}

pub fn sync_mods_to_horizon_mods(app_root: &Path, engine_id: &str) {
    let src_dir = app_root.join("mods").join(engine_id);
    let dst_dir = app_root.join("horizon-mods");
    let _ = fs::create_dir_all(&dst_dir);
    let mut keep = std::collections::BTreeSet::new();
    if let Ok(rd) = fs::read_dir(&src_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("hmod") {
                if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                    keep.insert(fname.to_owned());
                    let target = dst_dir.join(fname);
                    let need_copy = match (fs::metadata(&path), fs::metadata(&target)) {
                        (Ok(sm), Ok(tm)) => sm.len() != tm.len(),
                        _ => true,
                    };
                    if need_copy {
                        let _ = fs::remove_file(&target);
                        let _ = fs::copy(&path, &target);
                    }
                }
            }
        }
    }
    if let Ok(rd) = fs::read_dir(&dst_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("hmod") {
                if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                    if !keep.contains(fname) {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
    }
    // Ensure every installed mod in `keep` is enabled in `<app_root>/horizon-mods.txt` (`mod.<id>:true`)
    let mods_txt = app_root.join("horizon-mods.txt");
    let mut existing = fs::read_to_string(&mods_txt).unwrap_or_default();
    let mut changed = false;
    for fname in &keep {
        if let Some(id) = fname.strip_suffix(".hmod") {
            let needle = format!("mod.{id}:");
            if !existing.lines().any(|l| l.starts_with(&needle)) {
                if !existing.is_empty() && !existing.ends_with('\n') {
                    existing.push('\n');
                }
                existing.push_str(&format!("mod.{id}:true\n"));
                changed = true;
            }
        }
    }
    if changed {
        let _ = fs::write(&mods_txt, existing);
    }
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
        download_verified_cafe_progress(&entry.download_url, &dest, &entry.sha256, 0, progress.clone())?;
    sync_mods_to_horizon_mods(app_root, engine_id);
    crate::wasm_precompile::precompile_single_hmod(app_root, &dest, &entry.name, progress);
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

fn prune_mod_entry_from_file(mods_txt: &Path, mod_id: &str) {
    let Ok(existing) = fs::read_to_string(mods_txt) else {
        return;
    };
    let needle = format!("mod.{mod_id}:");
    let mut kept: Vec<&str> = Vec::new();
    let mut removed = false;
    for line in existing.lines() {
        if line.trim_start().starts_with(&needle) {
            removed = true;
        } else {
            kept.push(line);
        }
    }
    if removed {
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        let part = mods_txt.with_extension("txt.part");
        if fs::write(&part, &out).is_ok() {
            let _ = fs::remove_file(mods_txt);
            let _ = fs::rename(&part, mods_txt);
        } else {
            let _ = fs::write(mods_txt, &out);
        }
    }
}

/// Uninstalls a mod cleanly from Horizon Night:
/// 1) Removes its precompiled `cache/pulley32be/<sha256>.cwasm` if it contains `mod.wasm`.
/// 2) Deletes `mods/<engine_id>/<id>.hmod`, `horizon-mods/<id>.hmod`, and `game/horizon-mods/<id>.hmod`.
/// 3) Prunes `mod.<id>:*` from `horizon-mods.txt` (and `game/horizon-mods.txt` if present).
/// 4) Cleans up any stale mod-content staging marker/directory for `<id>`.
pub fn remove_mod_from_engine(
    app_root: &Path,
    engine_id: &str,
    mod_id: &str,
) -> Result<String, String> {
    if !valid_id(engine_id) || mod_id.is_empty() || mod_id.contains('/') || mod_id.contains('\\') {
        return Err("invalid engine or mod id".to_owned());
    }
    let fname = format!("{mod_id}.hmod");
    let engine_hmod = app_root.join("mods").join(engine_id).join(&fname);
    let synced_hmod = app_root.join("horizon-mods").join(&fname);
    let game_synced_hmod = app_root.join("game").join("horizon-mods").join(&fname);

    // Clean precompiled pulley32be .cwasm before deleting the .hmod archive.
    if engine_hmod.is_file() {
        crate::wasm_precompile::remove_mod_cwasm(app_root, &engine_hmod);
    } else if synced_hmod.is_file() {
        crate::wasm_precompile::remove_mod_cwasm(app_root, &synced_hmod);
    }

    let _ = fs::remove_file(&engine_hmod);
    let _ = fs::remove_file(&synced_hmod);
    let _ = fs::remove_file(&game_synced_hmod);

    // Re-sync horizon-mods/ and prune mod.<id> entries from horizon-mods.txt.
    sync_mods_to_horizon_mods(app_root, engine_id);
    prune_mod_entry_from_file(&app_root.join("horizon-mods.txt"), mod_id);
    prune_mod_entry_from_file(&app_root.join("game").join("horizon-mods.txt"), mod_id);

    // Clean any stale mod-content staging directory or marker.
    let stale_dirs = [
        app_root.join("cache").join("mod_content").join(mod_id),
        app_root.join("cache").join("mod-content").join(mod_id),
        app_root.join("horizon-mods").join(format!("{mod_id}.extracted")),
        app_root.join("game").join("horizon-mods").join(format!("{mod_id}.extracted")),
    ];
    for p in &stale_dirs {
        if p.is_dir() {
            let _ = fs::remove_dir_all(p);
        } else if p.is_file() {
            let _ = fs::remove_file(p);
        }
    }

    Ok(format!("Removed mod {mod_id}"))
}
