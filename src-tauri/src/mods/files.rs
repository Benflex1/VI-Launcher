//! The mods folder a session writes in.
//!
//! A deployment is read-only and exactly what the user allowed. Mods keep
//! their settings beside themselves, though, and players edit them there. So a
//! runtime that loads mods itself gets a lasting folder for each mod profile,
//! which [`refresh`] brings in line with the deployment before every session:
//!
//! - Programs are always the deployment's. One that is not part of it is
//!   deleted when the launcher had put it there, and moved to [`ASIDE`] when
//!   someone else did.
//! - What mods or the player wrote stays. When a new version of a mod brings a
//!   file that was changed here, a settings file stays as it is and any other
//!   file is replaced.
//!
//! ```text
//! mod-state/<installation>/<profile>/
//!   mods/               the folder
//!   mods.json           what the mods brought last: path → SHA-256
//!   mods-not-loaded/    programs that belong to no installed mod
//! ```

use super::domain::{FileClass, classify};
use super::library::{ModRecord, isolated_copy};
use crate::cancel::CancelToken;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FOLDER: &str = "mods";
const BROUGHT: &str = "mods.json";
const ASIDE: &str = "mods-not-loaded";
/// Files that are settings whatever a mod says about them.
const SETTINGS: &[&str] = &["ini", "toml", "cfg", "conf", "json", "yaml", "yml", "xml"];
/// The ones worth naming when a mod does not say which files are settings:
/// `.json` and `.xml` are as often translations and other content.
const WRITTEN_BY_HAND: &[&str] = &["ini", "toml", "cfg", "conf"];
const MAX_DEPTH: usize = 24;

/// Where a mod profile keeps the folder, below its modded state.
pub fn folder(state_root: &Path) -> PathBuf {
    state_root.join(FOLDER)
}

/// A path as the runtime compares it, with `/` between folders.
fn key(relative: &Path) -> String {
    relative.to_string_lossy().to_ascii_lowercase()
}

fn is_program(relative: &str) -> bool {
    let class = classify(relative);
    class.executes_code() || matches!(class, FileClass::ProtectedName | FileClass::Installer)
}

fn has_extension(relative: &str, among: &[&str]) -> bool {
    let name = relative.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| among.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Whether `named`, a file or a folder with a `/` at its end, covers a path.
fn covers(named: &str, relative: &str) -> bool {
    let named = named.to_ascii_lowercase();
    match named.strip_suffix('/') {
        Some(_) => relative.starts_with(&named),
        None => relative == named,
    }
}

/// Everything in `folder` that is not a folder itself. Links are not followed.
fn contents(folder: &Path) -> io::Result<Vec<PathBuf>> {
    fn visit(root: &Path, below: &Path, depth: usize, found: &mut Vec<PathBuf>) -> io::Result<()> {
        if depth > MAX_DEPTH {
            return Ok(());
        }
        for entry in fs::read_dir(root.join(below))? {
            let entry = entry?;
            let path = below.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                visit(root, &path, depth + 1, found)?;
            } else {
                found.push(path);
            }
        }
        Ok(())
    }
    let mut found = vec![];
    visit(folder, Path::new(""), 0, &mut found)?;
    found.sort();
    Ok(found)
}

/// Where `relative` is in `folder`, in whatever spelling it exists there: the
/// runtime does not tell `HUD.ini` from `hud.ini`.
fn spelled(folder: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(folder.to_path_buf(), |at, part| {
        let exact = at.join(part);
        if fs::symlink_metadata(&exact).is_ok() {
            return exact;
        }
        let same = |name: &std::ffi::OsStr| name.to_string_lossy().eq_ignore_ascii_case(part);
        fs::read_dir(&at)
            .ok()
            .and_then(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name())
                    .find(|name| same(name))
            })
            .map_or(exact, |name| at.join(name))
    })
}

/// Removes a file and the folders that are empty without it.
fn remove(folder: &Path, relative: &Path) -> io::Result<()> {
    fs::remove_file(folder.join(relative))?;
    for parent in relative.ancestors().skip(1) {
        if parent.as_os_str().is_empty() || fs::remove_dir(folder.join(parent)).is_err() {
            break;
        }
    }
    Ok(())
}

