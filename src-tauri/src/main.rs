mod adapters;
mod after;
mod ahead;
mod archive;
mod build_tools;
mod cancel;
mod capabilities;
mod commands;
mod contract;
mod controller;
mod coordination;
mod data_migration;
mod descriptor_check;
mod engine;
mod execution;
mod folders;
mod game_folder;
mod gpu;
mod host;
mod host_config;
mod importer;
mod installations;
mod instance;
mod known;
mod launcher_install;
mod launcher_update;
mod layout;
mod migration;
mod mod_contract;
mod mods;
mod needs;
mod packages;
mod paths;
mod pengvin;
mod pengvin_build;
mod pengvin_log;
mod platform;
mod play_state;
mod preflight;
mod radicle;
mod recommend;
mod registry;
mod research;
mod runtime_build;
mod runtime_install;
mod runtime_kept;
mod runtime_list;
mod runtime_profile;
mod runtime_remove;
mod runtime_source;
mod runtime_versions;
mod screen;
mod session;
mod shortcuts;
mod sidecar;
mod staging;
mod steam;
mod storage;
mod telemetry;
mod tools;
mod transaction;
mod tray;

use adapters::{Adapter, Settings};
use after::After;
use ahead::Ahead;
use capabilities::{Capability, HostCapabilities};
use execution::ExecutionMode;
use gpu::GpuDevice;
use host_config::HostConfig;
use instance::Request;
use mod_contract::LoadedMods;
use mods::suspects::Suspects;
use paths::AppPaths;
use play_state::{Failure, Fix, Obstacles, PlayState, Start, Starting};
use registry::{Registry, Runtime, Trust};
use runtime_install::Progress;
use serde::{Deserialize, Serialize};
use session::{Active, LaunchContext, LaunchKind, Summary};
use shortcuts::Shortcuts;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};
use tools::Tools;

pub(crate) type App = Arc<Mutex<Engine>>;
type Result<T> = std::result::Result<T, String>;
const SNAPSHOT_LIMITS: [u32; 5] = [3, 5, 10, 20, 50];
const DEFAULT_SNAPSHOT_LIMIT: u32 = 10;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Preferences {
    pub(crate) selected: String,
    /// Settings of each runtime's active installation. Stored with the
    /// installation records; kept here for the frontend.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) settings: BTreeMap<String, Settings>,
    /// Automatic pre-session snapshots kept per save profile. `None` means the default.
    pub(crate) snapshot_limit: Option<u32>,
    /// Back the saves up after a session too. `None` means the default, which
    /// is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) backup_after: Option<bool>,
    /// Keep the screen awake during gameplay. `None` means the default, which is on.
    pub(crate) keep_awake: Option<bool>,
    /// Hold the performance power profile during gameplay. Off unless chosen.
    pub(crate) performance_profile: bool,
    /// Launcher-owned memory watchdog. `None` keeps the runtime default;
    /// `Some(false)` disables it for runtimes that support the toggle.
    #[serde(default)]
    pub(crate) watchdog_enabled: Option<bool>,
    /// First-launch setup has been completed or explicitly skipped.
    #[serde(default)]
    pub(crate) onboarded: bool,
    /// Play loads the active mod profile when it has enabled mods. `None`
    /// means the default, which is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) play_with_mods: Option<bool>,
    /// *Not now* on Play, per save profile: when the saves that were offered
    /// to it had been written. Later ones are offered again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) declined_saves: BTreeMap<String, u64>,
    /// The whole screen with large text. `None` means the default, which is
    /// on in Steam's gaming mode only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) full_screen: Option<bool>,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, serde_json::Value>,
}

impl Preferences {
    fn snapshot_limit(&self) -> u32 {
        self.snapshot_limit
            .filter(|limit| SNAPSHOT_LIMITS.contains(limit))
            .unwrap_or(DEFAULT_SNAPSHOT_LIMIT)
    }

