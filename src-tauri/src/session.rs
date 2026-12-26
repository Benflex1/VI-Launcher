use crate::{
    adapters::{Adapter, Family, Settings, hash_file, reviewed_script},
    capabilities::HostCapabilities,
    execution::ExecutionMode,
    gpu::GpuDevice,
    mod_contract::LoadedMods,
    pengvin_log,
    play_state::Start,
    storage, telemetry,
    tools::Tools,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::{
    fs::{MetadataExt, OpenOptionsExt},
    process::{CommandExt, ExitStatusExt},
};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const MAX_LOGS: usize = 350;
const MAX_LINE: u64 = 8192;
/// How long a session may show no sign of its game before Play stops saying
/// that it is starting, and the same while umu-launcher downloads.
const START_LIMIT: Duration = Duration::from_secs(60);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum LaunchKind {
    Play,
    DiagnosticPlay,
    Record,
    Capture,
    Benchmark,
    PrepareShaders,
}

impl LaunchKind {
    /// The user plays, with saves, the screen kept awake and so on.
    pub fn gameplay(self) -> bool {
        matches!(
            self,
            Self::Play | Self::DiagnosticPlay | Self::Record | Self::Capture
        )
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub real_fps: Option<f64>,
    pub frame_ms: Option<f64>,
    pub generated_fps: Option<f64>,
    pub ram_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
    pub gtt_bytes: Option<u64>,
    #[serde(default)]
    pub ram_limit: Option<u64>,
    #[serde(default)]
    pub vram_total: Option<u64>,
    #[serde(default)]
    pub gtt_total: Option<u64>,
    #[serde(default)]
    pub pressure: Option<String>,
    #[serde(default)]
    pub host_available: Option<u64>,
    #[serde(default)]
    pub scope_anon_bytes: Option<u64>,
    #[serde(default)]
    pub scope_file_bytes: Option<u64>,
    #[serde(default)]
    pub host_swap_in_pages: Option<u64>,
    #[serde(default)]
    pub host_swap_out_pages: Option<u64>,
    #[serde(default)]
    pub host_psi_some: Option<f64>,
    #[serde(default)]
    pub host_psi_full: Option<f64>,
    #[serde(default)]
    pub frame_stats: telemetry::FrameStats,
    #[serde(default)]
    pub peaks: telemetry::Peaks,
    #[serde(default)]
    pub cpu_prep_ms: Option<f64>,
    #[serde(default)]
    pub runtime_memory: Option<telemetry::RuntimeMemory>,
    #[serde(default)]
    pub periodic_fps: bool,
    #[serde(default)]
    pub total_hitches: Option<u64>,
    #[serde(default)]
    pub sidecar: Option<telemetry::SidecarTotals>,
    /// Unknown fields written by a newer launcher are preserved on rewrite.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    phase: String,
    completed: u32,
    total: u32,
}

impl Progress {
    pub fn parts(&self) -> (&str, u64, u64) {
        (&self.phase, self.completed.into(), self.total.into())
    }

    /// Whether something is left to do. A total of 0 is not known yet.
    pub fn unfinished(&self) -> bool {
        self.total == 0 || self.completed < self.total
    }

    fn parse(line: &str) -> Option<Self> {
        let fields = line.strip_prefix("VI_PROGRESS ")?;
        let mut fields = fields.splitn(3, ' ');
        let completed = fields.next()?.parse().ok()?;
        let total = fields.next()?.parse().ok()?;
        let phase = fields.next()?.trim();
        if total > 1_000_000 || completed > total || phase.is_empty() || phase.len() > 80 {
            return None;
        }
        Some(Self {
            phase: phase.into(),
            completed,
            total,
        })
    }
}

/// Whether the game had network access, as the generated wrapper of an
/// installed runtime reports it with a `VI_NETWORK` line before it starts
/// the game. Runtimes that do not report it have none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkAccess {
    /// `blocked`, `allowed` (the Graphics page allows it) or `open` (blocking
    /// was asked for but not possible).
    pub state: String,
    /// Why the network stayed open: `setup`, `no-bubblewrap` or
    /// `no-namespace`.
    #[serde(default)]
    pub reason: Option<String>,
}

impl NetworkAccess {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.strip_prefix("VI_NETWORK ")?.split_whitespace();
        let state = fields.next()?;
        let reason = fields.next();
        if fields.next().is_some() {
            return None;
        }
        match (state, reason) {
            ("blocked" | "allowed", None)
            | ("open", Some("setup" | "no-bubblewrap" | "no-namespace")) => Some(Self {
                state: state.into(),
                reason: reason.map(Into::into),
            }),
            _ => None,
        }
    }
}

/// Why a wrapper did not start its runtime, in one sentence for the user: a
/// line `VI_FAILURE <sentence>`.
fn told_failure(line: &str) -> Option<String> {
    let told: String = line
        .strip_prefix("VI_FAILURE ")?
        .chars()
        .filter(|c| !c.is_control())
        .take(400)
        .collect();
    let told = told.trim();
    (!told.is_empty()).then(|| told.to_owned())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub runtime: String,
    pub runtime_id: String,
    pub revision: String,
    pub graphics_mode: String,
    pub kind: LaunchKind,
    pub started: u64,
    pub seconds: u64,
    pub outcome: String,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub explanation: Option<String>,
    pub metrics: Metrics,
    pub synthetic: bool,
    #[serde(default)]
    pub progress: Option<Progress>,
    #[serde(default)]
    pub network: Option<NetworkAccess>,
    #[serde(default)]
    pub pre_session_backup: bool,
    /// The launcher found this session running when it started again, after
    /// it had closed or crashed during the session (see `SessionRecord`).
    #[serde(default)]
    pub recovered: bool,
    #[serde(default)]
    pub has_trace: bool,
    #[serde(default)]
    pub has_log: bool,
    /// The performance power profile was held for this session.
    #[serde(default)]
    pub performance_profile: bool,
    /// What a session with mods loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<LoadedMods>,
    /// Unknown fields written by a newer launcher are preserved on rewrite.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// A game that was closed sooner says nothing about its runtime or its mods.
const WENT_WELL_SECONDS: u64 = 60;

impl Summary {
    /// The game ran for a while and nothing ended it but the user.
    pub fn went_well(&self) -> bool {
        self.kind.gameplay()
            && self.seconds >= WENT_WELL_SECONDS
            && matches!(self.outcome.as_str(), "Completed" | "Stopped")
    }

    /// umu-launcher downloads its runtime before it starts the game, as the
    /// generated wrapper of an installed runtime reports.
    pub fn waits_for_umu(&self) -> bool {
        self.network
            .as_ref()
            .is_some_and(|network| network.reason.as_deref() == Some("setup"))
    }
}

/// Current session-history document schema. Schema 1 is the historical bare
/// JSON array; schema 2 is a versioned object that can carry new fields.
pub const SESSIONS_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionedSessions {
    version: u32,
    sessions: Vec<Summary>,
    #[serde(flatten, default)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

pub struct SessionsDocument {
    pub version: u32,
    pub sessions: Vec<Summary>,
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// Reads either the historical array or the versioned document. Missing files
/// yield `None`; malformed or newer documents are errors and are never reset.
pub fn read_sessions(path: &Path) -> Result<Option<SessionsDocument>, String> {
    let value: serde_json::Value = match storage::json(path) {
        Ok(value) => value,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Cannot read {}: {error}. The file was not changed.",
                path.display()
            ));
        }
    };
    if value.is_array() {
        let sessions: Vec<Summary> = serde_json::from_value(value).map_err(|error| {
            format!(
                "Invalid {}: {error}. The file was not changed.",
                path.display()
            )
        })?;
        return Ok(Some(SessionsDocument {
            version: 1,
            sessions,
            extra: std::collections::BTreeMap::new(),
        }));
    }
    if value.is_object() {
        let document: VersionedSessions = serde_json::from_value(value).map_err(|error| {
            format!(
                "Invalid {}: {error}. The file was not changed.",
                path.display()
            )
        })?;
        if document.version == 0 {
            return Err(format!(
                "{} has no session-history version. The file was not changed.",
                path.display()
            ));
        }
        if document.version > SESSIONS_VERSION {
            return Err(format!(
                "{} uses session-history schema {}; this launcher supports up to {}. Update Pierhead. The file was not changed.",
                path.display(),
                document.version,
                SESSIONS_VERSION
            ));
        }
        return Ok(Some(SessionsDocument {
            version: document.version,
            sessions: document.sessions,
            extra: document.extra,
        }));
    }
    Err(format!(
        "{} is not a session-history document. The file was not changed.",
        path.display()
    ))
}

/// Writes the current versioned document, preserving unknown top-level fields
/// from the existing file when it is readable.
pub fn save_sessions(path: &Path, sessions: &[Summary]) -> io::Result<()> {
    let extra = match read_sessions(path) {
        Ok(Some(document)) => document.extra,
        Ok(None) => std::collections::BTreeMap::new(),
        Err(error) => return Err(io::Error::other(error)),
    };
    write_sessions_document(
        path,
        &SessionsDocument {
            version: SESSIONS_VERSION,
            sessions: sessions.to_vec(),
            extra,
        },
    )
}

pub fn write_sessions_document(path: &Path, document: &SessionsDocument) -> io::Result<()> {
    storage::write_json(
        path,
        &VersionedSessions {
            version: SESSIONS_VERSION,
            sessions: document.sessions.clone(),
            extra: document.extra.clone(),
        },
    )
}

#[derive(Default)]
struct Stream {
    logs: VecDeque<String>,
    /// Log lines without per-frame present timing, so runtime messages survive a long session.
    events: VecDeque<String>,
    presents: VecDeque<(u64, bool)>,
    window_us: u64,
    window_real: usize,
    real_frames: VecDeque<u64>,
    since_real: Option<u64>,
    generated_evidence: bool,
    progress: Option<Progress>,
    /// When the last preparation ended.
    prepared: Option<Instant>,
    network: Option<NetworkAccess>,
    failure: Option<String>,
    total_us: u64,
    total_frames: u64,
    total_generated: u64,
    last_present: Option<Instant>,
    report: Option<(Instant, telemetry::PerfReport)>,
    reported_fps_sum: f64,
    reported_fps_count: u64,
    time_origin: Option<Instant>,
    trace: telemetry::Trace,
    swap_in_window: Option<u64>,
    swap_out_window: Option<u64>,
    metrics: Metrics,
    parser: telemetry::Parser,
    pengvin: pengvin_log::Reader,
}

impl Stream {
    /// Whether the session still prepares something for the game.
    fn prepares(&self) -> bool {
        self.progress.as_ref().is_some_and(Progress::unfinished)
    }

    fn progress(&mut self, progress: Option<Progress>) {
        let before = self.prepares();
        self.progress = progress;
        if before && !self.prepares() {
            self.prepared = Some(Instant::now());
        }
    }

    fn push(&mut self, line: String) {
        if let Some(progress) = Progress::parse(&line) {
            self.progress(Some(progress));
        }
        if let Some(network) = NetworkAccess::parse(&line) {
            self.network = Some(network);
        }
        if let Some(failure) = told_failure(&line) {
            self.failure = Some(failure);
        }
        let origin = self.time_origin;
        let at_ms = || origin.map_or(0, |time| elapsed_ms(time.elapsed()));
        if self.parser == telemetry::Parser::Cnf {
            if let Some(report) = telemetry::perf_report(&line) {
                if let Some(fps) = report.real_fps
                    && report.draws.is_none_or(|draws| draws >= 500)
                {
                    self.reported_fps_sum += fps;
                    self.reported_fps_count += 1;
                }
                self.report = Some((Instant::now(), report));
            }
            if let Some(memory) = telemetry::runtime_memory(&line, at_ms()) {
                self.metrics.runtime_memory = Some(memory);
            }
        }
        if self.parser == telemetry::Parser::Pengvin {
            match self.pengvin.read(&line) {
                Some(pengvin_log::Said::Shaders { done, total }) => {
                    self.progress((done < total).then(|| Progress {
                        phase: "Preparing shaders".into(),
                        completed: done,
                        total,
                    }));
                }
                Some(pengvin_log::Said::FirstPicture) => self.progress(None),
                Some(pengvin_log::Said::Report(report)) => {
                    self.report = Some((Instant::now(), report));
                }
                None => {}
            }
        }
        let cnf_present = self.parser == telemetry::Parser::Cnf
            && line.contains("larp_bench::present")
            && line.contains("present_timing");
        let field = |key| telemetry::field(&line, key);
        let other_present = line.contains("present timing");
        let interval = (cnf_present || other_present)
            .then(|| field("interval_us"))
            .flatten()
            .and_then(|value| {
                value
                    .strip_prefix("Some(")
                    .and_then(|value| value.strip_suffix(')'))
                    .unwrap_or(value)
                    .parse::<u64>()
                    .ok()
            });
        let kind = if cnf_present {
            Some(true)
        } else {
            match interval.and_then(|_| field("kind")) {
                Some("\"real\"" | "real") => Some(true),
                Some("\"gen\"" | "gen") => Some(false),
                _ => None,
            }
        };
        let timing = cnf_present || other_present;
        if (cnf_present || (other_present && matches!(field("status"), Some("0" | "0x0"))))
            && let Some(interval) = interval.filter(|v| (100..=5_000_000).contains(v))
            && let Some(real) = kind
        {
            // The interval is between presents. "generated" in VIctory logs is
            // cumulative, so classify each present by its explicit kind.
            if let Some(time) = &mut self.since_real {
                *time += interval;
                if real {
                    self.real_frames.push_back(*time);
                    let total = self.metrics.total_hitches.get_or_insert(0);
                    if *time >= 50_000 {
                        *total += 1;
                        self.trace.record_hitch(at_ms(), *time);
                    }
                    if self.real_frames.len() > 2048 {
                        self.real_frames.pop_front();
                    }
                }
            }
            if real {
                self.since_real = Some(0);
            }
            self.generated_evidence |= !cnf_present || !real;
            self.presents.push_back((interval, real));
            self.window_us += interval;
            self.window_real += usize::from(real);
            self.total_us += interval;
            self.total_frames += u64::from(real);
            self.total_generated += u64::from(!real);
            self.last_present = Some(Instant::now());
            if self.presents.len() > 90
                && let Some((old_interval, old_real)) = self.presents.pop_front()
            {
                self.window_us -= old_interval;
                self.window_real -= usize::from(old_real);
            }
            if self.presents.len() >= 5 {
                let elapsed = self.window_us;
                let real = self.window_real;
                let generated = self.presents.len() - real;
                self.metrics.real_fps = Some(real as f64 * 1_000_000.0 / elapsed as f64);
                self.metrics.frame_ms = (real > 0).then(|| elapsed as f64 / real as f64 / 1000.0);
                self.metrics.generated_fps = self
                    .generated_evidence
                    .then(|| generated as f64 * 1_000_000.0 / elapsed as f64);
            }
        }
        if !timing {
            if self.events.len() == MAX_LOGS {
                self.events.pop_front();
            }
            self.events.push_back(line.clone());
        }
        if self.logs.len() == MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    fn session_metrics(&self) -> Metrics {
        let mut metrics = self.metrics.clone();
        metrics.frame_stats = telemetry::frame_stats(self.real_frames.iter().copied());
        if self.total_frames >= 5 {
            metrics.real_fps = Some(self.total_frames as f64 * 1_000_000.0 / self.total_us as f64);
            metrics.frame_ms = Some(self.total_us as f64 / self.total_frames as f64 / 1000.0);
            metrics.generated_fps = self
                .generated_evidence
                .then(|| self.total_generated as f64 * 1_000_000.0 / self.total_us as f64);
        } else if self.reported_fps_count != 0 {
            metrics.real_fps = Some(self.reported_fps_sum / self.reported_fps_count as f64);
            metrics.frame_ms = None;
            metrics.periodic_fps = true;
        } else if let Some((real, generated)) = self.pengvin.average() {
            metrics.real_fps = Some(real);
            metrics.frame_ms = Some(1000.0 / real);
            metrics.generated_fps = generated;
            metrics.periodic_fps = true;
        }
        if let Some(times) = self.pengvin.frame_times() {
            metrics.frame_stats = telemetry::frame_stats(times.into_iter());
        }
        metrics.cpu_prep_ms = self.report.and_then(|(_, report)| report.cpu_prep_ms);
        metrics
    }

    fn live_metrics(&self) -> Metrics {
        let mut metrics = self.metrics.clone();
        let report = self
            .report
            .filter(|(at, _)| at.elapsed() < self.parser.report_age());
        metrics.cpu_prep_ms = report.and_then(|(_, value)| value.cpu_prep_ms);
        if self
            .last_present
            .is_none_or(|last| last.elapsed() > Duration::from_secs(3))
        {
            metrics.real_fps = report.and_then(|(_, value)| value.real_fps);
            metrics.frame_ms = report.and_then(|(_, value)| value.frame_ms);
            metrics.periodic_fps = metrics.real_fps.is_some();
            metrics.generated_fps = report.and_then(|(_, value)| value.generated_fps);
        }
        metrics
    }

    fn record_sample(&mut self, at_ms: u64, metrics: &Metrics) {
        if self
            .trace
            .samples
            .back()
            .is_some_and(|sample| at_ms.saturating_sub(sample.at_ms) < telemetry::SAMPLE_PERIOD_MS)
        {
            return;
        }
        if metrics.ram_bytes.is_none()
            && metrics.real_fps.is_none()
            && metrics.cpu_prep_ms.is_none()
        {
            return;
        }
        self.trace.record_sample(telemetry::Sample {
            at_ms,
            real_fps: metrics.real_fps,
            generated_fps: metrics.generated_fps,
            frame_ms: metrics.frame_ms,
            cpu_prep_ms: metrics.cpu_prep_ms,
            ram_bytes: metrics.ram_bytes,
            scope_anon_bytes: metrics.scope_anon_bytes,
            scope_file_bytes: metrics.scope_file_bytes,
            vram_bytes: metrics.vram_bytes,
            gtt_bytes: metrics.gtt_bytes,
            host_available: metrics.host_available,
            host_psi_full: metrics.host_psi_full,
            host_psi_some: metrics.host_psi_some,
            swap_in_pages: self.swap_in_window.take(),
            swap_out_pages: self.swap_out_window.take(),
            runtime_memory: metrics.runtime_memory.clone(),
            ..telemetry::Sample::default()
        });
    }
}

fn elapsed_ms(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

fn clean_line(line: &[u8]) -> String {
    let line = String::from_utf8_lossy(line);
    let mut chars = line.chars().peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else if c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn read_output(
    pipe: impl Read + Send + 'static,
    stream: Arc<Mutex<Stream>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let truncated = line.len() == MAX_LINE as usize && line.last() != Some(&b'\n');
                    if truncated && reader.skip_until(b'\n').is_err() {
                        break;
                    }
                    if let Ok(mut stream) = stream.lock() {
                        stream.push(clean_line(&line));
                    }
                }
            }
        }
    })
}

