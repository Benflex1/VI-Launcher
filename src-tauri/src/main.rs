mod adapters;
mod research;
mod session;
mod storage;

use adapters::{Adapter, Settings};
use serde::{Deserialize, Serialize};
use session::{Active, LaunchKind, Summary};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{Manager, State};

type App = Arc<Mutex<Engine>>;
type Result<T> = std::result::Result<T, String>;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Preferences {
    selected: String,
    previous: Option<String>,
    settings: BTreeMap<String, Settings>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Setup<'a> {
    version: u32,
    mock: bool,
    prefs: &'a Preferences,
    runtimes: Vec<adapters::RuntimeView<'a>>,
    health: Vec<(&'static str, bool)>,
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
    available: bool,
    inventory: Option<storage::Inventory>,
}

struct Engine {
    home: PathBuf,
    games: PathBuf,
    data: PathBuf,
    mock: bool,
    adapters: Vec<Adapter>,
    prefs: Preferences,
    status: Status,
    active: Option<Active>,
    external_at: Instant,
    _instance: fs::File,
}

impl Engine {
    fn new(home: PathBuf, data: PathBuf, mock: bool) -> Result<Self> {
        storage::private_dir(&data).map_err(err)?;
        let instance = storage::lock(&data.join("instance.lock"))
            .map_err(|error| format!("Cannot acquire the launcher instance lock: {error}"))?;
        let games = if mock {
            let fixture = data.join("fixture");
            let save = fixture.join("mock-saves");
            storage::private_dir(&fixture).map_err(err)?;
            if !save.exists() {
                storage::private_dir(&save).map_err(err)?;
                fs::write(
                    save.join("synthetic-slot.txt"),
                    "VI Launcher save fixture\n",
                )
                .map_err(err)?;
            }
            fixture
        } else {
            home.join("Games")
        };
        let mut prefs: Preferences =
            storage::json(&data.join("preferences.json")).unwrap_or_default();
        let mut history: Vec<Summary> =
            storage::json(&data.join("sessions.json")).unwrap_or_default();
        history.truncate(50);
        let adapters = Self::detect(&games, mock, &mut prefs);
        Ok(Self {
            home,
            games,
            data,
            mock,
            adapters,
            prefs,
            active: None,
            external_at: Instant::now(),
            _instance: instance,
            status: Status {
                game_pid: None,
                active: None,
                history,
                logs: vec![],
                external: session::external_conflict(mock).map(str::to_owned),
                notice: None,
            },
        })
    }

    fn detect(games: &Path, mock: bool, prefs: &mut Preferences) -> Vec<Adapter> {
        let adapters: Vec<_> = adapters::roster(mock)
            .into_iter()
            .filter(|adapter| {
                mock || games.join(&adapter.wrapper).is_file()
                    || games.join(&adapter.binary).is_file()
            })
            .collect();
        for adapter in &adapters {
            if prefs
                .settings
                .get(&adapter.id)
                .is_none_or(|s| adapter.validate(s).is_err())
            {
                prefs
                    .settings
                    .insert(adapter.id.clone(), adapter.defaults());
            }
        }
        if !adapters.iter().any(|adapter| adapter.id == prefs.selected) {
            prefs.selected = adapters
                .first()
                .map_or_else(String::new, |adapter| adapter.id.clone());
        }
        adapters
    }

    fn adapter(&self, id: &str) -> Result<&Adapter> {
        self.adapters
            .iter()
            .find(|adapter| adapter.id == id)
            .ok_or("Unknown runtime".into())
    }

    fn profile(&self, id: &str) -> Result<PathBuf> {
        let adapter = self
            .adapters
            .iter()
            .find(|adapter| adapter.profile == id)
            .ok_or("Unknown save profile")?;
        storage::checked_dir(&self.games, Path::new(&adapter.save_path)).map_err(err)
    }

    fn tick(&mut self) {
        if let Some(active) = &mut self.active {
            let finished = match active.poll() {
                Ok(finished) => finished,
                Err(error) => {
                    self.status.notice = Some(format!("Session supervision error: {error}"));
                    false
                }
            };
            self.status.active = Some(active.summary.clone());
            self.status.game_pid = active.game_pid();
            self.status.logs = active.logs();
            if finished {
                let active = self.active.take().unwrap();
                self.status.active = None;
                self.status.game_pid = None;
                self.status.history.insert(0, active.summary);
                self.status.history.truncate(50);
                if let Err(error) =
                    storage::write_json(&self.data.join("sessions.json"), &self.status.history)
                {
                    self.status.notice = Some(format!("Cannot persist session history: {error}"));
                }
            }
        } else if self.external_at.elapsed() >= Duration::from_secs(2) {
            self.status.external = session::external_conflict(self.mock).map(str::to_owned);
            self.external_at = Instant::now();
        }
    }

    fn launch(&mut self, kind: LaunchKind) -> Result<()> {
        self.tick();
        if self.active.is_some() {
            return Err("A launcher session is already running".into());
        }
        let adapter = self.adapter(&self.prefs.selected)?;
        let settings = self
            .prefs
            .settings
            .get(&adapter.id)
            .ok_or("Runtime settings are unavailable")?;
        let active = Active::spawn(adapter, settings, kind, &self.games, &self.home, &self.data)?;
        self.status.active = Some(active.summary.clone());
        self.status.logs.clear();
        self.status.external = None;
        self.status.notice = None;
        self.active = Some(active);
        Ok(())
    }

    fn select(&mut self, id: String) -> Result<()> {
        self.adapter(&id)?;
        if self.active.is_some() {
            return Err("Stop the session before changing runtime".into());
        }
        if self.prefs.selected == id {
            return Ok(());
        }
        let previous = self.prefs.previous.clone();
        let old = std::mem::replace(&mut self.prefs.selected, id);
        self.prefs.previous = Some(old.clone());
        if let Err(error) = storage::write_json(&self.data.join("preferences.json"), &self.prefs) {
            self.prefs.selected = old;
            self.prefs.previous = previous;
            return Err(err(error));
        }
        Ok(())
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn engine<'a>(app: &'a App) -> Result<MutexGuard<'a, Engine>> {
    app.lock().map_err(|_| "Launcher state unavailable".into())
}

#[tauri::command]
fn setup_data(app: State<'_, App>) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    serde_json::to_value(Setup {
        version: adapters::CONTRACT_VERSION,
        mock: state.mock,
        prefs: &state.prefs,
        runtimes: state
            .adapters
            .iter()
            .map(|a| a.view(&state.games))
            .collect(),
        health: if state.mock {
            vec![("Synthetic adapter", true)]
        } else {
            session::host_checks()
        },
    })
    .map_err(err)
}

