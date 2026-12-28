//! Version-agnostic Wii U engine discovery via `engines/<engine_id>/engine.json`.
//! Zero hardcoded Minecraft version strings: any engine folder dropped under
//! `<app_root>/engines/` is discovered, validated, and chain-loaded dynamically.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ENGINE_CONTRACT_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EngineManifest {
    #[serde(default = "default_contract_version")]
    pub contract_version: u32,
    pub id: String,
    pub display_name: String,
    pub minecraft_version: String,
    #[serde(default)]
    pub data_version: i32,
    pub rpx_file: String,
    pub resources_rel_path: String,
    #[serde(default = "default_prep_schema")]
    pub prep_schema: u32,
    #[serde(default)]
    pub client_sha256: Option<String>,
    #[serde(default = "default_true")]
    pub supports_content_mods: bool,
    #[serde(default)]
    pub supports_wasm_mods: bool,
}

fn default_contract_version() -> u32 {
    ENGINE_CONTRACT_VERSION
}

fn default_prep_schema() -> u32 {
    7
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
    pub has_data: bool,
}

impl DiscoveredEngine {
    pub fn is_ready(&self) -> bool {
        self.has_engine && self.has_data
    }

    pub fn status_detail(&self) -> String {
        let mb = self.engine_bytes as f64 / (1024.0 * 1024.0);
        let mods = match (
            self.manifest.supports_content_mods,
            self.manifest.supports_wasm_mods,
        ) {
            (true, true) => "WASM+Mods",
            (true, false) => "Mods",
            _ => "Vanilla",
        };
        if self.has_engine && self.has_data {
            format!("Ready ({mb:.1} MB | {mods})")
        } else if self.has_engine {
            format!("Data missing ({})", self.manifest.resources_rel_path)
        } else {
            format!("RPX missing ({})", self.manifest.rpx_file)
        }
    }
}

fn strip_sd_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    for prefix in [
        "/vol/external01/",
        "fs:/vol/external01/",
        "sd:/",
        "sd:",
    ] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    raw.trim_start_matches('/').to_owned()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn parse_version_key(v: &str) -> Vec<(u32, String)> {
    v.split(['.', '-', '_'])
        .map(|part| match part.parse::<u32>() {
            Ok(n) => (n, String::new()),
            Err(_) => (0, part.to_owned()),
        })
        .collect()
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
        if parsed.contract_version != ENGINE_CONTRACT_VERSION || !valid_id(&parsed.id) {
            return None;
        }
        parsed
    } else {
        // Graceful fallback if an engine directory has an RPX without engine.json yet.
        let rpx_file = format!("horizon-engine-{dir_name}.rpx");
        if !dir_path.join(&rpx_file).is_file() {
            return None;
        }
        EngineManifest {
            contract_version: ENGINE_CONTRACT_VERSION,
            id: dir_name.to_owned(),
            display_name: format!("Minecraft {dir_name}"),
            minecraft_version: dir_name.to_owned(),
            data_version: 0,
            rpx_file,
            resources_rel_path: format!(".local/horizon-client/{dir_name}"),
            prep_schema: 7,
            client_sha256: None,
            supports_content_mods: true,
            supports_wasm_mods: false,
        }
    };

    let engine_rpx_path = dir_path.join(&manifest.rpx_file);
    let engine_bytes = file_size(&engine_rpx_path).unwrap_or(0);
    let has_engine = engine_bytes > 0;

    let resources_dir = app_root.join(&manifest.resources_rel_path);
    let data_bytes = file_size(&resources_dir.join("horizon-data.bin"))
        .or_else(|| file_size(&resources_dir.join("horizon-resources.json")))
        .unwrap_or(0);
    let has_data = data_bytes > 0;

    Some(DiscoveredEngine {
        engine_rpx_rel: strip_sd_prefix(&engine_rpx_path),
        manifest,
        engine_rpx_path,
        resources_dir,
        engine_bytes,
        data_bytes,
        has_engine,
        has_data,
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
