//! Installing a mod from the signed list, with everything it needs.
//!
//! Pressing Install is the consent to run a mod's code, so everything an
//! install does is worked out before: an [`Offer`] names each mod it would
//! download, by whom, and each mod it would turn off. The install carries the
//! offer's identity, and is refused when it would now do anything else.
//!
//! Files are downloaded and unpacked without the operation lease. Only
//! [`ModService::accept`], which puts the result into the library and the
//! profile, needs it.

use super::catalogue::{Asset, Catalogue, Entry, Tried, compare};
use super::library::ModRecord;
use super::package;
use super::profiles::{ModProfiles, ProfileMod};
use super::service::{Installed, ModService, Target};
use crate::cancel::CancelToken;
use crate::runtime_install::sha256_file;
use crate::staging::StagingDir;
use serde::Serialize;
use sha2::{Digest, Sha256};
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
    /// Bytes to download; 0 for a version that is in the library.
    pub download: u64,
    pub replaces: Option<Replaced>,
    /// The library version, or `None` for one that is downloaded.
    pub digest: Option<String>,
    /// SHA-256 of the file to download.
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
                "{} puts files next to the game's program, which VI Launcher does not do yet.",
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
        let plugin = |from: &str| {
            let (_, format) = from.rsplit_once('.')?;
            let format = format.to_ascii_lowercase();
            matches!(format.as_str(), "dll" | "asi" | "so").then_some(format)
        };
        let other = newest
            .install
            .iter()
            .filter_map(|rule| plugin(&rule.from))
            .find(|format| !formats.contains(format));
        if let Some(format) = other {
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
        if let Some(reason) = target.availability.reason() {
            return Err(reason.to_owned());
        }
        let entry = catalogue
            .entry(id)
            .ok_or("This mod is no longer in the list.")?;
        let all = fits(catalogue, entry, Some(target))?;
        for (at, one) in all.iter().enumerate() {
            let clash = |other: &&&Entry| {
                one.conflicts.contains(&other.id) || other.conflicts.contains(&one.id)
            };
            if let Some(other) = all[at + 1..].iter().find(clash) {
                return Err(format!(
                    "It needs {} and {}, which do not work together.",
                    one.name, other.name
                ));
            }
        }

        let document = self.profiles()?;
        let records = self.library.records();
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
                if item.id == entry.id {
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
                replaces: had
                    .and_then(|had| had.record)
                    .filter(|had| Some(&had.digest) != known.map(|record| &record.digest))
                    .map(|record| Replaced {
                        version: record.version.clone(),
                        listed: record.source.asset.is_some(),
                    }),
                digest: known.map(|record| record.digest.clone()),
                asset: known.is_none().then(|| asset.to_owned()),
            });
        }
        if steps.is_empty() {
            return Err(format!(
                "{} {} is already installed.",
                entry.name,
                entry.newest().version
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
            serde_json::to_vec(&(installation, &steps, &turns_off))
                .map_err(|error| error.to_string())?,
        );
        Ok(Offer {
            installation: installation.to_owned(),
            id: entry.id.clone(),
            name: entry.name.clone(),
            identity: format!("{:x}", identity.finalize()),
            download: steps.iter().map(|step| step.download).sum(),
            steps,
            turns_off,
            shared_hotkeys,
        })
    }

    /// Gets every file of an offer with `get`, checks it against the list and
    /// unpacks it. `get` is told how many bytes came before.
    pub fn fetch(
        &self,
        catalogue: &Catalogue,
        offer: Offer,
        cancel: &CancelToken,
        get: impl Fn(&Step, &Asset, &Path, u64) -> Result<(), String>,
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
            // The file, its content and the package made of it.
            let stage = self.library.stage(step.download.saturating_mul(3))?;
            let file = stage.path().join("download");
            get(step, &version.asset, &file, done)?;
            cancel.check()?;
            done += step.download;
            if sha256_file(&file)? != *asset {
                return Err(format!(
                    "The file of {} is not the one the list describes. Nothing was installed.",
                    step.name
                ));
            }
            let package = package::assemble(&file, entry, version, stage.path(), cancel)
                .map_err(|error| cannot(&step.name, &error))?;
            files.push(Fetched {
                asset: asset.clone(),
                name: version.asset.file_name(),
                settings: package::settings(version),
                package,
                _stage: stage,
            });
        }
        Ok(Download { offer, files })
    }

    /// Installs what was downloaded for an offer, if that is still what
    /// installing the mod does: into the library, into the profile Play uses,
    /// allowed to run and enabled. The profile changes at the end and at once,
    /// or not at all.
    pub fn accept(
        &self,
        targets: &[Target],
        catalogue: &Catalogue,
        download: &Download,
        now: u64,
    ) -> Result<Installed, String> {
        let installation = download.offer.installation.as_str();
        let offer = self.offer(targets, catalogue, installation, &download.offer.id)?;
        if offer.identity != download.offer.identity {
            return Err(CHANGED.into());
        }
        let target = Self::target(targets, installation)?;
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
        for other in &offer.turns_off {
            document.set_enabled(installation, &profile, &other.id, false, now)?;
        }
        let issues = self.enrol(&mut document, target, &profile, &records, true, now)?;
        if !issues.is_empty() {
            // It did not get its turn, so the others keep theirs.
            for other in &offer.turns_off {
                document.set_enabled(installation, &profile, &other.id, true, now)?;
            }
        }
        self.save(&document)?;
        Ok(Installed::of(
            &document,
            installation,
            &profile,
            &offer.name,
            issues,
        ))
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
            self.service
                .fetch(&list, offer, &CancelToken::new(), |step, asset, file, _| {
                    self.asked.borrow_mut().push(step.id.clone());
                    fs::write(file, &self.files[&asset.sha256]).map_err(|e| e.to_string())
                })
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
            self.service.prepare(&self.target.installation, contract, 9)
        }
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

    /// `cargo test -- --ignored the_published_mods` downloads a sample of the
    /// listed mods, each into an empty folder, and prepares it for a session
    /// of the reviewed runtime. Nothing is run.
    #[test]
    #[ignore = "uses the network"]
    fn the_published_mods_can_be_installed() {
        use crate::mods::catalogue::{current, refresh};
        use crate::tools::Tools;
        use std::sync::Mutex;
        const SAMPLE: usize = 6;
        const LARGEST: u64 = 5_000_000;

        let temp = tempfile::tempdir().unwrap();
        let tools = Tools::new(BTreeMap::new());
        refresh(&tools, temp.path()).unwrap();
        let list = current(temp.path()).unwrap();
        let mut target = target();
        target.availability = Availability::Available {
            contract: Box::new(crate::mod_contract::reviewed_contracts().remove(0)),
        };
        let fitting: Vec<&Entry> = list
            .entries
            .iter()
            .filter(|entry| fits(&list, entry, Some(&target)).is_ok())
            .collect();
        let sample: Vec<&Entry> = fitting
            .iter()
            .filter(|entry| entry.newest().asset.size <= LARGEST)
            .step_by(SAMPLE)
            .copied()
            .collect();
        let install = |entry: &Entry| -> Result<(), String> {
            let data = tempfile::tempdir().unwrap();
            let service = ModService::new(data.path());
            let targets = std::slice::from_ref(&target);
            let offer = service.offer(targets, &list, HERE, &entry.id)?;
            let cancel = CancelToken::new();
            // Loaders are needed by many: one download is enough.
            static ONCE: Mutex<()> = Mutex::new(());
            let get = |_: &Step, asset: &Asset, file: &Path, _: u64| {
                let kept = temp.path().join(&asset.sha256);
                let shared = kept.exists() || entry.newest().asset != *asset;
                let _turn = shared.then(|| ONCE.lock().unwrap());
                let explain = |error: &str| error.to_owned();
                crate::runtime_install::fetch_file(
                    &tools,
                    &asset.url,
                    asset.size,
                    &kept,
                    &cancel,
                    |_| {},
                    explain,
                )?;
                fs::copy(kept, file).map(|_| ()).map_err(|e| e.to_string())
            };
            let download = service.fetch(&list, offer, &cancel, get)?;
            let done = service.accept(targets, &list, &download, 1)?;
            if !done.enabled {
                return Err(serde_json::to_string(&done.issues).unwrap());
            }
            let contract = target.availability.contract().unwrap();
            service.prepare(&target.installation, contract, 2)
        };
        let left = Mutex::new(sample.iter());
        let problems = Mutex::new(vec![]);
        std::thread::scope(|threads| {
            for _ in 0..6 {
                threads.spawn(|| {
                    loop {
                        let Some(entry) = left.lock().unwrap().next() else {
                            break;
                        };
                        if let Err(error) = install(entry) {
                            problems
                                .lock()
                                .unwrap()
                                .push(format!("{}: {error}", entry.id));
                        }
                    }
                });
            }
        });
        let problems = problems.into_inner().unwrap();
        println!(
            "{} of {} mods fit; {} tried, not installed: {problems:#?}",
            fitting.len(),
            list.entries.len(),
            sample.len()
        );
        assert!(problems.len() * 5 < sample.len());
    }
}
