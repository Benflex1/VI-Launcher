//! The PengVIn community's list of mods for native Linux runtimes.
//!
//! PengVIn's own installer reads the same one. Its maintainers take additions
//! by merge request, but **nobody signs the list and nobody vouches for a mod
//! in it**. The page says so and links the exact code. What this module can do
//! is hold an entry to what it says: a file has the digest the list gives, a
//! source is the commit the list names, and both come from the community's
//! project or from GitHub and from nowhere else. An entry that asks for another
//! server is left out.
//!
//! What is stored is the list, the commit it is from and the state of every
//! mod's folder at that commit, which tells a changed mod from an unchanged one.

use super::catalogue::{
    Asset, Catalogue, Entry, Kind, List, MAX_BYTES, MAX_ENTRIES, Requirement, Version, below,
    is_date, is_id, is_inside, named, publisher, shortened, store, unchanged,
};
use super::gallery::Wanted;
use super::native::{Making, Native, Pack, Place, Source};
use crate::build_tools;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const PROJECT: &str = "https://git.gtahub.st/pengvin-community/pengvin-community-mods";
const API: &str = "https://git.gtahub.st/api/v1/repos/pengvin-community/pengvin-community-mods";
const BRANCH: &str = "main";
/// The format this launcher reads.
const SCHEMA: u64 = 1;

const MAX_ICON: usize = 16 * 1024;

/// Mods that are listed and would not work.
const LEFT_OUT: [&str; 5] = [
    // For playing with others: the game plays without network.
    "fastermp",
    // They need a script of theirs to be run first, and packages have none.
    "fruitbridge",
    "vicenet",
    // They start a program of their own, and no file in a package can be.
    "game-device",
    "leonida-outfitters",
];

/// The list as it was at one commit.
#[derive(Deserialize, Serialize)]
struct Stored {
    commit: String,
    /// When it was made.
    time: String,
    /// The version of Rust the project builds its mods with.
    rust: String,
    /// The Git ID of each folder.
    folders: BTreeMap<String, String>,
    list: Value,
}

/// An entry as it is published. PengVIn reads it the same way.
#[derive(Deserialize)]
struct Published {
    id: String,
    name: String,
    version: String,
    author: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    description: String,
    library: String,
    /// The mod's folder in the community's project.
    #[serde(default)]
    path: String,
    #[serde(default)]
    workspace: bool,
    /// The page of its own project, at a commit.
    #[serde(default)]
    source: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    hotkeys: Hotkeys,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    upstream: String,
    #[serde(default)]
    license: String,
    /// Its symbol, an SVG file.
    #[serde(default)]
    icon: String,
    #[serde(default)]
    updated: String,
    prebuilt: Option<PublishedFile>,
    #[serde(default)]
    assets: Vec<PublishedPack>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Hotkeys {
    Text(String),
    List(Vec<String>),
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self::List(vec![])
    }
}

/// A file by its address, or by its place among the releases of a project.
#[derive(Deserialize)]
struct PublishedFile {
    #[serde(default)]
    url: String,
    #[serde(default)]
    repo: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    asset: String,
    sha256: String,
    size: u64,
}

#[derive(Deserialize)]
struct PublishedPack {
    #[serde(flatten)]
    file: PublishedFile,
    extract: Vec<PublishedPlace>,
}

#[derive(Deserialize)]
struct PublishedPlace {
    from: String,
    to: String,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    length: u64,
}

impl PublishedFile {
    /// The file, if it is a release or a source archive on GitHub.
    fn read(self) -> Result<Asset, String> {
        let url = if self.url.is_empty() {
            format!(
                "https://github.com/{}/releases/download/{}/{}",
                self.repo, self.tag, self.asset
            )
        } else {
            self.url
        };
        let asset = Asset {
            url,
            sha256: self.sha256.to_ascii_lowercase(),
            size: self.size,
        };
        if publisher(&asset.url).is_none() {
            return Err(format!("{} is not a file of a GitHub project", asset.url));
        }
        if !asset.usable() {
            return Err(format!("{} has no usable digest or size", asset.url));
        }
        Ok(asset)
    }
}

