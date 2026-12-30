//! Installing a mod from a list, with everything it needs.
//!
//! Pressing Install is the consent to run a mod's code, so everything an
//! install does is worked out before: an [`Offer`] names each mod it would
//! download, by whom, and each mod it would turn off. The install carries the
//! offer's identity, and is refused when it would now do anything else.
//!
//! Files are downloaded and unpacked without the operation lease. Only
//! [`ModService::accept`], which puts the result into the library and the
//! profile, needs it.

use super::catalogue::{Asset, Catalogue, Entry, List, Tried, compare, project};
use super::library::ModRecord;
use super::native::{self, Built, Making, Native, Source};
use super::profiles::{ModProfiles, ProfileMod};
use super::service::{Installed, ModService, Target};
use super::{compile, package};
use crate::cancel::CancelToken;
use crate::runtime_install::sha256_file;
use crate::staging::StagingDir;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// A mod by its name, with the ID the commands use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// The version of a mod that a step replaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    pub version: Option<String>,
    /// Whether it came from the list, and not from the user's own disk.
    pub listed: bool,
    /// The page of the project that published it, when that is another one than
    /// now. The user trusted that one and not yet the new one.
    pub moved_from: Option<String>,
}

/// One mod an install puts in place, or only turns on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub name: String,
    pub author: String,
    /// The project's page, which is who publishes it.
    pub homepage: String,
    pub license: String,
    pub version: Option<String>,
    /// Bytes to download, as far as that is known before; 0 for a version that
    /// is in the library.
    pub download: u64,
    /// Whether it is built from its source on this computer.
    pub built: bool,
    pub replaces: Option<Replaced>,
    /// The library version, or `None` for one that is downloaded.
    pub digest: Option<String>,
    /// What the list calls the version to get: the SHA-256 of its file, or of
    /// all it is made of.
    pub asset: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedHotkey {
    pub key: String,
    /// The enabled mod that uses it too.
    pub with: String,
}

/// What installing a mod does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub installation: String,
    pub id: String,
    pub name: String,
    /// Must be sent back unchanged to install.
    pub identity: String,
    /// What it needs first, the mod itself last.
    pub steps: Vec<Step>,
    pub download: u64,
    /// Enabled mods it does not work with.
    pub turns_off: Vec<Named>,
    /// Said, but no reason to stop.
    pub shared_hotkeys: Vec<SharedHotkey>,
    /// The mods it was asked for: `id`, or all of a mod set.
    #[serde(skip)]
    pub ids: Vec<String>,
    /// Mods of a set that come from the user's own library.
    #[serde(skip)]
    pub own: Vec<Own>,
}

/// A library version the user once added from their disk. It joins a profile
/// without the permission to run its code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Own {
    pub id: String,
    pub digest: String,
}

/// A newer version of a mod that is installed and on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub offer: Offer,
    /// Whether it only brings new versions of what the user has allowed: from
    /// the same projects, with no other mod that comes along or goes off.
    pub plain: bool,
    /// How many of the listed versions are newer than the installed one.
    pub since: usize,
}

/// Where the parts of an offer come from.
pub trait Supply {
    /// Downloads a file for `step` to `to`. `before` bytes of the offer are
    /// there already.
    fn file(&self, step: &Step, asset: &Asset, to: &Path, before: u64) -> Result<(), String>;
    /// Builds the library of `step` in the empty folder `at`.
    fn build(
        &self,
        step: &Step,
        library: &str,
        source: &Source,
        at: &Path,
    ) -> Result<Built, String>;
}

/// The files of an offer, downloaded, checked and unpacked. They are deleted
/// when this is dropped.
pub struct Download {
    offer: Offer,
    files: Vec<Fetched>,
}

struct Fetched {
    asset: String,
    /// The downloaded file's name.
    name: String,
    settings: Vec<String>,
    package: PathBuf,
    _stage: StagingDir,
}

pub const CHANGED: &str =
    "Your mods or the list changed in the meantime. Nothing was installed. Look at it again.";

/// Whether a runtime loads only mods made for native Linux builds.
pub fn native(formats: &[String]) -> bool {
    formats.iter().all(|format| format == "so")
}

/// The list with the mods for a runtime.
pub fn list_for(target: Option<&Target>) -> List {
    let contract = target.and_then(|target| target.availability.contract());
    match contract.is_some_and(|contract| native(&contract.formats)) {
        true => List::Native,
        false => List::Windows,
    }
}

/// The format of the first plugin among `paths` that is none of `formats`.
pub(super) fn foreign_format<'a>(
    formats: &[String],
    paths: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    paths
        .into_iter()
        .filter_map(|path| Some(path.rsplit_once('.')?.1.to_ascii_lowercase()))
        .filter(|format| matches!(format.as_str(), "dll" | "asi" | "so"))
        .find(|format| !formats.contains(format))
}

/// The mods to install for `entry` on `target`, what it needs first, or why it
/// cannot be installed there. Without a target it only says whether there can
/// be one.
pub fn fits<'a>(
    catalogue: &'a Catalogue,
    entry: &'a Entry,
    target: Option<&Target>,
) -> Result<Vec<&'a Entry>, String> {
    let all = catalogue.with_needs(entry)?;
    for item in &all {
        let newest = item.newest();
        if !package::in_mods_folder(newest) {
            return Err(format!(
                "{} puts files next to the game's program, which Pierhead does not do yet.",
                item.name
            ));
        }
        let Some(target) = target else {
            continue;
        };
        if newest.tried.get(&target.runtime_id) == Some(&Tried::Broken) {
            return Err(format!(
                "{} {} is known not to work with {}.",
                item.name, newest.version, target.name
            ));
        }
        let formats = &target
            .availability
            .contract()
            .ok_or("This runtime loads no mods.")?
            .formats;
        // Everything in a list is made for one kind of runtime.
        if list_for(Some(target)) != catalogue.list {
            let made_for = match catalogue.list {
                List::Windows => "Windows",
                List::Native => "native Linux",
            };
            return Err(format!(
                "{} is a {made_for} mod, which {} does not load.",
                item.name, target.name
            ));
        }
        let paths = newest.install.iter().map(|rule| rule.from.as_str());
        if let Some(format) = foreign_format(formats, paths) {
            return Err(format!(
                "{} is a .{format} mod, which {} does not load.",
                item.name, target.name
            ));
        }
    }
    Ok(all)
}

/// A mod in the profile, with its library version when that can be read.
struct Present<'a> {
    item: &'a ProfileMod,
    record: Option<&'a ModRecord>,
}

impl Present<'_> {
    fn name(&self) -> &str {
        self.record.map_or(&self.item.id, |record| &record.name)
    }

    fn says(&self, list: impl Fn(&super::domain::ModManifest) -> &Vec<String>, id: &str) -> bool {
        self.record
            .and_then(|record| record.manifest.as_ref())
            .is_some_and(|manifest| list(manifest).iter().any(|other| other == id))
    }

    fn conflicts(&self, entry: &Entry) -> bool {
        entry.conflicts.contains(&self.item.id)
            || self.says(|manifest| &manifest.conflicts, &entry.id)
    }
}

