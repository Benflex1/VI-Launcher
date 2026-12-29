//! Tauri commands for the Mods page (M06). Thin: every command builds the
//! installation targets from the engine, takes `Engine::exclusive()` for
//! mutations and delegates to [`ModService`].
//!
//! None of these commands launches anything or changes how a session starts.

use super::catalogue::{self, Asset, Catalogue, Entry, Kind, List, Version};
use super::compile::Workshop;
use super::domain::{self, ManifestFamily};
use super::library::SourceKind;
use super::native::{Built, Source};
use super::offer::{self, Offer, Supply};
use super::pictures::{self, Size};
use super::service::{
    ConsentRequest, Edit, InstallRequest, Installed, IntegrityProblem, ModService, ModsView,
    PreviewView, Target,
};
use super::sets::{self, SetMod, SetOffer};
use crate::cancel::CancelToken;
use crate::contract::RuntimeContract;
use crate::needs::{self, Computer, Missing};
use crate::tools::Tools;
use crate::{App, Engine, OperationLease, Result, engine, err, runtime_install, runtime_list};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
    list: List,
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
    /// Its own symbol, an SVG file.
    icon: Option<String>,
}

impl Card {
    fn of(list: List, entry: &Entry) -> Self {
        let newest = entry.newest();
        Self {
            list,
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
            icon: entry.icon.clone(),
        }
    }
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogueView {
    list: List,
    /// When the publisher made the list; `None` without a stored copy.
    generated: Option<String>,
    mods: Vec<Card>,
    /// Why no mods are listed for this runtime, whatever the list holds.
    unavailable: Option<String>,
}

/// What the browser lists for a runtime: the mods that can be installed for
/// it, with everything they need ([`offer::fits`]).
fn browse(catalogue: Option<&Catalogue>, target: Option<&Target>) -> CatalogueView {
    let list = offer::list_for(target);
    let reason = target.and_then(|target| target.availability.reason());
    if let Some(reason) = reason {
        return CatalogueView {
            unavailable: Some(reason.into()),
            ..Default::default()
        };
    }
    CatalogueView {
        list,
        generated: catalogue.map(|catalogue| catalogue.generated.clone()),
        mods: catalogue.map_or_else(Vec::new, |catalogue| {
            catalogue
                .entries
                .iter()
                .filter(|entry| offer::fits(catalogue, entry, target).is_ok())
                .map(|entry| Card::of(list, entry))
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
    /// The page with exactly the code that is installed, for a mod nobody
    /// vouches for.
    code: Option<String>,
    vise_script: bool,
    /// Whose mod this one was made from.
    upstream: Option<String>,
    description: String,
    how_to_use: String,
    /// What its keys do, as a text for people.
    controls: String,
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
        let native = entry.newest().native.as_ref();
        Self {
            card: Card::of(catalogue.list, entry),
            vise_script: catalogue.list == List::Native && native.is_none(),
            code: native.map(|native| native.code.clone()),
            upstream: native.and_then(|native| native.upstream.clone()),
            description: entry.description.clone(),
            how_to_use: entry.how_to_use.clone(),
            controls: entry.controls.clone(),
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

fn listed(data: &Path, list: List, id: &str) -> Result<(Arc<Catalogue>, usize)> {
    let catalogue = catalogue::current(data, list).ok_or(NO_LIST)?;
    let at = catalogue
        .entries
        .iter()
        .position(|entry| entry.id == id)
        .ok_or("This mod is no longer in the list.")?;
    Ok((catalogue, at))
}

fn target<'a>(targets: &'a [Target], installation: Option<&str>) -> Option<&'a Target> {
    targets
        .iter()
        .find(|target| Some(target.installation.as_str()) == installation)
}

/// The data folder and the runtime to browse for: the one asked for, or the one
/// the page opens with.
fn browsed(app: &App, installation: Option<String>) -> Result<(PathBuf, Option<Target>)> {
    let state = engine(app)?;
    let targets = targets(&state);
    let installation =
        installation.or_else(|| default_installation(&targets, &state.prefs.selected));
    let target = target(&targets, installation.as_deref()).cloned();
    Ok((state.data.clone(), target))
}

/// The list of mods for an installation, from the stored copy. Never waits
/// for the network.
#[tauri::command]
pub(crate) async fn mods_catalogue(
    app: State<'_, App>,
    installation: Option<String>,
) -> Result<CatalogueView> {
    let (data, target) = browsed(app.inner(), installation)?;
    blocking(move || {
        let list = offer::list_for(target.as_ref());
        Ok(browse(
            catalogue::current(&data, list).as_deref(),
            target.as_ref(),
        ))
    })
    .await
}

/// Fetches a newer list for an installation, at most once an hour, and returns
/// whether there was one. The list in use stays when it fails.
#[tauri::command]
pub(crate) async fn mods_refresh_catalogue(
    app: State<'_, App>,
    installation: Option<String>,
) -> Result<bool> {
    let Some((data, tools)) = online(app.inner())? else {
        return Ok(false);
    };
    let (_, target) = browsed(app.inner(), installation)?;
    let list = offer::list_for(target.as_ref());
    blocking(move || catalogue::refresh(&tools, &data, list)).await
}

/// Finds the pictures of the listed mods when the list itself names none, and
/// returns whether there are other ones than before.
#[tauri::command]
pub(crate) async fn mods_refresh_pictures(
    app: State<'_, App>,
    installation: Option<String>,
) -> Result<bool> {
    let Some((data, tools)) = online(app.inner())? else {
        return Ok(false);
    };
    let (_, target) = browsed(app.inner(), installation)?;
    let list = offer::list_for(target.as_ref());
    blocking(move || catalogue::refresh_pictures(&tools, &data, list)).await
}

#[tauri::command]
pub(crate) async fn mods_catalogue_entry(
    app: State<'_, App>,
    installation: Option<String>,
    id: String,
) -> Result<ModPage> {
    let (data, target) = browsed(app.inner(), installation)?;
    blocking(move || {
        let (catalogue, at) = listed(&data, offer::list_for(target.as_ref()), &id)?;
        Ok(ModPage::of(&catalogue, &catalogue.entries[at]))
    })
    .await
}

/// One of a mod's pictures as a `data:` address. The window names the mod, not
/// an address, so it cannot make the launcher fetch anything else.
#[tauri::command]
pub(crate) async fn mods_picture(
    app: State<'_, App>,
    list: List,
    id: String,
    index: usize,
    size: Size,
) -> Result<String> {
    let (data, tools) = online(app.inner())?.ok_or("Not available in synthetic mode.")?;
    blocking(move || {
        let (catalogue, at) = listed(&data, list, &id)?;
        let address = catalogue.entries[at]
            .pictures
            .get(index)
            .ok_or("The mod has no such picture.")?;
        let picture = pictures::picture(&tools, &data, address, size)?;
        Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(picture)))
    })
    .await
}

/// An offer with what this computer lacks for it.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OfferView {
    #[serde(flatten)]
    offer: Offer,
    /// Programs a build needs and that are not there.
    missing: Option<Missing>,
}

impl OfferView {
    fn of(offer: Offer, computer: &Computer) -> Self {
        let built = offer.steps.iter().any(|step| step.built);
        Self {
            missing: built
                .then(|| computer.missing(NATIVE, needs::Step::Mod))
                .flatten(),
            offer,
        }
    }
}

/// Who installs a native mod, for what it needs: every native runtime needs the
/// same as PengVIn.
const NATIVE: runtime_list::Kind = runtime_list::Kind::Pengvin;

/// What working out an offer needs.
fn planning(app: &App) -> Result<(PathBuf, Vec<Target>, Computer)> {
    let state = engine(app)?;
    Ok((state.data.clone(), targets(&state), state.computer()))
}

/// The stored list for an installation.
fn list_of(data: &Path, targets: &[Target], installation: &str) -> Result<Arc<Catalogue>> {
    let list = offer::list_for(target(targets, Some(installation)));
    catalogue::current(data, list).ok_or_else(|| NO_LIST.into())
}

/// What installing a mod from the list does, for the page to show next to
/// Install. Needs no network.
#[tauri::command]
pub(crate) async fn mods_offer(
    app: State<'_, App>,
    installation: String,
    id: String,
) -> Result<OfferView> {
    let (data, targets, computer) = planning(app.inner())?;
    blocking(move || {
        let catalogue = list_of(&data, &targets, &installation)?;
        ModService::new(&data)
            .offer(&targets, &catalogue, &installation, &id)
            .map(|offer| OfferView::of(offer, &computer))
    })
    .await
}

/// A newer version of an installed mod.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateView {
    offer: OfferView,
    /// The mod in the list, with its pictures.
    card: Option<Card>,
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
    let (data, targets, computer) = planning(app.inner())?;
    blocking(move || updates_of(&data, &targets, &computer, &installation)).await
}

