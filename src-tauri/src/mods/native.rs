//! Packages of mods for native Linux runtimes.
//!
//! PengVIn loads a mod from a folder of its own: `mod.toml`, the library it
//! names and what else the mod reads. The community's list (`community`) says
//! how that folder comes about: its author published it ready-made, or it is
//! built from the source (`compile`). Large files such as sounds come from the
//! author's release either way.
//!
//! This module puts the folder together. As with every package, nothing here
//! decides whether a file is safe to load, and nothing in it is started.

use super::catalogue::{Asset, Entry, Version};
use super::domain::{self, FileClass, MANIFEST_FILE};
use super::package;
use crate::archive::{self, Format, Policy};
use crate::cancel::CancelToken;
use crate::{staging, storage};
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// PengVIn's description of a mod.
const DESCRIPTION: &str = "mod.toml";

/// How the package of a native mod is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Native {
    /// The file name of the library PengVIn loads.
    pub library: String,
    pub making: Making,
    pub packs: Vec<Pack>,
    /// The page with exactly the code, or the file, that is installed.
    pub code: String,
    /// The mod it was made from, when that is somebody else's.
    pub upstream: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Making {
    /// The author's file: an archive with the package, or only its library.
    Ready(Asset),
    Source(Source),
}

impl Native {
    /// Whether its author built it, and nothing is built on this computer.
    pub fn is_ready(&self) -> bool {
        matches!(self.making, Making::Ready(_))
    }
}

/// Where the source of a mod is. The commit names the content of every file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The address for git.
    pub repository: String,
    pub commit: String,
    /// The mod's folder in it, or empty when it is all there is.
    pub folder: String,
    /// Its name in the repository's workspace, when it is a part of that.
    pub part: Option<String>,
    /// Folders the mod does not need, which are not fetched.
    pub others: Vec<String>,
    /// The version of Rust it is made for, unless its repository says.
    pub rust: String,
}

/// An archive of files the source leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub file: Asset,
    pub places: Vec<Place>,
}

/// One file or folder of a [`Pack`] and where it belongs in the package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    pub from: String,
    pub to: String,
    /// Only these bytes of the file: where they start and how many.
    pub part: Option<(u64, u64)>,
}

/// What a build left.
pub struct Built {
    /// The mod's folder in the source.
    pub folder: PathBuf,
    pub library: PathBuf,
}

/// Whether a file or folder beside a mod's source belongs in its package. The
/// same ones as in PengVIn's own installer.
fn is_for_play(name: &str) -> bool {
    const SOURCE: [&str; 12] = [
        "src",
        "port",
        "upstream",
        "third_party",
        "target",
        "compat",
        "crates",
        "tests",
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        DESCRIPTION,
    ];
    name.eq_ignore_ascii_case("readme.md")
        || !(name.starts_with('.') || name.ends_with(".md") || SOURCE.contains(&name))
}

fn copy(from: &Path, to: &Path, part: Option<(u64, u64)>) -> io::Result<()> {
    // Never through a link: a build could have put one there.
    let mut file = storage::regular_file(from)?;
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut copy = File::create(to)?;
    let Some((start, length)) = part else {
        return io::copy(&mut file, &mut copy).map(drop);
    };
    file.seek(SeekFrom::Start(start))?;
    if io::copy(&mut file.take(length), &mut copy)? != length {
        return Err(io::Error::other("it is shorter than the list says"));
    }
    Ok(())
}

/// Copies what `wanted` names in the folder `from`, over what is there. Scripts
/// stay behind, as in every package.
fn copy_folder(
    from: &Path,
    to: &Path,
    wanted: &dyn Fn(&str) -> bool,
    cancel: &CancelToken,
) -> Result<(), String> {
    cancel.check()?;
    let says = |path: &Path, why: &str| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        format!("{name}: {why}")
    };
    let entries = fs::read_dir(from).map_err(|error| says(from, &error.to_string()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| says(&path, "its name cannot be read"))?;
        if !wanted(name) {
            continue;
        }
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            copy_folder(&path, &to.join(name), &|_| true, cancel)?;
        } else if !kind.is_file() {
            return Err(says(&path, "it is neither a file nor a folder"));
        } else if domain::classify(name) != FileClass::Installer {
            copy(&path, &to.join(name), None).map_err(|error| says(&path, &error.to_string()))?;
        }
    }
    Ok(())
}

