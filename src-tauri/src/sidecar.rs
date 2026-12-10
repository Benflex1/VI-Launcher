use crate::{
    adapters::Adapter,
    registry::Runtime,
    session::Metrics,
    storage,
    telemetry::{FrameStats, RuntimeMemory, Sample, Trace},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// One descriptor-declared standalone telemetry source. The layout and the
/// filename prefix come from the runtime manifest, so a supported writer can
/// live under any installation root.
#[derive(Clone, Debug)]
pub struct Spec {
    pub runtime: String,
    pub label: String,
    pub prefix: String,
    pub modes: Vec<String>,
    pub root: PathBuf,
}

const CSV_SUFFIX: &str = ".telemetry.csv";
const CSV_HEADER: &str = "elapsed_s,vram_mb,gtt_mb,pss_mb,priv_dirty_mb,cg_cur_mb,cg_anon_mb,cg_file_mb,mem_avail_mb,d_pswpin,d_pswpout,psi_some10,psi_full10";
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// Builds the supported telemetry sources for installed runtimes. Each
/// descriptor contributes its own installation root plus the configured runtime
/// roots, so logs from a second reviewed installation remain visible.
/// Descriptors without a declared telemetry root or prefix do not contribute.
pub fn specs(adapters: &[Runtime], roots: &[PathBuf]) -> Vec<Spec> {
    let mut specs = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for runtime in adapters {
        for root in
            std::iter::once(runtime.root.as_path()).chain(roots.iter().map(PathBuf::as_path))
        {
            let Some(spec) = spec(&runtime.adapter, root) else {
                continue;
            };
            if seen.insert((spec.runtime.clone(), spec.root.clone())) {
                specs.push(spec);
            }
        }
    }
    specs
}

fn spec(adapter: &Adapter, root: &Path) -> Option<Spec> {
    let relative = adapter.telemetry_root.as_deref()?;
    let prefix = adapter
        .telemetry_prefix
        .as_deref()
        .filter(|prefix| !prefix.is_empty())?;
    let root = storage::checked_dir(root, Path::new(relative)).ok()?;
    Some(Spec {
        runtime: adapter.id.clone(),
        label: format!("{} · sidecar", adapter.name),
        prefix: prefix.to_owned(),
        modes: adapter.modes.iter().map(|mode| mode.id.clone()).collect(),
        root,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub runtime: String,
    pub mode: String,
    pub completed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub mode: String,
    pub started: u64,
    pub seconds: u64,
    pub complete: bool,
    pub metrics: Metrics,
    pub trace: Trace,
}

#[derive(Deserialize)]
struct Report {
    schema_version: u32,
    duration_s: f64,
    #[serde(default)]
    peaks: ReportPeaks,
    frame_stats: Option<Frames>,
    meter_summary: Option<Meter>,
    #[serde(default)]
    mem_detail_last: BTreeMap<String, u64>,
    #[serde(default)]
    mem_detail_peak: BTreeMap<String, u64>,
    mem_avail_min_mb: Option<i64>,
    swap_pages_total: Option<Swap>,
}

#[derive(Default, Deserialize)]
struct ReportPeaks {
    cg_cur_mb: Option<u64>,
    vram_mb: Option<u64>,
    gtt_mb: Option<u64>,
}

#[derive(Deserialize)]
struct Frames {
    samples: usize,
    real_fps: Option<f64>,
    low1_real_fps: Option<f64>,
    low01_real_fps: Option<f64>,
    ge50_ms: Option<u64>,
    ge100_ms: Option<u64>,
    p50_ms: Option<f64>,
    p95_ms: Option<f64>,
    p99_ms: Option<f64>,
    p999_ms: Option<f64>,
}

#[derive(Deserialize)]
struct Meter {
    median_fps: Option<f64>,
    min_fps: Option<f64>,
    max_prep_ms: Option<f64>,
    max_gpu_ms: Option<f64>,
}

#[derive(Deserialize)]
struct Swap {
    pswpin: u64,
    pswpout: u64,
}

/// Adapter id and history label of the runtime that wrote this sidecar session.
pub fn runtime(specs: &[Spec], id: &str) -> Option<(String, String)> {
    find(specs, id).map(|(spec, _, _)| (spec.runtime.clone(), spec.label.clone()))
}

fn session_name<'a>(id: &'a str, prefix: &str, modes: &[String]) -> Option<(&'a str, &'a str)> {
    let tail = id.strip_prefix(prefix)?;
    if tail.len() < 16 || !storage::id(id) {
        return None;
    }
    let (mode, stamp) = tail.split_at(tail.len() - 15);
    let date = stamp.as_bytes();
    if date[8] != b'-'
        || !date
            .iter()
            .enumerate()
            .all(|(i, b)| i == 8 || b.is_ascii_digit())
    {
        return None;
    }
    let mode = mode.strip_suffix('-')?;
    modes
        .iter()
        .any(|declared| declared == mode)
        .then_some((mode, stamp))
}

/// Resolves a source id to its descriptor and parsed mode/stamp. A source whose
/// root actually contains the CSV wins; otherwise the longest prefix wins so a
/// runtime id that is a prefix of another cannot alias its sessions.
fn find<'a>(specs: &'a [Spec], id: &'a str) -> Option<(&'a Spec, &'a str, &'a str)> {
    let mut fallback: Option<(&Spec, &str, &str)> = None;
    for spec in specs {
        let Some((mode, stamp)) = session_name(id, &spec.prefix, &spec.modes) else {
            continue;
        };
        if spec.root.join(format!("{id}{CSV_SUFFIX}")).is_file() {
            return Some((spec, mode, stamp));
        }
        if fallback.is_none_or(|(current, _, _)| spec.prefix.len() > current.prefix.len()) {
            fallback = Some((spec, mode, stamp));
        }
    }
    fallback
}

pub fn sources(specs: &[Spec]) -> Vec<Source> {
    let mut entries = vec![];
    for spec in specs {
        let Ok(items) = fs::read_dir(&spec.root) else {
            continue;
        };
        entries.extend(items.flatten().take(2048).filter_map(|entry| {
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let name = entry.file_name();
            let id = name.to_str()?.strip_suffix(CSV_SUFFIX)?;
            let (mode, stamp) = session_name(id, &spec.prefix, &spec.modes)?;
            Some((
                stamp.to_owned(),
                Source {
                    id: id.into(),
                    runtime: spec.runtime.clone(),
                    mode: mode.into(),
                    completed: fs::symlink_metadata(spec.root.join(format!("{id}.telemetry.json")))
                        .is_ok_and(|m| m.is_file()),
                },
            ))
        }));
    }
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    entries
        .into_iter()
        .take(50)
        .map(|(_, source)| source)
        .collect()
}

fn nonnegative(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.0).then_some(value)
}