#[tauri::command]
fn rescan_runtimes(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before rescanning runtimes".into());
    }
    let Engine {
        games,
        mock,
        prefs,
        adapters,
        ..
    } = &mut *state;
    *adapters = Engine::detect(games, *mock, prefs);
    Ok(())
}

#[tauri::command]
fn session_status(app: State<'_, App>) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    serde_json::to_value(&state.status).map_err(err)
}

#[tauri::command]
fn select_runtime(app: State<'_, App>, id: String) -> Result<()> {
    engine(&app)?.select(id)
}

#[tauri::command]
fn rollback_runtime(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state
        .prefs
        .previous
        .clone()
        .ok_or("There is no previous runtime selection")?;
    if let Some(error) = state.adapter(&previous)?.view(&state.games).launch_issue {
        return Err(error);
    }
    state.select(previous)
}

#[tauri::command]
fn save_settings(app: State<'_, App>, id: String, settings: Settings) -> Result<()> {
    let mut state = engine(&app)?;
    state.adapter(&id)?.validate(&settings)?;
    let previous = state.prefs.settings.insert(id.clone(), settings);
    if let Err(error) = storage::write_json(&state.data.join("preferences.json"), &state.prefs) {
        if let Some(previous) = previous {
            state.prefs.settings.insert(id, previous);
        }
        return Err(err(error));
    }
    Ok(())
}

#[tauri::command]
fn launch(app: State<'_, App>, kind: LaunchKind) -> Result<()> {
    engine(&app)?.launch(kind)
}

#[tauri::command]
fn stop(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    state
        .active
        .as_mut()
        .ok_or("There is no session to stop")?
        .stop()
}

#[tauri::command]
fn gpu_capture(app: State<'_, App>) -> Result<()> {
    let state = engine(&app)?;
    state
        .active
        .as_ref()
        .ok_or("There is no capture session")?
        .trigger_capture(&state.games)
}

