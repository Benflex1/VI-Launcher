//! Commands for first-run setup and the host settings on the Settings page.

use crate::engine::FirstRun;
use crate::*;

#[tauri::command]
pub(crate) fn setup_data(app: State<'_, App>) -> Result<serde_json::Value> {
    let mut state = engine(&app)?;
    // The page reads this after everything that can change what Play shows.
    state.obstacle = None;
    state.setup_json()
}

#[tauri::command]
pub(crate) fn complete_setup(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.onboarded = true;
    state
        .save_preferences(previous)
        .map_err(|error| format!("Cannot save setup choice: {error}"))
}

/// How long the user waits for disks that do not answer.
const SEARCH: std::time::Duration = std::time::Duration::from_secs(6);

/// The folders that hold the game: the one that is known, or every copy on
/// this computer's disks. Nothing is opened or changed.
#[tauri::command]
pub(crate) async fn find_game(app: State<'_, App>) -> Result<Vec<PathBuf>> {
    let home = {
        let state = engine(&app)?;
        if state.mock {
            return Ok(vec![]);
        }
        if let Some(known) = state.known_game(&pengvin::Homes::of_user(&state.home)) {
            return Ok(vec![known]);
        }
        state.home.clone()
    };
    tauri::async_runtime::spawn_blocking(move || game_folder::search(&home, SEARCH))
        .await
        .map_err(err)
}

#[tauri::command]
pub(crate) fn first_run(app: State<'_, App>, folder: String) -> Result<FirstRun> {
    engine(&app)?.first_run(Path::new(&folder))
}

#[tauri::command]
pub(crate) fn save_host_settings(
    app: State<'_, App>,
    runtime_roots: Vec<String>,
    game_directory: Option<String>,
) -> Result<serde_json::Value> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before changing host settings".into());
    }
    let roots: Vec<PathBuf> = runtime_roots.into_iter().map(PathBuf::from).collect();
    let game = game_directory
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .map(|game| game_folder::directory(&game, &adapters::roster(false)).unwrap_or(game));
    let config = HostConfig::save(
        &state.config.join(crate::paths::HOST_CONFIG),
        roots,
        game,
        // The execution mode is an advanced host.json setting; keep it.
        state.execution,
    )?;
    state.runtime_roots = config.runtime_roots(&state.home);
    state.game_directory = config.game_directory(&state.home);
    state.tools = Tools::new(config.tools.clone()).with_own(needs::programs(&state.data));
    state.refresh()?;
    Ok(serde_json::json!({
        "runtimeRoots": state.runtime_roots.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "gameDirectory": state.game_directory.display().to_string(),
        "execution": state.execution,
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Protons {
    chosen: Option<PathBuf>,
    found: Vec<needs::Proton>,
}

/// The Proton builds on this computer and the one chosen for the runtimes the
/// launcher installed, if any.
#[tauri::command]
pub(crate) fn protons(app: State<'_, App>) -> Result<Protons> {
    let state = engine(&app)?;
    Ok(Protons {
        chosen: state.proton.clone(),
        found: state.computer().protons(),
    })
}

/// Fills the screen, with larger text.
#[tauri::command]
pub(crate) fn set_full_screen(
    handle: tauri::AppHandle,
    app: State<'_, App>,
    enabled: bool,
) -> Result<()> {
    {
        let mut state = engine(&app)?;
        let previous = state.prefs.clone();
        state.prefs.full_screen = Some(enabled);
        state.save_preferences(previous)?;
    }
    let window = handle
        .get_webview_window("main")
        .ok_or("Launcher window is unavailable")?;
    screen::set_large(&window, enabled).map_err(err)
}

/// Chooses one of the [`protons`] found, or with `None` the one that suits each
/// runtime.
#[tauri::command]
pub(crate) fn set_proton(app: State<'_, App>, path: Option<PathBuf>) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before changing Proton".into());
    }
    let there = |path: &PathBuf| state.computer().protons().iter().any(|p| p.path == *path);
    if path.as_ref().is_some_and(|path| !there(path)) {
        return Err("That Proton is not there any more".into());
    }
    HostConfig::set_proton(&state.config.join(crate::paths::HOST_CONFIG), path.clone())?;
    state.proton = path;
    state.detect_capabilities();
    Ok(())
}

#[tauri::command]
pub(crate) fn validate_directory(
    app: State<'_, App>,
    path: String,
    kind: String,
) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    let path = PathBuf::from(&path);
    let check = folders::inspect(&path);
    if !check.valid {
        return Ok(serde_json::json!({
            "valid": false,
            "reason": check.reason,
            "canCreate": check.can_create,
        }));
    }
    let writable = check.writable;
    let mut detail = serde_json::Map::new();
    if kind == "game" {
        // Expected game files come from the installed runtime descriptors, so
        // no single game's folder name is assumed here.
        let required: Vec<&String> = state
            .adapters
            .iter()
            .flat_map(|adapter| adapter.required_files.iter())
            .collect();
        let has_expected = game_folder::directory(&path, &adapters::roster(false)).is_some()
            || required
                .iter()
                .any(|file| path.join(file.as_str()).is_file());
        detail.insert(
            "hasExpectedLayout".into(),
            serde_json::Value::Bool(has_expected),
        );
        if !required.is_empty() && !has_expected {
            detail.insert(
                "note".into(),
                serde_json::Value::String(format!(
                    "This folder does not contain any game file the installed runtimes declare (for example {}). Choose the folder that contains the game build, or check the runtime's own layout instructions.",
                    required[0]
                )),
            );
        }
    } else if kind == "runtime" {
        let mut layouts = adapters::roster(false);
        layouts.extend(
            registry::user_descriptors(&state.config)
                .into_iter()
                .map(|descriptor| descriptor.adapter),
        );
        if let Some(found) = layout::detect(&path, &layouts, Some(&state.home)) {
            detail.insert("hasExpectedLayout".into(), serde_json::Value::Bool(true));
            detail.insert(
                "note".into(),
                serde_json::Value::String(format!(
                    "Recognized the {} layout. Import the folder to register {}. Nothing is executed by the check.",
                    found.adapter_name,
                    found.root.display()
                )),
            );
        }
    }
    Ok(serde_json::json!({ "valid": true, "writable": writable, "detail": detail }))
}

#[tauri::command]
pub(crate) async fn import_legacy_gui(
    app: State<'_, App>,
    source: String,
) -> Result<importer::Report> {
    let (data, config, home, roots) = {
        let state = engine(app.inner())?;
        (
            state.data.clone(),
            state.config.clone(),
            state.home.clone(),
            state.runtime_roots.clone(),
        )
    };
    let source_config = crate::platform::config_home(&home).join(crate::platform::APP_DIR);
    let report = tauri::async_runtime::spawn_blocking(move || {
        importer::import(Path::new(&source), &data, &source_config, &config, &roots)
    })
    .await
    .map_err(err)??;
    let mut state = engine(app.inner())?;
    // Copied documents are folded into the launcher state, which they only
    // complete: nothing the launcher already has is replaced.
    data_migration::run(&AppPaths::from_roots(
        state.config.clone(),
        state.data.clone(),
    ))?;
    state.prefs = registry::State::load(&state.data.join(registry::STATE))?.preferences;
    state.refresh()?;
    Ok(report)
}