/// The updates for the mods of one runtime.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeUpdates {
    installation: String,
    name: String,
    updates: Vec<UpdateView>,
}

/// Like [`mods_updates`], for every runtime that has some.
#[tauri::command]
pub(crate) async fn mods_all_updates(app: State<'_, App>) -> Result<Vec<RuntimeUpdates>> {
    let (data, targets, computer) = planning(app.inner())?;
    blocking(move || {
        let mut all = vec![];
        for target in targets.iter().filter(|target| target.active) {
            let installation = target.installation.as_str();
            let updates = updates_of(&data, &targets, &computer, installation)?;
            if !updates.is_empty() {
                all.push(RuntimeUpdates {
                    installation: installation.to_owned(),
                    name: target.name.clone(),
                    updates,
                });
            }
        }
        Ok(all)
    })
    .await
}

fn updates_of(
    data: &Path,
    targets: &[Target],
    computer: &Computer,
    installation: &str,
) -> Result<Vec<UpdateView>> {
    let Ok(catalogue) = list_of(data, targets, installation) else {
        return Ok(vec![]);
    };
    let updates = ModService::new(data).updates(targets, &catalogue, installation)?;
    Ok(updates
        .into_iter()
        .map(|update| {
            let offer = OfferView::of(update.offer, computer);
            let entry = catalogue.entry(&offer.offer.id);
            UpdateView {
                card: entry.map(|entry| Card::of(catalogue.list, entry)),
                notes: entry
                    .map(|entry| entry.versions.iter().take(update.since))
                    .into_iter()
                    .flatten()
                    .map(VersionNotes::of)
                    .collect(),
                // Programs are only installed after a look at what they are.
                plain: update.plain && offer.missing.is_none(),
                offer,
            }
        })
        .collect())
}

