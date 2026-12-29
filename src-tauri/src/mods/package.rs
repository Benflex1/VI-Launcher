//! Makes a mod package from a file the catalogue names.
//!
//! A download from the list is an archive the author made for any launcher,
//! and its entry says which files belong where. This module puts those files,
//! and only those, into a folder that looks like a mod from disk, with a
//! `vi-mod.json` made from the signed entry. From there it takes the same way
//! as every other mod: nothing here decides whether a file is safe to load.
//!
//! The patterns work as in aVIary, whose curators wrote and tested them.

use super::catalogue::{Entry, Rule, Version};
use super::domain::{self, FileClass, MANIFEST_FILE, MANIFEST_SCHEMA, ModManifest};
use crate::archive::{self, Format, Policy};
use crate::cancel::CancelToken;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Whether `from` stands for several files.
pub fn is_pattern(from: &str) -> bool {
    from.contains('*') || from.ends_with('/')
}

/// Whether this launcher can read a pattern. `**` stands for whole folders
/// and appears once, which also keeps matching quick.
pub fn readable(from: &str) -> bool {
    let whole = from.split('/').filter(|part| *part == "**").count();
    let joined = from
        .split('/')
        .any(|part| part.contains("**") && part != "**");
    !from.contains(['?', '[', ']', '{', '}']) && whole <= 1 && !joined
}

/// Where a rule's files go inside the mods folder, or `None` for a rule that
/// needs another place. The folder `mods` beside the program is the same one.
fn target(to: &str) -> Option<&str> {
    to.strip_prefix("{mods}/")
        .or_else(|| to.strip_prefix("{exe}/mods/"))
}

/// The settings files of a version, inside the mods folder.
pub fn settings(version: &Version) -> Vec<String> {
    let inside = version.keep.iter().filter_map(|path| target(path));
    inside
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A standalone Luau script or the contents of a scripts directory.
/// Wildcards must be checked again against the actual archive.
pub(super) fn script_recipe(version: &Version) -> bool {
    version.keep.is_empty()
        && !version.install.is_empty()
        && version.install.iter().all(|rule| {
            rule.to == "{exe}/scripts/"
                && (rule.from.ends_with(".luau")
                    || rule.from == "scripts/**"
                    || rule.from.ends_with("/scripts/**"))
        })
}

/// Only a listed, script-only mod with an explicit VISE dependency may
/// contribute to another package. Imported folders keep their own layout.
pub(super) fn vise_package(
    listed: bool,
    manifest: Option<&ModManifest>,
    files: &[domain::ScannedFile],
) -> bool {
    listed
        && manifest.is_some_and(|m| m.requires == ["vise"])
        && files.iter().any(|f| vise_script(&f.path))
        && files
            .iter()
            .all(|f| f.class == FileClass::Manifest || vise_script(&f.path))
}

fn vise_script(path: &str) -> bool {
    path.strip_prefix("vise/scripts/")
        .is_some_and(|name| !name.contains('/') && name.ends_with(".luau"))
}

/// Whether all of a version's files belong in the mods folder.
pub fn in_mods_folder(version: &Version) -> bool {
    version
        .install
        .iter()
        .all(|rule| target(&rule.to).is_some())
}

/// Whether `name` is what `pattern` describes, with `*` for any text.
fn name_fits(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = name.strip_prefix(parts.next().unwrap_or_default()) else {
        return false;
    };
    let mut last = None;
    for part in parts {
        if let Some(part) = last {
            match rest.split_once(part) {
                Some((_, after)) => rest = after,
                None => return false,
            }
        }
        last = Some(part);
    }
    last.map_or(rest.is_empty(), |part| rest.ends_with(part))
}

fn path_fits(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.split_first(), path.split_first()) {
        (None, first) => first.is_none(),
        (Some((&"**", [])), first) => first.is_some(),
        (Some((&"**", after)), _) => (0..=path.len()).any(|skip| path_fits(after, &path[skip..])),
        (Some((part, after)), Some((name, rest))) => {
            name_fits(part, name) && path_fits(after, rest)
        }
        (Some(_), None) => false,
    }
}

