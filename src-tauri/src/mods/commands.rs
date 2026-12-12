//! Tauri commands for the Mods page (M06). Thin: every command builds the
//! installation targets from the engine, takes `Engine::exclusive()` for
//! mutations and delegates to [`ModService`].
//!
//! None of these commands launches anything or changes how a session starts.

use super::domain::{self, ManifestFamily};
use super::library::{ModRecord, SourceKind};
use super::service::{
    ConsentRequest, Edit, IntegrityProblem, ModService, ModsView, PreviewView, Target,
};
use crate::cancel::CancelToken;
use crate::contract::{LifecyclePolicy, RuntimeContract};
use crate::{App, Engine, OperationLease, Result, engine, err};
use std::path::PathBuf;
use tauri::State;

const SESSION_RUNNING: &str =
    "Stop the running session before changing mods. The mod library never affects vanilla play.";

/// Every discovered installation with its shared mod support.
pub(crate) fn targets(state: &Engine) -> Vec<Target> {
    state
        .registry
        .installations()
        .iter()
        .map(|runtime| {
            let support = RuntimeContract::of(runtime, LifecyclePolicy::CURRENT)
                .capabilities
                .mods;
            Target {
                installation: runtime.installation_id(),
                runtime_id: runtime.id.clone(),
                name: runtime.name.clone(),
                version: runtime.version.clone(),
                root: runtime.root.display().to_string(),
                active: state
                    .adapters
                    .iter()
                    .any(|active| active.id == runtime.id && active.root == runtime.root),
                family: ManifestFamily::of(runtime.family),
                release: runtime.release.clone(),
                availability: domain::assess(&runtime.adapter, &support),
            }
        })
        .collect()
}

/// Targets, the service and the operation lease for one mutation.
fn mutation(app: &App) -> Result<(Vec<Target>, ModService, OperationLease)> {
    let state = engine(app)?;
    if state.active.is_some() {
        return Err(SESSION_RUNNING.into());
    }
    let lease = state.exclusive()?;
    Ok((targets(&state), ModService::new(&state.data), lease))
}

fn absolute(path: String) -> Result<PathBuf> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Choose a folder or archive with an absolute path".into());
    }
    if path.symlink_metadata().is_err() {
        return Err(format!(
            "Nothing was found at {}. Choose an existing mod folder or archive.",
            path.display()
        ));
    }
    Ok(path)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(err)?
}

#[tauri::command]
pub(crate) fn mods_state(app: State<'_, App>, installation: Option<String>) -> Result<ModsView> {
    let (targets, service, missing) = {
        let state = engine(app.inner())?;
        (
            targets(&state),
            ModService::new(&state.data),
            state.registry.detached(),
        )
    };
    let mut view = service.view(&targets, installation.as_deref());
    // Name the folder of each detached installation the launcher still has
    // a record of, as Runtimes → Missing installations does.
    for item in &mut view.detached {
        item.root = missing
            .iter()
            .find(|record| record.installation_id.as_str() == item.installation_id)
            .map(|record| record.root.clone());
    }
    Ok(view)
}

#[tauri::command]
pub(crate) async fn mods_preview(
    app: State<'_, App>,
    path: String,
    kind: SourceKind,
) -> Result<PreviewView> {
    let path = absolute(path)?;
    let service = ModService::new(&engine(app.inner())?.data);
    blocking(move || service.preview(&path, kind, &CancelToken::new())).await
}

#[tauri::command]
pub(crate) async fn mods_import(
    app: State<'_, App>,
    path: String,
    kind: SourceKind,
    digest: String,
    id: Option<String>,
) -> Result<ModRecord> {
    let path = absolute(path)?;
    let (_, service, lease) = mutation(app.inner())?;
    blocking(move || {
        let _lease = lease;
        service.import(
            &path,
            kind,
            &digest,
            id.as_deref(),
            crate::storage::now(),
            &CancelToken::new(),
        )
    })
    .await
}

#[tauri::command]
pub(crate) fn mods_remove_version(app: State<'_, App>, digest: String) -> Result<()> {
    let (_, service, _lease) = mutation(app.inner())?;
    service.remove_version(&digest)
}

#[tauri::command]
pub(crate) async fn mods_verify_library(app: State<'_, App>) -> Result<Vec<IntegrityProblem>> {
    let service = ModService::new(&engine(app.inner())?.data);
    blocking(move || Ok(service.verify_library())).await
}

#[tauri::command]
pub(crate) fn mods_edit(app: State<'_, App>, installation: String, edit: Edit) -> Result<()> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.edit(&targets, &installation, edit, crate::storage::now())
}

#[tauri::command]
pub(crate) fn mods_consent_request(
    app: State<'_, App>,
    installation: String,
    digest: String,
) -> Result<ConsentRequest> {
    let (targets, service) = {
        let state = engine(app.inner())?;
        (targets(&state), ModService::new(&state.data))
    };
    service.consent_request(&targets, &installation, &digest)
}

#[tauri::command]
pub(crate) fn mods_grant_consent(
    app: State<'_, App>,
    installation: String,
    digest: String,
    identity: String,
) -> Result<()> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.grant(
        &targets,
        &installation,
        &digest,
        &identity,
        crate::storage::now(),
    )
}

#[tauri::command]
pub(crate) fn mods_revoke_consent(
    app: State<'_, App>,
    installation: String,
    mod_id: String,
) -> Result<usize> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.revoke(&targets, &installation, &mod_id)
}

#[tauri::command]
pub(crate) async fn mods_deploy(
    app: State<'_, App>,
    installation: String,
    profile: String,
) -> Result<super::deploy::Pointer> {
    let (targets, service, lease) = mutation(app.inner())?;
    blocking(move || {
        let _lease = lease;
        service.deploy(&targets, &installation, &profile, crate::storage::now())
    })
    .await
}

#[tauri::command]
pub(crate) async fn mods_verify_deployment(
    app: State<'_, App>,
    installation: String,
    profile: String,
) -> Result<super::deploy::Pointer> {
    let (targets, service) = {
        let state = engine(app.inner())?;
        (targets(&state), ModService::new(&state.data))
    };
    blocking(move || service.verify_deployment(&targets, &installation, &profile)).await
}

#[tauri::command]
pub(crate) fn mods_rollback(
    app: State<'_, App>,
    installation: String,
    profile: String,
) -> Result<super::deploy::Pointer> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.rollback(&targets, &installation, &profile)
}

#[tauri::command]
pub(crate) fn mods_undeploy(
    app: State<'_, App>,
    installation: String,
    profile: String,
) -> Result<()> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.undeploy(&targets, &installation, &profile)
}

#[tauri::command]
pub(crate) fn mods_adopt_profiles(app: State<'_, App>, from: String, to: String) -> Result<usize> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.adopt(&targets, &from, &to)
}

#[tauri::command]
pub(crate) fn mods_forget_detached(app: State<'_, App>, installation: String) -> Result<()> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.forget_detached(&targets, &installation)
}

#[cfg(test)]
mod tests {
    use super::absolute;

    #[test]
    fn import_paths_must_be_absolute_and_exist() {
        let temp = tempfile::tempdir().unwrap();
        assert!(
            absolute("relative/mod".into())
                .unwrap_err()
                .contains("absolute path")
        );
        let missing = temp.path().join("missing-mod");
        let error = absolute(missing.display().to_string()).unwrap_err();
        assert!(error.contains("Nothing was found at"), "{error}");
        assert!(error.contains("missing-mod"), "{error}");
        assert_eq!(
            absolute(temp.path().display().to_string()).unwrap(),
            temp.path()
        );
    }
}
