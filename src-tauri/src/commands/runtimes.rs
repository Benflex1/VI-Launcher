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
    state.refresh_pengvin(&homes)?;
    state.detect_capabilities();
    Ok(())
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

/// The runtimes Pierhead can install, with the release installed of each. It is
/// asked for at the start too, so it does not run where the window is drawn.
#[tauri::command(async)]
pub(crate) fn runtime_catalog(app: State<'_, App>) -> Result<Vec<runtime_install::CatalogView>> {
    let (computer, card, homes, used, found) = {
        let state = engine(&app)?;
        let homes = pengvin::Homes::of_user(&state.home);
        (
            state.computer(),
            state.gpu.as_ref().map(gpu::GpuDevice::card),
            homes.clone(),
            state.runtime_of_pengvin(&homes).is_some(),
            state.found_pengvin(&homes),
        )
    };
    let installed = pengvin_build::installed(&homes)
        .filter(|_| used)
        .map(Into::into);
    let list = runtime_list::current(&computer.data);
    let mut runtimes = runtime_install::catalog_with(&computer.data, &list, card, installed);
    for runtime in &mut runtimes {
        let step = match &runtime.installed {
            Some(had) if had.built.is_some() => needs::Step::Build,
            Some(_) => needs::Step::Update,
            None => needs::Step::Install,
        };
        if let Some(entry) = list
            .entry(&runtime.id)
            .filter(|_| runtime.retired.is_none())
        {
            runtime.missing = computer.missing(entry.kind, step);
            if runtime.build_cost.is_some() {
                runtime.build_missing = computer.missing(entry.kind, needs::Step::Build);
            }
        }
    }
    for runtime in &mut runtimes {
        let Some(installed) = &runtime.installed else {
            continue;
        };
        runtime.stays = runtime_versions::stays(&computer.data, &runtime.id);
        if let Some(entry) = list
            .entry(&runtime.id)
            .filter(|_| runtime.retired.is_none())
        {
            runtime.newer = runtime_versions::newer(&computer.data, entry, installed);
        }
        runtime.previous = if runtime.id == pengvin::ID {
            pengvin_build::kept(&homes).map(|kept| kept.version)
        } else {
            runtime_kept::kept(&computer.data, &runtime.id).map(|kept| kept.tag)
        };
    }
    // One that is there and not used yet is offered as such (`found_runtimes`),
    // before all others.
    runtimes.retain(|runtime| found.is_none() || runtime.id != pengvin::ID);
    if !matches!(found, Some(Ok(_))) {
        runtime_install::recommend(&mut runtimes, &list, card);
    }
    Ok(runtimes)
}