impl PublishedPack {
    fn read(self, library: &str) -> Result<Pack, String> {
        let file = self.file.read()?;
        let mut places = vec![];
        for PublishedPlace {
            from,
            to,
            offset,
            length,
        } in self.extract
        {
            let top = to.split('/').next().unwrap_or_default();
            let own = [library, "mod.toml", super::domain::MANIFEST_FILE].contains(&top);
            if from.is_empty() || top.is_empty() || own || !is_inside(&from) || !is_inside(&to) {
                return Err(format!("{from:?} to {to:?} is not a place in its package"));
            }
            places.push(Place {
                from,
                to,
                part: (length > 0).then_some((offset, length)),
            });
        }
        Ok(Pack { file, places })
    }
}

/// `https://github.com/<owner>/<name>/tree/<commit>[/<folder>]`, in its three
/// parts.
fn linked(address: &str) -> Option<(String, String, String)> {
    let parts = below(address, "github.com")?;
    let [owner, name, "tree", commit, folder @ ..] = parts.as_slice() else {
        return None;
    };
    is_commit(commit).then(|| {
        (
            format!("https://github.com/{owner}/{name}"),
            (*commit).to_owned(),
            folder.join("/"),
        )
    })
}

fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|digit| digit.is_ascii_hexdigit())
}

/// A name for one file or folder that has no other meaning anywhere.
fn is_name(text: &str) -> bool {
    text.len() <= 100
        && !text.starts_with(['.', '-'])
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && !text.is_empty()
}

fn category(name: &str) -> String {
    match name.to_lowercase().as_str() {
        // As in the other list.
        "audio" => "music".into(),
        "runtime" => "tools".into(),
        other => shortened(other.to_owned(), 40),
    }
}

