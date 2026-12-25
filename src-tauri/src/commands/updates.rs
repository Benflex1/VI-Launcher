//! Commands for launcher updates.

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

/// The newer release, and how this installation gets it.
#[derive(Debug, serde::Serialize)]
pub(crate) struct UpdateView {
    #[serde(flatten)]
    update: launcher_update::View,
    install: launcher_install::View,
}

fn current_update_view(tools: &Tools, data: &Path) -> Result<UpdateView> {
    let installed = installed_version()?;
    let state = launcher_update::State::load(data);
    Ok(UpdateView {
        update: launcher_update::view(
            &state,
            &installed,
            launcher_update::INSTALLED,
            storage::now(),
        ),
        install: launcher_install::view(tools, data),
    })
}

/// Current update notification state. Never touches the network.
#[tauri::command]
pub(crate) fn launcher_update_view(app: State<'_, App>) -> Result<UpdateView> {
    let (data, tools, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    current_update_view(&tools, &data)
}

/// Reads the official release list. `automatic` checks only run when the user
/// opted in, at most once a day, never during a session and never after a
/// recent failure; manual checks always run. A failed check is reported inside
/// the returned view, together with the last good result.
#[tauri::command]
pub(crate) async fn launcher_update_check(
    app: State<'_, App>,
    automatic: bool,
) -> Result<UpdateView> {
    let (data, tools, mock, active) = update_snapshot(app.inner())?;
    if mock {
        if automatic {
            let _guard = update_guard();
            return current_update_view(&tools, &data);
        }
        return Err("Update checks are disabled in synthetic mode.".into());
    }
    let installed = installed_version()?;
    if automatic {
        let _guard = update_guard();
        let state = launcher_update::State::load(&data);
        if active || !state.auto_due(storage::now()) {
            return current_update_view(&tools, &data);
        }
    }
    let curl = tools.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || launcher_update::fetch(&curl))
        .await
        .map_err(err)?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    let _ = launcher_update::apply_check(&mut state, &installed, storage::now(), outcome);
    state.save(&data)?;
    current_update_view(&tools, &data)
}

/// Sets what happens once a day and selects the channel.
#[tauri::command]
pub(crate) fn launcher_update_settings(
    app: State<'_, App>,
    auto_check: bool,
    auto_install: bool,
    channel: Option<launcher_update::Channel>,
) -> Result<UpdateView> {
    let (data, tools, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.set_preferences(auto_check, auto_install, channel);
    state.save(&data)?;
    current_update_view(&tools, &data)
}

/// Hides the notification for one version. Newer versions are announced again.
#[tauri::command]
pub(crate) fn launcher_update_dismiss(
    app: State<'_, App>,
    version: String,
    remind_later: bool,
) -> Result<UpdateView> {
    let (data, tools, ..) = update_snapshot(app.inner())?;
    if launcher_update::Version::parse(&version).is_none() {
        return Err("Unknown release version".into());
    }
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.dismiss(&version, remind_later, storage::now());
    state.save(&data)?;
    current_update_view(&tools, &data)
}

/// Downloads the newer release, checks its signature and puts it in place.
/// `automatic` asks for nothing: it does no more than the user's setting allows
/// and leaves everything that needs a password to a click.
#[tauri::command]
pub(crate) async fn install_launcher_update(
    app: State<'_, App>,
    automatic: bool,
) -> Result<UpdateView> {
    let (data, tools, mock, active) = update_snapshot(app.inner())?;
    if mock {
        return Err("Updates are disabled in synthetic mode.".into());
    }
    if active {
        return Err("Stop the session before updating VI Launcher.".into());
    }
    let (view, automatic_allowed) = {
        let _guard = update_guard();
        let state = launcher_update::State::load(&data);
        (current_update_view(&tools, &data)?, state.auto_install)
    };
    let kind = launcher_install::Kind::current(&tools);
    let release = view
        .update
        .available
        .as_ref()
        .ok_or("There is no newer version. Check for updates again.")?
        .clone();
    if view.install.ready.as_ref() == Some(&release.version)
        || automatic
            && (!automatic_allowed
                || view.update.hidden.is_some()
                || !matches!(kind, launcher_install::Kind::AppImage(_)))
    {
        return Ok(view);
    }
    let _slot = runtime_install::Slot::claim(launcher_install::SLOT)?;
    let cancel = runtime_install::install_token();
    let (own_tools, own_data) = (tools.clone(), data.clone());
    tauri::async_runtime::spawn_blocking(move || {
        launcher_install::install(&own_tools, &own_data, kind, &release, &cancel)
    })
    .await
    .map_err(err)??;
    let _guard = update_guard();
    current_update_view(&tools, &data)
}

/// Ends this launcher and starts the installed one.
#[tauri::command]
pub(crate) fn restart_launcher(handle: tauri::AppHandle, app: State<'_, App>) -> Result<()> {
    let tools = {
        let state = engine(app.inner())?;
        if state.active.is_some() || state.operation.load(Ordering::Acquire) {
            return Err("Stop the session before restarting VI Launcher.".into());
        }
        state.tools.clone()
    };
    if let Some(running) = runtime_install::progress() {
        return Err(format!(
            "{} is being installed. Wait until it finishes.",
            running.id
        ));
    }
    launcher_install::restart(launcher_install::Kind::current(&tools))?;
    handle.exit(0);
    Ok(())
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