/// Which file of the archive goes where: package path to archive path.
fn place(rules: &[Rule], files: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut placed: BTreeMap<String, String> = BTreeMap::new();
    let mut taken: BTreeMap<String, &str> = BTreeMap::new();
    for rule in rules {
        let folder =
            target(&rule.to).ok_or_else(|| format!("{} is outside the mods folder", rule.to))?;
        let from = if rule.from.ends_with('/') {
            format!("{}**", rule.from)
        } else {
            rule.from.clone()
        };
        let several = is_pattern(&from);
        let lower = from.to_ascii_lowercase();
        let pattern: Vec<&str> = lower.split('/').collect();
        // What a pattern finds keeps its folders from the first `*` on.
        let kept = if several {
            pattern
                .iter()
                .take_while(|part| !part.contains('*'))
                .count()
        } else {
            pattern.len() - 1
        };
        let mut found = false;
        for file in files {
            let file_lower = file.to_ascii_lowercase();
            let path: Vec<&str> = file_lower.split('/').collect();
            if !path_fits(&pattern, &path) {
                continue;
            }
            // Folders often hold the author's own updater or notes for other
            // launchers. A file that is named itself is checked like any.
            let class = domain::classify(file);
            let own = file_lower.ends_with(MANIFEST_FILE);
            if several && (class == FileClass::Installer || own) {
                continue;
            }
            let rest = file.split('/').skip(kept).collect::<Vec<_>>().join("/");
            let to = if several || folder.is_empty() || folder.ends_with('/') {
                format!("{folder}{rest}")
            } else {
                folder.to_owned()
            };
            found = true;
            match taken.insert(to.to_ascii_lowercase(), file) {
                Some(other) if other != file => {
                    return Err(format!("{other} and {file} would both be {to}"));
                }
                Some(_) => {}
                None => {
                    placed.insert(to, file.clone());
                }
            }
        }
        if !found {
            return Err(format!("{} is not in it", rule.from));
        }
    }
    Ok(placed)
}

/// What the entry says about the mod, in the launcher's own form.
pub(super) fn description(entry: &Entry, version: &Version) -> Result<Vec<u8>, String> {
    let manifest = ModManifest {
        schema: MANIFEST_SCHEMA,
        id: entry.id.clone(),
        name: entry.name.clone(),
        version: Some(version.version.clone()),
        authors: vec![entry.author.clone()],
        license: Some(entry.license.clone()).filter(|license| !license.is_empty()),
        description: None,
        runtimes: vec![],
        requires: entry
            .requires
            .iter()
            .map(|needed| needed.id.clone())
            .collect(),
        conflicts: entry.conflicts.clone(),
        homepage: Some(entry.homepage.clone()),
    };
    serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())
}