fn elapsed_ms(value: f64) -> Option<u64> {
    nonnegative(value)
        .filter(|n| *n <= 7.0 * 24.0 * 3600.0)
        .map(|n| (n * 1000.0).round() as u64)
}

fn bytes(value: &str) -> Option<u64> {
    value.parse::<u64>().ok()?.checked_mul(MIB)
}

fn csv_trace(text: &str) -> io::Result<Trace> {
    let (header, _) = text
        .split_once('\n')
        .ok_or_else(|| io::Error::other("CNF telemetry CSV header is incomplete"))?;
    if header.trim_end_matches('\r') != CSV_HEADER {
        return Err(io::Error::other("Unsupported CNF telemetry CSV schema"));
    }
    let mut trace = Trace::default();
    // Live readers may catch a writer in the middle of the final record.
    if let Some((complete, _)) = text.rsplit_once('\n') {
        for row in complete.lines().skip(1) {
            let Ok(col) = <[&str; 13]>::try_from(row.split(',').collect::<Vec<_>>()) else {
                continue;
            };
            let Some(at_ms) = col[0].parse().ok().and_then(elapsed_ms) else {
                continue;
            };
            if trace.samples.back().is_some_and(|last| at_ms <= last.at_ms) {
                continue;
            }
            let psi = |value: &str| {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|n| (0.0..=100.0).contains(n))
            };
            trace.record_sample(Sample {
                at_ms,
                vram_bytes: bytes(col[1]),
                gtt_bytes: bytes(col[2]),
                pss_bytes: bytes(col[3]).filter(|&n| n != 0),
                private_dirty_bytes: bytes(col[4]).filter(|&n| n != 0),
                ram_bytes: bytes(col[5]).filter(|&n| n != 0),
                scope_anon_bytes: bytes(col[6]).filter(|&n| n != 0),
                scope_file_bytes: bytes(col[7]).filter(|&n| n != 0),
                host_available: bytes(col[8]),
                swap_in_pages: col[9].parse().ok(),
                swap_out_pages: col[10].parse().ok(),
                host_psi_some: psi(col[11]),
                host_psi_full: psi(col[12]),
                ..Sample::default()
            });
        }
    }
    Ok(trace)
}