/// `Ctrl + F6` and `ctrl+f6` are the same key.
fn key(hotkey: &str) -> String {
    hotkey
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

impl ModService {
    /// Works out what installing `id` for an installation does. Needs no
    /// network and changes nothing.
    pub fn offer(
        &self,
        targets: &[Target],
        catalogue: &Catalogue,
        installation: &str,
        id: &str,
    ) -> Result<Offer, String> {
        let target = Self::target(targets, installation)?;
        let (document, records) = (self.profiles()?, self.library.records());
        let ids = [id.to_owned()];
        Self::work_out(target, catalogue, &document, &records, &ids, &[])
    }

    /// The lists that the mods Play loads are from.
    pub fn lists(&self, targets: &[Target]) -> Vec<List> {
        let Ok(document) = self.profiles() else {
            return vec![];
        };
        let records = self.library.records();
        let follows = |target: &&Target| {
            let entry = document.installations.get(target.installation.as_str());
            let profile = entry.and_then(|entry| Some(&entry.profiles[entry.active()?]));
            profile.is_some_and(|profile| {
                profile.mods.iter().any(|item| {
                    records
                        .iter()
                        .any(|record| record.digest == item.digest && record.source.asset.is_some())
                })
            })
        };
        let mut lists: Vec<List> = targets
            .iter()
            .filter(follows)
            .map(|target| list_for(Some(target)))
            .collect();
        lists.sort_by_key(|list| *list as usize);
        lists.dedup();
        lists
    }

    /// The newer versions of the mods Play loads. A mod the user keeps on its
    /// version has none, nor one whose new version cannot be installed.
    pub fn updates(
        &self,
        targets: &[Target],
        catalogue: &Catalogue,
        installation: &str,
    ) -> Result<Vec<Update>, String> {
        let target = Self::target(targets, installation)?;
        let (document, records) = (self.profiles()?, self.library.records());
        let Some(entry) = document.installations.get(installation) else {
            return Ok(vec![]);
        };
        let Some(profile) = entry.active() else {
            return Ok(vec![]);
        };
        let mods = &entry.profiles[profile].mods;
        let used = |id: &str| {
            let item = mods.iter().find(|item| item.id == id)?;
            let record = records.iter().find(|record| record.digest == item.digest)?;
            Some((item, record))
        };
        let update = |item: &ProfileMod| {
            let (_, record) = used(&item.id)?;
            let asset = record.source.asset.as_ref()?;
            let has = record.version.as_deref()?;
            let listed = catalogue.entry(&item.id)?;
            let newest = listed.newest();
            let newer = match compare(&newest.version, has) {
                Ordering::Greater => true,
                // The same number again is a file that was published anew. A
                // source changes more often than what is made of it.
                Ordering::Equal => newest.native.as_ref().is_none_or(Native::is_ready),
                Ordering::Less => false,
            };
            if !newer || newest.asset.sha256 == *asset {
                return None;
            }
            let ids = [item.id.clone()];
            let offer = Self::work_out(target, catalogue, &document, &records, &ids, &[]).ok()?;
            let known = |step: &Step| {
                step.replaces
                    .as_ref()
                    .is_some_and(|had| had.listed && had.moved_from.is_none())
                    && used(&step.id).is_some_and(|(item, record)| {
                        item.enabled && !item.locked && entry.consent.granted(record)
                    })
            };
            Some(Update {
                plain: offer.turns_off.is_empty() && offer.steps.iter().all(known),
                since: listed
                    .versions
                    .iter()
                    .take_while(|version| compare(&version.version, has) == Ordering::Greater)
                    .count(),
                offer,
            })
        };
        Ok(mods
            .iter()
            .filter(|item| item.enabled && !item.locked)
            .filter_map(update)
            .collect())
    }

    /// `ids` are mods from the list, `own` ones from the user's library.
    pub(super) fn work_out(
        target: &Target,
        catalogue: &Catalogue,
        document: &ModProfiles,
        records: &[ModRecord],
        ids: &[String],
        own: &[Own],
    ) -> Result<Offer, String> {
        let installation = target.installation.as_str();
        if let Some(reason) = target.availability.reason() {
            return Err(reason.to_owned());
        }
        let mut all: Vec<&Entry> = vec![];
        for id in ids {
            let entry = catalogue
                .entry(id)
                .ok_or("This mod is no longer in the list.")?;
            for item in fits(catalogue, entry, Some(target))? {
                if all.iter().all(|other| other.id != item.id) {
                    all.push(item);
                }
            }
        }
        for (at, one) in all.iter().enumerate() {
            let clash = |other: &&&Entry| {
                one.conflicts.contains(&other.id) || other.conflicts.contains(&one.id)
            };
            if let Some(other) = all[at + 1..].iter().find(clash) {
                return Err(if let [_] = ids {
                    format!(
                        "It needs {} and {}, which do not work together.",
                        one.name, other.name
                    )
                } else {
                    format!("{} does not work with {}.", other.name, one.name)
                });
            }
        }

        let present: Vec<Present> = document
            .installations
            .get(installation)
            .and_then(|entry| Some(&entry.profiles[entry.active()?].mods))
            .into_iter()
            .flatten()
            .map(|item| Present {
                item,
                record: records
                    .iter()
                    .find(|record| record.digest == item.digest && record.id == item.id),
            })
            .collect();

        let mut steps = vec![];
        for item in &all {
            let newest = item.newest();
            let asset = newest.asset.sha256.as_str();
            let had = present.iter().find(|had| had.item.id == item.id);
            // What is needed stays when it is new enough. A version nobody
            // can name is the user's own and is left alone as well.
            let stays = |record: &ModRecord| {
                if ids.contains(&item.id) {
                    return record.source.asset.as_deref() == Some(asset);
                }
                all.iter()
                    .flat_map(|other| &other.requires)
                    .filter(|needed| needed.id == item.id)
                    .filter_map(|needed| needed.min.as_deref().zip(record.version.as_deref()))
                    .all(|(min, version)| compare(version, min) != Ordering::Less)
            };
            let kept = had.and_then(|had| had.record).filter(|had| stays(had));
            if kept.is_some() && had.is_some_and(|had| had.item.enabled) {
                continue;
            }
            let known = kept.or_else(|| {
                records.iter().find(|record| {
                    record.id == item.id && record.source.asset.as_deref() == Some(asset)
                })
            });
            steps.push(Step {
                id: item.id.clone(),
                name: item.name.clone(),
                author: item.author.clone(),
                homepage: item.homepage.clone(),
                license: item.license.clone(),
                version: known.map_or_else(
                    || Some(newest.version.clone()),
                    |record| record.version.clone(),
                ),
                download: known.map_or(newest.asset.size, |_| 0),
                built: known.is_none()
                    && newest
                        .native
                        .as_ref()
                        .is_some_and(|native| !native.is_ready()),
                replaces: had
                    .and_then(|had| had.record)
                    .filter(|had| Some(&had.digest) != known.map(|record| &record.digest))
                    .map(|record| {
                        let listed = record.source.asset.is_some();
                        let from = record.manifest.as_ref();
                        let from = from.and_then(|manifest| manifest.homepage.clone());
                        Replaced {
                            version: record.version.clone(),
                            listed,
                            moved_from: from
                                .filter(|from| listed && project(from) != project(&item.homepage)),
                        }
                    }),
                digest: known.map(|record| record.digest.clone()),
                asset: known.is_none().then(|| asset.to_owned()),
            });
        }
        if steps.is_empty() && own.is_empty() {
            let last = all.last().map(|entry| (&entry.name, entry.newest()));
            return Err(last.map_or_else(
                || "There is nothing to install.".into(),
                |(name, newest)| format!("{name} {} is already installed.", newest.version),
            ));
        }

        let others: Vec<&Present> = present
            .iter()
            .filter(|had| had.item.enabled && all.iter().all(|item| item.id != had.item.id))
            .collect();
        let (off, on): (Vec<&Present>, Vec<&Present>) = others
            .into_iter()
            .partition(|had| all.iter().any(|item| had.conflicts(item)));
        for had in &off {
            let needs = |other: &&&Present| other.says(|m| &m.requires, &had.item.id);
            if let Some(other) = on.iter().find(needs) {
                return Err(format!(
                    "It does not work with {}, which {} needs.",
                    had.name(),
                    other.name()
                ));
            }
        }
        let shared_hotkeys = on
            .iter()
            .filter_map(|had| Some((had, catalogue.entry(&had.item.id)?)))
            .flat_map(|(had, other)| {
                let used: Vec<String> = other.hotkeys.iter().map(|hotkey| key(hotkey)).collect();
                let steps = &steps;
                all.iter()
                    .filter(move |item| steps.iter().any(|step| step.id == item.id))
                    .flat_map(|item| &item.hotkeys)
                    .filter(move |hotkey| used.contains(&key(hotkey)))
                    .map(|hotkey| SharedHotkey {
                        key: hotkey.clone(),
                        with: had.name().to_owned(),
                    })
            })
            .collect();
        let turns_off: Vec<Named> = off
            .iter()
            .map(|had| Named {
                id: had.item.id.clone(),
                name: had.name().to_owned(),
            })
            .collect();

        let mut identity = Sha256::new();
        identity.update(b"vi-launcher/mod-offer/v1\0");
        identity.update(
            serde_json::to_vec(&(installation, &steps, &turns_off, own))
                .map_err(|error| error.to_string())?,
        );
        Ok(Offer {
            installation: installation.to_owned(),
            id: ids.last().cloned().unwrap_or_default(),
            name: match (ids, own, all.last()) {
                ([_], [], Some(entry)) => entry.name.clone(),
                _ => match ids.len() + own.len() {
                    1 => "1 mod".into(),
                    mods => format!("{mods} mods"),
                },
            },
            identity: format!("{:x}", identity.finalize()),
            download: steps.iter().map(|step| step.download).sum(),
            steps,
            turns_off,
            shared_hotkeys,
            ids: ids.to_vec(),
            own: own.to_vec(),
        })
    }

    /// Gets every part of an offer from `supply`, checks it against the list and
    /// makes the packages.
    pub fn fetch(
        &self,
        catalogue: &Catalogue,
        offer: Offer,
        cancel: &CancelToken,
        supply: &impl Supply,
    ) -> Result<Download, String> {
        let mut files = vec![];
        let mut done = 0;
        for step in &offer.steps {
            let Some(asset) = &step.asset else {
                continue;
            };
            let entry = catalogue.entry(&step.id).ok_or(CHANGED)?;
            let version = entry.newest();
            if version.asset.sha256 != *asset {
                return Err(CHANGED.into());
            }
            // The files, their content and the package made of it.
            let build = if step.built { compile::SPACE } else { 0 };
            let space = step.download.saturating_mul(3).saturating_add(build);
            let stage = self.library.stage(space)?;
            let got = Cell::new(done);
            let get = |asset: &Asset, to: &Path| {
                supply.file(step, asset, to, got.get())?;
                cancel.check()?;
                got.set(got.get() + asset.size);
                if sha256_file(to)? == asset.sha256 {
                    return Ok(());
                }
                Err("its file is not the one the list describes".to_owned())
            };
            let (name, package) = match &version.native {
                None => {
                    let file = stage.path().join("download");
                    let package = get(&version.asset, &file).and_then(|()| {
                        package::assemble(
                            &file,
                            entry,
                            version,
                            stage.path(),
                            catalogue.list == List::Native,
                            cancel,
                        )
                    });
                    (version.asset.file_name(), package)
                }
                Some(native) => {
                    let build = |source: &Source, at: &Path| {
                        supply.build(step, &native.library, source, at)
                    };
                    let folder = stage.path();
                    let package =
                        native::assemble(entry, version, native, folder, &get, &build, cancel);
                    let name = match &native.making {
                        Making::Ready(file) => file.file_name(),
                        Making::Source(source) => format!("{} {}", entry.id, source.commit),
                    };
                    (name, package)
                }
            };
            done += step.download;
            // Cancelling is no fault of the mod.
            cancel.check()?;
            files.push(Fetched {
                asset: asset.clone(),
                name,
                settings: package::settings(version),
                package: package.map_err(|error| cannot(&step.name, &error))?,
                _stage: stage,
            });
        }
        Ok(Download { offer, files })
    }

    /// Installs what was downloaded for an offer, if that is still what
    /// installing the mod does: into the library, into the profile Play uses,
    /// allowed to run and enabled. The profile changes at the end and at once,
    /// or not at all. An update of a mod that is on and would stop being so
    /// is not made.
    pub fn accept(
        &self,
        targets: &[Target],
        catalogue: &Catalogue,
        download: &Download,
        now: u64,
    ) -> Result<Installed, String> {
        let installation = download.offer.installation.as_str();
        let target = Self::target(targets, installation)?;
        let offer = Self::work_out(
            target,
            catalogue,
            &self.profiles()?,
            &self.library.records(),
            &download.offer.ids,
            &download.offer.own,
        )?;
        if offer.identity != download.offer.identity {
            return Err(CHANGED.into());
        }
        let mut records = vec![];
        for step in &offer.steps {
            records.push(match (&step.digest, &step.asset) {
                (Some(digest), _) => self.library.record(digest)?,
                (None, asset) => {
                    let had = download
                        .files
                        .iter()
                        .find(|had| Some(&had.asset) == asset.as_ref())
                        .ok_or(CHANGED)?;
                    self.library
                        .import_listed(
                            &had.package,
                            had.name.clone(),
                            &had.asset,
                            had.settings.clone(),
                            now,
                        )
                        .map_err(|error| cannot(&step.name, &error))?
                }
            });
        }

        let mut document: ModProfiles = self.profiles()?;
        let profile = Self::active_profile(&mut document, installation, now)?;
        let was_on = document.installations[installation].profiles[&profile]
            .mods
            .iter()
            .any(|item| item.id == offer.id && item.enabled);
        for other in &offer.turns_off {
            document.set_enabled(installation, &profile, &other.id, false, now)?;
        }
        // Each mod with what it needs, so that one that does not go with the
        // user's mods keeps only itself from being turned on.
        let mut issues = vec![];
        let mut left = records.clone();
        for id in &offer.ids {
            let needed = catalogue.with_needs(catalogue.entry(id).ok_or(CHANGED)?)?;
            let group: Vec<ModRecord> = left
                .extract_if(.., |record| needed.iter().any(|item| item.id == record.id))
                .collect();
            issues.extend(self.enrol(&mut document, target, &profile, &group, true, now)?);
        }
        for own in &offer.own {
            let record = self.library.record(&own.digest)?;
            self.enrol(&mut document, target, &profile, &[record], false, now)?;
        }
        if !issues.is_empty() && was_on {
            let saved = self.profiles()?;
            let mut installed = Installed::of(&saved, installation, &profile, &offer.name, issues);
            installed.kept = true;
            return Ok(installed);
        }
        if !issues.is_empty() {
            // It did not get its turn, so the others keep theirs, unless
            // something else of a set took it.
            for other in &offer.turns_off {
                self.turn_on(&mut document, target, &profile, &other.id, now)?;
            }
        }
        self.save(&document)?;
        self.tidy(&records);
        Ok(Installed::of(
            &document,
            installation,
            &profile,
            &offer.name,
            issues,
        ))
    }

    /// Deletes earlier versions of just installed mods that came from the list
    /// and that nothing uses any more. What cannot be deleted now is with the
    /// next update.
    fn tidy(&self, installed: &[ModRecord]) {
        for old in self.library.records() {
            let earlier = |new: &ModRecord| new.id == old.id && new.digest != old.digest;
            if old.source.asset.is_some() && installed.iter().any(earlier) {
                let _ = self.remove_version(&old.digest);
            }
        }
    }
}

fn cannot(name: &str, why: &str) -> String {
    let why = why.trim_end_matches('.');
    format!("{name} cannot be installed: {why}. Nothing was installed.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::zip_bytes;
    use crate::contract::InstallationId;
    use crate::mods::catalogue::tests::{catalogue, published};
    use crate::mods::domain::tests::x64_dll;
    use crate::mods::domain::{Availability, ManifestFamily};
    use crate::mods::library::SourceKind;
    use crate::mods::profiles::Profile;
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs;

    const HERE: &str = "larpcity.037de6c51b5e8012";

    fn target() -> Target {
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        Target {
            installation: InstallationId::parse(HERE).unwrap(),
            runtime_id: "larpcity".into(),
            name: "LarpCity".into(),
            version: "1.3.1".into(),
            root: "/srv/synthetic".into(),
            active: true,
            family: Some(ManifestFamily::Cnf),
            release: Some("1.2.4-amd".into()),
            availability: Availability::Available {
                contract: Box::new(crate::mod_contract::tests::synthetic(&adapter)),
            },
        }
    }

    /// A list, the files it names and a launcher that knows neither yet.
    struct World {
        data: tempfile::TempDir,
        service: ModService,
        target: Target,
        mods: Vec<Value>,
        /// The files by their digest.
        files: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl World {
        fn new() -> Self {
            let data = tempfile::tempdir().unwrap();
            Self {
                service: ModService::new(data.path()),
                data,
                target: target(),
                mods: vec![],
                files: BTreeMap::new(),
                asked: RefCell::default(),
            }
        }

        /// Publishes version `number` of a mod that is `files` in an archive.
        fn publish(&mut self, id: &str, number: &str, files: &[(&str, &[u8])]) -> &mut Value {
            let entries: Vec<_> = files
                .iter()
                .map(|(path, body)| (*path, Some(*body)))
                .collect();
            let archive = zip_bytes(&entries);
            let sha256 = format!("{:x}", Sha256::digest(&archive));
            let mut entry = published(id);
            entry["name"] = id.to_uppercase().into();
            entry["requires"] = json!([]);
            entry["claims"] = json!({});
            entry["versions"] = json!([{
                "version": number,
                "asset": {
                    "url": format!("https://github.com/someone/pets/releases/download/v{number}/{id}.zip"),
                    "sha256": sha256,
                    "size": archive.len()
                },
                "install": [{ "from": "mods/**", "to": "{mods}/" }]
            }]);
            self.files.insert(sha256, archive);
            self.mods.retain(|other| other["id"] != entry["id"]);
            self.mods.push(entry);
            self.mods.last_mut().unwrap()
        }

        fn plugin(&mut self, id: &str, number: &str) -> &mut Value {
            let note = format!("{id} {number}");
            let (dll, txt) = (format!("mods/{id}.dll"), format!("mods/{id}/version.txt"));
            self.publish(id, number, &[(&dll, &x64_dll()), (&txt, note.as_bytes())])
        }

        fn offer(&self, id: &str) -> Result<Offer, String> {
            let targets = std::slice::from_ref(&self.target);
            self.service
                .offer(targets, &catalogue(self.mods.clone()), HERE, id)
        }

        fn download(&self, offer: Offer) -> Result<Download, String> {
            self.asked.borrow_mut().clear();
            let list = catalogue(self.mods.clone());
            self.service.fetch(&list, offer, &CancelToken::new(), self)
        }

        fn accept(&self, download: &Download) -> Result<Installed, String> {
            let targets = std::slice::from_ref(&self.target);
            self.service
                .accept(targets, &catalogue(self.mods.clone()), download, 7)
        }

        fn install(&self, id: &str) -> Result<Installed, String> {
            self.accept(&self.download(self.offer(id)?)?)
        }

        /// A mod from the user's own disk.
        fn import(&self, id: &str, manifest: Value) {
            let folder = tempfile::tempdir().unwrap();
            fs::write(folder.path().join(format!("{id}.dll")), x64_dll()).unwrap();
            let mut own = json!({ "schema": 1, "id": id, "name": id });
            own.as_object_mut()
                .unwrap()
                .extend(manifest.as_object().unwrap().clone());
            fs::write(folder.path().join("vi-mod.json"), own.to_string()).unwrap();
            let cancel = CancelToken::new();
            let preview = self
                .service
                .preview(folder.path(), SourceKind::Folder, &cancel)
                .unwrap();
            let request = crate::mods::service::InstallRequest {
                path: folder.path().into(),
                kind: SourceKind::Folder,
                digest: preview.digest,
                id: None,
                installation: Some(HERE.into()),
                allow_code: true,
            };
            let targets = std::slice::from_ref(&self.target);
            let done = self.service.install(targets, &request, 3, &cancel).unwrap();
            assert!(done.enabled, "{:?}", done.issues);
        }

        fn profile(&self) -> Profile {
            self.service.profiles().unwrap().installations[HERE].profiles["default"].clone()
        }

        /// The profile's mods as `id version`, with `-` for one that is off.
        fn state(&self) -> Vec<String> {
            self.profile()
                .mods
                .iter()
                .map(|item| {
                    let record = self.service.library.record(&item.digest).unwrap();
                    format!(
                        "{}{} {}",
                        if item.enabled { "" } else { "-" },
                        item.id,
                        record.version.unwrap_or_default()
                    )
                })
                .collect()
        }

        fn prepare(&self) -> Result<(), String> {
            let contract = self.target.availability.contract().unwrap();
            self.service
                .prepare(&self.target.installation, contract, 9, &CancelToken::new())
        }
    }

    impl Supply for World {
        fn file(&self, step: &Step, asset: &Asset, to: &Path, _: u64) -> Result<(), String> {
            self.asked.borrow_mut().push(step.id.clone());
            fs::write(to, &self.files[&asset.sha256]).map_err(|e| e.to_string())
        }

        fn build(&self, _: &Step, _: &str, _: &Source, _: &Path) -> Result<Built, String> {
            Err("nothing here is built".into())
        }
    }

    impl World {
        /// The updates as `id plain since`.
        fn updates(&self) -> Vec<String> {
            let targets = std::slice::from_ref(&self.target);
            self.service
                .updates(targets, &catalogue(self.mods.clone()), HERE)
                .unwrap()
                .iter()
                .map(|update| {
                    let plain = if update.plain { "plain" } else { "look" };
                    format!("{} {plain} {}", update.offer.id, update.since)
                })
                .collect()
        }

        fn edit(&self, edit: Value) -> Result<(), String> {
            let targets = std::slice::from_ref(&self.target);
            let edit = serde_json::from_value(edit).unwrap();
            self.service.edit(targets, HERE, edit, 8)
        }

        fn library(&self) -> Vec<String> {
            let records = self.service.library.records();
            records
                .iter()
                .map(|record| format!("{} {}", record.id, record.version.clone().unwrap()))
                .collect()
        }
    }

    #[test]
    fn updates_are_offered_for_mods_that_are_on_and_may_change() {
        let mut world = World::new();
        for id in ["pets", "radio", "camera"] {
            world.plugin(id, "1.0.0");
            world.install(id).unwrap();
        }
        world.import("own", json!({ "version": "1.0.0" }));
        assert!(world.updates().is_empty());
        let targets = std::slice::from_ref(&world.target);
        assert_eq!(world.service.lists(targets), [List::Windows]);
        assert!(World::new().service.lists(targets).is_empty());

        for id in ["pets", "radio", "camera", "own"] {
            world.plugin(id, "1.2.0");
        }
        world.edit(json!({ "action": "setEnabled", "profile": "default", "modId": "camera", "enabled": false })).unwrap();
        assert_eq!(world.updates(), ["pets plain 1", "radio plain 1"]);
        let lock = |on: bool| json!({ "action": "setLocked", "profile": "default", "modId": "radio", "locked": on });
        world.edit(lock(true)).unwrap();
        assert_eq!(world.updates(), ["pets plain 1"]);
        world.edit(lock(false)).unwrap();

        // Known not to work here, or older than what is installed.
        world.plugin("pets", "1.3.0")["versions"][0]["builds"] = json!({ "larpcity": "broken" });
        world.plugin("radio", "0.9.0");
        assert!(world.updates().is_empty());
    }

    #[test]
    fn an_update_that_brings_something_new_asks_for_a_look() {
        let mut world = World::new();
        for id in ["pets", "radio", "helper"] {
            world.plugin(id, "1.0.0");
        }
        world.install("pets").unwrap();
        world.install("radio").unwrap();

        world.plugin("pets", "1.1.0")["requires"] = needs("helper", "1.0");
        assert_eq!(world.updates(), ["pets look 1"], "another mod comes along");
        world.plugin("pets", "1.1.0")["conflicts"] = json!(["radio"]);
        assert_eq!(world.updates(), ["pets look 1"], "another mod goes off");

        let moved = world.plugin("pets", "1.1.0");
        moved["homepage"] = "https://github.com/another/pets".into();
        moved["versions"][0]["asset"]["url"] =
            "https://github.com/another/pets/releases/download/v1.1.0/pets.zip".into();
        assert_eq!(
            world.updates(),
            ["pets look 1"],
            "somebody else publishes it"
        );
        let offer = world.offer("pets").unwrap();
        let replaces = offer.steps[0].replaces.clone().unwrap();
        assert_eq!(
            replaces.moved_from.as_deref(),
            Some("https://github.com/someone/pets")
        );

        world.plugin("pets", "1.1.0");
        assert_eq!(world.updates(), ["pets plain 1"]);
        let targets = std::slice::from_ref(&world.target);
        world.service.revoke(targets, HERE, "pets").unwrap();
        assert_eq!(world.updates(), ["pets look 1"], "it may not run any more");
    }

    #[test]
    fn an_update_can_be_taken_back_once_and_then_stays() {
        let mut world = World::new();
        for number in ["1.0.0", "1.1.0", "1.2.0"] {
            world.plugin("pets", number);
            world.install("pets").unwrap();
            assert_eq!(world.state(), [format!("pets {number}")]);
        }
        assert_eq!(
            world.library(),
            ["pets 1.1.0", "pets 1.2.0"],
            "one step is kept"
        );
        let back = json!({ "action": "goBack", "profile": "default", "modId": "pets" });
        world.edit(back.clone()).unwrap();
        assert_eq!(world.state(), ["pets 1.1.0"]);
        world.prepare().expect("its code was allowed before");
        assert!(world.updates().is_empty(), "it stays on that version");
        assert!(world.edit(back).is_err(), "there is only one step");

        // Until the user wants the new one again, which is still there.
        let offer = world.offer("pets").unwrap();
        assert_eq!(offer.download, 0);
        world.accept(&world.download(offer).unwrap()).unwrap();
        assert_eq!(world.state(), ["pets 1.2.0"]);
        assert!(!world.profile().mods[0].locked);
    }

    #[test]
    fn an_update_that_would_switch_a_mod_off_is_not_made() {
        let mut world = World::new();
        let radio: &[(&str, &[u8])] = &[("mods/radio.dll", &x64_dll()), ("mods/list.txt", b"a")];
        world.publish("radio", "1.0.0", radio);
        world.plugin("pets", "1.0.0");
        world.install("radio").unwrap();
        world.install("pets").unwrap();
        let pets: &[(&str, &[u8])] = &[("mods/pets.dll", &x64_dll()), ("mods/list.txt", b"b")];
        world.publish("pets", "1.1.0", pets);
        let done = world.install("pets").unwrap();
        assert!(done.kept && !done.enabled && !done.issues.is_empty());
        assert_eq!(world.state(), ["radio 1.0.0", "pets 1.0.0"]);
        world.prepare().unwrap();
    }

    use crate::mods::sets::{self, Fate, SetOffer};

    impl World {
        /// What adding the mod set `line` does, on `target`.
        fn set_on(&self, target: &Target, line: &str) -> SetOffer {
            let set = sets::read(line).unwrap();
            let list = catalogue(self.mods.clone());
            let targets = [self.target.clone(), target.clone()];
            self.service
                .set_offer(&targets, &list, target.installation.as_str(), &set)
                .unwrap()
        }

        fn share(&self) -> String {
            self.service.share(HERE).unwrap()
        }
    }

    fn fates(set: &SetOffer) -> Vec<String> {
        let mods = set.mods.iter();
        mods.map(|item| match &item.fate {
            Fate::On { has } => format!("{} on {}", item.id, has.clone().unwrap_or_default()),
            Fate::Install { gets } => format!("{} gets {gets}", item.id),
            Fate::Own => format!("{} own", item.id),
            Fate::Missing { reason } => format!("{}: {reason}", item.id),
        })
        .collect()
    }

    #[test]
    fn a_shared_set_is_installed_at_once_and_says_what_it_cannot_have() {
        let mut from = World::new();
        assert!(
            from.service.share(HERE).is_err(),
            "there is nothing to share"
        );
        from.plugin("helper", "1.0.0");
        for id in ["pets", "radio", "storm"] {
            from.plugin(id, "1.0.0")["requires"] = needs("helper", "1.0");
            from.install(id).unwrap();
        }
        from.import("mine", json!({ "version": "1.0.0" }));
        from.edit(json!({ "action": "setEnabled", "profile": "default", "modId": "storm", "enabled": false })).unwrap();
        let line = from.share();
        assert!(!line.contains("storm"), "it is off: {line}");
        assert!(!line.contains("home") && !line.contains('/') || line.matches('/').count() == 1);

        // Somebody else has a newer list, one of the mods and another one.
        let mut to = World::new();
        to.plugin("helper", "1.0.0");
        to.plugin("radio", "1.0.0")["requires"] = needs("helper", "1.0");
        to.install("radio").unwrap();
        to.plugin("cats", "1.0.0");
        to.install("cats").unwrap();
        let pets = to.plugin("pets", "1.2.0");
        pets["requires"] = needs("helper", "1.0");
        pets["conflicts"] = json!(["cats"]);
        let set = to.set_on(&to.target, &line);
        assert_eq!(
            fates(&set),
            [
                "helper on 1.0.0",
                "pets gets 1.2.0",
                "radio on 1.0.0",
                "mine: It is not in the list of mods. Ask whoever shared it for the file."
            ]
        );
        assert_eq!(set.profile, "Default");
        let offer = set.offer.unwrap();
        assert_eq!(offer.name, "PETS");
        assert_eq!(offer.turns_off[0].id, "cats");
        assert!(to.accept(&to.download(offer).unwrap()).unwrap().enabled);
        assert_eq!(
            to.state(),
            ["helper 1.0.0", "radio 1.0.0", "-cats 1.0.0", "pets 1.2.0"]
        );
        to.prepare().unwrap();
        assert!(to.set_on(&to.target, &line).offer.is_none());

        // Nothing there yet: everything comes, what is shared only once.
        let mut empty = World::new();
        (empty.mods, empty.files) = (from.mods.clone(), from.files.clone());
        let offer = empty.set_on(&empty.target, &line).offer.unwrap();
        assert_eq!(offer.name, "3 mods");
        let download = empty.download(offer).unwrap();
        assert_eq!(*empty.asked.borrow(), ["helper", "pets", "radio"]);
        // The list changed: what the user agreed to is not what would come.
        let before = empty.mods.clone();
        empty.plugin("radio", "1.1.0")["requires"] = needs("helper", "1.0");
        assert_eq!(empty.accept(&download).unwrap_err(), CHANGED);
        empty.mods = before;
        assert!(empty.accept(&download).unwrap().enabled);
        assert_eq!(empty.state(), ["helper 1.0.0", "pets 1.0.0", "radio 1.0.0"]);
        empty.prepare().unwrap();
    }

    #[test]
    fn a_set_goes_to_another_runtime_without_a_download() {
        let mut world = World::new();
        world.plugin("pets", "1.0.0");
        world.install("pets").unwrap();
        world.import("mine", json!({ "version": "1.0.0" }));
        let mut other = target();
        other.installation = InstallationId::parse("larpcity.00000000000000b0").unwrap();
        let set = world.set_on(&other, &world.share());
        assert_eq!(fates(&set), ["pets gets 1.0.0", "mine own"]);
        let offer = set.offer.unwrap();
        assert_eq!((offer.name.as_str(), offer.download), ("2 mods", 0));
        let download = world.download(offer).unwrap();
        let targets = [world.target.clone(), other.clone()];
        let list = catalogue(world.mods.clone());
        let accept = || world.service.accept(&targets, &list, &download, 7);
        assert!(accept().unwrap().enabled);
        let profiles = world.service.profiles().unwrap();
        let there = &profiles.installations[other.installation.as_str()];
        let mods: Vec<_> = there.profiles["default"]
            .mods
            .iter()
            .map(|item| (item.id.as_str(), item.enabled))
            .collect();
        // Nobody said yet that this one may run its code there.
        assert_eq!(mods, [("pets", true), ("mine", false)]);
        assert_eq!(world.state(), ["pets 1.0.0", "mine 1.0.0"]);

        // Native mods are another kind of file.
        let Availability::Available { contract } = &mut other.availability else {
            unreachable!()
        };
        contract.formats = vec!["so".into()];
        other.name = "PengVIn".into();
        other.installation = InstallationId::parse("pengvin.00000000000000c0").unwrap();
        let set = world.set_on(&other, &world.share());
        assert_eq!(
            fates(&set),
            [
                "pets: PETS is a Windows mod, which PengVIn does not load.",
                "mine: It is a .dll mod, which PengVIn does not load."
            ]
        );
        assert!(set.offer.is_none());
    }

    #[test]
    fn a_mod_of_a_set_that_does_not_fit_leaves_the_others_on() {
        let mut from = World::new();
        for id in ["pets", "radio", "storm"] {
            from.plugin(id, "1.0.0");
            from.install(id).unwrap();
        }
        let line = from.share();
        // Now radio does not work with pets any more, and storm brings a file
        // that a mod already has with other contents.
        let mut to = World::new();
        let file = |id: &str, note: &str| {
            let dll = format!("mods/{id}.dll");
            [
                (dll, x64_dll()),
                ("mods/list.txt".into(), note.as_bytes().to_vec()),
            ]
        };
        let publish = |to: &mut World, id: &str, note: &str| {
            let files = file(id, note);
            let files: Vec<_> = files.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
            to.publish(id, "1.0.0", &files);
        };
        publish(&mut to, "cats", "a");
        to.install("cats").unwrap();
        publish(&mut to, "storm", "b");
        to.plugin("pets", "1.0.0");
        to.plugin("radio", "1.0.0")["conflicts"] = json!(["pets"]);
        let set = to.set_on(&to.target, &line);
        assert_eq!(
            fates(&set),
            [
                "pets gets 1.0.0",
                "radio: RADIO does not work with PETS.",
                "storm gets 1.0.0"
            ]
        );
        let done = to
            .accept(&to.download(set.offer.unwrap()).unwrap())
            .unwrap();
        assert!(!done.enabled && done.issues.len() == 1, "{:?}", done.issues);
        assert_eq!(to.state(), ["cats 1.0.0", "pets 1.0.0", "-storm 1.0.0"]);
        to.prepare().unwrap();
    }

    /// What a modded Play gets to load and to write in.
    fn folder_of(world: &World) -> PathBuf {
        use crate::mod_contract::{LaunchContribution, ModLayout, ModMechanism};
        world.prepare().unwrap();
        let mut contract = world.target.availability.contract().unwrap().clone();
        let launch = world.service.for_launch(&world.target.installation);
        let state = world.data.path().join("mod-state").join(HERE);
        let state = state.join("default");
        let folder = |contract: &_| {
            let launch = launch.as_ref().unwrap();
            world.service.folder(launch, contract, &state).unwrap()
        };
        contract.mechanism = ModMechanism::CnfNativePlugins;
        assert_eq!(folder(&contract), None, "a sandbox shows the deployment");
        contract.mechanism = ModMechanism::RuntimeDeclared;
        contract.layout = ModLayout::Packages;
        assert_eq!(folder(&contract), None, "native mods have their own");
        contract.layout = ModLayout::Flat;
        folder(&contract).unwrap()
    }

    #[test]
    fn a_mod_keeps_its_settings_when_a_new_version_is_installed() {
        let mut world = World::new();
        let publish = |world: &mut World, number: &str, names: &str| {
            let files: &[(&str, &[u8])] = &[
                ("mods/pets.dll", &x64_dll()),
                ("mods/pets/names.txt", names.as_bytes()),
                ("mods/pets/about.txt", number.as_bytes()),
            ];
            let entry = world.publish("pets", number, files);
            entry["versions"][0]["keep_on_update"] = json!([
                "{mods}/Pets/names.txt",
                "{exe}/mods/pets.ini",
                "{exe}/bin/x.ini"
            ]);
        };
        publish(&mut world, "1.0.0", "Rex");
        assert!(world.install("pets").unwrap().enabled);
        let folder = folder_of(&world);
        fs::write(folder.join("pets/names.txt"), "Bello").unwrap();
        fs::write(folder.join("pets.ini"), "bark=1").unwrap();

        publish(&mut world, "1.1.0", "Rex, Mia");
        world.install("pets").unwrap();
        assert_eq!(folder_of(&world), folder);
        let read = |path: &str| fs::read_to_string(folder.join(path)).unwrap();
        assert_eq!(read("pets/names.txt"), "Bello");
        assert_eq!(read("pets.ini"), "bark=1");
        assert_eq!(read("pets/about.txt"), "1.1.0");
        let record = world.profile().mods[0].digest.clone();
        let record = world.service.library.record(&record).unwrap();
        assert_eq!(record.settings, ["Pets/names.txt", "pets.ini"]);
    }

    #[test]
    fn a_native_mods_own_folder_can_be_opened_once_it_is_there() {
        let mut world = World::new();
        world.plugin("radio", "1.0.0");
        world.plugin("pets", "1.0.0");
        world.install("radio").unwrap();
        world.install("pets").unwrap();
        let native = crate::mods::plan::tests::native_capability();
        let slot = native.modded.state.bindings(Path::new(""));
        let slot = slot.iter().find(|one| one.slot.kind.name() == "mod-data");
        let slot = slot.unwrap().source.clone();
        world.target.availability = Availability::Available {
            contract: native.into(),
        };
        let targets = std::slice::from_ref(&world.target);
        let settings = || -> Vec<Vec<String>> {
            let view = world.service.view(targets, Some(HERE));
            let mods = view.profiles.unwrap().profiles.remove(0).mods;
            mods.into_iter().map(|item| item.settings).collect()
        };
        let none: Vec<String> = vec![];
        assert_eq!(settings(), [none.clone(), none.clone()]);

        let state = world.data.path().join("mod-state").join(HERE);
        let folders = state.join("default").join(slot).join("data");
        fs::create_dir_all(folders.join("radio/music")).unwrap();
        // A mod could leave this behind.
        std::os::unix::fs::symlink("/etc", folders.join("pets")).unwrap();
        assert_eq!(settings().concat(), ["radio/"]);
        let open = |id: &str, path: &str| {
            world
                .service
                .settings_file(targets, HERE, "default", id, path)
        };
        let folder = open("radio", "radio/").unwrap();
        assert_eq!(folder, folders.canonicalize().unwrap().join("radio"));
        for (id, path) in [
            ("radio", "radio"),
            ("radio", "radio/music/"),
            ("radio", "pets/"),
            ("pets", "pets/"),
            ("else", "else/"),
        ] {
            assert!(open(id, path).is_err(), "{id} {path}");
        }
    }

    #[test]
    fn a_mods_settings_can_be_opened_before_the_first_play() {
        let mut world = World::new();
        let files: &[(&str, &[u8])] = &[
            ("mods/pets.dll", &x64_dll()),
            ("mods/pets/names.txt", b"Rex"),
        ];
        let entry = world.publish("pets", "1.0.0", files);
        entry["versions"][0]["keep_on_update"] =
            json!(["{mods}/pets/names.txt", "{mods}/pets.ini"]);
        world.plugin("radio", "1.0.0");
        world.import("own", json!({}));
        world.install("pets").unwrap();
        world.install("radio").unwrap();
        let Availability::Available { contract } = &mut world.target.availability else {
            unreachable!()
        };
        contract.mechanism = crate::mod_contract::ModMechanism::RuntimeDeclared;

        let settings = |world: &World| -> Vec<Vec<String>> {
            let targets = std::slice::from_ref(&world.target);
            let view = world.service.view(targets, Some(HERE));
            let mods = view.profiles.unwrap().profiles.remove(0).mods;
            mods.into_iter().map(|item| item.settings).collect()
        };
        // A mod from disk that has not written any, one that brings a file, and
        // one that says nothing.
        let none: Vec<String> = vec![];
        assert_eq!(
            settings(&world),
            [none.clone(), vec!["pets/names.txt".into()], none]
        );
        let open = |id: &str, path: &str| {
            let targets = std::slice::from_ref(&world.target);
            world
                .service
                .settings_file(targets, HERE, "default", id, path)
        };
        let names = open("pets", "pets/names.txt").unwrap();
        assert_eq!(fs::read_to_string(&names).unwrap(), "Rex");
        fs::write(&names, "Bello").unwrap();
        for (id, path) in [
            ("pets", "pets.dll"),
            ("pets", "../../../mod-profiles.json"),
            ("pets", "pets.ini"),
            ("radio", "pets/names.txt"),
            ("else", "pets/names.txt"),
        ] {
            assert!(open(id, path).is_err(), "{id} {path}");
        }
        let folder = names.parent().unwrap().parent().unwrap();
        fs::write(folder.join("pets.ini"), "bark=1").unwrap();
        fs::write(folder.join("own.ini"), "a=1").unwrap();
        let found = settings(&world);
        assert_eq!(found[0], ["own.ini"]);
        assert_eq!(found[1], ["pets/names.txt", "pets.ini"]);
        assert_eq!(folder_of(&world), folder);
        assert_eq!(fs::read_to_string(&names).unwrap(), "Bello");
    }

    fn needs(id: &str, min: &str) -> Value {
        json!([{ "id": id, "min": min }])
    }

    #[test]
    fn a_mod_is_installed_with_what_it_needs_and_is_ready_to_play() {
        let mut world = World::new();
        world.plugin("vicehook", "0.20.0");
        world.plugin("kerosene", "1.4.0")["requires"] = needs("vicehook", "0.19");

        let offer = world.offer("kerosene").unwrap();
        let steps: Vec<_> = offer.steps.iter().map(|step| step.id.as_str()).collect();
        assert_eq!(steps, ["vicehook", "kerosene"]);
        assert_eq!(offer.steps[0].homepage, "https://github.com/someone/pets");
        assert_eq!(
            offer.download,
            offer.steps[0].download + offer.steps[1].download
        );

        let done = world.install("kerosene").unwrap();
        assert!(done.enabled, "{:?}", done.issues);
        assert_eq!(done.name, "KEROSENE");
        assert_eq!(world.state(), ["vicehook 0.20.0", "kerosene 1.4.0"]);
        world.prepare().unwrap();

        let record = world
            .service
            .library
            .record(&world.profile().mods[1].digest)
            .unwrap();
        assert_eq!(record.source.name, "kerosene.zip");
        let targets = std::slice::from_ref(&world.target);
        let shown = world.service.view(targets, Some(HERE)).profiles.unwrap();
        assert_eq!(
            shown.profiles[0].mods[1].declaration, None,
            "the list only offers what fits"
        );
        assert_eq!(record.source.asset, offer.steps[1].asset);
        assert_eq!(
            world.offer("kerosene").unwrap_err(),
            "KEROSENE 1.4.0 is already installed."
        );
    }

    #[test]
    fn what_is_there_already_is_not_downloaded_again() {
        let mut world = World::new();
        world.plugin("vicehook", "0.19.0");
        world.plugin("kerosene", "1.4.0")["requires"] = needs("vicehook", "0.19");
        world.install("kerosene").unwrap();
        let turn = |id: &str, enabled| {
            let edit = crate::mods::service::Edit::SetEnabled {
                profile: "default".into(),
                mod_id: id.into(),
                enabled,
            };
            let targets = std::slice::from_ref(&world.target);
            world.service.edit(targets, HERE, edit, 8).unwrap();
        };
        turn("vicehook", false);
        turn("kerosene", false);
        let offer = world.offer("kerosene").unwrap();
        assert_eq!((offer.steps.len(), offer.download), (2, 0));
        assert!(world.install("kerosene").unwrap().enabled);
        assert!(world.asked.borrow().is_empty());
        assert_eq!(world.state(), ["vicehook 0.19.0", "kerosene 1.4.0"]);

        // A newer version that is content with the loader leaves it alone.
        world.plugin("vicehook", "0.20.0");
        world.plugin("kerosene", "1.5.0")["requires"] = needs("vicehook", "0.19");
        let offer = world.offer("kerosene").unwrap();
        assert_eq!(offer.steps.len(), 1);
        let had = offer.steps[0].replaces.clone().unwrap();
        assert_eq!((had.version.as_deref(), had.listed), (Some("1.4.0"), true));
        // One that is not brings it along.
        world.plugin("kerosene", "1.6.0")["requires"] = needs("vicehook", "0.20");
        assert!(world.install("kerosene").unwrap().enabled);
        assert_eq!(*world.asked.borrow(), ["vicehook", "kerosene"]);
        assert_eq!(world.state(), ["vicehook 0.20.0", "kerosene 1.6.0"]);
        world.prepare().unwrap();
    }

    #[test]
    fn nothing_but_the_offer_is_installed() {
        let mut world = World::new();
        world.plugin("pets", "1.0.0");
        let download = world.download(world.offer("pets").unwrap()).unwrap();
        // The author published another version in the meantime.
        world.plugin("pets", "1.1.0");
        assert_eq!(world.accept(&download).err().unwrap(), CHANGED);
        drop(download);

        // Another mod it does not work with was installed in the meantime.
        world.plugin("pets", "1.1.0")["conflicts"] = json!(["cats"]);
        let download = world.download(world.offer("pets").unwrap()).unwrap();
        world.import("cats", json!({}));
        assert_eq!(world.accept(&download).err().unwrap(), CHANGED);
        assert_eq!(world.state(), ["cats "]);

        // A file that is not the listed one.
        let offer = world.offer("pets").unwrap();
        let sha256 = offer.steps[0].asset.clone().unwrap();
        world.files.insert(sha256, b"PK something else".to_vec());
        let error = world.download(offer).err().unwrap();
        assert!(error.contains("not the one the list describes"), "{error}");
        assert_eq!(world.state(), ["cats "]);
        let staging = world.data.path().join("mods/staging");
        drop(download);
        assert_eq!(fs::read_dir(staging).unwrap().count(), 0);
    }

    #[test]
    fn a_mod_it_does_not_work_with_is_turned_off_unless_it_is_needed() {
        let mut world = World::new();
        world.import("cats", json!({}));
        world.import("dogs", json!({ "conflicts": ["pets"] }));
        world.plugin("pets", "1.0.0")["conflicts"] = json!(["cats"]);
        let offer = world.offer("pets").unwrap();
        let off: Vec<_> = offer.turns_off.iter().map(|other| &other.name).collect();
        assert_eq!(off, ["cats", "dogs"]);
        assert!(world.install("pets").unwrap().enabled);
        assert_eq!(world.state(), ["-cats ", "-dogs ", "pets 1.0.0"]);

        let mut world = World::new();
        world.import("cats", json!({}));
        world.import("cat-food", json!({ "requires": ["cats"] }));
        world.plugin("pets", "1.0.0")["conflicts"] = json!(["cats"]);
        assert_eq!(
            world.offer("pets").unwrap_err(),
            "It does not work with cats, which cat-food needs."
        );
    }

    /// The same file in two mods is fine; two different ones are the user's
    /// decision, as for mods from disk.
    #[test]
    fn a_file_two_mods_bring_only_stops_it_when_they_differ() {
        let mut world = World::new();
        let dll = x64_dll();
        for (id, sound) in [("dogs", b"woof"), ("wolves", b"woof"), ("foxes", b"ring")] {
            let own = format!("mods/{id}.dll");
            let files = [("mods/shared/bark.wav", &sound[..]), (&own, &dll)];
            world.publish(id, "1.0.0", &files);
        }
        assert!(world.install("dogs").unwrap().enabled);
        assert!(world.install("wolves").unwrap().enabled);
        world.prepare().unwrap();
        world.mods.last_mut().unwrap()["conflicts"] = json!(["wolves"]);
        let done = world.install("foxes").unwrap();
        assert!(!done.enabled);
        assert_eq!(done.issues.len(), 1);
        assert_eq!(
            world.state(),
            ["dogs 1.0.0", "wolves 1.0.0", "-foxes 1.0.0"],
            "it stays off, so the mod it would replace stays on"
        );
        world.prepare().unwrap();
    }

    #[test]
    fn pengvin_vise_scripts_are_consented_and_staged_with_the_host() {
        use crate::mods::{domain::tests::x64_so, plan::tests::native_capability};
        let mut world = World::new();
        world.target.availability = Availability::Available {
            contract: native_capability().into(),
        };
        let mut host = published("vise");
        host["requires"] = json!([]);
        let mut list = catalogue(vec![host]);
        list.list = List::Native;
        let version = &mut list.entries[0].versions[0];
        let elf = x64_so();
        version.asset.url =
            "https://github.com/someone/pets/releases/download/v1/libvise.so".into();
        version.asset.size = elf.len() as u64;
        version.asset.sha256 = format!("{:x}", Sha256::digest(&elf));
        world.files.insert(version.asset.sha256.clone(), elf);
        version.install.clear();
        version.native = Some(Native {
            library: "libvise.so".into(),
            making: Making::Ready(version.asset.clone()),
            packs: vec![],
            code: String::new(),
            upstream: None,
        });
        for (id, from, file) in [
            ("no-honor", "scripts/**", "scripts/no_honor.luau"),
            (
                "no-relationship",
                "scripts/no_relationship.luau",
                "scripts/no_relationship.luau",
            ),
            ("unsafe-script", "scripts/**", "scripts/plugin.so"),
        ] {
            let item = world.publish(id, "1.0", &[(file, b"print(1)")]);
            item["requires"] = needs("vise", "0.5.0");
            item["versions"][0]["install"] = json!([{"from":from,"to":"{exe}/scripts/"}]);
        }
        let targets = std::slice::from_ref(&world.target);
        list.add_vise_scripts(catalogue(world.mods.clone()));
        let install = |id| {
            let offer = world.service.offer(targets, &list, HERE, id)?;
            let download = world
                .service
                .fetch(&list, offer, &CancelToken::new(), &world)?;
            world.service.accept(targets, &list, &download, 7)
        };
        assert!(install("no-honor").unwrap().enabled);
        assert!(install("no-relationship").unwrap().enabled);
        assert!(install("unsafe-script").is_err());
        assert_eq!(
            world.state(),
            ["vise 1.10.0", "no-honor 1.0", "no-relationship 1.0"]
        );
        world.prepare().unwrap();
        let mut doc = world.service.profiles().unwrap();
        let records = world.service.library.records();
        let plan = |doc: &crate::mods::profiles::ModProfiles| {
            doc.analyse(
                HERE,
                "default",
                &records,
                world.target.availability.contract(),
            )
            .unwrap()
        };
        let deployed = plan(&doc);
        for name in ["no_honor", "no_relationship"] {
            assert!(
                deployed
                    .staged
                    .iter()
                    .any(|f| f.target == format!("vise/scripts/{name}.luau"))
            );
        }
        doc.set_enabled(HERE, "default", "vise", false, 10).unwrap();
        assert!(!plan(&doc).deployable());
        doc.set_enabled(HERE, "default", "vise", true, 11).unwrap();
        doc.set_enabled(HERE, "default", "no-relationship", false, 12)
            .unwrap();
        assert!(plan(&doc).deployable());
        assert!(
            !plan(&doc)
                .staged
                .iter()
                .any(|f| f.target == "vise/scripts/no_relationship.luau")
        );
        assert_eq!(
            doc.installations
                .get_mut(HERE)
                .unwrap()
                .consent
                .revoke_mod("no-honor"),
            1
        );
        assert!(!plan(&doc).deployable());
    }

    #[test]
    fn mods_that_need_each_other_and_scripts_work() {
        let mut world = World::new();
        world.plugin("one", "1.0.0")["requires"] = needs("two", "1.0");
        world.plugin("two", "1.0.0")["requires"] = needs("one", "1.0");
        assert!(world.install("one").unwrap().enabled);
        assert_eq!(world.state(), ["two 1.0.0", "one 1.0.0"]);

        world.plugin("vicehook", "0.20.0");
        let script = [("mods/scripts/taxi.luau", &b"print('taxi')"[..])];
        world.publish("taxi", "1.0.0", &script)["requires"] = needs("vicehook", "0.1");
        assert!(world.install("taxi").unwrap().enabled);
        world.prepare().unwrap();
        world.publish("alone", "1.0.0", &script);
        let error = world.install("alone").err().unwrap();
        assert!(error.contains("no .dll or .asi plugin"), "{error}");
    }

    /// Some mods load a part of themselves from their own folder. The list
    /// knows, a folder from disk does not say.
    #[test]
    fn a_plugin_in_a_folder_is_installed_when_the_list_puts_it_there() {
        let mut world = World::new();
        let dll = x64_dll();
        world.publish(
            "news",
            "1.0.0",
            &[("mods/news.dll", &dll), ("mods/news/core.dll", &dll)],
        );
        assert!(world.install("news").unwrap().enabled);
        world.prepare().unwrap();
        let profile = world.profile();
        let record = world
            .service
            .library
            .record(&profile.mods[0].digest)
            .unwrap();
        let grants = &world.service.profiles().unwrap().installations[HERE].consent;
        let allowed = &grants.0.values().next().unwrap().code_files;
        assert_eq!(*allowed, ["news.dll", "news/core.dll"]);
        assert_eq!(record.code_files().count(), 2);

        let old = crate::mods::domain::tests::fake_pe(0x014c, true, false);
        world.publish(
            "older",
            "1.0.0",
            &[("mods/older.dll", &dll), ("mods/older/core.dll", &old)],
        );
        let error = world.install("older").err().unwrap();
        assert!(error.contains("older/core.dll"), "{error}");
    }

    #[test]
    fn only_what_the_runtime_can_load_is_offered() {
        let mut world = World::new();
        world.plugin("vise", "0.9.10")["versions"][0]["install"] =
            json!([{ "from": "xinput1_4.dll", "to": "{exe}/" }]);
        world.plugin("heist", "1.0.0")["requires"] = needs("vise", "0.9");
        world.plugin("old", "1.0.0")["requires"] = needs("pets", "2.0");
        world.plugin("lost", "1.0.0")["requires"] = needs("nowhere", "1.0");
        world.plugin("broken", "1.0.0")["versions"][0]["builds"] = json!({ "larpcity": "broken" });
        world.plugin("script", "1.0.0")["versions"][0]["install"] =
            json!([{ "from": "a.asi", "to": "{mods}/" }]);
        world.plugin("pets", "1.0.0");
        if let Availability::Available { contract } = &mut world.target.availability {
            contract.formats = vec!["dll".into()];
        }
        let list = catalogue(world.mods.clone());
        let why = |id: &str| {
            fits(&list, list.entry(id).unwrap(), Some(&world.target))
                .err()
                .unwrap_or_default()
        };
        assert_eq!(why("pets"), "");
        assert!(why("vise").contains("next to the game's program"));
        assert!(why("heist").starts_with("VISE puts files"));
        assert_eq!(why("old"), "OLD needs PETS 2.0, and the list has 1.0.0.");
        assert_eq!(why("lost"), "LOST needs nowhere, which is not in the list.");
        assert_eq!(
            why("broken"),
            "BROKEN 1.0.0 is known not to work with LarpCity."
        );
        assert_eq!(
            why("script"),
            "SCRIPT is a .asi mod, which LarpCity does not load."
        );
        let anywhere = |id: &str| fits(&list, list.entry(id).unwrap(), None).is_ok();
        assert!(anywhere("script") && anywhere("broken") && !anywhere("heist"));

        world.target.availability = Availability::NoLoader {
            reason: "No loader here.".into(),
        };
        assert_eq!(world.offer("pets").unwrap_err(), "No loader here.");
    }

    #[test]
    fn hotkeys_two_mods_share_are_named() {
        let mut world = World::new();
        world.plugin("menu", "1.0.0")["claims"] = json!({ "hotkeys": ["Ctrl + F6", "F8"] });
        world.plugin("pets", "1.0.0")["claims"] = json!({ "hotkeys": ["ctrl+f6", "F7"] });
        world.install("menu").unwrap();
        let shared = world.offer("pets").unwrap().shared_hotkeys;
        assert_eq!(shared.len(), 1);
        assert_eq!((&*shared[0].key, &*shared[0].with), ("ctrl+f6", "MENU"));
    }

    /// A real list and a place for the files of its mods. Each is prepared for
    /// a session as if its runtime were installed. Nothing is run.
    struct Published {
        folder: tempfile::TempDir,
        tools: crate::tools::Tools,
        list: Catalogue,
        target: Target,
        /// Loaders are needed by many: one download is enough.
        once: std::sync::Mutex<()>,
    }

    impl Published {
        fn new(list: List, contract: crate::mod_contract::ModContract) -> Self {
            use crate::mods::catalogue::{current, refresh};
            let folder = tempfile::tempdir().unwrap();
            let tools = crate::tools::Tools::new(BTreeMap::new());
            refresh(&tools, folder.path(), list).unwrap();
            let mut target = target();
            target.availability = Availability::Available {
                contract: Box::new(contract),
            };
            Self {
                list: Catalogue::clone(&current(folder.path(), list).unwrap()),
                folder,
                tools,
                target,
                once: std::sync::Mutex::new(()),
            }
        }

        fn fitting(&self) -> Vec<&Entry> {
            let fits = |entry: &&Entry| fits(&self.list, entry, Some(&self.target)).is_ok();
            self.list.entries.iter().filter(fits).collect()
        }

        /// Installs the version in `list`, turned on and ready for Play.
        fn install(&self, service: &ModService, list: &Catalogue, id: &str) -> Result<(), String> {
            let targets = std::slice::from_ref(&self.target);
            let offer = service.offer(targets, list, HERE, id)?;
            let cancel = CancelToken::new();
            let download = service.fetch(list, offer, &cancel, &Wanted(self, id))?;
            let done = service.accept(targets, list, &download, 1)?;
            if !done.enabled {
                return Err(serde_json::to_string(&done.issues).unwrap());
            }
            let contract = self.target.availability.contract().unwrap();
            service.prepare(&self.target.installation, contract, 2, &CancelToken::new())
        }
    }

    /// The files for one of them.
    struct Wanted<'a>(&'a Published, &'a str);

    impl Supply for Wanted<'_> {
        fn file(&self, step: &Step, asset: &Asset, to: &Path, _: u64) -> Result<(), String> {
            let Self(published, id) = self;
            let kept = published.folder.path().join(&asset.sha256);
            let shared = kept.exists() || step.id != *id;
            let _turn = shared.then(|| published.once.lock().unwrap());
            crate::runtime_install::fetch_file(
                &published.tools,
                &asset.url,
                asset.size,
                &kept,
                &CancelToken::new(),
                |_| {},
                |error| error.to_owned(),
            )?;
            fs::copy(kept, to).map(|_| ()).map_err(|e| e.to_string())
        }

        fn build(
            &self,
            step: &Step,
            library: &str,
            source: &Source,
            at: &Path,
        ) -> Result<Built, String> {
            let Self(published, _) = self;
            let home = PathBuf::from(std::env::var_os("HOME").unwrap());
            let cargo = crate::build_tools::cargo_home(&home);
            let own = published.folder.path().join("rust");
            compile::Workshop {
                tools: &published.tools,
                search: crate::build_tools::Search::of(&cargo, &published.tools, &own),
                log: published.folder.path().join(format!("{}.log", step.id)),
                id: "test",
                cancel: &CancelToken::new(),
            }
            .build(&step.name, library, source, at)
        }
    }

    /// Tries every one of `sample`, some at a time. Returns what went wrong.
    fn try_all(
        sample: &[&Entry],
        check: impl Fn(&Entry) -> Result<(), String> + Sync,
    ) -> Vec<String> {
        let left = std::sync::Mutex::new(sample.iter());
        let problems = std::sync::Mutex::new(vec![]);
        std::thread::scope(|threads| {
            for _ in 0..6 {
                threads.spawn(|| {
                    loop {
                        let Some(entry) = left.lock().unwrap().next() else {
                            break;
                        };
                        if let Err(error) = check(entry) {
                            let problem = format!("{}: {error}", entry.id);
                            problems.lock().unwrap().push(problem);
                        }
                    }
                });
            }
        });
        problems.into_inner().unwrap()
    }

    #[test]
    #[ignore = "uses the network"]
    fn published_mods_can_be_updated_and_taken_back() {
        const SAMPLE: usize = 12;
        const LARGEST: u64 = 2_000_000;

        let published = Published::new(
            List::Windows,
            crate::mod_contract::reviewed_contracts().remove(0),
        );
        let several = |entry: &&Entry| {
            entry.versions.len() > 1
                && entry.versions[..2]
                    .iter()
                    .all(|version| version.asset.size <= LARGEST)
        };
        let sample: Vec<_> = published
            .fitting()
            .into_iter()
            .filter(several)
            .step_by(SAMPLE)
            .collect();
        let problems = try_all(&sample, |entry| {
            let data = tempfile::tempdir().unwrap();
            let service = ModService::new(data.path());
            let targets = std::slice::from_ref(&published.target);
            let mut before = published.list.clone();
            let then = before
                .entries
                .iter_mut()
                .find(|other| other.id == entry.id)
                .unwrap();
            then.versions.remove(0);
            published.install(&service, &before, &entry.id)?;

            let has = || {
                let document = service.profiles().unwrap();
                let digest = document.installations[HERE].profiles["default"]
                    .mods
                    .iter()
                    .find(|item| item.id == entry.id)
                    .unwrap()
                    .digest
                    .clone();
                service
                    .library
                    .records()
                    .into_iter()
                    .find(|record| record.digest == digest)
                    .unwrap()
                    .version
                    .unwrap()
            };
            let updates = service.updates(targets, &published.list, HERE)?;
            let Some(update) = updates.iter().find(|update| update.offer.id == entry.id) else {
                return Err("no update".into());
            };
            println!(
                "{} {} to {}, plain: {}",
                entry.id,
                has(),
                entry.newest().version,
                update.plain
            );
            published.install(&service, &published.list, &entry.id)?;
            assert_eq!(has(), entry.newest().version);
            let back = json!({ "action": "goBack", "profile": "default", "modId": entry.id });
            service.edit(targets, HERE, serde_json::from_value(back).unwrap(), 3)?;
            assert_ne!(has(), entry.newest().version);
            let contract = published.target.availability.contract().unwrap();
            service.prepare(
                &published.target.installation,
                contract,
                4,
                &CancelToken::new(),
            )
        });
        println!("{} tried, went wrong: {problems:#?}", sample.len());
        assert!(problems.len() * 5 < sample.len());
    }

    #[test]
    #[ignore = "uses the network"]
    fn the_published_mods_can_be_installed() {
        const SAMPLE: usize = 6;
        const LARGEST: u64 = 5_000_000;

        let published = Published::new(
            List::Windows,
            crate::mod_contract::reviewed_contracts().remove(0),
        );
        let fitting = published.fitting();
        let small = |entry: &&Entry| entry.newest().asset.size <= LARGEST;
        let sample: Vec<_> = fitting
            .iter()
            .copied()
            .filter(small)
            .step_by(SAMPLE)
            .collect();
        let problems = try_all(&sample, |entry| {
            let data = tempfile::tempdir().unwrap();
            published.install(&ModService::new(data.path()), &published.list, &entry.id)
        });
        println!(
            "{} of {} mods fit; {} tried, not installed: {problems:#?}",
            fitting.len(),
            published.list.entries.len(),
            sample.len()
        );
        assert!(problems.len() * 5 < sample.len());
    }

    /// `cargo test -- --ignored the_community_mods` builds or downloads every
    /// native mod of the list and puts them all into one profile, as a user
    /// would who wants everything. `PIERHEAD_MODS=radio,pets` tries only those.
    #[test]
    #[ignore = "uses the network and builds for some minutes"]
    fn the_community_mods_can_be_installed() {
        let contract = crate::mods::plan::tests::native_capability();
        let published = Published::new(List::Native, contract);
        let targets = std::slice::from_ref(&published.target);
        // What the wanted mods need is installed before them, as with all.
        let wanted = std::env::var("PIERHEAD_MODS").unwrap_or_default();
        let wanted: Vec<_> = (published.list.entries.iter())
            .filter(|entry| wanted.split(',').any(|id| id == entry.id))
            .flat_map(|entry| published.list.with_needs(entry).unwrap())
            .map(|entry| entry.id.as_str())
            .collect();
        let (needing, alone): (Vec<_>, Vec<_>) = published
            .fitting()
            .into_iter()
            .filter(|entry| wanted.is_empty() || wanted.contains(&entry.id.as_str()))
            .partition(|entry| !entry.requires.is_empty());
        let count = needing.len() + alone.len();
        println!("{count} of {} mods", published.list.entries.len());

        let data = tempfile::tempdir().unwrap();
        let service = ModService::new(data.path());
        // One at a time changes the profile, and a mod that is needed comes
        // before those that need it.
        let turn = std::sync::Mutex::new(());
        let mut problems = vec![];
        for group in [&alone, &needing] {
            problems.extend(try_all(group, |entry| {
                let offer = {
                    let _turn = turn.lock().unwrap();
                    service.offer(targets, &published.list, HERE, &entry.id)?
                };
                let supply = Wanted(&published, &entry.id);
                let download =
                    service.fetch(&published.list, offer, &CancelToken::new(), &supply)?;
                let _turn = turn.lock().unwrap();
                let done = service.accept(targets, &published.list, &download, 1)?;
                match done.enabled {
                    true => Ok(()),
                    false => Err(serde_json::to_string(&done.issues).unwrap()),
                }
            }));
        }
        let contract = published.target.availability.contract().unwrap();
        service
            .prepare(
                &published.target.installation,
                contract,
                2,
                &CancelToken::new(),
            )
            .unwrap();
        assert!(problems.is_empty(), "{problems:#?}");
        let ready = service.library.records().len();
        assert!(ready >= count, "{ready} of {count}");
    }
}
