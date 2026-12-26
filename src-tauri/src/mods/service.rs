//! Mod-management service (M06): the one place the Mods page's IPC commands
//! go through. It composes the library, profiles, consent and deployments
//! for the installations the registry reports, and returns plain views.
//!
//! - **Organizing is always allowed.** Users may import, preview, remove
//!   versions and edit profiles (including which mods are enabled) for any
//!   attached installation.
//! - **Activation needs mod support:** a reviewed, verified contract, or the
//!   declaration of a runtime the user trusted. Selecting a
//!   profile for modded sessions and deploying are refused unless the
//!   installation's [`Availability`] is `Available`. Deployment happens only
//!   in [`ModService::prepare`], right before a modded Play, which then still
//!   has to pass `ModLaunch::authorize`.
//! - **Nothing moves between installations implicitly.** Detached profiles
//!   are kept read-only. Moving them is an explicit action that disables every
//!   mod and clears consent.
//! - **Vanilla never depends on this.** An unreadable `mod-profiles.json` is
//!   reported in the view and blocks only mod edits.
//!
//! Callers hold `Engine::exclusive()` for every mutating call.

use super::consent::{ConsentState, ConsentSubject, consent_identity};
use super::deploy::{Deployments, Pointer};
use super::domain::{Availability, Declaration, FileClass, ManifestFamily, ModManifest};
use super::files;
use super::library::{ImportOutcome, ImportPreview, Library, ModRecord, Source, SourceKind};
use super::plan::{Issue, LoadEntry, Plan, Severity};
use super::profiles::{self, ModProfiles};
use crate::cancel::CancelToken;
use crate::contract::InstallationId;
use crate::mod_contract::{
    InstallationChange, InstallationEvents, LaunchContribution, LoadedMods, ModContract, ModLaunch,
    ModLayout, ModMechanism, StateKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// One discovered installation, as the registry and the shared contract
/// describe it.
#[derive(Clone, Debug)]
pub struct Target {
    pub installation: InstallationId,
    pub runtime_id: String,
    pub name: String,
    pub version: String,
    pub root: String,
    pub active: bool,
    /// For displaying declared compatibility, even without mod support.
    pub family: Option<ManifestFamily>,
    pub release: Option<String>,
    pub availability: Availability,
}

impl Target {
    fn supported(&self) -> bool {
        self.availability.contract().is_some()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationView {
    pub installation_id: String,
    pub runtime_id: String,
    pub name: String,
    pub version: String,
    pub root: String,
    pub active: bool,
    pub availability: Availability,
    pub supported: bool,
    pub profiles: usize,
}

/// Profiles kept for an installation that is no longer discovered.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedView {
    pub installation_id: String,
    pub runtime_id: String,
    pub profiles: Vec<String>,
    pub enabled_mods: usize,
    pub consents: usize,
    /// Where the launcher last found the installation, while it still has
    /// a record (Runtimes → Missing installations); `None` once forgotten.
    pub root: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsedBy {
    pub installation_id: String,
    pub profile: String,
    pub detached: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionView {
    pub digest: String,
    pub name: String,
    pub version: Option<String>,
    pub source: Source,
    pub imported_at: u64,
    pub total_bytes: u64,
    pub files: usize,
    pub plugins: Vec<String>,
    pub data_files: usize,
    pub manifest: Option<ModManifest>,
    pub used_by: Vec<UsedBy>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryModView {
    pub id: String,
    pub name: String,
    /// Newest first.
    pub versions: Vec<VersionView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileModView {
    pub id: String,
    pub digest: String,
    pub enabled: bool,
    pub name: String,
    pub version: Option<String>,
    /// `None` when the version is missing from the library.
    pub consent: Option<ConsentState>,
    pub declaration: Option<Declaration>,
    pub plugins: Vec<String>,
    pub missing: bool,
    /// A newer library version of the same mod, if one was imported later.
    pub newer: Option<String>,
    /// Its settings files, inside the mod profile's folder.
    pub settings: Vec<String>,
    /// The version to go back to.
    pub previous: Option<Earlier>,
    /// It stays on this version.
    pub locked: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Earlier {
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueView {
    #[serde(flatten)]
    pub issue: Issue,
    pub blocking: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    pub issues: Vec<IssueView>,
    pub load_order: Vec<LoadEntry>,
    pub staged: usize,
    pub deployable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub updated: u64,
    pub mods: Vec<ProfileModView>,
    pub plan: PlanView,
    pub deployment: Option<Pointer>,
    pub deployment_problem: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesView {
    pub installation_id: String,
    pub supported: bool,
    pub selected: Option<String>,
    pub profiles: Vec<ProfileView>,
}

/// Everything the Mods page shows.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsView {
    /// Set when `mod-profiles.json` cannot be read. Profiles are then shown
    /// as unavailable and cannot be edited; nothing else is affected.
    pub problem: Option<String>,
    pub installations: Vec<InstallationView>,
    pub detached: Vec<DetachedView>,
    /// The installation whose profiles are shown.
    pub installation: Option<String>,
    pub library: Vec<LibraryModView>,
    pub profiles: Option<ProfilesView>,
}

/// The import preview as the page shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    pub source: Source,
    pub package_root: String,
    pub proposed_id: Option<String>,
    pub id_editable: bool,
    pub digest: String,
    pub total_bytes: u64,
    pub files: Vec<PreviewFile>,
    pub problems: Vec<super::domain::PackageProblem>,
    pub manifest: Option<ModManifest>,
    pub existing: Option<String>,
    pub other_versions: Vec<String>,
    pub importable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFile {
    pub path: String,
    pub size: u64,
    pub class: FileClass,
}

impl From<ImportPreview> for PreviewView {
    fn from(preview: ImportPreview) -> Self {
        let importable = preview.importable();
        Self {
            files: preview
                .scan
                .files
                .iter()
                .map(|file| PreviewFile {
                    path: file.path.clone(),
                    size: file.size,
                    class: file.class,
                })
                .collect(),
            source: preview.source,
            package_root: preview.package_root,
            proposed_id: preview.proposed_id,
            id_editable: preview.id_editable,
            digest: preview.scan.digest,
            total_bytes: preview.scan.total_bytes,
            problems: preview.scan.problems,
            manifest: preview.scan.manifest,
            existing: preview.existing,
            other_versions: preview.other_versions,
            importable,
        }
    }
}

/// The consent dialog's content: exactly what a grant is bound to.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentRequest {
    pub subject: ConsentSubject,
    /// Must be sent back unchanged to grant.
    pub identity: String,
    pub state: ConsentState,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityProblem {
    pub digest: String,
    pub id: String,
    pub problem: String,
}

/// A profile edit. Every variant is validated against the document.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "action",
    deny_unknown_fields
)]
pub enum Edit {
    CreateProfile {
        profile: String,
        name: String,
    },
    RenameProfile {
        profile: String,
        name: String,
    },
    DeleteProfile {
        profile: String,
    },
    /// `None` returns to vanilla.
    Select {
        profile: Option<String>,
    },
    AddMod {
        profile: String,
        digest: String,
    },
    UpdateMod {
        profile: String,
        digest: String,
    },
    SetEnabled {
        profile: String,
        mod_id: String,
        enabled: bool,
    },
    RemoveMod {
        profile: String,
        mod_id: String,
    },
    /// Takes the last change of a mod's version back.
    GoBack {
        profile: String,
        mod_id: String,
    },
    SetLocked {
        profile: String,
        mod_id: String,
        locked: bool,
    },
    Resolve {
        profile: String,
        path: String,
        winner: Option<String>,
    },
}

/// What the Mods page installs: a previewed package and, when a runtime is
/// found, the installation whose active profile receives it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRequest {
    pub path: PathBuf,
    pub kind: SourceKind,
    /// Content digest of the preview the user reviewed.
    pub digest: String,
    /// Mod id the user chose, for packages without `vi-mod.json`.
    pub id: Option<String>,
    pub installation: Option<String>,
    /// The user allowed this content's native code in the preview.
    pub allow_code: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub name: String,
    /// The profile it was added to.
    pub profile: Option<String>,
    pub enabled: bool,
    /// Blocking issues enabling it would add; it stays disabled.
    pub issues: Vec<IssueView>,
    /// It was an update of a mod that is on. The profile still has the version
    /// from before, enabled.
    pub kept: bool,
}

impl Installed {
    /// What became of the mod `name`, with the blocking `issues` it would add.
    pub(super) fn of(
        document: &ModProfiles,
        installation: &str,
        profile: &str,
        name: &str,
        issues: Vec<Issue>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            profile: Some(
                document.installations[installation].profiles[profile]
                    .name
                    .clone(),
            ),
            enabled: issues.is_empty(),
            issues: issues
                .into_iter()
                .map(|issue| IssueView {
                    issue,
                    blocking: true,
                })
                .collect(),
            kept: false,
        }
    }
}

/// Why a modded Play cannot start without enabled mods.
pub const NO_MODS_ENABLED: &str =
    "No mods are enabled. Enable one on the Mods page, or switch mods off on Play.";

pub struct ModService {
    data: PathBuf,
    pub(super) library: Library,
    pub(super) deployments: Deployments,
}

const UNSUPPORTED: &str = "Mods cannot be activated for this installation.";

impl ModService {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.to_path_buf(),
            library: Library::new(data),
            deployments: Deployments::new(data),
        }
    }

    fn document(&self) -> PathBuf {
        self.data.join(profiles::DOCUMENT)
    }

    /// The profile document. A newer, malformed or inconsistent document is
    /// an error and is never rewritten. Disarms recorded while it could not
    /// be read are applied first, so stale consent never returns.
    pub fn profiles(&self) -> Result<ModProfiles, String> {
        let mut document = ModProfiles::load(&self.document())?;
        let pending = self.pending_disarms()?;
        if !pending.is_empty() {
            for id in &pending {
                Self::disarm(&mut document, id);
            }
            self.save(&document)?;
            for id in &pending {
                fs::remove_file(self.disarm_dir().join(id)).map_err(|error| error.to_string())?;
            }
        }
        Ok(document)
    }

    /// `<data>/mods/disarm/<installation-id>`: installations whose mods must
    /// be disabled and consent cleared as soon as the document is readable.
    fn disarm_dir(&self) -> PathBuf {
        self.data.join("mods").join("disarm")
    }

    fn pending_disarms(&self) -> Result<Vec<String>, String> {
        let entries = match fs::read_dir(self.disarm_dir()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(format!("Cannot read pending mod changes: {error}")),
        };
        let mut ids = vec![];
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            let id = InstallationId::parse(name.to_str().unwrap_or_default())
                .map_err(|_| "The pending mod changes contain an unexpected entry".to_string())?;
            ids.push(id.as_str().to_string());
        }
        ids.sort();
        Ok(ids)
    }

    pub(super) fn save(&self, document: &ModProfiles) -> Result<(), String> {
        document.save(&self.document())
    }

    /// Startup work that must never block the launcher: removes library
    /// staging left by exited processes. Deployment journals are recovered
    /// by the shared transaction store with the managed store's journals.
    /// Rolls back interrupted deployments and removes abandoned imports.
    /// Never fails startup: a deployment that cannot be recovered is reported
    /// by its own verification at launch.
    pub fn startup(&self) {
        let _ = self.deployments.recover();
        self.library.sweep();
    }

    pub(super) fn target<'a>(
        targets: &'a [Target],
        installation: &str,
    ) -> Result<&'a Target, String> {
        targets
            .iter()
            .find(|target| target.installation.as_str() == installation)
            .ok_or_else(|| {
                "That installation is not available. Its mod profiles are kept unchanged.".into()
            })
    }

    // ---------------------------------------------------------------------
    // Views

    pub fn view(&self, targets: &[Target], chosen: Option<&str>) -> ModsView {
        let records = self.library.records();
        let (document, problem) = match self.profiles() {
            Ok(document) => (Some(document), None),
            Err(error) => (None, Some(error)),
        };
        let attached: BTreeSet<&str> = targets.iter().map(|t| t.installation.as_str()).collect();

        let installations = targets
            .iter()
            .map(|target| InstallationView {
                installation_id: target.installation.as_str().to_owned(),
                runtime_id: target.runtime_id.clone(),
                name: target.name.clone(),
                version: target.version.clone(),
                root: target.root.clone(),
                active: target.active,
                availability: target.availability.clone(),
                supported: target.supported(),
                profiles: document
                    .as_ref()
                    .and_then(|d| d.installations.get(target.installation.as_str()))
                    .map_or(0, |entry| entry.profiles.len()),
            })
            .collect();

        let detached = document
            .as_ref()
            .map(|document| {
                document
                    .installations
                    .iter()
                    .filter(|(id, entry)| !attached.contains(id.as_str()) && keeps_state(entry))
                    .map(|(id, entry)| DetachedView {
                        installation_id: id.clone(),
                        runtime_id: InstallationId::parse(id)
                            .map(|id| id.runtime_id().to_owned())
                            .unwrap_or_default(),
                        profiles: entry.profiles.values().map(|p| p.name.clone()).collect(),
                        enabled_mods: entry
                            .profiles
                            .values()
                            .flat_map(|p| &p.mods)
                            .filter(|m| m.enabled)
                            .count(),
                        consents: entry.consent.0.len(),
                        root: None,
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut used: BTreeMap<&str, Vec<UsedBy>> = BTreeMap::new();
        if let Some(document) = &document {
            for (installation, entry) in &document.installations {
                for profile in entry.profiles.values() {
                    for item in &profile.mods {
                        for digest in std::iter::once(&item.digest).chain(&item.previous) {
                            used.entry(digest.as_str()).or_default().push(UsedBy {
                                installation_id: installation.clone(),
                                profile: profile.name.clone(),
                                detached: !attached.contains(installation.as_str()),
                            });
                        }
                    }
                }
            }
        }
        let mut library: Vec<LibraryModView> = vec![];
        for record in &records {
            let version = VersionView {
                digest: record.digest.clone(),
                name: record.name.clone(),
                version: record.version.clone(),
                source: record.source.clone(),
                imported_at: record.imported_at,
                total_bytes: record.total_bytes,
                files: record.files.len(),
                plugins: plugins(record),
                data_files: record
                    .files
                    .iter()
                    .filter(|file| file.class == FileClass::Data)
                    .count(),
                manifest: record.manifest.clone(),
                used_by: used.remove(record.digest.as_str()).unwrap_or_default(),
            };
            match library.iter_mut().find(|item| item.id == record.id) {
                Some(item) => {
                    item.name.clone_from(&record.name);
                    item.versions.insert(0, version);
                }
                None => library.push(LibraryModView {
                    id: record.id.clone(),
                    name: record.name.clone(),
                    versions: vec![version],
                }),
            }
        }

        let installation = chosen
            .filter(|id| attached.contains(id))
            .map(str::to_owned)
            .or_else(|| {
                targets
                    .iter()
                    .find(|t| t.active)
                    .or(targets.first())
                    .map(|t| t.installation.as_str().to_owned())
            });
        let profiles = match (&document, &installation) {
            (Some(document), Some(installation)) => Self::target(targets, installation)
                .ok()
                .map(|target| self.profiles_view(document, target, &records)),
            _ => None,
        };
        ModsView {
            problem,
            installations,
            detached,
            installation,
            library,
            profiles,
        }
    }

    fn profiles_view(
        &self,
        document: &ModProfiles,
        target: &Target,
        records: &[ModRecord],
    ) -> ProfilesView {
        let key = target.installation.as_str();
        let entry = document.installations.get(key);
        let contract = target.availability.contract();
        let profiles = entry
            .map(|entry| {
                entry
                    .profiles
                    .iter()
                    .map(|(id, profile)| {
                        let mods = profile
                            .mods
                            .iter()
                            .map(|item| {
                                let record = records
                                    .iter()
                                    .find(|r| r.digest == item.digest && r.id == item.id);
                                let newest = records
                                    .iter()
                                    // The list's own updates are `updates`.
                                    .filter(|r| r.id == item.id && r.source.asset.is_none())
                                    .max_by_key(|r| (r.imported_at, r.digest.clone()));
                                ProfileModView {
                                    id: item.id.clone(),
                                    digest: item.digest.clone(),
                                    enabled: item.enabled,
                                    name: record
                                        .map_or_else(|| item.id.clone(), |r| r.name.clone()),
                                    version: record.and_then(|r| r.version.clone()),
                                    consent: record.map(|r| entry.consent.state(r)),
                                    // The list only offers what fits.
                                    declaration: record.filter(|r| r.source.asset.is_none()).map(
                                        |r| {
                                            Declaration::of(
                                                r.manifest.as_ref(),
                                                target.family,
                                                target.release.as_deref(),
                                            )
                                        },
                                    ),
                                    plugins: record.map(plugins).unwrap_or_default(),
                                    missing: record.is_none(),
                                    newer: newest
                                        .filter(|r| {
                                            r.digest != item.digest
                                                && record.is_none_or(|current| {
                                                    r.imported_at > current.imported_at
                                                })
                                        })
                                        .map(|r| r.digest.clone()),
                                    settings: match (record, contract) {
                                        (Some(record), Some(contract))
                                            if writes_beside_mods(contract) =>
                                        {
                                            files::settings(&self.state_root(key, id), record)
                                        }
                                        (_, Some(contract)) => self
                                            .own_folder(contract, key, id, &item.id)
                                            .map(|_| format!("{}/", item.id))
                                            .into_iter()
                                            .collect(),
                                        _ => vec![],
                                    },
                                    previous: item
                                        .previous
                                        .as_ref()
                                        .and_then(|had| records.iter().find(|r| r.digest == *had))
                                        .map(|r| Earlier {
                                            version: r.version.clone(),
                                        }),
                                    locked: item.locked,
                                }
                            })
                            .collect();
                        let plan = document
                            .analyse(key, id, records, contract)
                            .map(|plan| PlanView {
                                deployable: plan.deployable(),
                                staged: plan.staged.len(),
                                load_order: plan.load_order,
                                issues: plan
                                    .issues
                                    .into_iter()
                                    .map(|issue| IssueView {
                                        blocking: issue.severity() == Severity::Blocking,
                                        issue,
                                    })
                                    .collect(),
                            })
                            .unwrap_or_else(|_| PlanView {
                                issues: vec![],
                                load_order: vec![],
                                staged: 0,
                                deployable: false,
                            });
                        let (deployment, deployment_problem) =
                            match self.deployments.pointer(&target.installation, id) {
                                Ok(pointer) => (pointer, None),
                                Err(error) => (None, Some(error)),
                            };
                        ProfileView {
                            id: id.clone(),
                            name: profile.name.clone(),
                            created: profile.created,
                            updated: profile.updated,
                            mods,
                            plan,
                            deployment,
                            deployment_problem,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        ProfilesView {
            installation_id: key.to_owned(),
            supported: target.supported(),
            // A selection is only meaningful where it can be used.
            selected: entry
                .and_then(|entry| entry.active())
                .filter(|_| target.supported())
                .map(str::to_owned),
            profiles,
        }
    }

    // ---------------------------------------------------------------------
    // Library

    pub fn preview(
        &self,
        path: &Path,
        kind: SourceKind,
        cancel: &CancelToken,
    ) -> Result<PreviewView, String> {
        match kind {
            SourceKind::Folder => self.library.preview_folder(path),
            SourceKind::Archive => self.library.preview_archive(path, cancel),
        }
        .map(PreviewView::from)
    }

    pub fn import(
        &self,
        path: &Path,
        kind: SourceKind,
        digest: &str,
        id: Option<&str>,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<ModRecord, String> {
        let outcome = match kind {
            SourceKind::Folder => self.library.import_folder(path, digest, id, now),
            SourceKind::Archive => self.library.import_archive(path, digest, id, now, cancel),
        }?;
        Ok(match outcome {
            ImportOutcome::Added { record } | ImportOutcome::AlreadyPresent { record } => *record,
        })
    }

    /// Removes one library version. Refused while any profile (attached or
    /// detached) uses it. A prepared copy that still has it is out of date and
    /// goes too; Play prepares a new one. Grants for it are dropped.
    pub fn remove_version(&self, digest: &str) -> Result<(), String> {
        let mut document = self.profiles()?;
        let referenced = document.referenced_digests();
        if !referenced.contains(digest) {
            for (installation, profile) in self.deployments.with(digest)? {
                self.deployments.undeploy(&installation, &profile)?;
            }
        }
        self.library.remove(digest, &referenced)?;
        let records = self.library.records();
        let mut pruned = 0;
        for entry in document.installations.values_mut() {
            pruned += entry.consent.prune(&records);
        }
        if pruned > 0 {
            self.save(&document)?;
        }
        Ok(())
    }

    /// Re-hashes every library version. Returns the versions whose content
    /// no longer matches their record.
    pub fn verify_library(&self) -> Vec<IntegrityProblem> {
        self.library
            .records()
            .into_iter()
            .filter_map(|record| {
                self.library
                    .verify(&record.digest)
                    .err()
                    .map(|problem| IntegrityProblem {
                        digest: record.digest.clone(),
                        id: record.id.clone(),
                        problem,
                    })
            })
            .collect()
    }

    // ---------------------------------------------------------------------
    // Profiles

    pub fn edit(
        &self,
        targets: &[Target],
        installation: &str,
        edit: Edit,
        now: u64,
    ) -> Result<(), String> {
        let target = Self::target(targets, installation)?;
        let mut document = self.profiles()?;
        let record = |digest: &str| self.library.record(digest);
        match edit {
            Edit::CreateProfile { profile, name } => {
                document.create_profile(installation, &profile, &name, now)?
            }
            Edit::RenameProfile { profile, name } => {
                document.rename_profile(installation, &profile, &name, now)?
            }
            Edit::DeleteProfile { profile } => {
                document.delete_profile(installation, &profile)?;
                // Its generations go with it; vanilla never used them.
                self.deployments.undeploy(&target.installation, &profile)?;
            }
            Edit::Select { profile } => {
                if profile.is_some() && !target.supported() {
                    return Err(format!(
                        "{UNSUPPORTED} Vanilla stays selected. You can still organize profiles."
                    ));
                }
                document.select(installation, profile.as_deref())?
            }
            Edit::AddMod { profile, digest } => {
                document.add_mod(installation, &profile, &record(&digest)?, now)?
            }
            Edit::UpdateMod { profile, digest } => {
                document.update_mod(installation, &profile, &record(&digest)?, now)?;
            }
            Edit::SetEnabled {
                profile,
                mod_id,
                enabled,
            } => document.set_enabled(installation, &profile, &mod_id, enabled, now)?,
            Edit::RemoveMod { profile, mod_id } => {
                document.remove_mod(installation, &profile, &mod_id, now)?
            }
            Edit::GoBack { profile, mod_id } => {
                document.go_back(installation, &profile, &mod_id, now)?;
                let mods = &document.installations[installation].profiles[&profile].mods;
                for item in mods.iter().filter(|item| item.id == mod_id) {
                    record(&item.digest)?;
                }
            }
            Edit::SetLocked {
                profile,
                mod_id,
                locked,
            } => document.set_locked(installation, &profile, &mod_id, locked)?,
            Edit::Resolve {
                profile,
                path,
                winner,
            } => document.resolve(installation, &profile, &path, winner.as_deref(), now)?,
        }
        self.save(&document)
    }

    /// Where a mod profile keeps what its sessions write.
    fn state_root(&self, installation: &str, profile: &str) -> PathBuf {
        let state = self.data.join(super::deploy::MOD_STATE);
        state.join(installation).join(profile)
    }

    /// The folder a native mod gets from its loader for what it writes and for
    /// what the player gives it, such as music. It is there after the first
    /// Play with the mod.
    fn own_folder(
        &self,
        contract: &ModContract,
        installation: &str,
        profile: &str,
        id: &str,
    ) -> Option<PathBuf> {
        let root = self.state_root(installation, profile).canonicalize().ok()?;
        let mut bindings = contract.modded.state.bindings(&root).into_iter();
        let own = bindings.find(|binding| binding.slot.kind == StateKind::ModData)?;
        let folder = own.source.join("data").join(id);
        // Mods write there, so nothing in the path may lead elsewhere.
        (folder.canonicalize().ok()? == folder && folder.is_dir()).then_some(folder)
    }

    /// One of a mod's settings files, or its folder, for an editor.
    pub fn settings_file(
        &self,
        targets: &[Target],
        installation: &str,
        profile: &str,
        id: &str,
        path: &str,
    ) -> Result<PathBuf, String> {
        let target = Self::target(targets, installation)?;
        let contract = target.availability.contract();
        let document = self.profiles()?;
        let item = document
            .installations
            .get(installation)
            .and_then(|entry| entry.profiles.get(profile))
            .and_then(|profile| profile.mods.iter().find(|item| item.id == id))
            .ok_or("That mod is not in this profile")?;
        if !contract.is_some_and(writes_beside_mods) {
            return contract
                .filter(|_| path.strip_suffix('/') == Some(id))
                .and_then(|contract| self.own_folder(contract, installation, profile, id))
                .ok_or_else(|| "This mod has no folder of its own here.".into());
        }
        files::open(
            &self.state_root(installation, profile),
            &self.library.record(&item.digest)?,
            &self.library.content_dir(&item.digest)?,
            path,
        )
    }

    // ---------------------------------------------------------------------
    // Consent

    pub fn consent_request(
        &self,
        targets: &[Target],
        installation: &str,
        digest: &str,
    ) -> Result<ConsentRequest, String> {
        Self::target(targets, installation)?;
        let record = self.library.record(digest)?;
        let document = self.profiles()?;
        let state = document
            .installations
            .get(installation)
            .map_or(ConsentState::Required, |entry| entry.consent.state(&record));
        let subject = ConsentSubject::of(&record);
        Ok(ConsentRequest {
            identity: subject.identity(),
            subject,
            state,
        })
    }

    /// Records consent for exactly the subject the user reviewed: `identity`
    /// must still match the version's current identity.
    pub fn grant(
        &self,
        targets: &[Target],
        installation: &str,
        digest: &str,
        identity: &str,
        now: u64,
    ) -> Result<(), String> {
        Self::target(targets, installation)?;
        let record = self.library.record(digest)?;
        self.library.verify(digest)?;
        if consent_identity(&record) != identity {
            return Err("This mod changed after you reviewed it. Review it again.".into());
        }
        if !ConsentSubject::of(&record).runs_code() {
            return Err("This mod contains no native code; no consent is needed.".into());
        }
        let mut document = self.profiles()?;
        document
            .installations
            .entry(installation.to_owned())
            .or_default()
            .consent
            .grant(&record, now);
        self.save(&document)
    }

    pub fn revoke(
        &self,
        targets: &[Target],
        installation: &str,
        mod_id: &str,
    ) -> Result<usize, String> {
        Self::target(targets, installation)?;
        let mut document = self.profiles()?;
        let removed = document
            .installations
            .get_mut(installation)
            .map_or(0, |entry| entry.consent.revoke_mod(mod_id));
        self.save(&document)?;
        Ok(removed)
    }

    // ---------------------------------------------------------------------
    // Installing and preparing

    /// Imports a reviewed package and makes it part of modded Play for one
    /// installation: the package goes into the library, the installation's
    /// active profile (Default, created when there is none) uses this
    /// version, and the mod is enabled. Its native code is allowed only when
    /// the user ticked that in the preview, which showed this exact content.
    /// A mod that would add a blocking issue stays disabled and the issues
    /// are returned. Without an installation it is only imported.
    pub fn install(
        &self,
        targets: &[Target],
        request: &InstallRequest,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<Installed, String> {
        let target = request
            .installation
            .as_deref()
            .map(|id| Self::target(targets, id))
            .transpose()?;
        // An unreadable profile document refuses before anything is copied.
        let document = target.map(|_| self.profiles()).transpose()?;
        let record = self.import(
            &request.path,
            request.kind,
            &request.digest,
            request.id.as_deref(),
            now,
            cancel,
        )?;
        let (Some(target), Some(mut document)) = (target, document) else {
            return Ok(Installed {
                name: record.name,
                profile: None,
                enabled: false,
                issues: vec![],
                kept: false,
            });
        };
        let key = target.installation.as_str();
        let profile = Self::active_profile(&mut document, key, now)?;
        let added = self.enrol(
            &mut document,
            target,
            &profile,
            std::slice::from_ref(&record),
            request.allow_code,
            now,
        )?;
        self.save(&document)?;
        Ok(Installed::of(&document, key, &profile, &record.name, added))
    }

    /// The profile Play uses, created when there is none.
    pub(super) fn active_profile(
        document: &mut ModProfiles,
        installation: &str,
        now: u64,
    ) -> Result<String, String> {
        let active = document
            .installations
            .get(installation)
            .and_then(|entry| entry.active());
        if let Some(profile) = active {
            return Ok(profile.to_owned());
        }
        let (id, name) = profiles::DEFAULT_PROFILE;
        document.create_profile(installation, id, name, now)?;
        Ok(id.to_owned())
    }

    /// Puts library versions into a profile, in place of other versions of the
    /// same mods, and enables them. `records` starts with what the later ones
    /// need. When enabling them all adds blocking issues, these are returned
    /// and only as many from the start are enabled as add none. `allow_code`
    /// says that the user was asked about exactly this content.
    pub(super) fn enrol(
        &self,
        document: &mut ModProfiles,
        target: &Target,
        profile: &str,
        records: &[ModRecord],
        allow_code: bool,
        now: u64,
    ) -> Result<Vec<Issue>, String> {
        let key = target.installation.as_str();
        for record in records {
            let present = document.installations[key].profiles[profile]
                .mods
                .iter()
                .any(|item| item.id == record.id);
            if present {
                document.update_mod(key, profile, record, now)?;
            } else {
                document.add_mod(key, profile, record, now)?;
            }
            if allow_code && ConsentSubject::of(record).runs_code() {
                self.library.verify(&record.digest)?;
                document
                    .installations
                    .entry(key.to_owned())
                    .or_default()
                    .consent
                    .grant(record, now);
            }
        }
        let library = self.library.records();
        let contract = target.availability.contract();
        // Enables the first `count`, and says what blocks then.
        let mut enable = |count: usize| {
            for (at, record) in records.iter().enumerate() {
                document.set_enabled(key, profile, &record.id, at < count, now)?;
            }
            let plan = document.analyse(key, profile, &library, contract)?;
            let mut issues = plan.issues;
            issues.retain(|issue| issue.severity() == Severity::Blocking);
            Ok::<_, String>(issues)
        };
        let before = enable(0)?;
        let mut problems = vec![];
        for count in (1..=records.len()).rev() {
            let mut added = enable(count)?;
            added.retain(|issue| !before.contains(issue));
            if added.is_empty() {
                return Ok(problems);
            }
            if problems.is_empty() {
                problems = added;
            }
        }
        enable(0)?;
        Ok(problems)
    }

    /// Turns a mod on, unless that would add something that blocks Play.
    pub(super) fn turn_on(
        &self,
        document: &mut ModProfiles,
        target: &Target,
        profile: &str,
        id: &str,
        now: u64,
    ) -> Result<(), String> {
        let key = target.installation.as_str();
        let library = self.library.records();
        let blocking = |document: &ModProfiles| {
            let plan = document.analyse(key, profile, &library, target.availability.contract())?;
            let issues = plan.issues.into_iter();
            Ok::<Vec<_>, String>(
                issues
                    .filter(|issue| issue.severity() == Severity::Blocking)
                    .collect(),
            )
        };
        let before = blocking(document)?;
        document.set_enabled(key, profile, id, true, now)?;
        if blocking(document)?
            .iter()
            .any(|issue| !before.contains(issue))
        {
            document.set_enabled(key, profile, id, false, now)?;
        }
        Ok(())
    }

    /// The active profile and what Play has to load for it.
    fn wanted(
        &self,
        installation: &InstallationId,
        contract: &ModContract,
    ) -> Result<(String, Plan), String> {
        let document = self.profiles()?;
        let entry = document
            .installations
            .get(installation.as_str())
            .ok_or(NO_MODS_ENABLED)?;
        let profile = entry.active().ok_or(NO_MODS_ENABLED)?;
        if !entry.profiles[profile].mods.iter().any(|item| item.enabled) {
            return Err(NO_MODS_ENABLED.into());
        }
        let plan = document.analyse(
            installation.as_str(),
            profile,
            &self.library.records(),
            Some(contract),
        )?;
        if !plan.deployable() {
            let count = plan
                .issues
                .iter()
                .filter(|issue| issue.severity() == Severity::Blocking)
                .count();
            return Err(if count == 1 {
                "The mods cannot be prepared: 1 problem on the Mods page needs attention. \
                 Fix it, or switch mods off on Play."
                    .into()
            } else {
                format!(
                    "The mods cannot be prepared: {count} problems on the Mods page need attention. \
                     Fix them, or switch mods off on Play."
                )
            });
        }
        Ok((profile.to_owned(), plan))
    }

    /// Whether the active profile changed since its mods were prepared. Looks
    /// at no mod file; Play finds a damaged copy.
    pub fn behind(&self, installation: &InstallationId, contract: &ModContract) -> bool {
        let Ok((profile, plan)) = self.wanted(installation, contract) else {
            return false;
        };
        let pointer = self.deployments.pointer(installation, &profile);
        !pointer.is_ok_and(|pointer| {
            pointer.is_some_and(|pointer| pointer.current.plan == Some(plan.fingerprint()))
        })
    }

    /// Makes the active profile's deployment match its current plan, ahead of
    /// a modded session or right before it. Deploys only when the profile
    /// changed since the live generation was built or that generation is
    /// damaged. Every failure is an error: a modded Play never starts without
    /// its mods.
    pub fn prepare(
        &self,
        installation: &InstallationId,
        contract: &ModContract,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        let (profile, plan) = self.wanted(installation, contract)?;
        let fingerprint = plan.fingerprint();
        let current = self
            .deployments
            .verify(installation, &profile)
            .is_ok_and(|(pointer, _)| {
                pointer.current.plan.as_deref() == Some(fingerprint.as_str())
            });
        if !current {
            self.deployments
                .deploy(installation, &profile, &plan, &self.library, now, cancel)?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------------
    // Installation changes

    /// Explicitly moves the profiles of a detached installation to an
    /// attached one. Every mod is disabled, consent is cleared and the old
    /// deployments are removed: nothing that could run carries over.
    pub fn adopt(&self, targets: &[Target], from: &str, to: &str) -> Result<usize, String> {
        let target = Self::target(targets, to)?;
        if targets.iter().any(|t| t.installation.as_str() == from) {
            return Err("Those profiles belong to an installation that is still available".into());
        }
        let from_id = InstallationId::parse(from)?;
        let mut document = self.profiles()?;
        let profile_ids: Vec<String> = document
            .installations
            .get(from)
            .map(|entry| entry.profiles.keys().cloned().collect())
            .unwrap_or_default();
        document.relocate(from, target.installation.as_str())?;
        let disabled = Self::disarm(&mut document, to);
        self.save(&document)?;
        for profile in profile_ids {
            self.deployments.undeploy(&from_id, &profile)?;
        }
        Ok(disabled)
    }

    /// Deletes the kept profiles, grants and deployments of an installation
    /// that is no longer discovered. Only on explicit request.
    pub fn forget_detached(&self, targets: &[Target], installation: &str) -> Result<(), String> {
        if targets
            .iter()
            .any(|t| t.installation.as_str() == installation)
        {
            return Err("That installation is still available".into());
        }
        let id = InstallationId::parse(installation)?;
        let mut document = self.profiles()?;
        let entry = document
            .installations
            .remove(installation)
            .ok_or("No mod profiles belong to that installation")?;
        self.save(&document)?;
        for profile in entry.profiles.keys() {
            self.deployments.undeploy(&id, profile)?;
        }
        Ok(())
    }

    /// Deletes everything kept for an installation the user removed: profiles,
    /// code consent and deployments. Mods stay in the library, and the saves of
    /// modded sessions stay where they are.
    pub fn forget_removed(&self, installation: &InstallationId) -> Result<(), String> {
        let mut document = self.profiles()?;
        if document
            .installations
            .remove(installation.as_str())
            .is_some()
        {
            self.save(&document)?;
        }
        self.deployments.undeploy_installation(installation)
    }

    /// The installation's runtime changed in place (for example a relocation
    /// to a different executable): disable every mod, clear consent and
    /// remove its deployments. Profiles and their contents are kept.
    pub fn runtime_changed(&self, installation: &InstallationId) -> Result<usize, String> {
        let mut document = match self.profiles() {
            Ok(document) => document,
            Err(error) => {
                // Fail closed without touching the unreadable document: every
                // deployment goes now, and the disarm is applied once the
                // document can be read again.
                crate::storage::private_dir(&self.disarm_dir())
                    .map_err(|error| error.to_string())?;
                fs::write(self.disarm_dir().join(installation.as_str()), b"")
                    .map_err(|error| error.to_string())?;
                self.deployments.undeploy_installation(installation)?;
                return Err(error);
            }
        };
        let key = installation.as_str();
        let Some(entry) = document.installations.get(key) else {
            return Ok(0);
        };
        let profile_ids: Vec<String> = entry.profiles.keys().cloned().collect();
        let disabled = Self::disarm(&mut document, key);
        self.save(&document)?;
        for profile in profile_ids {
            self.deployments.undeploy(installation, &profile)?;
        }
        Ok(disabled)
    }

    fn disarm(document: &mut ModProfiles, installation: &str) -> usize {
        let Some(entry) = document.installations.get_mut(installation) else {
            return 0;
        };
        entry.consent.0.clear();
        entry.selected = None;
        let mut disabled = 0;
        for profile in entry.profiles.values_mut() {
            for item in &mut profile.mods {
                disabled += usize::from(item.enabled);
                item.enabled = false;
            }
        }
        disabled
    }
}

/// Whether an installation's entry holds anything the user would lose or
/// that could apply again: profiles or code consent. The Mods page lists a
/// detached installation exactly when this holds.
fn keeps_state(entry: &crate::mods::profiles::InstallationProfiles) -> bool {
    !entry.profiles.is_empty() || !entry.consent.0.is_empty()
}

fn plugins(record: &ModRecord) -> Vec<String> {
    record
        .files
        .iter()
        .filter(|file| file.class == FileClass::NativePlugin)
        .map(|file| file.path.clone())
        .collect()
}

/// What a modded session would load: the live generation of the selected
/// profile. Rollback deliberately makes an older generation live, so this is
/// the deployment, not a fresh analysis of the profile. Nothing selected is
/// vanilla; an unreadable profile document is an error, never vanilla, so a
/// requested modded session cannot silently start without its mods. The
/// result still has to pass `ModLaunch::authorize`, which checks support,
/// consent and the deployment digest.
impl LaunchContribution for ModService {
    fn prepare(
        &self,
        installation: &InstallationId,
        contract: &ModContract,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        ModService::prepare(self, installation, contract, now, cancel)
    }

    fn for_launch(&self, installation: &InstallationId) -> Result<ModLaunch, String> {
        let document = self.profiles()?;
        let Some(entry) = document.installations.get(installation.as_str()) else {
            return Ok(ModLaunch::Vanilla);
        };
        let Some(profile) = entry.active() else {
            return Ok(ModLaunch::Vanilla);
        };
        self.deployments
            .launch(installation, profile, &self.library, &entry.consent)
    }

    fn folder(
        &self,
        launch: &ModLaunch,
        contract: &ModContract,
        state_root: &Path,
    ) -> Result<Option<PathBuf>, String> {
        let ModLaunch::Modded {
            installation,
            profile,
            deployment,
            ..
        } = launch
        else {
            return Ok(None);
        };
        if !writes_beside_mods(contract) {
            return Ok(None);
        }
        let pointer = self
            .deployments
            .pointer(installation, profile)?
            .ok_or(NO_MODS_ENABLED)?;
        let mut named = vec![];
        for item in &pointer.current.mods {
            named.extend(self.library.record(&item.digest)?.settings);
        }
        files::refresh(state_root, deployment, &named).map(Some)
    }

    fn loaded(&self, launch: &ModLaunch) -> Option<LoadedMods> {
        let ModLaunch::Modded {
            installation,
            profile,
            ..
        } = launch
        else {
            return None;
        };
        ModService::loaded(self, installation, profile).ok()
    }
}

/// Whether mods find a folder they can write in where they are loaded from. A
/// reviewed sandbox shows them the read-only deployment, and native mods have
/// their loader's own folder for it.
fn writes_beside_mods(contract: &ModContract) -> bool {
    contract.mechanism == ModMechanism::RuntimeDeclared && contract.layout == ModLayout::Flat
}

/// Why Forget of a missing installation is refused while it has profiles.
pub const FORGET_HAS_PROFILES: &str = "Mod profiles still belong to this installation. Delete them under Profiles of missing installations on the Mods page, then forget it.";

/// Mod management's response to runtime lifecycle changes
/// (RUNTIME-MOD-CONTRACT §installation events), registered through
/// `Engine::installation_events`.
pub struct ModEvents {
    pub service: ModService,
}

impl InstallationEvents for ModEvents {
    /// Mod state blocks only Forget. Deployments live in launcher data and
    /// vanilla play does not depend on them, so activation, repair and
    /// removal go ahead and leave the profiles detached.
    ///
    /// Forget removes the installation's identity, but installation ids are
    /// derived from the folder, so importing that folder again would bring
    /// back the same id. Profiles and code consent kept under it would then
    /// apply to a copy nobody has accepted. So Forget is refused while
    /// profiles remain, and the user deletes them on the Mods page first.
    /// An unreadable profile document refuses too: it may hold them.
    ///
    /// Remove was confirmed knowing that the profiles go, so it is refused only
    /// when they could not be deleted.
    fn before_change(
        &self,
        installation: &InstallationId,
        change: InstallationChange,
    ) -> Result<(), String> {
        if !matches!(
            change,
            InstallationChange::Forget | InstallationChange::Remove
        ) {
            return Ok(());
        }
        let document = self.service.profiles().map_err(|error| {
            format!("Mod profiles could not be read, so this installation is kept: {error}")
        })?;
        if change == InstallationChange::Forget
            && document
                .installations
                .get(installation.as_str())
                .is_some_and(keeps_state)
        {
            return Err(FORGET_HAS_PROFILES.into());
        }
        Ok(())
    }

    fn after_change(
        &self,
        _old: &InstallationId,
        new: &InstallationId,
        change: InstallationChange,
    ) {
        // Activation switches which installation's profiles apply. Nothing is
        // transferred. A relocation whose
        // executable is not known to be identical disarms the installation:
        // its mods are disabled and code consent is cleared.
        match change {
            InstallationChange::Relocate {
                executable_identical: false,
            } => {
                let _ = self.service.runtime_changed(new);
            }
            // No profile is left (before_change checked), so any deployment
            // still under the id is unreferenced and must not outlive it.
            // Modded state is kept without an owner, like vanilla backups.
            InstallationChange::Forget => {
                let _ = self.service.deployments.undeploy_installation(new);
            }
            InstallationChange::Remove => {
                let _ = self.service.forget_removed(new);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
