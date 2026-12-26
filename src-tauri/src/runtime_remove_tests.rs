use super::*;
use crate::tests::{test_engine, two_installations, write_import_fixture};

/// A trash that is a folder: what goes in can be looked at.
fn trash_in(home: &Path) -> impl Fn(&Path) -> Result<()> {
    let trash = home.join("trash");
    move |folder| {
        fs::create_dir_all(&trash).unwrap();
        fs::rename(folder, trash.join(folder.file_name().unwrap())).map_err(err)
    }
}

fn state(home: &Path) -> Engine {
    test_engine(home, home.join("data"), false).unwrap()
}

/// One imported runtime in its own folder, with a save.
fn imported(home: &Path) -> (Engine, PathBuf) {
    let root = home.join("Builds/mine");
    write_import_fixture(&root, "my-runtime", "Mine");
    fs::create_dir_all(root.join("saves")).unwrap();
    fs::write(root.join("saves/slot.sav"), b"progress").unwrap();
    let mut state = state(home);
    state.import_runtime(&root, None).unwrap();
    state.trust_runtime("my-runtime").unwrap();
    (state, root)
}

#[test]
fn a_removed_runtime_is_forgotten_and_its_folder_stays() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut state, root) = imported(home);
    let backup = storage::backup(&state.data, &root.join("saves"), "my-runtime", "Manual").unwrap();
    let descriptor = home.join("config/runtimes/my-runtime.json");
    let bytes = fs::read(&descriptor).unwrap();
    let runtime = state.adapter("my-runtime").unwrap().clone();
    assert_eq!(
        state.removal(&runtime),
        Some(Removal { folder_stays: None })
    );

    // Nothing happens to a folder that is not the one the user was asked about.
    assert!(
        state
            .remove_runtime("my-runtime", &home.join("Builds"), None)
            .is_err()
    );
    let recorder = crate::tests::EventRecorder::default();
    state.event_recorder = Some(recorder.clone());
    assert_eq!(
        state.remove_runtime("my-runtime", &root, None).unwrap(),
        None
    );
    let id = runtime.installation_id();
    assert_eq!(
        recorder.take(),
        [
            format!("before {id} Remove"),
            format!("after {id} {id} Remove")
        ]
    );
    drop(state);

    // Also after a restart, the launcher knows nothing about it.
    let mut state = self::state(home);
    assert!(state.adapter("my-runtime").is_err());
    assert!(state.registry.detached().is_empty());
    assert!(state.registry.hidden().is_empty());
    assert!(!descriptor.exists());
    assert_eq!(
        fs::read(home.join("config/runtimes/removed/my-runtime.json")).unwrap(),
        bytes,
        "a descriptor the user wrote is not lost"
    );
    assert_eq!(fs::read(root.join("saves/slot.sav")).unwrap(), b"progress");
    assert!(state.data.join("backups").join(&backup.id).is_dir());

    // A newer build with a changed descriptor can take its place, and is not
    // trusted because the earlier one was.
    fs::write(root.join("game.exe"), b"MZ newer").unwrap();
    let text = String::from_utf8(bytes).unwrap().replace("1.0", "2.0");
    fs::write(root.join("vi-runtime.json"), text).unwrap();
    state.import_runtime(&root, None).unwrap();
    let runtime = state.adapter("my-runtime").unwrap();
    assert_eq!(runtime.revision, "2.0");
    assert!(state.registry.accepted(runtime).is_none());
}

#[test]
fn a_deleted_runtime_goes_to_the_trash_with_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut state, root) = imported(home);

    // Without a trash nothing is changed.
    let none = |_: &Path| Err("no trash here".to_owned());
    assert_eq!(
        state.remove_runtime("my-runtime", &root, Some(&none)),
        Err("no trash here".into())
    );
    assert!(state.adapter("my-runtime").is_ok());
    assert!(home.join("config/runtimes/my-runtime.json").is_file());

    state
        .remove_runtime("my-runtime", &root, Some(&trash_in(home)))
        .unwrap();
    assert!(!root.exists());
    assert_eq!(
        fs::read(home.join("trash/mine/saves/slot.sav")).unwrap(),
        b"progress"
    );
    assert!(state.adapter("my-runtime").is_err());
    assert!(state.registry.detached().is_empty(), "it is not missing");
}

#[test]
fn a_folder_with_anything_else_in_it_never_goes_to_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut state, root) = imported(home);
    let stays = |state: &Engine| {
        let runtime = state.adapter("my-runtime").unwrap();
        state.removal(runtime).unwrap().folder_stays
    };
    assert_eq!(stays(&state), None);

    // The game, in the folder from Settings or where the runtime expects it.
    let games = state.game_directory.clone();
    state.game_directory = root.join("GTA");
    assert!(stays(&state).unwrap().contains("the game"));
    let refused = state
        .remove_runtime("my-runtime", &root, Some(&trash_in(home)))
        .unwrap_err();
    assert!(refused.contains("Nothing was removed"), "{refused}");
    assert!(root.join("game.exe").is_file());
    assert!(state.adapter("my-runtime").is_ok());
    state.game_directory = games;

    let required = state.adapter("my-runtime").unwrap().required_files.clone();
    if let Some(file) = required.first().map(|file| root.join(file)) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"game").unwrap();
        assert!(stays(&state).unwrap().contains("the game"));
        fs::remove_file(&file).unwrap();
    }

    // The launcher's own files, a folder that is searched, a chosen Proton.
    state.proton = Some(root.join("Proton 10"));
    assert!(stays(&state).unwrap().contains("Proton"));
    state.proton = None;
    state.runtime_roots.push(root.join("more"));
    assert!(stays(&state).unwrap().contains("other runtimes"));
    state.runtime_roots.pop();
    let data = std::mem::replace(&mut state.data, root.join("data"));
    assert!(stays(&state).unwrap().contains("Pierhead's own files"));
    state.data = data;

    // Another runtime inside it, or one whose saves are linked into it.
    let other = home.join("Builds/other");
    write_import_fixture(&other, "other-runtime", "Other");
    std::os::unix::fs::symlink(root.join("saves"), other.join("saves")).unwrap();
    state.import_runtime(&other, None).unwrap();
    assert_eq!(
        stays(&state).as_deref(),
        Some("Its folder also holds Other, so it stays.")
    );
    // The other one is only linked to these saves: its folder may go.
    let runtime = state.adapter("other-runtime").unwrap();
    assert_eq!(state.removal(runtime).unwrap().folder_stays, None);
    fs::remove_file(other.join("saves")).unwrap();
    assert_eq!(stays(&state), None);

    // A folder that is a link, also when it is spelled as a folder.
    let link = home.join("link");
    std::os::unix::fs::symlink(&other, &link).unwrap();
    assert!(folder_stays(&link, &[]).unwrap().contains("a link"));
    assert!(
        folder_stays(&link.join(""), &[])
            .unwrap()
            .contains("a link")
    );
}

