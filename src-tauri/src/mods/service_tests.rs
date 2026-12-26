//! End-to-end mod-library workflow with synthetic packages and disposable
//! state. Nothing here touches a runtime installation or a save.

use super::*;
use crate::mods::domain::tests::x64_dll;
use crate::mods::library::SourceKind;
use crate::staging::FREE_SPACE_OVERRIDE;
use std::fs;
use std::os::unix::fs::PermissionsExt;

const A: &str = "cnf-v124-amd.037de6c51b5e8012";
const B: &str = "cnf-v124-amd.00000000000000b0";

fn adapter() -> crate::adapters::Adapter {
    crate::adapters::roster(false)
        .into_iter()
        .find(|adapter| adapter.id == "cnf-v124-amd")
        .unwrap()
}

fn target(id: &str, supported: bool) -> Target {
    Target {
        installation: InstallationId::parse(id).unwrap(),
        runtime_id: "cnf-v124-amd".into(),
        name: "CNF v1.2.4".into(),
        version: "1.2.4-amd".into(),
        root: "/srv/synthetic".into(),
        active: true,
        family: Some(ManifestFamily::Cnf),
        release: Some("1.2.4-amd".into()),
        availability: if supported {
            Availability::Available {
                contract: Box::new(crate::mod_contract::tests::synthetic(&adapter())),
            }
        } else {
            crate::mods::domain::assess(&adapter(), &crate::mod_contract::ModSupport::Undeclared)
        },
    }
}

/// Deploys one profile directly, as `prepare` does before a modded Play.
impl ModService {
    pub(crate) fn deploy(
        &self,
        targets: &[Target],
        installation: &str,
        profile: &str,
        now: u64,
    ) -> Result<Pointer, String> {
        let target = Self::target(targets, installation)?;
        let Some(contract) = target.availability.contract() else {
            return Err(format!("{UNSUPPORTED} Nothing was deployed."));
        };
        let document = self.profiles()?;
        let plan = document.analyse(
            installation,
            profile,
            &self.library.records(),
            Some(contract),
        )?;
        self.deployments.deploy(
            &target.installation,
            profile,
            &plan,
            &self.library,
            now,
            &CancelToken::new(),
        )
    }

    fn verify_deployment(
        &self,
        targets: &[Target],
        installation: &str,
        profile: &str,
    ) -> Result<Pointer, String> {
        let target = Self::target(targets, installation)?;
        self.deployments
            .verify(&target.installation, profile)
            .map(|(pointer, _)| pointer)
    }
}

struct Fixture {
    _data: tempfile::TempDir,
    sources: tempfile::TempDir,
    data: PathBuf,
    service: ModService,
}

fn fixture() -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    Fixture {
        service: ModService::new(data.path()),
        data: data.path().to_path_buf(),
        _data: data,
        sources,
    }
}

impl Fixture {
    fn folder(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let folder = self.sources.path().join(name);
        let _ = fs::remove_dir_all(&folder);
        for (path, bytes) in files {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        folder
    }

    fn import(&self, name: &str, files: &[(&str, &[u8])], now: u64) -> ModRecord {
        let folder = self.folder(name, files);
        let cancel = CancelToken::new();
        let preview = self
            .service
            .preview(&folder, SourceKind::Folder, &cancel)
            .unwrap();
        assert!(preview.importable, "{:?}", preview.problems);
        self.service
            .import(
                &folder,
                SourceKind::Folder,
                &preview.digest,
                None,
                now,
                &cancel,
            )
            .unwrap()
    }

    fn edit(&self, targets: &[Target], installation: &str, edit: Edit) -> Result<(), String> {
        self.service.edit(targets, installation, edit, 5)
    }

    fn profile<'v>(&self, view: &'v ModsView, id: &str) -> &'v ProfileView {
        view.profiles
            .as_ref()
            .unwrap()
            .profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap()
    }
}

fn manifest(id: &str, version: &str) -> Vec<u8> {
    format!(
        r#"{{"schema":1,"id":"{id}","name":"{id} mod","version":"{version}","runtimes":[{{"family":"cnf","releases":["1.2.4-amd"]}}]}}"#
    )
    .into_bytes()
}

fn setup_profile(f: &Fixture, targets: &[Target]) -> (ModRecord, ModRecord) {
    let dll = x64_dll();
    let overlay = f.import(
        "overlay",
        &[
            ("overlay.asi", &dll),
            ("shared/config.ini", b"from overlay"),
            ("vi-mod.json", &manifest("overlay", "1.0")),
        ],
        1,
    );
    let hud = f.import(
        "hud",
        &[("hud.dll", &dll), ("shared/config.ini", b"from hud")],
        2,
    );
    f.edit(
        targets,
        A,
        Edit::CreateProfile {
            profile: "default".into(),
            name: "Default".into(),
        },
    )
    .unwrap();
    for record in [&overlay, &hud] {
        f.edit(
            targets,
            A,
            Edit::AddMod {
                profile: "default".into(),
                digest: record.digest.clone(),
            },
        )
        .unwrap();
        f.edit(
            targets,
            A,
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: record.id.clone(),
                enabled: true,
            },
        )
        .unwrap();
    }
    (overlay, hud)
}

fn grant(f: &Fixture, targets: &[Target], installation: &str, record: &ModRecord) {
    let request = f
        .service
        .consent_request(targets, installation, &record.digest)
        .unwrap();
    f.service
        .grant(targets, installation, &record.digest, &request.identity, 9)
        .unwrap();
}

