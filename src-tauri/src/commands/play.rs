//! Commands for Play: launching, stopping and observing a session.

use crate::*;

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;

#[tauri::command]
pub(crate) fn session_log(app: State<'_, App>, id: String) -> Result<Vec<String>> {
    let state = engine(&app)?;
    let summary = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    if !summary.has_log {
        return Err("No log was saved for this session".into());
    }
    let file = storage::regular_file(&state.data.join(format!("log-{id}.txt"))).map_err(err)?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_LOG_BYTES), &mut text)
        .map_err(err)?;
    Ok(text.lines().map(str::to_owned).collect())
}

#[tauri::command]
pub(crate) fn session_trace(app: State<'_, App>, id: String) -> Result<Option<telemetry::Trace>> {
    let state = engine(&app)?;
    let summary = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    if !summary.has_trace {
        return Ok(None);
    }
    storage::json(&state.data.join(format!("trace-{id}.json")))
        .map(Some)
        .map_err(err)
}

#[tauri::command]
pub(crate) async fn cnf_telemetry_sources(app: State<'_, App>) -> Result<Vec<sidecar::Source>> {
    let specs = {
        let state = engine(&app)?;
        sidecar::specs(&state.adapters, &state.runtime_roots)
    };
    tauri::async_runtime::spawn_blocking(move || sidecar::sources(&specs))
        .await
        .map_err(err)
}

#[tauri::command]
pub(crate) async fn cnf_telemetry_snapshot(
    app: State<'_, App>,
    id: String,
) -> Result<sidecar::Snapshot> {
    let specs = {
        let state = engine(&app)?;
        sidecar::specs(&state.adapters, &state.runtime_roots)
    };
    tauri::async_runtime::spawn_blocking(move || sidecar::read(&specs, &id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub(crate) async fn import_cnf_telemetry(app: State<'_, App>, id: String) -> Result<Vec<Summary>> {
    let state = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let specs = {
            let state = engine(&state)?;
            sidecar::specs(&state.adapters, &state.runtime_roots)
        };
        let source = id;
        let snapshot = sidecar::read(&specs, &source).map_err(err)?;
        if !snapshot.complete || snapshot.trace.samples.is_empty() {
            return Err("The sidecar session needs a completed JSON report and CSV samples".into());
        }
        let mut state = engine(&state)?;
        let id = format!("sidecar-{source}");
        if state.status.history.iter().any(|entry| entry.id == id) {
            return Ok(state.status.history.clone());
        }
        let (runtime_id, label) =
            sidecar::runtime(&specs, &source).ok_or("Unknown CNF telemetry source")?;
        let summary = Summary {
            id,
            runtime: label,
            runtime_id,
            revision: "Standalone sidecar · executable unverified".into(),
            graphics_mode: snapshot.mode,
            kind: if snapshot.metrics.frame_stats.samples > 0 {
                LaunchKind::DiagnosticPlay
            } else {
                LaunchKind::Play
            },
            started: snapshot.started,
            seconds: snapshot.seconds,
            outcome: "Imported".into(),
            exit_code: None,
            explanation: None,
            metrics: snapshot.metrics,
            synthetic: state.mock,
            progress: None,
            network: None,
            pre_session_backup: false,
            recovered: false,
            has_trace: false,
            has_log: false,
            performance_profile: false,
            mods: None,
            extra: Default::default(),
        };
        state.remember_session(summary, snapshot.trace)?;
        Ok(state.status.history.clone())
    })
    .await
    .map_err(err)?
}

/// What the page shows. A start holds the launcher's state, so then only
/// `play` is known and the page keeps the rest.
#[tauri::command]
pub(crate) async fn session_status(
    app: State<'_, App>,
    starting: State<'_, Starting>,
    include_logs: Option<bool>,
) -> Result<serde_json::Value> {
    if let Some(phase) = starting.phase() {
        return Ok(serde_json::json!({ "play": PlayState::starting(phase) }));
    }
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut state = app.try_lock().map_err(|_| "Launcher work in progress")?;
        let play = state.play_state(runtime_install::progress());
        let status = &state.status;
        Ok(serde_json::json!({
            "play": play,
            "gamePid": status.game_pid, "active": status.active, "history": status.history,
            "logs": if include_logs.unwrap_or(false) { status.logs.as_slice() } else { &[] },
            "external": status.external, "notice": status.notice,
        }))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) fn save_settings(app: State<'_, App>, id: String, settings: Settings) -> Result<()> {
    engine(&app)?.save_settings(&id, settings)
}

#[tauri::command]
pub(crate) async fn launch(
    app: State<'_, App>,
    starting: State<'_, Starting>,
    kind: LaunchKind,
    session: Option<SessionKind>,
) -> Result<()> {
    // Refuses a second one at once instead of waiting for the first.
    let start = starting.begin()?;
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine(&app)?.play(kind, session.unwrap_or_default(), start)
    })
    .await
    .map_err(err)?
}