    fn is_full_screen(&self) -> bool {
        self.full_screen
            .unwrap_or_else(|| screen::is_gaming_mode(|name| std::env::var(name).ok()))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Setup<'a> {
    version: u32,
    mock: bool,
    dev_tools: bool,
    prefs: &'a Preferences,
    runtimes: Vec<registry::RuntimeSummary<'a>>,
    installations: Vec<registry::InstallationView>,
    /// Installation records whose folder was not found. Kept, never deleted.
    detached: Vec<registry::DetachedView>,
    missing_active: Vec<registry::MissingActive>,
    /// Removed by the user and still in their folders.
    removed: Vec<registry::RemovedView>,
    health: Vec<Capability>,
    gpu_name: Option<String>,
    recommendation: recommend::Recommendation,
    runtime_root: String,
    runtime_roots: Vec<String>,
    game_directory: String,
    execution: ExecutionMode,
    needs_setup: bool,
    legacy_data: Option<String>,
    snapshot_limit: u32,
    snapshot_limits: [u32; 5],
    backup_after: bool,
    keep_awake: bool,
    keep_awake_available: bool,
    performance_profile: bool,
    performance_available: bool,
    watchdog_enabled: bool,
    play_with_mods: bool,
    full_screen: bool,
    /// Why this host is outside the supported configuration, when it is.
    unsupported_host: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    game_pid: Option<u32>,
    active: Option<Summary>,
    history: Vec<Summary>,
    logs: Vec<String>,
    external: Option<String>,
    notice: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
    runtime: Vec<String>,
    isolated: bool,
    /// Saves from another profile can be added here (see
    /// [`adapters::Adapter::receives_saves`]).
    accepts_saves: bool,
    /// The saves of a mod profile, kept apart from vanilla saves.
    modded: bool,
    available: bool,
    inventory: Option<storage::Inventory>,
    newest_save: Option<u64>,
}

/// One mod profile's saves (see [`Engine::modded_saves`]).
struct ModdedSaves<'a> {
    /// The save profile its backups use.
    id: String,
    path: PathBuf,
    runtime: &'a Runtime,
    mod_profile: String,
}

pub(crate) struct Engine {
    home: PathBuf,
    game_directory: PathBuf,
    runtime_roots: Vec<PathBuf>,
    data: PathBuf,
    config: PathBuf,
    mock: bool,
    /// Developer research and build tooling is available only here.
    dev: bool,
    tools: Tools,
    gpu: Option<GpuDevice>,
    capabilities: HostCapabilities,
    /// The Proton chosen in Settings, instead of the one that suits a runtime.
    proton: Option<PathBuf>,
    execution: ExecutionMode,
    registry: Registry,
    adapters: Vec<Runtime>,
    prefs: Preferences,
    status: Status,
    active: Option<Active>,
    external_at: Instant,
    operation: Arc<AtomicBool>,
    ahead: Ahead,
    after: After,
    /// Shader cache walks by adapter ID, dropped whenever a session ends.
    cache_details: BTreeMap<String, (Instant, Option<preflight::CacheDetails>)>,
    /// What keeps the runtime with this ID from starting, and when that was
    /// looked at.
    obstacle: Option<(Instant, String, Option<PlayState>)>,
    failure: Option<Failure>,
    /// Desktop notifications waiting for the monitor thread, as (title, body).
    notifications: Vec<(String, String)>,
    /// Screen and power profile holds for the active gameplay session.
    holds: Option<host::Holds>,
    /// Test-only subscriber that records installation-change events.
    #[cfg(test)]
    event_recorder: Option<tests::EventRecorder>,
    /// Test-only modded launch contribution.
    #[cfg(test)]
    contribution: Option<tests::FixedContribution>,
    /// Test-only mod support, standing in for the compiled-in contracts,
    /// which are empty and unverified.
    #[cfg(test)]
    mod_support: Option<mod_contract::ModSupport>,
    /// The runtime a shortcut asked for, until the page takes it.
    asked: Option<String>,
    leave: Leave,
    _instance: storage::Lock,
}

/// A launcher that a shortcut started ends with the game, so that Steam sees
/// the end of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Leave {
    #[default]
    No,
    AfterSession,
    Now,
}

impl Leave {
    fn after(self, kind: LaunchKind, outcome: &str) -> Self {
        match self {
            Self::AfterSession if !kind.gameplay() => self,
            Self::AfterSession if outcome == "Completed" => Self::Now,
            // The page has something to say, or the user is on it.
            _ => Self::No,
        }
    }
}

