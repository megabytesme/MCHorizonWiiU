//! Asynchronous Mod Browser media fetcher, pure-Rust decoder (PNG/JPEG/WebP),
//! SD thumbnail cache, and bounded in-RAM LRU (`<= 8 MiB`) for Wii U Horizon Night.

use image::imageops::FilterType;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

pub const ICON_W: u32 = 64;
pub const ICON_H: u32 = 64;
pub const ICON_BYTES: usize = (ICON_W * ICON_H * 4) as usize; // 16 KiB

pub const SHOT_W: u32 = 256;
pub const SHOT_H: u32 = 144;
pub const SHOT_BYTES: usize = (SHOT_W * SHOT_H * 4) as usize; // 144 KiB
pub const MAX_SHOT_SLOTS: usize = 12;

/// Bounded in-RAM decoded thumbnail LRU (12 MiB, safe for MEM2).
const MAX_RAM_BYTES: usize = 12 * 1024 * 1024;
/// Maximum raw HTTP image download size to protect MEM2 during decode.
const MAX_DOWNLOAD_BYTES: usize = 6 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Icon,
    Screenshot,
}

impl MediaKind {
    pub fn dims(self) -> (u32, u32) {
        match self {
            Self::Icon => (ICON_W, ICON_H),
            Self::Screenshot => (SHOT_W, SHOT_H),
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Screenshot => "shot",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MediaKey {
    kind: MediaKind,
    url: String,
}

struct MediaRequest {
    key: MediaKey,
}

struct CacheInner {
    entries: HashMap<MediaKey, Arc<Vec<u8>>>,
    lru: VecDeque<MediaKey>,
    ram_bytes: usize,
    in_flight: HashSet<MediaKey>,
    failed: HashSet<MediaKey>,
}

impl CacheInner {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            lru: VecDeque::new(),
            ram_bytes: 0,
            in_flight: HashSet::new(),
            failed: HashSet::new(),
        }
    }

    fn insert(&mut self, key: MediaKey, rgba: Vec<u8>) {
        let sz = rgba.len();
        if let Some(old) = self.entries.remove(&key) {
            self.ram_bytes = self.ram_bytes.saturating_sub(old.len());
            self.lru.retain(|k| k != &key);
        }
        while self.ram_bytes + sz > MAX_RAM_BYTES {
            if let Some(evict) = self.lru.pop_front() {
                if let Some(old) = self.entries.remove(&evict) {
                    self.ram_bytes = self.ram_bytes.saturating_sub(old.len());
                }
            } else {
                break;
            }
        }
        self.ram_bytes += sz;
        self.entries.insert(key.clone(), Arc::new(rgba));
        self.lru.push_back(key);
    }

    fn get(&mut self, key: &MediaKey) -> Option<Arc<Vec<u8>>> {
        let val = self.entries.get(key).cloned()?;
        self.lru.retain(|k| k != key);
        self.lru.push_back(key.clone());
        Some(val)
    }
}

pub struct ModMediaManager {
    cache: Arc<Mutex<CacheInner>>,
    tx: Option<Sender<MediaRequest>>,
    worker: Option<std::thread::JoinHandle<()>>,
    // Track what is currently uploaded to the GX2 1024x1024 atlas slots so we only patch on change.
    uploaded_icons: [Option<String>; 3],
    uploaded_shots: [Option<String>; MAX_SHOT_SLOTS],
}

impl ModMediaManager {
    pub fn new(app_root: &Path) -> Self {
        let cache = Arc::new(Mutex::new(CacheInner::new()));
        let cache_dir = app_root.join("cache").join("mod_media");
        let (tx, rx) = mpsc::channel::<MediaRequest>();
        let worker_cache = cache.clone();
        let worker = std::thread::Builder::new()
            .name("night-media".to_owned())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                crate::hub::spread_worker_core(1);
                let agent = crate::hub::http_agent();
                while let Ok(req) = rx.recv() {
                    let result = fetch_or_load_cached(agent, &cache_dir, &req.key);
                    if let Ok(mut g) = worker_cache.lock() {
                        g.in_flight.remove(&req.key);
                        match result {
                            Ok(rgba) => g.insert(req.key, rgba),
                            Err(_) => {
                                g.failed.insert(req.key);
                            }
                        }
                    }
                }
            })
            .ok();

