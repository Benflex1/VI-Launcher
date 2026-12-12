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
fn a_supported_profile_deploys_verifies_and_rolls_back() {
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
    assert_eq!(second.previous.as_ref(), Some(&first.current));
    let back = f.service.rollback(&targets, A, "default").unwrap();
    assert_eq!(back.current, first.current);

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
    assert!(hud_versions[0].deployed);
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
    events.after_change(&a, &a, InstallationChange::Remove);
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
