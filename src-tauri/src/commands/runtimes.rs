//! Commands for the Runtimes page: installs, import, selection, trust and installations.

use crate::*;

#[tauri::command]
pub(crate) fn rescan_runtimes(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before rescanning runtimes".into());
    }
    state.refresh()?;
    let homes = pengvin::Homes::of_user(&state.home);
    state.refresh_pengvin(&homes).map(|_| ())
}

#[tauri::command]
pub(crate) fn select_runtime(app: State<'_, App>, id: String) -> Result<()> {
    engine(&app)?.select(id)
}

/// Accepts the executable of a runtime's active installation: the one-time
/// confirmation of Accept & Play, or the explicit acceptance in the runtime
/// details. `digest` is the executable digest the user was shown; nothing is
/// accepted if the file changed since. `wrapper` also accepts a changed
/// launch wrapper of a legacy or user runtime.
#[tauri::command]
pub(crate) fn accept_runtime(
    app: State<'_, App>,
    id: String,
    digest: String,
    wrapper: Option<bool>,
) -> Result<()> {
    engine(&app)?.accept_runtime(&id, &digest, wrapper.unwrap_or(false))
}

/// Imports a runtime folder. `trusted` says the user confirmed the safety
/// warning for it, so Play starts it without asking again.
#[tauri::command]
pub(crate) fn import_runtime(
    app: State<'_, App>,
    folder: String,
    descriptor: Option<String>,
    trusted: Option<bool>,
) -> Result<String> {
    let folder = PathBuf::from(folder);
    let descriptor = descriptor.map(PathBuf::from);
    let mut state = engine(&app)?;
    let id = state.import_runtime(&folder, descriptor.as_deref())?;
    if trusted == Some(true) {
        state.trust_runtime(&id)?;
    }
    Ok(id)
}

/// Opens a runtime's project or release page in the browser. Only plain
/// `https` links are accepted; the browser, not the launcher, loads them.
#[tauri::command]
pub(crate) fn open_web_link(app: State<'_, App>, url: String) -> Result<()> {
    if !runtime_install::is_web_link(&url) {
        return Err("Only https links can be opened.".into());
    }
    let opener = engine(&app)?
        .tools
        .find("xdg-open")
        .ok_or("No browser opener (xdg-open) was found. Open the link in your browser yourself.")?;
    std::process::Command::new(opener)
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the browser: {error}"))
}

/// Opens a runtime's folder in the file manager.
#[tauri::command]
pub(crate) fn open_runtime_folder(app: State<'_, App>, id: String) -> Result<()> {
    let state = engine(&app)?;
    let root = state.adapter(&id)?.root.clone();
    let opener = state
        .tools
        .find("xdg-open")
        .ok_or("No file manager opener (xdg-open) was found.")?;
    std::process::Command::new(opener)
        .arg(&root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the folder: {error}"))
}

#[tauri::command]
pub(crate) fn select_installation(app: State<'_, App>, id: String, root: String) -> Result<()> {
    engine(&app)?.select_installation(&id, Path::new(&root))
}

/// Removes the record of a missing installation. Its backups are kept and
/// nothing on disk changes.
#[tauri::command]
pub(crate) fn forget_missing_installation(app: State<'_, App>, id: String) -> Result<()> {
    let id = contract::InstallationId::parse(&id)?;
    engine(&app)?.forget_installation(&id)
}

/// Re-associates a detached installation record with the installation now
/// found in another folder. The executable there is hashed; acceptance moves
/// only if it is byte-identical. Nothing is written into either folder.
#[tauri::command]
pub(crate) fn relocate_installation(
    app: State<'_, App>,
    detached: String,
    current: String,
) -> Result<bool> {
    let detached = contract::InstallationId::parse(&detached)?;
    let current = contract::InstallationId::parse(&current)?;
    engine(&app)?.relocate_installation(&detached, &current)
}

#[tauri::command]
pub(crate) fn forget_installation(app: State<'_, App>, id: String) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before changing the registry".into());
    }
    let _lease = state.exclusive()?;
    state.registry.forget(&id)?;
    state.refresh()
}