/// Moves something out of the folder to where no runtime looks.
fn set_aside(state_root: &Path, relative: &Path) -> io::Result<()> {
    let from = folder(state_root).join(relative);
    let to = state_root.join(ASIDE).join(relative);
    fs::create_dir_all(to.parent().unwrap_or(state_root))?;
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let free = (1..)
        .map(|count| match count {
            1 => to.clone(),
            count => to.with_file_name(format!("{name}.{count}")),
        })
        .find(|to| fs::symlink_metadata(to).is_err())
        .unwrap_or_else(|| to.clone());
    fs::rename(from, free)
}

/// Brings a profile's folder in line with its deployment and returns it.
/// `named` is what the mods in it call settings.
pub fn refresh(state_root: &Path, deployment: &Path, named: &[String]) -> Result<PathBuf, String> {
    let failed = |error: io::Error| format!("The mods folder could not be prepared: {error}");
    let folder = folder(state_root);
    crate::storage::private_dir(&folder).map_err(failed)?;
    let mut before: BTreeMap<String, String> =
        crate::storage::json(&state_root.join(BROUGHT)).unwrap_or_default();
    let sha256 = |path: &Path| crate::runtime_install::sha256_file(path);

    let mut brought: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    for path in contents(deployment).map_err(failed)? {
        // Read in full right before the session starts.
        let sha = crate::known::file(&deployment.join(&path)).map_err(failed)?;
        brought.insert(key(&path), (path, sha));
    }

    for path in contents(&folder).map_err(failed)? {
        let name = key(&path);
        if brought.contains_key(&name) {
            continue;
        }
        let at = folder.join(&path);
        let is_file = fs::symlink_metadata(&at).is_ok_and(|meta| meta.is_file());
        match (before.remove(&name), is_program(&name)) {
            (Some(_), true) => remove(&folder, &path).map_err(failed)?,
            (Some(sha), false) if is_file && sha256(&at)? == sha => {
                remove(&folder, &path).map_err(failed)?;
            }
            (None, true) => set_aside(state_root, &path).map_err(failed)?,
            // The settings of a mod that is off, or a file nobody brought.
            _ => {}
        }
    }

    for (name, (path, sha)) in &brought {
        let text = path.to_string_lossy();
        // A file or link where the mod has a folder.
        for parent in path.ancestors().skip(1) {
            if parent.as_os_str().is_empty() {
                continue;
            }
            let at = spelled(&folder, &parent.to_string_lossy());
            if fs::symlink_metadata(&at).is_ok_and(|meta| !meta.is_dir()) {
                let at = at.strip_prefix(&folder).unwrap_or(parent);
                set_aside(state_root, at).map_err(failed)?;
            }
        }
        let at = spelled(&folder, &text);
        if let Ok(meta) = fs::symlink_metadata(&at) {
            let here = at.strip_prefix(&folder).unwrap_or(path);
            let program = is_program(name);
            if !meta.is_file() {
                if meta.is_symlink() && !program {
                    continue;
                }
                set_aside(state_root, here).map_err(failed)?;
            } else {
                let now = sha256(&at)?;
                if now == *sha {
                    continue;
                }
                let last = before.get(name);
                let settings =
                    has_extension(name, SETTINGS) || named.iter().any(|named| covers(named, name));
                let changed_here = !program && last != Some(&now);
                if changed_here && (settings || last == Some(sha)) {
                    continue;
                }
                fs::remove_file(&at).map_err(failed)?;
            }
        }
        let source = deployment.join(path);
        let size = fs::symlink_metadata(&source).map_err(failed)?.len();
        // The folder may be there in another spelling.
        let at = spelled(&folder, &text);
        fs::create_dir_all(at.parent().unwrap_or(&folder)).map_err(failed)?;
        if isolated_copy(&source, &at, size, &CancelToken::new()).map_err(failed)? != *sha {
            return Err("The prepared mods changed. Press Play again.".into());
        }
    }

    let brought: BTreeMap<&String, &String> =
        brought.iter().map(|(name, (_, sha))| (name, sha)).collect();
    crate::storage::write_json(&state_root.join(BROUGHT), &brought).map_err(failed)?;
    Ok(folder)
}