#[test]
fn unsupported_installations_can_be_organized_but_never_activated() {
    let f = fixture();
    let targets = [target(A, false)];
    let (overlay, hud) = setup_profile(&f, &targets);

    let view = f.service.view(&targets, None);
    assert!(view.problem.is_none());
    assert_eq!(view.installation.as_deref(), Some(A));
    assert!(!view.installations[0].supported);
    assert!(matches!(
        view.installations[0].availability,
        Availability::LoaderDisabled { .. }
    ));
    assert_eq!(view.library.len(), 2);
    let profile = f.profile(&view, "default");
    assert_eq!(profile.mods.len(), 2);
    assert!(profile.mods.iter().all(|m| m.enabled));
    // Compatibility is shown from the manifest even without mod support.
    let overlay_view = profile.mods.iter().find(|m| m.id == overlay.id).unwrap();
    assert_eq!(overlay_view.declaration, Some(Declaration::ThisRelease));
    assert_eq!(overlay_view.consent, Some(ConsentState::Required));
    // Conflicts and load order are analysed; activation is blocked.
    let kinds: Vec<&Issue> = profile.plan.issues.iter().map(|i| &i.issue).collect();
    assert!(kinds.contains(&&Issue::CapabilityUnavailable));
    assert!(kinds.iter().any(|issue| matches!(
        issue,
        Issue::FileCollision { path, winner: None, .. } if path == "shared/config.ini"
    )));
    assert!(!profile.plan.deployable);
    assert_eq!(
        profile
            .plan
            .load_order
            .iter()
            .map(|e| e.file.as_str())
            .collect::<Vec<_>>(),
        ["hud.dll", "overlay.asi"]
    );

    // Selecting the profile for modded sessions and deploying are refused.
    let error = f
        .edit(
            &targets,
            A,
            Edit::Select {
                profile: Some("default".into()),
            },
        )
        .unwrap_err();
    assert!(error.contains("cannot be activated"), "{error}");
    let error = f.service.deploy(&targets, A, "default", 1).unwrap_err();
    assert!(error.contains("Nothing was deployed"), "{error}");
    assert!(!f.data.join("mods/deploy").exists());
    assert!(
        f.profile(&f.service.view(&targets, None), "default")
            .deployment
            .is_none()
    );

    // Consent may still be recorded; it is bound to this installation.
    grant(&f, &targets, A, &hud);
    let view = f.service.view(&targets, None);
    let hud_view = f
        .profile(&view, "default")
        .mods
        .iter()
        .find(|m| m.id == hud.id)
        .unwrap();
    assert_eq!(hud_view.consent, Some(ConsentState::Granted));
}

#[test]
fn a_supported_profile_deploys_and_verifies() {
    let f = fixture();
    let targets = [target(A, true)];
    let (overlay, hud) = setup_profile(&f, &targets);

    // Conflict and consent block deployment until resolved.
    let error = f.service.deploy(&targets, A, "default", 1).unwrap_err();
    assert!(error.contains("blocking issues"), "{error}");
    f.edit(
        &targets,
        A,
        Edit::Resolve {
            profile: "default".into(),
            path: "shared/config.ini".into(),
            winner: Some(hud.id.clone()),
        },
    )
    .unwrap();
    assert!(f.service.deploy(&targets, A, "default", 1).is_err());
    grant(&f, &targets, A, &overlay);
    grant(&f, &targets, A, &hud);
    let profile_view = f.service.view(&targets, None);
    let plan = &f.profile(&profile_view, "default").plan;
    assert!(plan.deployable, "{:?}", plan.issues);

    let first = f.service.deploy(&targets, A, "default", 10).unwrap();
    f.service.verify_deployment(&targets, A, "default").unwrap();
    // The chosen winner's bytes are what was staged.
    let (_, folder) = Deployments::new(&f.data)
        .verify(&targets[0].installation, "default")
        .unwrap();
    assert_eq!(
        fs::read(folder.join("shared/config.ini")).unwrap(),
        b"from hud"
    );
    // Selecting the profile for modded sessions is allowed here.
    f.edit(
        &targets,
        A,
        Edit::Select {
            profile: Some("default".into()),
        },
    )
    .unwrap();

    // Disable the hud and deploy again: a second generation.
    f.edit(
        &targets,
        A,
        Edit::SetEnabled {
            profile: "default".into(),
            mod_id: hud.id.clone(),
            enabled: false,
        },
    )
    .unwrap();
    let second = f.service.deploy(&targets, A, "default", 11).unwrap();
    assert_ne!(second.current.plan, first.current.plan);
    assert!(second.previous.is_none());

    // Versions in use cannot be removed from the library.
    let error = f.service.remove_version(&hud.digest).unwrap_err();
    assert!(error.contains("still uses"), "{error}");
    let view = f.service.view(&targets, None);
    let hud_versions = &view
        .library
        .iter()
        .find(|m| m.id == hud.id)
        .unwrap()
        .versions;
    // The disabled hud is no longer deployed, but the profile still uses it.
    assert_eq!(hud_versions[0].used_by[0].profile, "Default");

    // Deleting the profile removes its deployments; the version can go.
    f.edit(
        &targets,
        A,
        Edit::DeleteProfile {
            profile: "default".into(),
        },
    )
    .unwrap();
    f.service.remove_version(&hud.digest).unwrap();
    assert!(
        f.service
            .view(&targets, None)
            .library
            .iter()
            .all(|m| m.id != hud.id)
    );
}

#[test]
fn tampered_content_and_changed_consent_are_detected() {
    let f = fixture();
    let targets = [target(A, true)];
    let (overlay, hud) = setup_profile(&f, &targets);
    grant(&f, &targets, A, &overlay);

    // A reviewed identity that no longer matches is refused.
    let error = f
        .service
        .grant(&targets, A, &hud.digest, &"0".repeat(64), 1)
        .unwrap_err();
    assert!(error.contains("changed after you reviewed"), "{error}");

    // An update is a new version: consent does not carry over.
    let dll = x64_dll();
    let updated = f.import(
        "overlay-2",
        &[
            ("overlay.asi", &dll),
            ("shared/config.ini", b"from overlay 2"),
            ("vi-mod.json", &manifest("overlay", "2.0")),
        ],
        3,
    );
    let view = f.service.view(&targets, None);
    let item = f
        .profile(&view, "default")
        .mods
        .iter()
        .find(|m| m.id == overlay.id)
        .unwrap()
        .clone();
    assert_eq!(item.newer.as_deref(), Some(updated.digest.as_str()));
    f.edit(
        &targets,
        A,
        Edit::UpdateMod {
            profile: "default".into(),
            digest: updated.digest.clone(),
        },
    )
    .unwrap();
    let view = f.service.view(&targets, None);
    let item = f
        .profile(&view, "default")
        .mods
        .iter()
        .find(|m| m.id == overlay.id)
        .unwrap();
    assert_eq!(item.consent, Some(ConsentState::ChangedSinceConsent));
    assert!(item.newer.is_none());

    // Tampering with library content is found, blocks consent and deploys.
    let content = Library::new(&f.data).content_dir(&hud.digest).unwrap();
    fs::set_permissions(&content, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(content.join("hud.dll"), fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(content.join("hud.dll"), b"MZ tampered").unwrap();
    let problems = f.service.verify_library();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].id, hud.id);
    let request = f.service.consent_request(&targets, A, &hud.digest).unwrap();
    assert!(
        f.service
            .grant(&targets, A, &hud.digest, &request.identity, 1)
            .unwrap_err()
            .contains("modified")
    );
}

