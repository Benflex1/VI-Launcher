//! Descriptor-driven recognition of supported runtime layouts.
//!
//! Import starts from a folder the user selects. A bundled descriptor describes
//! paths relative to an installation root, so the same reviewed layout can live
//! anywhere. This module answers one question without executing anything: given
//! the selected folder, is there a parent folder that contains both the
//! descriptor's reviewed wrapper and executable?
//!
//! Recognition never grants trust. The applied adapter keeps its reviewed pins;
//! a build whose bytes differ still needs the explicit acceptance flow.

use crate::adapters::Adapter;
use std::path::{Path, PathBuf};

/// How many parent folders above the selected folder are inspected.
pub const ANCESTOR_LIMIT: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutMatch {
    pub adapter_id: String,
    pub adapter_name: String,
    pub root: PathBuf,
}

fn installed_at(adapter: &Adapter, root: &Path) -> bool {
    // Match the launch reader: a symlinked wrapper or executable is not a
    // supported reviewed file, so it cannot make a folder look installed.
    let regular = |relative: &str| {
        root.join(relative)
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
    };
    regular(&adapter.wrapper) && regular(&adapter.binary)
}

fn score(adapter: &Adapter, root: &Path, folder: &Path) -> (u8, u8, usize) {
    let touches = [adapter.wrapper.as_str(), adapter.binary.as_str()]
        .into_iter()
        .any(|relative| {
            let Some(parent) = root.join(relative).parent().map(Path::to_path_buf) else {
                return false;
            };
            parent != root && (folder == parent || folder.starts_with(&parent))
        });
    (
        u8::from(touches),
        u8::from(!adapter.opt_in),
        adapter.wrapper.len(),
    )
}

/// Finds the nearest installation root for a supported layout. `home` is never
/// returned as a runtime root, so a developer checkout below the home directory
/// cannot silently turn the whole home folder into a scan root.
pub fn detect(folder: &Path, adapters: &[Adapter], home: Option<&Path>) -> Option<LayoutMatch> {
    let folder = std::fs::canonicalize(folder).ok()?;
    let mut candidate = folder.as_path();
    for _ in 0..=ANCESTOR_LIMIT {
        if candidate.parent().is_none() || home.is_some_and(|home| home == candidate) {
            break;
        }
        let mut matches: Vec<&Adapter> = adapters
            .iter()
            .filter(|adapter| installed_at(adapter, candidate))
            .collect();
        matches.sort_by(|left, right| {
            score(right, candidate, &folder)
                .cmp(&score(left, candidate, &folder))
                .then_with(|| left.id.cmp(&right.id))
        });
        if let Some(adapter) = matches.first() {
            return Some(LayoutMatch {
                adapter_id: adapter.id.clone(),
                adapter_name: adapter.name.clone(),
                root: candidate.to_path_buf(),
            });
        }
        candidate = candidate.parent()?;
    }
    None
}

/// Finds a supported layout near a folder the user chose for their game: the
/// folder and its parents (see [`detect`]), then the folders directly inside
/// it and beside it. Hidden folders and links are skipped and each listing is
/// bounded, so a large folder cannot stall the search.
pub fn find_near(folder: &Path, adapters: &[Adapter], home: Option<&Path>) -> Option<LayoutMatch> {
    if let Some(found) = detect(folder, adapters, home) {
        return Some(found);
    }
    let folder = std::fs::canonicalize(folder).ok()?;
    let places = std::iter::once(folder.as_path()).chain(folder.parent());
    for place in places {
        let Ok(entries) = std::fs::read_dir(place) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .take(256)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            .map(|entry| entry.path())
            .filter(|path| path != &folder)
            .collect();
        children.sort();
        for child in children {
            let mut matches: Vec<&Adapter> = adapters
                .iter()
                .filter(|adapter| installed_at(adapter, &child))
                .collect();
            matches.sort_by_key(|adapter| (adapter.opt_in, adapter.id.clone()));
            if let Some(adapter) = matches.first() {
                return Some(LayoutMatch {
                    adapter_id: adapter.id.clone(),
                    adapter_name: adapter.name.clone(),
                    root: child,
                });
            }
        }
    }
    None
}

/// The folder, or the nearest of its parents, that holds the game files a
/// runtime requires. Runtimes without declared game files never match.
pub fn game_directory(folder: &Path, adapters: &[Adapter]) -> Option<PathBuf> {
    let folder = std::fs::canonicalize(folder).ok()?;
    folder
        .ancestors()
        .take(ANCESTOR_LIMIT + 1)
        .find(|candidate| {
            adapters.iter().any(|adapter| {
                !adapter.required_files.is_empty()
                    && adapter
                        .required_files
                        .iter()
                        .all(|file| candidate.join(file).is_file())
            })
        })
        .map(Path::to_path_buf)
}