#[tauri::command]
fn saves(app: State<'_, App>) -> Result<(Vec<Profile>, Vec<storage::Backup>)> {
    let state = engine(&app)?;
    let mut seen = BTreeSet::new();
    let profiles = state
        .adapters
        .iter()
        .filter(|a| seen.insert(a.profile.as_str()))
        .map(|a| {
            let path = state.profile(&a.profile).ok();
            Profile {
                id: a.profile.clone(),
                runtime: state
                    .adapters
                    .iter()
                    .filter(|build| build.profile == a.profile)
                    .map(|build| build.name.clone())
                    .collect(),
                isolated: a.profile == "victory-hwrt" || state.mock,
                available: path.is_some(),
                inventory: path.and_then(|path| storage::inventory(&path).ok()),
            }
        })
        .collect();
    Ok((profiles, storage::backups(&state.data)))
}

fn save_operation<T: Send + 'static>(
    app: &App,
    profile: String,
    operation: impl FnOnce(&Path, &Path, &str) -> Result<T> + Send + 'static,
) -> Result<impl FnOnce() -> Result<T> + Send + 'static> {
    let state = engine(app)?;
    if state.active.is_some() {
        return Err("Stop the active session before changing saves".into());
    }
    let locks = session::idle_locks(&state.data, state.mock, None)?;
    let source = state.profile(&profile)?;
    let data = state.data.clone();
    Ok(move || {
        let _locks = locks;
        operation(&data, &source, &profile)
    })
}

