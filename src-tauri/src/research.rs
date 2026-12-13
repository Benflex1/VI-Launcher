use crate::storage;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Benchmark {
    id: String,
    suite: &'static str,
    variant: String,
    workload: String,
    backend: String,
    pacing: String,
    profile: String,
    valid: bool,
    fps: Option<f64>,
    one_percent_low: Option<f64>,
    tenth_percent_low: Option<f64>,
    hitches: Option<u64>,
    source: String,
    exe_hash: String,
    cache_set: String,
    window: Option<f64>,
}

fn field(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(500)
        .collect()
}

fn positive(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite() && *n > 0.0)
}

fn parse_victory(id: String, value: &Value) -> Benchmark {
    let coherent = value
        .pointer("/measurement/coherence/coherent")
        .and_then(Value::as_bool)
        != Some(false);
    let sample = |path| {
        if coherent {
            positive(value.pointer(path))
        } else {
            None
        }
    };
    Benchmark {
        id,
        suite: "Victory",
        variant: field(value, "/variant"),
        workload: field(value, "/workload"),
        backend: field(value, "/request/backend"),
        pacing: field(value, "/request/pacing"),
        profile: field(value, "/request/profile"),
        valid: coherent && value["valid"].as_bool().unwrap_or(false),
        fps: sample("/measurement/reported_fps")
            .or_else(|| sample("/measurement/frame_times/average_fps")),
        one_percent_low: sample("/measurement/frame_times/one_percent_low_fps"),
        tenth_percent_low: sample("/measurement/frame_times/point_one_percent_low_fps"),
        hitches: value
            .pointer("/measurement/hitches/ge50_ms")
            .and_then(Value::as_u64),
        source: field(value, "/measurement/fps_source"),
        exe_hash: field(value, "/request/exe_sha256"),
        cache_set: field(value, "/request/cache_set"),
        window: positive(value.pointer("/request/measure_s")),
    }
}

fn parse_cnf(id: String, value: &Value) -> Benchmark {
    let fps = positive(value.pointer("/metrics/real_fps"))
        .or_else(|| positive(value.pointer("/metrics/fps")));
    Benchmark {
        id,
        suite: "CNF",
        variant: field(value, "/preset"),
        workload: field(value, "/workload"),
        backend: field(value, "/backend"),
        pacing: field(value, "/pacing"),
        profile: field(value, "/console"),
        valid: (value["segment_done"] == true || value["valid"] == true)
            && value["errors"].as_u64() == Some(0)
            && fps.is_some(),
        fps,
        one_percent_low: positive(value.pointer("/metrics/low1_real_fps"))
            .or_else(|| positive(value.pointer("/metrics/low1_fps"))),
        tenth_percent_low: positive(value.pointer("/metrics/low01_fps")),
        hitches: value.pointer("/metrics/ge50_ms").and_then(Value::as_u64),
        source: "Real presents".into(),
        exe_hash: field(value, "/exe_sha256"),
        cache_set: field(value, "/cache_set"),
        window: positive(value.pointer("/metrics/duration_s")),
    }
}

pub fn benchmarks(games: &Path) -> Vec<Benchmark> {
    let mut result = vec![];
    for (relative, file, cnf) in [
        ("victory-bench/runs", "result.json", false),
        ("cnf-eval/bench/runs", "summary.json", true),
        ("cnf-eval/bench/openworld", "summary.json", true),
        ("cnf-eval/bench/mem-investigate", "summary.json", true),
    ] {
        let Ok(dir) = storage::checked_dir(games, Path::new(relative)) else {
            continue;
        };
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        let mut items: Vec<_> = items
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .collect();
        items.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));
        for entry in items.into_iter().take(60) {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !storage::id(&id) {
                continue;
            }
            let Ok(value) = storage::json::<Value>(&entry.path().join(file)) else {
                continue;
            };
            let id = if cnf { format!("CNF/{id}") } else { id };
            result.push(if cnf {
                parse_cnf(id, &value)
            } else {
                parse_victory(id, &value)
            });
        }
    }
    result.sort_by(|a, b| {
        b.id.split('/')
            .next_back()
            .cmp(&a.id.split('/').next_back())
    });
    result
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub id: String,
    pub archived: bool,
    name: String,
    kind: &'static str,
    bytes: u64,
    modified: u64,
}

pub fn artifacts(games: &Path) -> Vec<Artifact> {
    let groups = [
        ("cnf-eval/recordings", Some("input.jsonl"), "CNF input"),
        (
            "victory-bench/recordings",
            Some("input.jsonl"),
            "VIctory input",
        ),
        (
            "victory-xmem-runtime-97c995c-fg/captures",
            None,
            "GPU capture",
        ),
    ];
    let mut result = vec![];
    for (relative, filename, kind) in groups {
        let Ok(dir) = storage::checked_dir(games, Path::new(relative)) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries
            .flatten()
            .take(200)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        {
            let path = entry.path();
            let files: Vec<_> = if let Some(name) = filename {
                vec![path.join(name)]
            } else {
                let Ok(files) = fs::read_dir(&path) else {
                    continue;
                };
                files
                    .flatten()
                    .take(80)
                    .map(|file| file.path())
                    .filter(|file| file.extension().is_some_and(|ext| ext == "rgp"))
                    .collect()
            };
            for file in files {
                let Ok(metadata) = fs::symlink_metadata(&file) else {
                    continue;
                };
                if !metadata.is_file() {
                    continue;
                }
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |time| time.as_secs());
                let name = if filename.is_some() {
                    entry.file_name().to_string_lossy().into_owned()
                } else {
                    format!(
                        "{}/{}",
                        entry.file_name().to_string_lossy(),
                        file.file_name().unwrap_or_default().to_string_lossy()
                    )
                };
                use sha2::{Digest, Sha256};
                let id = format!("{:x}", Sha256::digest(format!("{kind}\0{name}")));
                result.push(Artifact {
                    id,
                    archived: false,
                    name,
                    kind,
                    bytes: metadata.len(),
                    modified,
                });
            }
        }
    }
    result.sort_by_key(|artifact| std::cmp::Reverse(artifact.modified));
    result.truncate(100);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cnf_import_prefers_real_fps_and_retains_missing_conditions() {
        let fixture = serde_json::json!({"segment_done": true, "errors": 0, "preset": "1080p-fg",
            "metrics":{"real_fps":42.0,"est_disp_fps":84.0,"low1_real_fps":31.0,"ge50_ms":3}});
        let row = parse_cnf("fixture".into(), &fixture);
        assert!(row.valid);
        assert_eq!(row.fps, Some(42.0));
        assert_eq!(row.one_percent_low, Some(31.0));
        assert_eq!(row.hitches, Some(3));
        assert!(row.workload.is_empty() && row.exe_hash.is_empty());
    }
}