/// Explains what a supported folder looks like, without leaking machine paths.
pub fn supported(adapters: &[Adapter]) -> String {
    adapters
        .iter()
        .map(|adapter| format!("{} ({})", adapter.name, adapter.wrapper))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn install(root: &Path, adapter: &Adapter) {
        for relative in [&adapter.wrapper, &adapter.binary] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"fixture").unwrap();
        }
    }

    fn adapter(id: &str, wrapper: &str, binary: &str) -> Adapter {
        let mut adapter = crate::adapters::roster(false).remove(0);
        adapter.id = id.into();
        adapter.name = format!("{id} name");
        adapter.wrapper = wrapper.into();
        adapter.binary = binary.into();
        adapter.opt_in = false;
        adapter
    }

    #[test]
    fn finds_a_runtime_inside_or_beside_the_game_folder() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = adapter("fixture", "runtime/launch.sh", "runtime/app/game.exe");
        let game = temp.path().join("Library/Game");
        fs::create_dir_all(&game).unwrap();
        assert!(find_near(&game, std::slice::from_ref(&adapter), None).is_none());
        let beside = temp.path().join("Library/Runtimes");
        install(&beside, &adapter);
        let found = find_near(&game, std::slice::from_ref(&adapter), None).unwrap();
        assert_eq!(found.root, fs::canonicalize(&beside).unwrap());
        let inside = game.join("runtime-root");
        install(&inside, &adapter);
        let found = find_near(&game, &[adapter], None).unwrap();
        assert_eq!(found.root, fs::canonicalize(&inside).unwrap());
    }

    #[test]
    fn the_game_directory_is_the_nearest_folder_with_the_required_files() {
        let temp = tempfile::tempdir().unwrap();
        let mut adapter = adapter("fixture", "runtime/launch.sh", "runtime/app/game.exe");
        adapter.required_files = vec!["Build/game.exe".into()];
        let game = temp.path().join("Game");
        fs::create_dir_all(game.join("Build/data")).unwrap();
        assert_eq!(game_directory(&game, std::slice::from_ref(&adapter)), None);
        fs::write(game.join("Build/game.exe"), b"x").unwrap();
        let canonical = fs::canonicalize(&game).unwrap();
        for picked in [game.clone(), game.join("Build"), game.join("Build/data")] {
            assert_eq!(
                game_directory(&picked, std::slice::from_ref(&adapter)),
                Some(canonical.clone())
            );
        }
    }

    #[test]
    fn finds_the_nearest_root_above_a_nested_folder_with_spaces() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Game Libraries");
        let adapter = adapter("fixture", "runtime/launch.sh", "runtime/app/game.exe");
        install(&root, &adapter);
        let selected = root.join("runtime/app");
        let found = detect(&selected, &[adapter], None).unwrap();
        assert_eq!(found.adapter_id, "fixture");
        assert_eq!(found.root, fs::canonicalize(&root).unwrap());
    }

    #[test]
    fn selects_the_build_the_user_pointed_at_within_a_shared_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Games");
        let first = adapter("first", "runtime/first.sh", "runtime/app-first/game.exe");
        let second = adapter("second", "runtime/second.sh", "runtime/app-second/game.exe");
        install(&root, &first);
        install(&root, &second);
        let selected = root.join("runtime/app-second");
        let found = detect(&selected, &[first, second], None).unwrap();
        assert_eq!(found.adapter_id, "second");
    }

    #[test]
    fn missing_layouts_home_and_filesystem_root_are_not_matched() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = adapter("fixture", "runtime/launch.sh", "runtime/app/game.exe");
        assert!(detect(temp.path(), std::slice::from_ref(&adapter), None).is_none());
        fs::create_dir_all(temp.path().join("runtime")).unwrap();
        fs::write(temp.path().join("runtime/launch.sh"), b"only wrapper").unwrap();
        assert!(
            detect(temp.path(), std::slice::from_ref(&adapter), None).is_none(),
            "an incomplete layout must not be recognized"
        );
        install(temp.path(), &adapter);
        assert!(
            detect(
                temp.path(),
                std::slice::from_ref(&adapter),
                Some(temp.path())
            )
            .is_none(),
            "the user's home directory is never a runtime root"
        );
        assert!(detect(Path::new("/"), std::slice::from_ref(&adapter), None).is_none());
    }

    #[test]
    fn symlinked_layout_files_are_not_recognized() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = adapter("fixture", "runtime/launch.sh", "runtime/app/game.exe");
        let source = temp.path().join("real");
        install(&source, &adapter);
        for relative in [&adapter.wrapper, &adapter.binary] {
            let expected = temp.path().join(relative);
            fs::create_dir_all(expected.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(source.join(relative), &expected).unwrap();
        }
        assert!(detect(temp.path(), std::slice::from_ref(&adapter), None).is_none());
    }

    #[test]
    fn every_bundled_layout_is_recognized_at_an_arbitrary_root() {
        let temp = tempfile::tempdir().unwrap();
        for adapter in crate::adapters::roster(false) {
            let root = temp
                .path()
                .join(format!("arbitrary location/{}", adapter.id));
            install(&root, &adapter);
            let found = detect(&root, std::slice::from_ref(&adapter), None).unwrap();
            assert_eq!(found.adapter_id, adapter.id);
            assert_eq!(found.root, fs::canonicalize(root).unwrap());
        }
    }
}