#[tauri::command]
async fn create_backup(app: State<'_, App>, profile: String) -> Result<storage::Backup> {
    let run = save_operation(app.inner(), profile, |app, source, profile| {
        storage::backup(app, source, profile, "Manual backup").map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

#[tauri::command]
async fn inspect_backup(app: State<'_, App>, id: String) -> Result<Vec<storage::BackupFile>> {
    let data = engine(app.inner())?.data.clone();
    tauri::async_runtime::spawn_blocking(move || storage::inspect_backup(&data, &id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn restore_backup(
    app: State<'_, App>,
    profile: String,
    id: String,
    confirmation: String,
) -> Result<storage::Backup> {
    if confirmation != id {
        return Err("Confirm the exact backup before restoring".into());
    }
    let run = save_operation(app.inner(), profile, move |app, target, profile| {
        storage::restore(app, target, profile, &id).map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

#[tauri::command]
fn saved_benchmarks(app: State<'_, App>) -> Result<Vec<research::Benchmark>> {
    let state = engine(&app)?;
    Ok(research::benchmarks(&state.games))
}

#[tauri::command]
fn saved_artifacts(app: State<'_, App>) -> Result<Vec<research::Artifact>> {
    let state = engine(&app)?;
    Ok(research::artifacts(&state.games))
}

#[tauri::command]
fn export_report(app: State<'_, App>, id: String) -> Result<String> {
    let state = engine(&app)?;
    let session = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    let exports = state.data.join("reports");
    storage::private_dir(&exports).map_err(err)?;
    let path = exports.join(format!("session-{id}.json"));
    // Only typed launcher metadata goes into the export. Logs, env and saves stay local.
    storage::write_json(
        &path,
        &serde_json::json!({ "version": 1, "session": session }),
    )
    .map_err(err)?;
    Ok(path.display().to_string())
}

#[tauri::command]
async fn check_updates(app: State<'_, App>, id: String) -> Result<research::Upstream> {
    let family = engine(app.inner())?.adapter(&id)?.family;
    tauri::async_runtime::spawn_blocking(move || research::check(family))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn download_source(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Staged> {
    let (family, data) = {
        let state = engine(app.inner())?;
        (state.adapter(&id)?.family, state.data.clone())
    };
    tauri::async_runtime::spawn_blocking(move || research::stage(family, &revision, &data))
        .await
        .map_err(err)?
}

#[tauri::command]
fn staged_updates(app: State<'_, App>, id: String) -> Result<Vec<research::Staged>> {
    let state = engine(app.inner())?;
    research::staged(state.adapter(&id)?.family, &state.data)
}

#[tauri::command]
async fn prepare_workspace(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Staged> {
    let (family, data) = {
        let state = engine(app.inner())?;
        (state.adapter(&id)?.family, state.data.clone())
    };
    tauri::async_runtime::spawn_blocking(move || research::prepare(family, &revision, &data))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn inspect_candidate(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Candidate> {
    let (family, data) = {
        let state = engine(app.inner())?;
        (state.adapter(&id)?.family, state.data.clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        research::validate_candidate(family, &revision, &data)
    })
    .await
    .map_err(err)?
}

fn run_mock_smoke() -> Result<()> {
    let root = tempfile::tempdir().map_err(err)?;
    let mut state = Engine::new(root.path().to_owned(), root.path().join("mock"), true)?;
    state.launch(LaunchKind::Play)?;
    if state.launch(LaunchKind::Play).is_ok() {
        return Err("Concurrent launch succeeded".into());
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
    if last.outcome != "Stopped" || !last.synthetic {
        return Err("Synthetic session did not stop".into());
    }
    drop(state);
    let restored = Engine::new(root.path().to_owned(), root.path().join("mock"), true)?;
    if restored.status.history.len() != 1 {
        return Err("History did not persist".into());
    }
    println!("Synthetic launch, duplicate rejection, logs, telemetry, stop and history passed.");
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--mock-worker") => {
            session::mock_worker(args.next().as_deref() == Some("1"));
            return Ok(());
        }
        Some("--mock-smoke") => return run_mock_smoke(),
        _ => {}
    }
    let mock = std::env::var("VI_LAUNCHER_MOCK").as_deref() == Ok("1");
    tauri::Builder::default()
        .setup(move |app| {
            let home = app.path().home_dir()?;
            let base = app.path().data_dir()?;
            let data = base.join(if mock {
                "vi-launcher-mock"
            } else {
                "vi-launcher"
            });
            let app_state = Arc::new(Mutex::new(
                Engine::new(home, data, mock).map_err(std::io::Error::other)?,
            ));
            let monitor = Arc::downgrade(&app_state);
            std::thread::spawn(move || {
                while let Some(app_state) = monitor.upgrade() {
                    if let Ok(mut state) = app_state.lock() {
                        state.tick();
                    }
                    drop(app_state);
                    std::thread::sleep(Duration::from_millis(300));
                }
            });
            app.manage(app_state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Ok(mut state) = engine(window.state::<App>().inner())
                && state.active.is_some()
            {
                api.prevent_close();
                state.status.notice =
                    Some("Stop the active session before closing VI Launcher.".into());
            }
        })
        .invoke_handler(tauri::generate_handler![
            setup_data,
            rescan_runtimes,
            session_status,
            select_runtime,
            rollback_runtime,
            save_settings,
            launch,
            stop,
            gpu_capture,
            saves,
            create_backup,
            inspect_backup,
            restore_backup,
            saved_benchmarks,
            saved_artifacts,
            export_report,
            check_updates,
            download_source,
            staged_updates,
            prepare_workspace,
            inspect_candidate
        ])
        .run(tauri::generate_context!())
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use adapters::Preset;

    #[test]
    fn all_adapters_validate_defaults_and_reject_unknown_parameters() {
        for adapter in adapters::roster(false) {
            let mut config = adapter.defaults();
            assert!(adapter.validate(&config).is_ok());
            config.preset = Preset::Custom;
            config.options.insert("BASH_ENV".into(), "/tmp/test".into());
            assert!(adapter.validate(&config).is_err());
            config.options.remove("BASH_ENV");
            config.mode = "probe".into();
            assert!(adapter.validate(&config).is_err());
        }
    }

    #[test]
    fn mock_preferences_are_persisted_without_runtime_files() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        let state = Engine::new(root.path().to_owned(), app.clone(), true).unwrap();
        assert_eq!(state.prefs.selected, "mock");
        assert!(!root.path().join("Games").exists());
        assert_eq!(
            state.profile("mock").unwrap(),
            app.join("fixture/mock-saves")
        );
    }

    #[test]
    fn reviewed_wrapper_must_match_exact_content() {
        use sha2::{Digest, Sha256};
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("wrapper.sh");
        let code = b"#!/usr/bin/bash\nexit 0\n";
        fs::write(&script, code).unwrap();
        let expected = format!("{:x}", Sha256::digest(code));
        assert_eq!(adapters::reviewed_script(&script, &expected).unwrap(), code);
        fs::write(&script, b"#!/usr/bin/bash\nexit 1\n").unwrap();
        assert!(adapters::reviewed_script(&script, &expected).is_err());
    }
}