        let has_worker = worker.is_some();
        Self {
            cache,
            tx: has_worker.then_some(tx),
            worker,
            uploaded_icons: [None, None, None],
            uploaded_shots: std::array::from_fn(|_| None),
        }
    }

    /// Signals the background `night-media` thread to exit by closing its channel
    /// and waits for it to terminate cleanly so CafeOS logs no active-thread warning.
    pub fn shutdown(&mut self) {
        self.tx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    /// Ensures the requested media URL is cached or queued for async download/decode.
    /// Returns the decoded RGBA buffer if immediately available.
    pub fn request_or_get(&mut self, kind: MediaKind, url: &str) -> Option<Arc<Vec<u8>>> {
        if url.is_empty() {
            return None;
        }
        let key = MediaKey {
            kind,
            url: url.to_owned(),
        };
        let mut g = self.cache.lock().ok()?;
        if let Some(buf) = g.get(&key) {
            return Some(buf);
        }
        if !g.in_flight.contains(&key) && !g.failed.contains(&key) {
            if let Some(tx) = &self.tx {
                g.in_flight.insert(key.clone());
                let _ = tx.send(MediaRequest { key });
            }
        }
        None
    }

    /// Synchronizes the 3 icon slots (x=512, 576, 640, y=0) and up to 12 screenshot slots
    /// (2 columns x 6 rows of 256x144 starting at x=512, y=64 in the 1024x1024 GX2 atlas)
    /// via `upload_cb(x, y, w, h, rgba_ptr)`.
    /// Returns `(icon_mask, shot_mask)`.
    pub fn sync_slots(
        &mut self,
        icon_urls: [&str; 3],
        shot_urls: &[String],
        shot_base: usize,
        upload_cb: unsafe extern "C" fn(u32, u32, u32, u32, *const u8),
    ) -> (u8, u16) {
        let mut icon_mask = 0u8;
        for (slot, url) in icon_urls.iter().enumerate() {
            if url.is_empty() {
                continue;
            }
            if let Some(rgba) = self.request_or_get(MediaKind::Icon, url) {
                if rgba.len() == ICON_BYTES {
                    if self.uploaded_icons[slot].as_deref() != Some(*url) {
                        let x = 512 + (slot as u32) * ICON_W;
                        unsafe { upload_cb(x, 0, ICON_W, ICON_H, rgba.as_ptr()) };
                        self.uploaded_icons[slot] = Some((*url).to_owned());
                    }
                    icon_mask |= 1u8 << slot;
                }
            }
        }
        let mut shot_mask = 0u16;
        for slot in 0..MAX_SHOT_SLOTS {
            let Some(url) = shot_urls.get(shot_base + slot) else {
                break;
            };
            if url.is_empty() {
                continue;
            }
            if let Some(rgba) = self.request_or_get(MediaKind::Screenshot, url) {
                if rgba.len() == SHOT_BYTES {
                    if self.uploaded_shots[slot].as_deref() != Some(url.as_str()) {
                        let x = 512 + ((slot as u32) % 2) * SHOT_W;
                        let y = 64 + ((slot as u32) / 2) * SHOT_H;
                        unsafe { upload_cb(x, y, SHOT_W, SHOT_H, rgba.as_ptr()) };
                        self.uploaded_shots[slot] = Some(url.clone());
                    }
                    shot_mask |= 1u16 << slot;
                }
            }
        }
        (icon_mask, shot_mask)
    }
}

fn cache_file_path(cache_dir: &Path, key: &MediaKey) -> PathBuf {
    let mut h = Sha256::new();
    h.update(key.kind.prefix().as_bytes());
    h.update(b":");
    h.update(key.url.as_bytes());
    let digest = format!("{:x}", h.finalize());
    cache_dir.join(format!("{}_{}.rgba", key.kind.prefix(), &digest[..20]))
}

fn fetch_or_load_cached(
    agent: &ureq::Agent,
    cache_dir: &Path,
    key: &MediaKey,
) -> Result<Vec<u8>, String> {
    let (tw, th) = key.kind.dims();
    let expected_len = (tw * th * 4) as usize;
    let path = cache_file_path(cache_dir, key);

    // Fast path: check SD thumbnail cache
    if let Ok(bytes) = fs::read(&path) {
        if bytes.len() == expected_len {
            return Ok(bytes);
        }
    }

    // Download over HTTPS with a strict size cap
    let resp = agent
        .get(&key.url)
        .call()
        .map_err(|e| format!("GET {}: {e}", key.url))?;
    let mut raw = Vec::new();
    resp.into_reader()
        .take((MAX_DOWNLOAD_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|e| format!("read {}: {e}", key.url))?;
    if raw.is_empty() || raw.len() > MAX_DOWNLOAD_BYTES {
        return Err("image empty or too large".to_owned());
    }

    // Decode PNG, JPEG, or WebP in pure Rust and downscale to bounded RGBA thumbnail
    let img = image::load_from_memory(&raw).map_err(|e| format!("decode image: {e}"))?;
    let rgba_img = img.to_rgba8();
    let resized = if rgba_img.width() == tw && rgba_img.height() == th {
        rgba_img
    } else {
        image::imageops::resize(&rgba_img, tw, th, FilterType::Triangle)
    };
    let out = resized.into_raw();
    if out.len() != expected_len {
        return Err("unexpected RGBA size".to_owned());
    }

    // Persist to SD cache using CafeOS-safe unlink-before-rename
    let _ = fs::create_dir_all(cache_dir);
    let part = path.with_extension("part");
    if let Ok(mut f) = File::create(&part) {
        if f.write_all(&out).is_ok() && f.flush().is_ok() {
            drop(f);
            let _ = fs::remove_file(&path);
            let _ = fs::rename(&part, &path);
        } else {
            let _ = fs::remove_file(&part);
        }
    }
    Ok(out)
}