/// Which mutable state a gameplay session uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SessionKind {
    /// The installation's own saves and caches.
    #[default]
    Vanilla,
    /// The selected mod profile's deployment and separate modded state.
    Modded,
}

fn record_mock_benchmark(result: &Path, session: &Summary) -> Result<()> {
    storage::private_dir(result).map_err(err)?;
    storage::write_json(&result.join("result.json"), &serde_json::json!({
        "valid": true, "variant": "Synthetic measured", "workload": "synthetic",
        "request": { "backend": "offscreen", "pacing": "title", "profile": "mock",
            "exe_sha256": "synthetic-build", "cache_set": "mock", "measure_s": session.seconds },
        "measurement": { "reported_fps": session.metrics.real_fps, "fps_source": "synthetic",
            "frame_times": { "one_percent_low_fps": session.metrics.frame_stats.low_one,
                "point_one_percent_low_fps": session.metrics.frame_stats.low_tenth },
            "hitches": { "ge50_ms": session.metrics.frame_stats.hitches } }
    })).map_err(err)
}

fn write_mock_benchmarks(fixture: &Path) -> Result<()> {
    for (name, variant, fps) in [
        ("20261206-120000-mock-quality", "Synthetic quality", 61.8),
        ("20261206-120100-mock-balanced", "Synthetic balanced", 69.6),
    ] {
        let run = fixture.join("victory-bench/runs").join(name);
        if run.exists() {
            continue;
        }
        storage::private_dir(&run).map_err(err)?;
        storage::write_json(
            &run.join("result.json"),
            &serde_json::json!({
                "valid": true, "variant": variant, "workload": "synthetic",
                "request": { "backend": "offscreen", "pacing": "title", "profile": "mock",
                    "exe_sha256": "synthetic-build", "cache_set": "mock", "measure_s": 12 },
                "measurement": { "reported_fps": fps, "fps_source": "synthetic",
                    "frame_times": { "one_percent_low_fps": fps * 0.84 } }
            }),
        )
        .map_err(err)?;
    }
    let cnf = fixture.join("cnf-eval/bench/runs/20261206-120200-mock-cnf");
    if !cnf.exists() {
        storage::private_dir(&cnf).map_err(err)?;
        storage::write_json(&cnf.join("summary.json"), &serde_json::json!({
            "preset": "Synthetic CNF", "segment_done": true, "errors": 0,
            "metrics": { "real_fps": 50.8, "low1_real_fps": 37.2, "ge50_ms": 4, "duration_s": 12 }
        })).map_err(err)?;
    }
    Ok(())
}

struct OperationLease {
    flag: Arc<AtomicBool>,
    ahead: Ahead,
    _locks: session::RuntimeLease,
}