/// The settings files of a mod that a player can open, by their paths in the
/// folder: the ones the list names, or else the ones it brings or has written
/// under its own name. A folder ends with `/`.
pub fn settings(state_root: &Path, record: &ModRecord) -> Vec<String> {
    let folder = folder(state_root);
    let is_there = |path: &String| {
        fs::symlink_metadata(spelled(&folder, path.trim_end_matches('/'))).is_ok()
            || record
                .files
                .iter()
                .any(|file| covers(path, &file.path.to_ascii_lowercase()))
    };
    if !record.settings.is_empty() {
        return record
            .settings
            .iter()
            .filter(|p| is_there(p))
            .cloned()
            .collect();
    }
    let mut found: Vec<String> = record
        .files
        .iter()
        .filter(|file| file.class == FileClass::Data && has_extension(&file.path, WRITTEN_BY_HAND))
        .map(|file| file.path.clone())
        .collect();
    for plugin in &record.files {
        let Some((stem, _)) = plugin.path.rsplit_once('.') else {
            continue;
        };
        if plugin.class != FileClass::NativePlugin {
            continue;
        }
        for extension in WRITTEN_BY_HAND {
            let path = format!("{stem}.{extension}");
            if !found.iter().any(|had| had.eq_ignore_ascii_case(&path)) && is_there(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Where one of [`settings`] is, for an editor. Before the first Play with the
/// mod it is put there from the mod's `content`.
pub fn open(
    state_root: &Path,
    record: &ModRecord,
    content: &Path,
    path: &str,
) -> Result<PathBuf, String> {
    if !settings(state_root, record).iter().any(|had| had == path) {
        return Err("This mod has no such settings file any more.".into());
    }
    let failed = |error: io::Error| format!("The settings could not be opened: {error}");
    let folder = folder(state_root);
    crate::storage::private_dir(&folder).map_err(failed)?;
    let at = spelled(&folder, path.trim_end_matches('/'));
    if fs::symlink_metadata(&at).is_ok() {
        return Ok(at);
    }
    for file in &record.files {
        if covers(path, &file.path.to_ascii_lowercase()) && !is_program(&file.path) {
            let to = spelled(&folder, &file.path);
            fs::create_dir_all(to.parent().unwrap_or(&folder)).map_err(failed)?;
            isolated_copy(
                &content.join(&file.path),
                &to,
                file.size,
                &CancelToken::new(),
            )
            .map_err(failed)?;
        }
    }
    Ok(spelled(&folder, path.trim_end_matches('/')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A profile's state and one deployment after the other.
    struct Place {
        root: tempfile::TempDir,
        named: Vec<String>,
    }

    impl Place {
        fn new() -> Self {
            Self {
                root: tempfile::tempdir().unwrap(),
                named: vec![],
            }
        }

        fn state(&self) -> PathBuf {
            self.root.path().join("state")
        }

        fn play(&self, files: &[(&str, &str)]) {
            let deployment = self.root.path().join("deployment");
            let _ = fs::remove_dir_all(&deployment);
            fs::create_dir(&deployment).unwrap();
            for (path, text) in files {
                let path = deployment.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            let folder = refresh(&self.state(), &deployment, &self.named).unwrap();
            assert_eq!(folder, self.state().join("mods"));
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.state().join("mods").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        /// The folder's files as `path=text`.
        fn holds(&self, below: &str) -> Vec<String> {
            let folder = self.state().join(below);
            contents(&folder)
                .unwrap()
                .iter()
                .map(|path| {
                    let text = fs::read_to_string(folder.join(path)).unwrap();
                    format!("{}={text}", path.display())
                })
                .collect()
        }
    }

    #[test]
    fn what_mods_and_the_player_wrote_stays_through_plays_and_updates() {
        let mut place = Place::new();
        place.named = vec!["Pets/names.txt".into(), "pets/saved/".into()];
        let first = [
            ("pets.asi", "MZ 1"),
            ("pets.ini", "dog=1"),
            ("pets/names.txt", "Rex"),
            ("pets/dog.png", "one"),
            ("pets/cat.png", "one"),
        ];
        place.play(&first);
        assert_eq!(place.holds("mods").len(), 5);

        place.write("pets.ini", "dog=2");
        place.write("pets/names.txt", "Bello");
        place.write("pets/dog.png", "mine");
        place.write("pets/saved/a.dat", "home");
        place.write("music.log", "played");
        let changed = [
            "music.log=played",
            "pets/cat.png=one",
            "pets/dog.png=mine",
            "pets/names.txt=Bello",
            "pets/saved/a.dat=home",
            "pets.asi=MZ 1",
            "pets.ini=dog=2",
        ];
        place.play(&first);
        assert_eq!(place.holds("mods"), changed);

        // The update brings its own of everything.
        place.play(&[
            ("pets.asi", "MZ 2"),
            ("pets.ini", "dog=1\ncat=1"),
            ("pets/names.txt", "Rex, Mia"),
            ("pets/dog.png", "two"),
            ("pets/cat.png", "two"),
            ("pets/saved/a.dat", "empty"),
        ]);
        let updated = [
            "music.log=played",
            "pets/cat.png=two",
            "pets/dog.png=two",
            "pets/names.txt=Bello",
            "pets/saved/a.dat=home",
            "pets.asi=MZ 2",
            "pets.ini=dog=2",
        ];
        assert_eq!(place.holds("mods"), updated);
    }

    #[test]
    fn only_the_programs_of_the_profile_are_in_the_folder() {
        let place = Place::new();
        let both = [
            ("pets.asi", "MZ pets"),
            ("radio.asi", "MZ radio"),
            ("radio/help.dll", "MZ help"),
            ("radio/list.txt", "songs"),
            ("radio/radio.ini", "loud=0"),
        ];
        place.play(&both);
        // A mod that updates itself, and a program nobody has allowed.
        place.write("pets.asi", "MZ other");
        place.write("stranger.dll", "MZ");
        place.write("radio/radio.ini", "loud=1");
        place.play(&both);
        assert!(place.holds("mods").contains(&"pets.asi=MZ pets".into()));
        assert_eq!(place.holds("mods-not-loaded"), ["stranger.dll=MZ"]);

        // Without the radio only its changed settings stay, for later.
        place.play(&both[..1]);
        let left = ["pets.asi=MZ pets", "radio/radio.ini=loud=1"];
        assert_eq!(place.holds("mods"), left);
        place.play(&both);
        assert!(
            place
                .holds("mods")
                .contains(&"radio/radio.ini=loud=1".into())
        );

        // The same stranger again does not replace the first.
        place.write("stranger.dll", "MZ again");
        place.play(&[]);
        assert_eq!(place.holds("mods"), ["radio/radio.ini=loud=1"]);
        assert_eq!(place.holds("mods-not-loaded").len(), 2);
    }

    #[test]
    fn spelling_links_and_misplaced_files_do_not_confuse_it() {
        let place = Place::new();
        let elsewhere = place.root.path().join("elsewhere.ini");
        fs::write(&elsewhere, "linked").unwrap();
        let program = place.root.path().join("program");
        fs::write(&program, "MZ elsewhere").unwrap();
        let folder = place.state().join("mods");
        fs::create_dir_all(&folder).unwrap();
        symlink(&elsewhere, folder.join("link.ini")).unwrap();
        symlink(&program, folder.join("hud.asi")).unwrap();
        place.write("HUD.INI", "size=9");
        place.write("Skins", "a file");
        fs::create_dir(folder.join("Hud")).unwrap();

        place.play(&[
            ("hud.asi", "MZ hud"),
            ("hud.ini", "size=1"),
            ("hud/a.txt", "a"),
            ("link.ini", "brought"),
            ("skins/a.txt", "a"),
        ]);
        let expected = [
            "HUD.INI=size=9",
            "Hud/a.txt=a",
            "hud.asi=MZ hud",
            "link.ini=linked",
            "skins/a.txt=a",
        ];
        assert_eq!(place.holds("mods"), expected);
        assert_eq!(fs::read_to_string(&program).unwrap(), "MZ elsewhere");
        assert!(
            place
                .holds("mods-not-loaded")
                .contains(&"Skins=a file".into())
        );
    }
}