/// The installed runtimes whose projects may have a newer version. One that the
/// user keeps on its version is left alone.
pub(crate) fn updatable(state: &Engine) -> Vec<(runtime_list::Entry, runtime_install::Installed)> {
    let homes = pengvin::Homes::of_user(&state.home);
    let installed = |entry: &runtime_list::Entry| {
        if entry.kind != runtime_list::Kind::Pengvin {
            return runtime_install::installed(&state.data, &entry.id);
        }
        state.runtime_of_pengvin(&homes)?;
        pengvin_build::installed(&homes).map(Into::into)
    };
    runtime_list::current(&state.data)
        .entries
        .iter()
        .filter(|entry| entry.retired.is_none())
        .filter(|entry| !runtime_versions::stays(&state.data, &entry.id))
        .filter_map(|entry| Some((entry.clone(), installed(entry)?)))
        .collect()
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

/// Cancels the install in progress, if any.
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
/// safety warning for it now (see [`runtime_install::consent`]). `command` is
/// the one they were shown for missing packages, if any. `version` is the ID of
/// one from [`runtime_versions`], instead of the newest; with `stays` no updates
/// are offered after it.
#[tauri::command]
pub(crate) async fn install_runtime(
    app: State<'_, App>,
    id: String,
    project: String,
    trusted: bool,
    command: Option<String>,
    version: Option<String>,
    stays: Option<bool>,
) -> Result<InstallOutcome> {
    let agreed = Agreed {
        project,
        trusted,
        command,
        version,
        stays: stays.unwrap_or_default(),
    };
    install_or_build(&app, &id, agreed, false).await
}

/// What the user said yes to.
struct Agreed {
    project: String,
    trusted: bool,
    command: Option<String>,
    version: Option<String>,
    stays: bool,
}

/// Builds a listed runtime's newest release from its source and installs it.
/// Nothing is taken from the release package.
#[tauri::command]
pub(crate) async fn build_runtime(
    app: State<'_, App>,
    id: String,
    project: String,
    trusted: bool,
    command: Option<String>,
) -> Result<InstallOutcome> {
    let agreed = Agreed {
        project,
        trusted,
        command,
        version: None,
        stays: false,
    };
    install_or_build(&app, &id, agreed, true).await
}

/// What becomes of the installed package.
enum Next {
    /// It is the version already.
    Stays,
    New(runtime_install::Staged),
    /// The version before it is the wanted one.
    Previous,
}

/// Installs, updates or builds, and remembers whether the user stays on that
/// version.
async fn install_or_build(
    app: &State<'_, App>,
    id: &str,
    agreed: Agreed,
    build: bool,
) -> Result<InstallOutcome> {
    let stays = agreed.stays;
    let outcome = install_version(app, id, agreed, build).await?;
    let data = engine(app)?.data.clone();
    runtime_versions::set_stays(&data, id, stays)?;
    Ok(outcome)
}

/// The download or build runs without holding the launcher state; only
/// putting the package in place and importing it does.
async fn install_version(
    app: &State<'_, App>,
    id: &str,
    agreed: Agreed,
    build: bool,
) -> Result<InstallOutcome> {
    let computer = {
        let state = engine(app)?;
        if state.mock {
            return Err("Runtime installs are disabled in synthetic mode.".into());
        }
        if state.active.is_some() {
            return Err("Stop the session before installing a runtime".into());
        }
        state.computer()
    };
    let entry = runtime_list::current(&computer.data).offered(id)?.clone();
    if entry.kind == runtime_list::Kind::Pengvin {
        return build_pengvin(app, computer, entry, agreed).await;
    }
    runtime_install::consent(&computer.data, &entry, &agreed.project, agreed.trusted)?;
    let _slot = runtime_install::Slot::claim(&entry.id)?;
    let cancel = runtime_install::install_token();
    let (entry, release, next) = tauri::async_runtime::spawn_blocking(move || {
        let (tools, data) = (&computer.tools, &computer.data);
        let root = runtime_install::root(data, &entry.id);
        let installed = runtime_install::installed(data, &entry.id);
        let wanted = match &agreed.version {
            Some(version) => runtime_install::Wanted::Tag(version),
            None => runtime_install::Wanted::Newest {
                have: installed.as_ref().map(|had| had.tag.as_str()),
            },
        };
        let release = runtime_source::release(tools, data, &entry, wanted)?;
        let build = build || installed.as_ref().is_some_and(|had| had.built.is_some());
        // The version before the present one needs no download, and no build.
        if let Some(kept) = runtime_kept::kept(data, &entry.id)
            && kept.tag == release.tag
            && kept.built.is_some() == build
            && (build || runtime_install::current(Some(&kept), &release))
        {
            return Ok((entry, release, Next::Previous));
        }
        // First what the runtime needs: without it the package is no use.
        let step = match installed {
            _ if build => needs::Step::Build,
            Some(_) => needs::Step::Update,
            None => needs::Step::Install,
        };
        computer.get(
            entry.kind,
            step,
            &entry.id,
            agreed.command.as_deref(),
            &cancel,
        )?;
        let (mut release, staged) = if build {
            runtime_build::build_and_stage(
                tools,
                &computer.search(),
                data,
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
            let staged =
                runtime_install::download_and_stage(tools, data, &entry, &release, &cancel)?;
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
                |pin, path| runtime_build::download_pin(tools, pin, path),
            )?;
        }
        if staged.is_some() && release.extras_warning.is_none() {
            runtime_build::place_extras(entry.extras(), &package, &root.join("pins"), true)?;
        }
        // Checked on every update, so a tag that could not be looked up
        // once is looked up again.
        release.source_warning = runtime_install::check_source(&entry, &release, &package, |tag| {
            runtime_install::tag_commit(tools, &entry, tag)
        });
        let next = staged.map_or(Next::Stays, Next::New);
        Ok::<_, String>((entry, release, next))
    })
    .await
    .map_err(err)??;
    let mut state = engine(app)?;
    let (unchanged, staged) = match next {
        Next::Stays => (true, None),
        Next::New(staged) => (false, Some(staged)),
        Next::Previous => {
            return Ok(InstallOutcome {
                tag: state.exchange_version(&entry.id, false)?,
                id: entry.id,
                unchanged: false,
            });
        }
    };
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
    state.sweep_tools();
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
    computer: needs::Computer,
    entry: runtime_list::Entry,
    agreed: Agreed,
) -> Result<InstallOutcome> {
    let (homes, known, had) = {
        let state = engine(app)?;
        let homes = pengvin::Homes::of_user(&state.home);
        state.ready_for_pengvin(&homes)?;
        let known = state.runtime_of_pengvin(&homes);
        let had = known.as_deref().zip(pengvin_build::installed(&homes));
        let had = had.map(|(id, had)| state.change_from(id, &had.into(), false));
        (homes, known.is_some(), had)
    };
    runtime_install::consent_to(&entry, &agreed.project, agreed.trusted || known)?;
    let _slot = runtime_install::Slot::claim(&entry.id)?;
    if let Some(version) = &agreed.version
        && known
        && pengvin_build::kept(&homes).is_some_and(|kept| version.starts_with(&kept.commit))
    {
        let mut state = engine(app)?;
        let id = state
            .runtime_of_pengvin(&homes)
            .ok_or("PengVIn is not used any more. Try again.")?;
        return Ok(InstallOutcome {
            tag: state.exchange_version(&id, false)?,
            id,
            unchanged: false,
        });
    }
    let cancel = runtime_install::install_token();
    let (changed, version, homes) = tauri::async_runtime::spawn_blocking(move || {
        let build = pengvin_build::Build {
            tools: &computer.tools,
            homes: &homes,
            project: &entry.repo,
            wanted: agreed.version.as_deref(),
            seeds: &radicle::SEEDS,
            search: computer.search(),
            prepare: &|| {
                let step = needs::Step::Update;
                computer.get(
                    entry.kind,
                    step,
                    &entry.id,
                    agreed.command.as_deref(),
                    &cancel,
                )
            },
            log: computer.data.join("pengvin-build.log"),
            cancel: &cancel,
        };
        let changed = build.install()?;
        let version = pengvin_build::installed(&homes).map(|pengvin| pengvin.version);
        Ok::<_, String>((changed, version.unwrap_or_default(), homes))
    })
    .await
    .map_err(err)??;
    let mut state = engine(app)?;
    let id = state.pengvin_installed(&homes)?;
    if changed {
        state.version_changed(&id, had);
    }
    state.detect_capabilities();
    Ok(InstallOutcome {
        id,
        tag: version,
        unchanged: !changed,
    })
}

/// A version of a runtime for the user to choose from.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VersionView {
    #[serde(flatten)]
    version: runtime_install::Published,
    here: Option<Here>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Here {
    Present,
    Previous,
}

/// The versions a listed runtime's project publishes and Pierhead can install,
/// the newest first. Asked only when the user wants to see them.
#[tauri::command]
pub(crate) async fn runtime_versions(app: State<'_, App>, id: String) -> Result<Vec<VersionView>> {
    let (data, tools, homes) = {
        let state = engine(&app)?;
        if state.mock {
            return Err("Runtime installs are disabled in synthetic mode.".into());
        }
        let homes = pengvin::Homes::of_user(&state.home);
        (state.data.clone(), state.tools.clone(), homes)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let entry = runtime_list::current(&data).offered(&id)?.clone();
        let own = entry.kind == runtime_list::Kind::Pengvin;
        let (present, previous): (Option<runtime_install::Installed>, _) = if own {
            (
                pengvin_build::installed(&homes).map(Into::into),
                pengvin_build::kept(&homes).map(Into::into),
            )
        } else {
            (
                runtime_install::installed(&data, &id),
                runtime_kept::kept(&data, &id),
            )
        };
        let is = |version: &runtime_install::Published, here: &Option<_>| {
            here.as_ref()
                .is_some_and(|here: &runtime_install::Installed| match &here.built {
                    Some(built) if own => version.id.starts_with(&built.commit),
                    _ => version.id == here.tag,
                })
        };
        let versions = runtime_versions::published(&tools, &data, &entry)?;
        Ok(versions
            .into_iter()
            .map(|version| VersionView {
                here: if is(&version, &present) {
                    Some(Here::Present)
                } else {
                    is(&version, &previous).then_some(Here::Previous)
                },
                version,
            })
            .collect())
    })
    .await
    .map_err(err)?
}

