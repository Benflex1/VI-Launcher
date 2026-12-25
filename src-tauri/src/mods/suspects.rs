//! Which mods may have made a session fail (B07): those that changed since the
//! last session with mods that went well. Every session keeps the list of what
//! it loaded, so nothing has to be guessed from the profile, which may have
//! changed since.

use super::library::ModRecord;
use super::profiles::ModProfiles;
use super::service::ModService;
use crate::contract::InstallationId;
use crate::mod_contract::{LoadedMod, LoadedMods, ModContract};
use crate::session::Summary;
use serde::Serialize;

/// A game that was closed sooner says nothing about its mods.
const WENT_WELL_SECONDS: u64 = 60;
const OTHER_PROFILE: &str =
    "Another mod profile is chosen now, so there is nothing to take back. Retry plays with it.";
const TAKEN_BACK_ALREADY: &str = "The mods can no longer be taken back. Look at the Mods page.";

/// What the history says about the mods of a failed session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suspects {
    /// A session with this mod profile went well before. Without one, nothing
    /// is known about any of its mods.
    pub compared: bool,
    pub changed: Vec<Changed>,
    /// How the changes can be taken back in one click.
    pub undo: Option<Undo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub name: String,
    pub version: Option<String>,
    /// It was there before, in another version.
    pub updated: bool,
    pub version_before: Option<String>,
    #[serde(skip)]
    id: String,
    #[serde(skip)]
    digest: String,
    #[serde(skip)]
    digest_before: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Undo {
    TurnOff,
    GoBack,
    Both,
}

fn went_well(session: &Summary) -> bool {
    session.kind.gameplay()
        && session.seconds >= WENT_WELL_SECONDS
        && matches!(session.outcome.as_str(), "Completed" | "Stopped")
}

/// The newest session comes first in `history`.
fn last_good<'a>(failed: &LoadedMods, history: &'a [Summary]) -> Option<&'a LoadedMods> {
    history
        .iter()
        .filter(|session| went_well(session))
        .filter_map(|session| session.mods.as_ref())
        .find(|mods| mods.installation == failed.installation && mods.profile == failed.profile)
}

fn changed(failed: &LoadedMods, good: &LoadedMods) -> Vec<Changed> {
    let before = |item: &LoadedMod| good.mods.iter().find(|other| other.id == item.id);
    failed
        .mods
        .iter()
        .map(|item| (item, before(item)))
        .filter(|(item, before)| before.is_none_or(|before| before.digest != item.digest))
        .map(|(item, before)| Changed {
            name: item.name.clone(),
            version: item.version.clone(),
            updated: before.is_some(),
            version_before: before.and_then(|before| before.version.clone()),
            id: item.id.clone(),
            digest: item.digest.clone(),
            digest_before: before.map(|before| before.digest.clone()),
        })
        .collect()
}

/// The profile without `changed`: what was updated goes back, the rest is
/// turned off. `None` if a mod that is on would be left without what it needs,
/// or if no mod would be left.
fn without(
    mut document: ModProfiles,
    failed: &LoadedMods,
    changed: &[Changed],
    library: &[ModRecord],
    contract: &ModContract,
    now: u64,
) -> Result<Option<(ModProfiles, Undo)>, String> {
    let (installation, profile) = (failed.installation.as_str(), failed.profile.as_str());
    let (mut back, mut off) = (false, false);
    for item in changed {
        let now_there = document
            .installations
            .get(installation)
            .and_then(|entry| entry.profiles.get(profile))
            .and_then(|profile| profile.mods.iter().find(|entry| entry.id == item.id));
        // The user has dealt with it.
        let Some(entry) = now_there.filter(|entry| entry.enabled && entry.digest == item.digest)
        else {
            continue;
        };
        if entry.previous.is_some() && entry.previous == item.digest_before {
            document.go_back(installation, profile, &item.id, now)?;
            back = true;
        } else {
            document.set_enabled(installation, profile, &item.id, false, now)?;
            off = true;
        }
    }
    let undo = match (back, off) {
        (true, true) => Undo::Both,
        (true, false) => Undo::GoBack,
        _ => Undo::TurnOff,
    };
    let plan = document.analyse(installation, profile, library, Some(contract))?;
    let left = document.installations[installation].profiles[profile]
        .mods
        .iter()
        .any(|item| item.enabled);
    Ok((left && plan.deployable()).then_some((document, undo)))
}

