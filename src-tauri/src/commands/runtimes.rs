//! Commands for Manage runtimes: import, selection, acceptance and installations.

use crate::*;

#[tauri::command]
pub(crate) fn rescan_runtimes(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before rescanning runtimes".into());
    }
    state.refresh()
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

/// Withdraws the executable and wrapper acceptance of a runtime's active
/// installation. Its next launch asks again.
#[tauri::command]
pub(crate) fn revoke_runtime_acceptance(app: State<'_, App>, id: String) -> Result<()> {
    let mut state = engine(&app)?;
    let runtime = state.adapter(&id)?.clone();
    state.registry.revoke(&runtime)
}

#[tauri::command]
pub(crate) fn import_runtime(
    app: State<'_, App>,
    folder: String,
    descriptor: Option<String>,
) -> Result<String> {
    let folder = PathBuf::from(folder);
    let descriptor = descriptor.map(PathBuf::from);
    engine(&app)?.import_runtime(&folder, descriptor.as_deref())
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
