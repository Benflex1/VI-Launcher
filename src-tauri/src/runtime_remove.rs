//! Removing a runtime the user brought along: from a folder, from an earlier
//! setup, or found beside the game. The launcher forgets it, and its folder
//! stays or goes to the trash. What the launcher installed itself is deleted
//! by [`Engine::delete_runtime`] instead.

use crate::*;
use mod_contract::InstallationChange;

/// What the user can do with a runtime that is their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    /// Why its folder is not offered for the trash.
    pub folder_stays: Option<String>,
}

/// What moves a folder to the trash: [`to_trash`], except in tests.
pub type Trash<'a> = &'a dyn Fn(&Path) -> Result<()>;

/// Why `root` must not go to the trash, or `None`. `contents` are the places
/// that matter apart from this runtime, by the name the user knows them by.
fn folder_stays(root: &Path, contents: &[(String, PathBuf)]) -> Option<String> {
    // A trailing slash would follow a link instead of naming it.
    let named: PathBuf = root.components().collect();
    if !fs::symlink_metadata(&named).is_ok_and(|folder| folder.is_dir()) {
        return Some("Its folder is a link to another place, so it stays.".into());
    }
    let root = storage::canonical_or_given(&named);
    contents
        .iter()
        .find(|(_, place)| storage::canonical_or_given(place).starts_with(&root))
        .map(|(name, _)| format!("Its folder also holds {name}, so it stays."))
}

/// Moves a folder to the trash of the desktop, from where the user can bring it
/// back. Never deletes: without a trash for this disk, it fails.
pub fn to_trash(folder: &Path) -> Result<()> {
    use gio::prelude::FileExt;
    use std::os::unix::fs::PermissionsExt;
    let folder: PathBuf = folder.components().collect();
    let mode = fs::symlink_metadata(&folder)
        .map_err(err)?
        .permissions()
        .mode();
    // Linux moves a folder only when it is writable (see `staging::move_noreplace`).
    let sealed = mode & 0o200 == 0;
    let set = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode));
    if sealed {
        set(mode | 0o200).map_err(err)?;
    }
    gio::File::for_path(&folder)
        .trash(gio::Cancellable::NONE)
        .map_err(|error| {
            if sealed {
                let _ = set(mode);
            }
            format!(
                "{} could not be moved to the trash: {}. Nothing was changed. Remove the runtime from Pierhead instead, and delete the folder in your file manager.",
                folder.display(),
                error.message()
            )
        })
}

impl Engine {
    /// How the user can remove a runtime, or `None` when it is not their own:
    /// one the launcher installed is deleted, a synthetic one stays.
    pub(crate) fn removal(&self, runtime: &Runtime) -> Option<Removal> {
        if self.mock || runtime.root == runtime_install::root(&self.data, &runtime.id) {
            return None;
        }
        let game = "the game".to_owned();
        let mut contents = vec![
            (game.clone(), self.game_directory.clone()),
            ("your home folder".into(), self.home.clone()),
            ("Pierhead's own files".into(), self.data.clone()),
            ("Pierhead's own files".into(), self.config.clone()),
        ];
        contents.extend(
            self.proton
                .iter()
                .map(|path| ("Proton".into(), path.clone())),
        );
        contents.extend(
            runtime
                .required_files
                .iter()
                .map(|file| runtime.path(file))
                .filter(|file| file.is_file())
                .map(|file| (game.clone(), file)),
        );
        contents.extend(
            self.runtime_roots
                .iter()
                .filter(|root| **root != runtime.root)
                .map(|root| ("a folder with other runtimes".into(), root.clone())),
        );
        let others = self
            .registry
            .installations()
            .iter()
            .chain(self.registry.hidden())
            .filter(|other| (&other.id, &other.root) != (&runtime.id, &runtime.root));
        for other in others {
            // Its files can also be linked from elsewhere, such as its saves.
            for place in ["", &other.binary, &other.wrapper, &other.save_path] {
                contents.push((other.name.clone(), other.path(place)));
            }
        }
        Some(Removal {
            folder_stays: folder_stays(&runtime.root, &contents),
        })
    }

    /// Forgets the installation of a runtime in `root`: its record with its
    /// settings and its trust, its mod profiles and, with the last one, the
    /// descriptor that was copied on import. `trash` also takes the folder;
    /// without it nothing in the folder changes. Backups and the saves of
    /// modded sessions stay.
    ///
    /// Returns the folder of the copy that is used from now on, if the runtime
    /// has another one.
    pub(crate) fn remove_runtime(
        &mut self,
        id: &str,
        root: &Path,
        trash: Option<Trash>,
    ) -> Result<Option<PathBuf>> {
        if self.active.is_some() {
            return Err("Stop the session before removing a runtime".into());
        }
        let _lease = self.exclusive()?;
        let runtime = self
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.id == id && runtime.root == root)
            .cloned()
            .ok_or("That runtime is not in Pierhead any more")?;
        let removal = self.removal(&runtime).ok_or_else(|| {
            format!(
                "{} is not a runtime you added. Nothing was removed.",
                runtime.name
            )
        })?;
        let installation = runtime.installation_id();
        self.before_installation_change(&installation, InstallationChange::Remove)?;
        if let Some(trash) = trash {
            if let Some(reason) = removal.folder_stays {
                return Err(format!("{reason} Nothing was removed."));
            }
            trash(&runtime.root)?;
        }
        // A folder that is searched for runtimes would bring it back.
        let hide = trash.is_none() && self.runtime_roots.contains(&runtime.root);
        self.registry.remove_installation(&installation, hide)?;
        self.after_installation_change(&installation, &installation, InstallationChange::Remove);
        let retired = self.retire_descriptor(id);
        self.refresh()?;
        retired?;
        let used = self.adapters.iter().find(|runtime| runtime.id == id);
        if used.is_none() {
            self.prefs.settings.remove(id);
        }
        Ok(used.map(|runtime| runtime.root.clone()))
    }

    /// Adds a runtime again that was removed and is still in its folder.
    pub(crate) fn restore_runtime(&mut self, id: &str, root: &Path) -> Result<()> {
        if !self
            .registry
            .hidden()
            .iter()
            .any(|runtime| runtime.id == id && runtime.root == root)
        {
            return Err("That runtime is not in its folder any more".into());
        }
        self.importing(|engine| engine.register_import(id, root, None))
            .map(|_| ())
    }

    /// Puts the descriptors of a runtime without any installation aside, into
    /// `runtimes/removed`. So it is not looked for any more, a newer build may
    /// come with a changed descriptor, and one the user wrote is not lost.
    pub(crate) fn retire_descriptor(&self, id: &str) -> Result<()> {
        if self.registry.recorded(id) {
            return Ok(());
        }
        for file in registry::descriptor_files(&self.config, id) {
            let aside = self.config.join("runtimes/removed");
            storage::private_dir(&aside).map_err(err)?;
            fs::rename(&file, aside.join(format!("{id}.json"))).map_err(|error| {
                format!(
                    "The runtime was removed, but {} could not be put aside: {error}",
                    file.display()
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "runtime_remove_tests.rs"]
mod tests;
