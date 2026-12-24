use super::{plain, store, BenchmarkProfile, BENCHMARK_SCENES};
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_REPORT_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn read(folder: &Path, id: &str) -> Option<Value> {
    if !store::identifier(id) || !id.ends_with(".json") || !plain(folder, true) {
        return None;
    }
    let path = folder.join(id);
    if !plain(&path, false) {
        return None;
    }
    let bytes = store::read_limited(&path, MAX_REPORT_BYTES).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    (value["format"].as_str()? == "horizon-benchmark-report" && value["version"].as_u64()? == 1)
        .then_some(value)
}

pub(super) const CAPTURE_CHUNK_BYTES: u64 = 48 * 1024;
// Keep the published HZP3 layout in sync with gx2_profile.c.
const CAPTURE_HEADER_BYTES: usize = 28;
const CAPTURE_FRAME_BYTES: u32 = 352;
const CAPTURE_CAPACITY: u32 = 4096;

pub(super) fn capture_chunk(folder: &Path, id: &str, offset: u64) -> Option<(u64, Vec<u8>)> {
    let (report_stem, profile) = id.strip_suffix(".hzp")?.rsplit_once('-')?;
    BenchmarkProfile::parse(profile)?;
    let (stamp, scenario) = report_stem.strip_prefix("game-")?.split_once('-')?;
    if stamp.len() != 14
        || !stamp.bytes().all(|byte| byte.is_ascii_digit())
        || !BENCHMARK_SCENES.iter().any(|(name, _)| *name == scenario)
        || !plain(folder, true)
        || !plain(&folder.join(format!("{report_stem}.json")), false)
    {
        return None;
    }
    let path = folder.join(id);
    if !plain(&path, false) {
        return None;
    }

    let mut capture = File::open(path).ok()?;
    let metadata = capture
        .metadata()
        .ok()
        .filter(|metadata| metadata.is_file())?;
    let mut header = [0; CAPTURE_HEADER_BYTES];
    capture.read_exact(&mut header).ok()?;
    let [magic, version, clock_hz, record_size, capacity, count, total] =
        std::array::from_fn(|index| {
            u32::from_be_bytes(header[index * 4..index * 4 + 4].try_into().unwrap())
        });
    let size = CAPTURE_HEADER_BYTES as u64 + u64::from(count) * u64::from(CAPTURE_FRAME_BYTES);
    if magic != u32::from_be_bytes(*b"HZP3")
        || version != 3
        || clock_hz == 0
        || record_size != CAPTURE_FRAME_BYTES
        || capacity != CAPTURE_CAPACITY
        || count == 0
        || count != capacity.min(total)
        || metadata.len() != size
        || offset >= size
    {
        return None;
    }

    capture.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; (size - offset).min(CAPTURE_CHUNK_BYTES) as usize];
    capture.read_exact(&mut bytes).ok()?;
    Some((size, bytes))
}

/// Keep the standard measurement data and omit local report annotations and attachments.
pub(super) fn for_agent(mut report: Value) -> Value {
    if let Some(fields) = report.as_object_mut() {
        fields.retain(|key, _| {
            matches!(
                key.as_str(),
                "format"
                    | "version"
                    | "kind"
                    | "created"
                    | "app"
                    | "hardware"
                    | "conditions"
                    | "metrics"
                    | "frames"
                    | "ab"
            )
        });
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            use std::time::{SystemTime, UNIX_EPOCH};
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("wiiu-reports-{}-{stamp}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn exports_measurements_without_local_attachments_or_labels() {
        let scratch = Scratch::new();
        let filename = "game-20261126-village.json";
        let report = json!({
            "format": "horizon-benchmark-report",
            "version": 1,
            "conditions": {"scenario": "village"},
            "metrics": {"paired_fps": {"mean": 20.0}},
            "frames": [{"phase": "game", "p95_ms": 50.0}],
            "local": ["trace.json"],
            "label": "personal label",
        });
        fs::write(scratch.0.join(filename), report.to_string()).unwrap();
        let reply = for_agent(read(&scratch.0, filename).unwrap());
        assert_eq!(
            reply,
            json!({
                "format": "horizon-benchmark-report",
                "version": 1,
                "conditions": {"scenario": "village"},
                "metrics": {"paired_fps": {"mean": 20.0}},
                "frames": [{"phase": "game", "p95_ms": 50.0}],
            })
        );
    }

    #[test]
    fn captures_are_bounded_complete_hzp3_files_with_a_published_report() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let report = "game-20261126201800-cafe-stationary";
        let id = "game-20261126201800-cafe-stationary-4r.hzp";
        let path = folder.join(id);
        let records = 160;
        let mut fixture = [
            u32::from_be_bytes(*b"HZP3"),
            3,
            62_156_250,
            352,
            4096,
            records,
            records,
        ]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect::<Vec<_>>();
        fixture.extend((0..records * 352).map(|index| index as u8));
        fs::write(&path, &fixture).unwrap();
        assert!(capture_chunk(folder, id, 0).is_none());
        fs::write(folder.join(format!("{report}.json")), "{}").unwrap();

        let (total, first) = capture_chunk(folder, id, 0).unwrap();
        assert_eq!(total, fixture.len() as u64);
        assert_eq!(first.len(), 48 * 1024);
        let (_, tail) = capture_chunk(folder, id, first.len() as u64).unwrap();
        assert_eq!([first, tail].concat(), fixture);
        assert!(capture_chunk(folder, id, total).is_none());

        fs::write(&path, &fixture[..fixture.len() - 1]).unwrap();
        assert!(capture_chunk(folder, id, 0).is_none());
        fixture[0] = 0;
        fs::write(&path, &fixture).unwrap();
        assert!(capture_chunk(folder, id, 0).is_none());
        fs::rename(&path, folder.join("loose-4r.hzp")).unwrap();
        assert!(capture_chunk(folder, "loose-4r.hzp", 0).is_none());
        assert!(capture_chunk(folder, "../loose-4r.hzp", 0).is_none());
    }

    #[test]
    fn refuses_paths_non_reports_and_excess_size() {
        let scratch = Scratch::new();
        let folder = scratch.0.join("benchmarks");
        fs::create_dir(&folder).unwrap();
        let report = br#"{"format":"horizon-benchmark-report","version":1}"#;
        fs::write(scratch.0.join("outer.json"), report).unwrap();
        assert!(read(&folder, "../outer.json").is_none());
        fs::write(folder.join("settings.json"), br#"{"version":1}"#).unwrap();
        assert!(read(&folder, "settings.json").is_none());
        fs::File::create(folder.join("oversize.json"))
            .unwrap()
            .set_len(MAX_REPORT_BYTES + 1)
            .unwrap();
        assert!(read(&folder, "oversize.json").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(scratch.0.join("outer.json"), folder.join("link.json"))
                .unwrap();
            assert!(read(&folder, "link.json").is_none());
        }
    }
}
