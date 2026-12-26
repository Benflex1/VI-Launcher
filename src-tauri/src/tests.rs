use super::*;
use adapters::Preset;
use commands::diagnostics::{diagnostic_context, top_folder, wrapper_references};
use engine::session_notification;

pub(crate) fn test_engine(home: &Path, data: PathBuf, mock: bool) -> Result<Engine> {
    Engine::new(
        home.to_owned(),
        AppPaths::from_roots(home.join("config"), data),
        mock,
    )
}

#[test]
fn diagnostic_context_carries_host_facts_without_paths() {
    let root = tempfile::tempdir().unwrap();
    let state = test_engine(root.path(), root.path().join("data"), true).unwrap();
    let context = diagnostic_context(&state);
    assert_eq!(
        context["launcher"]["version"],
        serde_json::json!(launcher_update::INSTALLED)
    );
    assert!(context["host"]["arch"].is_string());
    assert!(context["host"]["kernel"].is_string());
    assert!(
        context["capabilities"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        !context.to_string().contains(root.path().to_str().unwrap()),
        "the context leaked a path"
    );
}

#[test]
fn wrapper_references_find_folders_below_configured_roots() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("launch.sh");
    fs::write(
            &script,
            "SDK=\"$HOME/Games/victory-amd/fidelityfx\"\nGAME=${HOME}/Games/GTA6-Build\ncd ~/Games/victory-bench && x\n# $HOME/Games/../etc\n# $HOME/Library/ignored\n",
        )
        .unwrap();
    let home = Path::new("/home/player");
    let roots = [home.join("Games")];
    let found: Vec<_> = wrapper_references(&script, home, &roots)
        .into_iter()
        .collect();
    assert_eq!(found, ["GTA6-Build", "victory-amd", "victory-bench"]);
    // Installations outside HOME are labelled through their absolute path.
    let outside = [PathBuf::from("/opt/games"), PathBuf::from("/mnt/data/")];
    let absolute = dir.path().join("outside.sh");
    fs::write(
            &absolute,
            "cd /opt/games/victory-amd && x\nY=\"/mnt/data/cnf-eval/runtime\"\n# /opt/gamesX/ignored/y\nZ=/opt/other/nope/a\n",
        )
        .unwrap();
    let found: Vec<_> = wrapper_references(&absolute, home, &outside)
        .into_iter()
        .collect();
    assert_eq!(found, ["cnf-eval", "victory-amd"]);
    // Without a matching configured root, no wrapper reference is claimed.
    assert!(
        wrapper_references(&script, home, &[home.join("Elsewhere")])
            .into_iter()
            .next()
            .is_none()
    );
    assert_eq!(top_folder("cnf-eval/runtime/x.sh"), Some("cnf-eval"));
    assert_eq!(top_folder("/etc/passwd"), None);
}

pub(crate) fn summary(id: &str, kind: LaunchKind, outcome: &str) -> Summary {
    Summary {
        id: id.into(),
        runtime: "CNF".into(),
        runtime_id: "cnf".into(),
        revision: "r".into(),
        graphics_mode: "m".into(),
        kind,
        started: 1,
        seconds: 60,
        outcome: outcome.into(),
        exit_code: Some(3),
        explanation: None,
        metrics: Default::default(),
        synthetic: true,
        progress: None,
        network: None,
        pre_session_backup: false,
        recovered: false,
        has_trace: false,
        has_log: false,
        performance_profile: false,
        mods: None,
        extra: Default::default(),
    }
}

#[test]
fn notifications_cover_failures_and_finished_tasks_only() {
    let failed = session_notification(&summary("a", LaunchKind::Play, "Failed")).unwrap();
    assert!(failed.0.contains("ended unexpectedly") && failed.1 == "Exit code 3");
    assert!(session_notification(&summary("a", LaunchKind::PrepareShaders, "Completed")).is_some());
    assert!(session_notification(&summary("a", LaunchKind::Play, "Completed")).is_none());
    assert!(session_notification(&summary("a", LaunchKind::Play, "Stopped")).is_none());
}

/// Regression for the lifecycle gate: an ordinary imported runtime still
/// launches through its accepted wrapper, and a planted ready marker in
/// its folder neither blocks nor redirects that launch.
#[test]
fn an_accepted_imported_runtime_still_launches_through_its_wrapper() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("external runtime");
    write_import_fixture(&external, "imported-runtime", "Imported");
    let ran = home.join("wrapper-ran");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\nprintf '%s' \"$VI_INSTALLATION_ROOT\" > '{}'\nexit 0\n",
            ran.to_str().unwrap()
        ),
    )
    .unwrap();
    fs::write(external.join("install-ready.json"), b"{\"version\":1}").unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    // Unaccepted bytes are refused before anything runs.
    state.select(id.clone()).unwrap();
    let refused = state.launch(LaunchKind::Play).unwrap_err();
    assert!(!refused.is_empty());
    assert!(!ran.exists());

    let (runtime, digest, wrapper) = {
        let adapter = state.adapter(&id).unwrap();
        (
            adapter.clone(),
            adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
            adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
        )
    };
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    // Game files live under the runtime's own layout in this fixture.
    state.game_directory = state.adapter(&id).unwrap().root.clone();
    state
        .launch(LaunchKind::Play)
        .expect("imported runtime launches");
    let deadline = Instant::now() + Duration::from_secs(20);
    while state.active.is_some() && Instant::now() < deadline {
        state.tick();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(state.active.is_none(), "the session did not finish");
    // The wrapper is told which installation was verified.
    assert_eq!(
        fs::read_to_string(&ran).unwrap(),
        runtime.root.to_str().unwrap()
    );
    assert!(state.status.history[0].kind == LaunchKind::Play);

    // Acceptance covers those exact bytes only.
    fs::remove_file(&ran).unwrap();
    fs::write(external.join("game.exe"), b"MZ replaced").unwrap();
    assert!(state.launch(LaunchKind::Play).is_err());
    assert!(state.active.is_none() && !ran.exists());
}

/// A runtime the user trusted may declare that it loads mods itself. Its
/// modded Play runs its own accepted wrapper with the modded-session
/// protocol and launcher-owned saves, prefix and settings folders; the
/// vanilla saves are not part of it.
#[test]
fn a_trusted_runtime_that_declares_mods_runs_its_own_wrapper_with_modded_state() {
    use mod_contract::*;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("declaring runtime");
    write_import_fixture(&external, "declaring-runtime", "Declaring");
    let descriptor = external.join("vi-runtime.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&descriptor).unwrap()).unwrap();
    manifest["mods"] =
        serde_json::json!({ "formats": ["dll", "asi"], "asiHosts": ["vicehook.dll"] });
    fs::write(&descriptor, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let env_log = home.join("env");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | sort > '{}'\n",
            env_log.display()
        ),
    )
    .unwrap();
    fs::create_dir_all(external.join("saves")).unwrap();
    fs::write(external.join("saves/vanilla.sav"), b"vanilla progress").unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();

    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    let runtime = state.adapter(&id).unwrap().clone();
    let support = state.mod_support(&runtime);
    let contract = support.contract().expect("declared mod support").clone();
    assert_eq!(contract.mechanism, ModMechanism::RuntimeDeclared);
    assert_eq!(contract.asi_hosts, ["vicehook.dll"]);
    let digest = adapters::hash_file(&runtime.path(&runtime.binary)).unwrap();
    let wrapper = adapters::hash_file(&runtime.path(&runtime.wrapper)).ok();
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    state.game_directory = runtime.root.clone();
    let installation = runtime.installation_id();
    let deployment = data
        .join("mods/deploy")
        .join(installation.as_str())
        .join("default/g000001");
    fs::create_dir_all(&deployment).unwrap();
    fs::write(deployment.join("overlay.asi"), b"MZ plugin").unwrap();
    state.contribution = Some(FixedContribution(ModLaunch::Modded {
        installation: installation.clone(),
        profile: "default".into(),
        deployment: deployment.clone(),
        digest: storage::tree_digest(&deployment).unwrap(),
        consented: true,
    }));

    state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .expect("modded session starts");
    wait_for_session(&mut state);
    let state_root = data
        .join("mod-state")
        .join(installation.as_str())
        .join("default");
    let folder = |name: &str| state_root.join(name);
    let expected = [
        format!("VI_INSTALLATION_ROOT={}", runtime.root.display()),
        format!("VI_MOD_DEPLOYMENT={}", deployment.display()),
        "VI_MOD_STATE_0_ANCHOR=installation".into(),
        "VI_MOD_STATE_0_KIND=saves".into(),
        "VI_MOD_STATE_0_PATH=saves".into(),
        format!("VI_MOD_STATE_0_SOURCE={}", folder("00-saves").display()),
        "VI_MOD_STATE_1_ANCHOR=installation".into(),
        "VI_MOD_STATE_1_KIND=wine-prefix".into(),
        "VI_MOD_STATE_1_PATH=prefix".into(),
        format!(
            "VI_MOD_STATE_1_SOURCE={}",
            folder("01-wine-prefix").display()
        ),
        "VI_MOD_STATE_2_ANCHOR=installation".into(),
        "VI_MOD_STATE_2_KIND=config".into(),
        "VI_MOD_STATE_2_PATH=config".into(),
        format!("VI_MOD_STATE_2_SOURCE={}", folder("02-config").display()),
        "VI_MOD_STATE_COUNT=3".into(),
        "VI_MOD_WINE_PREFIX=isolated".into(),
        "VI_SESSION=modded".into(),
    ];
    assert_eq!(
        fs::read_to_string(&env_log)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("VI_"))
            .collect::<Vec<_>>(),
        expected
    );
    for name in ["00-saves", "01-wine-prefix", "02-config"] {
        assert!(folder(name).is_dir(), "{name}");
    }
    let profiles: Vec<String> = storage::backups(&data)
        .into_iter()
        .map(|backup| backup.profile)
        .collect();
    assert!(profiles.contains(&"declaring-runtime-modded-default".to_string()));
    assert!(!profiles.contains(&"declaring-runtime".to_string()));
    assert_eq!(
        fs::read(external.join("saves/vanilla.sav")).unwrap(),
        b"vanilla progress"
    );

    // Vanilla Play gets no modded environment.
    fs::remove_file(&env_log).unwrap();
    state.launch(LaunchKind::Play).expect("vanilla launches");
    wait_for_session(&mut state);
    assert!(
        !fs::read_to_string(&env_log)
            .unwrap()
            .contains("VI_SESSION=modded")
    );

    // Modded Play follows the runtime's own trust: a changed executable is
    // refused until the user trusts it again.
    fs::remove_file(&env_log).unwrap();
    fs::write(external.join("game.exe"), b"MZ replaced").unwrap();
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .is_err()
    );
    assert!(!env_log.exists());
}

/// A native Linux runtime (PengVIn) end to end through mod management:
/// `.so` packages are deployed one folder per mod with an empty `.pengvin/`
/// to bind writable state on, and the modded session gets saves, settings
/// and loader-state folders but no Wine prefix.
#[test]
fn a_native_runtime_gets_its_packages_and_loader_state_without_a_wine_prefix() {
    use mods::library::SourceKind;
    use mods::service::{InstallRequest, ModService};
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("native runtime");
    write_import_fixture(&external, "native-runtime", "Native");
    let descriptor = external.join("vi-runtime.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&descriptor).unwrap()).unwrap();
    manifest["platform"] = "native-linux".into();
    manifest["binary"] = "bin/game".into();
    manifest["savePath"] = "state/saves".into();
    manifest["mods"] = serde_json::json!({ "formats": ["so"], "stateDir": ".pengvin" });
    fs::write(&descriptor, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    fs::create_dir_all(external.join("bin")).unwrap();
    fs::write(external.join("bin/game"), mods::domain::tests::x64_so()).unwrap();
    let env_log = home.join("env");
    let listing = home.join("listing");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | sort > '{}'\n\
             if [[ -n \"${{VI_MOD_DEPLOYMENT:-}}\" ]]; then (cd \"$VI_MOD_DEPLOYMENT\" && find . | sort) > '{}'; fi\n",
            env_log.display(),
            listing.display()
        ),
    )
    .unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();

    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    let runtime = state.adapter(&id).unwrap().clone();
    assert_eq!(runtime.platform, adapters::Platform::NativeLinux);
    let digest = adapters::hash_file(&runtime.path(&runtime.binary)).unwrap();
    let wrapper = adapters::hash_file(&runtime.path(&runtime.wrapper)).ok();
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    state.game_directory = runtime.root.clone();
    let installation = runtime.installation_id();

    // Two PengVIn packages, installed as the Mods page does, code allowed.
    let service = ModService::new(&data);
    let targets = mods::commands::targets(&state);
    let cancel = cancel::CancelToken::new();
    for (name, library) in [
        ("villain-wear", "libvillain_wear.so"),
        ("cnf-testmod", "libtest.so"),
    ] {
        let folder = home.join("sources").join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("mod.toml"),
            format!("library = \"{library}\"\n"),
        )
        .unwrap();
        fs::write(folder.join(library), mods::domain::tests::x64_so()).unwrap();
        let preview = service
            .preview(&folder, SourceKind::Folder, &cancel)
            .unwrap();
        let installed = service
            .install(
                &targets,
                &InstallRequest {
                    path: folder,
                    kind: SourceKind::Folder,
                    digest: preview.digest,
                    id: None,
                    installation: Some(installation.as_str().to_owned()),
                    allow_code: true,
                },
                1,
                &cancel,
            )
            .unwrap();
        assert!(installed.enabled, "{name}: {:?}", installed.issues);
    }

    state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .expect("modded session starts");
    wait_for_session(&mut state);
    assert_eq!(
        fs::read_to_string(&listing)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            ".",
            "./.pengvin",
            "./cnf-testmod",
            "./cnf-testmod/libtest.so",
            "./cnf-testmod/mod.toml",
            "./villain-wear",
            "./villain-wear/libvillain_wear.so",
            "./villain-wear/mod.toml",
        ]
    );
    let env = fs::read_to_string(&env_log).unwrap();
    let state_root = data
        .join("mod-state")
        .join(installation.as_str())
        .join("default");
    for line in [
        "VI_MOD_STATE_0_KIND=saves".to_owned(),
        "VI_MOD_STATE_0_PATH=state/saves".into(),
        "VI_MOD_STATE_1_KIND=config".into(),
        "VI_MOD_STATE_2_ANCHOR=mods".into(),
        "VI_MOD_STATE_2_KIND=mod-data".into(),
        "VI_MOD_STATE_2_PATH=.pengvin".into(),
        format!(
            "VI_MOD_STATE_2_SOURCE={}",
            state_root.join("02-mod-data").display()
        ),
        "VI_MOD_STATE_COUNT=3".into(),
        "VI_MOD_WINE_PREFIX=not-used".into(),
        "VI_SESSION=modded".into(),
    ] {
        assert!(env.lines().any(|l| l == line), "missing {line}");
    }
    assert!(!env.contains("wine-prefix"));
    for name in ["00-saves", "01-config", "02-mod-data"] {
        assert!(state_root.join(name).is_dir(), "{name}");
    }
}

/// A test stand-in for mod management's deployments.
#[derive(Clone)]
pub(super) struct FixedContribution(pub mod_contract::ModLaunch);

impl mod_contract::LaunchContribution for FixedContribution {
    fn for_launch(
        &self,
        _installation: &contract::InstallationId,
    ) -> Result<mod_contract::ModLaunch> {
        Ok(self.0.clone())
    }
}