impl Drop for OperationLease {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
        // Whatever it was may have changed what Play has to prepare.
        self.ahead.soon();
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Developer tooling stays available for the synthetic runtime and for an
/// explicit local opt-in. A packaged build never exposes research paths or the
/// source download/build pipeline by default.
fn development_mode(mock: bool) -> bool {
    mock || std::env::var_os("VI_LAUNCHER_DEV").is_some_and(|value| {
        value
            .to_str()
            .is_some_and(|value| value == "1" || value == "true")
    })
}

fn require_dev(state: &Engine) -> Result<()> {
    if state.dev {
        Ok(())
    } else {
        Err(
            "This is part of the development runtime workflow and is disabled in release builds. \
             Set VI_LAUNCHER_DEV=1 before starting Pierhead to enable it."
                .into(),
        )
    }
}

/// A window that does not fit its screen is no reason to stop.
fn report(result: tauri::Result<()>) {
    if let Err(error) = result {
        eprintln!("Could not fit the window to the screen: {error}");
    }
}

/// Actionable startup text for data loading or migration failures. It is shown
/// in a native dialog and written to stderr. Runtime installations, game files
/// and save profiles are outside this path and are never modified.
fn startup_failure_message(error: &str, data: &Path) -> String {
    // host.json problems are not data migration problems; their own text
    // already names the file and the recovery.
    if error.contains(crate::paths::HOST_CONFIG) && !error.to_ascii_lowercase().contains("migrat") {
        return format!(
            "Pierhead could not read its host settings.\n\n{error}\n\n\
             After fixing or moving the file, start Pierhead again.\n\n\
             Runtime installations, game files and saves were not modified."
        );
    }
    let migration = [
        "migration",
        "schema",
        "data-version",
        "journal",
        "was not changed",
        "supports up to",
        "newer",
    ]
    .iter()
    .any(|needle| error.to_ascii_lowercase().contains(needle));
    if !migration {
        return format!(
            "Pierhead could not start.\n\n{error}\n\n\
             Close any other running Pierhead instance and try again. If the problem persists, \
             start Pierhead from a terminal to see the full message.\n\n\
             Runtime installations, game files and saves were not modified."
        );
    }
    format!(
        "Pierhead stopped while preparing its saved data.\n\n\
         {error}\n\n\
         Recovery:\n\
         - Do not delete {migrations} or its pending.json journal.\n\
         - The original bytes of migrated documents are in the latest from-*-to-* backup.\n\
         - Repair the named file, or restore it from that backup, then start Pierhead again.\n\
         - If the error says the data was written by a newer Pierhead, update Pierhead. \
         Older releases do not read newer data; downgrading requires restoring the pre-migration backup.\n\n\
         Runtime installations, game files and saves were not modified.",
        migrations = data.join("migrations").display()
    )
}

#[cfg(test)]
thread_local! {
    /// Lets tests fail an import just before its state is saved.
    static IMPORT_FAULT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn engine<'a>(app: &'a App) -> Result<MutexGuard<'a, Engine>> {
    app.lock().map_err(|_| "Launcher state unavailable".into())
}