/// Consent is never reused for a version whose plugin bytes are identical
/// but whose declared authorship or data differ, and a stale identity cannot
/// be replayed.
#[test]
fn consent_is_not_reused_after_metadata_or_data_changes() {
    let f = fixture();
    let targets = [target(A, true)];
    let dll = x64_dll();
    let base = |authors: &str, data: &[u8]| -> Vec<(String, Vec<u8>)> {
        vec![
            ("overlay.asi".into(), dll.clone()),
            ("config.ini".into(), data.to_vec()),
            (
                "vi-mod.json".into(),
                format!(
                    r#"{{"schema":1,"id":"overlay","name":"Overlay","version":"1.0","authors":[{authors}]}}"#
                )
                .into_bytes(),
            ),
        ]
    };
    let import = |name: &str, files: Vec<(String, Vec<u8>)>, now| {
        let borrowed: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
            .collect();
        f.import(name, &borrowed, now)
    };
    let original = import("o1", base(r#""Alice""#, b"a=1"), 1);
    let new_author = import("o2", base(r#""Mallory""#, b"a=1"), 2);
    let new_data = import("o3", base(r#""Alice""#, b"a=2"), 3);
    // Same code bytes in all three.
    for record in [&new_author, &new_data] {
        assert_eq!(
            record.code_files().next().unwrap().sha256,
            original.code_files().next().unwrap().sha256
        );
    }
    f.edit(
        &targets,
        A,
        Edit::CreateProfile {
            profile: "default".into(),
            name: "Default".into(),
        },
    )
    .unwrap();
    f.edit(
        &targets,
        A,
        Edit::AddMod {
            profile: "default".into(),
            digest: original.digest.clone(),
        },
    )
    .unwrap();
    f.edit(
        &targets,
        A,
        Edit::SetEnabled {
            profile: "default".into(),
            mod_id: "overlay".into(),
            enabled: true,
        },
    )
    .unwrap();
    let reviewed = f
        .service
        .consent_request(&targets, A, &original.digest)
        .unwrap()
        .identity;
    f.service
        .grant(&targets, A, &original.digest, &reviewed, 5)
        .unwrap();
    f.service.deploy(&targets, A, "default", 6).unwrap();

    for changed in [&new_author, &new_data] {
        f.edit(
            &targets,
            A,
            Edit::UpdateMod {
                profile: "default".into(),
                digest: changed.digest.clone(),
            },
        )
        .unwrap();
        let request = f
            .service
            .consent_request(&targets, A, &changed.digest)
            .unwrap();
        assert_eq!(request.state, ConsentState::ChangedSinceConsent);
        assert_ne!(request.identity, reviewed);
        // The previous grant cannot be replayed for the changed version.
        assert!(
            f.service
                .grant(&targets, A, &changed.digest, &reviewed, 7)
                .is_err()
        );
        let error = f.service.deploy(&targets, A, "default", 8).unwrap_err();
        assert!(error.contains("blocking issues"), "{error}");
    }
    // Consent for one installation never applies to another.
    let both = [target(A, true), target(B, true)];
    assert_eq!(
        f.service
            .consent_request(&both, B, &original.digest)
            .unwrap()
            .state,
        ConsentState::Required
    );
}

#[test]
fn interrupted_and_disk_full_operations_leave_the_previous_state() {
    let f = fixture();
    let targets = [target(A, true)];
    let (overlay, hud) = setup_profile(&f, &targets);
    f.edit(
        &targets,
        A,
        Edit::SetEnabled {
            profile: "default".into(),
            mod_id: hud.id.clone(),
            enabled: false,
        },
    )
    .unwrap();
    grant(&f, &targets, A, &overlay);
    let first = f.service.deploy(&targets, A, "default", 1).unwrap();

    // Interrupted deployment: the journal rolls back to the first generation.
    f.edit(
        &targets,
        A,
        Edit::SetEnabled {
            profile: "default".into(),
            mod_id: hud.id.clone(),
            enabled: true,
        },
    )
    .unwrap();
    f.edit(
        &targets,
        A,
        Edit::Resolve {
            profile: "default".into(),
            path: "shared/config.ini".into(),
            winner: Some(overlay.id.clone()),
        },
    )
    .unwrap();
    grant(&f, &targets, A, &hud);
    crate::transaction::FAIL_AT.with(|point| point.set(Some("rename")));
    let interrupted = f.service.deploy(&targets, A, "default", 2);
    crate::transaction::FAIL_AT.with(|point| point.set(None));
    assert!(interrupted.is_err());
    assert_eq!(
        f.service
            .verify_deployment(&targets, A, "default")
            .unwrap()
            .current,
        first.current
    );

    // Disk full: imports and deployments are refused before anything is
    // written, and nothing is left behind.
    FREE_SPACE_OVERRIDE.with(|value| value.set(Some(1024)));
    let folder = f.folder("big", &[("big.asi", &x64_dll())]);
    let cancel = CancelToken::new();
    let preview = f
        .service
        .preview(&folder, SourceKind::Folder, &cancel)
        .unwrap();
    let import = f.service.import(
        &folder,
        SourceKind::Folder,
        &preview.digest,
        None,
        3,
        &cancel,
    );
    let deploy = f.service.deploy(&targets, A, "default", 3);
    FREE_SPACE_OVERRIDE.with(|value| value.set(None));
    assert!(import.unwrap_err().contains("Not enough disk space"));
    assert!(deploy.unwrap_err().contains("Not enough disk space"));
    assert_eq!(f.service.view(&targets, None).library.len(), 2);
    assert!(
        fs::read_dir(f.data.join("mods/staging"))
            .unwrap()
            .next()
            .is_none()
    );
    assert_eq!(
        f.service
            .verify_deployment(&targets, A, "default")
            .unwrap()
            .current,
        first.current
    );
    // A retry with space succeeds.
    let second = f.service.deploy(&targets, A, "default", 4).unwrap();
    assert_ne!(second.current.digest, first.current.digest);
}

#[test]
fn installation_changes_never_transfer_enabled_mods_or_consent() {
    let f = fixture();
    let both = [target(A, true), target(B, true)];
    let (overlay, _) = setup_profile(&f, &both);
    grant(&f, &both, A, &overlay);

    // Consent and profiles are per installation.
    let view_b = f.service.view(&both, Some(B));
    assert_eq!(view_b.installation.as_deref(), Some(B));
    assert!(view_b.profiles.as_ref().unwrap().profiles.is_empty());
    assert_eq!(
        f.service
            .consent_request(&both, B, &overlay.digest)
            .unwrap()
            .state,
        ConsentState::Required
    );

    // Switching the active installation changes nothing in either.
    let events = ModEvents {
        service: ModService::new(&f.data),
    };
    let a = InstallationId::parse(A).unwrap();
    let b = InstallationId::parse(B).unwrap();
    events.after_change(&a, &b, InstallationChange::Activate);
    events.after_change(
        &a,
        &a,
        InstallationChange::Relocate {
            executable_identical: true,
        },
    );
    let document = f.service.profiles().unwrap();
    assert!(
        document.installations[A].profiles["default"]
            .mods
            .iter()
            .all(|m| m.enabled)
    );
    assert_eq!(document.installations[A].consent.0.len(), 1);

    // A relocation to a different executable disarms the installation.
    events.after_change(
        &a,
        &a,
        InstallationChange::Relocate {
            executable_identical: false,
        },
    );
    let document = f.service.profiles().unwrap();
    assert!(
        document.installations[A].profiles["default"]
            .mods
            .iter()
            .all(|m| !m.enabled)
    );
    assert!(document.installations[A].consent.0.is_empty());
    assert_eq!(document.installations[A].profiles["default"].mods.len(), 2);

    // A removed installation keeps its profiles, detached and read-only.
    grant(&f, &both, A, &overlay);
    f.edit(
        &both,
        A,
        Edit::SetEnabled {
            profile: "default".into(),
            mod_id: overlay.id.clone(),
            enabled: true,
        },
    )
    .unwrap();
    let only_b = [target(B, true)];
    let view = f.service.view(&only_b, None);
    assert_eq!(view.detached.len(), 1);
    assert_eq!(view.detached[0].installation_id, A);
    assert_eq!(view.detached[0].enabled_mods, 1);
    assert_eq!(view.detached[0].consents, 1);
    assert!(
        f.edit(
            &only_b,
            A,
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: overlay.id.clone(),
                enabled: false,
            }
        )
        .is_err()
    );
    assert!(f.service.adopt(&both, A, B).is_err(), "A is still attached");

    // Moving them is explicit and disarms everything.
    let disabled = f.service.adopt(&only_b, A, B).unwrap();
    assert_eq!(disabled, 1);
    let document = f.service.profiles().unwrap();
    assert!(!document.installations.contains_key(A));
    let moved = &document.installations[B];
    assert!(moved.profiles["default"].mods.iter().all(|m| !m.enabled));
    assert!(moved.consent.0.is_empty());
    assert!(moved.selected.is_none());
    // Never merged into an installation that has its own profiles.
    assert!(f.service.adopt(&only_b, B, B).is_err());
}

#[test]
fn detached_profiles_are_deleted_only_on_request() {
    let f = fixture();
    let targets = [target(A, true)];
    setup_profile(&f, &targets);
    assert!(f.service.forget_detached(&targets, A).is_err());
    let none: [Target; 0] = [];
    assert_eq!(f.service.view(&none, None).detached.len(), 1);
    f.service.forget_detached(&none, A).unwrap();
    assert!(f.service.view(&none, None).detached.is_empty());
}

#[test]
fn an_unreadable_profile_document_affects_only_mod_edits() {
    let f = fixture();
    let targets = [target(A, false)];
    f.import("overlay", &[("overlay.asi", &x64_dll())], 1);
    fs::write(f.data.join(profiles::DOCUMENT), b"{ not json").unwrap();
    let view = f.service.view(&targets, None);
    assert!(view.problem.as_deref().unwrap().contains("invalid"));
    assert_eq!(view.library.len(), 1);
    assert_eq!(view.installations.len(), 1);
    assert!(view.profiles.is_none());
    assert!(
        f.edit(
            &targets,
            A,
            Edit::CreateProfile {
                profile: "x".into(),
                name: "X".into()
            }
        )
        .is_err()
    );
    // The document is never replaced.
    assert_eq!(
        fs::read(f.data.join(profiles::DOCUMENT)).unwrap(),
        b"{ not json"
    );
}

/// A supported installation with a deployed, consented profile and two
/// generations, so every mod operation has something to act on.
fn deployed_fixture() -> (Fixture, [Target; 1], ModRecord, ModRecord) {
    let f = fixture();
    let targets = [target(A, true)];
    let (overlay, hud) = setup_profile(&f, &targets);
    f.edit(
        &targets,
        A,
        Edit::Resolve {
            profile: "default".into(),
            path: "shared/config.ini".into(),
            winner: Some(hud.id.clone()),
        },
    )
    .unwrap();
    grant(&f, &targets, A, &overlay);
    grant(&f, &targets, A, &hud);
    f.service.deploy(&targets, A, "default", 10).unwrap();
    f.service.deploy(&targets, A, "default", 11).unwrap();
    (f, targets, overlay, hud)
}

/// The user removed the runtime itself, and was told that its profiles go.
#[test]
fn removing_a_runtime_deletes_its_profiles_and_keeps_mods_and_saves() {
    let (f, targets, overlay, hud) = deployed_fixture();
    let events = ModEvents {
        service: ModService::new(&f.data),
    };
    let a = InstallationId::parse(A).unwrap();
    let modded_saves = f.data.join("mod-state").join(A).join("default");
    fs::create_dir_all(&modded_saves).unwrap();
    fs::write(modded_saves.join("slot.sav"), b"modded progress").unwrap();

    // Refused before anything happens when the profiles cannot be read.
    let path = f.data.join(profiles::DOCUMENT);
    let good = fs::read(&path).unwrap();
    fs::write(&path, b"{ not json").unwrap();
    assert!(
        events
            .before_change(&a, InstallationChange::Remove)
            .is_err()
    );
    fs::write(&path, &good).unwrap();

    events
        .before_change(&a, InstallationChange::Remove)
        .unwrap();
    events.after_change(&a, &a, InstallationChange::Remove);
    assert!(!f.data.join("mods/deploy").join(A).exists());
    assert!(modded_saves.join("slot.sav").is_file());
    let view = f.service.view(&targets, Some(A));
    assert!(view.detached.is_empty());
    assert!(view.profiles.unwrap().profiles.is_empty());
    // The mods stay in the library, and their code is asked about again.
    for record in [&overlay, &hud] {
        assert_eq!(
            f.service
                .consent_request(&targets, A, &record.digest)
                .unwrap()
                .state,
            ConsentState::Required
        );
    }
}

#[test]
fn forget_is_refused_while_profiles_remain_and_reimport_starts_clean() {
    let (f, targets, overlay, _) = deployed_fixture();
    let events = ModEvents {
        service: ModService::new(&f.data),
    };
    let a = InstallationId::parse(A).unwrap();
    // Only Forget can be refused; activation leaves profiles detached.
    events
        .before_change(&a, InstallationChange::Activate)
        .unwrap();
    assert_eq!(
        events.before_change(&a, InstallationChange::Forget),
        Err(FORGET_HAS_PROFILES.to_string())
    );

    // An unreadable document may hold profiles: refused, bytes untouched.
    let path = f.data.join(profiles::DOCUMENT);
    let good = fs::read(&path).unwrap();
    fs::write(&path, b"{ not json").unwrap();
    assert!(
        events
            .before_change(&a, InstallationChange::Forget)
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), b"{ not json");
    fs::write(&path, &good).unwrap();

    // Modded saves are user data and stay, like vanilla backups.
    let modded_saves = f.data.join("mod-state").join(A).join("default");
    fs::create_dir_all(&modded_saves).unwrap();
    fs::write(modded_saves.join("slot.sav"), b"modded progress").unwrap();

    // The installation goes missing; the user deletes its profiles first.
    let none: [Target; 0] = [];
    f.service.forget_detached(&none, A).unwrap();
    events
        .before_change(&a, InstallationChange::Forget)
        .unwrap();
    // A deployment left without a profile does not outlive the record.
    let stale = f.data.join("mods/deploy").join(A).join("orphan");
    fs::create_dir_all(&stale).unwrap();
    events.after_change(&a, &a, InstallationChange::Forget);
    assert!(!f.data.join("mods/deploy").join(A).exists());
    assert_eq!(
        fs::read(modded_saves.join("slot.sav")).unwrap(),
        b"modded progress"
    );

    // Importing the same folder again derives the same id. Nothing from
    // before applies to it: no profile, no selection, consent required.
    let view = f.service.view(&targets, Some(A));
    let profiles = view.profiles.unwrap();
    assert!(profiles.profiles.is_empty());
    assert!(profiles.selected.is_none());
    assert_eq!(
        f.service
            .consent_request(&targets, A, &overlay.digest)
            .unwrap()
            .state,
        ConsentState::Required
    );
    assert_eq!(
        f.service.for_launch(&a).unwrap(),
        crate::mod_contract::ModLaunch::Vanilla
    );
}

#[test]
fn malformed_or_newer_documents_are_kept_byte_for_byte_and_operations_fail_closed() {
    let (f, targets, overlay, hud) = deployed_fixture();
    let path = f.data.join(profiles::DOCUMENT);
    let good = fs::read(&path).unwrap();
    let mut newer: serde_json::Value = serde_json::from_slice(&good).unwrap();
    newer["version"] = 99.into();
    newer["addedByNewerLauncher"] = serde_json::json!({"keep": true});
    let mut inconsistent: serde_json::Value = serde_json::from_slice(&good).unwrap();
    inconsistent["installations"][A]["selected"] = "missing-profile".into();
    let variants: [(&str, Vec<u8>); 4] = [
        ("malformed", b"{ not json".to_vec()),
        ("newer", serde_json::to_vec_pretty(&newer).unwrap()),
        ("inconsistent", serde_json::to_vec(&inconsistent).unwrap()),
        ("no version", b"{\"installations\": {}}".to_vec()),
    ];
    let installation = &targets[0].installation;
    for (name, bytes) in variants {
        fs::write(&path, &bytes).unwrap();
        let view = f.service.view(&targets, None);
        assert!(view.problem.is_some(), "{name}");
        assert!(view.profiles.is_none(), "{name}");
        assert_eq!(view.library.len(), 2, "{name}: the library stays visible");

        let refused: Vec<(&str, Result<(), String>)> = vec![
            (
                "edit",
                f.edit(
                    &targets,
                    A,
                    Edit::SetEnabled {
                        profile: "default".into(),
                        mod_id: hud.id.clone(),
                        enabled: false,
                    },
                ),
            ),
            (
                "consent request",
                f.service
                    .consent_request(&targets, A, &overlay.digest)
                    .map(drop),
            ),
            (
                "grant",
                f.service
                    .grant(&targets, A, &overlay.digest, &"e".repeat(64), 20),
            ),
            (
                "revoke",
                f.service.revoke(&targets, A, &overlay.id).map(drop),
            ),
            (
                "deploy",
                f.service.deploy(&targets, A, "default", 20).map(drop),
            ),
            ("remove version", f.service.remove_version(&overlay.digest)),
            ("adopt", f.service.adopt(&targets, B, A).map(drop)),
            ("forget detached", f.service.forget_detached(&targets, B)),
        ];
        for (operation, result) in refused {
            assert!(result.is_err(), "{name}: {operation} must fail closed");
        }
        // The library version a profile might still use is kept.
        assert!(f.service.library.record(&overlay.digest).is_ok(), "{name}");
        // Read-only checks still work and the deployment is untouched.
        f.service.verify_deployment(&targets, A, "default").unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            bytes,
            "{name}: kept byte for byte"
        );
    }

    // Once the document is readable again everything is as before.
    fs::write(&path, &good).unwrap();
    let pointer = f.service.deploy(&targets, A, "default", 30).unwrap();
    assert_eq!(pointer.current.name, "g000003");
    assert!(
        Deployments::new(&f.data)
            .pointer(installation, "default")
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_changed_executable_disarms_even_while_the_document_is_unreadable() {
    let (f, targets, _, _) = deployed_fixture();
    let path = f.data.join(profiles::DOCUMENT);
    let good = fs::read(&path).unwrap();
    let installation = targets[0].installation.clone();
    fs::write(&path, b"{ not json").unwrap();

    let events = ModEvents {
        service: ModService::new(&f.data),
    };
    events.after_change(
        &installation,
        &installation,
        InstallationChange::Relocate {
            executable_identical: false,
        },
    );
    // Nothing deployed remains, and the unreadable document is untouched.
    assert!(
        Deployments::new(&f.data)
            .pointer(&installation, "default")
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&path).unwrap(), b"{ not json");

    // Repairing the document cannot bring back mods or consent: the pending
    // disarm is applied on the first read.
    fs::write(&path, &good).unwrap();
    let document = f.service.profiles().unwrap();
    let entry = &document.installations[A];
    assert!(entry.profiles["default"].mods.iter().all(|m| !m.enabled));
    assert!(entry.consent.0.is_empty());
    assert_eq!(entry.selected, None);
    assert_eq!(entry.profiles["default"].mods.len(), 2, "contents are kept");
    assert!(
        fs::read_dir(f.data.join("mods/disarm"))
            .unwrap()
            .next()
            .is_none()
    );
    // Applied once: later reads change nothing.
    let saved = fs::read(&path).unwrap();
    f.service.profiles().unwrap();
    assert_eq!(fs::read(&path).unwrap(), saved);
}

#[test]
fn archives_import_through_the_service() {
    use crate::archive::tests::zip_bytes;
    let f = fixture();
    let dll = x64_dll();
    let zip = f.sources.path().join("Overlay Pack.zip");
    fs::write(&zip, zip_bytes(&[("Overlay Pack/overlay.asi", Some(&dll))])).unwrap();
    let cancel = CancelToken::new();
    let preview = f
        .service
        .preview(&zip, SourceKind::Archive, &cancel)
        .unwrap();
    assert!(preview.importable);
    assert_eq!(preview.source.kind, SourceKind::Archive);
    assert_eq!(preview.files.len(), 1);
    let record = f
        .service
        .import(&zip, SourceKind::Archive, &preview.digest, None, 1, &cancel)
        .unwrap();
    assert_eq!(record.id, "overlay-pack");
}

#[test]
fn views_and_edits_use_the_page_field_names() {
    let issue = Issue::MissingDependency {
        id: "a".into(),
        requires: "b".into(),
        installed_but_disabled: true,
    };
    let value = serde_json::to_value(IssueView {
        issue,
        blocking: true,
    })
    .unwrap();
    assert_eq!(value["kind"], "missingDependency");
    assert_eq!(value["installedButDisabled"], true);
    assert_eq!(value["blocking"], true);
    let edit: Edit = serde_json::from_value(serde_json::json!({
        "action": "setEnabled", "profile": "default", "modId": "overlay", "enabled": true
    }))
    .unwrap();
    assert!(matches!(edit, Edit::SetEnabled { ref mod_id, .. } if mod_id == "overlay"));
    assert!(
        serde_json::from_value::<Edit>(serde_json::json!({
            "action": "select", "profile": null, "launch": true
        }))
        .is_err()
    );
}

/// The plugin prepared for real-runtime acceptance, built with the command in
/// `qa/mod-e2e/README.md`, imports as one x64 native plugin that needs code
/// consent. This checks the library side of the acceptance run in advance.
#[test]
#[ignore = "needs x86_64-w64-mingw32-gcc"]
fn the_acceptance_plugin_imports_as_x64_code_that_needs_consent() {
    use std::process::Command;
    let work = tempfile::tempdir().unwrap();
    let out = work.path().join("vi-test-plugin.dll");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/mod-e2e/real-plugin.c");
    let status = Command::new("x86_64-w64-mingw32-gcc")
        .args([
            "-Wall",
            "-Wextra",
            "-Werror",
            "-shared",
            "-O2",
            "-s",
            "-nostdlib",
        ])
        .args(["-Wl,--entry,DllMain", "-o"])
        .arg(&out)
        .arg(&source)
        .arg("-lkernel32")
        .status()
        .expect("x86_64-w64-mingw32-gcc is installed");
    assert!(status.success());

    let f = fixture();
    let targets = [target(A, true)];
    let record = f.import(
        "acceptance",
        &[("vi-test-plugin.dll", &fs::read(&out).unwrap())],
        1,
    );
    assert_eq!(plugins(&record), ["vi-test-plugin.dll"]);
    assert_eq!(
        f.service
            .consent_request(&targets, A, &record.digest)
            .unwrap()
            .state,
        ConsentState::Required
    );
}

/// Synthetic end-to-end acceptance under Wine. A self-built harmless plugin
/// and an independent test host (`qa/mod-e2e`) stand in for a mod and the
/// runtime: the library imports, consents and deploys the plugins, the
/// shared `ModLaunch::authorize` checks the launch against a synthetic
/// verified contract (test only), and the host runs in a bubblewrap sandbox
/// laid out the way the S3 request describes. A vanilla session must load
/// nothing and never see modded state; the modded session must load the
/// plugins in byte order and keep its saves, caches and Wine prefix apart.
/// No real runtime, installation or save is involved.
#[test]
#[ignore = "needs x86_64-w64-mingw32-gcc, wine and bwrap; about a minute"]
fn synthetic_plugin_runs_only_in_the_isolated_modded_session() {
    use crate::contract::ContractSource;
    use crate::mod_contract::{ModPolicy, ModSupport, SandboxMount, WinePrefix};
    use crate::mod_contract::{StateAnchor, StateKind, StateSlot};
    use std::process::Command;

    const INSTALL: &str = "/srv/install";
    const HOME: &str = "/home/session";
    const PREFIX: &str = ".local/share/cnf/prefix";

    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    let qa = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/mod-e2e");
    let build = |out: &str, args: &[&str]| -> Vec<u8> {
        let path = work.join(out);
        let status = Command::new("x86_64-w64-mingw32-gcc")
            .args(["-O2", "-Wall", "-Wextra", "-Werror"])
            .args(args)
            .arg("-o")
            .arg(&path)
            .status()
            .expect("x86_64-w64-mingw32-gcc is installed");
        assert!(status.success(), "building {out}");
        fs::read(path).unwrap()
    };
    let plugin = |name: &str| {
        build(
            &format!("{name}.plugin"),
            &[
                "-shared",
                &format!("-DPLUGIN_NAME=\"{name}\""),
                qa.join("plugin.c").to_str().unwrap(),
            ],
        )
    };
    let host = build("host.exe", &[qa.join("host.c").to_str().unwrap()]);

    // Import, profile, consent and deploy through the service.
    let f = fixture();
    let targets = [target(A, true)];
    let first = f.import(
        "first",
        &[
            ("A-one.dll", &plugin("A-one")),
            ("a-three.asi", &plugin("a-three")),
            ("vi-mod.json", &manifest("first", "1.0")),
        ],
        1,
    );
    let second = f.import(
        "second",
        &[
            ("B-two.dll", &plugin("B-two")),
            ("vi-mod.json", &manifest("second", "1.0")),
        ],
        2,
    );
    f.edit(
        &targets,
        A,
        Edit::CreateProfile {
            profile: "default".into(),
            name: "Default".into(),
        },
    )
    .unwrap();
    for record in [&first, &second] {
        for edit in [
            Edit::AddMod {
                profile: "default".into(),
                digest: record.digest.clone(),
            },
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: record.id.clone(),
                enabled: true,
            },
        ] {
            f.edit(&targets, A, edit).unwrap();
        }
        grant(&f, &targets, A, record);
    }
    f.service.deploy(&targets, A, "default", 10).unwrap();

    // Authorize the launch the way the session builder will.
    let installation = InstallationId::parse(A).unwrap();
    let adapter = adapter();
    let contracts = [crate::mod_contract::tests::synthetic(&adapter)];
    let support = ModSupport::derive(
        ContractSource::Reviewed,
        &adapter,
        &ModPolicy::verifying(&contracts),
        &contracts,
    );
    let document = f.service.profiles().unwrap();
    let ledger = &document.installations[A].consent;
    let deployments = &f.service.deployments;
    let launch = deployments
        .launch(&installation, "default", &f.service.library, ledger)
        .unwrap()
        .authorize(
            &installation,
            &support,
            &deployments.root(),
            &deployments.state_base(),
        )
        .unwrap()
        .expect("a consented modded launch is authorized");
    assert_eq!(launch.mount, SandboxMount::CnfAppMods);
    assert_eq!(launch.state.wine_prefix, WinePrefix::Isolated);
    for binding in &launch.bindings {
        fs::create_dir_all(&binding.source).unwrap();
    }
    let bound = |kind: StateKind| {
        launch
            .bindings
            .iter()
            .find(|b| b.slot.kind == kind)
            .unwrap()
    };

    // A synthetic installation with vanilla state in place.
    let game = work.join("game");
    for slot in &launch.state.slots {
        if slot.anchor == StateAnchor::Installation {
            fs::create_dir_all(game.join(&slot.path)).unwrap();
        }
    }
    let vanilla_saves = game.join(&adapter.save_path);
    fs::write(vanilla_saves.join("vanilla.sav"), b"vanilla progress").unwrap();
    fs::write(work.join("host.exe"), &host).unwrap();
    let vanilla_home = work.join("vanilla-home");
    fs::create_dir_all(vanilla_home.join(PREFIX)).unwrap();
    let snapshot = |dir: &Path| -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let bytes = fs::read(entry.path()).unwrap_or_default();
                (entry.file_name().to_string_lossy().into_owned(), bytes)
            })
            .collect()
    };

    let mount = launch.mount.path();
    let run = |modded: bool| {
        let mut command = Command::new("bwrap");
        command
            .args(["--unshare-all", "--die-with-parent", "--new-session"])
            .args([
                "--clearenv",
                "--ro-bind",
                "/usr",
                "/usr",
                "--ro-bind",
                "/etc",
                "/etc",
            ])
            .args([
                "--symlink",
                "usr/bin",
                "/bin",
                "--symlink",
                "usr/bin",
                "/sbin",
            ])
            .args([
                "--symlink",
                "usr/lib",
                "/lib",
                "--symlink",
                "usr/lib",
                "/lib64",
            ])
            .args(["--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp"])
            .args(["--tmpfs", "/app-cnf", "--ro-bind"])
            .arg(work.join("host.exe"))
            .arg("/app-cnf/host.exe")
            .arg("--ro-bind")
            .arg(&game)
            .arg(INSTALL);
        let bind = |command: &mut Command, source: &Path, slot: &StateSlot| {
            let base = match slot.anchor {
                StateAnchor::Installation => INSTALL,
                StateAnchor::Home => HOME,
                StateAnchor::Mods => mount,
            };
            command
                .arg("--bind")
                .arg(source)
                .arg(format!("{base}/{}", slot.path));
        };
        if modded {
            command.arg("--ro-bind").arg(&launch.source).arg(mount);
            command.args(["--tmpfs", HOME]);
            for binding in &launch.bindings {
                bind(&mut command, &binding.source, &binding.slot);
            }
        } else {
            command
                .args(["--dir", mount])
                .arg("--bind")
                .arg(&vanilla_home)
                .arg(HOME);
            for slot in &launch.state.slots {
                if slot.anchor == StateAnchor::Installation {
                    bind(&mut command, &game.join(&slot.path), slot);
                }
            }
        }
        let saves = format!("Z:{INSTALL}/{}", adapter.save_path).replace('/', "\\");
        let output = command
            .args(["--remount-ro", "/app-cnf", "--chdir", "/tmp"])
            .args(["--setenv", "PATH", "/usr/bin", "--setenv", "HOME", HOME])
            .args(["--setenv", "WINEPREFIX", &format!("{HOME}/{PREFIX}")])
            .args(["--setenv", "WINEDEBUG", "-all"])
            .args(["--setenv", "WINEDLLOVERRIDES", "mscoree,mshtml="])
            // Wait for wineserver so the prefix is written before the
            // sandbox ends.
            .args([
                "sh",
                "-c",
                "wine \"$@\"; s=$?; wineserver -w; exit $s",
                "sh",
            ])
            .args(["Z:\\app-cnf\\host.exe", "Z:\\app-cnf\\mods", &saves])
            .output()
            .expect("bwrap and wine are installed");
        assert!(
            output.status.success(),
            "{} session failed: {}\n{}",
            if modded { "modded" } else { "vanilla" },
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };

    let before = snapshot(&vanilla_saves);
    run(true);
    let modded_saves = &bound(StateKind::Saves).source;
    let modded = snapshot(modded_saves);
    assert_eq!(
        String::from_utf8_lossy(&modded["session.log"]),
        "plugins 3\nA-one.dll 0\nB-two.dll 0\na-three.asi 0\n",
        "top-level plugins load in byte order of the file name"
    );
    for name in ["A-one", "B-two", "a-three"] {
        assert!(modded.contains_key(&format!("plugin-{name}.marker")));
    }
    assert_eq!(modded["host.sav"], b"session\n");
    assert_eq!(snapshot(&vanilla_saves), before, "vanilla saves untouched");
    let modded_prefix = bound(StateKind::WinePrefix).source.clone();
    assert!(modded_prefix.join("system.reg").is_file());
    assert!(
        fs::read_dir(vanilla_home.join(PREFIX))
            .unwrap()
            .next()
            .is_none(),
        "the vanilla prefix is not used"
    );
    assert!(deployments.verify(&installation, "default").is_ok());

    run(false);
    let vanilla = snapshot(&vanilla_saves);
    assert_eq!(
        String::from_utf8_lossy(&vanilla["session.log"]),
        "plugins 0\n"
    );
    assert_eq!(vanilla["vanilla.sav"], b"vanilla progress");
    assert_eq!(vanilla["host.sav"], b"session\n");
    assert!(!vanilla.keys().any(|name| name.ends_with(".marker")));
    assert_eq!(snapshot(modded_saves), modded, "modded saves untouched");
    assert!(vanilla_home.join(PREFIX).join("system.reg").is_file());
    assert!(!vanilla_home.join(PREFIX).starts_with(&launch.state_root));
    for slot in &launch.state.slots {
        if slot.anchor == StateAnchor::Installation && slot.path != adapter.save_path {
            assert!(
                fs::read_dir(game.join(&slot.path))
                    .unwrap()
                    .next()
                    .is_none(),
                "nothing was written to vanilla {}",
                slot.path
            );
        }
    }
}

#[test]
fn the_launch_contribution_is_the_active_profiles_live_deployment() {
    use crate::mod_contract::{LaunchContribution, ModLaunch};
    let installation = InstallationId::parse(A).unwrap();
    // Without profiles there is nothing to contribute.
    assert_eq!(
        fixture().service.for_launch(&installation).unwrap(),
        ModLaunch::Vanilla
    );
    // Without a selection the Default profile is used.
    let (f, targets, ..) = deployed_fixture();
    match f.service.for_launch(&installation).unwrap() {
        ModLaunch::Modded {
            profile, consented, ..
        } => assert!(profile == "default" && consented),
        other => panic!("expected a modded launch, got {other:?}"),
    }
    // Undeployed: an error, never a silent vanilla session.
    Deployments::new(&f.data)
        .undeploy(&targets[0].installation, "default")
        .unwrap();
    assert!(f.service.for_launch(&installation).is_err());
    // An unreadable document is an error, never vanilla.
    fs::write(f.data.join(profiles::DOCUMENT), b"{ not json").unwrap();
    assert!(f.service.for_launch(&installation).is_err());
}

impl Fixture {
    /// Previews and installs a package as the Mods page does.
    fn install(
        &self,
        targets: &[Target],
        installation: Option<&str>,
        name: &str,
        files: &[(&str, &[u8])],
        allow_code: bool,
    ) -> Result<Installed, String> {
        let folder = self.folder(name, files);
        let cancel = CancelToken::new();
        let preview = self
            .service
            .preview(&folder, SourceKind::Folder, &cancel)
            .unwrap();
        self.service.install(
            targets,
            &InstallRequest {
                path: folder,
                kind: SourceKind::Folder,
                digest: preview.digest,
                id: preview.proposed_id.or_else(|| Some(name.into())),
                installation: installation.map(str::to_owned),
                allow_code,
            },
            7,
            &cancel,
        )
    }
}

#[test]
fn installing_enables_a_reviewed_mod_in_a_new_default_profile() {
    let f = fixture();
    let targets = [target(A, true)];
    let dll = x64_dll();

    // Without an installation the package is only imported.
    let only = f
        .install(&targets, None, "loose", &[("loose.asi", &dll)], true)
        .unwrap();
    assert!(only.profile.is_none() && !only.enabled);
    assert!(!f.data.join(profiles::DOCUMENT).exists());

    let overlay = f
        .install(
            &targets,
            Some(A),
            "overlay",
            &[("overlay.asi", &dll), ("shared/config.ini", b"a")],
            true,
        )
        .unwrap();
    assert!(overlay.enabled, "{:?}", overlay.issues);
    assert_eq!(overlay.profile.as_deref(), Some("Default"));
    let document = f.service.profiles().unwrap();
    let entry = &document.installations[A];
    assert_eq!(entry.active(), Some("default"));
    assert_eq!(
        entry.consent.0.len(),
        1,
        "the code was allowed in the preview"
    );

    // Code that was not allowed stays disabled and says why.
    let unallowed = f
        .install(&targets, Some(A), "hud", &[("hud.dll", &dll)], false)
        .unwrap();
    assert!(!unallowed.enabled);
    assert!(matches!(
        unallowed.issues[..],
        [IssueView {
            issue: Issue::ConsentRequired { .. },
            ..
        }]
    ));
    // So does a mod that would collide with an enabled one.
    let clash = f
        .install(
            &targets,
            Some(A),
            "textures",
            &[("textures.asi", &dll), ("shared/config.ini", b"b")],
            true,
        )
        .unwrap();
    assert!(!clash.enabled);
    assert!(matches!(
        clash.issues[..],
        [IssueView {
            issue: Issue::FileCollision { .. },
            ..
        }]
    ));
    let document = f.service.profiles().unwrap();
    let mods = &document.installations[A].profiles["default"].mods;
    assert_eq!(
        mods.iter()
            .map(|item| (item.id.as_str(), item.enabled))
            .collect::<Vec<_>>(),
        [("overlay", true), ("hud", false), ("textures", false)]
    );
}

#[test]
fn prepare_deploys_only_when_the_active_profile_changed() {
    let f = fixture();
    let targets = [target(A, true)];
    let installation = &targets[0].installation;
    let contract = targets[0].availability.contract().unwrap().clone();
    let prepare = |now| {
        let cancel = CancelToken::new();
        f.service.prepare(installation, &contract, now, &cancel)
    };
    let behind = || f.service.behind(installation, &contract);
    let live = || {
        Deployments::new(&f.data)
            .verify(installation, "default")
            .unwrap()
            .0
            .current
    };
    assert_eq!(prepare(1).unwrap_err(), NO_MODS_ENABLED);
    assert!(!behind());

    f.install(
        &targets,
        Some(A),
        "overlay",
        &[("overlay.asi", &x64_dll())],
        true,
    )
    .unwrap();
    assert!(behind());
    prepare(2).unwrap();
    assert!(!behind());
    let first = live();
    assert_eq!(first.name, "g000001");
    prepare(3).unwrap();
    assert_eq!(live(), first, "an unchanged profile is not deployed again");

    f.install(
        &targets,
        Some(A),
        "textures",
        &[("textures.asi", &x64_dll())],
        true,
    )
    .unwrap();
    // Work that was stopped leaves what was there.
    let cancel = CancelToken::new();
    cancel.cancel();
    let stopped = f.service.prepare(installation, &contract, 4, &cancel);
    assert!(stopped.unwrap_err().contains(crate::cancel::CANCELLED));
    assert_eq!(live(), first);
    assert!(behind());
    prepare(4).unwrap();
    assert_eq!(live().name, "g000002");

    // A blocking issue stops the modded Play instead of starting without it.
    f.service.revoke(&targets, A, "overlay").unwrap();
    let error = prepare(5).unwrap_err();
    assert!(
        error.contains("1 problem on the Mods page needs attention"),
        "{error}"
    );
    assert_eq!(live().name, "g000002");

    for id in ["overlay", "textures"] {
        f.edit(
            &targets,
            A,
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: id.into(),
                enabled: false,
            },
        )
        .unwrap();
    }
    assert_eq!(prepare(6).unwrap_err(), NO_MODS_ENABLED);
    assert!(!behind());

    // The copy prepared earlier does not keep a mod in the library.
    let digest = f.service.profiles().unwrap().installations[A].profiles["default"].mods[0]
        .digest
        .clone();
    assert!(f.service.remove_version(&digest).is_err());
    let remove = Edit::RemoveMod {
        profile: "default".into(),
        mod_id: "overlay".into(),
    };
    f.edit(&targets, A, remove).unwrap();
    f.service.remove_version(&digest).unwrap();
    let copy = Deployments::new(&f.data).pointer(installation, "default");
    assert!(copy.unwrap().is_none());
}