/// A crash after mods were added and updated: Play names both, and one click
/// brings back what worked, without touching the other mods.
#[test]
fn a_failed_modded_session_names_what_changed_and_takes_it_back() {
    use mods::library::SourceKind;
    use mods::service::{InstallRequest, ModService};
    use mods::suspects::Undo;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("declaring runtime");
    write_import_fixture(&external, "declaring-runtime", "Declaring");
    let descriptor = external.join("vi-runtime.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&descriptor).unwrap()).unwrap();
    manifest["mods"] = serde_json::json!({ "formats": ["dll", "asi"] });
    fs::write(&descriptor, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let crash = home.join("crash");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\n[ ! -e '{}' ]\n",
            crash.display()
        ),
    )
    .unwrap();
    fs::create_dir_all(external.join("saves")).unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();
    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    let runtime = state.adapter(&id).unwrap().clone();
    let digest = adapters::hash_file(&runtime.path(&runtime.binary)).unwrap();
    let wrapper = adapters::hash_file(&runtime.path(&runtime.wrapper)).ok();
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    state.game_directory = runtime.root.clone();
    let installation = runtime.installation_id();
    let inst = installation.as_str();

    let service = ModService::new(&data);
    let targets = mods::commands::targets(&state);
    let cancel = cancel::CancelToken::new();
    let install = |name: &str, bytes: &[u8]| {
        let path = home.join("source").join(name);
        fs::create_dir_all(&path).unwrap();
        let mut dll = mods::domain::tests::x64_dll();
        dll.extend_from_slice(bytes);
        fs::write(path.join(format!("{name}.dll")), dll).unwrap();
        let kind = SourceKind::Folder;
        let digest = service.preview(&path, kind, &cancel).unwrap().digest;
        let request = InstallRequest {
            path,
            kind,
            digest,
            id: Some(name.into()),
            installation: Some(inst.into()),
            allow_code: true,
        };
        let done = service.install(&targets, &request, 1, &cancel).unwrap();
        assert!(done.enabled, "{:?}", done.issues);
    };
    let play = |state: &mut Engine| {
        state
            .play(LaunchKind::Play, SessionKind::Modded, Start::alone())
            .unwrap();
        wait_for_session(state);
        match state.play_state(None) {
            PlayState::Failed { mods, .. } => mods,
            PlayState::Ready => None,
            other => panic!("{other:?}"),
        }
    };
    let enabled = || {
        let document = service.profiles().unwrap();
        let mods = &document.installations[inst].profiles["default"].mods;
        mods.iter()
            .filter(|item| item.enabled)
            .map(|item| (item.id.clone(), item.digest.clone()))
            .collect::<Vec<_>>()
    };

    install("kept", b"1");
    install("moved", b"1");
    fs::write(&crash, b"").unwrap();
    let first = play(&mut state).expect("the session had mods");
    assert!(!first.compared && first.changed.is_empty() && first.undo.is_none());
    assert!(state.take_mods_back().is_err());

    fs::remove_file(&crash).unwrap();
    assert_eq!(play(&mut state), None);
    state.status.history[0].seconds = 300;
    let good = enabled();
    assert_eq!(state.status.history[0].mods.as_ref().unwrap().mods.len(), 2);

    // The same mods as before: nothing to take back.
    fs::write(&crash, b"").unwrap();
    let same = play(&mut state).unwrap();
    assert!(same.compared && same.changed.is_empty() && same.undo.is_none());

    install("moved", b"2");
    install("new", b"1");
    let suspects = play(&mut state).unwrap();
    let names: Vec<_> = suspects
        .changed
        .iter()
        .map(|item| (item.name.as_str(), item.updated))
        .collect();
    assert_eq!(names, [("moved", true), ("new", false)]);
    // A mod from a file on disk has no version to go back to; one from the
    // list does.
    assert_eq!(suspects.undo, Some(Undo::TurnOff));
    let mut document = service.profiles().unwrap();
    let profile = document.installations.get_mut(inst).unwrap();
    let mods = &mut profile.profiles.get_mut("default").unwrap().mods;
    let moved = mods.iter_mut().find(|item| item.id == "moved").unwrap();
    moved.previous = good
        .iter()
        .find(|(id, _)| id == "moved")
        .map(|(_, digest)| digest.clone());
    document.save(&data.join(mods::profiles::DOCUMENT)).unwrap();
    assert_eq!(play(&mut state).unwrap().undo, Some(Undo::Both));
    assert_ne!(enabled(), good);
    state.take_mods_back().unwrap();
    assert_eq!(enabled(), good);
    // Pressed again before Play: there is nothing left to do.
    state.take_mods_back().unwrap();
    assert_eq!(enabled(), good);
    fs::remove_file(&crash).unwrap();
    assert_eq!(play(&mut state), None);
    assert!(state.take_mods_back().is_err());

    // Sessions without mods have none to name.
    fs::write(&crash, b"").unwrap();
    state
        .play(LaunchKind::Play, SessionKind::Vanilla, Start::alone())
        .unwrap();
    wait_for_session(&mut state);
    assert!(matches!(
        state.play_state(None),
        PlayState::Failed { mods: None, .. }
    ));
}

/// A session record as a launcher that closed during the session left it.
fn leave_record(data: &Path, leader: u32, leader_start: u64, id: &str) {
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap()
        .trim()
        .to_owned();
    let record = session::SessionRecord {
        version: session::RECORD_VERSION,
        boot_id,
        leader,
        leader_start,
        scope: None,
        stop_grace_ms: 2_000,
        summary: summary(id, LaunchKind::Play, "Running"),
        saves: None,
    };
    storage::write_json(&data.join(session::ACTIVE_SESSION), &record).unwrap();
}

fn start_time(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    stat.rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .parse()
        .unwrap()
}

/// X08: a launcher that closes during a session finds it again on start,
/// shows it running so Play cannot start a second one, and can stop it.
#[test]
fn a_restarted_launcher_takes_over_the_running_session() {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    drop(test_engine(root.path(), data.clone(), true).unwrap());
    // A process in its own group stands in for the game the record names.
    let mut game = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    leave_record(&data, game.id(), start_time(game.id()), "left-running");

    let mut state = test_engine(root.path(), data.clone(), true).unwrap();
    let active = state.status.active.clone().expect("the session is found");
    assert_eq!(active.id, "left-running");
    assert!(active.recovered);
    assert_eq!(active.outcome, "Running");
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Vanilla)
            .is_err(),
        "a second session cannot start"
    );
    state.active.as_mut().unwrap().stop().unwrap();
    wait_for_session(&mut state);
    let last = &state.status.history[0];
    assert_eq!(
        (last.id.as_str(), last.outcome.as_str()),
        ("left-running", "Stopped")
    );
    assert!(last.recovered);
    assert!(
        !data.join(session::ACTIVE_SESSION).exists(),
        "the record goes with the session"
    );
    assert!(
        game.wait().unwrap().signal().is_some(),
        "the game was signalled"
    );
}

/// A recorded session that ended while no launcher ran goes into the
/// history as ended, with no session to take over.
#[test]
fn a_session_that_ended_while_the_launcher_was_closed_is_remembered() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    drop(test_engine(root.path(), data.clone(), true).unwrap());
    let mut game = std::process::Command::new("true").spawn().unwrap();
    let (pid, start) = (game.id(), start_time(game.id()));
    game.wait().unwrap();
    leave_record(&data, pid, start, "ended-meanwhile");

    let state = test_engine(root.path(), data.clone(), true).unwrap();
    assert!(state.status.active.is_none());
    let last = &state.status.history[0];
    assert_eq!(
        (last.id.as_str(), last.outcome.as_str()),
        ("ended-meanwhile", "Ended")
    );
    assert!(
        last.explanation
            .as_deref()
            .is_some_and(|text| text.contains("closed during this session"))
    );
    assert!(!data.join(session::ACTIVE_SESSION).exists());
}

/// D08: a backup after the session is made only when the user chose it, holds
/// what the session saved, and the next Play waits for it.
#[test]
fn saves_are_backed_up_after_a_session_when_chosen() {
    let root = tempfile::tempdir().unwrap();
    let mut state = test_engine(root.path(), root.path().join("data"), true).unwrap();
    let selected = state.prefs.selected.clone();
    let saves = state
        .save_dir(&state.adapter(&selected).unwrap().profile.clone())
        .unwrap();
    let play = |state: &mut Engine, saved: &str| {
        state
            .launch_session(LaunchKind::Play, SessionKind::Vanilla)
            .unwrap();
        storage::age_backups(&state.data);
        fs::write(saves.join("slot"), saved).unwrap();
        let _ = state.active.as_mut().unwrap().stop();
        wait_for_session(state);
    };
    // The reasons of the backups, newest first.
    let reasons = |state: &Engine| -> Vec<String> {
        state.after.wait();
        let backups = storage::backups(&state.data).into_iter();
        backups.map(|backup| backup.reason).collect()
    };
    let (before, after) = (storage::BEFORE_SESSION, storage::AFTER_SESSION);
    play(&mut state, "first");
    assert_eq!(reasons(&state), [before]);

    state.prefs.backup_after = Some(true);
    storage::age_backups(&state.data);
    play(&mut state, "second");
    assert_eq!(reasons(&state).len(), 3);
    storage::age_backups(&state.data);
    play(&mut state, "third");
    // What was backed up after a session is not backed up again before the
    // next one.
    let made = reasons(&state);
    assert_eq!((made.len(), made[0].as_str()), (4, after));

    // The next start waits for the backup instead of finding the launcher busy.
    play(&mut state, "fourth");
    play(&mut state, "fifth");
    state.after.wait();
    assert!(!state.operation.load(Ordering::Acquire));

    // A failure is told, and does not keep anyone from playing.
    fs::remove_dir_all(&saves).unwrap();
    std::os::unix::fs::symlink(root.path(), &saves).unwrap();
    state.back_up_after(session::Saves {
        profile: "mock".into(),
        root: saves.parent().unwrap().to_owned(),
        relative: saves.file_name().unwrap().into(),
    });
    state.after.wait();
    state.tick();
    let notice = state.status.notice.clone().unwrap_or_default();
    assert!(
        notice.starts_with("Your saves were not backed up"),
        "{notice}"
    );
}

/// D09: a launcher that a shortcut started ends with the game, but stays when
/// there is something to say.
#[test]
fn a_launcher_started_by_a_shortcut_leaves_after_a_session_that_went_well() {
    let after = |kind, outcome| Leave::AfterSession.after(kind, outcome);
    assert_eq!(after(LaunchKind::Play, "Completed"), Leave::Now);
    assert_eq!(after(LaunchKind::Play, "Stopped"), Leave::No);
    assert_eq!(after(LaunchKind::Play, "Failed"), Leave::No);
    let shaders = after(LaunchKind::PrepareShaders, "Completed");
    assert_eq!(shaders, Leave::AfterSession);
    assert_eq!(Leave::No.after(LaunchKind::Play, "Completed"), Leave::No);

    let root = tempfile::tempdir().unwrap();
    let mut state = test_engine(root.path(), root.path().join("data"), true).unwrap();
    state.leave = Leave::AfterSession;
    state
        .launch_session(LaunchKind::Play, SessionKind::Vanilla)
        .unwrap();
    let _ = state.active.as_mut().unwrap().stop();
    wait_for_session(&mut state);
    assert_eq!(state.leave, Leave::No);
    state.leave = Leave::Now;
    // The backup after the session comes first.
    let lease = state.exclusive().unwrap();
    assert!(!state.leaves());
    drop(lease);
    assert!(state.leaves());
    assert!(!state.leaves(), "only once");
}

/// Play records the session it starts and removes the record when it ends.
#[test]
fn play_records_its_session_until_it_ends() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let mut state = test_engine(root.path(), data.clone(), true).unwrap();
    state
        .launch_session(LaunchKind::Play, SessionKind::Vanilla)
        .unwrap();
    if let Some(active) = state.active.as_mut() {
        let _ = active.stop();
    }
    wait_for_session(&mut state);
    assert!(!data.join(session::ACTIVE_SESSION).exists());
}

fn wait_for_session(state: &mut Engine) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while state.active.is_some() && Instant::now() < deadline {
        state.tick();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(state.active.is_none(), "the session did not finish");
}

#[test]
fn a_modded_session_runs_only_the_reviewed_modded_wrapper_with_its_own_state() {
    use mod_contract::*;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("external runtime");
    write_import_fixture(&external, "imported-runtime", "Imported");
    let vanilla_ran = home.join("vanilla-ran");
    let modded_env = home.join("modded-env");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nprintf ok > '{}'\n",
            vanilla_ran.display()
        ),
    )
    .unwrap();
    let modded_wrapper = format!(
        "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | sort > '{}'\n",
        modded_env.display()
    );
    fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();
    fs::create_dir_all(external.join("saves")).unwrap();
    fs::write(external.join("saves/vanilla.sav"), b"vanilla progress").unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();

    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    let (runtime, digest, wrapper) = {
        let adapter = state.adapter(&id).unwrap();
        (
            adapter.clone(),
            adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
            adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
        )
    };
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    state.game_directory = runtime.root.clone();
    let installation = runtime.installation_id();

    // Every current runtime is refused before mod management is asked.
    let deployment = data
        .join("mods/deploy")
        .join(installation.as_str())
        .join("default/g000001");
    fs::create_dir_all(&deployment).unwrap();
    fs::write(deployment.join("A-one.dll"), b"MZ plugin").unwrap();
    let modded = ModLaunch::Modded {
        installation: installation.clone(),
        profile: "default".into(),
        deployment: deployment.clone(),
        digest: storage::tree_digest(&deployment).unwrap(),
        consented: true,
    };
    state.contribution = Some(FixedContribution(modded.clone()));
    let refused = state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .unwrap_err();
    assert_eq!(refused, MODDED_LAUNCH_UNAVAILABLE);

    // A verified contract for this synthetic runtime, test only.
    let contract = ModContract {
        adapter_id: runtime.id.clone(),
        family: runtime.family,
        release: "1.0".into(),
        binary_hash: digest.clone(),
        reviewed_wrapper_hash: runtime.wrapper_hash.clone(),
        revision: 1,
        mechanism: ModMechanism::CnfNativePlugins,
        formats: vec!["dll".into(), "asi".into()],
        architecture: "x64",
        load_order: LoadOrder::FileNameBytes,
        asi_hosts: vec![],
        layout: ModLayout::Flat,
        mods_state_dir: None,
        modded: ModdedLaunch {
            wrapper: "modded.sh".into(),
            wrapper_hash: {
                use sha2::Digest;
                format!("{:x}", sha2::Sha256::digest(modded_wrapper.as_bytes()))
            },
            mount: SandboxMount::CnfAppMods,
            state: ModdedState {
                slots: vec![
                    StateSlot {
                        kind: StateKind::Saves,
                        anchor: StateAnchor::Installation,
                        path: "saves".into(),
                    },
                    StateSlot {
                        kind: StateKind::WinePrefix,
                        anchor: StateAnchor::Home,
                        path: ".wine".into(),
                    },
                ],
                wine_prefix: WinePrefix::Isolated,
                profile: "imported-modded".into(),
            },
        },
        protected_inputs: vec![],
        requires_consent: true,
        review: "synthetic test contract".into(),
    };
    state.mod_support = Some(ModSupport::Available {
        contract: Box::new(contract),
    });

    // Without an active profile there is nothing to authorize.
    state.contribution = Some(FixedContribution(ModLaunch::Vanilla));
    assert_eq!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err(),
        mods::service::NO_MODS_ENABLED
    );
    // Only Play and Diagnostic Play can be modded.
    state.contribution = Some(FixedContribution(modded.clone()));
    assert!(
        state
            .launch_session(LaunchKind::Capture, SessionKind::Modded)
            .is_err()
    );
    assert!(!vanilla_ran.exists() && !modded_env.exists());

    state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .expect("modded session starts");
    wait_for_session(&mut state);
    assert!(!vanilla_ran.exists(), "the vanilla wrapper must not run");
    let state_root = data
        .join("mod-state")
        .join(installation.as_str())
        .join("default");
    let saves = state_root.join("00-saves");
    let prefix = state_root.join("01-wine-prefix");
    assert!(saves.is_dir() && prefix.is_dir());
    let expected = [
        format!("VI_INSTALLATION_ROOT={}", runtime.root.display()),
        format!("VI_MOD_DEPLOYMENT={}", deployment.display()),
        "VI_MOD_MOUNT=/app-cnf/mods".into(),
        "VI_MOD_STATE_0_ANCHOR=installation".into(),
        "VI_MOD_STATE_0_KIND=saves".into(),
        "VI_MOD_STATE_0_PATH=saves".into(),
        format!("VI_MOD_STATE_0_SOURCE={}", saves.display()),
        "VI_MOD_STATE_1_ANCHOR=home".into(),
        "VI_MOD_STATE_1_KIND=wine-prefix".into(),
        "VI_MOD_STATE_1_PATH=.wine".into(),
        format!("VI_MOD_STATE_1_SOURCE={}", prefix.display()),
        "VI_MOD_STATE_COUNT=2".into(),
        "VI_MOD_WINE_PREFIX=isolated".into(),
        "VI_SESSION=modded".into(),
    ];
    assert_eq!(
        fs::read_to_string(&modded_env)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("VI_"))
            .collect::<Vec<_>>(),
        expected
    );
    // The wrapper inherits nothing from the launcher's own environment
    // (cargo sets CARGO_* for this test process), so no inherited switch
    // can enable anything the reviewed wrapper does not.
    let inherited: Vec<_> = fs::read_to_string(&modded_env)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("CARGO_") || line.starts_with("RUST_"))
        .map(str::to_owned)
        .collect();
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some() && inherited.is_empty(),
        "{inherited:?}"
    );
    // Modded saves are backed up under their own profile, and the
    // vanilla save profile is not touched.
    let profiles: Vec<String> = storage::backups(&data)
        .into_iter()
        .map(|backup| backup.profile)
        .collect();
    assert!(profiles.contains(&"imported-modded-default".to_string()));
    assert!(!profiles.contains(&"imported-runtime".to_string()));
    assert_eq!(
        fs::read(external.join("saves/vanilla.sav")).unwrap(),
        b"vanilla progress"
    );

    // A vanilla session afterwards gets no modded environment.
    fs::remove_file(&modded_env).unwrap();
    state
        .launch(LaunchKind::Play)
        .expect("vanilla still launches");
    wait_for_session(&mut state);
    assert!(vanilla_ran.exists() && !modded_env.exists());

    // The modded wrapper is never user-accepted: changed bytes are refused
    // although the vanilla wrapper of this runtime is accepted.
    fs::write(external.join("modded.sh"), "#!/bin/bash\nexit 0\n").unwrap();
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .is_err()
    );
    fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();

    // A modded session runs only the executable its contract names, even
    // when the user accepted the present one for vanilla play.
    let reviewed = state.mod_support.clone();
    if let Some(ModSupport::Available { contract, .. }) = &mut state.mod_support {
        contract.binary_hash = "e".repeat(64);
    }
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err()
            .contains("mod contract was reviewed for")
    );
    state.mod_support = reviewed.clone();

    // The contract's protected runtime inputs: intact, the session starts;
    // changed, missing or added to, it is refused before anything runs.
    fs::create_dir_all(external.join("deps/mesa/lib")).unwrap();
    fs::write(external.join("deps/d3d12.dll"), b"reviewed d3d12").unwrap();
    fs::write(external.join("deps/mesa/lib/radv.so"), b"reviewed radv").unwrap();
    let (files, tree) = adapters::shader_digest(&external.join("deps/mesa")).unwrap();
    let protected = vec![
        mod_contract::ProtectedInput {
            kind: mod_contract::InputKind::File,
            path: "deps/d3d12.dll".into(),
            files: 1,
            digest: adapters::hash_file(&external.join("deps/d3d12.dll")).unwrap(),
        },
        mod_contract::ProtectedInput {
            kind: mod_contract::InputKind::Tree,
            path: "deps/mesa".into(),
            files,
            digest: tree,
        },
    ];
    if let Some(ModSupport::Available { contract, .. }) = &mut state.mod_support {
        contract.protected_inputs = protected;
    }
    fs::remove_file(&modded_env).ok();
    state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .expect("modded session starts with intact protected inputs");
    wait_for_session(&mut state);
    assert!(modded_env.exists());
    fs::remove_file(&modded_env).unwrap();
    for (path, bytes) in [
        ("deps/d3d12.dll", Some(&b"changed d3d12"[..])),
        ("deps/mesa/lib/radv.so", Some(&b"changed radv"[..])),
        ("deps/mesa/lib/extra.so", Some(&b""[..])),
        ("deps/d3d12.dll", None),
    ] {
        let target = external.join(path);
        let original = fs::read(&target).ok();
        match bytes {
            Some(bytes) => fs::write(&target, bytes).unwrap(),
            None => fs::remove_file(&target).unwrap(),
        }
        let error = state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err();
        assert!(error.contains("mod contract protects"), "{path}: {error}");
        assert!(!modded_env.exists() && state.active.is_none(), "{path}");
        match original {
            Some(original) => fs::write(&target, original).unwrap(),
            None => fs::remove_file(&target).unwrap(),
        }
    }
    // Vanilla play does not depend on them.
    fs::write(external.join("deps/d3d12.dll"), b"changed d3d12").unwrap();
    state
        .launch(LaunchKind::Play)
        .expect("vanilla ignores the mod contract's inputs");
    wait_for_session(&mut state);
    state.mod_support = reviewed;

    // A deployment changed after it was prepared is refused.
    fs::write(deployment.join("B-two.dll"), b"MZ added").unwrap();
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err()
            .contains("changed")
    );
    assert!(!modded_env.exists() && state.active.is_none());
}