fn run_legacy_import(source: &Path) -> Result<()> {
    let home = crate::platform::home_dir().ok_or("Cannot determine the home directory")?;
    let paths = AppPaths::resolve(&home, false);
    storage::private_dir(&paths.data).map_err(err)?;
    let _instance = storage::lock(&paths.data.join("instance.lock"))
        .map_err(|_| "Close the running Pierhead before importing old launcher data.".to_owned())?;
    data_migration::run(&paths)?;
    let host = HostConfig::load(&paths.host_config())?;
    let roots = host.runtime_roots(&home);
    let source_config = std::env::var_os("VI_LEGACY_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::platform::config_home(&home).join(crate::platform::APP_DIR));
    let report = importer::import(source, &paths.data, &source_config, &paths.config, &roots)?;
    // The importer copies historical documents as-is. Upgrade them now so the
    // command leaves a consistent dataset even if the GUI is started later.
    data_migration::run(&paths)?;
    println!("{}", serde_json::to_string_pretty(&report).map_err(err)?);
    Ok(())
}

fn run_mock_smoke() -> Result<()> {
    let root = tempfile::tempdir().map_err(err)?;
    let mut state = Engine::new(
        root.path().to_owned(),
        AppPaths::from_roots(root.path().join("config"), root.path().join("mock")),
        true,
    )?;
    state.launch(LaunchKind::Play)?;
    if state.launch(LaunchKind::Play).is_ok() {
        return Err("Concurrent launch succeeded".into());
    }
    if state.exclusive().is_ok() {
        return Err("Save or update operation was allowed during gameplay".into());
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        state.tick();
        if state
            .status
            .active
            .as_ref()
            .and_then(|active| active.metrics.real_fps)
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if state.status.logs.is_empty()
        || state
            .status
            .active
            .as_ref()
            .and_then(|a| a.metrics.real_fps)
            .is_none()
    {
        return Err("Synthetic worker did not produce live logs and FPS".into());
    }
    state
        .active
        .as_mut()
        .ok_or("Synthetic worker ended early")?
        .stop()?;
    while Instant::now() < deadline {
        state.tick();
        if state.active.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let last = state
        .status
        .history
        .first()
        .ok_or("Missing stopped session")?;
    if last.outcome != "Stopped" || !last.synthetic || last.exit_code != Some(0) {
        return Err("Synthetic session did not stop".into());
    }
    if !last.pre_session_backup {
        return Err("Missing synthetic pre-session backup".into());
    }
    for kind in [LaunchKind::Benchmark, LaunchKind::PrepareShaders] {
        state.launch(kind)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            state.tick();
            if state
                .status
                .active
                .as_ref()
                .is_some_and(|job| job.progress.is_some())
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err("Synthetic job did not publish progress".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        state.active.as_mut().unwrap().stop()?;
        while state.active.is_some() && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(40));
        }
        if state.active.is_some()
            || !state
                .status
                .history
                .first()
                .is_some_and(|job| job.kind == kind && job.outcome == "Stopped")
        {
            return Err("Synthetic job failed to cancel".into());
        }
    }
    drop(state);
    let restored = Engine::new(
        root.path().to_owned(),
        AppPaths::from_roots(root.path().join("config"), root.path().join("mock")),
        true,
    )?;
    if restored.status.history.len() != 3 {
        return Err("History did not persist".into());
    }
    let play = restored
        .status
        .history
        .iter()
        .find(|job| job.kind == LaunchKind::Play)
        .ok_or("Missing synthetic play history")?;
    if !play.has_trace || play.metrics.peaks.ram_bytes.is_none() {
        return Err("Synthetic monitoring peaks or time series did not persist".into());
    }
    let trace: telemetry::Trace =
        storage::json(&restored.data.join(format!("trace-{}.json", play.id))).map_err(err)?;
    if trace.samples.is_empty() {
        return Err("Synthetic monitoring time series is empty".into());
    }
    println!(
        "Synthetic play, backup, exclusive leases, telemetry, benchmarks, shader progress, cancellation and history passed."
    );
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--mock-task") => {
            session::mock_task(args.next().as_deref() == Some("benchmark"));
            return Ok(());
        }
        Some("--mock-worker") => {
            session::mock_worker(args.next().as_deref() == Some("1"));
            return Ok(());
        }
        Some("--mock-smoke") => return run_mock_smoke(),
        // An update asks this before the new version takes the old one's place.
        Some("--version") => {
            println!("Pierhead {}", launcher_update::INSTALLED);
            return Ok(());
        }
        Some("--validate-descriptor") => return descriptor_check::run(args),
        Some("--import-legacy") => {
            let source = args
                .next()
                .ok_or("--import-legacy needs a source data directory")?;
            run_legacy_import(Path::new(&source))?;
            return Ok(());
        }
        Some(host::HOLD_FLAG) => {
            host::hold_until_exit(&args.next().unwrap_or_default());
            return Ok(());
        }
        Some(instance::PLAY) => return open(Request::play(args.next())?),
        _ => {}
    }
    open(Request::Show)
}