/// The folder of an unpacked archive that is the package: where its library is.
fn package_in(unpacked: &Path, id: &str, library: &str) -> Result<PathBuf, String> {
    let mut places = vec![unpacked.to_owned(), unpacked.join(id)];
    let folders: Vec<PathBuf> = fs::read_dir(unpacked)
        .map_err(|error| error.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    if let [only] = &folders[..] {
        places.push(only.clone());
    }
    places
        .into_iter()
        .find(|place| place.join(library).is_file())
        .ok_or_else(|| format!("{library} is not in it"))
}

/// The `mod.toml` of a library that was published without one.
fn description(entry: &Entry, version: &Version, native: &Native) -> String {
    let mut table = toml::Table::new();
    for (key, value) in [
        ("name", &entry.name),
        ("version", &version.version),
        ("author", &entry.author),
        ("description", &entry.summary),
        ("library", &native.library),
    ] {
        table.insert(key.into(), value.as_str().into());
    }
    let requires: Vec<&str> = entry.requires.iter().map(|need| need.id.as_str()).collect();
    if !requires.is_empty() {
        table.insert("requires".into(), requires.into());
    }
    table.to_string()
}

fn unpack(file: &Path, asset: &Asset, to: &Path, cancel: &CancelToken) -> Result<(), String> {
    let format = Format::from_name(&asset.file_name())
        .ok_or("it is not a kind of archive this version knows")?;
    fs::create_dir(to).map_err(|error| error.to_string())?;
    // The files that go into the package are held to its limits later. What an
    // author's release holds besides them may be more.
    archive::extract(file, format, to, Policy::RUNTIME, cancel)?;
    Ok(())
}

/// Puts the package of `version` together in `folder`, which is empty, and
/// returns the package's own folder. `get` downloads a file and checks it,
/// `build` builds a source in an empty folder.
pub fn assemble(
    entry: &Entry,
    version: &Version,
    native: &Native,
    folder: &Path,
    get: &dyn Fn(&Asset, &Path) -> Result<(), String>,
    build: &dyn Fn(&Source, &Path) -> Result<Built, String>,
    cancel: &CancelToken,
) -> Result<PathBuf, String> {
    let io = |error: io::Error| error.to_string();
    let package = folder.join("package");
    fs::create_dir(&package).map_err(io)?;
    let library = package.join(&native.library);
    match &native.making {
        Making::Ready(asset) => {
            let (file, unpacked) = (folder.join("download"), folder.join("unpacked"));
            get(asset, &file)?;
            if asset.file_name().ends_with(".so") {
                copy(&file, &library, None).map_err(io)?;
            } else {
                unpack(&file, asset, &unpacked, cancel)?;
                let from = package_in(&unpacked, &entry.id, &native.library)?;
                copy_folder(&from, &package, &|name| !name.starts_with('.'), cancel)?;
                staging::remove_tree(&unpacked).map_err(io)?;
            }
            fs::remove_file(file).map_err(io)?;
            if !package.join(DESCRIPTION).is_file() {
                let text = description(entry, version, native);
                fs::write(package.join(DESCRIPTION), text).map_err(io)?;
            }
        }
        Making::Source(source) => {
            let place = folder.join("build");
            fs::create_dir(&place).map_err(io)?;
            let built = build(source, &place)?;
            copy_folder(&built.folder, &package, &is_for_play, cancel)?;
            copy(
                &built.folder.join(DESCRIPTION),
                &package.join(DESCRIPTION),
                None,
            )
            .map_err(|error| format!("{DESCRIPTION}: {error}"))?;
            copy(&built.library, &library, None).map_err(io)?;
            staging::remove_tree(&place).map_err(io)?;
        }
    }
    for pack in &native.packs {
        let (file, unpacked) = (folder.join("download"), folder.join("unpacked"));
        get(&pack.file, &file)?;
        unpack(&file, &pack.file, &unpacked, cancel)?;
        fs::remove_file(file).map_err(io)?;
        for place in &pack.places {
            let (from, to) = (unpacked.join(&place.from), package.join(&place.to));
            if from.is_dir() {
                copy_folder(&from, &to, &|_| true, cancel)?;
            } else {
                copy(&from, &to, place.part)
                    .map_err(|error| format!("{} in it: {error}", place.from))?;
            }
        }
        staging::remove_tree(&unpacked).map_err(io)?;
    }
    fs::write(
        package.join(MANIFEST_FILE),
        package::description(entry, version)?,
    )
    .map_err(io)?;
    Ok(package)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::zip_bytes;
    use crate::mods::catalogue::tests::{catalogue, published};
    use crate::mods::domain::ModManifest;
    use std::collections::BTreeMap;

    fn file(name: &str, content: &[u8]) -> Asset {
        Asset {
            url: format!("https://github.com/someone/radio/releases/download/v2/{name}"),
            sha256: "0".repeat(64),
            size: content.len() as u64,
        }
    }

    /// A mod and the files its author published, by their name.
    struct Mod {
        native: Native,
        files: BTreeMap<String, Vec<u8>>,
        /// What a build leaves in its folder.
        source: tempfile::TempDir,
    }

    impl Mod {
        fn new(making: Making) -> Self {
            Self {
                native: Native {
                    library: "libradio.so".into(),
                    making,
                    packs: vec![],
                    code: "https://github.com/someone/radio".into(),
                    upstream: None,
                },
                files: BTreeMap::new(),
                source: tempfile::tempdir().unwrap(),
            }
        }

        fn ready(name: &str, content: Vec<u8>) -> Self {
            let mut new = Self::new(Making::Ready(file(name, &content)));
            new.files.insert(name.into(), content);
            new
        }

        fn built(files: &[(&str, &str)]) -> Self {
            let new = Self::new(Making::Source(Source {
                repository: "https://github.com/someone/radio.git".into(),
                commit: "a".repeat(40),
                folder: "radio".into(),
                part: None,
                others: vec![],
                rust: "1.100.1".into(),
            }));
            for (path, text) in files {
                let path = new.source.path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            new
        }

        fn pack(mut self, files: &[(&str, &[u8])], places: &[(&str, &str)]) -> Self {
            let files: Vec<_> = files
                .iter()
                .map(|(name, body)| (*name, Some(*body)))
                .collect();
            let content = zip_bytes(&files);
            let place = |(from, to): &(&str, &str)| Place {
                from: (*from).into(),
                to: (*to).into(),
                part: None,
            };
            self.native.packs.push(Pack {
                file: file("sounds.zip", &content),
                places: places.iter().map(place).collect(),
            });
            self.files.insert("sounds.zip".into(), content);
            self
        }

        /// The files of the package with what is in them.
        fn assemble(&self) -> Result<BTreeMap<String, String>, String> {
            let temp = tempfile::tempdir().unwrap();
            let list = catalogue(vec![published("radio")]);
            let entry = list.entry("radio").unwrap();
            let get = |asset: &Asset, to: &Path| {
                fs::write(to, &self.files[&asset.file_name()]).map_err(|error| error.to_string())
            };
            let build = |_: &Source, _: &Path| {
                Ok(Built {
                    folder: self.source.path().join("radio"),
                    library: self.source.path().join("libradio.so"),
                })
            };
            let package = assemble(
                entry,
                entry.newest(),
                &self.native,
                temp.path(),
                &get,
                &build,
                &CancelToken::new(),
            )?;
            let only: Vec<_> = fs::read_dir(temp.path()).unwrap().flatten().collect();
            assert_eq!(only.len(), 1, "nothing else stays on the disk");
            let mut files = BTreeMap::new();
            let mut folders = vec![package.clone()];
            while let Some(folder) = folders.pop() {
                for entry in fs::read_dir(folder).unwrap().flatten() {
                    if entry.path().is_dir() {
                        folders.push(entry.path());
                        continue;
                    }
                    let name = entry.path().strip_prefix(&package).unwrap().to_owned();
                    let text = fs::read_to_string(entry.path()).unwrap();
                    files.insert(name.to_str().unwrap().to_owned(), text);
                }
            }
            let own = files.remove(MANIFEST_FILE).unwrap();
            let own: ModManifest = serde_json::from_str(&own).unwrap();
            assert_eq!(own.id, "radio");
            Ok(files)
        }

        fn names(&self) -> Vec<String> {
            self.assemble().unwrap().into_keys().collect()
        }
    }

    #[test]
    fn a_library_published_alone_gets_a_description() {
        let files = Mod::ready("libradio-v2.so", b"library".to_vec())
            .assemble()
            .unwrap();
        assert_eq!(files["libradio.so"], "library");
        let about: toml::Table = files[DESCRIPTION].parse().unwrap();
        assert_eq!(about["library"].as_str(), Some("libradio.so"));
        assert_eq!(about["version"].as_str(), Some("1.10.0"));
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn a_published_package_is_found_in_its_archive() {
        let own: &[u8] = b"name = \"Own\"";
        for folder in ["", "radio/", "radio-v2/"] {
            let path = |name: &str| format!("{folder}{name}");
            let names = [
                "libradio.so",
                "mod.toml",
                "sounds/a.ogg",
                "setup.sh",
                ".hidden",
            ]
            .map(path);
            let files: Vec<_> = names
                .iter()
                .map(|name| (name.as_str(), Some(own)))
                .collect();
            let files = Mod::ready("radio.zip", zip_bytes(&files))
                .assemble()
                .unwrap();
            assert_eq!(files[DESCRIPTION], "name = \"Own\"", "its own one stays");
            let names: Vec<_> = files.into_keys().collect();
            assert_eq!(names, ["libradio.so", "mod.toml", "sounds/a.ogg"]);
        }
        let wrong = Mod::ready("radio.zip", zip_bytes(&[("other.so", Some(own))]));
        assert_eq!(wrong.assemble().unwrap_err(), "libradio.so is not in it");
    }

    #[test]
    fn a_built_mod_takes_along_what_it_reads_and_not_its_source() {
        let built = Mod::built(&[
            ("libradio.so", "library"),
            ("radio/mod.toml", "about"),
            ("radio/README.md", "read me"),
            ("radio/CHANGES.md", ""),
            ("radio/Cargo.toml", ""),
            ("radio/src/lib.rs", ""),
            ("radio/install.sh", ""),
            ("radio/lua/start.lua", "start"),
            ("radio/lua/install.sh", ""),
            ("radio/lua/notes.md", ""),
        ]);
        assert_eq!(
            built.names(),
            [
                "README.md",
                "libradio.so",
                "lua/notes.md",
                "lua/start.lua",
                "mod.toml"
            ]
        );
        let none = Mod::built(&[("libradio.so", "library"), ("radio/lua/start.lua", "")]);
        assert!(none.assemble().unwrap_err().starts_with("mod.toml: "));
    }

    /// A build runs its author's code, so what it leaves is not trusted to stay
    /// in its folder.
    #[test]
    fn a_link_a_build_left_is_not_followed() {
        for link in ["radio/lua/keys", "radio/mod.toml", "libradio.so"] {
            let built = Mod::built(&[
                ("libradio.so", "library"),
                ("radio/mod.toml", "about"),
                ("radio/lua/start.lua", "start"),
            ]);
            let path = built.source.path().join(link);
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink("/etc/hostname", &path).unwrap();
            assert!(built.assemble().is_err(), "{link}");
        }
    }

    #[test]
    fn files_the_source_leaves_out_come_from_a_pack() {
        let source = [("libradio.so", "library"), ("radio/mod.toml", "about")];
        let sounds: [(&str, &[u8]); 3] = [
            ("pack/a.ogg", b"one"),
            ("pack/more/b.ogg", b"two"),
            ("license.txt", b"free"),
        ];
        let mut radio = Mod::built(&source).pack(
            &sounds,
            &[("pack", "sounds"), ("license.txt", "sounds/license.txt")],
        );
        assert_eq!(
            radio.names(),
            [
                "libradio.so",
                "mod.toml",
                "sounds/a.ogg",
                "sounds/license.txt",
                "sounds/more/b.ogg"
            ]
        );

        let place = &mut radio.native.packs[0].places[1];
        place.part = Some((1, 2));
        assert_eq!(radio.assemble().unwrap()["sounds/license.txt"], "re");
        radio.native.packs[0].places[1].part = Some((1, 4));
        assert!(radio.assemble().unwrap_err().contains("license.txt"));
        radio.native.packs[0].places[1].from = "gone.txt".into();
        assert!(radio.assemble().unwrap_err().contains("gone.txt"));
    }
}