pub fn runtime_dir() -> PathBuf {
    crate::platform::runtime_dir(crate::platform::current_uid())
}

/// Steam replaces the controllers it handles with one of its own. When it
/// started the launcher, it said here which ones a game must not read as well,
/// or every button would count twice.
fn steam_input(
    variable: impl Fn(&str) -> Option<String>,
) -> impl Iterator<Item = (&'static str, String)> {
    [
        "SDL_GAMECONTROLLER_IGNORE_DEVICES",
        "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT",
        "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD",
    ]
    .into_iter()
    .filter_map(move |name| Some((name, variable(name)?)))
    // Numbers of makers and products, like 0x28de/0x11ff.
    .filter(|(_, value)| {
        let allowed = |b: u8| b.is_ascii_hexdigit() || matches!(b, b'x' | b'X' | b'/' | b',');
        value.len() <= 16 * 1024 && value.bytes().all(allowed)
    })
}

fn wayland() -> Option<String> {
    let display = std::env::var("WAYLAND_DISPLAY").ok()?;
    (!display.is_empty()
        && !display.contains('/')
        && display != "."
        && display != ".."
        && storage::socket(&runtime_dir().join(&display)))
    .then_some(display)
}

fn systemctl(tools: &Tools) -> Result<Command, String> {
    let program = tools.require("systemctl", "Managing the runtime scope")?;
    let dir = runtime_dir();
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", tools.path_env())
        .env("XDG_RUNTIME_DIR", &dir)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", dir.display()),
        )
        .arg("--user")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// Descriptor-provided process names and the roots they may belong to. Only a
/// process whose working directory, executable or an absolute argument lies
/// below one of these roots can count as an active runtime, so an unrelated
/// program with a common name is never mistaken for the game.
#[derive(Clone, Debug, Default)]
pub struct ProcessRules {
    pub conflict: Vec<String>,
    pub game: Option<String>,
    pub roots: Vec<PathBuf>,
}

fn owned_by(process: &Path, args: &[&str], rules: &ProcessRules) -> bool {
    let within = |path: &Path| rules.roots.iter().any(|root| path.starts_with(root));
    if fs::read_link(process.join("cwd")).is_ok_and(|path| within(&path)) {
        return true;
    }
    if fs::read_link(process.join("exe")).is_ok_and(|path| within(&path)) {
        return true;
    }
    args.iter()
        .filter(|arg| arg.starts_with('/'))
        .any(|arg| within(Path::new(arg)))
}

fn external_process(rules: &ProcessRules) -> Option<&'static str> {
    if rules.conflict.is_empty() && rules.game.is_none() {
        return None;
    }
    let entries = fs::read_dir("/proc").ok()?;
    let uid = unsafe { libc::geteuid() };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
            || !entry.metadata().is_ok_and(|m| m.uid() == uid)
        {
            continue;
        }
        let process = entry.path();
        let command = fs::read(process.join("cmdline")).unwrap_or_default();
        let args: Vec<&str> = command
            .split(|b| *b == 0)
            .filter_map(|arg| std::str::from_utf8(arg).ok())
            .collect();
        if let Some(game) = &rules.game {
            let comm = fs::read_to_string(process.join("comm")).unwrap_or_default();
            if comm.trim() == game && owned_by(&process, &args, rules) {
                return Some("A game process is active");
            }
        }
        let conflict = args
            .iter()
            .filter_map(|arg| arg.rsplit(['/', '\\']).next())
            .any(|name| rules.conflict.iter().any(|declared| declared == name));
        if conflict && owned_by(&process, &args, rules) {
            return Some("A runtime or benchmark is active");
        }
    }
    None
}

pub fn external_conflict(mock: bool, rules: &ProcessRules) -> Option<&'static str> {
    if !mock && crate::coordination::acquire(&runtime_dir()).is_err() {
        return Some(
            "A guarded runtime operation is active. Close any terminal gameplay or benchmark command, or stop the other launcher, then retry.",
        );
    }
    if mock { None } else { external_process(rules) }
}

pub struct RuntimeLease {
    _shared: crate::coordination::Lease,
    legacy: Vec<(Family, storage::Lock)>,
}

pub fn idle_locks(app: &Path, mock: bool, rules: &ProcessRules) -> Result<RuntimeLease, String> {
    // Synthetic sessions and every test use a namespace under their own data
    // directory, never the invoking user's session or launcher locks.
    let isolated = mock || cfg!(test);
    let lock_root = if isolated {
        app.to_path_buf()
    } else {
        runtime_dir()
    };
    let shared = if isolated {
        crate::coordination::acquire_with(&lock_root, None)
    } else {
        crate::coordination::acquire(&lock_root)
    }
    .map_err(|error| format!("Runtime coordination lock unavailable: {error}"))?;
    let mut legacy = vec![];
    if !mock {
        for family in [Family::Cnf, Family::Victory] {
            let lock = storage::lock(&lock_root.join(family.lock().unwrap())).map_err(|error| {
                format!(
                    "A runtime lock is busy or unavailable: {error}. Close any terminal gameplay or benchmark command, or stop the other launcher, then retry."
                )
            })?;
            legacy.push((family, lock));
        }
        if let Some(error) = external_process(rules) {
            return Err(error.into());
        }
    }
    Ok(RuntimeLease {
        _shared: shared,
        legacy,
    })
}

fn cgroup_of(process: &str) -> Option<String> {
    let content = fs::read_to_string(format!("/proc/{process}/cgroup")).ok()?;
    content
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .map(str::to_owned)
}

fn child_scope(pid: u32) -> Option<(String, PathBuf)> {
    let cgroup = cgroup_of(&pid.to_string())?;
    if cgroup_of("self")? == cgroup {
        return None;
    }
    let unit = cgroup.rsplit('/').next()?;
    if !scope_unit(unit) {
        return None;
    }
    let path = Path::new("/sys/fs/cgroup").join(&cgroup);
    let members = fs::read_to_string(path.join("cgroup.procs")).ok()?;
    if !members.lines().any(|line| line.parse::<u32>() == Ok(pid)) {
        return None;
    }
    Some((unit.into(), path))
}

/// A transient systemd scope a wrapper started its game in: `systemd-run
/// --scope` names one `run-<id>.scope`, and a wrapper may name its own with
/// `--unit` (the CNF launchers use `cnf-<id>-<time>-<pid>.scope`, which lets
/// their next start tell a stop on request from a crash). The name is only a
/// sanity check: ownership comes from the cgroup holding the session leader
/// or its direct child ([`owned_scope`]).
fn scope_unit(unit: &str) -> bool {
    unit.strip_suffix(".scope").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 200
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    })
}

fn scope_populated(path: &Path) -> bool {
    fs::read_to_string(path.join("cgroup.events"))
        .is_ok_and(|events| events.lines().any(|line| line == "populated 1"))
}

fn owned_scope(leader: u32) -> Option<(String, PathBuf)> {
    if let Some(scope) = child_scope(leader) {
        return Some(scope);
    }
    let children = PathBuf::from(format!("/proc/{leader}/task/{leader}/children"));
    let direct = fs::read_to_string(&children).ok()?;
    for child in direct
        .split_whitespace()
        .filter_map(|pid| pid.parse::<u32>().ok())
    {
        if unsafe { libc::getpgid(child as i32) } != leader as i32 {
            continue;
        }
        let Some(scope) = child_scope(child) else {
            continue;
        };
        let still_owned = fs::read_to_string(&children).is_ok_and(|list| {
            list.split_whitespace()
                .any(|pid| pid.parse::<u32>() == Ok(child))
        });
        if still_owned {
            return Some(scope);
        }
    }
    None
}

#[derive(Default)]
struct CnfWatchdog {
    last_sample: Option<Instant>,
    critical_streak: u8,
}

impl CnfWatchdog {
    fn sample(&mut self, now: Instant, metrics: &Metrics) -> Option<&'static str> {
        if self
            .last_sample
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(5))
        {
            return None;
        }
        self.last_sample = Some(now);
        let reason = if metrics.host_available.is_some_and(|n| n < 2048 * MIB) {
            Some("Host available RAM is below 2 GiB.")
        } else if metrics.gtt_bytes.is_some_and(|n| n > 7680 * MIB) {
            Some("Device-wide GTT usage is above 7.5 GiB.")
        } else {
            None
        };
        self.critical_streak = if reason.is_some() {
            self.critical_streak.saturating_add(1)
        } else {
            0
        };
        reason.filter(|_| self.critical_streak >= 2)
    }
}

const MIB: u64 = 1024 * 1024;

/// Headroom below the scope's own memory limit at which the watchdog warns.
/// The CNF larp wrappers set `MemoryMax=22G` and were tuned to warn at
/// 19 GiB; a runtime with another limit (PengVIn's launcher sets 26G) keeps
/// the same headroom instead of the larp-specific figure.
const SCOPE_HEADROOM: u64 = 3 * 1024 * MIB;
/// Used when the scope has no memory limit of its own.
const SCOPE_WARNING_WITHOUT_LIMIT: u64 = 19 * 1024 * MIB;

fn scope_warning_threshold(limit: Option<u64>) -> u64 {
    // cgroup v2 reports "max" for no limit, which does not parse.
    limit
        .filter(|limit| *limit > SCOPE_HEADROOM * 2)
        .map_or(SCOPE_WARNING_WITHOUT_LIMIT, |limit| limit - SCOPE_HEADROOM)
}

fn cnf_memory_warning(metrics: &Metrics) -> Option<String> {
    let scope_threshold = scope_warning_threshold(metrics.ram_limit);
    let warning = if metrics.host_available.is_some_and(|n| n < 4096 * MIB) {
        "Host available RAM is below 4 GiB".to_owned()
    } else if metrics.gtt_bytes.is_some_and(|n| n > 5120 * MIB) {
        "Device-wide GTT usage is above 5 GiB".to_owned()
    } else if metrics.ram_bytes.is_some_and(|n| n > scope_threshold) {
        format!(
            "Runtime scope memory is above {} GiB",
            scope_threshold / (1024 * MIB)
        )
    } else {
        return None;
    };
    Some(warning)
}

const STOP_GRACE: Duration = Duration::from_secs(8);
/// Time a process group may drain after its leader exits before the launcher
/// starts terminating the remaining descendants.
const DESCENDANT_GRACE: Duration = Duration::from_secs(3);

fn group_populated(pid: u32) -> bool {
    unsafe { libc::kill(-(pid as i32), 0) == 0 }
}

fn signal_group(pid: u32, signal: i32) -> io::Result<()> {
    if unsafe { libc::kill(-(pid as i32), signal) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(())
    } else {
        Err(error)
    }
}

fn term_owned_game(pid: u32, scope: &Path) -> bool {
    let descriptor = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if descriptor < 0 {
        return false;
    }
    let handle = unsafe { OwnedFd::from_raw_fd(descriptor as i32) };
    let Some(cgroup) = cgroup_of(&pid.to_string()) else {
        return false;
    };
    if scope != Path::new("/sys/fs/cgroup").join(cgroup) {
        return false;
    }
    // A pidfd cannot be redirected if the numeric process ID is reused.
    unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            handle.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        ) == 0
    }
}

fn term_scope(tools: &Tools, unit: &str) -> io::Result<()> {
    let status = systemctl(tools)
        .map_err(io::Error::other)?
        .args([
            "--no-block",
            "kill",
            "--kill-whom=all",
            "--signal=SIGTERM",
            unit,
        ])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("systemd rejected graceful termination"))
    }
}

fn counter(counters: &str, key: &str) -> Option<u64> {
    counters
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(name, value)| (name == key).then(|| value.trim().parse().ok()).flatten())
}

fn event_count(events: &str, key: &str) -> u64 {
    counter(events, key).unwrap_or_default()
}

fn memory_pressure(metrics: &Metrics, psi: &str) -> Option<String> {
    let near_limit = |used: Option<u64>, limit: Option<u64>| {
        used.zip(limit)
            .is_some_and(|(used, limit)| limit > 0 && used as f64 / limit as f64 >= 0.9)
    };
    let stalled = psi
        .lines()
        .find(|line| line.starts_with("full "))
        .and_then(|line| {
            line.split_whitespace()
                .find_map(|field| field.strip_prefix("avg10="))
        })
        .and_then(|value| value.parse::<f64>().ok())
        .is_some_and(|average| average >= 1.0);
    if metrics
        .host_available
        .is_some_and(|available| available < 4 * 1024 * 1024 * 1024)
    {
        Some("Host available RAM is below 4 GiB".into())
    } else if stalled || near_limit(metrics.ram_bytes, metrics.ram_limit) {
        Some("Runtime memory pressure is high".into())
    } else if near_limit(metrics.vram_bytes, metrics.vram_total) {
        Some("GPU memory is nearing its device limit".into())
    } else if near_limit(metrics.gtt_bytes, metrics.gtt_total) {
        Some("GPU shared memory is nearing its device limit".into())
    } else {
        None
    }
}

fn failure_reason(oom: bool, code: Option<i32>, signal: Option<i32>, logs: &[String]) -> String {
    if oom {
        return "The operating system killed a process in the session after it ran out of memory."
            .into();
    }
    let has = |needle: &str| {
        logs.iter()
            .any(|line| line.to_ascii_lowercase().contains(needle))
    };
    if has("device_removed") || has("device_lost") || has("device_hung") {
        "The runtime reported that the graphics device was lost or stopped responding.".into()
    } else if has("hash mismatch") || has("checksum failed") {
        "The audited wrapper rejected a runtime or SDK file that failed its checksum.".into()
    } else if has("already active") {
        "The audited wrapper found another session holding its runtime lock.".into()
    } else if signal == Some(libc::SIGSEGV) || code == Some(139) || has("access violation") {
        "The runtime reported an invalid memory access.".into()
    } else if let Some(code) = code {
        format!(
            "The wrapper exited with code {code}. See the session log for the last runtime messages."
        )
    } else {
        format!(
            "The session was interrupted by signal {}.",
            signal.unwrap_or_default()
        )
    }
}

fn stop_scope(tools: &Tools, unit: &str, force: bool) -> io::Result<()> {
    if force {
        let status = systemctl(tools)
            .map_err(io::Error::other)?
            .args([
                "--no-block",
                "kill",
                "--kill-whom=all",
                "--signal=SIGKILL",
                unit,
            ])
            .status()?;
        if status.success() {
            return Ok(());
        }
    }
    let status = systemctl(tools)
        .map_err(io::Error::other)?
        .args(["--no-block", "stop", unit])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("systemd rejected the stop request"))
    }
}