/// Reviewed builds lie directly in the folder that is searched, several of them
/// and often the game too. Removing one must last, and can be undone.
#[test]
fn a_reviewed_runtime_stays_removed_until_it_is_added_again() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let games = home.join("Games");
    let builds: Vec<Adapter> = adapters::roster(false).into_iter().take(2).collect();
    for adapter in &builds {
        crate::tests::install_layout(&games, adapter);
    }
    let (one, two) = (builds[0].id.as_str(), builds[1].id.as_str());
    let mut state = state(home);
    let runtime = state.adapter(one).unwrap().clone();
    assert!(state.removal(&runtime).unwrap().folder_stays.is_some());
    state.remove_runtime(one, &games, None).unwrap();
    drop(state);

    let mut state = self::state(home);
    assert!(state.adapter(one).is_err());
    assert!(state.adapter(two).is_ok());
    assert!(state.registry.detached().is_empty());
    let removed = state.registry.removed_views();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].runtime_id, one);
    assert!(state.restore_runtime(two, &games).is_err());

    state.restore_runtime(one, &games).unwrap();
    assert!(state.adapter(one).is_ok());
    drop(state);
    let state = self::state(home);
    assert!(state.adapter(one).is_ok());
    assert!(state.registry.hidden().is_empty());
}

#[test]
fn one_of_two_copies_is_removed_and_the_other_takes_over() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut state, a, b) = two_installations(home);
    // `a` is in the folder that is searched, `b` was imported and is in use.
    assert_eq!(
        state.remove_runtime(&b.id, &b.root, None).unwrap(),
        Some(a.root.clone())
    );
    assert!(home.join("config/runtimes/multi-runtime.json").is_file());
    state.import_runtime(&b.root, None).unwrap();
    assert_eq!(
        state.remove_runtime(&a.id, &a.root, None).unwrap(),
        Some(b.root.clone())
    );
    drop(state);
    // The descriptor still applies, and the removed copy does not come back
    // when the other one goes missing.
    fs::rename(&b.root, home.join("elsewhere")).unwrap();
    let state = self::state(home);
    assert!(state.adapter("multi-runtime").is_err());
    assert_eq!(state.registry.detached().len(), 1);
    assert_eq!(state.registry.removed_views().len(), 1);
}

/// A runtime whose folder the user deleted by hand leaves nothing behind that
/// stands in the way of its successor.
#[test]
fn forgetting_the_last_missing_copy_puts_its_descriptor_aside() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (state, root) = imported(home);
    let id = state.adapter("my-runtime").unwrap().installation_id();
    drop(state);
    fs::remove_dir_all(&root).unwrap();
    let mut state = self::state(home);
    state.forget_installation(&id).unwrap();
    assert!(!home.join("config/runtimes/my-runtime.json").exists());
    assert!(
        home.join("config/runtimes/removed/my-runtime.json")
            .is_file()
    );
}

#[test]
fn a_runtime_the_launcher_installed_is_not_removed_this_way() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, _, root) = crate::tests::install_vodka(dir.path());
    let runtime = state.adapter("vodka").unwrap().clone();
    assert_eq!(state.removal(&runtime), None);
    assert!(state.remove_runtime("vodka", &root, None).is_err());
    assert!(state.adapter("vodka").is_ok());
}

/// Mod profiles once made a deletion fail after the files were gone.
#[test]
fn mod_profiles_go_with_a_removed_or_deleted_runtime() {
    use mods::service::{Edit, ModService};
    let dir = tempfile::tempdir().unwrap();
    let (mut state, data, root) = crate::tests::install_vodka(dir.path());
    let mine = dir.path().join("Builds/mine");
    write_import_fixture(&mine, "my-runtime", "Mine");
    state.import_runtime(&mine, None).unwrap();
    let service = ModService::new(&data);
    let targets = mods::commands::targets(&state);
    for id in ["vodka", "my-runtime"] {
        let installation = state.adapter(id).unwrap().installation_id();
        let edit = Edit::CreateProfile {
            profile: "night".into(),
            name: "Night".into(),
        };
        service
            .edit(&targets, installation.as_str(), edit, 1)
            .unwrap();
        assert!(
            state
                .before_installation_change(&installation, InstallationChange::Forget)
                .is_err()
        );
    }
    state.delete_runtime("vodka").unwrap();
    assert!(!root.exists());
    state.remove_runtime("my-runtime", &mine, None).unwrap();
    assert!(state.registry.detached().is_empty());
    let view = service.view(&mods::commands::targets(&state), None);
    assert!(view.detached.is_empty());
}