/// The runtimes VI Launcher can install, with the release installed of each.
#[tauri::command]
pub(crate) fn runtime_catalog(app: State<'_, App>) -> Result<Vec<runtime_install::CatalogView>> {
    let (data, card, homes, used, found) = {
        let state = engine(&app)?;
        let homes = pengvin::Homes::of_user(&state.home);
        (
            state.data.clone(),
            state.gpu.as_ref().map(gpu::GpuDevice::card),
            homes.clone(),
            state.runtime_of_pengvin(&homes).is_some(),
            state.found_pengvin(&homes),
        )
    };
    let installed = pengvin_build::installed(&homes)
        .filter(|_| used)
        .map(|pengvin| runtime_install::Installed {
            tag: pengvin.version,
            built: Some(runtime_install::Built {
                git_ref: "main".into(),
                commit: pengvin.commit,
            }),
            ..Default::default()
        });
    let list = runtime_list::current(&data);
    let mut runtimes = runtime_install::catalog_with(&data, &list, card, installed);
    // One that is there and not used yet is offered as such (`found_runtimes`),
    // before all others.
    runtimes.retain(|runtime| found.is_none() || runtime.id != pengvin::ID);
    if !matches!(found, Some(Ok(_))) {
        let unbuildable: &[&str] = if !used && pengvin_build::fixed_system() {
            &[pengvin::ID]
        } else {
            &[]
        };
        runtime_install::recommend(&mut runtimes, &list, card, unbuildable);
    }
    Ok(runtimes)
}

/// Fetches the runtime list from the launcher's repository, at most once an
/// hour, and returns whether it changed. Called when the list is shown; it
/// never fails, because the known list goes on working.
#[tauri::command]
pub(crate) async fn refresh_runtime_catalog(app: State<'_, App>) -> Result<bool> {
    let (data, tools) = {
        let state = engine(&app)?;
        if state.mock {
            return Ok(false);
        }
        (state.data.clone(), state.tools.clone())
    };
    tauri::async_runtime::spawn_blocking(move || runtime_list::refresh(&tools, &data))
        .await
        .map_err(err)
}

/// A runtime another installer put on this computer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FoundRuntime {
    id: &'static str,
    name: &'static str,
    /// Where it is, when it can be used.
    root: Option<PathBuf>,
    /// Why the launcher cannot use it.
    problem: Option<String>,
}

/// Runtimes of other installers that no runtime of the launcher uses yet.
/// Nothing is started or changed to find them.
#[tauri::command]
pub(crate) fn found_runtimes(app: State<'_, App>) -> Result<Vec<FoundRuntime>> {
    let state = engine(&app)?;
    let homes = pengvin::Homes::of_user(&state.home);
    Ok(state
        .found_pengvin(&homes)
        .map(|found| {
            let (root, problem) = match found {
                Ok(found) => (Some(found.root), None),
                Err(problem) => (None, Some(problem)),
            };
            FoundRuntime {
                id: pengvin::ID,
                name: "PengVIn",
                root,
                problem,
            }
        })
        .into_iter()
        .collect())
}

/// Uses a found runtime where it is, after the user confirmed the safety
/// warning for it.
#[tauri::command]
pub(crate) fn use_found_runtime(app: State<'_, App>, id: String) -> Result<String> {
    let mut state = engine(&app)?;
    if id != pengvin::ID {
        return Err("Unknown runtime".into());
    }
    let homes = pengvin::Homes::of_user(&state.home);
    state.use_pengvin(&homes)
}

/// Cancels the build in progress, if any. Downloads are not cancelled.
#[tauri::command]
pub(crate) fn cancel_runtime_install() {
    runtime_install::cancel_install();
}