/// Installs a mod from the list with everything it needs, exactly as the
/// offer with this `identity` said, and first the programs the offer lacked:
/// `command` is the one the user was shown for them. The download can be
/// cancelled and watched like a runtime's. The last step is refused while the
/// game runs.
#[tauri::command]
pub(crate) async fn mods_accept_offer(
    app: State<'_, App>,
    installation: String,
    id: String,
    identity: String,
    command: Option<String>,
) -> Result<Installed> {
    let agreed = Agreed {
        installation,
        identity,
        command,
    };
    install(
        app.inner(),
        agreed,
        move |service, targets, catalogue, here| service.offer(targets, catalogue, here, &id),
    )
    .await
}

/// The mods that are on, as one line of text to share or to take to another
/// runtime.
#[tauri::command]
pub(crate) async fn mods_share(app: State<'_, App>, installation: String) -> Result<String> {
    let service = ModService::new(&engine(app.inner())?.data);
    blocking(move || service.share(&installation)).await
}

/// A set's offer with what this computer lacks for it.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetView {
    mods: Vec<SetMod>,
    profile: String,
    offer: Option<OfferView>,
}

/// What adding a line from `mods_share` to an installation does. Needs no
/// network.
#[tauri::command]
pub(crate) async fn mods_set(
    app: State<'_, App>,
    installation: String,
    text: String,
) -> Result<SetView> {
    let (data, targets, computer) = planning(app.inner())?;
    blocking(move || {
        let set = sets::read(&text)?;
        let catalogue = list_of(&data, &targets, &installation)?;
        let SetOffer {
            mods,
            profile,
            offer,
        } = ModService::new(&data).set_offer(&targets, &catalogue, &installation, &set)?;
        Ok(SetView {
            mods,
            profile,
            offer: offer.map(|offer| OfferView::of(offer, &computer)),
        })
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
    command: Option<String>,
) -> Result<Installed> {
    let set = sets::read(&text)?;
    let agreed = Agreed {
        installation,
        identity,
        command,
    };
    install(
        app.inner(),
        agreed,
        move |service, targets, catalogue, here| {
            service
                .set_offer(targets, catalogue, here, &set)?
                .offer
                .ok_or_else(|| offer::CHANGED.into())
        },
    )
    .await
}

/// What the user saw before they pressed Install.
struct Agreed {
    installation: String,
    identity: String,
    command: Option<String>,
}

/// Gets the parts of an offer over the network, with progress.
struct Online<'a> {
    workshop: Workshop<'a>,
    total: u64,
}

impl Supply for Online<'_> {
    fn file(&self, step: &offer::Step, asset: &Asset, to: &Path, before: u64) -> Result<()> {
        let phase = format!("Downloading {}", step.name);
        runtime_install::fetch_file(
            self.workshop.tools,
            &asset.url,
            asset.size,
            to,
            self.workshop.cancel,
            |received| runtime_install::report(SLOT, &phase, before + received, self.total),
            |error| runtime_install::network_reason("GitHub", error),
        )
    }

    fn build(
        &self,
        step: &offer::Step,
        library: &str,
        source: &Source,
        at: &Path,
    ) -> Result<Built> {
        self.workshop.build(&step.name, library, source, at)
    }
}