impl ModService {
    /// What the live deployment of a profile holds, by the names the user knows.
    pub(super) fn loaded(
        &self,
        installation: &InstallationId,
        profile: &str,
    ) -> Result<LoadedMods, String> {
        let pointer = self
            .deployments
            .pointer(installation, profile)?
            .ok_or(super::service::NO_MODS_ENABLED)?;
        let mods = pointer.current.mods.into_iter().map(|item| {
            let record = self.library.record(&item.digest).ok();
            LoadedMod {
                name: record
                    .as_ref()
                    .map_or_else(|| item.id.clone(), |record| record.name.clone()),
                version: record.and_then(|record| record.version),
                id: item.id,
                digest: item.digest,
            }
        });
        Ok(LoadedMods {
            installation: installation.as_str().into(),
            profile: profile.into(),
            mods: mods.collect(),
        })
    }

    /// `contract` is missing when the runtime cannot load mods any more.
    pub fn suspects(
        &self,
        failed: &LoadedMods,
        history: &[Summary],
        contract: Option<&ModContract>,
    ) -> Suspects {
        let good = last_good(failed, history);
        let changed = good.map_or_else(Vec::new, |good| changed(failed, good));
        let undo = contract
            .filter(|_| !changed.is_empty())
            .and_then(|contract| {
                let (document, library) = (self.profiles().ok()?, self.library.records());
                without(document, failed, &changed, &library, contract, 0)
                    .ok()?
                    .map(|(_, undo)| undo)
            });
        Suspects {
            compared: good.is_some(),
            changed,
            undo,
        }
    }

    /// Does what [`Suspects::undo`] offered. The caller holds the operation
    /// lease.
    pub fn take_back(
        &self,
        failed: &LoadedMods,
        suspects: &Suspects,
        contract: &ModContract,
        now: u64,
    ) -> Result<(), String> {
        let document = self.profiles()?;
        let active = document
            .installations
            .get(&failed.installation)
            .and_then(|entry| entry.active());
        if active != Some(failed.profile.as_str()) {
            return Err(OTHER_PROFILE.into());
        }
        let library = self.library.records();
        let (document, _) = without(document, failed, &suspects.changed, &library, contract, now)?
            .ok_or(TAKEN_BACK_ALREADY)?;
        self.save(&document)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::LaunchKind;

    fn loaded(profile: &str, mods: &[(&str, &str)]) -> LoadedMods {
        LoadedMods {
            installation: "a.0000000000000001".into(),
            profile: profile.into(),
            mods: mods
                .iter()
                .map(|(id, version)| LoadedMod {
                    id: (*id).into(),
                    name: id.to_uppercase(),
                    version: Some((*version).into()),
                    digest: format!("{id} {version}"),
                })
                .collect(),
        }
    }

    fn session(outcome: &str, seconds: u64, mods: Option<LoadedMods>) -> Summary {
        let mut session = crate::tests::summary("s", LaunchKind::Play, outcome);
        session.seconds = seconds;
        session.mods = mods;
        session
    }

    #[test]
    fn only_a_real_session_with_the_same_profile_counts_as_good() {
        let failed = loaded("default", &[("a", "1")]);
        let mods = |version| Some(loaded("default", &[("a", version)]));
        let history = [
            session("Failed", 900, mods("1")),
            session("Completed", 900, None),
            session("Completed", 20, mods("2")),
            session("Ended", 900, mods("3")),
            session("Completed", 900, Some(loaded("other", &[("a", "4")]))),
            session("Stopped", 900, mods("5")),
            session("Completed", 900, mods("6")),
        ];
        let good = last_good(&failed, &history).unwrap();
        assert_eq!(good.mods[0].version.as_deref(), Some("5"));
        assert!(last_good(&failed, &history[..5]).is_none());
    }

    #[test]
    fn new_and_updated_mods_changed_and_removed_ones_did_not() {
        let good = loaded("default", &[("same", "1"), ("moved", "1"), ("gone", "1")]);
        let failed = loaded("default", &[("same", "1"), ("moved", "2"), ("new", "1")]);
        let found: Vec<_> = changed(&failed, &good)
            .into_iter()
            .map(|item| (item.name, item.updated, item.version_before))
            .collect();
        assert_eq!(
            found,
            [
                ("MOVED".into(), true, Some("1".into())),
                ("NEW".into(), false, None)
            ]
        );
        assert!(changed(&good, &good).is_empty());
    }

    /// A launcher from before this list keeps it as an unknown field, and its
    /// own sessions have none.
    #[test]
    fn a_session_keeps_its_mods() {
        let with = session("Completed", 900, Some(loaded("default", &[("a", "1")])));
        let json = serde_json::to_value(&with).unwrap();
        let read: Summary = serde_json::from_value(json).unwrap();
        assert_eq!(read.mods, with.mods);
        let without = serde_json::to_value(session("Completed", 900, None)).unwrap();
        assert!(without.get("mods").is_none());
    }
}
