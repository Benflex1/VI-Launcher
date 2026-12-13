//! Commands for launcher update notifications.

use crate::*;

/// Serialises load-modify-save of the update notification document. It is never
/// held while waiting for the network.
static UPDATE_DOCUMENT: Mutex<()> = Mutex::new(());

fn update_guard() -> std::sync::MutexGuard<'static, ()> {
    UPDATE_DOCUMENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn installed_version() -> Result<launcher_update::Version> {
    launcher_update::Version::parse(launcher_update::INSTALLED)
        .ok_or_else(|| "This build has an invalid version number".to_owned())
}

fn update_snapshot(app: &App) -> Result<(PathBuf, Tools, bool, bool)> {
    let state = engine(app)?;
    Ok((
        state.data.clone(),
        state.tools.clone(),
        state.mock,
        state.active.is_some(),
    ))
}

fn current_update_view(data: &Path) -> Result<launcher_update::View> {
    let installed = installed_version()?;
    let state = launcher_update::State::load(data);
    Ok(launcher_update::view(
        &state,
        &installed,
        launcher_update::INSTALLED,
        storage::now(),
    ))
}

/// Current update notification state. Never touches the network.
#[tauri::command]
pub(crate) fn launcher_update_view(app: State<'_, App>) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    current_update_view(&data)
}

/// Reads the official release list. `automatic` checks only run when the user
/// opted in, at most once a day, never during a session and never after a
/// recent failure; manual checks always run. A failed check is reported inside
/// the returned view, together with the last good result.
#[tauri::command]
pub(crate) async fn launcher_update_check(
    app: State<'_, App>,
    automatic: bool,
) -> Result<launcher_update::View> {
    let (data, tools, mock, active) = update_snapshot(app.inner())?;
    if mock {
        if automatic {
            let _guard = update_guard();
            return current_update_view(&data);
        }
        return Err("Update checks are disabled in synthetic mode.".into());
    }
    let installed = installed_version()?;
    if automatic {
        let _guard = update_guard();
        let state = launcher_update::State::load(&data);
        if active || !state.auto_due(storage::now()) {
            return current_update_view(&data);
        }
    }
    let outcome = tauri::async_runtime::spawn_blocking(move || launcher_update::fetch(&tools))
        .await
        .map_err(err)?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    let _ = launcher_update::apply_check(&mut state, &installed, storage::now(), outcome);
    state.save(&data)?;
    current_update_view(&data)
}

/// Turns the daily automatic check on or off and selects the channel.
#[tauri::command]
pub(crate) fn launcher_update_settings(
    app: State<'_, App>,
    auto_check: bool,
    channel: Option<launcher_update::Channel>,
) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.set_preferences(auto_check, channel);
    state.save(&data)?;
    current_update_view(&data)
}

/// Hides the notification for one version. Newer versions are announced again.
#[tauri::command]
pub(crate) fn launcher_update_dismiss(
    app: State<'_, App>,
    version: String,
    remind_later: bool,
) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    if launcher_update::Version::parse(&version).is_none() {
        return Err("Unknown release version".into());
    }
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.dismiss(&version, remind_later, storage::now());
    state.save(&data)?;
    current_update_view(&data)
}

/// Opens an official release page or asset link in the default browser. Only
/// links built by the update module are accepted; the browser, not the
/// launcher, downloads anything.
#[tauri::command]
pub(crate) fn open_release_link(app: State<'_, App>, url: String) -> Result<()> {
    if !launcher_update::is_official_link(&url) {
        return Err("Only official VI Launcher release links can be opened.".into());
    }
    let (_, tools, ..) = update_snapshot(app.inner())?;
    let opener = tools.find("xdg-open").ok_or(
        "No browser opener (xdg-open) was found. Use Copy link and paste it into your browser.",
    )?;
    std::process::Command::new(opener)
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the browser: {error}. Use Copy link instead."))
}
