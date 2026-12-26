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
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateView {
    #[serde(flatten)]
    update: launcher_update::View,
    install: launcher_install::View,
    /// When the projects of the runtimes and the lists of mods were last asked.
    others_checked: Option<u64>,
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
        others_checked: runtime_versions::looked(data),
    })
}

/// Current update notification state. Never touches the network.
#[tauri::command]
pub(crate) fn launcher_update_view(app: State<'_, App>) -> Result<UpdateView> {
    let (data, tools, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    current_update_view(&tools, &data)
}

/// What a check found out. What is newer is read from where it is kept.
#[derive(Debug, serde::Serialize)]
pub(crate) struct Checked {
    launcher: UpdateView,
    /// Who did not answer. The launcher's own problem is in its view.
    problems: Vec<runtime_versions::Problem>,
}

/// Looks for newer versions of the launcher, of the installed runtimes and of the
/// mods, all at the same time. `automatic` checks only run when the user opted
/// in, only for what they agreed to, at most once a day, never during a session
/// and never soon after a failure; manual checks always run. What fails keeps the
/// last good result.
#[tauri::command]
pub(crate) async fn check_updates(app: State<'_, App>, automatic: bool) -> Result<Checked> {
    let (data, tools, mock, active) = update_snapshot(app.inner())?;
    if mock && !automatic {
        return Err("Update checks are disabled in synthetic mode.".into());
    }
    let now = storage::now();
    let (own, others) = if automatic {
        let _guard = update_guard();
        let state = launcher_update::State::load(&data);
        let may = !mock && !active;
        (
            may && state.auto_due(now),
            may && state.auto_check && state.everything && runtime_versions::due(&data, now),
        )
    } else {
        (true, true)
    };
    if others {
        // How a project names its files, or where it is, may have changed.
        let (tools, data) = (tools.clone(), data.clone());
        tauri::async_runtime::spawn_blocking(move || runtime_list::refresh(&tools, &data))
            .await
            .map_err(err)?;
    }
    let others = others
        .then(|| look_everywhere(app.inner(), tools.clone(), data.clone(), now))
        .transpose()?;
    if own {
        let installed = installed_version()?;
        let curl = tools.clone();
        let outcome = tauri::async_runtime::spawn_blocking(move || launcher_update::fetch(&curl))
            .await
            .map_err(err)?;
        let _guard = update_guard();
        let mut state = launcher_update::State::load(&data);
        let _ = launcher_update::apply_check(&mut state, &installed, now, outcome);
        state.save(&data)?;
    }
    let problems = match others {
        Some(others) => others.await.map_err(err)??,
        None => vec![],
    };
    let _guard = update_guard();
    Ok(Checked {
        launcher: current_update_view(&tools, &data)?,
        problems,
    })
}

type Looking = tauri::async_runtime::JoinHandle<Result<Vec<runtime_versions::Problem>>>;

/// Asks the projects of the installed runtimes, and fetches the lists that the
/// installed mods are from.
fn look_everywhere(app: &App, tools: Tools, data: PathBuf, now: u64) -> Result<Looking> {
    let state = engine(app)?;
    let runtimes = commands::runtimes::updatable(&state);
    let targets = mods::commands::targets(&state);
    drop(state);
    Ok(tauri::async_runtime::spawn_blocking(move || {
        std::thread::scope(|scope| {
            let lists = scope.spawn(|| {
                let lists = mods::service::ModService::new(&data).lists(&targets);
                let refresh = |list: mods::catalogue::List| {
                    let refreshed = mods::catalogue::refresh(&tools, &data, list);
                    refreshed.err().map(|reason| runtime_versions::Problem {
                        name: "The list of mods".into(),
                        reason,
                    })
                };
                lists.into_iter().filter_map(refresh).collect::<Vec<_>>()
            });
            let mut problems = runtime_versions::look(&tools, &data, &runtimes, now)?;
            problems.extend(lists.join().unwrap_or_default());
            Ok(problems)
        })
    }))
}

/// Sets what happens once a day and selects the channel. `everything` includes
/// the projects of runtimes and mods in the daily check.
#[tauri::command]
pub(crate) fn launcher_update_settings(
    app: State<'_, App>,
    auto_check: bool,
    everything: bool,
    auto_install: bool,
    channel: Option<launcher_update::Channel>,
) -> Result<UpdateView> {
    let (data, tools, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.set_preferences(auto_check, everything, auto_install, channel);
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
        return Err("Stop the session before updating Pierhead.".into());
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
            return Err("Stop the session before restarting Pierhead.".into());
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
        return Err("Only official Pierhead release links can be opened.".into());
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