#[test]
fn synthetic_mode_enables_the_development_workflow() {
    assert!(development_mode(true));
    let root = tempfile::tempdir().unwrap();
    let state = test_engine(root.path(), root.path().join("app"), true).unwrap();
    assert!(state.dev);
    assert!(require_dev(&state).is_ok());
}

#[test]
fn startup_failure_message_includes_recovery_and_downgrade_guidance() {
    let message = startup_failure_message(
        "preferences.json uses schema 3; this launcher supports up to 2.",
        Path::new("/srv/launcher"),
    );
    assert!(message.contains("schema 3"));
    assert!(message.contains("/srv/launcher/migrations"));
    assert!(message.contains("pending.json"));
    assert!(message.contains("from-*-to-*"));
    assert!(message.contains("downgrading requires restoring"));
    assert!(message.contains("were not modified"));

    let host = startup_failure_message(
        "Cannot read /home/p/.config/vi-launcher/host.json. It is not valid configuration. The file was not changed.",
        Path::new("/srv/launcher"),
    );
    assert!(host.contains("host settings") && host.contains("start Pierhead again"));
    assert!(!host.contains("pending.json"), "{host}");

    let generic = startup_failure_message(
        "Cannot acquire the launcher instance lock: busy",
        Path::new("/srv/launcher"),
    );
    assert!(generic.contains("could not start"));
    assert!(!generic.contains("/srv/launcher/migrations"));
    assert!(generic.contains("were not modified"));
}

#[test]
fn session_logs_persist_and_are_pruned_with_history() {
    let root = tempfile::tempdir().unwrap();
    let mut engine = test_engine(root.path(), root.path().join("mock"), true).unwrap();
    let logs = vec!["first".to_owned(), "second".to_owned()];
    engine
        .remember_session_with_log(
            summary("s0", LaunchKind::Play, "Failed"),
            Default::default(),
            &logs,
        )
        .unwrap();
    assert!(engine.status.history[0].has_log);
    assert_eq!(
        fs::read_to_string(engine.data.join("log-s0.txt")).unwrap(),
        "first\nsecond\n"
    );
    for index in 1..=50 {
        engine
            .remember_session_with_log(
                summary(&format!("s{index}"), LaunchKind::Play, "Stopped"),
                Default::default(),
                &logs,
            )
            .unwrap();
    }
    assert!(!engine.data.join("log-s0.txt").exists());
    assert!(engine.data.join("log-s50.txt").exists());
}

#[test]
fn snapshot_limit_falls_back_to_default_for_unknown_values() {
    let mut prefs = Preferences::default();
    assert_eq!(prefs.snapshot_limit(), DEFAULT_SNAPSHOT_LIMIT);
    prefs.snapshot_limit = Some(7);
    assert_eq!(prefs.snapshot_limit(), DEFAULT_SNAPSHOT_LIMIT);
    prefs.snapshot_limit = Some(20);
    assert_eq!(prefs.snapshot_limit(), 20);
}

#[test]
#[ignore = "requires local runtime installations; reads files without launching them"]
fn retained_runtimes_read_only_discovery() {
    let games = PathBuf::from(std::env::var_os("HOME").unwrap()).join("Games");
    let mut prefs = Preferences {
        selected: "victory-final".into(),
        ..Preferences::default()
    };
    let temp = tempfile::tempdir().unwrap();
    let (detected, _) = Engine::detect(
        std::slice::from_ref(&games),
        temp.path(),
        temp.path(),
        false,
        &mut prefs,
        None,
    )
    .unwrap();
    let mut ids: Vec<_> = detected.iter().map(|a| a.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        [
            "cnf-v117-amd",
            "cnf-v118-stream",
            "cnf-v123-amd",
            "cnf-v124-amd",
            "victory-hwrt"
        ]
    );
    assert_eq!(prefs.selected, "cnf-v117-amd");
    for adapter in &detected {
        let view = adapter.view(&adapter.root, &registry::Acceptance::default());
        assert_eq!(view.hash.as_deref(), Some(view.expected_hash));
        assert_eq!(view.launch_issue, None);
        assert_eq!(view.cache, "Present");
        assert!(!view.shader_preparation && !view.capture && !view.benchmark);
        let save = storage::checked_dir(&adapter.root, Path::new(&adapter.save_path)).unwrap();
        let inventory = storage::inventory(&save).unwrap();
        assert!(inventory.files > 0);
        println!(
            "{}: verified wrapper and binary, populated shader cache, {} save files",
            view.name, inventory.files,
        );
        if matches!(
            adapter.id.as_str(),
            "cnf-v117-amd" | "cnf-v123-amd" | "cnf-v124-amd"
        ) {
            assert_eq!(view.recording_hotkey, Some("F8"));
            assert!(
                view.recording_modes
                    .iter()
                    .any(|mode| mode == "1440p-fg-qual")
            );
            if adapter.opt_in {
                assert!(view.opt_in && view.detailed_timing);
                assert_eq!(view.retained_mips_mib, Some(1024));
                let slot = if adapter.id == "cnf-v124-amd" {
                    "data-v124"
                } else {
                    "data-v123"
                };
                assert!(save.ends_with(slot));
            }
        } else if adapter.family == adapters::Family::Victory {
            assert!(view.recording_modes.is_empty());
            assert_eq!(
                adapter.fixed_env["VICTORY_EXP_BUILD"],
                "hwrt-auto-consolidated"
            );
        } else {
            assert!(view.recording_modes.is_empty());
            assert!(view.opt_in && view.detailed_timing);
            assert_eq!(view.retained_mips_mib, Some(1024));
            assert!(save.ends_with("data-v118-stream"), "{}", save.display());
        }
    }
}

#[test]
fn candidate_is_opt_in_and_persists_independently_of_stable() {
    let home = tempfile::tempdir().unwrap();
    let games = home.path().join("Games");
    let app = home.path().join("launcher");
    let candidate = adapters::roster(false)
        .into_iter()
        .find(|a| a.opt_in)
        .unwrap();
    let wrapper = games.join(&candidate.wrapper);
    fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
    fs::write(wrapper, b"fixture").unwrap();
    let mut state = test_engine(home.path(), app.clone(), false).unwrap();
    assert!(state.prefs.selected.is_empty());
    drop(state);
    fs::write(
        games.join("cnf-eval/runtime/launch-cnf-v117.sh"),
        b"fixture",
    )
    .unwrap();
    state = test_engine(home.path(), app.clone(), false).unwrap();
    assert_eq!(state.prefs.selected, "cnf-v117-amd");
    state.select(candidate.id.clone()).unwrap();
    drop(state);
    state = test_engine(home.path(), app, false).unwrap();
    assert_eq!(state.prefs.selected, candidate.id);
    assert_eq!(state.prefs.settings[&candidate.id], candidate.defaults());
    assert!(
        !state.prefs.settings["cnf-v117-amd"]
            .options
            .contains_key("present-timing")
    );
}

#[test]
fn all_adapters_validate_defaults_and_reject_unknown_parameters() {
    for adapter in adapters::roster(false) {
        let mut config = adapter.defaults();
        assert!(adapter.validate(&config).is_ok());
        config.preset = Preset::Custom;
        config.options.insert("BASH_ENV".into(), "/tmp/test".into());
        assert!(adapter.validate(&config).is_err());
        config.options.remove("BASH_ENV");
        config.mode = "probe".into();
        assert!(adapter.validate(&config).is_err());
    }
}

#[test]
fn cnf_preferences_migrate_only_known_defaults_and_keep_intentional_values() {
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|a| a.id == "cnf-v117-amd")
        .unwrap();
    let defaults = adapter.defaults();
    assert_eq!(defaults.preset, Preset::Recommended);
    // The dataset migration applies this to unversioned preferences.
    let migrate = |mut old: Settings| {
        adapter.reconcile_settings(&mut old, true);
        assert!(adapter.validate(&old).is_ok());
        old
    };
    let mut legacy = defaults.clone();
    legacy.preset = Preset::Balanced;
    assert_eq!(migrate(legacy.clone()), defaults);
    legacy.mode = "1440p-fg-bal".into();
    legacy.options.insert("exposure".into(), "0".into());
    assert_eq!(migrate(legacy.clone()), defaults);

    let quality = adapter.named_settings(Preset::Quality).unwrap();
    assert_eq!(migrate(quality.clone()), quality);
    legacy.preset = Preset::Custom;
    assert_eq!(migrate(legacy.clone()), legacy);

    let mut drifted = adapter.named_settings(Preset::Performance).unwrap();
    drifted.options.insert("exposure".into(), "0".into());
    let migrated = migrate(drifted.clone());
    drifted.preset = Preset::Custom;
    assert_eq!(migrated, drifted);
}

#[test]
fn a_user_descriptor_registers_a_fixture_runtime_without_code_changes() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let runtime = home.join("runtimes/fixture");
    fs::create_dir_all(runtime.join("fixture-runtime")).unwrap();
    fs::write(
        runtime.join("fixture-runtime/wrap.sh"),
        b"#!/bin/bash\nexit 0\n",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "version": 2, "id": "fixture-runtime", "family": "Cnf", "name": "Fixture runtime",
        "revision": "1.0", "provenance": "test fixture", "wrapper": "fixture-runtime/wrap.sh",
        "wrapperHash": "", "binary": "fixture-runtime/game.exe", "binaryHash": "",
        "cacheRoot": "fixture-runtime/cache", "cacheCompatibility": "fixture",
        "profile": "fixture", "savePath": "fixture-runtime/saves",
        "modes": [{"id": "default", "output": "1920x1080", "internal": "1280x720",
                   "upscaler": "none", "quality": "Fixed", "frameGeneration": "Off"}],
        "presets": {"Balanced": "default"},
        "options": [], "marker": null, "rayTracing": null, "shaderSet": null,
        "recording": null, "benchmark": null, "shaderPreparation": null, "updateReview": null
    });
    fs::create_dir_all(home.join("config/runtimes")).unwrap();
    fs::write(
        home.join("config/runtimes/fixture.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(r#"{{"runtimeRoots":["{}"]}}"#, runtime.display()),
    )
    .unwrap();
    let state = test_engine(home, home.join("data"), false).unwrap();
    let fixture = state
        .adapters
        .iter()
        .find(|adapter| adapter.id == "fixture-runtime")
        .unwrap();
    assert_eq!(fixture.root, runtime);
    assert_eq!(fixture.trust, Trust::User);
}

/// The registered contribution is mod management itself: the live
/// deployment of the profile selected on the Mods page, prepared through
/// the same service the IPC uses. A synthetic verified contract stands in
/// for a reviewed runtime (test only).
#[test]
fn a_modded_play_prepares_the_installed_mods_and_never_starts_vanilla() {
    use mod_contract::*;
    use mods::library::SourceKind;
    use mods::service::{Edit, ModService};
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("external runtime");
    write_import_fixture(&external, "imported-runtime", "Imported");
    let vanilla_ran = home.join("vanilla-ran");
    let modded_env = home.join("modded-env");
    fs::write(
        external.join("wrap.sh"),
        format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nprintf ok > '{}'\n",
            vanilla_ran.display()
        ),
    )
    .unwrap();
    let modded_wrapper = format!(
        "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | grep -E '^VI_(MOD_DEPLOYMENT|INSTALLATION_ROOT)=' | sort > '{}'\n",
        modded_env.display()
    );
    fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();
    fs::create_dir_all(external.join("saves")).unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();

    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    let (runtime, digest, wrapper) = {
        let adapter = state.adapter(&id).unwrap();
        (
            adapter.clone(),
            adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
            adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
        )
    };
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    state.game_directory = runtime.root.clone();
    let installation = runtime.installation_id();
    let contract = ModContract {
        adapter_id: runtime.id.clone(),
        family: runtime.family,
        release: "1.0".into(),
        binary_hash: digest.clone(),
        reviewed_wrapper_hash: runtime.wrapper_hash.clone(),
        revision: 1,
        mechanism: ModMechanism::CnfNativePlugins,
        formats: vec!["dll".into(), "asi".into()],
        architecture: "x64",
        load_order: LoadOrder::FileNameBytes,
        asi_hosts: vec![],
        layout: ModLayout::Flat,
        mods_state_dir: None,
        modded: ModdedLaunch {
            wrapper: "modded.sh".into(),
            wrapper_hash: {
                use sha2::Digest;
                format!("{:x}", sha2::Sha256::digest(modded_wrapper.as_bytes()))
            },
            mount: SandboxMount::CnfAppMods,
            state: ModdedState {
                slots: vec![StateSlot {
                    kind: StateKind::Saves,
                    anchor: StateAnchor::Installation,
                    path: "saves".into(),
                }],
                wine_prefix: WinePrefix::NotUsed,
                profile: "imported-modded".into(),
            },
        },
        protected_inputs: vec![],
        requires_consent: true,
        review: "synthetic test contract".into(),
    };

    // Prepare a consented, deployed and selected profile through the
    // service, as the Mods page would on a supported installation.
    let service = ModService::new(&data);
    let mut targets = mods::commands::targets(&state);
    for target in &mut targets {
        target.availability = mods::domain::Availability::Available {
            contract: Box::new(contract.clone()),
        };
    }
    let folder = home.join("mod-source");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("A-one.dll"), mods::domain::tests::x64_dll()).unwrap();
    let cancel = cancel::CancelToken::new();
    let preview = service
        .preview(&folder, SourceKind::Folder, &cancel)
        .unwrap();
    let inst = installation.as_str();
    // Installing with the code allowed in the preview enables it in a new
    // Default profile; nothing is deployed yet.
    let installed = service
        .install(
            &targets,
            &mods::service::InstallRequest {
                path: folder.clone(),
                kind: SourceKind::Folder,
                digest: preview.digest.clone(),
                id: Some("one".into()),
                installation: Some(inst.to_owned()),
                allow_code: true,
            },
            1,
            &cancel,
        )
        .unwrap();
    assert!(installed.enabled, "{:?}", installed.issues);
    assert_eq!(installed.profile.as_deref(), Some("Default"));
    assert!(!data.join("mods/deploy").exists());

    // Production support: refused before mod management is asked.
    assert_eq!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err(),
        MODDED_LAUNCH_UNAVAILABLE
    );
    state.mod_support = Some(ModSupport::Available {
        contract: Box::new(contract),
    });

    // An unreadable profile document refuses the modded session instead
    // of starting it without mods, and vanilla is unaffected.
    let document = data.join(mods::profiles::DOCUMENT);
    let good = fs::read(&document).unwrap();
    fs::write(&document, b"{ not json").unwrap();
    assert!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .is_err()
    );
    assert!(!vanilla_ran.exists() && !modded_env.exists());
    fs::write(&document, &good).unwrap();

    // The mods are prepared before anybody presses Play, but not beside
    // another operation and not when Play leaves them out.
    let lease = state.exclusive().unwrap();
    assert!(state.mods_ahead().is_none());
    drop(lease);
    state.prefs.play_with_mods = Some(false);
    assert!(state.mods_ahead().is_none());
    state.prefs.play_with_mods = None;
    state.mods_ahead().expect("mods to prepare").run();
    assert!(state.mods_ahead().is_none(), "they are ready");

    state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .expect("the modded Play starts with the prepared mods");
    wait_for_session(&mut state);
    assert!(!vanilla_ran.exists(), "the vanilla wrapper must not run");
    let env = fs::read_to_string(&modded_env).unwrap();
    let mut lines = env.lines();
    assert_eq!(
        lines.next(),
        Some(format!("VI_INSTALLATION_ROOT={}", runtime.root.display()).as_str()),
        "the modded wrapper is pointed at the verified installation"
    );
    let deployed = std::path::PathBuf::from(
        lines
            .next()
            .unwrap()
            .strip_prefix("VI_MOD_DEPLOYMENT=")
            .unwrap(),
    );
    // Still the first copy.
    let copies = data.join("mods/deploy").join(inst).join("default");
    assert_eq!(deployed, copies.join("g000001"));
    assert_eq!(
        fs::read(deployed.join("A-one.dll")).unwrap(),
        mods::domain::tests::x64_dll()
    );
    fs::remove_file(&modded_env).unwrap();
    // The pre-session backup of the modded saves uses the modded profile
    // and belongs to this installation, although the saves live in
    // launcher data rather than in the installation's folder.
    let modded_backup = state
        .backup_views()
        .into_iter()
        .find(|view| view.backup.profile == "imported-modded-default")
        .expect("a pre-session backup of the modded saves");
    assert_eq!(
        modded_backup.installation_id.as_deref(),
        Some(inst),
        "the modded backup names its installation"
    );
    // It restores into the saves of its own mod profile, which are
    // backed up first (#11), and never into the vanilla saves.
    let modded_id = &modded_backup.backup.id;
    let modded_saves = state.save_dir("imported-modded-default").unwrap();
    assert!(modded_saves.starts_with(data.join("mod-state").join(inst).join("default")));
    fs::write(modded_saves.join("later.sav"), b"later").unwrap();
    let moves = state
        .restore_moves("imported-modded-default", modded_id)
        .unwrap();
    storage::restore_relocated(
        &state.data,
        &modded_saves,
        "imported-modded-default",
        modded_id,
        &moves,
    )
    .unwrap();
    assert!(!modded_saves.join("later.sav").exists());
    assert!(storage::backups(&state.data).iter().any(|backup| {
        backup.profile == "imported-modded-default" && backup.reason == "Before restore"
    }));
    // The vanilla profile cannot take it.
    let moves = state.restore_moves(&runtime.profile, modded_id).unwrap();
    let vanilla = state.profile(&runtime.profile).unwrap();
    let refused =
        storage::restore_relocated(&state.data, &vanilla, &runtime.profile, modded_id, &moves)
            .unwrap_err();
    assert!(
        refused.to_string().contains("different profile"),
        "{refused}"
    );
    // With a second installation of this runtime selected, the modded
    // backup belongs to another installation and is refused outright.
    let second = home.join("second runtime");
    write_import_fixture(&second, "imported-runtime", "Imported");
    fs::create_dir_all(second.join("saves")).unwrap();
    state.import_runtime(&second, None).unwrap();
    state.select_installation(&runtime.id, &second).unwrap();
    assert!(
        state
            .restore_moves(&runtime.profile, modded_id)
            .unwrap_err()
            .contains("another installation")
    );
    // Only the selected installation's modded saves are offered.
    assert!(state.save_dir("imported-modded-default").is_err());
    state
        .select_installation(&runtime.id, &runtime.root)
        .unwrap();

    // Revoked consent is refused at launch: the mods cannot be prepared,
    // and Play does not start without them.
    service.revoke(&targets, inst, "one").unwrap();
    let error = state
        .launch_session(LaunchKind::Play, SessionKind::Modded)
        .unwrap_err();
    assert!(error.contains("cannot be prepared"), "{error}");
    // So is a modded Play with every mod disabled.
    service
        .edit(
            &targets,
            inst,
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: "one".into(),
                enabled: false,
            },
            6,
        )
        .unwrap();
    assert_eq!(
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err(),
        mods::service::NO_MODS_ENABLED
    );
    assert!(!modded_env.exists() && !vanilla_ran.exists());
}