impl Published {
    /// `others` are the folders of the other mods in the project.
    fn read(self, stored: &Stored, others: &[&str]) -> Result<Entry, String> {
        if !is_id(&self.id) || !self.requires.iter().all(|id| is_id(id)) {
            return Err("it or something it needs has no usable ID".into());
        }
        if !named(&self.name, 100) || !named(&self.author, 100) || !named(&self.version, 60) {
            return Err("its name, author or version is missing or too long".into());
        }
        if !is_name(&self.library) || !self.library.ends_with(".so") {
            return Err(format!("{:?} is not a library", self.library));
        }
        let packs = self
            .assets
            .into_iter()
            .map(|pack| pack.read(&self.library))
            .collect::<Result<Vec<_>, _>>()?;

        // What the author built comes first, as in PengVIn. `state` changes
        // with anything the package is made of; `homepage` is who publishes it.
        let (making, homepage, code, state);
        if let Some(file) = self.prebuilt {
            let file = file.read()?;
            let project = publisher(&file.url).unwrap_or_default();
            homepage = format!("https://github.com/{project}");
            // Its source at that commit, or at least the release it is from.
            code = match linked(&self.source) {
                Some(_) => self.source,
                None => match file.url.rsplit_once('/') {
                    Some((release, _)) => release.replace("/releases/download/", "/releases/tag/"),
                    None => homepage.clone(),
                },
            };
            state = file.sha256.clone();
            making = Making::Ready(file);
        } else if !self.path.is_empty() {
            let folder = stored.folders.get(&self.path);
            let folder = folder
                .filter(|_| is_name(&self.path))
                .ok_or_else(|| format!("the folder {:?} is not there", self.path))?;
            homepage = format!("{PROJECT}/src/branch/{BRANCH}/{}", self.path);
            code = format!("{PROJECT}/src/commit/{}/{}", stored.commit, self.path);
            state = folder.clone();
            making = Making::Source(Source {
                repository: format!("{PROJECT}.git"),
                commit: stored.commit.clone(),
                part: self.workspace.then(|| self.id.clone()),
                others: others.iter().map(|other| (*other).to_owned()).collect(),
                folder: self.path,
                rust: stored.rust.clone(),
            });
        } else {
            let (project, commit, folder) = linked(&self.source)
                .ok_or_else(|| format!("{:?} is not a commit on GitHub", self.source))?;
            code = self.source;
            state = format!("{commit}/{folder}");
            making = Making::Source(Source {
                repository: format!("{project}.git"),
                commit,
                folder,
                part: None,
                others: vec![],
                rust: stored.rust.clone(),
            });
            homepage = project;
        }
        let files: Vec<_> = packs
            .iter()
            .map(|pack| (&pack.file.sha256, &pack.places))
            .collect();
        let mut identity = Sha256::new();
        identity.update(b"vi-launcher/native-mod/v1\0");
        identity.update(
            serde_json::to_vec(&(&self.version, &self.library, state, files))
                .map_err(|error| error.to_string())?,
        );
        let ready = match &making {
            Making::Ready(file) => file.size,
            Making::Source(_) => 0,
        };
        let asset = Asset {
            url: String::new(),
            sha256: format!("{:x}", identity.finalize()),
            size: ready + packs.iter().map(|pack| pack.file.size).sum::<u64>(),
        };

        let hotkeys = match self.hotkeys {
            Hotkeys::Text(text) => text,
            Hotkeys::List(keys) => keys.join(", "),
        };
        let day = self.updated.get(..10).filter(|day| is_date(day));
        Ok(Entry {
            kind: match self.category.as_str() {
                "Runtime" => Kind::Framework,
                _ => Kind::Mod,
            },
            categories: Some(category(self.category.trim()))
                .filter(|name| !name.is_empty())
                .into_iter()
                .collect(),
            id: self.id,
            name: self.name,
            author: self.author,
            license: shortened(self.license, 200),
            summary: shortened(self.summary, 300),
            description: shortened(self.description, 4000),
            how_to_use: shortened(self.notes.trim().to_owned(), 4000),
            controls: shortened(hotkeys.trim().to_owned(), 1000),
            // The list has none; `gallery` looks for them.
            pictures: vec![],
            icon: Some(self.icon).filter(|icon| icon.starts_with("<svg") && icon.len() <= MAX_ICON),
            // A text for people cannot be compared.
            hotkeys: vec![],
            requires: self
                .requires
                .into_iter()
                .map(|id| Requirement { id, min: None })
                .collect(),
            conflicts: vec![],
            downloads: 0,
            versions: vec![Version {
                version: self.version,
                released: day.unwrap_or_default().to_owned(),
                asset,
                tried: BTreeMap::new(),
                install: vec![],
                keep: vec![],
                changelog: String::new(),
                native: Some(Native {
                    library: self.library,
                    making,
                    packs,
                    code,
                    upstream: Some(self.upstream)
                        .filter(|page| super::catalogue::project(page).is_some())
                        .filter(|page| *page != homepage),
                }),
            }],
            homepage,
        })
    }
}

impl Stored {
    fn read(&self) -> Result<Catalogue, String> {
        let known = self.list["schema_version"].as_u64() == Some(SCHEMA);
        let part = |name: &str| self.list[name].as_array().cloned().unwrap_or_default();
        let values = [part("mods"), part("linked")].concat();
        if !known || values.is_empty() || values.len() > MAX_ENTRIES {
            return Err("the list of mods is not in the known format".into());
        }
        let folder = |value: &'_ Value| -> Option<String> {
            let path = value["path"].as_str()?;
            is_name(path).then(|| path.to_owned())
        };
        let mut seen = BTreeSet::new();
        let mut entries = vec![];
        for value in &values {
            if LEFT_OUT.iter().any(|id| value["id"] == **id) {
                continue;
            }
            // The parts of a workspace are built together.
            let together = value["workspace"].as_bool() == Some(true);
            let others: Vec<String> = values
                .iter()
                .filter(|other| other["id"] != value["id"])
                .filter(|other| !(together && other["workspace"].as_bool() == Some(true)))
                .filter_map(folder)
                .collect();
            let others: Vec<&str> = others.iter().map(String::as_str).collect();
            let read = Published::deserialize(value)
                .map_err(|error| error.to_string())
                .and_then(|entry| entry.read(self, &others));
            match read {
                Ok(entry) if seen.insert(entry.id.clone()) => entries.push(entry),
                Ok(_) => {}
                Err(error) => eprintln!("The mod {} is left out: {error}", value["id"]),
            }
        }
        Ok(Catalogue {
            list: List::Native,
            generated: self.time.clone(),
            entries,
        })
    }
}