/// Builds the package of `version` in `folder`, which is empty, from its
/// downloaded and checked file. Returns the package's own folder.
pub fn assemble(
    file: &Path,
    entry: &Entry,
    version: &Version,
    folder: &Path,
    scripts: bool,
    cancel: &CancelToken,
) -> Result<PathBuf, String> {
    let io = |error: std::io::Error| error.to_string();
    let unpacked = folder.join("unpacked");
    let package = folder.join("package");
    fs::create_dir(&unpacked).map_err(io)?;
    fs::create_dir(&package).map_err(io)?;
    let name = version.asset.file_name();
    let files = match Format::from_name(&name) {
        Some(format) => archive::extract(file, format, &unpacked, Policy::MOD, cancel)?
            .files
            .into_iter()
            .map(|file| file.path)
            .collect(),
        // A plugin that was published as it is.
        None => {
            fs::copy(file, unpacked.join(&name)).map_err(io)?;
            vec![name]
        }
    };
    for (to, from) in place(&version.install, &files)? {
        cancel.check()?;
        if scripts && !vise_script(&to) {
            return Err(format!("{from} is not a standalone VISE Luau script"));
        }
        let to = package.join(to);
        fs::create_dir_all(to.parent().unwrap_or(&package)).map_err(io)?;
        fs::copy(unpacked.join(from), to).map_err(io)?;
    }
    let manifest = description(entry, version)?;
    fs::write(package.join(MANIFEST_FILE), manifest).map_err(io)?;
    Ok(package)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(rules: &[(&str, &str)]) -> Vec<Rule> {
        rules
            .iter()
            .map(|(from, to)| Rule {
                from: (*from).into(),
                to: (*to).into(),
            })
            .collect()
    }

    /// The placed files as `target < source`.
    fn placed(given: &[(&str, &str)], files: &[&str]) -> Result<Vec<String>, String> {
        let files: Vec<String> = files.iter().map(|file| (*file).into()).collect();
        place(&rules(given), &files).map(|placed| {
            placed
                .into_iter()
                .map(|(to, from)| format!("{to} < {from}"))
                .collect()
        })
    }

    #[test]
    fn files_go_where_the_entry_says() {
        let files = [
            "Kerosene-1.0/mods/Kerosene.asi",
            "Kerosene-1.0/mods/Kerosene/themes/dark/a.txt",
            "Kerosene-1.0/mods/Kerosene/banner.png",
            "Kerosene-1.0/README.md",
        ];
        assert_eq!(
            placed(&[("Kerosene-1.0/mods/**", "{mods}/")], &files).unwrap(),
            [
                "Kerosene.asi < Kerosene-1.0/mods/Kerosene.asi",
                "Kerosene/banner.png < Kerosene-1.0/mods/Kerosene/banner.png",
                "Kerosene/themes/dark/a.txt < Kerosene-1.0/mods/Kerosene/themes/dark/a.txt",
            ]
        );
        assert_eq!(
            placed(
                &[
                    ("kerosene-1.0/MODS/kerosene.asi", "{mods}/"),
                    ("Kerosene-1.0/mods/Kerosene/*.png", "{mods}/Kerosene/"),
                    ("Kerosene-1.0/README.md", "{mods}/Kerosene/about.md"),
                    ("Kerosene-1.0/mods/Kerosene/themes/", "{exe}/mods/T/"),
                ],
                &files
            )
            .unwrap(),
            [
                "Kerosene.asi < Kerosene-1.0/mods/Kerosene.asi",
                "Kerosene/about.md < Kerosene-1.0/README.md",
                "Kerosene/banner.png < Kerosene-1.0/mods/Kerosene/banner.png",
                "T/dark/a.txt < Kerosene-1.0/mods/Kerosene/themes/dark/a.txt",
            ]
        );
    }

    #[test]
    fn a_star_stays_in_one_folder() {
        let files = ["a/one.dll", "a/b/two.dll", "a/one.dll.txt"];
        assert_eq!(
            placed(&[("a/*.dll", "{mods}/")], &files).unwrap(),
            ["one.dll < a/one.dll"]
        );
        assert_eq!(
            placed(&[("a/**/*.dll", "{mods}/")], &files).unwrap(),
            ["b/two.dll < a/b/two.dll", "one.dll < a/one.dll"]
        );
        assert!(name_fits("*mid*end", "a mid b end"));
        assert!(!name_fits("*mid*end", "a mid b end!"));
        assert!(!name_fits("start*", "a start"));
        assert!(!name_fits("ab*ba", "aba"), "the ends do not overlap");
    }

    #[test]
    fn a_rule_that_finds_nothing_or_two_files_for_one_place_is_an_error() {
        let files = ["x/a.dll", "y/A.dll", "x/setup.bat"];
        let missing = placed(&[("x/b.dll", "{mods}/")], &files).unwrap_err();
        assert_eq!(missing, "x/b.dll is not in it");
        let both = placed(&[("x/a.dll", "{mods}/"), ("y/*", "{mods}/")], &files);
        assert!(both.unwrap_err().contains("would both be"));
        assert_eq!(
            placed(&[("x/a.dll", "{mods}/"), ("x/*", "{mods}/")], &files).unwrap(),
            ["a.dll < x/a.dll"],
            "found twice is fine, and a pattern leaves scripts out"
        );
        assert_eq!(
            placed(&[("x/setup.bat", "{mods}/")], &files).unwrap(),
            ["setup.bat < x/setup.bat"],
            "a script that is named is refused by the scan, with its reason"
        );
        assert!(placed(&[("x/a.dll", "{exe}/")], &files).is_err());
    }

    #[test]
    fn unknown_patterns_are_not_guessed() {
        for from in ["a/**", "**", "a/*.dll", "a/**/b.dll", "a/", "a.dll"] {
            assert!(readable(from), "{from}");
        }
        for from in ["a?.dll", "[ab].dll", "{a,b}.dll", "a**/b", "**/a/**"] {
            assert!(!readable(from), "{from}");
        }
    }
}