/// The install in progress, if any.
#[tauri::command]
pub(crate) fn runtime_install_progress() -> Option<runtime_install::Progress> {
    runtime_install::progress()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InstallOutcome {
    id: String,
    tag: String,
    /// The newest release was already installed; nothing was downloaded.
    unchanged: bool,
}

/// Installs a listed runtime or updates it to its newest release. An install
/// built from source is built again, so Update keeps its mode. `project` is
/// the page the user was shown, and `trusted` whether they confirmed the
/// safety warning for it now (see [`runtime_install::consent`]).
#[tauri::command]
pub(crate) async fn install_runtime(
    app: State<'_, App>,
    id: String,
    project: String,
    trusted: bool,
) -> Result<InstallOutcome> {
    install_or_build(&app, &id, &project, trusted, false).await
}

/// Builds a listed runtime's newest release from its source and installs it.
/// Nothing is taken from the release package.
#[tauri::command]
pub(crate) async fn build_runtime(
    app: State<'_, App>,
    id: String,
    project: String,
    trusted: bool,
) -> Result<InstallOutcome> {
    install_or_build(&app, &id, &project, trusted, true).await
}

/// The download or build runs without holding the launcher state; only
/// putting the package in place and importing it does.
async fn install_or_build(
    app: &State<'_, App>,
    id: &str,
    project: &str,
    trusted: bool,
    build: bool,
) -> Result<InstallOutcome> {
    let (data, tools) = {
        let state = engine(app)?;
        if state.mock {
            return Err("Runtime installs are disabled in synthetic mode.".into());
        }
        if state.active.is_some() {
            return Err("Stop the session before installing a runtime".into());
        }
        (state.data.clone(), state.tools.clone())
    };
    let entry = runtime_list::current(&data).offered(id)?.clone();
    if entry.kind == runtime_list::Kind::Pengvin {
        return build_pengvin(app, entry, project, trusted).await;
    }
    runtime_install::consent(&data, &entry, project, trusted)?;
    let _slot = runtime_install::Slot::claim(&entry.id)?;
    let cancel = runtime_install::install_token();
    let (entry, release, staged) = tauri::async_runtime::spawn_blocking(move || {
        let release = runtime_source::release(&tools, &data, &entry)?;
        let root = runtime_install::root(&data, &entry.id);
        let installed = runtime_install::installed(&data, &entry.id);
        let (mut release, staged) =
            if build || installed.as_ref().is_some_and(|had| had.built.is_some()) {
                runtime_build::build_and_stage(
                    &tools,
                    &data,
                    &entry,
                    release,
                    installed.as_ref(),
                    &cancel,
                )?
            } else if runtime_install::current(installed.as_ref(), &release)
                && root.join(runtime_install::DESCRIPTOR).is_file()
            {
                (release, None)
            } else {
                let staged = runtime_install::download_and_stage(&tools, &data, &entry, &release)?;
                (release, Some(staged))
            };
        // Files the package lacks (VODKA's FSR) are fetched into a cache
        // kept across updates, then put into a new package here, or into
        // the installed one below, under the launcher state.
        let package = staged
            .as_ref()
            .map_or_else(|| root.join("app"), runtime_install::Staged::package);
        // They are optional: when they cannot be fetched, the runtime is
        // still installed or updated, and its card says what is missing.
        if !runtime_build::extras_in_place(entry.extras(), &package) {
            runtime_install::report(&entry.id, "Fetching FSR", 0, 0);
            release.extras_warning = runtime_build::fetch_extras(
                entry.extras(),
                &root.join("pins"),
                &cancel,
                |pin, path| runtime_build::download_pin(&tools, pin, path),
            )?;
        }
        if staged.is_some() && release.extras_warning.is_none() {
            runtime_build::place_extras(entry.extras(), &package, &root.join("pins"), true)?;
        }
        // Checked on every update, so a tag that could not be looked up
        // once is looked up again.
        release.source_warning = runtime_install::check_source(&entry, &release, &package, |tag| {
            runtime_install::tag_commit(&tools, &entry, tag)
        });
        Ok::<_, String>((entry, release, staged))
    })
    .await
    .map_err(err)??;
    let unchanged = staged.is_none();
    let mut state = engine(app)?;
    if unchanged {
        // The installed package itself changes only while no game runs.
        if state.active.is_some() {
            return Err("Stop the session before updating a runtime".into());
        }
        let root = runtime_install::root(&state.data, &entry.id);
        if release.extras_warning.is_none() {
            runtime_build::place_extras(
                entry.extras(),
                &root.join("app"),
                &root.join("pins"),
                false,
            )?;
        }
    }
    state.install_runtime(&entry, &release, staged)?;
    Ok(InstallOutcome {
        id: entry.id,
        tag: release.tag,
        unchanged,
    })
}

/// Builds the newest PengVIn its maintainer signed and installs it where its
/// own installer does.
async fn build_pengvin(
    app: &State<'_, App>,
    entry: runtime_list::Entry,
    project: &str,
    trusted: bool,
) -> Result<InstallOutcome> {
    let (data, tools, home, homes) = {
        let state = engine(app)?;
        let homes = pengvin::Homes::of_user(&state.home);
        state.ready_for_pengvin(&homes)?;
        let known = trusted || state.runtime_of_pengvin(&homes).is_some();
        runtime_install::consent_to(&entry, project, known)?;
        (
            state.data.clone(),
            state.tools.clone(),
            state.home.clone(),
            homes,
        )
    };
    let _slot = runtime_install::Slot::claim(&entry.id)?;
    let cancel = runtime_install::install_token();
    let (changed, version, homes) = tauri::async_runtime::spawn_blocking(move || {
        let build = pengvin_build::Build {
            tools: &tools,
            homes: &homes,
            project: &entry.repo,
            seeds: &radicle::SEEDS,
            path: pengvin_build::search_path(&home, &tools),
            log: data.join("pengvin-build.log"),
            cancel: &cancel,
        };
        let changed = build.install()?;
        let version = pengvin_build::installed(&homes).map(|pengvin| pengvin.version);
        Ok::<_, String>((changed, version.unwrap_or_default(), homes))
    })
    .await
    .map_err(err)??;
    Ok(InstallOutcome {
        id: engine(app)?.pengvin_installed(&homes)?,
        tag: version,
        unchanged: !changed,
    })
}

/// Deletes a runtime's checkout, build output and pin cache, and returns
/// the bytes freed. Refused while that runtime is being installed or built.
#[tauri::command]
pub(crate) fn remove_build_files(app: State<'_, App>, id: String) -> Result<u64> {
    let (data, homes) = {
        let state = engine(&app)?;
        (state.data.clone(), pengvin::Homes::of_user(&state.home))
    };
    if id == pengvin::ID {
        let _slot = runtime_install::Slot::claim(&id)?;
        return pengvin_build::remove_build_files(&homes);
    }
    installed_name(&data, &id)?;
    let _slot = runtime_install::Slot::claim(&id)?;
    runtime_build::remove_build_files(&data, &id)
}

/// The name the Runtimes page shows for a runtime with an install folder,
/// whether the list still has it or not.
fn installed_name(data: &Path, id: &str) -> Result<String> {
    runtime_install::catalog(data, &runtime_list::current(data), None)
        .into_iter()
        .find(|runtime| runtime.id == id && runtime.present)
        .map(|runtime| runtime.name)
        .ok_or_else(|| format!("{id} is not installed"))
}

/// Deletes an installed runtime and everything in its folder,
/// including its saves. The confirmation names the runtime the user agreed
/// to delete.
#[tauri::command]
pub(crate) fn delete_runtime(app: State<'_, App>, id: String, confirmation: String) -> Result<()> {
    let homes = pengvin::Homes::of_user(&engine(&app)?.home);
    let own = id == pengvin::ID && pengvin_build::installed(&homes).is_some();
    let name = if own {
        "PengVIn".to_owned()
    } else {
        installed_name(&engine(&app)?.data, &id)?
    };
    if confirmation != name {
        return Err(format!("Type {name} to confirm the deletion"));
    }
    let _slot = runtime_install::Slot::claim(&id)?;
    let mut state = engine(&app)?;
    if state.mock {
        return Err("Runtime installs are disabled in synthetic mode.".into());
    }
    if own {
        state.delete_pengvin(&homes)
    } else {
        state.delete_runtime(&id)
    }
}