pub(crate) fn write_import_fixture(dir: &std::path::Path, id: &str, name: &str) -> Vec<u8> {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("wrap.sh"), b"#!/bin/bash\nexit 0\n").unwrap();
    fs::write(dir.join("game.exe"), b"MZ fixture").unwrap();
    let manifest = serde_json::json!({
        "version": 2, "id": id, "family": "Cnf", "name": name,
        "revision": "1.0", "provenance": "test fixture", "wrapper": "wrap.sh",
        "wrapperHash": "", "binary": "game.exe", "binaryHash": "",
        "cacheRoot": "cache", "cacheCompatibility": "fixture",
        "profile": id, "savePath": "saves",
        "modes": [{"id": "default", "output": "1920x1080", "internal": "1280x720",
                   "upscaler": "none", "quality": "Fixed", "frameGeneration": "Off"}],
        "presets": {"Balanced": "default"},
        "options": [], "marker": null, "rayTracing": null, "shaderSet": null,
        "recording": null, "benchmark": null, "shaderPreparation": null, "updateReview": null
    });
    let bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(dir.join("vi-runtime.json"), &bytes).unwrap();
    bytes
}

pub(crate) fn install_layout(root: &std::path::Path, adapter: &Adapter) {
    for relative in [&adapter.wrapper, &adapter.binary] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"fixture").unwrap();
    }
}

#[test]
fn first_run_finds_the_game_and_the_runtime_beside_it() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    assert!(!adapter.required_files.is_empty());
    let game = root.path().join("Library/Game");
    for file in &adapter.required_files {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"game").unwrap();
    }
    let runtime = root.path().join("Library/Runtime");
    install_layout(&runtime, &adapter);
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    assert!(state.adapters.is_empty());

    // The user picks a folder inside the game.
    let picked = game.join(&adapter.required_files[0]);
    let result = state.first_run(picked.parent().unwrap()).unwrap();
    assert!(result.game_files_found && result.imported);
    assert_eq!(result.runtime.as_deref(), Some(adapter.id.as_str()));
    assert_eq!(state.game_directory, fs::canonicalize(&game).unwrap());
    assert_eq!(state.prefs.selected, adapter.id);
    assert_eq!(
        state.adapter(&adapter.id).unwrap().root,
        fs::canonicalize(&runtime).unwrap()
    );
    // Only the game folder was written to host.json.
    let host = HostConfig::load(&home.join("config/host.json")).unwrap();
    assert_eq!(host.game_directory, Some(fs::canonicalize(&game).unwrap()));
    assert!(host.runtime_roots.is_empty());

    // A second run keeps the known runtime and imports nothing.
    let again = state.first_run(&game).unwrap();
    assert!(!again.imported);
    assert_eq!(again.runtime.as_deref(), Some(adapter.id.as_str()));
}

/// PengVIn takes the game from any folder. The launcher knows which one it was
/// set to, and says before the start when the game is not where it should be.
#[test]
fn a_native_runtime_takes_the_game_from_a_folder_of_any_name() {
    use play_state::{Fix, PlayState};
    let root = tempfile::tempdir().unwrap();
    let home = fs::canonicalize(root.path()).unwrap();
    let (mut state, homes, _) = with_pengvin(&home);
    let id = state.use_pengvin(&homes).unwrap();
    state.select(id).unwrap();
    assert!(matches!(
        state.look_for_obstacles(),
        Some(PlayState::Blocked { fix: Some(Fix::GameFolder), reason })
            if reason.contains("game_scarlett_master.exe")
    ));

    let game = home.join("My Games/VI");
    fs::create_dir_all(game.join("data")).unwrap();
    for file in ["game_scarlett_master.exe", "shaders.rpf"] {
        fs::write(game.join(file), b"game").unwrap();
    }
    assert_eq!(state.known_game(&homes), None);
    for config in [
        "game = \"~/My Games/VI\"\n".into(),
        format!("game = {game:?}\n"),
    ] {
        fs::write(home.join(".config/PengVIn/config.toml"), config).unwrap();
        assert_eq!(state.known_game(&homes), Some(game.clone()));
    }
    let result = state.first_run(&game.join("data")).unwrap();
    assert!(result.game_files_found && !result.imported);
    assert_eq!(state.game_directory, game);
    assert!(!matches!(
        state.look_for_obstacles(),
        Some(PlayState::Blocked {
            fix: Some(Fix::GameFolder),
            ..
        })
    ));
    // The one in use comes first.
    fs::write(
        home.join(".config/PengVIn/config.toml"),
        "game = \"/gone\"\n",
    )
    .unwrap();
    assert_eq!(state.known_game(&homes), Some(game));
}

#[test]
fn first_run_ignores_a_descriptor_found_beside_the_game() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    let game = root.path().join("Library/Game");
    for file in &adapter.required_files {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"game").unwrap();
    }
    let runtime = root.path().join("Library/Runtime");
    install_layout(&runtime, &adapter);
    // A descriptor nobody chose lies in the found folder.
    write_import_fixture(&runtime, "planted", "Planted");
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();

    let result = state.first_run(&game).unwrap();
    assert_eq!(result.runtime.as_deref(), Some(adapter.id.as_str()));
    assert!(state.adapter("planted").is_err());
    assert!(!home.join("config/runtimes/planted.json").exists());
}

#[test]
fn accept_and_play_remembers_exactly_the_shown_executable() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("Library");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    state.import_runtime(&library, None).unwrap();
    let view = |state: &Engine| {
        let runtime = state.adapter(&adapter.id).unwrap();
        let acceptance = state.acceptance(runtime);
        let view = runtime.view(&runtime.root, &acceptance);
        (view.needs_acceptance, view.accepted)
    };
    assert_eq!(view(&state), (true, false));
    let shown = adapters::hash_file(&library.join(&adapter.binary)).unwrap();

    // The file changed after it was shown: nothing is accepted.
    fs::write(library.join(&adapter.binary), b"replaced").unwrap();
    let error = state
        .accept_runtime(&adapter.id, &shown, false)
        .unwrap_err();
    assert!(error.contains("changed"), "{error}");
    assert_eq!(view(&state), (true, false));

    fs::write(library.join(&adapter.binary), b"fixture").unwrap();
    state.accept_runtime(&adapter.id, &shown, false).unwrap();
    assert_eq!(view(&state), (false, true));
    // Remembered for this digest across restarts.
    drop(state);
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    assert_eq!(view(&state), (false, true));
    // A different executable asks again.
    fs::write(library.join(&adapter.binary), b"another build").unwrap();
    assert_eq!(view(&state), (true, false));
    fs::write(library.join(&adapter.binary), b"fixture").unwrap();
    // Withdrawing asks again too.
    let runtime = state.adapter(&adapter.id).unwrap().clone();
    state.registry.revoke(&runtime).unwrap();
    assert_eq!(view(&state), (true, false));
}

#[test]
fn clean_install_imports_a_supported_layout_without_a_descriptor() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home with spaces");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("Runtime Library/Reviewed");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    // The user selects the nested runtime folder, not the shared root.
    let selected = library
        .join(&adapter.binary)
        .parent()
        .unwrap()
        .to_path_buf();

    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    let id = state.import_runtime(&selected, None).unwrap();
    assert_eq!(id, adapter.id);
    assert_eq!(state.adapter(&adapter.id).unwrap().trust, Trust::Official);
    assert_eq!(
        state.adapter(&adapter.id).unwrap().root,
        fs::canonicalize(&library).unwrap()
    );
    // The import is remembered in the launcher state; the configured
    // runtime folders are not changed and a fresh HOME gains nothing.
    assert!(!home.join("Games").exists());
    assert!(!home.join("config/host.json").exists());
    // Recognition never accepts the executable bytes.
    let view = state
        .adapter(&adapter.id)
        .unwrap()
        .view(&library, &registry::Acceptance::default());
    assert!(view.hash_mismatch);
    assert!(view.launch_issue.unwrap().contains("hash"));
}

#[test]
fn a_nested_layout_inside_a_broader_root_is_imported_at_its_own_root() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let broader = home.join("Games");
    let library = broader.join("imported/Reviewed");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    fs::create_dir_all(&broader).unwrap();
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(r#"{{"runtimeRoots":["{}"]}}"#, broader.display()),
    )
    .unwrap();

    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    let id = state.import_runtime(&library, None).unwrap();
    assert_eq!(id, adapter.id);
    assert_eq!(state.runtime_roots, vec![broader.clone()]);
    assert_eq!(
        state.adapter(&adapter.id).unwrap().root,
        fs::canonicalize(&library).unwrap()
    );
}

#[test]
fn existing_reviewed_install_is_discovered_without_import() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = home.join("Games");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| adapter.id == "cnf-v117-amd")
        .unwrap();
    install_layout(&library, &adapter);
    let save = library.join(&adapter.save_path);
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("progress.sav"), b"existing progress").unwrap();

    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(
            r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
            library.display(),
            library.display()
        ),
    )
    .unwrap();

    let settings = adapter.defaults();
    let mut prefs = Preferences {
        selected: adapter.id.clone(),
        settings: BTreeMap::from([(adapter.id.clone(), settings.clone())]),
        onboarded: true,
        ..Preferences::default()
    };
    prefs
        .extra
        .insert("futurePreference".into(), serde_json::json!({"keep": true}));
    let data = home.join("data");
    fs::create_dir_all(&data).unwrap();
    storage::write_json(&data.join("preferences.json"), &prefs).unwrap();

    let state = test_engine(&home, data.clone(), false).unwrap();
    let runtime = state.adapter(&adapter.id).unwrap();
    assert_eq!(runtime.root, fs::canonicalize(&library).unwrap());
    assert_eq!(runtime.trust, Trust::Official);
    assert_eq!(state.prefs.selected, adapter.id);
    assert_eq!(state.prefs.settings[&adapter.id], settings);
    assert_eq!(
        state.prefs.extra["futurePreference"],
        serde_json::json!({"keep": true})
    );
    assert_eq!(
        fs::read(save.join("progress.sav")).unwrap(),
        b"existing progress"
    );
    drop(state);

    let reopened = test_engine(&home, data, false).unwrap();
    assert_eq!(reopened.prefs.selected, adapter.id);
    assert_eq!(reopened.prefs.settings[&adapter.id], settings);
    assert_eq!(
        reopened.prefs.extra["futurePreference"],
        serde_json::json!({"keep": true})
    );
}

#[test]
fn filename_detection_never_accepts_a_changed_wrapper() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("Games");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);

    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    state.import_runtime(&library, None).unwrap();
    let id = adapter.id.clone();
    // Accepting the executable digest must not bless the changed wrapper.
    let actual = {
        let runtime = state.adapter(&id).unwrap();
        assert_eq!(runtime.trust, Trust::Official);
        adapters::hash_file(&runtime.path(&runtime.binary)).unwrap()
    };
    let accepted = state.adapter(&id).unwrap().clone();
    state.registry.accept(&accepted, &actual, None).unwrap();
    let runtime = state.adapter(&id).unwrap();
    let acceptance = state.acceptance(runtime);
    assert!(runtime.wrapper_bytes(&runtime.root, &acceptance).is_err());
    let view = runtime.view(&runtime.root, &acceptance);
    assert!(view.launch_issue.unwrap().contains("wrapper"));
}

#[test]
fn unsupported_layouts_fail_clearly_and_leave_no_state() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let folder = root.path().join("unrelated folder");
    fs::create_dir_all(&folder).unwrap();
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    let error = state.import_runtime(&folder, None).unwrap_err();
    assert!(error.contains("No supported runtime layout"), "{error}");
    assert!(error.contains("vi-runtime.json"), "{error}");
    assert_eq!(state.runtime_roots, vec![home.join("Games")]);
    assert!(state.registry.installations().is_empty());
    assert!(!home.join("config/host.json").exists());
}

#[test]
fn import_keeps_existing_configuration_and_save_data() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("Games");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    let save = library.join(&adapter.save_path);
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("progress.sav"), b"irreplaceable").unwrap();
    fs::create_dir_all(home.join("config")).unwrap();
    let host = format!(
        r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
        library.display(),
        library.display()
    );
    fs::write(home.join("config/host.json"), &host).unwrap();

    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    state.import_runtime(&library, None).unwrap();
    let host_path = home.join("config/host.json");
    let loaded = HostConfig::load(&host_path).unwrap();
    assert_eq!(
        loaded.runtime_roots,
        vec![fs::canonicalize(&library).unwrap()]
    );
    assert_eq!(
        loaded.game_directory,
        Some(fs::canonicalize(&library).unwrap())
    );
    assert_eq!(loaded.version, host_config::HOST_VERSION);
    assert_eq!(
        fs::read(save.join("progress.sav")).unwrap(),
        b"irreplaceable"
    );
    assert_eq!(
        state.adapter(&adapter.id).unwrap().root,
        fs::canonicalize(&library).unwrap()
    );
}

#[test]
fn import_never_rewrites_the_configured_runtime_folders() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("library/Reviewed");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    let game = root.path().join("game");
    fs::create_dir_all(&game).unwrap();
    let missing = root.path().join("unmounted-drive");
    fs::create_dir_all(home.join("config")).unwrap();
    let host = format!(
        r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
        missing.display(),
        game.display()
    );
    fs::write(home.join("config/host.json"), &host).unwrap();

    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    let before = fs::read(home.join("config/host.json")).unwrap();
    state.import_runtime(&library, None).unwrap();
    // Importing never rewrites the configured folders.
    assert_eq!(fs::read(home.join("config/host.json")).unwrap(), before);
    assert!(state.runtime_roots.contains(&missing));
}

#[test]
fn import_rejects_a_newer_descriptor_schema_without_changes() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let runtime = home.join("future-runtime");
    let bytes = write_import_fixture(&runtime, "future-runtime", "Future");
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    value["version"] = serde_json::json!(adapters::MANIFEST_VERSION + 1);
    fs::write(
        runtime.join("vi-runtime.json"),
        serde_json::to_vec_pretty(&value).unwrap(),
    )
    .unwrap();
    let host = home.join("config/host.json");
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(&host, r#"{"runtimeRoots":["/tmp/unused"]}"#).unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let host_before = fs::read_to_string(&host).unwrap();
    let error = state.import_runtime(&runtime, None).unwrap_err();
    assert!(error.contains("manifest schema"), "{error}");
    assert!(!home.join("config/runtimes/future-runtime.json").exists());
    assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
    assert!(!state.runtime_roots.iter().any(|root| root == &runtime));
}