/// Goes back to the version the last update of a runtime replaced, and stays
/// on it. Returns that version.
#[tauri::command]
pub(crate) fn go_back_runtime(app: State<'_, App>, id: String) -> Result<String> {
    let _slot = runtime_install::Slot::claim(&id)?;
    let mut state = engine(&app)?;
    let version = state.exchange_version(&id, true)?;
    runtime_versions::set_stays(&state.data, &id, true)?;
    Ok(version)
}

/// Keeps a runtime on its version, or lets it get updates again.
#[tauri::command]
pub(crate) fn set_runtime_stays(app: State<'_, App>, id: String, stays: bool) -> Result<()> {
    runtime_versions::set_stays(&engine(&app)?.data, &id, stays)
}

/// Deletes the version a runtime could go back to and returns the bytes freed.
#[tauri::command]
pub(crate) fn remove_previous_version(app: State<'_, App>, id: String) -> Result<u64> {
    let _slot = runtime_install::Slot::claim(&id)?;
    let state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session first".into());
    }
    let homes = pengvin::Homes::of_user(&state.home);
    if state.runtime_of_pengvin(&homes).as_deref() == Some(id.as_str()) {
        return pengvin_build::remove_kept(&homes);
    }
    installed_name(&state.data, &id)?;
    runtime_kept::remove(&state.data, &id)
}

