use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::Duration;

/// Runtime log parser selected by a manifest's `telemetry` IDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Parser {
    #[default]
    Generic,
    Cnf,
    /// See [`crate::pengvin_log`].
    Pengvin,
}

impl Parser {
    /// How long a periodic report counts as current.
    pub fn report_age(self) -> Duration {
        Duration::from_secs(match self {
            // Every 500 frames: 20 seconds at 25 FPS.
            Self::Pengvin => 30,
            _ => 12,
        })
    }
}

/// Unknown IDs return `None` so the caller can fall back to the generic parser.
pub fn parser(id: &str) -> Option<Parser> {
    match id {
        "generic" => Some(Parser::Generic),
        "cnf-v1" => Some(Parser::Cnf),
        "pengvin-v1" => Some(Parser::Pengvin),
        _ => None,
    }
}

const SAMPLE_LIMIT: usize = 1_440;
const HITCH_LIMIT: usize = 240;
pub const SAMPLE_PERIOD_MS: u64 = 5_000;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peaks {
    pub ram_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
    pub gtt_bytes: Option<u64>,
}

impl Peaks {
    pub fn record(&mut self, ram: Option<u64>, vram: Option<u64>, gtt: Option<u64>) {
        self.ram_bytes = self.ram_bytes.max(ram);
        self.vram_bytes = self.vram_bytes.max(vram);
        self.gtt_bytes = self.gtt_bytes.max(gtt);
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMemory {
    pub at_ms: Option<u64>,
    pub heap_mib: Option<u64>,
    pub heap_taken_mib: Option<u64>,
    pub retained_mip_mib: Option<u64>,
    pub views_shapes: Option<u64>,
    pub views_index: Option<u64>,
    pub views_ownerless: Option<u64>,
    pub views_free: Option<u64>,
    #[serde(default)]
    pub mips_hit: Option<u64>,
    #[serde(default)]
    pub mips_miss: Option<u64>,
    #[serde(default)]
    pub mips_drop: Option<u64>,
    #[serde(default)]
    pub mips_drop_mib: Option<u64>,
    #[serde(default)]
    pub mips_load_mib: Option<u64>,
    #[serde(default)]
    pub mips_quarantine: Option<u64>,
}

impl RuntimeMemory {
    pub fn from_fields(at_ms: Option<u64>, number: impl Fn(&str) -> Option<u64>) -> Option<Self> {
        let fields = [
            "texheap_heaps_mb",
            "texheap_taken_mb",
            "mips_kept_mb",
            "views_shapes",
            "views_index",
            "views_ownerless",
            "views_free",
            "mips_hit",
            "mips_miss",
            "mips_drop",
            "mips_drop_mb",
            "mips_load_mb",
            "mips_quar",
        ]
        .map(number);
        fields.iter().any(Option::is_some).then_some(Self {
            at_ms,
            heap_mib: fields[0],
            heap_taken_mib: fields[1],
            retained_mip_mib: fields[2],
            views_shapes: fields[3],
            views_index: fields[4],
            views_ownerless: fields[5],
            views_free: fields[6],
            mips_hit: fields[7],
            mips_miss: fields[8],
            mips_drop: fields[9],
            mips_drop_mib: fields[10],
            mips_load_mib: fields[11],
            mips_quarantine: fields[12],
        })
    }
}

pub fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|part| {
        let (name, value) = part.split_once('=')?;
        (name == key).then_some(value)
    })
}

