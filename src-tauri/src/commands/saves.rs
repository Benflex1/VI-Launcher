//! Commands for the Saves page: backups, restore and save migration.

use crate::engine::BackupView;
use crate::*;

/// Off the main thread: a backup after a session may have to finish first.
#[tauri::command(async)]
pub(crate) fn saves(app: State<'_, App>) -> Result<(Vec<Profile>, Vec<BackupView>)> {
    let state = engine(&app)?;
    state.after.wait();
    let mut seen = BTreeSet::new();
    let mut profiles = state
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
                isolated: a.profile == "victory-hwrt"
                    || a.opt_in
                    || runtime_install::ours(&a.provenance)
                    || state.mock,
                accepts_saves: receiving_profile(&state, &a.profile).is_ok(),
                modded: false,
                available: path.is_some(),
                newest_save: path
                    .as_deref()
                    .and_then(|path| migration::newest_save(path, &a.save_layout)),
                inventory: path.and_then(|path| storage::inventory(&path).ok()),
            }
        })
        .collect::<Vec<_>>();
    let mod_profiles = mods::service::ModService::new(&state.data).profiles().ok();
    for saves in state.modded_saves() {
        let name = mod_profiles
            .as_ref()
            .and_then(|document| {
                document
                    .installations
                    .get(saves.runtime.installation_id().as_str())?
                    .profiles
                    .get(&saves.mod_profile)
            })
            .map_or(saves.mod_profile.as_str(), |profile| profile.name.as_str());
        profiles.push(Profile {
            runtime: vec![format!("{} with mods, {name}", saves.runtime.name)],
            isolated: false,
            accepts_saves: false,
            modded: true,
            available: true,
            newest_save: migration::newest_save(&saves.path, &saves.runtime.save_layout),
            inventory: storage::inventory(&saves.path).ok(),
            id: saves.id,
        });
    }
    Ok((profiles, state.backup_views()))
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
    let locks = state.exclusive()?;
    let source = state.save_dir(&profile)?;
    let data = state.data.clone();
    Ok(move || {
        let _locks = locks;
        operation(&data, &source, &profile)
    })
}