pub fn read(specs: &[Spec], id: &str) -> io::Result<Snapshot> {
    let (spec, mode, _) =
        find(specs, id).ok_or_else(|| io::Error::other("Unknown CNF telemetry source"))?;
    let root = &spec.root;
    let file = storage::regular_file(&root.join(format!("{id}{CSV_SUFFIX}")))?;
    let modified = file
        .metadata()?
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(storage::now, |at| at.as_secs());
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("CNF telemetry CSV exceeds the size limit"));
    }
    let trace = csv_trace(&text)?;
    let mut seconds = trace.samples.back().map_or(0, |sample| sample.at_ms / 1000);
    let mut metrics = Metrics::default();
    for sample in &trace.samples {
        metrics
            .peaks
            .record(sample.ram_bytes, sample.vram_bytes, sample.gtt_bytes);
    }
    if let Some(sample) = trace.samples.back() {
        metrics.ram_bytes = sample.ram_bytes;
        metrics.vram_bytes = sample.vram_bytes;
        metrics.gtt_bytes = sample.gtt_bytes;
        metrics.scope_anon_bytes = sample.scope_anon_bytes;
        metrics.scope_file_bytes = sample.scope_file_bytes;
        metrics.host_available = sample.host_available;
        metrics.host_psi_full = sample.host_psi_full;
        metrics.host_psi_some = sample.host_psi_some;
        metrics.host_swap_in_pages = sample.swap_in_pages;
        metrics.host_swap_out_pages = sample.swap_out_pages;
    }

    let report_path = root.join(format!("{id}.telemetry.json"));
    let complete = match storage::json::<Report>(&report_path) {
        Ok(report) => {
            if report.schema_version != 1 {
                return Err(io::Error::other("Unsupported CNF telemetry JSON schema"));
            }
            seconds = elapsed_ms(report.duration_s)
                .ok_or_else(|| io::Error::other("Invalid CNF telemetry duration"))?
                / 1000;
            let peak =
                |value: Option<u64>| value.and_then(|n| n.checked_mul(MIB)).filter(|&n| n != 0);
            metrics.peaks.record(
                peak(report.peaks.cg_cur_mb),
                peak(report.peaks.vram_mb),
                peak(report.peaks.gtt_mb),
            );
            let frames = report.frame_stats.filter(|frames| frames.samples > 0);
            if let Some(frames) = &frames {
                metrics.real_fps = frames.real_fps.and_then(nonnegative);
                metrics.total_hitches = frames.ge50_ms;
                metrics.frame_stats = FrameStats {
                    low_one: frames
                        .low1_real_fps
                        .filter(|_| frames.samples >= 100)
                        .and_then(nonnegative),
                    low_tenth: frames
                        .low01_real_fps
                        .filter(|_| frames.samples >= 1000)
                        .and_then(nonnegative),
                    hitches: frames.ge50_ms.and_then(|n| usize::try_from(n).ok()),
                    samples: frames.samples,
                };
            }
            let details =
                RuntimeMemory::from_fields(None, |key| report.mem_detail_last.get(key).copied());
            let peak_details =
                RuntimeMemory::from_fields(None, |key| report.mem_detail_peak.get(key).copied());
            metrics.runtime_memory = details;
            let meter = report.meter_summary;
            if metrics.real_fps.is_none() {
                metrics.real_fps = meter
                    .as_ref()
                    .and_then(|report| report.median_fps)
                    .and_then(nonnegative);
                metrics.periodic_fps = metrics.real_fps.is_some();
            }
            metrics.sidecar = Some(crate::telemetry::SidecarTotals {
                peak_runtime_memory: peak_details,
                min_available_bytes: report
                    .mem_avail_min_mb
                    .and_then(|n| u64::try_from(n).ok())
                    .and_then(|n| n.checked_mul(MIB)),
                swap_in_pages: report.swap_pages_total.as_ref().map(|swap| swap.pswpin),
                swap_out_pages: report.swap_pages_total.as_ref().map(|swap| swap.pswpout),
                min_meter_fps: meter
                    .as_ref()
                    .and_then(|report| report.min_fps)
                    .and_then(nonnegative),
                max_prep_ms: meter
                    .as_ref()
                    .and_then(|report| report.max_prep_ms)
                    .and_then(nonnegative),
                max_gpu_ms: meter
                    .as_ref()
                    .and_then(|report| report.max_gpu_ms)
                    .and_then(nonnegative),
                p50_ms: frames
                    .as_ref()
                    .and_then(|frames| frames.p50_ms)
                    .and_then(nonnegative),
                p95_ms: frames
                    .as_ref()
                    .and_then(|frames| frames.p95_ms)
                    .and_then(nonnegative),
                p99_ms: frames
                    .as_ref()
                    .and_then(|frames| frames.p99_ms)
                    .and_then(nonnegative),
                p999_ms: frames
                    .as_ref()
                    .and_then(|frames| frames.p999_ms)
                    .and_then(nonnegative),
                hitches_100_ms: frames.as_ref().and_then(|frames| frames.ge100_ms),
            });
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    Ok(Snapshot {
        mode: mode.into(),
        started: modified.saturating_sub(seconds),
        seconds,
        complete,
        metrics,
        trace,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "play-cnf-v118-stream-1440p-fg-qual-20261206-180035";
    const ID_V123: &str = "play-cnf-v123-1080p-fg-20261207-130500";
    const ROW1: &str = "0.0,-1,-1,0,0,0,0,0,12800,0,0,0.07,0.0\n";
    const ROW2: &str = "5.0,17000,2100,7000,6900,7400,7250,110,12000,35,7,0.81,0.43\n";

    /// Builds specs from the bundled manifests under one writable root.
    fn specs_at(root: &Path) -> Vec<Spec> {
        let mut specs = vec![];
        for adapter in crate::adapters::roster(false) {
            let (Some(relative), Some(prefix)) = (
                adapter.telemetry_root.as_ref(),
                adapter.telemetry_prefix.as_ref(),
            ) else {
                continue;
            };
            let log_root = root.join(relative);
            fs::create_dir_all(&log_root).unwrap();
            specs.push(Spec {
                runtime: adapter.id.clone(),
                label: format!("{} · sidecar", adapter.name),
                prefix: prefix.clone(),
                modes: adapter.modes.iter().map(|mode| mode.id.clone()).collect(),
                root: log_root,
            });
        }
        specs
    }

    #[test]
    fn live_csv_waits_for_a_complete_row_and_distinguishes_missing_values() {
        let root = tempfile::tempdir().unwrap();
        let specs = specs_at(root.path());
        let logs = specs[0].root.clone();
        let csv = logs.join(format!("{ID}{CSV_SUFFIX}"));
        fs::write(&csv, format!("{CSV_HEADER}\r\n{ROW1}5.0,17000")).unwrap();
        let snap = read(&specs, ID).unwrap();
        assert!(!snap.complete);
        assert_eq!(snap.trace.samples.len(), 1);
        assert_eq!(snap.metrics.vram_bytes, None);
        assert_eq!(snap.metrics.ram_bytes, None);
        fs::write(csv, format!("{CSV_HEADER}\n{ROW1}{ROW2}")).unwrap();
        let snap = read(&specs, ID).unwrap();
        assert_eq!(snap.trace.samples[1].pss_bytes, Some(7000 * MIB));
        assert_eq!(snap.metrics.host_swap_in_pages, Some(35));
        assert_eq!(snap.metrics.host_psi_full, Some(0.43));
        assert_eq!(sources(&specs)[0].id, ID);
        assert!(read(&specs, "../alternate").is_err());
    }

    #[test]
    fn candidates_are_read_with_their_own_runtime_identity() {
        const ID_V124: &str = "play-cnf-v124-1440p-fsr-qual-20261207-233000";
        let root = tempfile::tempdir().unwrap();
        let specs = specs_at(root.path());
        assert_eq!(runtime(&specs, ID).unwrap().0, "cnf-v118-stream");
        assert_eq!(runtime(&specs, ID_V123).unwrap().0, "cnf-v123-amd");
        assert_eq!(
            runtime(&specs, ID_V123).unwrap().1,
            "CNF v1.2.3-amd · sidecar"
        );
        // A stream-prefixed id never aliases the shorter v1.2.3 prefix, and bad modes fail.
        assert!(runtime(&specs, "play-cnf-v123-unknown-mode-20261207-130500").is_none());
        assert!(runtime(&specs, "play-cnf-v1234-1440p-fg-qual-20261207-130500").is_none());
        let logs = specs[0].root.clone();
        for id in [ID, ID_V123, ID_V124] {
            fs::write(
                logs.join(format!("{id}{CSV_SUFFIX}")),
                format!("{CSV_HEADER}\n{ROW1}{ROW2}"),
            )
            .unwrap();
        }
        let found: Vec<_> = sources(&specs)
            .into_iter()
            .map(|s| (s.runtime, s.mode))
            .collect();
        assert!(found.contains(&("cnf-v123-amd".into(), "1080p-fg".into())));
        assert!(found.contains(&("cnf-v118-stream".into(), "1440p-fg-qual".into())));
        assert!(found.contains(&("cnf-v124-amd".into(), "1440p-fsr-qual".into())));
        assert_eq!(read(&specs, ID_V123).unwrap().mode, "1080p-fg");
        assert_eq!(
            runtime(&specs, ID_V124).unwrap().1,
            "CNF v1.2.4-amd · sidecar"
        );
    }

    #[test]
    fn completed_pair_preserves_schema_totals_without_fabricated_timing_points() {
        let root = tempfile::tempdir().unwrap();
        let specs = specs_at(root.path());
        let logs = specs[0].root.clone();
        fs::write(
            logs.join(format!("{ID}{CSV_SUFFIX}")),
            format!("{CSV_HEADER}\n{ROW1}{ROW2}"),
        )
        .unwrap();
        let path = logs.join(format!("{ID}.telemetry.json"));
        let mut report = serde_json::json!({
            "schema_version": 1, "duration_s": 9.0,
            "peaks": {"vram_mb": 18100, "cg_cur_mb": 8000, "gtt_mb": 2350, "psi_some10": 0.81, "psi_full10": 0.43},
            "mem_avail_min_mb": 11800,
            "swap_pages_total": {"pswpin": 35, "pswpout": 7},
            "frame_stats": {"samples": 1100, "real_fps": 58.2, "low1_real_fps": 31.0, "low01_real_fps": 14.0, "ge50_ms": 8},
            "meter_summary": {"median_fps": 54.0, "min_fps": 47.0, "max_prep_ms": 5.3, "max_gpu_ms": 17.0},
            "mem_detail_last": {"texheap_heaps_mb": 2432, "mips_hit": 50, "views_shapes": 51195, "new_unknown_counter": 99},
            "mem_detail_peak": {"mips_kept_mb": 899, "mips_quar": 9},
            "csv_path": "/untrusted/reference/ignored", "log_path": "/untrusted/reference/ignored"
        });
        fs::write(&path, report.to_string()).unwrap();
        let snap = read(&specs, ID).unwrap();
        assert!(snap.complete);
        assert_eq!(snap.metrics.peaks.vram_bytes, Some(18100 * MIB));
        assert_eq!(snap.metrics.real_fps, Some(58.2));
        assert_eq!(snap.metrics.generated_fps, None);
        assert_eq!(snap.metrics.frame_stats.low_tenth, Some(14.0));
        assert_eq!(snap.metrics.total_hitches, Some(8));
        assert!(snap.trace.hitches.is_empty());
        assert_eq!(snap.metrics.runtime_memory.unwrap().mips_hit, Some(50));
        assert_eq!(snap.metrics.sidecar.unwrap().max_prep_ms, Some(5.3));
        report["schema_version"] = 2.into();
        fs::write(path, report.to_string()).unwrap();
        assert!(read(&specs, ID).is_err());
    }
}
