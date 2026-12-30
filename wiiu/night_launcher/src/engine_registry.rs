//! Version-agnostic Wii U engine discovery via `engines/<engine_id>/engine.json`.
//! Implements the shared cross-platform `engine.json` (v1) contract and enforces
//! `launcher_abi_min <= LAUNCHER_ABI <= launcher_abi_max`.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ENGINE_CONTRACT_VERSION: u32 = 1;
pub const LAUNCHER_ABI: u32 = 1;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct EngineCapabilities {
    #[serde(default = "default_true")]
    pub content_mods: bool,
    #[serde(default)]
    pub wasm_mods: bool,
    #[serde(default)]
    pub shader_packs: bool,
    #[serde(default)]
    pub baked_native_mods: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EngineManifest {
    #[serde(default = "default_contract_version")]
    pub contract_version: u32,
    #[serde(default = "default_launcher_abi")]
    pub launcher_abi_min: u32,
    #[serde(default = "default_launcher_abi")]
    pub launcher_abi_max: u32,
    pub id: String,
    #[serde(default = "default_engine_version")]
    pub engine_version: String,
    #[serde(default)]
    pub release_tag: String,
    pub display_name: String,
    #[serde(default = "default_channel")]
    pub channel: String,
    pub minecraft_version: String,
    #[serde(default)]
    pub protocol_version: i32,
    #[serde(default)]
    pub data_version: i32,
    #[serde(default)]
    pub horizon_commit: String,
    #[serde(default = "default_resource_schema", alias = "prep_schema")]
    pub resource_schema: u32,
    #[serde(default = "default_archive_format")]
    pub archive_format: String,
    #[serde(alias = "rpx_file")]
    pub entrypoint: String,
    #[serde(default, alias = "client_sha256")]
    pub sha256: Option<String>,
    #[serde(default)]
    pub resources_rel_path: Option<String>,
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
    // Legacy flat fields accepted for backward compatibility with older manifests.
    #[serde(default, skip_serializing)]
    pub supports_content_mods: Option<bool>,
    #[serde(default, skip_serializing)]
    pub supports_wasm_mods: Option<bool>,
}

impl EngineManifest {
    pub fn abi_compatible(&self) -> bool {
        self.contract_version == ENGINE_CONTRACT_VERSION
            && self.launcher_abi_min <= LAUNCHER_ABI
            && LAUNCHER_ABI <= self.launcher_abi_max
    }

    pub fn effective_resources_rel_path(&self) -> String {
        self.resources_rel_path
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!(".local/horizon-client/{}", self.minecraft_version))
    }

    pub fn supports_content_mods(&self) -> bool {
        self.supports_content_mods
            .unwrap_or(self.capabilities.content_mods)
    }

    pub fn supports_wasm_mods(&self) -> bool {
        self.supports_wasm_mods
            .unwrap_or(self.capabilities.wasm_mods)
    }

    pub fn is_wup(&self) -> bool {
        self.install_format.eq_ignore_ascii_case("wup") || !self.title_id.is_empty()
    }

    pub fn parsed_title_id(&self) -> Option<u64> {
        parse_title_id(&self.title_id)
    }
}

pub fn parse_title_id(hex: &str) -> Option<u64> {
    let trimmed = hex.trim().trim_start_matches("0x").trim_start_matches("0X").replace('-', "");
    if trimmed.is_empty() || trimmed.len() > 16 {
        return None;
    }
    u64::from_str_radix(&trimmed, 16).ok().filter(|&v| v != 0)
}

#[cfg(target_os = "cafe")]
unsafe extern "C" {
    fn horizon_wup_is_title_installed(tid: u64) -> i32;
}

pub fn is_wup_title_installed(tid: u64) -> bool {
    #[cfg(target_os = "cafe")]
    {
        unsafe { horizon_wup_is_title_installed(tid) != 0 }
    }
    #[cfg(not(target_os = "cafe"))]
    {
        let _ = tid;
        false
    }
}

fn default_contract_version() -> u32 {
    ENGINE_CONTRACT_VERSION
}

fn default_launcher_abi() -> u32 {
    LAUNCHER_ABI
}

fn default_channel() -> String {
    "latest".to_owned()
}

fn default_engine_version() -> String {
    "1.0.0".to_owned()
}

fn default_resource_schema() -> u32 {
    7
}

fn default_archive_format() -> String {
    "hzdata-v2".to_owned()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug)]
pub struct DiscoveredEngine {
    pub manifest: EngineManifest,
    pub engine_rpx_path: PathBuf,
    pub engine_rpx_rel: String,
    pub resources_dir: PathBuf,
    pub engine_bytes: u64,
    pub data_bytes: u64,
    pub has_engine: bool,
    pub wup_installed: bool,
    pub has_data: bool,
    pub has_sounds: bool,
    pub abi_compatible: bool,
}

impl DiscoveredEngine {
    pub fn is_ready(&self) -> bool {
        self.abi_compatible && (self.has_engine || self.wup_installed) && self.has_data
    }

    pub fn status_detail(&self) -> String {
        if !self.abi_compatible {
            return "Launcher Update Required".to_owned();
        }
        let mb = self.engine_bytes as f64 / (1024.0 * 1024.0);
        let mods = match (
            self.manifest.supports_content_mods(),
            self.manifest.supports_wasm_mods(),
        ) {
            (true, true) => "WASM+Mods",
            (true, false) => "Mods",
            _ => "Vanilla",
        };
        if self.has_engine && self.has_data && self.has_sounds {
            format!("Ready ({mb:.1} MB | {mods})")
        } else if self.has_engine && self.has_data {
            format!("Audio needed ({mb:.1} MB | {mods})")
        } else if self.has_engine {
            format!(
                "Assets needed ({})",
                self.manifest.effective_resources_rel_path()
            )
        } else {
            format!("Engine not installed ({})", self.manifest.entrypoint)
        }
    }
}