pub fn runtime_memory(line: &str, at_ms: u64) -> Option<RuntimeMemory> {
    let (_, payload) = line.split_once("larp_gpu::shadow:")?;
    let (_, fields) = payload.split_once("mem_detail:")?;
    RuntimeMemory::from_fields(Some(at_ms), |name| field(fields, name)?.parse().ok())
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidecarTotals {
    pub peak_runtime_memory: Option<RuntimeMemory>,
    pub min_available_bytes: Option<u64>,
    pub swap_in_pages: Option<u64>,
    pub swap_out_pages: Option<u64>,
    pub min_meter_fps: Option<f64>,
    pub max_prep_ms: Option<f64>,
    pub max_gpu_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub p999_ms: Option<f64>,
    pub hitches_100_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerfReport {
    pub real_fps: Option<f64>,
    pub generated_fps: Option<f64>,
    pub frame_ms: Option<f64>,
    pub cpu_prep_ms: Option<f64>,
    pub draws: Option<u64>,
}

pub fn perf_report(line: &str) -> Option<PerfReport> {
    let (_, fields) = line.split_once("larp_gpu::host:")?;
    let (fps, fields) = fields.trim_start().split_once(" fps, ")?;
    let (frame, fields) = fields.split_once(" ms/frame (")?;
    let (cpu, fields) = fields.split_once(" ms preparing:")?;
    let number = |value: &str| {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    Some(PerfReport {
        real_fps: number(fps),
        generated_fps: None,
        frame_ms: number(frame),
        cpu_prep_ms: number(cpu),
        draws: fields
            .split_once("), ")
            .and_then(|(_, tail)| tail.split_once(" draws/frame")?.0.parse().ok()),
    })
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub at_ms: u64,
    pub real_fps: Option<f64>,
    pub generated_fps: Option<f64>,
    pub frame_ms: Option<f64>,
    pub cpu_prep_ms: Option<f64>,
    pub ram_bytes: Option<u64>,
    #[serde(default)]
    pub scope_anon_bytes: Option<u64>,
    #[serde(default)]
    pub scope_file_bytes: Option<u64>,
    #[serde(default)]
    pub pss_bytes: Option<u64>,
    #[serde(default)]
    pub private_dirty_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
    pub gtt_bytes: Option<u64>,
    pub host_available: Option<u64>,
    pub host_psi_full: Option<f64>,
    pub host_psi_some: Option<f64>,
    pub swap_in_pages: Option<u64>,
    pub swap_out_pages: Option<u64>,
    pub runtime_memory: Option<RuntimeMemory>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hitch {
    pub at_ms: u64,
    pub frame_us: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    pub samples: VecDeque<Sample>,
    pub hitches: VecDeque<Hitch>,
}

impl Trace {
    pub fn record_sample(&mut self, sample: Sample) {
        if self.samples.len() == SAMPLE_LIMIT {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    pub fn record_hitch(&mut self, at_ms: u64, frame_us: u64) {
        if self.hitches.len() == HITCH_LIMIT {
            self.hitches.pop_front();
        }
        self.hitches.push_back(Hitch { at_ms, frame_us });
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty() && self.hitches.is_empty()
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStats {
    pub low_one: Option<f64>,
    pub low_tenth: Option<f64>,
    pub hitches: Option<usize>,
    pub samples: usize,
}

pub fn frame_stats(frames: impl Iterator<Item = u64>) -> FrameStats {
    let mut frames: Vec<_> = frames.collect();
    if frames.is_empty() {
        return FrameStats::default();
    }
    frames.sort_unstable_by(|a, b| b.cmp(a));
    let low = |divisor: usize| {
        if frames.len() < divisor {
            return None;
        }
        let count = frames.len().div_ceil(divisor);
        let slow_us: u64 = frames.iter().take(count).sum();
        (slow_us != 0).then_some(1_000_000.0 * count as f64 / slow_us as f64)
    };
    FrameStats {
        low_one: low(100),
        low_tenth: low(1000),
        hitches: Some(frames.iter().take_while(|&&value| value >= 50_000).count()),
        samples: frames.len(),
    }
}

pub fn available_memory(text: &str) -> Option<u64> {
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let mut fields = value.split_whitespace();
    let kb = fields.next()?.parse::<u64>().ok()?;
    (fields.next()? == "kB")
        .then(|| kb.checked_mul(1024))
        .flatten()
}

pub fn psi_average(text: &str, level: &str) -> Option<f64> {
    let entry = text.lines().find_map(|line| {
        let (tag, fields) = line.split_once(' ')?;
        (tag == level).then_some(fields)
    })?;
    let avg = entry
        .split_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?;
    avg.parse::<f64>()
        .ok()
        .filter(|value| (0.0..=100.0).contains(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cnf_runtime_memory_retains_units_and_missing_fields() {
        let sample = runtime_memory("INFO larp_gpu::shadow: mem_detail: texheap_heaps_mb=6432 texheap_taken_mb=6190 mips_kept_mb=0 views_shapes=145497 views_index=89211 views_ownerless=1 views_free=2", 900).unwrap();
        assert_eq!(sample.at_ms, Some(900));
        assert_eq!(sample.heap_mib, Some(6432));
        assert_eq!(sample.retained_mip_mib, Some(0));
        assert_eq!(sample.views_shapes, Some(145497));
        assert_eq!(sample.views_ownerless, Some(1));
        let partial = runtime_memory(
            "INFO larp_gpu::shadow: mem_detail: views_free=nope views_index=44",
            1000,
        )
        .unwrap();
        assert_eq!(partial.views_index, Some(44));
        assert_eq!(partial.views_free, None);
        assert_eq!(partial.retained_mip_mib, None);
        assert!(runtime_memory("INFO larp_gpu::host: mem_detail: views_index=44", 1000).is_none());
    }

    #[test]
    fn trace_keeps_a_rolling_window_below_the_disk_read_limit() {
        let mut trace = Trace::default();
        for n in 0..1_500 {
            trace.record_sample(Sample {
                at_ms: n * SAMPLE_PERIOD_MS,
                ram_bytes: Some(12 * 1024 * 1024 * 1024),
                vram_bytes: Some(11 * 1024 * 1024 * 1024),
                gtt_bytes: Some(10 * 1024 * 1024 * 1024),
                cpu_prep_ms: Some(15.1),
                runtime_memory: runtime_memory("larp_gpu::shadow: mem_detail: texheap_heaps_mb=6432 texheap_taken_mb=6190 mips_kept_mb=0 views_shapes=145497 views_index=89211 views_ownerless=1 views_free=2", n),
                ..Sample::default()
            });
            trace.record_hitch(n * SAMPLE_PERIOD_MS, 76_001);
        }
        assert_eq!(trace.samples.len(), SAMPLE_LIMIT);
        assert_eq!(trace.samples[0].at_ms, 60 * SAMPLE_PERIOD_MS);
        assert_eq!(trace.hitches.len(), HITCH_LIMIT);
        let data = serde_json::to_string_pretty(&trace).unwrap();
        assert!(data.len() < 2 * 1024 * 1024, "{}", data.len());
        let restored: Trace = serde_json::from_str(&data).unwrap();
        assert_eq!(restored.samples.len(), SAMPLE_LIMIT);
        assert_eq!(restored.hitches.back().unwrap().frame_us, 76_001);
    }

    #[test]
    fn peak_memory_survives_drops_and_missing_teardown_counters() {
        let mut peaks = Peaks::default();
        peaks.record(Some(12), Some(3), Some(2));
        peaks.record(Some(4), Some(11), Some(4));
        peaks.record(None, Some(1), None);
        assert_eq!(
            (peaks.ram_bytes, peaks.vram_bytes, peaks.gtt_bytes),
            (Some(12), Some(11), Some(4))
        );
    }

    #[test]
    fn slow_tail_and_hitches_require_real_frame_samples() {
        let short = vec![16_000; 99];
        assert_eq!(frame_stats(short.into_iter()).low_one, None);
        let mut frames = vec![16_000; 999];
        frames.push(80_000);
        let result = frame_stats(frames.into_iter());
        assert_eq!(result.hitches, Some(1));
        assert_eq!(result.low_tenth, Some(12.5));
        assert!(result.low_one.unwrap() < 62.5);
    }

    #[test]
    fn linux_memory_units_and_pressure_are_parsed_explicitly() {
        assert_eq!(
            available_memory("MemTotal: 92 kB\nMemAvailable: 45 kB\n"),
            Some(46_080)
        );
        assert_eq!(available_memory("MemAvailable: 9 bytes\n"), None);
        assert_eq!(
            psi_average(
                "some avg10=9.10 avg60=2.01\nfull avg10=1.25 avg60=0.11",
                "full"
            ),
            Some(1.25)
        );
    }
}