fn memory_used(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The variable through which a wrapper learns which installation to start.
pub const INSTALLATION_ROOT_ENV: &str = "VI_INSTALLATION_ROOT";

/// How a launch established which installation its wrapper starts.
#[derive(Debug, PartialEq, Eq)]
pub enum RootContract {
    /// The descriptor declares it, and the selected installation matches.
    Declared,
    /// A user or legacy descriptor declares nothing. Only the configuration
    /// check in [`wrapper_reaches`] applies.
    Undeclared,
}

/// Checks the selected installation against the descriptor's declared
/// [`LaunchRoot`](crate::adapters::LaunchRoot) before any wrapper runs.
///
/// A wrapper runs as a copy in the launcher's data folder, so it can start
/// only the installation it names or the one in [`INSTALLATION_ROOT_ENV`].
/// For a reviewed runtime the declaration is reviewed with the pinned wrapper
/// digest, so this comparison of folders is the guarantee that the launcher
/// starts the installation whose executable and saves it verified. A
/// reviewed runtime that declares nothing does not launch.
pub fn launch_root_contract(
    declared: Option<&crate::adapters::LaunchRoot>,
    reviewed: bool,
    root: &Path,
    home: &Path,
) -> Result<RootContract, String> {
    use crate::adapters::LaunchRoot;
    match declared {
        Some(LaunchRoot::Environment) => Ok(RootContract::Declared),
        Some(LaunchRoot::Home(relative)) => {
            let fixed = home.join(relative);
            let same = |a: &Path, b: &Path| match (fs::canonicalize(a), fs::canonicalize(b)) {
                (Ok(a), Ok(b)) => a == b,
                _ => a == b,
            };
            if same(&fixed, root) {
                Ok(RootContract::Declared)
            } else {
                Err(format!(
                    "This runtime's reviewed wrapper always starts the installation in {}, not the selected one ({}), so it would start a copy Pierhead did not verify. Select the installation in {}, or import this folder with a descriptor whose wrapper reads ${INSTALLATION_ROOT_ENV}.",
                    fixed.display(),
                    root.display(),
                    fixed.display()
                ))
            }
        }
        None if reviewed => Err(crate::adapters::UNVERIFIED_LAUNCH_ROOT.into()),
        None => Ok(RootContract::Undeclared),
    }
}

/// A configuration check for user and legacy runtimes that declare no
/// launch root: whether a wrapper's text mentions the installation at
/// `root`, either through [`INSTALLATION_ROOT_ENV`] or by spelling out its
/// path.
///
/// This catches the common mistake of a wrapper written for another folder.
/// It is not a security boundary: text matching cannot prove what a shell
/// script does, and the user accepted the wrapper digest themselves. The
/// guarantee for reviewed runtimes is [`launch_root_contract`].
pub fn wrapper_reaches(code: &[u8], root: &Path, home: &Path) -> bool {
    let text = String::from_utf8_lossy(code);
    if text.contains(INSTALLATION_ROOT_ENV) {
        return true;
    }
    let mut spellings = Vec::new();
    let mut add = |root: &Path, home: &Path| {
        let literal = root.to_string_lossy();
        let literal = literal.trim_end_matches('/');
        if root.is_absolute() && !literal.is_empty() {
            spellings.push(literal.to_string());
        }
        if let Ok(relative) = root.strip_prefix(home) {
            let relative = relative.to_string_lossy();
            for base in ["$HOME", "${HOME}", "~"] {
                spellings.push(if relative.is_empty() {
                    base.to_string()
                } else {
                    format!("{base}/{relative}")
                });
            }
        }
    };
    add(root, home);
    if let (Ok(root), Ok(home)) = (fs::canonicalize(root), fs::canonicalize(home)) {
        add(&root, &home);
    }
    spellings.iter().any(|spelling| names_path(&text, spelling))
}

/// Whether `text` contains `path` as a whole path, not as part of a longer
/// name such as `Games-old` or `runtime2`.
fn names_path(text: &str, path: &str) -> bool {
    text.match_indices(path).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + path.len()..].chars().next();
        let starts = before
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '~' | '/')));
        let ends = after.is_none_or(|c| {
            c == '/' || c.is_whitespace() || matches!(c, '"' | '\'' | ';' | ')' | ':' | '`' | '}')
        });
        starts && ends
    })
}

/// Decides the host game-directory argument for a launch.
///
/// Returns `None` when the configured directory equals the runtime root (the
/// wrapper default applies and no argument is added), `Some(path)` when the
/// wrapper declares a positional host contract, or an error when an external
/// directory is configured but the runtime/launch kind cannot accept one.
pub fn game_directory_argument<'a>(
    adapter: &Adapter,
    kind: LaunchKind,
    runtime_root: &'a Path,
    game_directory: &'a Path,
) -> Result<Option<PathBuf>, String> {
    if game_directory == runtime_root {
        return Ok(None);
    }
    let positional = matches!(
        kind,
        LaunchKind::Play | LaunchKind::DiagnosticPlay | LaunchKind::Record
    );
    match (&adapter.game_dir_arg, positional) {
        (Some(contract), true) => {
            let mut path = game_directory.to_path_buf();
            if let Some(subpath) = &contract.subpath {
                path = path.join(subpath);
            }
            if fs::symlink_metadata(&path).is_err() {
                return Err(format!(
                    "The configured game directory does not exist: {}",
                    path.display()
                ));
            }
            Ok(Some(path))
        }
        _ => Err(format!(
            "This runtime does not support an external game directory. It expects game files under its own folder layout ({}).",
            runtime_root.display()
        )),
    }
}

fn apply_launch_settings(
    command: &mut Command,
    adapter: &Adapter,
    settings: &Settings,
    mode: &crate::adapters::Mode,
    kind: LaunchKind,
) -> Result<(), String> {
    let recording = adapter
        .recording
        .as_ref()
        .filter(|_| kind == LaunchKind::Record);
    let profile = crate::runtime_profile::LaunchProfile::from_id(&adapter.launch_profile)?;
    // The user's variables come first: what the launcher and the descriptor
    // set below always wins.
    command.envs(&settings.env);
    command.envs(&adapter.fixed_env);
    profile.session_env(&mut *command, adapter);
    if let Some(task) = adapter.task(kind) {
        command.args(&task.args);
        return Ok(());
    }
    if !recording.is_some_and(|rec| rec.victory_recorder) {
        command.arg(&mode.id);
    }
    for option in &adapter.options {
        let unforwarded = recording.is_some_and(|rec| rec.unsupported_options.contains(&option.id));
        if option.applies_to(mode) && !unforwarded {
            command.env(
                &option.env,
                settings.options.get(&option.id).unwrap_or(&option.default),
            );
        }
    }
    profile.diagnostic_env(&mut *command, adapter, kind);
    Ok(())
}

fn spawn_session(mut command: Command) -> io::Result<(Child, mpsc::Sender<()>)> {
    let (result, child) = mpsc::sync_channel(0);
    let (owner, lifetime) = mpsc::channel();
    thread::Builder::new()
        .name("vi-session-parent".into())
        .spawn(move || {
            let process = command.spawn();
            let started = process.is_ok();
            match result.send(process) {
                Ok(()) if started => {
                    // Linux ties Bubblewrap's parent-death signal to the thread that
                    // spawned it. Keep that thread alive through scope and log cleanup.
                    let _ = lifetime.recv();
                }
                Err(mpsc::SendError(Ok(mut abandoned))) => {
                    let _ = abandoned.kill();
                    let _ = abandoned.wait();
                }
                _ => {}
            }
        })?;
    let child = child
        .recv()
        .map_err(|_| io::Error::other("Session parent ended before reporting startup"))??;
    Ok((child, owner))
}

/// Host context resolved once by the engine and shared by a launch.
#[derive(Clone, Copy)]
pub struct LaunchContext<'a> {
    pub runtime_root: &'a Path,
    pub game_directory: &'a Path,
    pub home: &'a Path,
    pub app: &'a Path,
    pub tools: &'a Tools,
    pub gpu: Option<&'a GpuDevice>,
    pub capabilities: &'a HostCapabilities,
    pub execution: ExecutionMode,
    /// Remembered integrity acceptance for this runtime installation.
    pub acceptance: crate::registry::Acceptance<'a>,
    /// Whether the launcher memory watchdog is enabled for this session.
    pub watchdog: bool,
    /// Descriptor-provided process names and the roots they may belong to.
    pub processes: &'a ProcessRules,
    /// The Proton to use, when its own script should not choose.
    pub proton: Option<&'a Path>,
    /// A modded session that passed `ModLaunch::authorize`. `None` is vanilla.
    /// Can be cancelled until the wrapper starts, and tells Play how far it is.
    pub start: &'a Start,
    pub modded: Option<&'a crate::mod_contract::AuthorizedModLaunch>,
}

/// Creates the launcher-owned state directories of a modded session and
/// refuses any that is not a real directory below the authorized state root.
fn prepare_modded_state(modded: &crate::mod_contract::AuthorizedModLaunch) -> Result<(), String> {
    let real_dir =
        |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir());
    fs::create_dir_all(&modded.state_root)
        .map_err(|error| format!("Cannot create the modded state folder: {error}"))?;
    if !real_dir(&modded.state_root) {
        return Err("The modded state folder is not a directory".into());
    }
    for binding in &modded.bindings {
        if binding.source.parent() != Some(modded.state_root.as_path()) {
            return Err("A modded state folder is outside its state root".into());
        }
        match fs::create_dir(&binding.source) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Cannot create modded state: {error}")),
        }
        if !real_dir(&binding.source) {
            return Err("A modded state folder is not a directory".into());
        }
    }
    Ok(())
}

/// File in the launcher data folder that names the running session, so a
/// launcher that closed or crashed during it finds it again on start.
pub const ACTIVE_SESSION: &str = "active-session.json";
pub const RECORD_VERSION: u32 = 1;

/// What the launcher keeps about a running session: enough to recognise its
/// processes after a restart and to stop them, nothing that starts code.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub version: u32,
    /// The kernel boot the session ran in; a record from another boot is stale.
    pub boot_id: String,
    /// The wrapper process, which leads the session's process group.
    pub leader: u32,
    /// The leader's start time in clock ticks since boot (`/proc/<pid>/stat`
    /// field 22), so a reused process ID is never taken for the session.
    pub leader_start: u64,
    #[serde(default)]
    pub scope: Option<RecordedScope>,
    pub stop_grace_ms: u64,
    pub summary: Summary,
    /// Missing in records of launchers before 0.12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saves: Option<Saves>,
}

/// Where a session keeps its saves, and the profile their backups belong to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saves {
    pub profile: String,
    pub root: PathBuf,
    /// The folder below `root`; no part of it may be a link.
    pub relative: PathBuf,
}

impl Saves {
    /// Backs them up, unless the last automatic backup has the same content.
    pub fn back_up(&self, app: &Path, reason: &str) -> io::Result<()> {
        let folder = storage::checked_dir(&self.root, &self.relative)?;
        storage::ensure_session_backup(app, &folder, &self.profile, reason)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedScope {
    pub unit: String,
    pub cgroup: PathBuf,
}

fn boot_id() -> Option<String> {
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let id = id.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

/// Start time (field 22) and process group (field 5) of a process that is
/// still running, from `/proc/<pid>/stat`. A zombie counts as gone.
fn process_stat(pid: u32) -> Option<(u64, i32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may contain spaces and parentheses; fields follow
    // the last closing parenthesis.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    // fields[0] is field 3 (state), so field N is fields[N - 3].
    if matches!(fields.first(), Some(&"Z" | &"X")) {
        return None;
    }
    let group = fields.get(2)?.parse().ok()?;
    let start = fields.get(19)?.parse().ok()?;
    Some((start, group))
}

/// True while a process of ours that started no earlier than the session's
/// leader is still in its process group. A process group ID can be reused
/// once every member has exited, so the start time is checked too.
fn adopted_group_alive(leader: u32, leader_start: u64) -> bool {
    let uid = unsafe { libc::geteuid() };
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            return false;
        };
        entry.metadata().is_ok_and(|meta| meta.uid() == uid)
            && process_stat(pid)
                .is_some_and(|(start, group)| group == leader as i32 && start >= leader_start)
    })
}

/// True while a process of ours called `name`, no older than the session's
/// leader, runs. Tells only what to show: nothing is signaled.
fn named_since(name: &str, leader: u32) -> bool {
    let uid = unsafe { libc::geteuid() };
    let Some((since, _)) = process_stat(leader) else {
        return false;
    };
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|pid| pid.parse::<u32>().ok());
        pid.is_some_and(|pid| {
            fs::read_to_string(entry.path().join("comm")).is_ok_and(|comm| comm.trim() == name)
                && entry.metadata().is_ok_and(|meta| meta.uid() == uid)
                && process_stat(pid).is_some_and(|(start, _)| start >= since)
        })
    })
}

/// What the kernel calls a process started from `binary`, also under Wine.
fn process_name(binary: &str) -> String {
    let name = binary.rsplit('/').next().unwrap_or(binary);
    let mut end = name.len().min(15);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].into()
}

/// A scope from a record is used only when it still looks like one the
/// launcher would have discovered itself: a transient scope (see
/// `scope_unit`) of this user in the unified cgroup hierarchy that still has
/// processes.
fn recorded_scope(scope: &RecordedScope) -> Option<(String, PathBuf)> {
    let root = Path::new("/sys/fs/cgroup");
    let relative = scope.cgroup.strip_prefix(root).ok()?;
    let valid_unit = scope_unit(&scope.unit);
    let named = relative.file_name().and_then(|name| name.to_str()) == Some(scope.unit.as_str());
    let plain = relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    let owned = fs::symlink_metadata(&scope.cgroup)
        .is_ok_and(|meta| meta.is_dir() && meta.uid() == unsafe { libc::geteuid() });
    (valid_unit && named && plain && owned && scope_populated(&scope.cgroup))
        .then(|| (scope.unit.clone(), scope.cgroup.clone()))
}

/// The process that leads a session: the wrapper the launcher started, or,
/// after a restart, the one a `SessionRecord` names.
enum Leader {
    Child(Child),
    Adopted { pid: u32, start: u64 },
}

/// How a leader ended. An adopted leader is not the launcher's child, so its
/// exit status is unknown.
struct Exit {
    known: bool,
    success: bool,
    code: Option<i32>,
    signal: Option<i32>,
}

impl Leader {
    fn id(&self) -> u32 {
        match self {
            Self::Child(child) => child.id(),
            Self::Adopted { pid, .. } => *pid,
        }
    }

    fn adopted(&self) -> bool {
        matches!(self, Self::Adopted { .. })
    }

    /// For an adopted leader, the session has ended once neither the leader
    /// nor any later process of its group runs.
    fn try_wait(&mut self) -> io::Result<Option<Exit>> {
        match self {
            Self::Child(child) => Ok(child.try_wait()?.map(|status| Exit {
                known: true,
                success: status.success(),
                code: status.code(),
                signal: status.signal(),
            })),
            Self::Adopted { pid, start } => {
                let leader = process_stat(*pid).is_some_and(|(now, _)| now == *start);
                Ok(
                    (!leader && !adopted_group_alive(*pid, *start)).then_some(Exit {
                        known: false,
                        success: false,
                        code: None,
                        signal: None,
                    }),
                )
            }
        }
    }

    /// Signals the session's process group. For an adopted leader the group
    /// is signalled only while it is verifiably still the session's.
    fn signal_group(&self, signal: i32) -> io::Result<()> {
        match self {
            Self::Child(child) => signal_group(child.id(), signal),
            Self::Adopted { pid, start } => {
                let leader = process_stat(*pid).is_some_and(|(now, _)| now == *start);
                if leader || adopted_group_alive(*pid, *start) {
                    signal_group(*pid, signal)
                } else {
                    Ok(())
                }
            }
        }
    }
}

pub struct Active {
    leader: Leader,
    /// The scope unit last written to the session record.
    recorded_scope: Option<String>,
    _session_parent: mpsc::Sender<()>,
    readers: Vec<thread::JoinHandle<()>>,
    stream: Arc<Mutex<Stream>>,
    pub summary: Summary,
    started: Instant,
    stopping: Option<Instant>,
    exited: Option<Instant>,
    scope_stop_sent: bool,
    scope_term_sent: bool,
    group_term_sent: bool,
    group_kill_sent: bool,
    watchdog: Option<CnfWatchdog>,
    stop_grace: Duration,
    descendant_grace: Duration,
    oom_seen: bool,
    sampled_at: Option<Instant>,
    host_swap_sample: Option<(u64, u64)>,
    scope: Option<(String, PathBuf)>,
    tools: Tools,
    gpu: Option<GpuDevice>,
    /// Descriptor-provided game process name, when the runtime declares one.
    game_process: Option<String>,
    /// What the game's process is probably called otherwise.
    executable: String,
    playing: bool,
    /// Descriptor-provided capture output directory.
    capture_output: Option<String>,
    /// The saves of a gameplay session.
    pub saves: Option<Saves>,
    _wrapper: Option<tempfile::NamedTempFile>,
    _locks: RuntimeLease,
}