/// Downloads or builds and installs what `work_out` offers, if it still has the
/// identity the user agreed to.
async fn install(
    app: &App,
    agreed: Agreed,
    work_out: impl FnOnce(&ModService, &[Target], &Catalogue, &str) -> Result<Offer> + Send + 'static,
) -> Result<Installed> {
    let (data, tools) = online(app)?.ok_or("Not available in synthetic mode.")?;
    let (targets_now, computer) = {
        let state = engine(app)?;
        if state.active.is_some() {
            return Err(SESSION_RUNNING.into());
        }
        (targets(&state), state.computer())
    };
    let _slot = runtime_install::Slot::claim(SLOT)?;
    let cancel = runtime_install::install_token();
    let (catalogue, download) = blocking(move || {
        let catalogue = list_of(&data, &targets_now, &agreed.installation)?;
        let service = ModService::new(&data);
        let offer = work_out(&service, &targets_now, &catalogue, &agreed.installation)?;
        if offer.identity != agreed.identity {
            return Err(offer::CHANGED.into());
        }
        if offer.steps.iter().any(|step| step.built) {
            let command = agreed.command.as_deref();
            computer.get(NATIVE, needs::Step::Mod, SLOT, command, &cancel)?;
        }
        let supply = Online {
            total: offer.download,
            workshop: Workshop {
                tools: &tools,
                search: computer.search(),
                log: data.join("mod-build.log"),
                id: SLOT,
                cancel: &cancel,
            },
        };
        let download = service.fetch(&catalogue, offer, &cancel, &supply)?;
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
    #[ignore = "uses the network and current entries"]
    fn pengvin_live_browser() {
        use super::{List, Tools, browse, catalogue};
        let data = tempfile::tempdir().unwrap();
        let tools = Tools::new(Default::default());
        let mut runtime = target("pengvin.00000000000000a1", "pengvin", true);
        runtime.availability = Availability::Available {
            contract: Box::new(crate::mods::plan::tests::native_capability()),
        };
        catalogue::refresh(&tools, data.path(), List::Native).unwrap();
        let list = catalogue::current(data.path(), List::Native).unwrap();
        let view = browse(Some(&list), Some(&runtime));
        for id in ["custom-radio", "vise", "no-honor", "no-relationship"] {
            let card = view
                .mods
                .iter()
                .find(|card| card.id == id)
                .unwrap_or_else(|| panic!("missing {id}"));
            println!("Found {} {:?}", card.name, card.categories);
        }
    }

    #[test]
    fn the_browser_lists_windows_mods_only_where_they_can_load() {
        use super::super::catalogue::tests::{catalogue, published};
        use super::{List, ModPage, browse};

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
        assert_eq!((native.mods.len(), native.list), (0, List::Native));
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