fn strip_sd_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    for prefix in ["/vol/external01/", "fs:/vol/external01/", "sd:/", "sd:"] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    raw.trim_start_matches('/').to_owned()
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn parse_version_key(v: &str) -> Vec<(u32, String)> {
    v.split(['.', '-', '_'])
        .map(|part| match part.parse::<u32>() {
            Ok(n) => (n, String::new()),
            Err(_) => (0, part.to_owned()),
        })
        .collect()
}

/// Returns true when `candidate` is strictly newer than `current` (dotted numeric semver).
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect()
    };
    let a = parse(candidate);
    let b = parse(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

fn file_size(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() > 0).then_some(meta.len())
}

fn inspect_engine_dir(app_root: &Path, dir_name: &str, dir_path: &Path) -> Option<DiscoveredEngine> {
    if !valid_id(dir_name) {
        return None;
    }
    let manifest_path = dir_path.join("engine.json");
    let manifest = if manifest_path.is_file() {
        let text = fs::read_to_string(&manifest_path).ok()?;
        let parsed: EngineManifest = serde_json::from_str(&text).ok()?;
        if !valid_id(&parsed.id) {
            return None;
        }
        parsed
    } else {
        let entrypoint = format!("horizon-engine-{dir_name}.rpx");
        if !dir_path.join(&entrypoint).is_file() {
            return None;
        }
        EngineManifest {
            contract_version: ENGINE_CONTRACT_VERSION,
            launcher_abi_min: LAUNCHER_ABI,
            launcher_abi_max: LAUNCHER_ABI,
            id: dir_name.to_owned(),
            engine_version: default_engine_version(),
            release_tag: String::new(),
            display_name: format!("Minecraft {dir_name} Engine v{}", default_engine_version()),
            channel: "latest".to_owned(),
            minecraft_version: dir_name.to_owned(),
            protocol_version: 0,
            data_version: 0,
            horizon_commit: String::new(),
            resource_schema: 7,
            archive_format: "hzdata-v2".to_owned(),
            entrypoint,
            sha256: None,
            resources_rel_path: Some(format!(".local/horizon-client/{dir_name}")),
            oracles_url: String::new(),
            oracles_sha256: String::new(),
            changelog: Vec::new(),
            capabilities: EngineCapabilities {
                content_mods: true,
                wasm_mods: true,
                shader_packs: false,
                baked_native_mods: Vec::new(),
            },
            title_id: String::new(),
            install_format: String::new(),
            max_codesize_hex: String::new(),
            wup_zip_url: String::new(),
            wup_zip_sha256: String::new(),
            supports_content_mods: None,
            supports_wasm_mods: None,
        }
    };

    let abi_compatible = manifest.abi_compatible();
    let engine_rpx_path = dir_path.join(&manifest.entrypoint);
    let engine_bytes = file_size(&engine_rpx_path).unwrap_or(0);
    let wup_installed = manifest
        .parsed_title_id()
        .map(is_wup_title_installed)
        .unwrap_or(false);
    let has_engine = engine_bytes > 0 || wup_installed;

    let resources_dir = app_root.join(manifest.effective_resources_rel_path());
    let registries_bytes = file_size(&resources_dir.join("registries.json")).unwrap_or(0);
    let data_bytes = if registries_bytes > 0 {
        file_size(&resources_dir.join("horizon-data.bin"))
            .or_else(|| file_size(&resources_dir.join("horizon-resources.json")))
            .unwrap_or(registries_bytes)
    } else {
        0
    };
    let has_data = registries_bytes > 0;
    let has_sounds = resources_dir
        .join("assets")
        .join("minecraft")
        .join("sounds.json")
        .is_file();

    Some(DiscoveredEngine {
        engine_rpx_rel: strip_sd_prefix(&engine_rpx_path),
        manifest,
        engine_rpx_path,
        resources_dir,
        engine_bytes,
        data_bytes,
        has_engine,
        wup_installed,
        has_data,
        has_sounds,
        abi_compatible,
    })
}

pub fn discover_engines(app_root: &Path) -> Vec<DiscoveredEngine> {
    let mut engines = Vec::new();
    let engines_root = app_root.join("engines");
    if let Ok(entries) = fs::read_dir(&engines_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if let Some(engine) = inspect_engine_dir(app_root, name, &path) {
                        engines.push(engine);
                    }
                }
            }
        }
    }
    engines.sort_by(|a, b| {
        parse_version_key(&b.manifest.minecraft_version)
            .cmp(&parse_version_key(&a.manifest.minecraft_version))
            .then_with(|| a.manifest.id.cmp(&b.manifest.id))
    });
    engines
}

pub fn read_selected_engine(app_root: &Path) -> Option<String> {
    let path = app_root.join("private/selected-engine.txt");
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    valid_id(trimmed).then(|| trimmed.to_owned())
}

pub fn write_selected_engine(app_root: &Path, engine_id: &str) -> std::io::Result<()> {
    if !valid_id(engine_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid engine id",
        ));
    }
    let priv_dir = app_root.join("private");
    fs::create_dir_all(&priv_dir)?;
    fs::write(priv_dir.join("selected-engine.txt"), format!("{engine_id}\n"))
}