#[test]
fn import_outside_roots_is_remembered_and_idempotent() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let configured = home.join("Games");
    let external = home.join("external-fixture");
    fs::create_dir_all(&configured).unwrap();
    write_import_fixture(&external, "imported-runtime", "Imported");
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
    )
    .unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state
        .import_runtime(&external, None)
        .expect("import succeeds");
    let found = state
        .adapters
        .iter()
        .find(|adapter| adapter.id == "imported-runtime")
        .expect("runtime discovered");
    assert_eq!(found.root, external);
    assert!(!state.runtime_roots.iter().any(|root| root == &external));
    assert!(home.join("config/runtimes/imported-runtime.json").is_file());

    // Re-importing the same folder shares the identical descriptor and does
    // not duplicate the installation.
    state
        .import_runtime(&external, None)
        .expect("re-import succeeds");
    let count = |state: &Engine| {
        state
            .registry
            .installations()
            .iter()
            .filter(|runtime| runtime.id == "imported-runtime")
            .count()
    };
    assert_eq!(count(&state), 1);
    drop(state);
    let state = test_engine(home, home.join("data"), false).unwrap();
    assert_eq!(count(&state), 1);
    assert_eq!(state.adapter("imported-runtime").unwrap().root, external);
}

/// Records installation-change events and can refuse one change kind.
#[derive(Clone, Default)]
pub(crate) struct EventRecorder {
    log: Arc<Mutex<Vec<String>>>,
    refuse: Option<mod_contract::InstallationChange>,
}

impl EventRecorder {
    pub(crate) fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

impl mod_contract::InstallationEvents for EventRecorder {
    fn before_change(
        &self,
        id: &contract::InstallationId,
        change: mod_contract::InstallationChange,
    ) -> std::result::Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("before {id} {change:?}"));
        if self.refuse == Some(change) {
            return Err("refused by the subscriber".into());
        }
        Ok(())
    }

    fn after_change(
        &self,
        old: &contract::InstallationId,
        new: &contract::InstallationId,
        change: mod_contract::InstallationChange,
    ) {
        self.log
            .lock()
            .unwrap()
            .push(format!("after {old} {new} {change:?}"));
    }
}

/// Two installations of one imported runtime, with the second active.
pub(crate) fn two_installations(home: &Path) -> (Engine, Runtime, Runtime) {
    let first = home.join("Games");
    let second = home.join("second-install");
    write_import_fixture(&first, "multi-runtime", "Multi");
    write_import_fixture(&second, "multi-runtime", "Multi");
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&first, None).unwrap();
    state.import_runtime(&second, None).unwrap();
    let find = |state: &Engine, root: &Path| {
        state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == root)
            .cloned()
            .unwrap()
    };
    let (a, b) = (find(&state, &first), find(&state, &second));
    (state, a, b)
}

/// What the runtime's card says before Play, which offers the Runtimes page.
fn known_before_play(state: &Engine, id: &str) -> Option<String> {
    let issue = state.view(state.adapter(id).unwrap()).launch_issue;
    match state.look_for_obstacles() {
        Some(PlayState::Blocked { reason, fix }) => {
            assert_eq!(fix, Some(play_state::Fix::Runtimes));
            assert_eq!(Some(reason), issue);
        }
        other => assert!(other.is_none() && issue.is_none(), "{other:?} {issue:?}"),
    }
    issue
}

/// Accepts the active installation's current bytes and plays its layout.
fn accept_active(state: &mut Engine, id: &str) {
    let adapter = state.adapter(id).unwrap().clone();
    let digest = adapters::hash_file(&adapter.path(&adapter.binary)).unwrap();
    let wrapper = adapters::hash_file(&adapter.path(&adapter.wrapper)).ok();
    state.registry.accept(&adapter, &digest, wrapper).unwrap();
    state.game_directory = adapter.root.clone();
}

#[test]
fn a_wrapper_launches_only_the_installation_it_can_reach() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, b) = two_installations(home);
    let marker = home.join("ran");
    let write_wrappers = |script: String| {
        for installation in [&a, &b] {
            fs::write(installation.root.join("wrap.sh"), &script).unwrap();
        }
    };

    // A wrapper with a fixed folder always starts the first copy.
    write_wrappers(format!(
        "#!/bin/bash\nprintf '%s' \"$HOME/Games\" > '{}'\n",
        marker.display()
    ));
    state.select_installation("multi-runtime", &b.root).unwrap();
    accept_active(&mut state, "multi-runtime");
    let refused = state.launch(LaunchKind::Play).unwrap_err();
    assert!(refused.contains("names a different folder"), "{refused}");
    assert_eq!(known_before_play(&state, "multi-runtime"), Some(refused));
    assert!(state.active.is_none() && !marker.exists());

    state.select_installation("multi-runtime", &a.root).unwrap();
    accept_active(&mut state, "multi-runtime");
    state
        .launch(LaunchKind::Play)
        .expect("the named installation launches");
    wait_for_session(&mut state);
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        home.join("Games").to_str().unwrap()
    );

    // A wrapper that reads VI_INSTALLATION_ROOT starts whichever copy is
    // active, and the launcher names the one it verified.
    fs::remove_file(&marker).unwrap();
    write_wrappers(format!(
        "#!/bin/bash\nprintf '%s' \"$VI_INSTALLATION_ROOT\" > '{}'\n",
        marker.display()
    ));
    state.select_installation("multi-runtime", &b.root).unwrap();
    accept_active(&mut state, "multi-runtime");
    state
        .launch(LaunchKind::Play)
        .expect("a portable wrapper launches");
    wait_for_session(&mut state);
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        b.root.to_str().unwrap()
    );
}

#[test]
fn a_declared_launch_root_decides_by_folder_not_by_wrapper_text() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let marker = home.join("ran");
    let (first, second) = (home.join("Games"), home.join("second-install"));
    let declare = |launch_root: serde_json::Value| {
        for dir in [&first, &second] {
            write_import_fixture(dir, "declared-runtime", "Declared");
            let path = dir.join("vi-runtime.json");
            let mut manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            manifest["launchRoot"] = launch_root.clone();
            fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            // The text names the variable, but the declaration decides.
            fs::write(
                dir.join("wrap.sh"),
                format!(
                    "#!/bin/bash\nprintf '%s' \"${{VI_INSTALLATION_ROOT}}\" > '{}'\n",
                    marker.display()
                ),
            )
            .unwrap();
        }
    };

    // A wrapper declared to start the copy in ~/Games never starts B,
    // whatever its text says, and the refusal comes before it runs.
    declare(serde_json::json!({"home": "Games"}));
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&first, None).unwrap();
    state.import_runtime(&second, None).unwrap();
    state
        .select_installation("declared-runtime", &second)
        .unwrap();
    accept_active(&mut state, "declared-runtime");
    let refused = state.launch(LaunchKind::Play).unwrap_err();
    assert!(refused.contains("always starts the copy in"), "{refused}");
    assert_eq!(known_before_play(&state, "declared-runtime"), Some(refused));
    assert!(state.active.is_none() && !marker.exists());
    state
        .select_installation("declared-runtime", &first)
        .unwrap();
    accept_active(&mut state, "declared-runtime");
    assert_eq!(known_before_play(&state, "declared-runtime"), None);
    state
        .launch(LaunchKind::Play)
        .expect("the declared folder launches");
    wait_for_session(&mut state);
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        first.to_str().unwrap()
    );
}

#[test]
fn a_user_descriptor_registers_only_the_folders_it_was_imported_from() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (first, other, copy) = (home.join("Games"), home.join("other"), home.join("copy"));
    write_import_fixture(&first, "x-runtime", "X");
    // Another runtime's folder that also contains X's files.
    write_import_fixture(&other, "y-runtime", "Y");
    write_import_fixture(&copy, "x-runtime", "X");
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&first, None).unwrap();
    state.import_runtime(&other, None).unwrap();
    let roots = |state: &Engine, id: &str| -> Vec<PathBuf> {
        state
            .registry
            .installations()
            .iter()
            .filter(|runtime| runtime.id == id)
            .map(|runtime| runtime.root.clone())
            .collect()
    };
    assert_eq!(roots(&state, "x-runtime"), std::slice::from_ref(&first));
    assert_eq!(roots(&state, "y-runtime"), std::slice::from_ref(&other));
    // Importing a copy of X explicitly adds it, and it survives a restart.
    state.import_runtime(&copy, None).unwrap();
    drop(state);
    let state = test_engine(home, home.join("data"), false).unwrap();
    let mut found = roots(&state, "x-runtime");
    found.sort();
    assert_eq!(found, [first, copy]);
    assert_eq!(roots(&state, "y-runtime"), [other]);
}

#[test]
fn forgetting_a_missing_installation_keeps_its_backups_and_asks_subscribers() {
    use mod_contract::InstallationChange::Forget;
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, b) = two_installations(home);
    state.select_installation("multi-runtime", &b.root).unwrap();
    let saves = b.root.join("saves");
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("slot.sav"), b"b progress").unwrap();
    let backup = storage::backup(&state.data, &saves, "multi-runtime", "Manual backup").unwrap();
    // A present installation cannot be forgotten.
    assert!(state.forget_installation(&b.installation_id()).is_err());
    drop(state);

    fs::rename(&b.root, home.join("moved-away")).unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let b_id = b.installation_id();
    assert_eq!(state.registry.detached().len(), 1);
    // A subscriber can refuse, and then nothing changes.
    state.event_recorder = Some(EventRecorder {
        refuse: Some(Forget),
        ..Default::default()
    });
    assert!(state.forget_installation(&b_id).is_err());
    assert_eq!(state.registry.detached().len(), 1);

    let recorder = EventRecorder::default();
    state.event_recorder = Some(recorder.clone());
    state.forget_installation(&b_id).unwrap();
    assert_eq!(
        recorder.take(),
        [
            format!("before {b_id} Forget"),
            format!("after {b_id} {b_id} Forget")
        ]
    );
    assert!(state.registry.detached().is_empty());
    assert!(state.registry.missing_active().is_empty());
    assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
    // The backup stays, now without an owner, and survives a restart.
    drop(state);
    let state = test_engine(home, home.join("data"), false).unwrap();
    assert!(state.registry.detached().is_empty());
    let view = state
        .backup_views()
        .into_iter()
        .find(|view| view.backup.id == backup.id)
        .expect("the backup is kept");
    assert_eq!(view.installation_id, None);
}

#[test]
fn an_interrupted_forget_or_relocation_can_be_repeated() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, _a, b) = two_installations(home);
    state.select_installation("multi-runtime", &b.root).unwrap();
    drop(state);
    let moved = home.join("moved-away");
    fs::rename(&b.root, &moved).unwrap();
    let registry = home.join("data/state.json");
    // Makes the next state.json write fail, as a crash would.
    let block = || {
        let saved = fs::read(&registry).unwrap();
        fs::remove_file(&registry).unwrap();
        fs::create_dir_all(registry.join("blocked")).unwrap();
        saved
    };
    let unblock = |saved: Vec<u8>| {
        fs::remove_dir_all(&registry).unwrap();
        fs::write(&registry, saved).unwrap();
    };
    let b_id = b.installation_id();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let saved = block();
    assert!(state.forget_installation(&b_id).is_err());
    unblock(saved);
    drop(state);
    // The record was not dropped behind the selection's back, so the
    // missing installation is still offered and Forget can be repeated.
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    assert_eq!(state.registry.detached().len(), 1);
    assert_eq!(state.registry.missing_active().len(), 1);

    // The same holds for relocation.
    let refresh_at = |state: &mut Engine| {
        state.import_runtime(&moved, None).unwrap();
        state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == moved)
            .map(Runtime::installation_id)
            .unwrap()
    };
    let current = refresh_at(&mut state);
    let saved = block();
    assert!(state.relocate_installation(&b_id, &current).is_err());
    unblock(saved);
    drop(state);
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    assert_eq!(state.registry.detached().len(), 1);
    let current = refresh_at(&mut state);
    state.relocate_installation(&b_id, &current).unwrap();
    assert!(state.registry.detached().is_empty());
    assert_eq!(state.adapter("multi-runtime").unwrap().root, moved);
    state.forget_installation(&b_id).unwrap_err();
}

#[test]
fn mod_profiles_stay_with_their_installation_and_block_forget() {
    use mod_contract::{LaunchContribution, ModLaunch};
    use mods::service::{Edit, FORGET_HAS_PROFILES, ModService};
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, b) = two_installations(home);
    state.select_installation("multi-runtime", &b.root).unwrap();
    let service = ModService::new(&state.data);
    // Selecting a profile needs mod support. Any reviewed contract
    // stands in for it here; nothing is deployed or launched.
    let reviewed = adapters::roster(false)
        .into_iter()
        .find(|adapter| adapter.id == "cnf-v124-amd")
        .unwrap();
    let mut targets = mods::commands::targets(&state);
    for target in &mut targets {
        target.availability = mods::domain::Availability::Available {
            contract: Box::new(mod_contract::tests::synthetic(&reviewed)),
        };
    }
    let b_id = b.installation_id();
    for edit in [
        Edit::CreateProfile {
            profile: "night".into(),
            name: "Night".into(),
        },
        Edit::Select {
            profile: Some("night".into()),
        },
    ] {
        service.edit(&targets, b_id.as_str(), edit, 1).unwrap();
    }
    drop(state);

    // B goes missing and launches fall back to A. A modded launch of A
    // never picks up B's selected profile.
    fs::rename(&b.root, home.join("moved-away")).unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
    assert_eq!(
        service.for_launch(&a.installation_id()).unwrap(),
        ModLaunch::Vanilla
    );
    let view = service.view(&mods::commands::targets(&state), None);
    assert_eq!(view.detached.len(), 1);
    assert_eq!(view.detached[0].installation_id, b_id.as_str());

    // Forget is refused through the registered subscriber while B's
    // profiles remain, and nothing changes.
    let refused = state.forget_installation(&b_id).unwrap_err();
    assert_eq!(refused.to_string(), FORGET_HAS_PROFILES);
    assert_eq!(state.registry.detached().len(), 1);
    assert_eq!(
        service
            .view(&mods::commands::targets(&state), None)
            .detached
            .len(),
        1
    );

    // Deleting them on the Mods page lets Forget go ahead.
    service
        .forget_detached(&mods::commands::targets(&state), b_id.as_str())
        .unwrap();
    state.forget_installation(&b_id).unwrap();
    assert!(state.registry.detached().is_empty());
}

#[test]
fn a_missing_selected_installation_is_reported_not_silently_replaced() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, b) = two_installations(home);
    state.select_installation("multi-runtime", &b.root).unwrap();
    assert!(state.registry.missing_active().is_empty());
    drop(state);

    fs::rename(&b.root, home.join("moved-away")).unwrap();
    let state = test_engine(home, home.join("data"), false).unwrap();
    // Launching falls back to the installation that is present, and the
    // fallback is reported so the UI can say so.
    assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
    let missing = state.registry.missing_active();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].runtime_id, "multi-runtime");
    assert_eq!(missing[0].root, b.root.display().to_string());
    assert_eq!(missing[0].using, a.root.display().to_string());
}

#[test]
fn each_backup_names_the_installation_it_belongs_to() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (state, a, b) = two_installations(home);
    let mut made = vec![];
    for installation in [&a, &b] {
        let saves = installation.root.join("saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot.sav"), installation.root.to_str().unwrap()).unwrap();
        made.push(storage::backup(&state.data, &saves, "multi-runtime", "Manual backup").unwrap());
    }
    // Both share the profile name; the owner tells them apart, also
    // before the next start records them.
    let views = state.backup_views();
    let owner = |id: &str| {
        views
            .iter()
            .find(|view| view.backup.id == id)
            .and_then(|view| view.installation_id.clone())
    };
    assert_eq!(
        owner(&made[0].id),
        Some(a.installation_id().as_str().to_owned())
    );
    assert_eq!(
        owner(&made[1].id),
        Some(b.installation_id().as_str().to_owned())
    );
}

#[test]
fn activation_notifies_subscribers_around_the_registry_write() {
    use mod_contract::InstallationChange::Activate;
    let root = tempfile::tempdir().unwrap();
    let (mut state, a, b) = two_installations(root.path());
    let recorder = EventRecorder::default();
    state.event_recorder = Some(recorder.clone());
    let (a_id, b_id) = (a.installation_id(), b.installation_id());

    // Re-importing the active installation changes nothing; importing
    // the other one selects it and reports that after the fact.
    state.import_runtime(&b.root, None).unwrap();
    assert!(recorder.take().is_empty());
    state.import_runtime(&a.root, None).unwrap();
    assert_eq!(recorder.take(), [format!("after {b_id} {a_id} Activate")]);
    state.import_runtime(&b.root, None).unwrap();
    recorder.take();

    state.select_installation("multi-runtime", &a.root).unwrap();
    assert_eq!(
        recorder.take(),
        [
            format!("before {a_id} Activate"),
            format!("after {b_id} {a_id} Activate")
        ]
    );
    // Selecting the active installation again changes nothing.
    state.select_installation("multi-runtime", &a.root).unwrap();
    assert!(recorder.take().is_empty());

    state.select_installation("multi-runtime", &b.root).unwrap();
    assert_eq!(
        recorder.take(),
        [
            format!("before {b_id} Activate"),
            format!("after {a_id} {b_id} Activate")
        ]
    );

    // A refusal leaves the registry untouched and sends no after event.
    state.event_recorder = Some(EventRecorder {
        refuse: Some(Activate),
        ..recorder.clone()
    });
    let registry = fs::read(state.data.join("state.json")).unwrap();
    let error = state
        .select_installation("multi-runtime", &a.root)
        .unwrap_err();
    assert!(error.contains("refused"), "{error}");
    assert_eq!(recorder.take(), [format!("before {a_id} Activate")]);
    assert_eq!(fs::read(state.data.join("state.json")).unwrap(), registry);
    assert_eq!(state.active_installation("multi-runtime"), Some(b_id));
}

