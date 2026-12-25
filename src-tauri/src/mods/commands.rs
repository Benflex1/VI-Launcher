//! Tauri commands for the Mods page (M06). Thin: every command builds the
//! installation targets from the engine, takes `Engine::exclusive()` for
//! mutations and delegates to [`ModService`].
//!
//! None of these commands launches anything or changes how a session starts.

use super::catalogue::{self, Asset, Catalogue, Entry, Kind, Version};
use super::domain::{self, Availability, ManifestFamily};
use super::library::SourceKind;
use super::offer::{self, Offer};
use super::pictures::{self, Size};
use super::service::{
    ConsentRequest, Edit, InstallRequest, Installed, IntegrityProblem, ModService, ModsView,
    PreviewView, Target,
};
use super::sets::{self, SetOffer};
use crate::cancel::CancelToken;
use crate::contract::RuntimeContract;
use crate::tools::Tools;
use crate::{App, Engine, OperationLease, Result, engine, err, runtime_install};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::Serialize;
use std::path::{Path, PathBuf};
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
            let support = RuntimeContract::of(runtime).capabilities.mods;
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

/// The installation the Mods page opens on: the active installation of the
/// runtime selected for Play, whose mod profile Play uses.
fn default_installation(targets: &[Target], selected: &str) -> Option<String> {
    targets
        .iter()
        .find(|target| target.active && target.runtime_id == selected)
        .map(|target| target.installation.as_str().to_owned())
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
    let (targets, service, missing, selected) = {
        let state = engine(app.inner())?;
        (
            targets(&state),
            ModService::new(&state.data),
            state.registry.detached(),
            state.prefs.selected.clone(),
        )
    };
    let installation = installation.or_else(|| default_installation(&targets, &selected));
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

/// Takes the mod changes back that Play named after a failed session.
#[tauri::command]
pub(crate) async fn mods_take_back(app: State<'_, App>) -> Result<()> {
    let app = app.inner().clone();
    blocking(move || engine(&app)?.take_mods_back()).await
}

/// Imports a previewed package and enables it for modded Play
/// ([`ModService::install`]).
#[tauri::command]
pub(crate) async fn mods_import(app: State<'_, App>, request: InstallRequest) -> Result<Installed> {
    absolute(request.path.display().to_string())?;
    let (targets, service, lease) = mutation(app.inner())?;
    blocking(move || {
        let _lease = lease;
        service.install(
            &targets,
            &request,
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
pub(crate) fn mods_adopt_profiles(app: State<'_, App>, from: String, to: String) -> Result<usize> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.adopt(&targets, &from, &to)
}

#[tauri::command]
pub(crate) fn mods_forget_detached(app: State<'_, App>, installation: String) -> Result<()> {
    let (targets, service, _lease) = mutation(app.inner())?;
    service.forget_detached(&targets, &installation)
}

// -------------------------------------------------------------- catalogue ---

/// A mod in the list of the browser.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Card {
    id: String,
    name: String,
    author: String,
    summary: String,
    kind: Kind,
    categories: Vec<String>,
    downloads: u64,
    /// The newest version that can be offered.
    version: String,
    released: String,
    size: u64,
    /// How many pictures `mods_picture` can show.
    pictures: usize,
}

impl Card {
    fn of(entry: &Entry) -> Self {
        let newest = entry.newest();
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            author: entry.author.clone(),
            summary: entry.summary.clone(),
            kind: entry.kind,
            categories: entry.categories.clone(),
            downloads: entry.downloads,
            version: newest.version.clone(),
            released: newest.released.clone(),
            size: newest.asset.size,
            pictures: entry.pictures.len(),
        }
    }
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogueView {
    /// When the publisher made the list; `None` without a stored copy.
    generated: Option<String>,
    mods: Vec<Card>,
    /// Why no mods are listed for this runtime, whatever the list holds.
    unavailable: Option<String>,
}

const NATIVE_LIST: &str = "There is no signed list of mods for native Linux runtimes. You can add mods from a file or a folder.";

/// What the browser lists for a runtime: the mods that can be installed for
/// it, with everything they need ([`offer::fits`]).
fn browse(catalogue: Option<&Catalogue>, target: Option<&Target>) -> CatalogueView {
    let availability = target.map(|target| &target.availability);
    // The catalogue holds Windows mods only.
    let native = availability
        .and_then(Availability::contract)
        .is_some_and(|contract| offer::native(&contract.formats));
    let unavailable = if native {
        Some(NATIVE_LIST)
    } else {
        availability.and_then(Availability::reason)
    };
    if let Some(reason) = unavailable {
        return CatalogueView {
            unavailable: Some(reason.into()),
            ..Default::default()
        };
    }
    CatalogueView {
        generated: catalogue.map(|catalogue| catalogue.generated.clone()),
        mods: catalogue.map_or_else(Vec::new, |catalogue| {
            catalogue
                .entries
                .iter()
                .filter(|entry| offer::fits(catalogue, entry, target).is_ok())
                .map(Card::of)
                .collect()
        }),
        unavailable: None,
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct NeededMod {
    id: String,
    name: String,
    min: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionNotes {
    version: String,
    released: String,
    size: u64,
    changelog: String,
}

impl VersionNotes {
    fn of(version: &Version) -> Self {
        Self {
            version: version.version.clone(),
            released: version.released.clone(),
            size: version.asset.size,
            changelog: version.changelog.clone(),
        }
    }
}

/// A mod's own page.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModPage {
    #[serde(flatten)]
    card: Card,
    description: String,
    how_to_use: String,
    homepage: String,
    license: String,
    hotkeys: Vec<String>,
    requires: Vec<NeededMod>,
    /// Names of the listed mods it does not work with.
    conflicts: Vec<String>,
    versions: Vec<VersionNotes>,
}

impl ModPage {
    fn of(catalogue: &Catalogue, entry: &Entry) -> Self {
        let name = |id: &str| catalogue.entry(id).map(|entry| entry.name.clone());
        Self {
            card: Card::of(entry),
            description: entry.description.clone(),
            how_to_use: entry.how_to_use.clone(),
            homepage: entry.homepage.clone(),
            license: entry.license.clone(),
            hotkeys: entry.hotkeys.clone(),
            requires: entry
                .requires
                .iter()
                .map(|needed| NeededMod {
                    id: needed.id.clone(),
                    name: name(&needed.id).unwrap_or_else(|| needed.id.clone()),
                    min: needed.min.clone(),
                })
                .collect(),
            conflicts: entry.conflicts.iter().filter_map(|id| name(id)).collect(),
            versions: entry.versions.iter().map(VersionNotes::of).collect(),
        }
    }
}

const NO_LIST: &str = "The list of mods has not been read yet.";
/// The install that runs, for its progress.
const SLOT: &str = "mods";

/// The data folder and programs for work that needs no lease, or `None` in
/// synthetic mode, which never uses the network.
fn online(app: &App) -> Result<Option<(PathBuf, Tools)>> {
    let state = engine(app)?;
    Ok((!state.mock).then(|| (state.data.clone(), state.tools.clone())))
}

fn listed(data: &Path, id: &str) -> Result<(std::sync::Arc<Catalogue>, usize)> {
    let catalogue = catalogue::current(data).ok_or(NO_LIST)?;
    let at = catalogue
        .entries
        .iter()
        .position(|entry| entry.id == id)
        .ok_or("This mod is no longer in the list.")?;
    Ok((catalogue, at))
}

/// The list of mods for an installation, from the stored copy. Never waits
/// for the network.
#[tauri::command]
pub(crate) async fn mods_catalogue(
    app: State<'_, App>,
    installation: Option<String>,
) -> Result<CatalogueView> {
    let (data, targets, selected) = {
        let state = engine(app.inner())?;
        (
            state.data.clone(),
            targets(&state),
            state.prefs.selected.clone(),
        )
    };
    let installation = installation.or_else(|| default_installation(&targets, &selected));
    blocking(move || {
        let target = targets
            .iter()
            .find(|target| Some(target.installation.as_str()) == installation.as_deref());
        Ok(browse(catalogue::current(&data).as_deref(), target))
    })
    .await
}

/// Fetches a newer list, at most once an hour, and returns whether there was
/// one. The list in use stays when it fails.
#[tauri::command]
pub(crate) async fn mods_refresh_catalogue(app: State<'_, App>) -> Result<bool> {
    let Some((data, tools)) = online(app.inner())? else {
        return Ok(false);
    };
    blocking(move || catalogue::refresh(&tools, &data)).await
}

#[tauri::command]
pub(crate) async fn mods_catalogue_entry(app: State<'_, App>, id: String) -> Result<ModPage> {
    let data = engine(app.inner())?.data.clone();
    blocking(move || {
        let (catalogue, at) = listed(&data, &id)?;
        Ok(ModPage::of(&catalogue, &catalogue.entries[at]))
    })
    .await
}

/// One of a mod's pictures as a `data:` address. The window names the mod, not
/// an address, so it cannot make the launcher fetch anything else.
#[tauri::command]
pub(crate) async fn mods_picture(
    app: State<'_, App>,
    id: String,
    index: usize,
    size: Size,
) -> Result<String> {
    let (data, tools) = online(app.inner())?.ok_or("Not available in synthetic mode.")?;
    blocking(move || {
        let (catalogue, at) = listed(&data, &id)?;
        let address = catalogue.entries[at]
            .pictures
            .get(index)
            .ok_or("The mod has no such picture.")?;
        let picture = pictures::picture(&tools, &data, address, size)?;
        Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(picture)))
    })
    .await
}

/// What installing a mod from the list does, for the page to show next to
/// Install. Needs no network.
#[tauri::command]
pub(crate) async fn mods_offer(
    app: State<'_, App>,
    installation: String,
    id: String,
) -> Result<Offer> {
    let (data, targets) = {
        let state = engine(app.inner())?;
        (state.data.clone(), targets(&state))
    };
    blocking(move || {
        let (catalogue, _) = listed(&data, &id)?;
        ModService::new(&data).offer(&targets, &catalogue, &installation, &id)
    })
    .await
}

/// A newer version of an installed mod.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateView {
    offer: Offer,
    /// Whether it can be installed without a look at the mod's page first.
    plain: bool,
    /// What changed since the installed version, newest first.
    notes: Vec<VersionNotes>,
}

/// The newer versions of the mods Play loads, from the stored list. Needs no
/// network.
#[tauri::command]
pub(crate) async fn mods_updates(
    app: State<'_, App>,
    installation: String,
) -> Result<Vec<UpdateView>> {
    let (data, targets) = {
        let state = engine(app.inner())?;
        (state.data.clone(), targets(&state))
    };
    blocking(move || {
        let Some(catalogue) = catalogue::current(&data) else {
            return Ok(vec![]);
        };
        let updates = ModService::new(&data).updates(&targets, &catalogue, &installation)?;
        Ok(updates
            .into_iter()
            .map(|update| UpdateView {
                notes: catalogue
                    .entry(&update.offer.id)
                    .map(|entry| entry.versions.iter().take(update.since))
                    .into_iter()
                    .flatten()
                    .map(VersionNotes::of)
                    .collect(),
                plain: update.plain,
                offer: update.offer,
            })
            .collect())
    })
    .await
}

/// Installs a mod from the list with everything it needs, exactly as the
/// offer with this `identity` said. The download can be cancelled and
/// watched like a runtime's. The last step is refused while the game runs.
#[tauri::command]
pub(crate) async fn mods_accept_offer(
    app: State<'_, App>,
    installation: String,
    id: String,
    identity: String,
) -> Result<Installed> {
    install(app.inner(), identity, move |service, targets, catalogue| {
        service.offer(targets, catalogue, &installation, &id)
    })
    .await
}

/// The mods that are on, as one line of text to share or to take to another
/// runtime.
#[tauri::command]
pub(crate) async fn mods_share(app: State<'_, App>, installation: String) -> Result<String> {
    let service = ModService::new(&engine(app.inner())?.data);
    blocking(move || service.share(&installation)).await
}

/// What adding a line from `mods_share` to an installation does. Needs no
/// network.
#[tauri::command]
pub(crate) async fn mods_set(
    app: State<'_, App>,
    installation: String,
    text: String,
) -> Result<SetOffer> {
    let (data, targets) = {
        let state = engine(app.inner())?;
        (state.data.clone(), targets(&state))
    };
    blocking(move || {
        let set = sets::read(&text)?;
        let catalogue = catalogue::current(&data).ok_or(NO_LIST)?;
        ModService::new(&data).set_offer(&targets, &catalogue, &installation, &set)
    })
    .await
}

/// Installs a mod set, exactly as `mods_set` said.
#[tauri::command]
pub(crate) async fn mods_accept_set(
    app: State<'_, App>,
    installation: String,
    text: String,
    identity: String,
) -> Result<Installed> {
    let set = sets::read(&text)?;
    install(app.inner(), identity, move |service, targets, catalogue| {
        service
            .set_offer(targets, catalogue, &installation, &set)?
            .offer
            .ok_or_else(|| offer::CHANGED.into())
    })
    .await
}

/// Downloads and installs what `work_out` offers, if it still has the identity
/// the user agreed to.
async fn install(
    app: &App,
    identity: String,
    work_out: impl FnOnce(&ModService, &[Target], &Catalogue) -> Result<Offer> + Send + 'static,
) -> Result<Installed> {
    let (data, tools) = online(app)?.ok_or("Not available in synthetic mode.")?;
    let targets_now = {
        let state = engine(app)?;
        if state.active.is_some() {
            return Err(SESSION_RUNNING.into());
        }
        targets(&state)
    };
    let _slot = runtime_install::Slot::claim(SLOT)?;
    let cancel = runtime_install::install_token();
    let (catalogue, download) = blocking(move || {
        let catalogue = catalogue::current(&data).ok_or(NO_LIST)?;
        let service = ModService::new(&data);
        let offer = work_out(&service, &targets_now, &catalogue)?;
        if offer.identity != identity {
            return Err(offer::CHANGED.into());
        }
        let total = offer.download;
        let get = |step: &offer::Step, asset: &Asset, file: &Path, done: u64| {
            let phase = format!("Downloading {}", step.name);
            runtime_install::fetch_file(
                &tools,
                &asset.url,
                asset.size,
                file,
                &cancel,
                |received| runtime_install::report(SLOT, &phase, done + received, total),
                |error| {
                    let reason = runtime_install::network_reason("GitHub", error);
                    format!(
                        "Could not get {}: {reason} Nothing was installed.",
                        step.name
                    )
                },
            )
        };
        let download = service.fetch(&catalogue, offer, &cancel, get)?;
        Ok((catalogue, download))
    })
    .await?;
    let (targets, service, lease) = mutation(app)?;
    blocking(move || {
        let _lease = lease;
        service.accept(&targets, &catalogue, &download, crate::storage::now())
    })
    .await
}

/// Opens one of a mod's settings files, or the folder with them, in the
/// program the desktop has for it.
#[tauri::command]
pub(crate) async fn mods_open_settings(
    app: State<'_, App>,
    installation: String,
    profile: String,
    id: String,
    path: String,
) -> Result<()> {
    let (data, targets, tools) = {
        let state = engine(app.inner())?;
        (state.data.clone(), targets(&state), state.tools.clone())
    };
    blocking(move || {
        let service = ModService::new(&data);
        let file = service.settings_file(&targets, &installation, &profile, &id, &path)?;
        let opener = tools
            .find("xdg-open")
            .ok_or_else(|| format!("No opener (xdg-open) was found. Open {}.", file.display()))?;
        std::process::Command::new(opener)
            .arg(&file)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Could not open {}: {error}", file.display()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::{Target, absolute, default_installation};
    use crate::contract::InstallationId;
    use crate::mods::domain::Availability;

    fn target(id: &str, runtime: &str, active: bool) -> Target {
        Target {
            installation: InstallationId::parse(id).unwrap(),
            runtime_id: runtime.into(),
            name: runtime.into(),
            version: "1".into(),
            root: "/srv/synthetic".into(),
            active,
            family: None,
            release: None,
            availability: Availability::Unknown {
                reason: "test".into(),
            },
        }
    }

    /// The Mods page opens on the runtime Play uses, not on the first
    /// runtime with an active installation.
    #[test]
    fn the_mods_page_opens_on_the_runtime_selected_for_play() {
        let targets = [
            target("cnf-v124-amd.00000000000000a1", "cnf-v124-amd", true),
            target("larpcity.00000000000000b1", "larpcity", false),
            target("larpcity.00000000000000b2", "larpcity", true),
        ];
        assert_eq!(
            default_installation(&targets, "larpcity").as_deref(),
            Some("larpcity.00000000000000b2")
        );
        assert_eq!(
            default_installation(&targets, "cnf-v124-amd").as_deref(),
            Some("cnf-v124-amd.00000000000000a1")
        );
        assert_eq!(default_installation(&targets, "vodka"), None);
    }

    #[test]
    fn the_browser_lists_windows_mods_only_where_they_can_load() {
        use super::super::catalogue::tests::{catalogue, published};
        use super::{ModPage, browse};

        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        let mut vise = published("vise");
        vise["name"] = "VISE".into();
        let mut pets = published("companion-pets");
        pets["conflicts"] = serde_json::json!(["vise", "not-listed"]);
        let mut elsewhere = published("elsewhere");
        for version in elsewhere["versions"].as_array_mut().unwrap() {
            version["install"][0]["to"] = "{exe}/plugins/".into();
        }
        let list = catalogue(vec![pets, vise, elsewhere]);

        let runtime = |formats: &[&str]| {
            let mut contract = crate::mod_contract::tests::synthetic(&adapter);
            contract.formats = formats.iter().map(|format| (*format).into()).collect();
            let mut target = target("larpcity.037de6c51b5e8012", "larpcity", true);
            target.availability = Availability::Available {
                contract: Box::new(contract),
            };
            target
        };
        let native = browse(Some(&list), Some(&runtime(&["so"])));
        assert!(native.mods.is_empty());
        assert_eq!(native.unavailable.as_deref(), Some(super::NATIVE_LIST));
        let mut unknown = runtime(&["dll"]);
        unknown.availability = Availability::NoLoader {
            reason: "No loader here.".into(),
        };
        let none = browse(Some(&list), Some(&unknown));
        assert_eq!(none.unavailable.as_deref(), Some("No loader here."));
        let windows = browse(Some(&list), Some(&runtime(&["dll", "asi"])));
        assert_eq!(windows.mods.len(), 2, "not the one for another folder");
        assert_eq!(windows.mods[0].version, "1.10.0");
        assert_eq!(windows.unavailable, None);
        assert_eq!(browse(Some(&list), None).mods.len(), 2);
        let nothing = browse(None, None);
        assert_eq!((nothing.generated, nothing.mods.len()), (None, 0));

        let page = ModPage::of(&list, list.entry("companion-pets").unwrap());
        assert_eq!(page.requires[0].name, "VISE");
        assert_eq!(page.conflicts, ["VISE"]);
        assert_eq!(page.versions.len(), 3);
        let sent = serde_json::to_value(&page).unwrap();
        assert_eq!(sent["howToUse"], "");
        assert_eq!(sent["pictures"], 1, "how many, not where they are");
    }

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