/// Gets what an installed runtime needs to start and this computer lacks.
/// `command` is the one the user was shown for missing packages, if any.
#[tauri::command]
pub(crate) async fn set_up_runtime(
    app: State<'_, App>,
    id: String,
    command: Option<String>,
) -> Result<()> {
    let (computer, kind, root) = {
        let state = engine(&app)?;
        if state.active.is_some() {
            return Err("Stop the session first".into());
        }
        let (kind, root) = state.kind_of(&id).ok_or("Unknown runtime")?;
        (state.computer(), kind, root)
    };
    let _slot = runtime_install::Slot::claim(&id)?;
    let cancel = runtime_install::install_token();
    tauri::async_runtime::spawn_blocking(move || {
        let step = needs::Step::Play(&root);
        computer.get(kind, step, &id, command.as_deref(), &cancel)?;
        match computer.missing(kind, step) {
            Some(_) => Err(
                "Something is still missing. If host.json names other programs under \"tools\", check them."
                    .into(),
            ),
            None => Ok::<_, String>(()),
        }
    })
    .await
    .map_err(err)??;
    engine(&app)?.detect_capabilities();
    Ok(())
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
        let rust = runtime_build::remove_folder(&needs::rust(&data))?;
        return Ok(rust + pengvin_build::remove_build_files(&homes)?);
    }
    installed_name(&data, &id)?;
    let _slot = runtime_install::Slot::claim(&id)?;
    let rust = runtime_build::remove_folder(&needs::rust(&data))?;
    let freed = rust + runtime_build::remove_build_files(&data, &id)?;
    engine(&app)?.sweep_tools();
    Ok(freed)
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
        state.delete_pengvin(&homes)?;
    } else {
        state.delete_runtime(&id)?;
    }
    state.refresh_shortcuts()();
    state.sweep_tools();
    Ok(())
}