impl Active {
    pub fn spawn(
        adapter: &Adapter,
        settings: &Settings,
        kind: LaunchKind,
        context: LaunchContext<'_>,
    ) -> Result<Self, String> {
        let LaunchContext {
            runtime_root,
            game_directory,
            home,
            app,
            tools,
            gpu,
            capabilities,
            execution,
            acceptance,
            watchdog: watchdog_enabled,
            processes,
            proton,
            start,
            modded,
        } = context;
        let mode = adapter.validate(settings)?;
        start.phase("Checking the runtime")?;
        if modded.is_some() {
            if !matches!(kind, LaunchKind::Play | LaunchKind::DiagnosticPlay) {
                return Err("Only Play and Diagnostic Play can start a modded session".into());
            }
            if adapter.family == Family::Mock {
                return Err("The synthetic runtime has no modded session".into());
            }
        }
        if kind == LaunchKind::DiagnosticPlay && !adapter.detailed_timing {
            return Err("This runtime does not support diagnostic gameplay".into());
        }
        let mock = adapter.family == Family::Mock;
        let mut wrapper = None;
        let mut locks = idle_locks(app, mock, processes)?;
        let started = storage::now();
        let session_id = format!(
            "{started}-{}",
            tempfile::Builder::new()
                .prefix("session-")
                .tempfile_in(app)
                .map_err(|e| e.to_string())?
                .path()
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("session")
        );
        let mut command = if mock {
            if !matches!(
                kind,
                LaunchKind::Play | LaunchKind::Benchmark | LaunchKind::PrepareShaders
            ) {
                return Err("This operation is unavailable on the synthetic runtime".into());
            }
            let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            if matches!(kind, LaunchKind::Benchmark | LaunchKind::PrepareShaders) {
                command
                    .arg("--mock-task")
                    .arg(if kind == LaunchKind::Benchmark {
                        "benchmark"
                    } else {
                        "shaders"
                    });
            } else {
                command
                    .arg("--mock-worker")
                    .arg(if mode.frame_generation == "Off" {
                        "0"
                    } else {
                        "1"
                    });
            }
            command
        } else {
            if let Some(error) = adapter.view(runtime_root, &acceptance).launch_issue {
                return Err(error);
            }
            // Required capabilities come from the runtime manifest and the
            // requested execution mode. Optional missing features never block.
            crate::execution::plan(execution, &adapter.requires, capabilities)?;
            let missing = crate::preflight::lacking_game_files(adapter, game_directory);
            if !missing.is_empty() {
                return Err(format!(
                    "The game directory is incomplete. Missing: {}. Choose the folder that contains your game in Settings.",
                    missing.join(", ")
                ));
            }
            let mut command = Command::new(tools.require("bash", "Launching a runtime wrapper")?);
            let mut victory_record = false;
            let task = adapter.task(kind);
            let (script, hash) = match kind {
                LaunchKind::Record => {
                    let rec = adapter
                        .recording
                        .as_ref()
                        .ok_or("Input recording is unavailable for this runtime")?;
                    if !rec.modes.contains(&mode.id)
                        || adapter.options.iter().any(|o| {
                            o.applies_to(mode)
                                && rec.unsupported_options.contains(&o.id)
                                && settings
                                    .options
                                    .get(&o.id)
                                    .is_some_and(|value| value != &o.default)
                        })
                    {
                        return Err(
                            "Recording wrapper does not support this graphics configuration".into(),
                        );
                    }
                    if !rec.available(runtime_root) {
                        return Err(
                            "A reviewed recording wrapper, executable or dependency is missing or changed"
                                .into(),
                        );
                    }
                    let profile = storage::checked_dir(runtime_root, Path::new(&adapter.save_path))
                        .map_err(|_| "Recording requires an initialized save profile")?;
                    storage::inventory(&profile)
                        .map_err(|error| format!("Recording save snapshot is unsafe: {error}"))?;
                    victory_record = rec.victory_recorder;

                    (&rec.wrapper, &rec.hash)
                }
                LaunchKind::Capture => {
                    let driver = adapter
                        .capture_driver
                        .as_deref()
                        .ok_or("This runtime does not declare an audited GPU capture driver")?;
                    if !adapter.capture || !runtime_root.join(driver).is_dir() {
                        return Err("The audited GPU capture driver is unavailable".into());
                    }
                    (&adapter.wrapper, &adapter.wrapper_hash)
                }
                LaunchKind::Play | LaunchKind::DiagnosticPlay => match modded {
                    Some(modded) if !modded.declared => (&modded.wrapper, &modded.wrapper_hash),
                    _ => (&adapter.wrapper, &adapter.wrapper_hash),
                },
                LaunchKind::Benchmark | LaunchKind::PrepareShaders => {
                    let task = task.ok_or("This runtime has no audited task entry point")?;
                    (&task.wrapper, &task.hash)
                }
            };
            // Reviewed modded wrappers read the installation from the
            // environment (RUNTIME-MOD-CONTRACT section 7); everything else,
            // including a runtime that loads mods itself, follows the
            // runtime's declared launch root.
            let reviewed_modded = modded.is_some_and(|modded| !modded.declared);
            let contract = if reviewed_modded {
                RootContract::Declared
            } else {
                launch_root_contract(
                    adapter.launch_root.as_ref(),
                    !acceptance.allow_wrapper_change,
                    runtime_root,
                    home,
                )?
            };
            // The main launch wrapper may be user-accepted for custom runtimes,
            // and a runtime that declares its own mod loading runs it for
            // modded Play too; recording, task and reviewed modded wrappers
            // always require their reviewed hash.
            let code = if !reviewed_modded
                && matches!(
                    kind,
                    LaunchKind::Play | LaunchKind::DiagnosticPlay | LaunchKind::Capture
                ) {
                adapter.wrapper_bytes(runtime_root, &acceptance)?
            } else {
                reviewed_script(&runtime_root.join(script), hash)?
            };
            if contract == RootContract::Undeclared && !wrapper_reaches(&code, runtime_root, home) {
                return Err(format!(
                    "The wrapper for this installation ({}) names a different folder, so it would start another copy than the one Pierhead verified. Select the installation it was written for, use a wrapper that reads ${INSTALLATION_ROOT_ENV}, or declare launchRoot in the descriptor.",
                    runtime_root.display()
                ));
            }
            let mut file = tempfile::Builder::new()
                .prefix("audited-")
                .tempfile_in(app)
                .map_err(|e| e.to_string())?;
            file.write_all(&code).map_err(|e| e.to_string())?;
            command.arg(file.path());
            wrapper = Some(file);

            if kind == LaunchKind::Record {
                command.arg(&session_id);
            }
            let dir = runtime_dir();
            command
                .env_clear()
                .env("PATH", tools.path_env())
                .env("LC_ALL", "C.UTF-8")
                .env("HOME", home)
                .env("XDG_RUNTIME_DIR", &dir)
                .env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    format!("unix:path={}/bus", dir.display()),
                );
            if let Some(display) = wayland() {
                command.env("WAYLAND_DISPLAY", display);
            }
            if let Some(display) = std::env::var_os("DISPLAY") {
                command.env("DISPLAY", display);
            }
            if let Some(authority) = std::env::var_os("XAUTHORITY") {
                command.env("XAUTHORITY", authority);
            }
            command.envs(steam_input(|name| std::env::var(name).ok()));
            apply_launch_settings(&mut command, adapter, settings, mode, kind)?;
            if victory_record {
                command
                    .env(
                        "VICTORY_CHECKPOINT_SRC",
                        runtime_root.join(&adapter.save_path),
                    )
                    .env("VICTORY_RECORD_OUTPUT", &mode.output)
                    .env("VICTORY_RECORD_FSR", mode.quality.to_ascii_lowercase())
                    .env(
                        "VICTORY_RECORD_FG",
                        if mode.frame_generation == "Off" {
                            "0"
                        } else {
                            "1"
                        },
                    );
            }
            if kind == LaunchKind::Capture {
                command.env("VICTORY_EXP_CAPTURE", "1");
            }
            if let Some(modded) = modded {
                prepare_modded_state(modded)?;
                // Same rule as the executable below: the deployment must still
                // be the one that was authorized.
                let actual = storage::tree_digest(&modded.source).map_err(|e| e.to_string())?;
                if actual != modded.digest {
                    return Err(
                        "The mod deployment changed after it was prepared. Press Play again to prepare it once more.".into(),
                    );
                }
                command.envs(modded.environment());
            }
            // Set last, so that nothing else can point the wrapper elsewhere.
            command.env(INSTALLATION_ROOT_ENV, runtime_root);
            if let Some(proton) = proton {
                command.env(crate::needs::PROTON_ENV, proton);
            }
            // Re-hash right before spawning. The bytes must still be the
            // reviewed build or the build the user accepted for this runtime,
            // the same rule the launch view applied above.
            let actual = hash_file(&runtime_root.join(&adapter.binary)).ok();
            if actual.is_none()
                || (actual.as_deref() != Some(&adapter.binary_hash)
                    && actual.as_deref() != acceptance.exe_digest)
            {
                return Err("Runtime executable changed during preflight".into());
            }
            // A reviewed modded session has no accepted-build fallback: it
            // runs only the exact executable its contract was reviewed for. A
            // runtime that declares its own mod loading keeps its own trust.
            if let Some(modded) = modded
                && !modded.declared
                && actual.as_deref() != Some(modded.binary_hash.as_str())
            {
                return Err(
                    "The runtime executable is not the build the mod contract was reviewed for. Switch mods off on Play to play this build."
                        .into(),
                );
            }
            // Likewise every other runtime-local file the modded wrapper binds
            // into the sandbox: missing, linked or changed refuses the session.
            if let Some(modded) = modded {
                for input in &modded.protected_inputs {
                    input.verify(runtime_root)?;
                }
            }
            if let Some(Err(error)) = adapter
                .shader_set
                .as_ref()
                .map(|set| set.verify(runtime_root))
            {
                return Err(format!("{error} (changed during preflight)"));
            }
            // A separately configured game directory is only forwarded when
            // the reviewed wrapper declares a positional host contract. The
            // audited CNF wrappers are `launch.sh <mode> [game_build_dir]` and
            // otherwise default to $HOME/Games/GTA6-Build.
            if let Some(game_path) =
                game_directory_argument(adapter, kind, runtime_root, game_directory)?
            {
                command.arg(&game_path);
            }
            command
        };
        let mut pre_session_backup = false;
        if kind.gameplay() {
            start.phase("Backing up your saves")?;
        }
        // Modded saves are backed up under their own profile; the vanilla
        // save profile is never part of a modded session.
        let saves = match modded {
            Some(modded) => Some(Saves {
                profile: modded.backup_profile.clone(),
                root: modded
                    .saves()
                    .ok_or("The modded state has no save folder")?
                    .to_owned(),
                relative: PathBuf::new(),
            }),
            None => kind.gameplay().then(|| Saves {
                profile: adapter.profile.clone(),
                root: runtime_root.to_owned(),
                relative: PathBuf::from(&adapter.save_path),
            }),
        };
        if let Some(saves) = &saves {
            match storage::checked_dir(&saves.root, &saves.relative) {
                Ok(_) => {
                    saves
                        .back_up(app, storage::BEFORE_SESSION)
                        .map_err(|error| format!("Pre-session save backup failed: {error}"))?;
                    pre_session_backup = true;
                }
                // The first session of a runtime makes its save folder.
                Err(error)
                    if error.kind() == io::ErrorKind::NotFound
                        && modded.is_none()
                        && !adapter.opt_in => {}
                Err(error) => return Err(format!("Save profile could not be verified: {error}")),
            }
        }
        start.phase("Starting the game")?;
        // The global lease stays held. The audited wrapper acquires its own legacy lock.
        locks.legacy.retain(|(owner, _)| *owner != adapter.family);
        command
            .current_dir(app)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, session_parent) = spawn_session(command).map_err(|e| e.to_string())?;
        let time_origin = Instant::now();
        let parser = adapter
            .telemetry
            .iter()
            .find_map(|id| telemetry::parser(id))
            .unwrap_or_default();
        let stream = Arc::new(Mutex::new(Stream {
            time_origin: Some(time_origin),
            parser,
            ..Stream::default()
        }));
        let readers = vec![
            read_output(child.stdout.take().unwrap(), stream.clone()),
            read_output(child.stderr.take().unwrap(), stream.clone()),
        ];
        Ok(Self {
            leader: Leader::Child(child),
            recorded_scope: None,
            _session_parent: session_parent,
            readers,
            stream,
            started: time_origin,
            stopping: None,
            exited: None,
            scope_stop_sent: false,
            scope_term_sent: false,
            group_term_sent: false,
            group_kill_sent: false,
            watchdog: (!mock && adapter.cnf_memory_watchdog && watchdog_enabled)
                .then(CnfWatchdog::default),
            stop_grace: if adapter.cnf_memory_watchdog {
                Duration::from_secs(10)
            } else {
                STOP_GRACE
            },
            descendant_grace: DESCENDANT_GRACE,
            oom_seen: false,
            sampled_at: None,
            host_swap_sample: None,
            scope: None,
            tools: tools.clone(),
            gpu: gpu.cloned(),
            game_process: adapter.game_process.clone(),
            executable: process_name(&adapter.binary),
            playing: false,
            capture_output: adapter.capture_output.clone(),
            saves,
            _wrapper: wrapper,
            _locks: locks,
            summary: Summary {
                id: session_id,
                runtime: adapter.name.clone(),
                runtime_id: adapter.id.clone(),
                revision: adapter.revision.clone(),
                graphics_mode: settings.mode.clone(),
                kind,
                started,
                seconds: 0,
                outcome: "Starting".into(),
                exit_code: None,
                explanation: None,
                metrics: Metrics::default(),
                synthetic: mock,
                progress: None,
                network: None,
                pre_session_backup,
                recovered: false,
                has_trace: false,
                has_log: false,
                performance_profile: false,
                mods: modded.and_then(|modded| modded.loaded.clone()),
                extra: Default::default(),
            },
        })
    }

    pub fn poll(&mut self) -> io::Result<bool> {
        if let Some(status) = self.leader.try_wait()? {
            if let Some((_, path)) = &self.scope {
                let events = fs::read_to_string(path.join("memory.events")).unwrap_or_default();
                self.oom_seen |= event_count(&events, "oom_kill") > 0;
            }
            let elapsed = self.exited.get_or_insert_with(Instant::now).elapsed();
            // Without a systemd scope, descendants can outlive the process
            // group leader. Keep the lease until that group drains, then
            // escalate. Only the group created for this session is signaled.
            let leader = self.leader.id();
            // An adopted leader has ended only once its whole group has, and
            // its group ID is not trusted for more than `Leader` checks.
            if !self.leader.adopted() && self.scope.is_none() && group_populated(leader) {
                if !self.group_term_sent && elapsed >= self.descendant_grace {
                    signal_group(leader, libc::SIGTERM)?;
                    self.group_term_sent = true;
                }
                if self.group_term_sent
                    && !self.group_kill_sent
                    && elapsed >= self.descendant_grace + self.stop_grace
                {
                    signal_group(leader, libc::SIGKILL)?;
                    self.group_kill_sent = true;
                }
                if group_populated(leader) {
                    return Ok(false);
                }
            }
            // The scope can outlive its leader briefly. Keep the locks until its
            // processes exit and give the log readers time to drain.
            if let Some((unit, path)) = &self.scope
                && scope_populated(path)
            {
                if elapsed >= Duration::from_secs(3)
                    && self.stopping.is_none_or(|t| t.elapsed() >= self.stop_grace)
                    && !self.scope_stop_sent
                {
                    // A stop request escalates to SIGKILL after the grace
                    // period; it must not depend on the memory watchdog being
                    // enabled for this runtime.
                    stop_scope(&self.tools, unit, self.stopping.is_some())?;
                    self.scope_stop_sent = true;
                }
                return Ok(false);
            }
            if elapsed < Duration::from_secs(3) && self.readers.iter().any(|r| !r.is_finished()) {
                return Ok(false);
            }
            // The runtime's own word on how the game ended, if it has one.
            let told = self.stream.lock().unwrap().pengvin.ended();
            self.summary.outcome = if self.stopping.is_some() {
                "Stopped"
            } else if let Some(told) = &told {
                match told {
                    pengvin_log::Outcome::Left => "Completed",
                    pengvin_log::Outcome::Stopped => "Stopped",
                    pengvin_log::Outcome::Failed(_) => "Failed",
                }
            } else if !status.known {
                // The launcher was restarted during the session, so it cannot
                // tell how the game ended.
                "Ended"
            } else if status.success {
                "Completed"
            } else {
                "Failed"
            }
            .into();
            self.summary.exit_code = status.code;
            if self.summary.outcome == "Failed" {
                let reason = match told {
                    _ if self.oom_seen => None,
                    Some(pengvin_log::Outcome::Failed(Some(reason))) => Some(reason),
                    _ => self.stream.lock().unwrap().failure.clone(),
                };
                self.summary.explanation = Some(reason.unwrap_or_else(|| {
                    failure_reason(self.oom_seen, status.code, status.signal, &self.events())
                }));
            }
            self.summary.seconds = self.started.elapsed().as_secs();
            let mut stream = self.stream.lock().unwrap();
            if let Some((_, cgroup)) = &self.scope {
                stream
                    .metrics
                    .peaks
                    .record(memory_used(&cgroup.join("memory.peak")), None, None);
            }
            let final_metrics = stream.live_metrics();
            stream.record_sample(elapsed_ms(self.started.elapsed()), &final_metrics);
            self.summary.metrics = stream.session_metrics();
            self.summary.progress = stream.progress.clone();
            self.summary.network = stream.network.clone();
            return Ok(true);
        }
        let pid = self.leader.id();
        if self.scope.is_none() && !self.summary.synthetic && !self.leader.adopted() {
            self.scope = owned_scope(pid);
        }
        if let Some(stopping) = self.stopping {
            self.summary.outcome = "Stopping".into();
            if let Some((unit, _)) = &self.scope {
                if !self.scope_term_sent {
                    if term_scope(&self.tools, unit).is_err() {
                        // systemd may be unavailable even though a scope was
                        // discovered; the session's own group is the fallback.
                        self.leader.signal_group(libc::SIGTERM)?;
                    }
                    self.scope_term_sent = true;
                }
                if stopping.elapsed() >= self.stop_grace && !self.scope_stop_sent {
                    // A stop request must escalate after the grace period even
                    // when the memory watchdog is disabled for this runtime.
                    stop_scope(&self.tools, unit, true)?;
                    self.scope_stop_sent = true;
                }
                // A wrapper may keep its own process outside the game's
                // scope (a CNF launcher judges the run after it ends). If it
                // still has not exited long after the scope was killed, end
                // the session's own process group too.
                if self.scope_stop_sent && stopping.elapsed() >= self.stop_grace * 3 {
                    self.leader.signal_group(libc::SIGKILL)?;
                }
            } else if stopping.elapsed() >= self.stop_grace {
                self.leader.signal_group(libc::SIGKILL)?;
            }
        } else {
            // A live child is a running session even when the runtime does not
            // create a discoverable systemd scope (native managed installs).
            self.summary.outcome = "Running".into();
        }
        self.summary.seconds = self.started.elapsed().as_secs();
        let due = self
            .sampled_at
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(1));
        if due && let Some((_, cgroup)) = &self.scope {
            let mut stream = self.stream.lock().unwrap();
            let metrics = &mut stream.metrics;
            metrics.ram_bytes = memory_used(&cgroup.join("memory.current"));
            metrics.ram_limit = memory_used(&cgroup.join("memory.max"));
            let stat = fs::read_to_string(cgroup.join("memory.stat")).unwrap_or_default();
            metrics.scope_anon_bytes = counter(&stat, "anon");
            metrics.scope_file_bytes = counter(&stat, "file");
            let vmstat = fs::read_to_string("/proc/vmstat").unwrap_or_default();
            let swap = counter(&vmstat, "pswpin").zip(counter(&vmstat, "pswpout"));
            let delta = swap.zip(self.host_swap_sample);
            metrics.host_swap_in_pages =
                delta.and_then(|((now, _), (before, _))| now.checked_sub(before));
            metrics.host_swap_out_pages =
                delta.and_then(|((_, now), (_, before))| now.checked_sub(before));
            self.host_swap_sample = swap;
            if let Some(device) = &self.gpu {
                metrics.vram_bytes = device.vram_used();
                metrics.gtt_bytes = device.gtt_used();
                metrics.vram_total = device.vram_total();
                metrics.gtt_total = device.gtt_total();
            }
            metrics.peaks.record(
                memory_used(&cgroup.join("memory.peak")).max(metrics.ram_bytes),
                metrics.vram_bytes,
                metrics.gtt_bytes,
            );
            let events = fs::read_to_string(cgroup.join("memory.events")).unwrap_or_default();
            self.oom_seen |= event_count(&events, "oom_kill") > 0;
            let psi = fs::read_to_string(cgroup.join("memory.pressure")).unwrap_or_default();
            let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
            let host_psi = fs::read_to_string("/proc/pressure/memory").unwrap_or_default();
            metrics.host_available = telemetry::available_memory(&meminfo);
            metrics.host_psi_full = telemetry::psi_average(&host_psi, "full");
            metrics.host_psi_some = telemetry::psi_average(&host_psi, "some");
            metrics.pressure = if self.watchdog.is_some() {
                cnf_memory_warning(metrics)
            } else {
                None
            }
            .or_else(|| memory_pressure(metrics, &psi));
        }
        if due && self.summary.synthetic {
            let variation =
                (self.started.elapsed().as_millis() / 300 % 30) as u64 * 24 * 1024 * 1024;
            let mut stream = self.stream.lock().unwrap();
            let metrics = &mut stream.metrics;
            metrics.ram_bytes = Some(8 * 1024 * 1024 * 1024 + variation * 2);
            metrics.vram_bytes = Some(6 * 1024 * 1024 * 1024 + variation);
            metrics.gtt_bytes = Some(480 * 1024 * 1024 + variation / 4);
            metrics.ram_limit = Some(22 * 1024 * 1024 * 1024);
            metrics.vram_total = Some(16 * 1024 * 1024 * 1024);
            metrics.gtt_total = Some(24 * 1024 * 1024 * 1024);
            metrics.host_available = Some(13 * 1024 * 1024 * 1024 - variation);
            metrics.host_psi_some = Some(0.38);
            metrics.host_psi_full = Some(0.06);
            metrics.host_swap_in_pages = Some(variation / (24 * 1024 * 1024));
            metrics.host_swap_out_pages = Some(0);
            metrics
                .peaks
                .record(metrics.ram_bytes, metrics.vram_bytes, metrics.gtt_bytes);
        }
        let mut stream = self.stream.lock().unwrap();
        if due {
            stream.metrics.frame_stats = telemetry::frame_stats(stream.real_frames.iter().copied());
            if let Some(pages) = stream.metrics.host_swap_in_pages {
                let window = stream.swap_in_window.get_or_insert(0);
                *window = window.saturating_add(pages);
            }
            if let Some(pages) = stream.metrics.host_swap_out_pages {
                let window = stream.swap_out_window.get_or_insert(0);
                *window = window.saturating_add(pages);
            }
            self.sampled_at = Some(Instant::now());
        }
        self.summary.progress = stream.progress.clone();
        self.summary.network = stream.network.clone();
        self.summary.metrics = stream.live_metrics();
        if due {
            stream.record_sample(elapsed_ms(self.started.elapsed()), &self.summary.metrics);
        }
        drop(stream);
        if due
            && self.stopping.is_none()
            && self.scope.is_some()
            && let Some(watchdog) = &mut self.watchdog
            && let Some(reason) = watchdog.sample(Instant::now(), &self.summary.metrics)
        {
            self.stop().map_err(io::Error::other)?;
            self.summary.explanation = Some(format!(
                "Launcher watchdog requested a graceful stop after two critical memory samples. {reason}"
            ));
        }
        Ok(false)
    }

    pub fn game_pid(&self) -> Option<u32> {
        if self.summary.synthetic
            && self.summary.kind == LaunchKind::Play
            && self.summary.outcome == "Running"
        {
            return Some(self.leader.id());
        }
        let (_, path) = self.scope.as_ref()?;
        let process = self.game_process.as_deref()?;
        let pids = fs::read_to_string(path.join("cgroup.procs")).ok()?;
        pids.lines()
            .filter_map(|line| line.parse::<u32>().ok())
            .find(|pid| {
                fs::read_to_string(format!("/proc/{pid}/comm"))
                    .is_ok_and(|comm| comm.trim() == process)
            })
    }

    /// Whether the game itself runs and not only what starts it, as far as the
    /// session shows. One that shows nothing counts as running after a while.
    pub fn playing(&mut self) -> bool {
        if !self.playing {
            let limit = if self.summary.waits_for_umu() {
                DOWNLOAD_LIMIT
            } else {
                START_LIMIT
            };
            let (prepares, prepared, tells) = {
                let stream = self.stream.lock().unwrap();
                let tells =
                    (stream.parser == telemetry::Parser::Pengvin).then(|| stream.pengvin.shown());
                (stream.prepares(), stream.prepared, tells)
            };
            let waited = !prepares && prepared.unwrap_or(self.started).elapsed() >= limit;
            self.playing = self.summary.metrics.real_fps.is_some()
                || match tells {
                    Some(shown) => shown || waited,
                    // The program that prepares the shaders can be the one
                    // that runs the game, and can take many minutes.
                    None if prepares => false,
                    None => {
                        self.game_pid().is_some()
                            || self.game_process.is_none()
                                && named_since(&self.executable, self.leader.id())
                            || waited
                    }
                };
        }
        self.playing
    }

    pub fn logs(&self) -> Vec<String> {
        self.stream.lock().unwrap().logs.iter().cloned().collect()
    }

    /// The latest runtime messages without per-frame timing lines.
    pub fn events(&self) -> Vec<String> {
        self.stream.lock().unwrap().events.iter().cloned().collect()
    }

    pub fn take_trace(&self) -> telemetry::Trace {
        std::mem::take(&mut self.stream.lock().unwrap().trace)
    }

    pub fn stop(&mut self) -> Result<(), String> {
        if self.stopping.is_some() {
            return Ok(());
        }
        let exited = self.leader.try_wait().map_err(|e| e.to_string())?.is_some();
        if self.scope.is_none() && !exited && !self.leader.adopted() {
            self.scope = owned_scope(self.leader.id());
        }
        let mut failure = None;
        if let Some((unit, scope)) = &self.scope {
            if !exited || scope_populated(scope) {
                let game_signaled = self
                    .game_pid()
                    .is_some_and(|pid| term_owned_game(pid, scope));
                if !game_signaled
                    && let Err(error) = term_scope(&self.tools, unit)
                    && let Err(fallback) = self.leader.signal_group(libc::SIGTERM)
                {
                    failure = Some(format!(
                        "Could not ask systemd to stop the session ({error}) and could not signal its process group ({fallback})."
                    ));
                }
                self.scope_term_sent = true;
            }
        } else if !exited && let Err(error) = self.leader.signal_group(libc::SIGTERM) {
            failure = Some(error.to_string());
        }
        // Stopping is recorded even when a signal could not be delivered, so
        // the monitor keeps retrying and escalates after the grace period.
        self.stopping = Some(Instant::now());
        self.summary.outcome = "Stopping".into();
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// What a restarted launcher needs to find this session again, or
    /// `None` when the leader can no longer be identified.
    pub fn record(&self) -> Option<SessionRecord> {
        let leader_start = match &self.leader {
            Leader::Child(child) => process_stat(child.id())?.0,
            Leader::Adopted { start, .. } => *start,
        };
        Some(SessionRecord {
            version: RECORD_VERSION,
            boot_id: boot_id()?,
            leader: self.leader.id(),
            leader_start,
            scope: self.scope.as_ref().map(|(unit, cgroup)| RecordedScope {
                unit: unit.clone(),
                cgroup: cgroup.clone(),
            }),
            stop_grace_ms: self.stop_grace.as_millis() as u64,
            summary: self.summary.clone(),
            saves: self.saves.clone(),
        })
    }

    /// True once, after the scope the record should name has changed.
    pub fn scope_changed(&mut self) -> bool {
        let now = self.scope.as_ref().map(|(unit, _)| unit.clone());
        if now == self.recorded_scope {
            return false;
        }
        self.recorded_scope = now;
        true
    }

    /// Takes over a session that a previous launcher started and recorded.
    /// `Ok(None)` means it is no longer running. Nothing is started: the
    /// adopted session can only be watched, sampled through its scope and
    /// stopped. Its log and per-frame telemetry stayed with the old launcher.
    pub fn adopt(
        record: SessionRecord,
        tools: &Tools,
        gpu: Option<&GpuDevice>,
        app: &Path,
        mock: bool,
        game_process: Option<String>,
    ) -> Result<Option<Self>, String> {
        if record.version != RECORD_VERSION || boot_id() != Some(record.boot_id.clone()) {
            return Ok(None);
        }
        let mut leader = Leader::Adopted {
            pid: record.leader,
            start: record.leader_start,
        };
        if leader.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Ok(None);
        }
        let isolated = mock || cfg!(test);
        let shared = if isolated {
            crate::coordination::acquire_with(app, None)
        } else {
            crate::coordination::acquire(&runtime_dir())
        }
        .map_err(|error| format!("Runtime coordination lock unavailable: {error}"))?;
        let mut summary = record.summary;
        summary.recovered = true;
        summary.outcome = "Running".into();
        let elapsed = Duration::from_secs(storage::now().saturating_sub(summary.started));
        let now = Instant::now();
        let started = now.checked_sub(elapsed).unwrap_or(now);
        let scope = record.scope.as_ref().and_then(recorded_scope);
        Ok(Some(Self {
            leader,
            recorded_scope: scope.as_ref().map(|(unit, _)| unit.clone()),
            _session_parent: mpsc::channel().0,
            readers: vec![],
            stream: Arc::new(Mutex::new(Stream::default())),
            summary,
            started,
            stopping: None,
            exited: None,
            scope_stop_sent: false,
            scope_term_sent: false,
            group_term_sent: false,
            group_kill_sent: false,
            watchdog: None,
            stop_grace: Duration::from_millis(record.stop_grace_ms.clamp(1_000, 60_000)),
            descendant_grace: DESCENDANT_GRACE,
            oom_seen: false,
            sampled_at: None,
            host_swap_sample: None,
            scope,
            tools: tools.clone(),
            gpu: gpu.cloned(),
            game_process,
            executable: String::new(),
            playing: true,
            capture_output: None,
            saves: record.saves,
            _wrapper: None,
            _locks: RuntimeLease {
                _shared: shared,
                legacy: vec![],
            },
        }))
    }

    #[cfg(test)]
    fn child(&mut self) -> &mut Child {
        match &mut self.leader {
            Leader::Child(child) => child,
            Leader::Adopted { .. } => panic!("an adopted session has no child"),
        }
    }

    pub fn trigger_capture(&self, runtime_root: &Path) -> Result<(), String> {
        if self.summary.kind != LaunchKind::Capture
            || self.summary.outcome != "Running"
            || self.scope.is_none()
        {
            return Err("An armed GPU capture session must be running".into());
        }
        let relative = self
            .capture_output
            .as_deref()
            .ok_or("This runtime does not declare a capture output directory")?;
        let captures =
            storage::checked_dir(runtime_root, Path::new(relative)).map_err(|e| e.to_string())?;
        let current = fs::canonicalize(captures.join("current")).map_err(|e| e.to_string())?;
        if current.parent() != Some(&fs::canonicalize(captures).map_err(|e| e.to_string())?)
            || fs::metadata(&current).map_err(|e| e.to_string())?.mtime()
                < self.summary.started as i64
        {
            return Err("The capture directory does not belong to this session".into());
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(current.join("trigger"))
            .map_err(|e| format!("Cannot create capture trigger: {e}"))?;
        Ok(())
    }
}