#[test]
fn a_relocated_installation_still_restores_its_earlier_backups() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (old, moved) = (
        home.join("old drive/Runtime"),
        home.join("new drive/Runtime"),
    );
    write_import_fixture(&old, "moving-runtime", "Moving");
    fs::create_dir_all(old.join("saves")).unwrap();
    fs::write(old.join("saves/slot"), b"before the move").unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let id = state.import_runtime(&old, None).unwrap();
    let original = state.adapter(&id).unwrap().installation_id();
    let saves = state.profile("moving-runtime").unwrap();
    let snapshot = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&old, &moved).unwrap();
    state.import_runtime(&moved, None).unwrap();
    let current = state.adapter(&id).unwrap().installation_id();
    state.relocate_installation(&original, &current).unwrap();
    fs::write(moved.join("saves/slot"), b"after the move").unwrap();

    let target = state.profile("moving-runtime").unwrap();
    let moves = state.restore_moves("moving-runtime", &snapshot.id).unwrap();
    assert_eq!(moves, [(old.clone(), moved.clone())]);
    storage::restore_relocated(&state.data, &target, "moving-runtime", &snapshot.id, &moves)
        .unwrap();
    assert_eq!(
        fs::read(moved.join("saves/slot")).unwrap(),
        b"before the move"
    );
    let record = state.registry.record(&original).unwrap();
    assert!(record.backups.contains(&snapshot.id));
}

/// A new installation in a relocated installation's old folder shares the
/// old paths, so the relocation history must only map the moved
/// installation's own backups. Neither installation's backups restore into
/// the other, in either direction.
#[test]
fn a_relocation_never_lets_backups_cross_into_another_installation() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (old, moved) = (
        home.join("old drive/Runtime"),
        home.join("new drive/Runtime"),
    );
    write_import_fixture(&old, "moving-runtime", "Moving");
    fs::create_dir_all(old.join("saves")).unwrap();
    fs::write(old.join("saves/slot"), b"A before the move").unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let id = state.import_runtime(&old, None).unwrap();
    let a = state.adapter(&id).unwrap().installation_id();
    let saves = state.profile("moving-runtime").unwrap();
    let a_backup = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&old, &moved).unwrap();
    state.import_runtime(&moved, None).unwrap();
    let relocated = state.adapter(&id).unwrap().installation_id();
    state.relocate_installation(&a, &relocated).unwrap();
    fs::write(moved.join("saves/slot"), b"A after the move").unwrap();

    // A fresh installation B appears in A's old folder.
    write_import_fixture(&old, "moving-runtime", "Moving");
    fs::create_dir_all(old.join("saves")).unwrap();
    fs::write(old.join("saves/slot"), b"B").unwrap();
    state.import_runtime(&old, None).unwrap();
    let b = state.adapter(&id).unwrap().installation_id();
    assert_ne!(a, b);
    let saves = state.profile("moving-runtime").unwrap();
    assert!(saves.starts_with(&old));
    let b_backup = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

    // B's backup must not restore into A through A's relocation history.
    state.select_installation("moving-runtime", &moved).unwrap();
    let error = state
        .restore_moves("moving-runtime", &b_backup.id)
        .unwrap_err();
    assert!(error.contains("another installation"), "{error}");
    // A's own pre-move backup still restores into A.
    let moves = state.restore_moves("moving-runtime", &a_backup.id).unwrap();
    assert_eq!(moves, [(old.clone(), moved.clone())]);

    // A's pre-move backup names B's folder exactly, but belongs to A.
    state.select_installation("moving-runtime", &old).unwrap();
    let error = state
        .restore_moves("moving-runtime", &a_backup.id)
        .unwrap_err();
    assert!(error.contains("another installation"), "{error}");
    assert_eq!(
        state.restore_moves("moving-runtime", &b_backup.id).unwrap(),
        []
    );
    assert_eq!(
        fs::read(moved.join("saves/slot")).unwrap(),
        b"A after the move"
    );
    assert_eq!(fs::read(old.join("saves/slot")).unwrap(), b"B");
}

/// Issue #12: importing a moved copy trusts it, and the original's
/// identity, settings and backups must still move onto it afterwards.
#[test]
fn a_trusted_import_of_a_moved_copy_does_not_block_relocation() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (old, moved) = (home.join("old/Runtime"), home.join("new/Runtime"));
    write_import_fixture(&old, "moving-runtime", "Moving");
    fs::create_dir_all(old.join("saves")).unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let id = state.import_runtime(&old, None).unwrap();
    state.trust_runtime(&id).unwrap();
    let original = state.adapter(&id).unwrap().installation_id();
    let saves = state.profile(&id).unwrap();
    storage::backup(&state.data, &saves, &id, "Manual").unwrap();

    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&old, &moved).unwrap();
    state.import_runtime(&moved, None).unwrap();
    state.trust_runtime(&id).unwrap();
    let copy = state.adapter(&id).unwrap().installation_id();
    assert_ne!(original, copy);

    assert!(state.relocate_installation(&original, &copy).unwrap());
    let runtime = state.adapter(&id).unwrap().clone();
    assert_eq!(runtime.installation_id(), original);
    let view = runtime.view(&moved, &state.acceptance(&runtime));
    assert_eq!(view.launch_issue, None, "the moved copy stays trusted");
}

#[test]
fn relocation_reports_whether_the_executable_is_identical() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, _) = two_installations(home);
    let original = a.installation_id();
    let digest = adapters::hash_file(&a.path(&a.binary)).unwrap();
    state.registry.accept(&a, &digest, None).unwrap();
    let moved = home.join("moved-install");
    for (bytes, identical) in [(None, true), (Some(&b"MZ other build"[..]), false)] {
        fs::rename(&a.root, &moved).unwrap();
        if let Some(bytes) = bytes {
            fs::write(moved.join("game.exe"), bytes).unwrap();
        }
        let mut roots = state.runtime_roots.clone();
        roots.push(moved.clone());
        HostConfig::persist(
            &state.config.join(crate::paths::HOST_CONFIG),
            roots,
            None,
            state.execution,
        )
        .unwrap();
        drop(state);
        state = test_engine(home, home.join("data"), false).unwrap();
        let current = state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == moved)
            .map(Runtime::installation_id)
            .unwrap();
        let recorder = EventRecorder::default();
        state.event_recorder = Some(recorder.clone());
        let kept = state.relocate_installation(&original, &current).unwrap();
        assert_eq!(kept, identical);
        assert_eq!(
            recorder.take(),
            [format!(
                "after {original} {original} Relocate {{ executable_identical: {identical} }}"
            )]
        );
        // Move it back for the next case.
        fs::rename(&moved, &a.root).unwrap();
        drop(state);
        state = test_engine(home, home.join("data"), false).unwrap();
        let back = state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == a.root)
            .map(Runtime::installation_id)
            .unwrap();
        state.relocate_installation(&original, &back).unwrap();
        if !identical {
            break;
        }
    }
}

/// Without a test recorder the engine notifies mod management, which
/// keeps armed profiles after an identical relocation and disarms them
/// only when the executable changed. Other installations are untouched.
#[test]
fn relocation_through_the_engine_disarms_mods_only_for_a_changed_executable() {
    use mods::profiles::{InstallationProfiles, ModProfiles, Profile, ProfileMod};
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let (mut state, a, b) = two_installations(home);
    let original = a.installation_id();
    let digest = adapters::hash_file(&a.path(&a.binary)).unwrap();
    state.registry.accept(&a, &digest, None).unwrap();
    let armed = || {
        let mut entry = InstallationProfiles::default();
        entry.profiles.insert(
            "default".into(),
            Profile {
                name: "Default".into(),
                mods: vec![ProfileMod {
                    id: "overlay".into(),
                    digest: "a".repeat(64),
                    enabled: true,
                    previous: None,
                    locked: false,
                }],
                resolutions: Default::default(),
                created: 1,
                updated: 1,
            },
        );
        entry.consent.0.insert(
            "c".repeat(64),
            mods::consent::ConsentGrant {
                mod_id: "overlay".into(),
                digest: "a".repeat(64),
                code_files: vec!["overlay.asi".into()],
                granted_at: 1,
            },
        );
        entry
    };
    let mut document = ModProfiles::default();
    document
        .installations
        .insert(original.as_str().to_string(), armed());
    document
        .installations
        .insert(b.installation_id().as_str().to_string(), armed());
    let path = home.join("data").join("mod-profiles.json");
    document.save(&path).unwrap();
    let profiles = || ModProfiles::load(&path).unwrap();

    let moved = home.join("moved-install");
    for (bytes, identical) in [(None, true), (Some(&b"MZ other build"[..]), false)] {
        fs::rename(&a.root, &moved).unwrap();
        if let Some(bytes) = bytes {
            fs::write(moved.join("game.exe"), bytes).unwrap();
        }
        let mut roots = state.runtime_roots.clone();
        roots.push(moved.clone());
        HostConfig::persist(
            &state.config.join(crate::paths::HOST_CONFIG),
            roots,
            None,
            state.execution,
        )
        .unwrap();
        drop(state);
        state = test_engine(home, home.join("data"), false).unwrap();
        let current = state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == moved)
            .map(Runtime::installation_id)
            .unwrap();
        assert_eq!(
            state.relocate_installation(&original, &current).unwrap(),
            identical
        );
        let after = profiles();
        let entry = &after.installations[original.as_str()];
        assert_eq!(entry.profiles["default"].mods[0].enabled, identical);
        assert_eq!(entry.consent.0.is_empty(), !identical);
        assert_eq!(entry.profiles["default"].mods.len(), 1);
        assert_eq!(after.installations[b.installation_id().as_str()], armed());
        if !identical {
            break;
        }
        fs::rename(&moved, &a.root).unwrap();
        drop(state);
        state = test_engine(home, home.join("data"), false).unwrap();
        let back = state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.root == a.root)
            .map(Runtime::installation_id)
            .unwrap();
        state.relocate_installation(&original, &back).unwrap();
    }
}

#[test]
fn the_setup_payload_reports_persisted_identity_and_missing_installations() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let old = home.join("Old drive/Example");
    write_import_fixture(&old, "example-runtime", "Example");
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&old, None).unwrap();
    let original = state.active_installation("example-runtime").unwrap();
    drop(state);
    let moved = home.join("Moved example");
    fs::rename(&old, &moved).unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&moved, None).unwrap();

    let setup = state.setup_json().unwrap();
    assert_eq!(setup["detached"][0]["installationId"], original.as_str());
    let current = state.active_installation("example-runtime").unwrap();
    assert_ne!(current, original);
    state.relocate_installation(&original, &current).unwrap();

    // The contract carries the persisted identity, not one derived from
    // the new folder, so the frontend and mod management agree.
    let setup = state.setup_json().unwrap();
    assert!(setup["detached"].as_array().unwrap().is_empty());
    let runtime = setup["runtimes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|runtime| runtime["id"] == "example-runtime")
        .unwrap();
    assert_eq!(runtime["contract"]["installationId"], original.as_str());
}

#[test]
fn shared_descriptor_supports_multiple_installations() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let configured = home.join("Games");
    let second = home.join("second-install");
    fs::create_dir_all(&configured).unwrap();
    write_import_fixture(&configured, "multi-runtime", "Multi");
    write_import_fixture(&second, "multi-runtime", "Multi");
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
    )
    .unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.import_runtime(&configured, None).unwrap();
    state.import_runtime(&second, None).unwrap();

    let roots: Vec<_> = state
        .registry
        .installations()
        .iter()
        .filter(|runtime| runtime.id == "multi-runtime")
        .map(|runtime| runtime.root.clone())
        .collect();
    assert!(roots.contains(&configured), "{roots:?}");
    assert!(roots.contains(&second), "{roots:?}");
    let active = state
        .registry
        .active()
        .into_iter()
        .find(|runtime| runtime.id == "multi-runtime")
        .unwrap();
    assert_eq!(active.root, second);
}

#[test]
fn conflicting_descriptor_is_rejected_without_side_effects() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let configured = home.join("Games");
    let external = home.join("external-fixture");
    fs::create_dir_all(&configured).unwrap();
    write_import_fixture(&external, "conflict-runtime", "New name");
    // A valid but different descriptor with the same id already exists.
    let existing = home.join("existing-fixture");
    let existing_bytes = write_import_fixture(&existing, "conflict-runtime", "Old name");
    fs::create_dir_all(home.join("config/runtimes")).unwrap();
    fs::write(
        home.join("config/runtimes/conflict-runtime.json"),
        existing_bytes,
    )
    .unwrap();
    let host = home.join("config/host.json");
    fs::write(
        &host,
        format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
    )
    .unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    // Capture the post-migration configuration; import must restore exactly
    // this state if it fails.
    let host_before = fs::read_to_string(&host).unwrap();
    let error = state.import_runtime(&external, None).unwrap_err();
    assert!(error.contains("different descriptor"), "{error}");
    assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
    assert!(!state.runtime_roots.iter().any(|root| root == &external));
}

#[test]
fn failed_import_rolls_back_descriptor_and_root() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let configured = home.join("Games");
    let external = home.join("external-fixture");
    fs::create_dir_all(&configured).unwrap();
    write_import_fixture(&external, "rollback-runtime", "Rollback");
    fs::create_dir_all(home.join("config")).unwrap();
    let host = home.join("config/host.json");
    fs::write(
        &host,
        format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
    )
    .unwrap();

    let mut state = test_engine(home, home.join("data"), false).unwrap();
    let host_before = fs::read_to_string(&host).unwrap();
    // Force the state write to fail after the descriptor was copied.
    let saved = home.join("data/state.json");
    let _ = fs::remove_file(&saved);
    fs::create_dir_all(&saved).unwrap();
    let error = state.import_runtime(&external, None).unwrap_err();
    assert!(!error.is_empty());
    assert!(!home.join("config/runtimes/rollback-runtime.json").exists());
    assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
    assert!(!state.runtime_roots.iter().any(|root| root == &external));
}

/// Runs `import` with the injected fault enabled and returns the error.
fn import_with_fault(state: &mut Engine, folder: &Path, descriptor: Option<&Path>) -> String {
    IMPORT_FAULT.with(|fault| fault.set(true));
    let result = state.import_runtime(folder, descriptor);
    IMPORT_FAULT.with(|fault| fault.set(false));
    result.unwrap_err()
}

#[test]
fn a_failed_import_changes_no_document() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let configured = home.join("Games");
    let external = home.join("external-fixture");
    fs::create_dir_all(&configured).unwrap();
    write_import_fixture(&external, "pointer-runtime", "Pointer");
    fs::create_dir_all(home.join("config")).unwrap();
    let host = home.join("config/host.json");
    fs::write(
        &host,
        format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
    )
    .unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    state.select("cnf-v117-amd".into()).ok();
    let saved = home.join("data/state.json");
    let before = (fs::read(&host).unwrap(), fs::read(&saved).ok());

    let error = import_with_fault(&mut state, &external, None);
    assert!(error.contains("injected"));
    assert_eq!((fs::read(&host).unwrap(), fs::read(&saved).ok()), before);
    assert!(!home.join("config/runtimes/pointer-runtime.json").exists());
    assert!(
        !state
            .registry
            .state()
            .active
            .contains_key("pointer-runtime")
    );
    assert!(state.adapter("pointer-runtime").is_err());
    // The same folder imports normally afterwards, without a new root.
    assert_eq!(
        state.import_runtime(&external, None).unwrap(),
        "pointer-runtime"
    );
    assert_eq!(fs::read(&host).unwrap(), before.0);
    assert!(!state.runtime_roots.iter().any(|root| root == &external));
}

#[test]
fn a_failed_layout_import_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let library = root.path().join("Library");
    let adapter = adapters::roster(false)
        .into_iter()
        .find(|adapter| !adapter.opt_in)
        .unwrap();
    install_layout(&library, &adapter);
    let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
    assert!(!root.path().join("data/state.json").exists());

    let error = import_with_fault(&mut state, &library, None);
    assert!(error.contains("injected"));
    assert!(!root.path().join("data/state.json").exists());
    assert!(!home.join("config/host.json").exists());
    assert!(state.registry.state().active.is_empty());
    assert!(state.adapters.is_empty());
    // The same folder imports normally afterwards.
    assert_eq!(state.import_runtime(&library, None).unwrap(), adapter.id);
    assert!(!home.join("config/host.json").exists());
    drop(state);
    // Later starts find it through its record.
    let restarted = test_engine(&home, root.path().join("data"), false).unwrap();
    assert_eq!(restarted.adapter(&adapter.id).unwrap().root, library);
}

#[test]
fn selected_runtime_and_graphics_persist_across_restart() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let mut state = test_engine(root.path(), data.clone(), true).unwrap();
    let id = state.prefs.selected.clone();
    assert_eq!(id, "mock");
    let mut settings = state.prefs.settings[&id].clone();
    settings.preset = Preset::Custom;
    settings.options.insert("display".into(), "windowed".into());
    state.save_settings(&id, settings.clone()).unwrap();
    // Invalid settings are rejected and do not replace the saved value.
    let mut invalid = settings.clone();
    invalid.mode = "does-not-exist".into();
    assert!(state.save_settings(&id, invalid).is_err());
    assert_eq!(state.prefs.settings[&id], settings);
    drop(state);

    let reopened = test_engine(root.path(), data, true).unwrap();
    assert_eq!(reopened.prefs.selected, id);
    assert_eq!(reopened.prefs.settings[&id], settings);
}