/// Ends what Play shows: a start under way, the session, or the set-up of the
/// selected runtime.
#[tauri::command]
pub(crate) async fn stop(app: State<'_, App>, starting: State<'_, Starting>) -> Result<()> {
    if starting.cancel() {
        return Ok(());
    }
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut state = engine(&app)?;
        if let Some(active) = state.active.as_mut() {
            return active.stop();
        }
        if runtime_install::progress().is_some_and(|install| install.id == state.prefs.selected) {
            runtime_install::cancel_install();
            return Ok(());
        }
        Err("There is no session to stop".into())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) fn gpu_capture(app: State<'_, App>) -> Result<()> {
    let state = engine(&app)?;
    let adapter = state.adapter(&state.prefs.selected)?;
    state
        .active
        .as_ref()
        .ok_or("There is no capture session")?
        .trigger_capture(&adapter.root)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preflight {
    runtime: String,
    checks: Vec<preflight::Check>,
    cache: Option<preflight::CacheDetails>,
}

const CACHE_DETAILS_TTL: Duration = Duration::from_secs(300);

#[tauri::command]
pub(crate) async fn preflight(app: State<'_, App>) -> Result<Preflight> {
    let (adapter, mock, memo, gpu, tools) = {
        let state = engine(app.inner())?;
        let adapter = state.adapter(&state.prefs.selected)?.clone();
        let memo = state
            .cache_details
            .get(&adapter.id)
            .filter(|(at, _)| at.elapsed() < CACHE_DETAILS_TTL)
            .map(|(_, details)| details.clone());
        (
            adapter,
            state.mock,
            memo,
            state.gpu.clone(),
            state.tools.clone(),
        )
    };
    let id = adapter.id.clone();
    let (checks, cache, fresh) = tauri::async_runtime::spawn_blocking(move || {
        let fresh = memo.is_none();
        let cache = memo.unwrap_or_else(|| {
            (!mock && !adapter.cache_root.is_empty())
                .then(|| preflight::cache_details(&adapter.root.join(&adapter.cache_root)))
                .flatten()
        });
        let status = adapter.cache_status(&adapter.root);
        let devices = fs::read_to_string("/proc/bus/input/devices").ok();
        let meminfo = fs::read_to_string("/proc/meminfo").ok();
        let checks = vec![
            preflight::controller(devices.as_deref()),
            preflight::memory(meminfo.as_deref()),
            preflight::video_memory(gpu.as_ref(), &tools),
            preflight::shader_cache(&adapter, status, cache.as_ref()),
        ];
        (checks, cache, fresh)
    })
    .await
    .map_err(err)?;
    if fresh {
        engine(app.inner())?
            .cache_details
            .insert(id.clone(), (Instant::now(), cache.clone()));
    }
    Ok(Preflight {
        runtime: id,
        checks,
        cache,
    })
}

#[tauri::command]
pub(crate) fn set_session_options(
    app: State<'_, App>,
    keep_awake: bool,
    performance_profile: bool,
) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.keep_awake = Some(keep_awake);
    state.prefs.performance_profile = performance_profile;
    state.save_preferences(previous)
}

#[tauri::command]
pub(crate) fn set_play_with_mods(app: State<'_, App>, enabled: bool) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.play_with_mods = Some(enabled);
    state.save_preferences(previous)?;
    state.ahead.soon();
    Ok(())
}

#[tauri::command]
pub(crate) fn set_watchdog(app: State<'_, App>, enabled: bool) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.watchdog_enabled = Some(enabled);
    state.save_preferences(previous)
}