static MOCK_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn mock_term(_: libc::c_int) {
    MOCK_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn mock_task(benchmark: bool) {
    unsafe {
        libc::signal(libc::SIGTERM, mock_term as *const () as libc::sighandler_t);
    }
    for value in 0..=60 {
        if MOCK_STOP.load(std::sync::atomic::Ordering::Relaxed) {
            println!("Synthetic operation cancelled.");
            return;
        }
        let phase = if benchmark {
            if value < 10 {
                "Preparing mock workload"
            } else {
                "Measuring synthetic frames"
            }
        } else {
            "Preparing synthetic shader cache"
        };
        println!("VI_PROGRESS {value} 60 {phase}");
        if benchmark {
            for index in 0..12 {
                let frame = value * 12 + index;
                let interval = if frame % 57 == 0 {
                    53_000
                } else {
                    14_500 + (frame * 419 % 4000)
                };
                println!("present timing frame={frame} status=0 interval_us={interval} kind=real");
                thread::sleep(Duration::from_micros(interval));
            }
        } else {
            thread::sleep(Duration::from_millis(200));
        }
    }
}

pub fn mock_worker(generated: bool) {
    unsafe {
        libc::signal(libc::SIGTERM, mock_term as *const () as libc::sighandler_t);
    }
    println!("Synthetic runtime started. No game files or GPU are in use.");
    for frame in 1..=2400 {
        if MOCK_STOP.load(std::sync::atomic::Ordering::Relaxed) {
            println!("Synthetic runtime flushed its session and shut down.");
            return;
        }
        let regular_interval =
            13_800 + (frame * 419 % 2400) + if frame % 127 == 0 { 90_000 } else { 0 };
        let interval = if generated {
            regular_interval / 2
        } else {
            regular_interval
        };
        let kind = if generated && frame % 2 == 0 {
            "gen"
        } else {
            "real"
        };
        println!(
            "present timing frame={frame} rendered={frame} status=0 interval_us=Some({interval}) kind={kind}"
        );
        if frame % 120 == 1 {
            println!(
                "INFO larp_gpu::host: 60.0 fps, 16.7 ms/frame ({} ms preparing: copies 0.1 ms 1.0 MB; 2.0 ms on the GPU), 603 draws/frame; dropped per frame: 0",
                1.4 + (frame % 23) as f64 / 10.0
            );
            println!(
                "INFO larp_gpu::shadow: mem_detail: texheap_heaps_mb=6144 texheap_taken_mb=4900 mips_kept_mb=0 views_shapes={} views_index=40000 views_ownerless=1 views_free=730",
                41000 + frame
            );
        }
        if frame % 240 == 0 {
            println!("Synthetic checkpoint {frame}");
        }
        thread::sleep(Duration::from_micros(interval));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play_state::{PlayState, Task};

    #[test]
    fn only_the_controller_lists_of_steam_reach_the_game() {
        let steam = |name: &str| match name {
            "SDL_GAMECONTROLLER_IGNORE_DEVICES" => Some("0x28de/0x1142,0x045e/0x028e".to_owned()),
            "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT" => Some("@/tmp/list".to_owned()),
            "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD" => Some("1".to_owned()),
            _ => None,
        };
        assert_eq!(
            steam_input(steam).collect::<Vec<_>>(),
            [
                (
                    "SDL_GAMECONTROLLER_IGNORE_DEVICES",
                    "0x28de/0x1142,0x045e/0x028e".to_owned()
                ),
                (
                    "SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD",
                    "1".to_owned()
                ),
            ]
        );
        assert_eq!(steam_input(|_| None).count(), 0);
    }

    #[test]
    fn a_declared_launch_root_is_enforced_by_folder_not_by_wrapper_text() {
        use crate::adapters::LaunchRoot;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let (games, other) = (home.join("Games"), home.join("Library"));
        fs::create_dir_all(&games).unwrap();
        fs::create_dir_all(&other).unwrap();
        let fixed = LaunchRoot::Home("Games".into());
        // A fixed folder admits only that installation, reviewed or not.
        for reviewed in [true, false] {
            assert!(matches!(
                launch_root_contract(Some(&fixed), reviewed, &games, home),
                Ok(RootContract::Declared)
            ));
            let error = launch_root_contract(Some(&fixed), reviewed, &other, home).unwrap_err();
            assert!(
                error.contains("always starts the installation in"),
                "{error}"
            );
        }
        // The environment contract admits every installation.
        for root in [&games, &other] {
            assert!(matches!(
                launch_root_contract(Some(&LaunchRoot::Environment), true, root, home),
                Ok(RootContract::Declared)
            ));
        }
        // A reviewed runtime without a declaration never launches; a user
        // runtime falls back to the configuration check.
        assert!(launch_root_contract(None, true, &games, home).is_err());
        assert!(matches!(
            launch_root_contract(None, false, &other, home),
            Ok(RootContract::Undeclared)
        ));
    }

    #[test]
    fn a_wrapper_reaches_only_the_installations_it_names() {
        let home = Path::new("/home/player");
        let a = Path::new("/home/player/Games/cnf-eval/runtime");
        let b = Path::new("/mnt/library/Games/cnf-eval/runtime");
        let fixed = b"#!/bin/bash\nbase=\"$HOME/Games/cnf-eval/runtime\"\nexec \"$base/x\"\n";
        // The fixed root is the first installation, never another copy.
        assert!(wrapper_reaches(fixed, a, home));
        assert!(!wrapper_reaches(fixed, b, home));
        // Other spellings of the same root.
        assert!(wrapper_reaches(
            b"x=${HOME}/Games/cnf-eval/runtime/bin",
            a,
            home
        ));
        assert!(wrapper_reaches(
            b"cd ~/Games/cnf-eval/runtime && ./run",
            a,
            home
        ));
        assert!(wrapper_reaches(
            b"exec '/mnt/library/Games/cnf-eval/runtime/x'",
            b,
            home
        ));
        // A root that is a parent of the named path is reached.
        let games = Path::new("/home/player/Games");
        assert!(wrapper_reaches(fixed, games, home));
        // A sibling that only shares a prefix is not.
        assert!(!wrapper_reaches(b"x=$HOME/Games-old/cnf-eval", games, home));
        assert!(!wrapper_reaches(
            b"x=/mnt/library/Games/cnf-eval/runtime2/x",
            b,
            home
        ));
        assert!(!wrapper_reaches(b"x=foo~/Games/cnf-eval/runtime", a, home));
        // A wrapper that names no root cannot reach the verified tree.
        assert!(!wrapper_reaches(b"#!/bin/bash\nexec larp.exe\n", a, home));
        // A wrapper that takes its root from the launcher reaches every copy.
        let portable = b"#!/bin/bash\nbase=\"$VI_INSTALLATION_ROOT\"\nexec \"$base/x\"\n";
        assert!(wrapper_reaches(portable, a, home));
        assert!(wrapper_reaches(portable, b, home));
    }

    #[test]
    fn game_directory_contract_is_positional_and_defaults_when_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Games");
        let game = temp.path().join("OtherGame");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&game).unwrap();

        let mut adapter = crate::adapters::roster(false).remove(0);
        // The bundled CNF adapter declares the positional contract.
        assert!(adapter.game_dir_arg.is_some());

        // Same root: no argument, no error (legacy default behavior).
        let same = game_directory_argument(&adapter, LaunchKind::Play, &root, &root).unwrap();
        assert!(same.is_none());

        // External directory: the build folder below it is passed as a
        // positional path, the same tree whose required files were checked.
        assert!(game_directory_argument(&adapter, LaunchKind::Play, &root, &game).is_err());
        fs::create_dir_all(game.join("GTA6-Build")).unwrap();
        let arg = game_directory_argument(&adapter, LaunchKind::Play, &root, &game)
            .unwrap()
            .expect("an argument");
        assert_eq!(arg, game.join("GTA6-Build"));

        // Missing external directory is an actionable error.
        let missing = temp.path().join("nope");
        assert!(game_directory_argument(&adapter, LaunchKind::Play, &root, &missing).is_err());

        // A runtime without the contract rejects external directories.
        adapter.game_dir_arg = None;
        assert!(game_directory_argument(&adapter, LaunchKind::Play, &root, &game).is_err());
    }

    /// The user's own variables reach the wrapper, keep the named preset,
    /// and never override what the launcher or the descriptor sets.
    #[test]
    fn user_environment_variables_reach_the_wrapper_below_the_launchers() {
        let adapter = crate::adapters::roster(false).remove(0);
        let mut settings = adapter.defaults();
        settings
            .env
            .insert("MY_TOOL_LOG".into(), "debug level".into());
        settings.env.insert("CNF_WATCHDOG".into(), "1".into());
        let mode = adapter.validate(&settings).unwrap();
        let mut command = Command::new("bash");
        apply_launch_settings(&mut command, &adapter, &settings, mode, LaunchKind::Play).unwrap();
        let env: std::collections::BTreeMap<_, _> = command
            .get_envs()
            .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        assert_eq!(env["MY_TOOL_LOG"], "debug level");
        assert_eq!(env["CNF_WATCHDOG"], "0", "the launcher's value wins");

        let fixed = adapter.fixed_env.keys().next().unwrap().clone();
        let refused = [
            ("LD_PRELOAD", "/tmp/x.so", "reserved"),
            ("VI_INSTALLATION_ROOT", "/", "reserved"),
            ("PATH", "/tmp", "reserved"),
            ("CNF_FRAME_RATE", "60", "option"),
            (fixed.as_str(), "1", "descriptor"),
            ("1BAD", "1", "not a variable name"),
            ("GOOD", "line\nbreak", "control characters"),
        ];
        for (name, value, reason) in refused {
            let mut bad = adapter.defaults();
            bad.env.insert(name.into(), value.into());
            let error = adapter.validate(&bad).err().unwrap();
            assert!(error.contains(reason), "{name}: {error}");
        }
        let mut many = adapter.defaults();
        many.env = (0..=crate::adapters::MAX_USER_ENV)
            .map(|n| (format!("V{n}"), String::new()))
            .collect();
        assert!(adapter.validate(&many).is_err());
    }

    #[test]
    fn recommended_cnf_settings_emit_the_frozen_wrapper_profile() {
        let adapter = crate::adapters::roster(false).remove(0);
        let settings = adapter.defaults();
        let mode = adapter.validate(&settings).unwrap();
        let mut command = Command::new("bash");
        apply_launch_settings(&mut command, &adapter, &settings, mode, LaunchKind::Play).unwrap();
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["1440p-fg-qual"]);
        let env: std::collections::BTreeMap<_, _> = command
            .get_envs()
            .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        assert_eq!(
            env,
            [
                ("CNF_ALIAS_SHARE", "1"),
                ("CNF_CONSOLE", "series-x"),
                ("CNF_DISPLAY_MODE", "borderless"),
                ("CNF_FG_GEN", "fsr"),
                ("CNF_FRAME_RATE", "240"),
                ("CNF_FSR_DARK_FIX", "1"),
                ("CNF_MEMORY_ORPHANS", "1"),
                ("CNF_NO_SPARSE", "0"),
                ("CNF_STREAM_BUDGET", ""),
                ("CNF_WATCHDOG", "0"),
            ]
            .into()
        );
        let mut custom = settings;
        custom.preset = crate::adapters::Preset::Custom;
        custom.mode = "1440p-fsr-qual".into();
        custom.options.insert("fg-generator".into(), "mvfg".into());
        let mut off = Command::new("bash");
        let mode = adapter.validate(&custom).unwrap();
        apply_launch_settings(&mut off, &adapter, &custom, mode, LaunchKind::Play).unwrap();
        assert_eq!(off.get_args().collect::<Vec<_>>(), ["1440p-fsr-qual"]);
        assert!(!off.get_envs().any(|(key, _)| key == "CNF_FG_GEN"));
    }

    #[test]
    fn stream_recommendation_and_diagnostic_override_stay_on_the_candidate() {
        let roster = crate::adapters::roster(false);
        let stream = roster.iter().find(|a| a.id == "cnf-v118-stream").unwrap();
        let mut settings = stream.defaults();
        let mut recommended = Command::new("bash");
        apply_launch_settings(
            &mut recommended,
            stream,
            &settings,
            stream.validate(&settings).unwrap(),
            LaunchKind::Play,
        )
        .unwrap();
        assert_eq!(
            recommended.get_args().collect::<Vec<_>>(),
            ["1440p-fg-qual"]
        );
        let env: std::collections::BTreeMap<_, _> = recommended
            .get_envs()
            .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        for (key, value) in [
            ("CNF_KEPT_MIPS_MB", "1024"),
            ("CNF_HOST_RAM_FLOOR_MB", "768"),
            ("CNF_PRESENT_TIMING", "1"),
            ("CNF_TELEMETRY", "0"),
            ("CNF_WATCHDOG", "0"),
            ("CNF_FSR_DARK_FIX", "1"),
            ("CNF_DISPLAY_MODE", "borderless"),
            ("CNF_CONSOLE", "series-x"),
            ("CNF_FG_GEN", "fsr"),
        ] {
            assert_eq!(env[key], value, "{key}");
        }
        settings.preset = crate::adapters::Preset::Custom;
        settings.options.insert("present-timing".into(), "0".into());
        let mut diagnostic = Command::new("bash");
        apply_launch_settings(
            &mut diagnostic,
            stream,
            &settings,
            stream.validate(&settings).unwrap(),
            LaunchKind::DiagnosticPlay,
        )
        .unwrap();
        assert!(
            diagnostic
                .get_envs()
                .any(|(key, value)| key == "CNF_PRESENT_TIMING" && value.is_some_and(|v| v == "1"))
        );
        assert_eq!(settings.options["present-timing"], "0");
    }
    #[test]
    fn upstream_cnf_candidates_forward_the_reviewed_profile_and_never_the_stable_one() {
        let roster = crate::adapters::roster(false);
        for id in ["cnf-v123-amd", "cnf-v124-amd"] {
            let candidate = roster.iter().find(|a| a.id == id).unwrap();
            let settings = candidate.defaults();
            assert_eq!(settings.preset, crate::adapters::Preset::Recommended);
            let mode = candidate.validate(&settings).unwrap();
            assert_eq!(
                (
                    mode.id.as_str(),
                    mode.output.as_str(),
                    mode.quality.as_str(),
                    mode.frame_generation.as_str()
                ),
                ("1440p-fg-qual", "2560x1440", "Quality", "2×")
            );
            let mut command = Command::new("bash");
            apply_launch_settings(&mut command, candidate, &settings, mode, LaunchKind::Play)
                .unwrap();
            assert_eq!(command.get_args().collect::<Vec<_>>(), ["1440p-fg-qual"]);
            let env: std::collections::BTreeMap<_, _> = command
                .get_envs()
                .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
                .collect();
            for (key, value) in [
                ("CNF_CONSOLE", "series-x"),
                ("CNF_FG_GEN", "fsr"),
                ("CNF_FSR_DARK_FIX", "1"),
                ("CNF_KEPT_MIPS_MB", "1024"),
                ("CNF_HOST_RAM_FLOOR_MB", "768"),
                ("CNF_MEMORY_ORPHANS", "1"),
                ("CNF_NO_SPARSE", "0"),
                ("CNF_ALIAS_SHARE", "1"),
                // The launcher owns telemetry and the stop authority, as on v0.4.1.
                ("CNF_TELEMETRY", "0"),
                ("CNF_WATCHDOG", "0"),
            ] {
                assert_eq!(env[key], value, "{key}");
            }
            assert!(candidate.recording.is_some() && candidate.opt_in && candidate.experimental);
            let mut recording = Command::new("bash");
            apply_launch_settings(
                &mut recording,
                candidate,
                &settings,
                mode,
                LaunchKind::Record,
            )
            .unwrap();
            assert_eq!(recording.get_args().collect::<Vec<_>>(), ["1440p-fg-qual"]);
            for (key, value) in recording.get_envs() {
                assert_eq!(env[key.to_str().unwrap()], value.unwrap().to_str().unwrap());
            }
        }
        // No other CNF profile may receive a retained-mip budget.
        for other in roster.iter().filter(|a| {
            !matches!(
                a.id.as_str(),
                "cnf-v124-amd" | "cnf-v123-amd" | "cnf-v118-stream"
            )
        }) {
            assert!(
                !other.fixed_env.contains_key("CNF_KEPT_MIPS_MB"),
                "{}",
                other.id
            );
        }
        let mut stable = Command::new("bash");
        let amd = roster.iter().find(|a| a.id == "cnf-v117-amd").unwrap();
        let defaults = amd.defaults();
        apply_launch_settings(
            &mut stable,
            amd,
            &defaults,
            amd.validate(&defaults).unwrap(),
            LaunchKind::Play,
        )
        .unwrap();
        assert!(!stable.get_envs().any(|(key, _)| key == "CNF_KEPT_MIPS_MB"));
    }

    #[test]
    fn parent_death_child_outlives_the_launch_request_thread() {
        let launch_request = thread::spawn(|| {
            let mut command = Command::new("sleep");
            command.arg("0.2");
            // Model Bubblewrap's parent-death setting without a sandbox or game.
            unsafe {
                command.pre_exec(|| {
                    if libc::prctl(
                        libc::PR_SET_PDEATHSIG,
                        libc::SIGKILL,
                        0 as libc::c_ulong,
                        0 as libc::c_ulong,
                        0 as libc::c_ulong,
                    ) == -1
                    {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            spawn_session(command).unwrap()
        });
        let (mut child, _owner) = launch_request.join().unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[test]
    #[ignore = "requires a running systemd user manager and Bubblewrap"]
    fn bubblewrap_scope_outlives_the_blocking_pool_timeout() {
        let (mut child, _owner) =
            tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(|| {
                let mut command = Command::new("systemd-run");
                command
                    .args([
                        "--user",
                        "--scope",
                        "--collect",
                        "-q",
                        "bwrap",
                        "--unshare-all",
                        "--die-with-parent",
                        "--new-session",
                        "--cap-drop",
                        "ALL",
                        "--clearenv",
                        "--ro-bind",
                        "/usr",
                        "/usr",
                        "--symlink",
                        "usr/lib",
                        "/lib64",
                        "--proc",
                        "/proc",
                        "--dev",
                        "/dev",
                        "sleep",
                        "12",
                    ])
                    .process_group(0);
                spawn_session(command).unwrap()
            }))
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    fn finish(active: &mut Active) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !active.poll().unwrap() {
            assert!(Instant::now() < deadline, "the session did not finish");
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn process_stat_reads_start_time_and_group() {
        let (start, group) = process_stat(std::process::id()).unwrap();
        assert!(start > 0);
        assert_eq!(group, unsafe { libc::getpgrp() });
        assert_eq!(process_stat(u32::MAX), None);
    }

    /// A launcher that closes during a session leaves its record; the next
    /// launcher takes the session over, shows it running and can stop it.
    #[test]
    fn a_recorded_session_is_taken_over_and_stopped_after_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let first = synthetic_session(root.path(), "trap 'exit 0' TERM; sleep 30 & wait");
        let record = first.record().expect("a running session can be recorded");
        assert_eq!(record.leader, first.leader.id());
        // The old launcher goes away without stopping its session.
        drop(first);

        let mut adopted = Active::adopt(
            record.clone(),
            &Tools::default(),
            None,
            root.path(),
            true,
            None,
        )
        .unwrap()
        .expect("the session still runs");
        assert!(adopted.summary.recovered);
        assert!(!adopted.poll().unwrap());
        assert_eq!(adopted.summary.outcome, "Running");
        assert!(
            adopted
                .record()
                .is_some_and(|again| again.leader_start == record.leader_start)
        );

        adopted.stop().unwrap();
        finish(&mut adopted);
        assert_eq!(adopted.summary.outcome, "Stopped");
        assert!(adopted.summary.recovered);

        // Once it has ended, the same record is not taken over again.
        assert!(
            Active::adopt(record, &Tools::default(), None, root.path(), true, None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_session_that_ends_by_itself_after_a_restart_is_ended_not_completed() {
        let root = tempfile::tempdir().unwrap();
        let first = synthetic_session(root.path(), "sleep 0.5");
        let record = first.record().unwrap();
        drop(first);
        let mut adopted = Active::adopt(record, &Tools::default(), None, root.path(), true, None)
            .unwrap()
            .expect("the session still runs");
        finish(&mut adopted);
        assert_eq!(adopted.summary.outcome, "Ended");
        assert_eq!(adopted.summary.exit_code, None);
    }

    /// A reused process ID or a record from another boot never makes an
    /// unrelated process the session's.
    #[test]
    fn a_record_that_does_not_match_the_process_is_not_taken_over() {
        let root = tempfile::tempdir().unwrap();
        let mut first = synthetic_session(root.path(), "exec sleep 30");
        let record = first.record().unwrap();
        let adopt = |record: SessionRecord| {
            Active::adopt(record, &Tools::default(), None, root.path(), true, None)
                .unwrap()
                .is_none()
        };
        let mut later = record.clone();
        later.leader_start += 1;
        assert!(adopt(later));
        let mut other_boot = record.clone();
        other_boot.boot_id = "another-boot".into();
        assert!(adopt(other_boot));
        let mut newer = record;
        newer.version += 1;
        assert!(adopt(newer));
        first.child().kill().unwrap();
        first.child().wait().unwrap();
    }

    #[test]
    fn only_a_scope_like_the_launcher_finds_is_used_from_a_record() {
        let scope = |unit: &str, cgroup: &str| RecordedScope {
            unit: unit.into(),
            cgroup: cgroup.into(),
        };
        for (unit, cgroup) in [
            ("run-u1.scope", "/tmp/run-u1.scope"),
            ("run-u1.scope", "/sys/fs/cgroup/user.slice/../run-u1.scope"),
            ("run-u1.scope", "/sys/fs/cgroup/user.slice/run-u2.scope"),
            ("cnf;rm.scope", "/sys/fs/cgroup/user.slice/cnf;rm.scope"),
            (
                "run-u1.scope",
                "/sys/fs/cgroup/user.slice/missing/run-u1.scope",
            ),
        ] {
            assert_eq!(recorded_scope(&scope(unit, cgroup)), None, "{cgroup}");
        }
    }

    /// Both CNF launcher forms: stable-3 execs into its named scope (the
    /// session leader is in it); stable-4 stays outside and runs the game in
    /// the named scope as its direct child. Stop reaches the scope either way.
    #[test]
    #[ignore = "requires a running systemd user manager"]
    fn a_named_scope_is_owned_whether_the_wrapper_execs_into_it_or_not() {
        let tools = Tools::default();
        for (prefix, script) in [
            (
                "cnf-vi-exec-",
                "exec systemd-run --user --scope --collect -q --unit cnf-vi-exec-$$ sleep 30",
            ),
            (
                "cnf-vi-child-",
                "systemd-run --user --scope --collect -q --unit cnf-vi-child-$$ sleep 30 & wait",
            ),
        ] {
            let mut command = Command::new("bash");
            command.args(["-c", script]).process_group(0);
            let (mut child, _owner) = spawn_session(command).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let scope = loop {
                if let Some(scope) = owned_scope(child.id()) {
                    break scope;
                }
                assert!(Instant::now() < deadline, "no scope for {prefix}");
                thread::sleep(Duration::from_millis(50));
            };
            assert!(scope.0.starts_with(prefix), "{}", scope.0);
            assert!(scope_populated(&scope.1));
            term_scope(&tools, &scope.0).unwrap();
            // The wrapper ends once its game does, whatever its own status.
            child.wait().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while scope_populated(&scope.1) {
                assert!(
                    Instant::now() < deadline,
                    "{prefix}: the scope kept running"
                );
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    #[test]
    fn a_session_is_playing_once_its_game_shows_itself() {
        assert_eq!(process_name("app/bin/larp.exe"), "larp.exe");
        assert_eq!(process_name("game_scarlett_master.exe"), "game_scarlett_m");
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "sleep 1; exec sleep 30");
        active.summary.synthetic = false;
        active.executable = "vi-test-no-such".into();
        assert!(!active.playing());
        // It counts once it was seen, also when it cannot be seen any more.
        active.executable = "sleep".into();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !active.playing() {
            assert!(Instant::now() < deadline, "the game was not found");
            thread::sleep(Duration::from_millis(20));
        }
        active.executable = "vi-test-no-such".into();
        assert!(active.playing());
        // A game that never shows itself, and one umu-launcher downloads for.
        active.playing = false;
        active.started = Instant::now().checked_sub(START_LIMIT).unwrap();
        active.summary.network = NetworkAccess::parse("VI_NETWORK open setup");
        assert!(!active.playing());
        active.summary.network = None;
        assert!(active.playing());
        // Its shaders are prepared by the program that runs the game.
        active.playing = false;
        active.executable = "sleep".into();
        let says = |active: &Active, line: &str| active.stream.lock().unwrap().push(line.into());
        for line in ["VI_PROGRESS 0 0 Looking", "VI_PROGRESS 8 9 Preparing"] {
            says(&active, line);
            assert!(!active.playing());
        }
        // The wait for the game starts when they are done.
        active.executable = "vi-test-no-such".into();
        says(&active, "VI_PROGRESS 9 9 Preparing");
        assert!(!active.playing());
        active.executable = "sleep".into();
        assert!(active.playing());
        active.stop().unwrap();
        finish(&mut active);
    }

    #[test]
    fn a_session_shows_what_it_waits_for() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "exit 0");
        let mut shows = |kind, outcome: &str, line: &str, playing| {
            active.summary.kind = kind;
            active.summary.outcome = outcome.into();
            active.summary.progress = Progress::parse(line);
            active.summary.network = NetworkAccess::parse(line);
            PlayState::of_session(&active.summary, playing)
        };
        let preparing = |task, phase: &str, received, total| PlayState::Preparing {
            task,
            phase: phase.into(),
            received,
            total,
        };
        for (kind, line, playing, state) in [
            (
                LaunchKind::Play,
                "",
                false,
                preparing(Task::Start, "Starting the game", 0, 0),
            ),
            (
                LaunchKind::Play,
                "VI_NETWORK open setup",
                false,
                preparing(Task::Start, "Getting what umu-launcher needs", 0, 0),
            ),
            (
                LaunchKind::Record,
                "VI_PROGRESS 2 9 Unpacking",
                false,
                preparing(Task::Start, "Unpacking", 2, 9),
            ),
            (
                LaunchKind::Play,
                "VI_PROGRESS 0 0 Looking for shaders",
                false,
                preparing(Task::Start, "Looking for shaders", 0, 0),
            ),
            (
                LaunchKind::Play,
                "VI_PROGRESS 9 9 Preparing shaders",
                false,
                preparing(Task::Start, "Starting the game", 0, 0),
            ),
            (LaunchKind::DiagnosticPlay, "", true, PlayState::Running),
            // The game has to wait for this one, whatever runs in it.
            (
                LaunchKind::PrepareShaders,
                "VI_PROGRESS 2 9 Compiling",
                true,
                preparing(Task::Shaders, "Compiling", 2, 9),
            ),
            (LaunchKind::Benchmark, "", false, PlayState::Running),
        ] {
            assert_eq!(shows(kind, "Running", line, playing), state);
            assert_eq!(shows(kind, "Stopping", line, playing), PlayState::Stopping);
        }
        finish(&mut active);
    }

    fn synthetic_session(app: &Path, script: &str) -> Active {
        let adapter = crate::adapters::roster(true).remove(0);
        let mut command = Command::new("bash");
        command
            .args(["-c", script])
            .current_dir(app)
            .process_group(0);
        let (child, session_parent) = spawn_session(command).unwrap();
        Active {
            leader: Leader::Child(child),
            recorded_scope: None,
            _session_parent: session_parent,
            readers: Vec::new(),
            stream: Arc::new(Mutex::new(Stream::default())),
            summary: Summary {
                id: "fixture".into(),
                runtime: adapter.name,
                runtime_id: adapter.id,
                revision: adapter.revision,
                graphics_mode: "fixture".into(),
                kind: LaunchKind::Play,
                started: storage::now(),
                seconds: 0,
                outcome: "Starting".into(),
                exit_code: None,
                explanation: None,
                metrics: Metrics::default(),
                synthetic: true,
                progress: None,
                network: None,
                pre_session_backup: false,
                recovered: false,
                has_trace: false,
                has_log: false,
                performance_profile: false,
                mods: None,
                extra: Default::default(),
            },
            started: Instant::now(),
            stopping: None,
            exited: None,
            scope_stop_sent: false,
            scope_term_sent: false,
            group_term_sent: false,
            group_kill_sent: false,
            watchdog: None,
            stop_grace: Duration::from_secs(10),
            descendant_grace: DESCENDANT_GRACE,
            oom_seen: false,
            sampled_at: None,
            host_swap_sample: None,
            scope: None,
            tools: Tools::default(),
            gpu: None,
            game_process: None,
            executable: String::new(),
            playing: false,
            capture_output: None,
            saves: None,
            _wrapper: None,
            _locks: idle_locks(app, true, &ProcessRules::default()).unwrap(),
        }
    }

    /// A native session from its shaders to its end, as PengVIn tells it.
    #[test]
    fn a_native_session_has_progress_numbers_and_its_own_word_on_the_end() {
        use crate::pengvin_log::tests::{capture, frames};
        use crate::play_state::{PlayState, Task};
        let start = |root: &Path, script: &str| {
            let mut active = synthetic_session(root, script);
            active.summary.synthetic = false;
            active.summary.kind = LaunchKind::DiagnosticPlay;
            // The program that prepares the shaders is the one that plays.
            active.executable = "bash".into();
            active.stream.lock().unwrap().parser = telemetry::Parser::Pengvin;
            active
        };
        let says = |active: &Active, line: String| active.stream.lock().unwrap().push(line);
        let state = |active: &mut Active| {
            assert!(!active.poll().unwrap());
            let playing = active.playing();
            PlayState::of_session(&active.summary, playing)
        };
        let ends = |active: &mut Active| {
            active.child().wait().unwrap();
            for _ in 0..500 {
                if active.poll().unwrap() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            panic!("the session never ended");
        };
        let preparing = |phase: &str, received, total| PlayState::Preparing {
            task: Task::Start,
            phase: phase.into(),
            received,
            total,
        };

        let root = tempfile::tempdir().unwrap();
        let mut active = start(root.path(), "while :; do sleep 0.05; done");
        assert_eq!(state(&mut active), preparing("Starting the game", 0, 0));
        says(
            &active,
            "shaders: 40/160 (25%), 40 compiled, 0 cached, 0 failed, 90s".into(),
        );
        // Longer than a start takes otherwise.
        active.started -= START_LIMIT * 2;
        assert_eq!(state(&mut active), preparing("Preparing shaders", 40, 160));
        active.started += START_LIMIT * 2;
        says(
            &active,
            "shaders: 160/160 (100%), 160 compiled, 0 cached, 0 failed, 300s".into(),
        );
        assert_eq!(state(&mut active), preparing("Starting the game", 0, 0));
        says(&active, frames("20:00:00.000000", 1, 0));
        assert_eq!(state(&mut active), PlayState::Running);
        assert_eq!(active.summary.metrics.real_fps, None);
        says(&active, frames("20:00:10.000000", 501, 2_500_000));
        assert_eq!(state(&mut active), PlayState::Running);
        let live = &active.summary.metrics;
        assert_eq!((live.real_fps, live.frame_ms), (Some(50.0), Some(20.0)));
        assert!(live.periodic_fps && live.generated_fps.is_none());

        // A minute at 50 FPS with one long frame, and a crash.
        let mut times: Vec<u64> = (0..3_000).map(|frame| frame * 20_000).collect();
        times.push(times[2_999] + 100_000);
        let clip = root.path().join("play-1-0.pvlight");
        fs::write(&clip, capture(&times)).unwrap();
        let record = root.path().join("1.json");
        fs::write(
            &record,
            r#"{"outcome":"device_lost","cause":"gpu_memory","exit_code":3}"#,
        )
        .unwrap();
        says(&active, format!("Performance capture: {}", clip.display()));
        says(&active, format!("run record: {}", record.display()));
        active.child().kill().unwrap();
        ends(&mut active);
        assert_eq!(active.summary.outcome, "Failed");
        let reason = active.summary.explanation.as_deref().unwrap();
        assert!(reason.starts_with("The graphics card ran out"), "{reason}");
        let metrics = &active.summary.metrics;
        assert_eq!(
            (metrics.real_fps, metrics.frame_ms),
            (Some(50.0), Some(20.0))
        );
        assert_eq!(metrics.frame_stats.samples, 3_000);
        assert_eq!(metrics.frame_stats.hitches, Some(1));
        assert!(metrics.frame_stats.low_one.is_some_and(|fps| fps < 50.0));

        drop(active);

        // The user leaves the game; its exit status alone would say it failed.
        for (outcome, shown) in [("exited", "Completed"), ("interrupted", "Stopped")] {
            let mut active = start(root.path(), "exit 130");
            fs::write(
                &record,
                format!(r#"{{"outcome":"{outcome}","exit_code":130}}"#),
            )
            .unwrap();
            says(&active, format!("run record: {}", record.display()));
            ends(&mut active);
            assert_eq!(active.summary.outcome, shown);
            assert_eq!(active.summary.explanation, None);
        }
        // PengVIn itself was killed and left no record.
        let mut active = start(root.path(), "kill -SEGV $$");
        ends(&mut active);
        assert_eq!(active.summary.outcome, "Failed");
        assert!(
            active
                .summary
                .explanation
                .unwrap()
                .contains("invalid memory")
        );
    }

    #[test]
    #[ignore = "reads a real PengVIn output; set VI_TEST_PENGVIN_OUTPUT to the file"]
    fn a_real_native_session_gives_numbers() {
        let file = std::env::var_os("VI_TEST_PENGVIN_OUTPUT").unwrap();
        let mut stream = Stream {
            parser: telemetry::Parser::Pengvin,
            ..Stream::default()
        };
        let mut shaders = 0;
        let mut live = vec![];
        for line in fs::read(file).unwrap().split(|byte| *byte == b'\n') {
            stream.push(clean_line(line));
            shaders += usize::from(stream.progress.is_some());
            if let Some((_, report)) = stream.report.take() {
                live.push(report);
            }
        }
        let metrics = stream.session_metrics();
        println!(
            "{shaders} lines with shader progress, {} reports",
            live.len()
        );
        for report in live.iter().step_by(live.len().div_ceil(12).max(1)) {
            println!("{report:?}");
        }
        println!(
            "FPS {:?}, generated {:?}, frame {:?} ms, lows {:?} {:?}, ended {:?}",
            metrics.real_fps,
            metrics.generated_fps,
            metrics.frame_ms,
            metrics.frame_stats.low_one,
            metrics.frame_stats.low_tenth,
            stream.pengvin.ended()
        );
        assert!(stream.pengvin.shown() && metrics.real_fps.is_some());
    }

    #[test]
    fn process_rules_never_match_outside_declared_roots() {
        let unrooted = ProcessRules {
            conflict: vec!["bash".into()],
            game: Some("main".into()),
            roots: vec![],
        };
        assert!(!owned_by(
            Path::new("/proc/self"),
            &["/usr/bin/bash"],
            &unrooted
        ));
        let rooted = ProcessRules {
            roots: vec![PathBuf::from("/")],
            ..ProcessRules::default()
        };
        assert!(owned_by(
            Path::new("/proc/self"),
            &["/usr/bin/bash"],
            &rooted
        ));
    }

    #[test]
    fn child_crash_records_the_signal_and_releases_the_lease_on_cleanup() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "kill -KILL $$");
        active.child().wait().unwrap();
        assert!(active.poll().unwrap());
        assert_eq!(active.summary.outcome, "Failed");
        assert!(
            active
                .summary
                .explanation
                .as_deref()
                .unwrap()
                .contains("signal")
        );
        assert!(idle_locks(root.path(), true, &ProcessRules::default()).is_err());
        drop(active);
        assert!(idle_locks(root.path(), true, &ProcessRules::default()).is_ok());
    }

    #[test]
    fn stubborn_child_is_signaled_gracefully_before_escalation() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "trap '' TERM; touch ready; exec sleep 5");
        for _ in 0..100 {
            if root.path().join("ready").is_file() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(root.path().join("ready").is_file());
        active.stop().unwrap();
        assert!(!active.poll().unwrap());
        assert!(active.child().try_wait().unwrap().is_none());
        active.stopping = Some(Instant::now() - active.stop_grace);
        active.poll().unwrap();
        assert_eq!(active.child().wait().unwrap().signal(), Some(libc::SIGKILL));
        assert!(active.poll().unwrap());
        assert_eq!(active.summary.outcome, "Stopped");
    }

    #[test]
    fn a_live_child_is_running_even_without_a_discovered_scope() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "exec sleep 30");
        active.summary.synthetic = false;
        assert!(!active.poll().unwrap());
        assert_eq!(active.summary.outcome, "Running");
        active.child().kill().unwrap();
        active.child().wait().unwrap();
    }

    #[test]
    fn stopping_immediately_after_spawn_is_idempotent_and_reaches_stopped() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "trap 'exit 0' TERM; sleep 30");
        active.stop().unwrap();
        active.stop().unwrap();
        assert_eq!(active.summary.outcome, "Stopping");
        // Bash loses a signal that arrives while it starts `sleep`; then the
        // stop goes on after the grace period.
        for _ in 0..1500 {
            if active.poll().unwrap() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(active.summary.outcome, "Stopped");
    }

    #[test]
    fn descendants_left_by_the_leader_are_terminated_before_the_session_finishes() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "sleep 30 & exit 0");
        active.summary.synthetic = false;
        active.descendant_grace = Duration::from_millis(20);
        active.stop_grace = Duration::from_millis(50);
        // The leader exits immediately; the background `sleep` stays in the
        // same process group. The first poll must not finalise the session.
        for _ in 0..100 {
            if active.child().try_wait().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        if active.child().try_wait().unwrap().is_none() {
            active.child().kill().unwrap();
            active.child().wait().unwrap();
            return;
        }
        let first = active.poll().unwrap();
        assert!(!first, "session finished with a descendant still running");
        let mut finished = false;
        for _ in 0..200 {
            if active.poll().unwrap() {
                finished = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(finished, "the descendant was not drained");
    }

    #[test]
    fn scope_escalation_sends_sigkill_and_is_not_watchdog_gated() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls");
        let tool = dir.path().join("systemctl");
        crate::tools::tests::program(
            &tool,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
                log.display()
            ),
        );
        let tools = Tools::new([("systemctl".to_owned(), tool)].into());
        stop_scope(&tools, "run-fixture.scope", true).unwrap();
        stop_scope(&tools, "run-fixture.scope", false).unwrap();
        let calls = fs::read_to_string(&log).unwrap();
        let calls: Vec<_> = calls.lines().collect();
        assert!(
            calls[0].contains("SIGKILL") && calls[0].contains("--no-block"),
            "{}",
            calls[0]
        );
        assert!(calls[1].contains("stop") && !calls[1].contains("SIGKILL"));
    }

    #[test]
    fn the_watchdog_dry_run_requires_two_spaced_samples_above_each_threshold() {
        let start = Instant::now();
        let mut watchdog = CnfWatchdog::default();
        let below = Metrics {
            host_available: Some(2048 * MIB),
            gtt_bytes: Some(7680 * MIB),
            ..Metrics::default()
        };
        for step in 0..5 {
            assert!(
                watchdog
                    .sample(start + Duration::from_secs(step * 5), &below)
                    .is_none()
            );
        }
        let low_host = Metrics {
            host_available: Some(2047 * MIB),
            ..Metrics::default()
        };
        assert!(
            watchdog
                .sample(start + Duration::from_secs(25), &low_host)
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(30), &low_host)
                .is_some()
        );
        // A clean sample resets the streak.
        assert!(
            watchdog
                .sample(start + Duration::from_secs(35), &below)
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(40), &low_host)
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(45), &low_host)
                .is_some()
        );
    }

    #[test]
    fn cnf_watchdog_uses_two_spaced_critical_samples_and_resets() {
        let start = Instant::now();
        let mut watchdog = CnfWatchdog::default();
        let gtt = Metrics {
            gtt_bytes: Some(7681 * MIB),
            ..Metrics::default()
        };
        assert!(watchdog.sample(start, &gtt).is_none());
        assert!(
            watchdog
                .sample(start + Duration::from_secs(1), &gtt)
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(5), &Metrics::default())
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(10), &gtt)
                .is_none()
        );
        assert!(
            watchdog
                .sample(start + Duration::from_secs(15), &gtt)
                .is_some()
        );
        assert!(
            cnf_memory_warning(&Metrics {
                host_available: Some(4095 * MIB),
                ..Metrics::default()
            })
            .is_some()
        );
    }

    /// The scope warning keeps larp's 3 GiB headroom below the scope's own
    /// limit: 19 GiB under larp's 22G, 23 GiB under PengVIn's 26G.
    #[test]
    fn the_scope_memory_warning_follows_the_scope_limit() {
        let gib = 1024 * MIB;
        let at = |ram: u64, limit: Option<u64>| {
            cnf_memory_warning(&Metrics {
                ram_bytes: Some(ram),
                ram_limit: limit,
                ..Metrics::default()
            })
        };
        assert_eq!(at(19 * gib, Some(22 * gib)), None);
        assert_eq!(
            at(19 * gib + 1, Some(22 * gib)).as_deref(),
            Some("Runtime scope memory is above 19 GiB")
        );
        assert_eq!(at(22 * gib, Some(26 * gib)), None);
        assert_eq!(
            at(23 * gib + 1, Some(26 * gib)).as_deref(),
            Some("Runtime scope memory is above 23 GiB")
        );
        // No limit ("max" does not parse) or an implausibly small one.
        assert!(at(19 * gib + 1, None).is_some());
        assert!(at(19 * gib + 1, Some(4 * gib)).is_some());
        assert_eq!(at(18 * gib, None), None);
    }

    /// The CNF launchers name their scope so their next start can tell a
    /// stop on request from a crash; such a scope is the session's too.
    #[test]
    fn named_transient_scopes_are_recognised() {
        for unit in [
            "run-r3f1c.scope",
            "run-p1234-i5678.scope",
            "cnf-stable-3-20261219-053950-244771.scope",
            "cnf-stable-4-20261220-101500-4242.scope",
            "cnf_stable.4.scope",
        ] {
            assert!(scope_unit(unit), "{unit}");
        }
        for unit in [
            ".scope",
            "run-x.service",
            "app-dev.vilauncher.desktop@1.service",
            "cnf stable.scope",
            "cnf/stable.scope",
            "cnf-\\x2d.scope",
            "run-x.scope.d",
        ] {
            assert!(!scope_unit(unit), "{unit}");
        }
    }

    #[test]
    fn runtime_messages_survive_a_flood_of_present_timing() {
        let mut stream = Stream {
            parser: telemetry::Parser::Cnf,
            ..Stream::default()
        };
        stream.push("ERROR runtime: DXGI_ERROR_DEVICE_REMOVED".into());
        for n in 0..(MAX_LOGS * 3) {
            stream.push(format!(
                "INFO larp_bench::present: present_timing frame={n} interval_us=16000 draws=8"
            ));
        }
        assert_eq!(stream.logs.len(), MAX_LOGS);
        assert!(
            !stream
                .logs
                .iter()
                .any(|line| line.contains("DEVICE_REMOVED"))
        );
        assert_eq!(
            stream.events.iter().collect::<Vec<_>>(),
            ["ERROR runtime: DXGI_ERROR_DEVICE_REMOVED"]
        );
    }

    #[test]
    fn cnf_presents_do_not_imply_generated_fps() {
        let mut stream = Stream {
            parser: telemetry::Parser::Cnf,
            ..Stream::default()
        };
        for n in 0..6 {
            stream.push(format!(
                "INFO larp_bench::present: present_timing frame={n} interval_us=16000 draws=8"
            ));
        }
        assert_eq!(stream.metrics.real_fps, Some(62.5));
        assert_eq!(stream.metrics.generated_fps, None);
        assert!(Progress::parse("VI_PROGRESS 8 4 broken").is_none());
    }

    #[test]
    fn the_wrapper_network_report_is_read_from_the_log() {
        let open = |reason: &str| NetworkAccess {
            state: "open".into(),
            reason: Some(reason.into()),
        };
        assert_eq!(
            NetworkAccess::parse("VI_NETWORK open no-bubblewrap"),
            Some(open("no-bubblewrap"))
        );
        assert_eq!(
            NetworkAccess::parse("VI_NETWORK blocked").map(|n| n.state),
            Some("blocked".into())
        );
        for line in [
            "VI_NETWORK open",
            "VI_NETWORK blocked setup",
            "VI_NETWORK open somewhere-else",
            "VI_NETWORK open setup extra",
            "game: VI_NETWORK blocked",
        ] {
            assert_eq!(NetworkAccess::parse(line), None, "{line}");
        }
        let mut stream = Stream::default();
        stream.push("VI_NETWORK open setup".into());
        stream.push("VI_NETWORK open no-namespace".into());
        assert_eq!(stream.network, Some(open("no-namespace")));
    }

    #[test]
    fn a_wrapper_can_say_why_it_did_not_start_the_runtime() {
        let root = tempfile::tempdir().unwrap();
        let mut active = synthetic_session(root.path(), "exit 20");
        active.summary.synthetic = false;
        let said = "VI_FAILURE Close it first.\u{7}".into();
        active.stream.lock().unwrap().push(said);
        active.child().wait().unwrap();
        while !active.poll().unwrap() {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(active.summary.outcome, "Failed");
        assert_eq!(
            active.summary.explanation.as_deref(),
            Some("Close it first.")
        );
        for line in ["VI_FAILURE ", "game: VI_FAILURE no", "VI_FAILURES no"] {
            assert_eq!(told_failure(line), None, "{line}");
        }
        assert_eq!(
            told_failure(&format!("VI_FAILURE {}", "a".repeat(5_000)))
                .unwrap()
                .len(),
            400
        );
    }

    #[test]
    fn periodic_fps_fills_missing_present_rate_without_inventing_hitches() {
        let mut stream = Stream {
            parser: telemetry::Parser::Cnf,
            ..Stream::default()
        };
        stream.push("INFO larp_gpu::host: 42.0 fps, 23.8 ms/frame (3.4 ms preparing: copies 0.1 ms 0.2 MB; 0.5 ms on the GPU)".into());
        let metrics = stream.live_metrics();
        assert_eq!(metrics.real_fps, Some(42.0));
        assert_eq!(metrics.cpu_prep_ms, Some(3.4));
        assert!(metrics.periodic_fps);
        assert!(metrics.generated_fps.is_none());
        assert!(metrics.total_hitches.is_none());
        for n in 0..8 {
            let interval = if n == 4 { 65_000 } else { 16_000 };
            stream.push(format!(
                "INFO larp_bench::present: present_timing frame={n} interval_us={interval}"
            ));
        }
        let metrics = stream.live_metrics();
        assert!(!metrics.periodic_fps);
        assert_eq!(metrics.total_hitches, Some(1));
        assert_eq!(stream.trace.hitches[0].frame_us, 65_000);
    }

    #[test]
    fn graceful_signal_only_stops_the_owned_group() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ready");
        let done = dir.path().join("graceful");
        let mut unrelated = Command::new("sleep")
            .arg("8")
            .process_group(0)
            .spawn()
            .unwrap();
        let mut owned = Command::new("bash")
            .args([
                "-c",
                "trap 'touch \"$2\"; exit 0' TERM; touch \"$1\"; while :; do sleep .05; done",
                "fixture",
            ])
            .arg(&marker)
            .arg(&done)
            .process_group(0)
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..50 {
            if marker.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let ready = marker.exists();
        signal_group(owned.id(), libc::SIGTERM).unwrap();
        let completed = owned.wait().unwrap().success();
        let unrelated_running = unrelated.try_wait().unwrap().is_none();
        if unrelated_running {
            unrelated.kill().unwrap();
        }
        unrelated.wait().unwrap();
        assert!(ready && completed && done.is_file() && unrelated_running);
    }

    #[test]
    fn pressure_and_failure_messages_require_evidence() {
        let memory = Metrics {
            vram_bytes: Some(95),
            vram_total: Some(100),
            ..Metrics::default()
        };
        assert_eq!(
            memory_pressure(&memory, "").as_deref(),
            Some("GPU memory is nearing its device limit")
        );
        assert!(memory_pressure(&Metrics::default(), "full avg10=1.30 avg60=0.00").is_some());
        assert_eq!(event_count("oom 5\noom_kill 1\n", "oom_kill"), 1);
        assert!(failure_reason(true, Some(137), None, &[]).contains("out of memory"));
        assert!(!failure_reason(false, Some(137), None, &[]).contains("out of memory"));
        assert!(
            failure_reason(false, Some(1), None, &["VK_ERROR_DEVICE_LOST".into()])
                .contains("graphics device")
        );
    }

    #[test]
    fn metrics_keep_generated_rate_separate_and_require_evidence() {
        let mut stream = Stream::default();
        for _ in 0..5 {
            stream.push("present timing rendered=1 status=0 interval_us=16000".into());
        }
        assert!(stream.metrics.real_fps.is_none());
        for count in 0..5 {
            stream.push(clean_line(b"\x1b[3mpresent timing\x1b[0m rendered=1 status=0 interval_us=Some(8000) generated=100 kind=real"));
            stream.push(format!(
                "present timing rendered=1 status=0 interval_us=Some(8000) generated={} kind=gen",
                101 + count
            ));
        }
        assert_eq!(stream.metrics.real_fps, Some(62.5));
        assert_eq!(stream.metrics.generated_fps, Some(62.5));
        assert_eq!(stream.metrics.frame_ms, Some(16.0));
    }

    #[test]
    fn session_documents_version_legacy_arrays_and_reject_newer_schemas() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("sessions.json");
        fs::write(&path, b"[]").unwrap();
        let legacy = read_sessions(&path).unwrap().unwrap();
        assert_eq!(legacy.version, 1);
        assert!(legacy.sessions.is_empty());

        let newer = format!(r#"{{"version":{},"sessions":[]}}"#, SESSIONS_VERSION + 1);
        fs::write(&path, &newer).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(
            read_sessions(&path)
                .err()
                .unwrap()
                .contains("supports up to")
        );
        assert_eq!(fs::read(&path).unwrap(), before);

        fs::write(&path, b"{\"version\":2}").unwrap();
        assert!(read_sessions(&path).is_err());
        fs::write(&path, b"{ not json").unwrap();
        let before = fs::read(&path).unwrap();
        assert!(
            read_sessions(&path)
                .err()
                .unwrap()
                .contains("was not changed")
        );
        assert_eq!(fs::read(&path).unwrap(), before);

        write_sessions_document(
            &path,
            &SessionsDocument {
                version: SESSIONS_VERSION,
                sessions: vec![],
                extra: Default::default(),
            },
        )
        .unwrap();
        let saved: serde_json::Value = storage::json(&path).unwrap();
        assert_eq!(saved["version"], serde_json::json!(SESSIONS_VERSION));
    }
}