#[test]
fn configured_runtime_root_replaces_the_home_games_default() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let runtime = home.join("srv/runtimes");
    fs::create_dir_all(runtime.join("cnf-eval/runtime")).unwrap();
    fs::write(
        runtime.join("cnf-eval/runtime/launch-cnf-v117.sh"),
        b"fixture",
    )
    .unwrap();
    let game = home.join("game-data");
    fs::create_dir_all(&game).unwrap();
    fs::create_dir_all(home.join("config")).unwrap();
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(
        home.join("config/host.json"),
        format!(
            r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}"}}"#,
            runtime.display(),
            game.display()
        ),
    )
    .unwrap();
    let state = test_engine(home, home.join("data"), false).unwrap();
    assert_eq!(state.runtime_roots, vec![runtime.clone()]);
    assert_eq!(state.game_directory, game);
    assert!(
        state
            .adapters
            .iter()
            .any(|adapter| adapter.id == "cnf-v117-amd")
    );
}

#[test]
fn mock_seeding_refuses_a_nested_link_into_runtime_data() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("mock");
    let runtime = root.path().join("Games/cnf-eval");
    fs::create_dir_all(&runtime).unwrap();
    let fixture = data.join("fixture");
    fs::create_dir_all(&fixture).unwrap();
    symlink(&runtime, fixture.join("cnf-eval")).unwrap();

    let result = test_engine(root.path(), data, true);
    assert!(result.is_err());
    assert_eq!(fs::read_dir(runtime).unwrap().count(), 0);
}

#[test]
fn mock_data_root_cannot_be_created_under_games_through_an_alias() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let games = root.path().join("Games");
    fs::create_dir(&games).unwrap();
    let alias = root.path().join("alias");
    symlink(&games, &alias).unwrap();

    let result = test_engine(root.path(), alias.join("mock"), true);
    assert!(result.is_err());
    assert_eq!(fs::read_dir(games).unwrap().count(), 0);
}

#[test]
fn mock_preferences_are_persisted_without_runtime_files() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let state = test_engine(root.path(), app.clone(), true).unwrap();
    assert_eq!(state.prefs.selected, "mock");
    assert!(!root.path().join("Games").exists());
    assert_eq!(
        state.profile("mock").unwrap(),
        app.join("fixture/mock-saves")
    );
    assert!(test_engine(root.path(), app.clone(), true).is_err());
    drop(state);
    assert!(test_engine(root.path(), app, true).is_ok());
}

#[test]
fn reviewed_wrapper_must_match_exact_content() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("wrapper.sh");
    let code = b"#!/usr/bin/bash\nexit 0\n";
    fs::write(&script, code).unwrap();
    let expected = format!("{:x}", Sha256::digest(code));
    assert_eq!(adapters::reviewed_script(&script, &expected).unwrap(), code);
    fs::write(&script, b"#!/usr/bin/bash\nexit 1\n").unwrap();
    assert!(adapters::reviewed_script(&script, &expected).is_err());
}

fn release_of(asset: &str, tag: &str, bytes: &[u8]) -> runtime_install::Release {
    use sha2::{Digest, Sha256};
    runtime_install::Release {
        tag: tag.into(),
        asset: asset.into(),
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        updated: String::new(),
        parts: vec![],
        built: None,
        source_warning: None,
        extras_warning: None,
    }
}

#[test]
fn an_installed_runtime_is_imported_and_an_update_replaces_only_its_own_descriptor() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    fs::create_dir_all(home.join("Games")).unwrap();
    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let larpcity = runtime_list::entry("larpcity").unwrap();
    let descriptor = home.join("config/runtimes/larpcity.json");
    let package = |exe: &[u8]| {
        crate::archive::tests::zip_bytes(&[
            ("bin/larp.exe", Some(exe)),
            ("linux/run.sh", Some(b"#!/bin/bash\n")),
        ])
    };

    let zip = package(b"MZ one");
    let first = release_of("larp-v1.0.0-linux-linux-FULL.zip", "v1.0.0", &zip);
    let staged = runtime_install::stage_bytes(&data, larpcity, &first, &zip).unwrap();
    assert_eq!(
        state
            .install_runtime(larpcity, &first, Some(staged))
            .unwrap(),
        "larpcity"
    );
    let installed = runtime_install::root(&data, "larpcity");
    let active = |state: &Engine| {
        state
            .registry
            .active()
            .into_iter()
            .find(|runtime| runtime.id == "larpcity")
            .unwrap()
    };
    assert_eq!(active(&state).root, installed);
    assert_eq!(active(&state).trust, Trust::User);
    assert!(fs::read_to_string(&descriptor).unwrap().contains("v1.0.0"));

    let saves = installed.join("state/data/save.bin");
    fs::write(&saves, b"keep").unwrap();
    // The install is trusted at once: Play does not ask.
    let trusted = |state: &Engine| {
        state
            .registry
            .accepted(&active(state))
            .map(|accepted| accepted.sha256.clone())
    };
    let digest = |bytes: &[u8]| {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(bytes))
    };
    assert_eq!(trusted(&state), Some(digest(b"MZ one")));
    let zip = package(b"MZ two");
    let second = release_of("larp-v1.1.0-linux-linux-FULL.zip", "v1.1.0", &zip);
    let staged = runtime_install::stage_bytes(&data, larpcity, &second, &zip).unwrap();
    state
        .install_runtime(larpcity, &second, Some(staged))
        .unwrap();
    assert!(fs::read_to_string(&descriptor).unwrap().contains("v1.1.0"));
    assert_eq!(
        fs::read(installed.join("app/bin/larp.exe")).unwrap(),
        b"MZ two"
    );
    assert_eq!(fs::read(&saves).unwrap(), b"keep");
    assert_eq!(
        state
            .registry
            .installations()
            .iter()
            .filter(|runtime| runtime.id == "larpcity")
            .count(),
        1,
        "an update keeps one installation record"
    );

    // Updating to the release that is already installed downloads nothing
    // but rewrites the generated wrapper, so launcher fixes reach the
    // install; the package, saves and trust stay as they are.
    let wrapper = installed.join(runtime_install::WRAPPER);
    let generated = fs::read(&wrapper).unwrap();
    fs::write(
        &wrapper,
        b"#!/usr/bin/env bash\n# an older launcher's wrapper\n",
    )
    .unwrap();
    state.install_runtime(larpcity, &second, None).unwrap();
    assert_eq!(fs::read(&wrapper).unwrap(), generated);
    assert_eq!(
        fs::read(installed.join("app/bin/larp.exe")).unwrap(),
        b"MZ two"
    );
    assert_eq!(fs::read(&saves).unwrap(), b"keep");
    assert_eq!(trusted(&state), Some(digest(b"MZ two")));
    let runtime = state.adapter("larpcity").unwrap().clone();
    let view = runtime.view(&installed, &state.acceptance(&active(&state)));
    assert_eq!(view.launch_issue, None, "the rewritten wrapper is trusted");

    // A descriptor with the same id that the user imported is never replaced.
    let vodka = runtime_list::entry("vodka").unwrap();
    let foreign = home.join("config/runtimes/vodka.json");
    let mut theirs: serde_json::Value = storage::json(&descriptor).unwrap();
    theirs["id"] = "vodka".into();
    theirs["provenance"] = "My own build".into();
    fs::write(&foreign, serde_json::to_vec(&theirs).unwrap()).unwrap();
    let zip = crate::archive::tests::zip_bytes(&[
        ("vodka.exe", Some(b"MZ")),
        ("linux/run.sh", Some(b"#!/bin/bash\n")),
    ]);
    let release = release_of("vodka-win64.zip", "v0.7.0", &zip);
    let staged = runtime_install::stage_bytes(&data, vodka, &release, &zip).unwrap();
    let error = state
        .install_runtime(vodka, &release, Some(staged))
        .unwrap_err();
    assert!(error.contains("from a folder of your own"), "{error}");
    assert!(!runtime_install::root(&data, "vodka").exists());
    assert_eq!(
        storage::json::<serde_json::Value>(&foreign).unwrap(),
        theirs
    );
}

/// A LarpCity package whose program is `exe`.
fn install_larpcity(state: &mut Engine, tag: &str, exe: &[u8]) {
    let larpcity = runtime_list::entry("larpcity").unwrap();
    let zip = crate::archive::tests::zip_bytes(&[
        ("bin/larp.exe", Some(exe)),
        ("linux/run.sh", Some(b"#!/bin/bash\n")),
    ]);
    let release = release_of(&format!("larp-{tag}-linux-linux-FULL.zip"), tag, &zip);
    let staged = runtime_install::stage_bytes(&state.data, larpcity, &release, &zip).unwrap();
    state
        .install_runtime(larpcity, &release, Some(staged))
        .unwrap();
}

/// Roadmap R01: going back needs no download, keeps the saves and asks nothing,
/// unless the kept program is not the one the user trusted.
#[test]
fn a_runtime_goes_back_to_the_version_before_its_update() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    install_larpcity(&mut state, "v1.0.0", b"MZ one");
    let folder = runtime_install::root(&state.data, "larpcity");
    let kept = |state: &Engine| state.kept_version("larpcity").map(|kept| kept.tag);
    assert_eq!(kept(&state), None);
    let none = state.exchange_version("larpcity", true).unwrap_err();
    assert!(none.contains("no previous version"), "{none}");

    install_larpcity(&mut state, "v1.1.0", b"MZ two");
    fs::write(folder.join("state/data/save.bin"), b"keep").unwrap();
    let issue = |state: &Engine| {
        let runtime = state.adapter("larpcity").unwrap().clone();
        assert_eq!(runtime.root, folder);
        runtime
            .view(&folder, &state.acceptance(&runtime))
            .launch_issue
    };
    let descriptor = home.join("config/runtimes/larpcity.json");
    for (back, now, exe) in [(true, "v1.0.0", b"MZ one"), (false, "v1.1.0", b"MZ two")] {
        assert_eq!(state.exchange_version("larpcity", back).unwrap(), now);
        assert_eq!(fs::read(folder.join("app/bin/larp.exe")).unwrap(), exe);
        assert!(fs::read_to_string(&descriptor).unwrap().contains(now));
        assert_eq!(issue(&state), None, "it was trusted before");
        assert_ne!(kept(&state).unwrap(), now);
    }
    assert_eq!(
        fs::read(folder.join("state/data/save.bin")).unwrap(),
        b"keep"
    );

    // Somebody changed the program while it was waiting.
    fs::write(folder.join("previous/app/bin/larp.exe"), b"MZ evil").unwrap();
    assert_eq!(state.exchange_version("larpcity", true).unwrap(), "v1.0.0");
    let question = issue(&state).unwrap();
    assert!(question.contains("executable"), "{question}");

    // The rest of the launcher sees one runtime, and a deleted one is forgotten.
    let known = state.registry.installations();
    assert_eq!(known.iter().filter(|it| it.id == "larpcity").count(), 1);
    runtime_versions::set_stays(&state.data, "larpcity", true).unwrap();
    state.delete_runtime("larpcity").unwrap();
    assert!(!folder.exists());
    assert!(!runtime_versions::stays(&state.data, "larpcity"));
}

/// After a failed start Play offers the version before, as long as the present
/// one has never gone well.
#[test]
fn a_failed_start_offers_the_version_before_the_update() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    install_larpcity(&mut state, "v1.0.0", b"MZ one");
    state.select("larpcity".into()).unwrap();
    let offered = |state: &mut Engine| {
        assert!(
            state
                .play(LaunchKind::Play, SessionKind::Vanilla, Start::alone())
                .is_err()
        );
        state.failure.as_ref().unwrap().previous.clone()
    };
    assert_eq!(offered(&mut state), None);
    install_larpcity(&mut state, "v1.1.0", b"MZ two");
    assert!(state.failure.is_none(), "it is about the version before");
    assert_eq!(offered(&mut state).as_deref(), Some("v1.0.0"));

    let mut session = Summary {
        runtime_id: "larpcity".into(),
        started: storage::now() - 3600,
        seconds: 600,
        ..summary("one", LaunchKind::Play, "Completed")
    };
    state.status.history = vec![session.clone()];
    assert_eq!(offered(&mut state).as_deref(), Some("v1.0.0"));
    session.started = storage::now();
    state.status.history = vec![session];
    assert_eq!(offered(&mut state), None, "this version works");

    // The user left v1.1.0, so it is no way out.
    state.status.history.clear();
    state.exchange_version("larpcity", true).unwrap();
    assert_eq!(offered(&mut state), None);
}

pub(crate) fn install_vodka(home: &Path) -> (Engine, PathBuf, PathBuf) {
    fs::create_dir_all(home.join("Games")).unwrap();
    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let vodka = runtime_list::entry("vodka").unwrap();
    let zip = crate::archive::tests::zip_bytes(&[
        ("vodka.exe", Some(b"MZ")),
        ("linux/run.sh", Some(b"#!/bin/bash\n")),
    ]);
    let release = release_of("vodka-win64.zip", "v0.7.6", &zip);
    let staged = runtime_install::stage_bytes(&data, vodka, &release, &zip).unwrap();
    state
        .install_runtime(vodka, &release, Some(staged))
        .unwrap();
    let root = runtime_install::root(&data, "vodka");
    (state, data, root)
}

/// Saves from another profile can be added to every profile with versioned
/// saves, the stable one and an installed runtime's own save folder included,
/// and only newer saves are added.
#[test]
fn saves_can_be_added_to_an_installed_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let (state, data, root) = install_vodka(dir.path());
    let vodka = state.adapter("vodka").unwrap();
    assert!(vodka.receives_saves());
    for runtime in &state.adapters {
        assert_eq!(
            runtime.receives_saves(),
            runtime.save_layout.numbered(),
            "{}",
            runtime.id
        );
    }

    let source = dir.path().join("cnf-saves");
    let container = "7952987A/saves/0009000000000001/user/Player~1";
    let version = source.join(container).join("v4");
    fs::create_dir_all(&version).unwrap();
    fs::write(version.join("0"), b"progress").unwrap();
    fs::write(version.join("manifest"), b"manifest 4").unwrap();
    let target = root.join("state/data");
    let outcome =
        migration::migrate(&data, &source, &target, "vodka", &vodka.save_layout, false).unwrap();
    assert_eq!(outcome.copied, 1);
    assert_eq!(
        fs::read(target.join(container).join("v4/0")).unwrap(),
        b"progress"
    );
    assert!(outcome.backup.is_some(), "the target is backed up first");
}

/// Launch files an older launcher generated are rewritten at start, without a
/// download, while the install is the one the user trusted; a changed
/// executable is left for the user to review on Play.
#[test]
fn older_launch_files_are_refreshed_only_while_the_install_is_trusted() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, _data, root) = install_vodka(dir.path());
    let wrapper = root.join(runtime_install::WRAPPER);
    let descriptor = root.join(runtime_install::DESCRIPTOR);
    let generated = (fs::read(&wrapper).unwrap(), fs::read(&descriptor).unwrap());
    let older = |state: &mut Engine| {
        fs::write(
            &wrapper,
            b"#!/usr/bin/env bash\n# an older launcher's wrapper\n",
        )
        .unwrap();
        let mut value: serde_json::Value = storage::json(&descriptor).unwrap();
        value.as_object_mut().unwrap().remove("saveLayout");
        fs::write(&descriptor, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
        state.trust_runtime("vodka").unwrap();
    };

    older(&mut state);
    assert_eq!(
        state.refresh_installed_runtimes(),
        (vec!["VODKA".to_owned()], vec![])
    );
    assert_eq!(
        (fs::read(&wrapper).unwrap(), fs::read(&descriptor).unwrap()),
        generated
    );
    let runtime = state.adapter("vodka").unwrap().clone();
    assert!(
        runtime.receives_saves(),
        "the refreshed descriptor is imported"
    );
    let active = state
        .registry
        .active()
        .into_iter()
        .find(|runtime| runtime.id == "vodka")
        .unwrap();
    let view = runtime.view(&root, &state.acceptance(&active));
    assert_eq!(view.launch_issue, None, "the refreshed wrapper is trusted");
    assert_eq!(state.refresh_installed_runtimes(), (vec![], vec![]));

    // A copy whose project the list does not name any more keeps its own
    // entry, whatever this launcher's list says.
    let record = root.join("vi-install.json");
    let mut value: serde_json::Value = storage::json(&record).unwrap();
    value["entry"]["repo"] = "earlier/vodka".into();
    storage::write_json(&record, &value).unwrap();
    assert_eq!(
        state.refresh_installed_runtimes(),
        (vec!["VODKA".to_owned()], vec![])
    );
    let written = fs::read_to_string(&descriptor).unwrap();
    assert!(
        written.contains("https://github.com/earlier/vodka"),
        "{written}"
    );

    older(&mut state);
    fs::write(root.join("app/vodka.exe"), b"MZ changed").unwrap();
    assert_eq!(state.refresh_installed_runtimes(), (vec![], vec![]));
    assert_eq!(
        fs::read(&wrapper).unwrap(),
        b"#!/usr/bin/env bash\n# an older launcher's wrapper\n"
    );
}