fn load(path: &Path) -> Option<Stored> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub(super) fn stored(path: &Path) -> Option<Catalogue> {
    load(path)?.read().ok()
}

/// The mods of the stored list, for finding their pictures.
pub(super) fn wanted(data: &Path) -> Option<Vec<Wanted>> {
    let stored = load(&List::Native.stored_at(data))?;
    let part = |name: &str| stored.list[name].as_array().cloned().unwrap_or_default();
    let mods = [part("mods"), part("linked")].concat();
    // The mod it was made from is the one that has pictures.
    let project = |entry: &Value| {
        let pages = ["upstream", "source"].map(|page| entry[page].as_str().unwrap_or_default());
        pages.iter().find_map(|page| {
            let [owner, name, ..] = below(page, "github.com")?[..] else {
                return None;
            };
            Some(format!("{owner}/{name}").to_ascii_lowercase())
        })
    };
    let read = |entry: &Value| {
        let text = |name: &str| entry[name].as_str().map(str::to_owned);
        Some(Wanted {
            id: text("id")?,
            name: text("name")?,
            author: text("author")?,
            project: project(entry),
        })
    };
    Some(mods.iter().filter_map(read).collect())
}

/// Fetches the list with `get` when there is a newer one, and returns whether
/// there was.
pub(super) fn update(
    path: &Path,
    get: impl Fn(&str, usize) -> Result<Vec<u8>, String>,
) -> Result<bool, String> {
    #[derive(Deserialize)]
    struct Branch {
        commit: Commit,
    }
    #[derive(Deserialize)]
    struct Commit {
        id: String,
        timestamp: String,
    }
    #[derive(Deserialize)]
    struct Tree {
        tree: Vec<Folder>,
        #[serde(default)]
        truncated: bool,
    }
    #[derive(Deserialize)]
    struct Folder {
        path: String,
        sha: String,
        r#type: String,
    }
    fn json<T: for<'a> Deserialize<'a>>(bytes: Vec<u8>) -> Result<T, String> {
        serde_json::from_slice(&bytes)
            .map_err(|error| format!("the list of mods cannot be read: {error}"))
    }

    let Branch { commit } = json(get(&format!("{API}/branches/{BRANCH}"), 1 << 20)?)?;
    if !is_commit(&commit.id) || !is_date(commit.timestamp.get(..10).unwrap_or_default()) {
        return Err("the list of mods is not in the known format".into());
    }
    if load(path).is_some_and(|known| known.commit == commit.id) {
        unchanged(path);
        return Ok(false);
    }
    let file = |name: &str| format!("{API}/raw/{name}?ref={}", commit.id);
    let list = json(get(&file("catalog.json"), MAX_BYTES)?)?;
    let rust = get(&file("rust-toolchain.toml"), 1 << 16)?;
    let rust = build_tools::channel_in(&String::from_utf8_lossy(&rust))
        .ok_or("the list of mods does not say which Rust its mods need")?;
    let tree: Tree = json(get(&format!("{API}/git/trees/{}", commit.id), MAX_BYTES)?)?;
    if tree.truncated {
        return Err("the list of mods has more folders than this version reads".into());
    }
    let stored = Stored {
        commit: commit.id,
        time: commit.timestamp,
        rust,
        folders: tree
            .tree
            .into_iter()
            .filter(|entry| entry.r#type == "tree")
            .map(|entry| (entry.path, entry.sha))
            .collect(),
        list,
    };
    stored.read()?;
    let text = serde_json::to_vec(&stored).map_err(|error| error.to_string())?;
    store(path, &[&text]).map_err(|error| format!("the list of mods cannot be stored: {error}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    const COMMIT: &str = "5282c034f584c458765d5747e4b97140d72ee366";

    /// A mod in the community's project.
    fn shared(id: &str) -> Value {
        json!({
            "id": id, "name": id.to_uppercase(), "version": "1.2", "author": "someone",
            "category": "Gameplay", "summary": "Does it.", "description": "Does it well.",
            "library": format!("lib{id}.so"), "path": id, "workspace": false,
            "requires": [], "hotkeys": "", "notes": ""
        })
    }

    /// One with a project of its own.
    fn linked(id: &str) -> Value {
        let mut entry = shared(id);
        entry.as_object_mut().unwrap().remove("path");
        entry["source"] = format!("https://github.com/someone/{id}/tree/{COMMIT}/mods/{id}").into();
        entry
    }

    fn file(address: &str) -> Value {
        json!({ "url": address, "sha256": "AB".repeat(32), "size": 1000 })
    }

    fn stored(mods: Vec<Value>, linked: Vec<Value>) -> Stored {
        Stored {
            commit: COMMIT.into(),
            time: "2026-12-25T15:03:03Z".into(),
            rust: "1.100.1".into(),
            folders: mods
                .iter()
                .filter_map(|entry| Some((entry["path"].as_str()?.into(), "f".repeat(40))))
                .collect(),
            list: json!({ "schema_version": 1, "mods": mods, "linked": linked }),
        }
    }

    fn read(mods: Vec<Value>, linked: Vec<Value>) -> Vec<Entry> {
        stored(mods, linked).read().unwrap().entries
    }

    fn native(entry: &Entry) -> &Native {
        entry.newest().native.as_ref().unwrap()
    }

    fn source(entry: &Entry) -> &Source {
        match &native(entry).making {
            Making::Source(source) => source,
            Making::Ready(file) => panic!("{file:?}"),
        }
    }

    #[test]
    fn a_mod_of_the_project_is_built_from_its_folder_alone() {
        let mut vise = shared("vise");
        vise["workspace"] = true.into();
        vise["category"] = "Runtime".into();
        let mut bridge = shared("vise-trailer");
        bridge["workspace"] = true.into();
        bridge["requires"] = json!(["vise"]);
        let mut radio = shared("radio");
        radio["category"] = "Audio".into();
        radio["hotkeys"] = json!(["F6", "RB + D-Pad Up"]);
        radio["notes"] = "Put songs into its folder.".into();
        radio["updated"] = "2026-12-24T01:23:34Z".into();
        let entries = read(vec![vise, bridge, radio], vec![linked("other")]);

        let [vise, bridge, radio, other] = &entries[..] else {
            panic!("{entries:?}");
        };
        assert_eq!((vise.kind, radio.kind), (Kind::Framework, Kind::Mod));
        assert_eq!(bridge.requires[0].id, "vise");
        assert_eq!(
            source(vise).others,
            ["radio"],
            "a workspace is built together"
        );
        assert_eq!(source(vise).part.as_deref(), Some("vise"));
        assert_eq!(source(radio).others, ["vise", "vise-trailer"]);
        assert_eq!(source(radio).part, None);
        assert_eq!(source(radio).commit, COMMIT);
        assert_eq!(source(radio).rust, "1.100.1");
        assert_eq!(
            native(radio).code,
            format!("{PROJECT}/src/commit/{COMMIT}/radio")
        );
        assert_eq!(radio.homepage, format!("{PROJECT}/src/branch/main/radio"));
        assert_eq!(radio.categories, ["music"]);
        assert_eq!(radio.how_to_use, "Put songs into its folder.");
        assert_eq!(radio.controls, "F6, RB + D-Pad Up");
        assert_eq!(radio.newest().released, "2026-12-24");
        assert_eq!(vise.newest().released, "");

        assert_eq!(
            source(other).repository,
            "https://github.com/someone/other.git"
        );
        assert_eq!(source(other).folder, "mods/other");
        assert_eq!(other.homepage, "https://github.com/someone/other");
        assert!(source(other).others.is_empty());
    }

    #[test]
    fn what_the_author_built_is_preferred_to_the_source() {
        let mut pets = linked("pets");
        pets["prebuilt"] = json!({
            "repo": "someone/pets", "tag": "v1", "asset": "pets.zip",
            "sha256": "ab".repeat(32), "size": 5000
        });
        pets["assets"] = json!([{
            "url": "https://github.com/else/sounds/releases/download/v3/sounds.zip",
            "sha256": "cd".repeat(32), "size": 700,
            "extract": [{ "from": "a", "to": "sounds/a", "offset": 4, "length": 6 },
                        { "from": "b", "to": "b" }]
        }]);
        let without = {
            let mut pets = pets.clone();
            pets["source"] = "".into();
            pets
        };
        let entries = read(vec![], vec![pets]);
        let pets = &entries[0];
        let Making::Ready(file) = &native(pets).making else {
            panic!("{pets:?}");
        };
        assert_eq!(
            file.url,
            "https://github.com/someone/pets/releases/download/v1/pets.zip"
        );
        assert!(native(pets).code.contains(COMMIT));
        assert_eq!(pets.newest().asset.size, 5700, "all that is downloaded");
        let places = &native(pets).packs[0].places;
        assert_eq!((places[0].part, places[1].part), (Some((4, 6)), None));

        assert_eq!(
            native(&read(vec![], vec![without])[0]).code,
            "https://github.com/someone/pets/releases/tag/v1"
        );
    }

    #[test]
    fn a_version_is_known_by_all_it_is_made_of() {
        let digest = |stored: &Stored| {
            let entry = stored.read().unwrap().entries.remove(0);
            entry.newest().asset.sha256.clone()
        };
        let known = stored(vec![shared("radio"), shared("other")], vec![]);
        let first = digest(&known);

        let mut later = stored(vec![shared("radio"), shared("other")], vec![]);
        later.commit = "b".repeat(40);
        later.folders.insert("other".into(), "0".repeat(40));
        assert_eq!(digest(&later), first, "only another mod changed");
        later.folders.insert("radio".into(), "0".repeat(40));
        assert_ne!(digest(&later), first);

        let mut packed = shared("radio");
        packed["assets"] = json!([file("https://github.com/a/b/releases/download/v1/s.zip")]);
        packed["assets"][0]["extract"] = json!([{ "from": "a", "to": "b" }]);
        let with = digest(&stored(vec![packed.clone()], vec![]));
        assert_ne!(with, first);
        packed["assets"][0]["extract"][0]["to"] = "c".into();
        assert_ne!(digest(&stored(vec![packed], vec![])), with);
    }

    #[test]
    fn an_entry_that_could_reach_anything_else_is_left_out() {
        type Change = fn(&mut Value);
        let changes: [(&str, Change); 14] = [
            ("another server", |entry| {
                entry["prebuilt"] = file("https://example.org/a/b/releases/download/v1/x.zip");
            }),
            ("another project of the same server", |entry| {
                entry["prebuilt"] = file("https://git.gtahub.st/a/b/releases/download/v1/x.zip");
            }),
            ("no digest", |entry| {
                entry["prebuilt"] = file("https://github.com/a/b/releases/download/v1/x.zip");
                entry["prebuilt"]["sha256"] = "".into();
            }),
            ("a folder outside", |entry| {
                entry["path"] = "../other".into()
            }),
            ("a folder that is not there", |entry| {
                entry["path"] = "gone".into();
            }),
            ("an option as a folder", |entry| {
                entry["path"] = "--config=x".into();
            }),
            ("a source elsewhere", |entry| {
                entry["path"] = "".into();
                entry["source"] = format!("https://example.org/a/b/tree/{COMMIT}").into();
            }),
            ("a branch as a source", |entry| {
                entry["path"] = "".into();
                entry["source"] = "https://github.com/a/b/tree/main".into();
            }),
            ("a library elsewhere", |entry| {
                entry["library"] = "../libradio.so".into();
            }),
            ("a program as library", |entry| {
                entry["library"] = "radio.sh".into();
            }),
            ("an ID with a path", |entry| entry["id"] = "a/b".into()),
            ("a need with a path", |entry| {
                entry["requires"] = json!(["../b"]);
            }),
            ("a pack outside the package", |entry| {
                entry["assets"] =
                    json!([file("https://github.com/a/b/releases/download/v1/s.zip")]);
                entry["assets"][0]["extract"] = json!([{ "from": "a", "to": "../b" }]);
            }),
            ("a pack over its library", |entry| {
                entry["assets"] =
                    json!([file("https://github.com/a/b/releases/download/v1/s.zip")]);
                entry["assets"][0]["extract"] = json!([{ "from": "a", "to": "libradio.so" }]);
            }),
        ];
        for (why, change) in changes {
            let mut list = stored(vec![shared("radio"), shared("other")], vec![]);
            change(&mut list.list["mods"][0]);
            let entries = list.read().unwrap().entries;
            let ids: Vec<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
            assert_eq!(ids, ["other"], "{why}");
        }
        let left_out = LEFT_OUT.map(shared).to_vec();
        assert!(read(left_out, vec![]).is_empty());
        // The first one of an ID counts.
        assert_eq!(read(vec![shared("pets"), shared("pets")], vec![]).len(), 1);
    }

    #[test]
    fn a_list_is_fetched_when_its_project_has_a_new_commit() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("lists/community.json");
        let asked = RefCell::new(vec![]);
        let fetch = |commit: &str, list: Value, truncated: bool| {
            asked.borrow_mut().clear();
            let branch = json!({
                "commit": { "id": commit, "timestamp": "2026-12-25T15:03:03Z" }
            });
            let tree = json!({
                "truncated": truncated,
                "tree": [{ "path": "radio", "sha": "f".repeat(40), "type": "tree" },
                         { "path": "README.md", "sha": "e".repeat(40), "type": "blob" }]
            });
            update(&path, |address, _| {
                let what = address.strip_prefix(API).unwrap();
                asked.borrow_mut().push(what.to_owned());
                Ok(match what.split(['?', '/']).nth(1).unwrap() {
                    "branches" => branch.to_string(),
                    "git" => tree.to_string(),
                    _ if what.contains("catalog") => list.to_string(),
                    _ => "[toolchain]\nchannel = \"1.100.1\"\n".into(),
                }
                .into_bytes())
            })
        };
        let list = json!({ "schema_version": 1, "mods": [shared("radio")] });
        assert_eq!(fetch(COMMIT, list.clone(), false), Ok(true));
        assert_eq!(asked.borrow().len(), 4);
        assert!(
            asked.borrow()[1..]
                .iter()
                .all(|what| what.ends_with(COMMIT))
        );
        let stored = super::stored(&path).unwrap();
        assert_eq!(stored.generated, "2026-12-25T15:03:03Z");
        assert_eq!(source(&stored.entries[0]).rust, "1.100.1");

        assert_eq!(fetch(COMMIT, list.clone(), false), Ok(false));
        assert_eq!(*asked.borrow(), ["/branches/main"]);

        // What cannot be used does not replace the one in use.
        let next = "b".repeat(40);
        let newer = json!({ "schema_version": 2, "mods": [shared("radio")] });
        assert!(fetch(&next, newer, false).is_err());
        assert!(fetch(&next, list.clone(), true).is_err());
        assert!(fetch("main", list.clone(), false).is_err());
        assert_eq!(load(&path).unwrap().commit, COMMIT);
        assert_eq!(fetch(&next, list, false), Ok(true));
        assert_eq!(load(&path).unwrap().commit, next);
    }
}