#[tauri::command]
pub(crate) async fn create_backup(
    app: State<'_, App>,
    profile: String,
    name: Option<String>,
) -> Result<storage::Backup> {
    let name = storage::backup_name(&name.unwrap_or_default())?;
    let run = save_operation(app.inner(), profile, |app, source, profile| {
        storage::backup_named(app, source, profile, "Manual backup", name).map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

/// Gives a backup a name; an empty one takes it away.
#[tauri::command]
pub(crate) async fn name_backup(
    app: State<'_, App>,
    id: String,
    name: String,
) -> Result<storage::Backup> {
    let name = storage::backup_name(&name)?;
    let (data, lease) = {
        let state = engine(app.inner())?;
        (state.data.clone(), state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        storage::name_backup(&data, &id, name).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) fn set_backup_after(app: State<'_, App>, enabled: bool) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.backup_after = Some(enabled);
    state.save_preferences(previous)
}

/// A profile saves can be added to: a vanilla save profile with versioned saves.
/// Modded saves are never a target.
#[derive(Clone, Debug)]
pub(crate) struct Receiver {
    root: PathBuf,
    relative: PathBuf,
    pub(crate) layout: adapters::SaveLayout,
}

impl Receiver {
    /// Its folder, which a runtime that never started may not have yet.
    pub(crate) fn path(&self) -> PathBuf {
        self.root.join(&self.relative)
    }

    /// Makes that folder if it is missing.
    pub(crate) fn ready(&self) -> Result<PathBuf> {
        storage::ensure_dir(&self.root, &self.relative).map_err(err)
    }
}

pub(crate) fn receiving_profile(state: &Engine, target: &str) -> Result<Receiver> {
    let owner = state
        .profile_owner(target)
        .ok()
        .filter(|owner| owner.receives_saves())
        .ok_or("Saves cannot be added to this profile")?;
    let relative = PathBuf::from(&owner.save_path);
    match storage::checked_dir(&owner.root, &relative) {
        Ok(_) => {}
        // A reviewed experimental build starts only with a save folder that was
        // prepared for it, so the launcher does not make one.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !owner.opt_in => {}
        Err(error) => return Err(err(error)),
    }
    Ok(Receiver {
        root: owner.root.clone(),
        relative,
        layout: owner.save_layout.clone(),
    })
}

/// The profile the selected runtime plays, and every other vanilla one.
/// `None` when nothing can be added to it.
pub(crate) fn followers(state: &Engine) -> Option<(String, Receiver, Vec<migration::Candidate>)> {
    let target = &state.adapter(&state.prefs.selected).ok()?.profile;
    let receiver = receiving_profile(state, target).ok()?;
    let mut seen = BTreeSet::from([target.as_str()]);
    let others = state
        .adapters
        .iter()
        .filter(|adapter| seen.insert(adapter.profile.as_str()))
        .filter_map(|adapter| {
            Some(migration::Candidate {
                profile: adapter.profile.clone(),
                name: adapter.name.clone(),
                path: state.profile(&adapter.profile).ok()?,
            })
        })
        .collect();
    Some((target.clone(), receiver, others))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Offer {
    target: String,
    #[serde(flatten)]
    latest: migration::Latest,
}

/// The saves the selected runtime could continue with: more recent progress in
/// another runtime's profile, unless the user said no to it.
#[tauri::command]
pub(crate) async fn latest_saves(app: State<'_, App>) -> Result<Option<Offer>> {
    let (target, receiver, others, declined) = {
        let state = engine(app.inner())?;
        if state.active.is_some() {
            return Ok(None);
        }
        let Some((target, receiver, others)) = followers(&state) else {
            return Ok(None);
        };
        let declined = state.prefs.declined_saves.get(&target).copied();
        (target, receiver, others, declined)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let latest = migration::latest(&others, &receiver.path(), &receiver.layout).map_err(err)?;
        Ok(latest
            .filter(|latest| declined.is_none_or(|declined| latest.saved > declined))
            .map(|latest| Offer { target, latest }))
    })
    .await
    .map_err(err)?
}

/// *Not now*: saves written up to `saved` are not offered to `target` again.
#[tauri::command]
pub(crate) fn decline_latest_saves(app: State<'_, App>, target: String, saved: u64) -> Result<()> {
    let mut state = engine(&app)?;
    state.profile_owner(&target)?;
    let previous = state.prefs.clone();
    state.prefs.declined_saves.insert(target, saved);
    state.save_preferences(previous)
}

/// Resolves a migration's two profiles. The source may be any save profile,
/// including the saves of a mod profile.
fn migration_profiles(state: &Engine, source: &str, target: &str) -> Result<(PathBuf, Receiver)> {
    if source == target {
        return Err("Choose a different profile to copy saves from".into());
    }
    Ok((state.save_dir(source)?, receiving_profile(state, target)?))
}

/// A folder or save file the user picked to import from.
fn picked_path(path: &str) -> Result<PathBuf> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Choose the folder or save file to import".into());
    }
    Ok(path)
}

#[tauri::command]
pub(crate) async fn plan_save_import(
    app: State<'_, App>,
    path: String,
    target: String,
    anyway: Option<bool>,
) -> Result<migration::Plan> {
    let picked = picked_path(&path)?;
    let receiver = receiving_profile(&*engine(app.inner())?, &target)?;
    let anyway = anyway.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let (to, layout) = (receiver.path(), &receiver.layout);
        let sources = migration::import_sources(&picked, &to, layout).map_err(err)?;
        migration::plan_sources(&sources, &to, layout, anyway).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn import_saves(
    app: State<'_, App>,
    path: String,
    target: String,
    confirmation: String,
    anyway: Option<bool>,
) -> Result<migration::Outcome> {
    if confirmation != target {
        return Err("Confirm the target profile before importing".into());
    }
    let picked = picked_path(&path)?;
    let anyway = anyway.unwrap_or(false);
    let (data, receiver, locks) = {
        let state = engine(app.inner())?;
        if state.active.is_some() {
            return Err("Stop the active session before changing saves".into());
        }
        let receiver = receiving_profile(&state, &target)?;
        (state.data.clone(), receiver, state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _locks = locks;
        let layout = &receiver.layout;
        let sources = migration::import_sources(&picked, &receiver.path(), layout).map_err(err)?;
        let to = receiver.ready()?;
        migration::migrate_sources(&data, &sources, &to, &target, layout, anyway).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn plan_save_migration(
    app: State<'_, App>,
    source: String,
    target: String,
    anyway: Option<bool>,
) -> Result<migration::Plan> {
    let (from, receiver) = migration_profiles(&*engine(app.inner())?, &source, &target)?;
    let anyway = anyway.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        migration::plan(&from, &receiver.path(), &receiver.layout, anyway).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn migrate_saves(
    app: State<'_, App>,
    source: String,
    target: String,
    confirmation: String,
    anyway: Option<bool>,
) -> Result<migration::Outcome> {
    if confirmation != target {
        return Err("Confirm the target profile before migrating".into());
    }
    let anyway = anyway.unwrap_or(false);
    let (data, from, receiver, locks) = {
        let state = engine(app.inner())?;
        if state.active.is_some() {
            return Err("Stop the active session before changing saves".into());
        }
        let (from, receiver) = migration_profiles(&state, &source, &target)?;
        (state.data.clone(), from, receiver, state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _locks = locks;
        let to = receiver.ready()?;
        migration::migrate(&data, &from, &to, &target, &receiver.layout, anyway).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) async fn inspect_backup(
    app: State<'_, App>,
    id: String,
) -> Result<Vec<storage::BackupFile>> {
    let data = engine(app.inner())?.data.clone();
    tauri::async_runtime::spawn_blocking(move || storage::inspect_backup(&data, &id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub(crate) async fn restore_backup(
    app: State<'_, App>,
    profile: String,
    id: String,
    confirmation: String,
) -> Result<storage::Backup> {
    if confirmation != id {
        return Err("Confirm the exact backup before restoring".into());
    }
    let moves = engine(app.inner())?.restore_moves(&profile, &id)?;
    let run = save_operation(app.inner(), profile, move |app, target, profile| {
        storage::restore_relocated(app, target, profile, &id, &moves).map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

#[tauri::command]
pub(crate) async fn delete_backup(
    app: State<'_, App>,
    id: String,
    confirmation: String,
) -> Result<storage::Backup> {
    if confirmation != id {
        return Err("Confirm the exact backup before deleting it".into());
    }
    let (data, lease) = {
        let state = engine(app.inner())?;
        (state.data.clone(), state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        storage::delete_backup(&data, &id).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Stores the snapshot limit and prunes right away when no session or operation is running.
/// Returns how many snapshots were removed.
#[tauri::command]
pub(crate) fn set_snapshot_limit(app: State<'_, App>, limit: u32) -> Result<usize> {
    if !SNAPSHOT_LIMITS.contains(&limit) {
        return Err("Unsupported snapshot limit".into());
    }
    let mut state = engine(&app)?;
    let previous = state.prefs.clone();
    state.prefs.snapshot_limit = Some(limit);
    state.save_preferences(previous)?;
    let Ok(_lease) = state.exclusive() else {
        return Ok(0);
    };
    let profiles: BTreeSet<_> = state.adapters.iter().map(|a| a.profile.clone()).collect();
    let mut removed = 0;
    for profile in profiles {
        removed += storage::prune_automatic(&state.data, &profile, limit as usize).map_err(err)?;
    }
    Ok(removed)
}