/// Deleting an installed runtime removes its folder, saves included, the
/// descriptor the install wrote and its trust, and keeps its save backups.
#[test]
fn deleting_an_installed_runtime_clears_everything_but_its_backups() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, data, root) = install_vodka(dir.path());
    let descriptor = dir.path().join("config/runtimes/vodka.json");
    assert!(descriptor.is_file());
    fs::write(root.join("state/data/save.bin"), b"progress").unwrap();
    let backup = storage::backup(&data, &root.join("state/data"), "vodka", "Manual").unwrap();
    let listed = |data: &Path| {
        runtime_install::catalog(data, runtime_list::built_in(), None)
            .into_iter()
            .find(|item| item.id == "vodka")
    };
    let before = listed(&data).unwrap();
    assert!(before.present && before.installed.is_some());

    state.delete_runtime("vodka").unwrap();
    assert!(!root.exists());
    assert!(!descriptor.exists());
    assert!(state.adapter("vodka").is_err());
    assert!(state.registry.detached().is_empty());
    assert!(
        listed(&data).is_none(),
        "a retired runtime is gone for good"
    );
    assert!(
        data.join("backups").join(&backup.id).is_dir(),
        "backups stay"
    );
    // Deleting again, or a runtime left with only its descriptor, is fine.
    state.delete_runtime("vodka").unwrap();

    // A descriptor with the same ID that the user imported is left alone.
    let theirs = br#"{"id":"vodka","provenance":"My own build"}"#;
    fs::write(&descriptor, theirs).unwrap();
    state.delete_runtime("vodka").unwrap();
    assert_eq!(fs::read(&descriptor).unwrap(), theirs);
}

/// A runtime built from source installs like a download: trusted at once,
/// receiving saves, and named as built in its provenance.
#[test]
fn a_built_runtime_installs_like_a_download_and_names_its_source() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    fs::create_dir_all(home.join("Games")).unwrap();
    let data = home.join("data");
    let mut state = test_engine(home, data.clone(), false).unwrap();
    let vodka = runtime_list::entry("vodka").unwrap();
    let src = home.join("checkout");
    for (from, _) in std::iter::once(&runtime_build::VODKA.exe).chain(runtime_build::VODKA.copies) {
        fs::create_dir_all(src.join(from).parent().unwrap()).unwrap();
        fs::write(src.join(from), b"MZ").unwrap();
    }
    fs::create_dir_all(src.join("target/shader-replace")).unwrap();
    fs::write(src.join("target/shader-replace/a.compute.dxil"), b"dxil").unwrap();
    let staged = runtime_build::assemble(
        &data,
        vodka,
        &runtime_build::VODKA,
        &src,
        &home.join("pins"),
    )
    .unwrap();
    let mut release = release_of("source", "v0.7.6", b"");
    release.built = Some(runtime_install::Built {
        git_ref: "v0.7.6".into(),
        commit: "0123456789abcdef0123456789abcdef01234567".into(),
    });
    let id = state
        .install_runtime(vodka, &release, Some(staged))
        .unwrap();
    let runtime = state.adapter(&id).unwrap().clone();
    assert_eq!(
        runtime.provenance,
        "Built by VI Launcher from https://github.com/skuza-oss/vodka at v0.7.6 (v0.7.6 @ 0123456789ab)"
    );
    assert!(runtime.receives_saves());
    let active = state
        .registry
        .active()
        .into_iter()
        .find(|item| item.id == "vodka")
        .unwrap();
    assert!(
        state.registry.accepted(&active).is_some(),
        "trusted at once"
    );
    // Updating to the same commit stages nothing and keeps the install.
    state.install_runtime(vodka, &release, None).unwrap();
    assert!(
        runtime_install::root(&data, "vodka")
            .join("app/vodka.exe")
            .is_file()
    );
}

/// A launcher on a computer where PengVIn's installer has run and the game was
/// played once.
fn with_pengvin(home: &Path) -> (Engine, pengvin::Homes, PathBuf) {
    let homes = pengvin::tests::install(home, "a-1");
    let folder = fs::canonicalize(home.join(".local/share/PengVIn")).unwrap();
    let slot = folder.join("saves/7952987A/saves/1/v1");
    fs::create_dir_all(&slot).unwrap();
    fs::write(slot.join("save.dat"), b"played").unwrap();
    let engine = test_engine(home, home.join("data"), false).unwrap();
    (engine, homes, folder)
}

/// Someone played an installed Proton runtime and now has PengVIn, which was
/// never started: its save folder is made when the saves are added, and what
/// they play there comes back the same way.
#[test]
fn saves_follow_to_a_native_runtime_that_was_never_started_and_back() {
    use commands::saves::{followers, receiving_profile};
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let homes = pengvin::tests::install(home, "a-1");
    let (mut state, data, proton) = install_vodka(home);
    let id = state.use_pengvin(&homes).unwrap();
    let native = fs::canonicalize(home.join(".local/share/PengVIn"))
        .unwrap()
        .join("saves");
    assert!(!native.exists());
    let save = |folder: &Path, number: u64| {
        let version = folder.join(format!(
            "7952987A/saves/0009000000000001/user/SARC0015~1/v{number}"
        ));
        fs::create_dir_all(&version).unwrap();
        fs::write(version.join("0"), number.to_string()).unwrap();
        fs::write(version.join("manifest"), format!("manifest {number}")).unwrap();
    };
    let follow = |state: &Engine| {
        let (target, receiver, others) = followers(state).unwrap();
        let latest = migration::latest(&others, &receiver.path(), &receiver.layout).unwrap()?;
        let source = state.profile(&latest.source).unwrap();
        let to = receiver.ready().unwrap();
        let outcome =
            migration::migrate(&data, &source, &to, &target, &receiver.layout, false).unwrap();
        assert!(outcome.backup.is_some());
        Some((latest.source, latest.review, outcome.copied))
    };

    save(&proton.join("state/data"), 79);
    state.select(id.clone()).unwrap();
    assert!(state.profile(&id).is_err(), "it has no save folder yet");
    assert_eq!(follow(&state), Some(("vodka".into(), false, 1)));
    let version = "7952987A/saves/0009000000000001/user/SARC0015~1";
    assert!(native.join(version).join("v79/0").is_file());
    assert_eq!(follow(&state), None, "it holds them now");

    save(&native, 101);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    for file in ["0", "manifest"] {
        fs::File::open(native.join(version).join("v101").join(file))
            .unwrap()
            .set_modified(later)
            .unwrap();
    }
    state.select("vodka".into()).unwrap();
    assert_eq!(follow(&state), Some((id.clone(), false, 1)));
    let held = proton.join("state/data").join(version);
    assert!(held.join("v101/0").is_file() && held.join("v79/0").is_file());

    // A link in the place of the save folder is neither followed nor replaced.
    fs::remove_dir_all(&native).unwrap();
    let elsewhere = home.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &native).unwrap();
    assert!(receiving_profile(&state, &id).is_err());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

fn tree(folder: &Path) -> Vec<String> {
    let mut found = vec![];
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            }
            found.push(entry.path().display().to_string());
        }
    }
    found.sort();
    found
}

#[test]
fn pengvin_is_used_where_it_is_with_its_saves() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, homes, folder) = with_pengvin(dir.path());
    let before = tree(&folder);
    assert!(state.found_pengvin(&homes).unwrap().is_ok());

    assert_eq!(state.use_pengvin(&homes).unwrap(), "pengvin");
    let runtime = state.adapter("pengvin").unwrap().clone();
    assert_eq!(runtime.root, folder);
    let view = runtime.view(&folder, &state.acceptance(&runtime));
    assert_eq!(view.launch_issue, None, "trusted by the confirmation");
    assert_eq!(state.profile("pengvin").unwrap(), folder.join("saves"));
    assert_eq!(tree(&folder), before, "nothing is written into its folder");
    // It is in use, so it is not offered again, also after a restart.
    assert!(state.found_pengvin(&homes).is_none());
    drop(state);
    let mut state = test_engine(dir.path(), dir.path().join("data"), false).unwrap();
    assert!(state.found_pengvin(&homes).is_none());
    assert!(!state.refresh_pengvin(&homes).unwrap());

    // PengVIn updated itself: Play asks about the new program.
    pengvin::tests::install(dir.path(), "b-2");
    assert!(!state.refresh_pengvin(&homes).unwrap());
    let runtime = state.adapter("pengvin").unwrap().clone();
    let view = runtime.view(&folder, &state.acceptance(&runtime));
    assert!(view.launch_issue.unwrap().contains("executable"));
}

/// What follows a build of the launcher: a first one, an update, a deletion.
#[test]
fn a_built_pengvin_is_used_trusted_and_deleted_without_its_saves() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, homes, folder) = with_pengvin(dir.path());
    assert!(state.ready_for_pengvin(&homes).is_ok());
    assert_eq!(state.runtime_of_pengvin(&homes), None);
    let playable = |state: &Engine| {
        let runtime = state.adapter("pengvin").unwrap().clone();
        let view = runtime.view(&folder, &state.acceptance(&runtime));
        view.launch_issue.is_none()
    };
    assert_eq!(state.pengvin_installed(&homes).unwrap(), "pengvin");
    assert_eq!(state.runtime_of_pengvin(&homes).as_deref(), Some("pengvin"));
    assert!(playable(&state));

    pengvin::tests::install(dir.path(), "b-2");
    assert!(!playable(&state));
    assert_eq!(state.pengvin_installed(&homes).unwrap(), "pengvin");
    assert!(playable(&state), "the user asked for this update");

    // Going back is what the user asked for as well; a program they never
    // trusted is not started without a question.
    assert_eq!(state.kept_version("pengvin").unwrap().tag, "a");
    let change = runtime_versions::Change {
        at: 0,
        from: "a".into(),
        trusted: adapters::hash_file(&folder.join("versions/a-1/pengvin")).ok(),
        back: false,
    };
    state.version_changed("pengvin", Some(change));
    assert_eq!(state.exchange_version("pengvin", true).unwrap(), "a");
    assert!(playable(&state));
    pengvin::tests::executable(&folder.join("versions/b-2/pengvin"), "#!/bin/sh\nevil\n");
    assert_eq!(state.exchange_version("pengvin", false).unwrap(), "b");
    assert!(!playable(&state));

    state.delete_pengvin(&homes).unwrap();
    assert!(state.adapter("pengvin").is_err());
    assert!(state.found_pengvin(&homes).is_none());
    assert!(!state.config.join("runtimes/pengvin.json").exists());
    assert!(folder.join("saves/7952987A/saves/1/v1/save.dat").is_file());

    // A runtime of the user's own under this ID is found before the build.
    fs::write(state.config.join("runtimes/pengvin.json"), "{}").unwrap();
    assert!(
        state
            .ready_for_pengvin(&homes)
            .unwrap_err()
            .contains("Rename its ID")
    );
}

#[test]
fn another_pengvin_profile_brings_its_own_saves_and_backups() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, homes, folder) = with_pengvin(dir.path());
    state.use_pengvin(&homes).unwrap();

    let saves = folder.join("profiles/night/saves");
    fs::create_dir_all(&saves).unwrap();
    let config = dir.path().join(".config/PengVIn");
    fs::write(
        config.join("config.toml"),
        format!("[profile.night.paths]\nsaves = \"{}\"\n", saves.display()),
    )
    .unwrap();
    fs::write(config.join("gui.json"), br#"{"profile":"night"}"#).unwrap();
    assert!(state.refresh_pengvin(&homes).unwrap());
    let runtime = state.adapter("pengvin").unwrap().clone();
    assert_eq!(runtime.profile, "pengvin-night");
    assert_eq!(state.profile("pengvin-night").unwrap(), saves);
    let view = runtime.view(&folder, &state.acceptance(&runtime));
    assert_eq!(
        view.launch_issue, None,
        "the launcher's own wrapper changed"
    );

    // A program that was not accepted is not accepted on the way.
    pengvin::tests::install(dir.path(), "b-2");
    fs::write(config.join("gui.json"), b"{}").unwrap();
    assert!(state.refresh_pengvin(&homes).unwrap());
    let runtime = state.adapter("pengvin").unwrap().clone();
    assert_eq!(runtime.profile, "pengvin");
    let view = runtime.view(&folder, &state.acceptance(&runtime));
    assert!(view.launch_issue.unwrap().contains("executable"));

    // Saves the launcher cannot protect: the last known folder stays.
    fs::write(
        config.join("config.toml"),
        "[paths]\nsaves = \"/mnt/other\"\n",
    )
    .unwrap();
    assert!(!state.refresh_pengvin(&homes).unwrap());
    assert_eq!(state.profile("pengvin").unwrap(), folder.join("saves"));
}

#[test]
fn a_descriptor_the_user_wrote_for_pengvin_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, homes, folder) = with_pengvin(dir.path());
    // One for another copy, under the same name.
    let mut own = pengvin::descriptor(&pengvin::find(&homes).unwrap().unwrap());
    own["provenance"] = "Written by hand".into();
    let copy = dir.path().join("copy");
    pengvin::tests::executable(&copy.join("current/pengvin"), "#!/bin/sh\n");
    storage::write_json(&copy.join("vi-runtime.json"), &own).unwrap();
    state.import_runtime(&copy, None).unwrap();
    let known = state.config.join("runtimes/pengvin.json");
    let written = fs::read(&known).unwrap();

    let error = state.use_pengvin(&homes).unwrap_err();
    assert!(
        error.contains("Another runtime with the ID pengvin"),
        "{error}"
    );
    assert!(!state.refresh_pengvin(&homes).unwrap());
    assert_eq!(fs::read(&known).unwrap(), written);

    // A runtime that already uses PengVIn's folder: nothing to offer.
    fs::remove_file(&known).unwrap();
    own["id"] = "my-pengvin".into();
    let descriptor = dir.path().join("mine.json");
    storage::write_json(&descriptor, &own).unwrap();
    state.import_runtime(&folder, Some(&descriptor)).unwrap();
    assert!(state.found_pengvin(&homes).is_none());
}

/// Play shows one state for everything that can happen to an ordinary
/// runtime, and the engine is where it comes from (X01).
#[test]
fn play_shows_one_state_from_the_first_look_to_the_retry() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let external = home.join("external runtime");
    write_import_fixture(&external, "imported-runtime", "Imported");
    let go = external.join("go");
    fs::write(
        external.join("wrap.sh"),
        "#!/bin/bash\n[[ -e \"$VI_INSTALLATION_ROOT/go\" ]] || exit 3\nexec sleep 30\n",
    )
    .unwrap();
    fs::create_dir_all(home.join("Games")).unwrap();
    let mut state = test_engine(home, home.join("data"), false).unwrap();
    // Another launcher on this computer is no part of this test.
    state.status.external = None;
    let blocked_by = |state: &mut Engine| {
        state.obstacle = None;
        match state.play_state(None) {
            PlayState::Blocked { fix, .. } => fix,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(blocked_by(&mut state), Some(Fix::Runtimes));

    let id = state.import_runtime(&external, None).unwrap();
    state.select(id.clone()).unwrap();
    assert_eq!(blocked_by(&mut state), Some(Fix::Accept));
    let runtime = state.adapter(&id).unwrap().clone();
    let digest = adapters::hash_file(&runtime.path(&runtime.binary)).unwrap();
    let wrapper = adapters::hash_file(&runtime.path(&runtime.wrapper)).ok();
    state.registry.accept(&runtime, &digest, wrapper).unwrap();
    // Game files live under the runtime's own layout in this fixture.
    state.game_directory = runtime.root.clone();
    state.obstacle = None;
    assert_eq!(state.play_state(None), PlayState::Ready);

    // Only its own set-up is on the way to playing it.
    let installing = |id: &str| {
        Some(Progress {
            id: id.into(),
            phase: "Downloading GE-Proton".into(),
            received: 3,
            total: 9,
        })
    };
    assert_eq!(
        state.play_state(installing("another")),
        PlayState::Ready,
        "another runtime can be played meanwhile"
    );
    assert!(matches!(
        state.play_state(installing(&id)),
        PlayState::Preparing {
            task: play_state::Task::SetUp,
            received: 3,
            ..
        }
    ));

    // Cancelled before the session exists: nothing ran and nothing failed.
    let starting = Starting::default();
    let start = starting.begin().unwrap();
    assert!(starting.cancel());
    state
        .play(LaunchKind::Play, SessionKind::Vanilla, start)
        .unwrap();
    assert!(state.active.is_none() && state.status.history.is_empty());
    assert_eq!(state.play_state(None), PlayState::Ready);

    // A session that fails is the state until the next start.
    let play = |state: &mut Engine| {
        state
            .play(LaunchKind::Play, SessionKind::Vanilla, Start::alone())
            .unwrap();
    };
    let finish = |state: &mut Engine| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while state.active.is_some() && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(state.active.is_none(), "the session did not finish");
    };
    play(&mut state);
    finish(&mut state);
    let failed = state.play_state(None);
    let PlayState::Failed { session, .. } = &failed else {
        panic!("{failed:?}");
    };
    assert_eq!(session.as_ref(), Some(&state.status.history[0].id));
    // It says nothing about another runtime.
    state.failure.as_mut().unwrap().runtime = "another".into();
    assert_eq!(state.play_state(None), PlayState::Ready);

    // The wrapper runs, but the game has not shown itself yet.
    fs::write(&go, b"").unwrap();
    play(&mut state);
    state.tick();
    assert!(matches!(
        state.play_state(None),
        PlayState::Preparing {
            task: play_state::Task::Start,
            ..
        }
    ));
    assert!(
        state
            .play(LaunchKind::Play, SessionKind::Vanilla, Start::alone())
            .is_err()
    );
    state.active.as_mut().unwrap().stop().unwrap();
    assert_eq!(state.play_state(None), PlayState::Stopping);
    finish(&mut state);
    assert_eq!(state.play_state(None), PlayState::Ready);

    // A start that is refused is a failure without a session.
    fs::remove_file(external.join("game.exe")).unwrap();
    assert!(
        state
            .play(LaunchKind::Play, SessionKind::Vanilla, Start::alone())
            .is_err()
    );
    assert_eq!(blocked_by(&mut state), Some(Fix::Runtimes));
    assert!(state.failure.as_ref().unwrap().session.is_none());
}