/// Removes a runtime the user brought along. Its folder in `root` stays, or
/// goes to the trash with `trash`. Returns the folder of the copy that is used
/// from now on, when the runtime has another one.
#[tauri::command]
pub(crate) fn remove_runtime(
    app: State<'_, App>,
    id: String,
    root: PathBuf,
    trash: bool,
) -> Result<Option<PathBuf>> {
    let _slot = runtime_install::Slot::claim(&id)?;
    let mut state = engine(&app)?;
    let used = state.remove_runtime(
        &id,
        &root,
        trash.then_some(&runtime_remove::to_trash as runtime_remove::Trash),
    )?;
    if !state.mock {
        state.refresh_shortcuts()();
    }
    state.sweep_tools();
    Ok(used)
}

/// Adds a removed runtime again that is still in its folder.
#[tauri::command]
pub(crate) fn restore_runtime(app: State<'_, App>, id: String, root: PathBuf) -> Result<()> {
    engine(&app)?.restore_runtime(&id, &root)
}

/// The runtime a shortcut asked for, once.
#[tauri::command]
pub(crate) fn asked_runtime(app: State<'_, App>) -> Result<Option<String>> {
    Ok(engine(&app)?.asked.take())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShortcutView {
    menu: bool,
    /// `None` without a Steam that could start the launcher.
    steam: Option<bool>,
    /// Why that Steam cannot.
    steam_note: Option<&'static str>,
}

/// The shortcuts of a runtime, with its name.
fn shortcuts_of(app: &App, id: &str) -> Result<(Shortcuts, String)> {
    let state = engine(app)?;
    if state.mock {
        return Err("Shortcuts are disabled in test mode.".into());
    }
    let name = state.adapter(id)?.name.clone();
    Ok((state.shortcuts(), name))
}

#[tauri::command(async)]
pub(crate) fn runtime_shortcuts(app: State<'_, App>, id: String) -> Result<ShortcutView> {
    let (shortcuts, _) = shortcuts_of(app.inner(), &id)?;
    Ok(ShortcutView {
        menu: shortcuts.in_menu(&id),
        steam: shortcuts.steam.as_ref().ok().map(|steam| steam.has(&id)),
        steam_note: shortcuts.steam.err().filter(|note| !note.is_empty()),
    })
}

#[tauri::command(async)]
pub(crate) fn set_menu_entry(app: State<'_, App>, id: String, wanted: bool) -> Result<()> {
    let (shortcuts, name) = shortcuts_of(app.inner(), &id)?;
    if wanted {
        shortcuts.add_to_menu(&id, &name)
    } else {
        shortcuts.remove_from_menu(&id)
    }
}

/// The page draws the pictures, as JPEG in base64.
#[derive(Deserialize)]
pub(crate) struct DrawnArt {
    portrait: String,
    wide: String,
    hero: String,
}

#[tauri::command(async)]
pub(crate) fn add_to_steam(app: State<'_, App>, id: String, art: DrawnArt) -> Result<()> {
    let art = steam::Art {
        portrait: drawn(&art.portrait)?,
        wide: drawn(&art.wide)?,
        hero: drawn(&art.hero)?,
    };
    let (shortcuts, name) = shortcuts_of(app.inner(), &id)?;
    shortcuts.add_to_steam(&id, &name, &art)
}

fn drawn(picture: &str) -> Result<Vec<u8>> {
    use base64::Engine as _;
    const MOST: usize = 8 * 1024 * 1024;
    let bytes = (picture.len() <= MOST)
        .then(|| {
            base64::engine::general_purpose::STANDARD
                .decode(picture)
                .ok()
        })
        .flatten()
        .ok_or("The picture could not be read")?;
    // Nothing there: the entry goes without it.
    if !bytes.is_empty() && image::guess_format(&bytes).ok() != Some(image::ImageFormat::Jpeg) {
        return Err("The picture is no JPEG".into());
    }
    Ok(bytes)
}

#[tauri::command(async)]
pub(crate) fn remove_from_steam(app: State<'_, App>, id: String) -> Result<()> {
    let (shortcuts, _) = shortcuts_of(app.inner(), &id)?;
    shortcuts.steam.map_err(str::to_owned)?.remove(&id)
}