/// Opens the launcher, or asks the one that is open.
fn open(request: Request) -> Result<()> {
    steam::step_out();
    let mock = std::env::var("VI_LAUNCHER_MOCK").as_deref() == Ok("1");
    if let Some(home) = platform::home_dir()
        && instance::hand_over(
            &session::runtime_dir(),
            &AppPaths::resolve(&home, mock).data,
            &request,
        )
    {
        return Ok(());
    }
    // Without it the launcher works as well, only not with a controller.
    let gate = controller::Gate::new()
        .inspect_err(|error| eprintln!("Controllers cannot be read: {error}"))
        .ok()
        .map(Arc::new);
    let opened = gate.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let home = app.path().home_dir()?;
            let paths = AppPaths::resolve(&home, mock);
            let data_root = paths.data.clone();
            known::open(data_root.join(known::FILE));
            let mut engine = match Engine::new(home, paths, mock) {
                Ok(mut engine) => {
                    let (_, problems) = engine.refresh_installed_runtimes();
                    for problem in problems {
                        eprintln!("Could not refresh the launch files of {problem}");
                    }
                    let homes = pengvin::Homes::of_user(&engine.home);
                    if let Err(problem) = engine.refresh_pengvin(&homes) {
                        eprintln!("Could not refresh the launch files of PengVIn: {problem}");
                    }
                    engine
                }
                Err(error) => {
                    let message = startup_failure_message(&error, &data_root);
                    eprintln!("{message}");
                    let handle = app.handle().clone();
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    // The dialog is dispatched through the event loop, so
                    // setup must return successfully and leave through the
                    // dialog's acknowledgement. Blocking here (or returning
                    // Err, which Tauri panics on) deadlocks before the message
                    // can be shown.
                    use tauri_plugin_dialog::DialogExt;
                    handle
                        .dialog()
                        .message(message)
                        .title("Pierhead cannot start")
                        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
                        .show(move |_| std::process::exit(1));
                    return Ok(());
                }
            };
            if let Request::Play(id) = request {
                engine.asked = Some(id);
                engine.leave = Leave::AfterSession;
            }
            if !mock {
                std::thread::spawn(engine.refresh_shortcuts());
            }
            let full_screen = engine.prefs.is_full_screen();
            let ahead = engine.ahead.clone();
            ahead.soon();
            let app_state = Arc::new(Mutex::new(engine));
            let prepares = Arc::downgrade(&app_state);
            std::thread::spawn(move || ahead.run(prepares));
            match instance::listen(&session::runtime_dir(), &data_root) {
                Ok(listener) => {
                    let asked = Arc::downgrade(&app_state);
                    let handle = app.handle().clone();
                    std::thread::spawn(move || {
                        instance::serve(&listener, &asked, move || {
                            tray::show(&handle);
                            let _ = handle.emit(instance::EVENT, ());
                        });
                    });
                }
                Err(error) => eprintln!("Other launchers cannot reach this one: {error}"),
            }
            let monitor = Arc::downgrade(&app_state);
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                while let Some(app_state) = monitor.upgrade() {
                    let mut leave = false;
                    let (delay, notifications, tools) = if let Ok(mut state) = app_state.lock() {
                        state.tick();
                        leave = state.leaves();
                        let delay = if state.active.is_some() { 250 } else { 1000 };
                        (
                            delay,
                            std::mem::take(&mut state.notifications),
                            state.tools.clone(),
                        )
                    } else {
                        (1000, vec![], Tools::default())
                    };
                    drop(app_state);
                    known::save();
                    if leave && let Some(window) = handle.get_webview_window("main") {
                        let _ = window.close();
                    }
                    // The in-app message already covers a launcher the player is looking at.
                    let focused = handle
                        .get_webview_window("main")
                        .and_then(|window| window.is_focused().ok())
                        .unwrap_or(false);
                    if !focused {
                        for (title, body) in notifications {
                            tray::notify(&tools, &title, &body);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(delay));
                }
            });
            app.manage(app_state);
            app.manage(Starting::default());
            tray::setup(app);
            if let Some(window) = app.get_webview_window("main") {
                if full_screen {
                    report(screen::set_large(&window, true));
                } else {
                    report(screen::fit(&window.as_ref().window()));
                }
            }
            if let Some(gate) = opened {
                let handle = app.handle().clone();
                let steam =
                    controller::Steam::new(session::steam_input(|name| std::env::var(name).ok()));
                std::thread::spawn(move || {
                    gate.watch(&steam, |signal| {
                        let _ = handle.emit(controller::EVENT, signal);
                    });
                });
            }
            Ok(())
        })
        .on_window_event(move |window, event| {
            // Now the desktop has put it on one of its screens.
            static SHOWN: std::sync::Once = std::sync::Once::new();
            match event {
                tauri::WindowEvent::Focused(focused) => {
                    if *focused {
                        SHOWN.call_once(|| report(screen::fit(window)));
                    }
                    if let Some(gate) = &gate {
                        gate.set(*focused);
                    }
                }
                tauri::WindowEvent::Resized(_) => report(screen::resized(window)),
                _ => {}
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Ok(mut state) = engine(window.state::<App>().inner())
                && (state.active.is_some() || state.operation.load(Ordering::Acquire))
            {
                api.prevent_close();
                state.status.notice = Some(
                    "Wait for the current operation or stop the session before closing Pierhead."
                        .into(),
                );
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::setup::setup_data,
            commands::setup::complete_setup,
            commands::setup::save_host_settings,
            commands::setup::validate_directory,
            commands::setup::protons,
            commands::setup::set_proton,
            commands::setup::set_full_screen,
            commands::updates::launcher_update_view,
            commands::updates::check_updates,
            commands::updates::launcher_update_settings,
            commands::updates::launcher_update_dismiss,
            commands::updates::install_launcher_update,
            commands::updates::restart_launcher,
            commands::updates::open_release_link,
            commands::setup::import_legacy_gui,
            commands::diagnostics::diagnostic_preview,
            tray::minimize_launcher,
            tray::window_control,
            tray::window_maximized,
            commands::runtimes::rescan_runtimes,
            commands::play::session_status,
            commands::play::session_trace,
            commands::play::session_log,
            commands::play::cnf_telemetry_sources,
            commands::play::cnf_telemetry_snapshot,
            commands::play::import_cnf_telemetry,
            commands::runtimes::select_runtime,
            commands::runtimes::accept_runtime,
            commands::setup::find_game,
            commands::setup::first_run,
            commands::runtimes::import_runtime,
            commands::runtimes::runtime_catalog,
            commands::runtimes::refresh_runtime_catalog,
            commands::runtimes::found_runtimes,
            commands::runtimes::use_found_runtime,
            commands::runtimes::open_runtime_folder,
            commands::runtimes::open_web_link,
            commands::runtimes::runtime_install_progress,
            commands::runtimes::install_runtime,
            commands::runtimes::delete_runtime,
            commands::runtimes::remove_runtime,
            commands::runtimes::asked_runtime,
            commands::runtimes::runtime_shortcuts,
            commands::runtimes::set_menu_entry,
            commands::runtimes::add_to_steam,
            commands::runtimes::remove_from_steam,
            commands::runtimes::restore_runtime,
            commands::runtimes::cancel_runtime_install,
            commands::runtimes::build_runtime,
            commands::runtimes::set_up_runtime,
            commands::runtimes::runtime_versions,
            commands::runtimes::go_back_runtime,
            commands::runtimes::set_runtime_stays,
            commands::runtimes::remove_previous_version,
            commands::runtimes::remove_build_files,
            commands::runtimes::select_installation,
            commands::runtimes::forget_installation,
            commands::runtimes::forget_missing_installation,
            mods::commands::mods_state,
            mods::commands::mods_catalogue,
            mods::commands::mods_refresh_catalogue,
            mods::commands::mods_refresh_pictures,
            mods::commands::mods_catalogue_entry,
            mods::commands::mods_picture,
            mods::commands::mods_offer,
            mods::commands::mods_updates,
            mods::commands::mods_all_updates,
            mods::commands::mods_accept_offer,
            mods::commands::mods_open_settings,
            mods::commands::mods_preview,
            mods::commands::mods_import,
            mods::commands::mods_remove_version,
            mods::commands::mods_verify_library,
            mods::commands::mods_edit,
            mods::commands::mods_consent_request,
            mods::commands::mods_grant_consent,
            mods::commands::mods_take_back,
            mods::commands::mods_share,
            mods::commands::mods_set,
            mods::commands::mods_accept_set,
            mods::commands::mods_revoke_consent,
            mods::commands::mods_adopt_profiles,
            mods::commands::mods_forget_detached,
            commands::play::save_settings,
            commands::play::launch,
            commands::play::stop,
            commands::play::gpu_capture,
            commands::saves::saves,
            commands::saves::create_backup,
            commands::saves::name_backup,
            commands::saves::plan_save_migration,
            commands::saves::migrate_saves,
            commands::saves::latest_saves,
            commands::saves::decline_latest_saves,
            commands::saves::plan_save_import,
            commands::saves::import_saves,
            commands::saves::inspect_backup,
            commands::saves::restore_backup,
            commands::saves::delete_backup,
            commands::play::preflight,
            commands::play::set_session_options,
            commands::play::set_play_with_mods,
            commands::play::set_watchdog,
            commands::saves::set_snapshot_limit,
            commands::saves::set_backup_after,
            commands::diagnostics::disk_usage,
            commands::diagnostics::saved_benchmarks,
            commands::diagnostics::saved_artifacts,
            commands::diagnostics::archive_recording,
            commands::diagnostics::export_report,
            commands::runtimes::relocate_installation,
        ])
        .run(tauri::generate_context!())
        .map_err(err)
}

#[cfg(test)]
mod tests;
