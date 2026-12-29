//! The list of mods the launcher can offer.
//!
//! It is aVIary's registry: reviewed by its curators, published daily and
//! signed with an Ed25519 key. The signature decides, not the server: a list
//! is used only when it is the publisher's, and that is checked again every
//! time the stored copy is read. The date inside the signed list keeps a
//! server from handing out an older one.
//!
//! An entry can only say which file of the mod's own GitHub project belongs in
//! which place. Everything that asks for more, such as an installer or a
//! program of its own, is left out here, so nothing further on can offer it.
//! Nothing in this module downloads or installs a mod.
//!
//! Native Linux runtimes have a list of their own, which nobody signs: see
//! `community`. Both are a [`Catalogue`] in the end.
//!
//! Opening the list never waits for the network: [`current`] reads the stored
//! copy, [`refresh`] fetches a newer one at most once an hour.

use super::native::Native;
use super::{community, domain, gallery, package};
use crate::launcher_update;
use crate::tools::Tools;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Everything this module and `pictures` keep, in the data directory.
/// Disposable: it is fetched again when it is missing.
pub const FOLDER: &str = "mod-catalogue";
/// The format this launcher reads.
const SCHEMA: u64 = 1;
pub(super) const MAX_BYTES: usize = 24 * 1024 * 1024;
pub(super) const MAX_ENTRIES: usize = 10_000;
/// The largest mod that is offered.
const MAX_ASSET: u64 = 2 << 30;
pub(super) const MAX_PICTURES: usize = 8;
/// The list is asked for at most this often, whatever the outcome was.
const INTERVAL: Duration = Duration::from_secs(3600);

/// The two lists there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum List {
    /// aVIary's, of mods for the Windows game.
    #[default]
    Windows,
    /// The PengVIn community's, of mods for native Linux runtimes.
    Native,
}

impl List {
    pub(super) fn stored_at(self, data: &Path) -> PathBuf {
        data.join(FOLDER).join(match self {
            Self::Windows => "aviary.signed",
            Self::Native => "community.json",
        })
    }

    fn read(self, data: &Path) -> Option<Catalogue> {
        let path = self.stored_at(data);
        match self {
            Self::Windows => AVIARY.stored(&path).map(|(_, catalogue)| catalogue),
            Self::Native => {
                let mut list = community::stored(&path)?;
                gallery::fill(data, &mut list);
                if list.entry("vise").is_some()
                    && let Some(signed) = Self::Windows.read(data)
                {
                    list.add_vise_scripts(signed);
                }
                Some(list)
            }
        }
    }
}

/// A published list: whose signature counts and where it is read from.
struct Publisher {
    key: [u8; 32],
    /// The list's addresses, in the order they are tried. Right after a
    /// publication the first one can serve the new list with the old
    /// signature for some minutes, while the second serves both new.
    lists: &'static [Address],
}

struct Address {
    list: &'static str,
    signature: &'static str,
}

const AVIARY: Publisher = Publisher {
    // KKw72u6HhVBbzhwQ3R2Joe+0QqtFpDpha4jct1qmIPM=
    key: [
        0x28, 0xac, 0x3b, 0xda, 0xee, 0x87, 0x85, 0x50, 0x5b, 0xce, 0x1c, 0x10, 0xdd, 0x1d, 0x89,
        0xa1, 0xef, 0xb4, 0x42, 0xab, 0x45, 0xa4, 0x3a, 0x61, 0x6b, 0x88, 0xdc, 0xb7, 0x5a, 0xa6,
        0x20, 0xf3,
    ],
    lists: &[
        Address {
            list: "https://raw.githubusercontent.com/CrumbleCode/aVIary-registry/published/index.json",
            signature: "https://raw.githubusercontent.com/CrumbleCode/aVIary-registry/published/index.json.sig",
        },
        Address {
            list: "https://api.github.com/repos/CrumbleCode/aVIary-registry/contents/index.json?ref=published",
            signature: "https://api.github.com/repos/CrumbleCode/aVIary-registry/contents/index.json.sig?ref=published",
        },
    ],
};

/// What a mod is: something to play with, or a loader other mods need.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Mod,
    Framework,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tried {
    Works,
    Untested,
    Broken,
}

/// Another mod this one needs, with the oldest version that will do.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Requirement {
    pub id: String,
    #[serde(default)]
    pub min: Option<String>,
}

/// The file of a version: always a release file or source archive of the mod's
/// own GitHub project. A version for native runtimes ([`Version::native`]) can
/// have several or none; there `sha256` stands for all it is made of, `size` for
/// all downloads together, and `url` is empty.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Asset {
    /// Whether the digest is one and the size can be true.
    pub(super) fn usable(&self) -> bool {
        domain::valid_digest(&self.sha256) && (1..=MAX_ASSET).contains(&self.size)
    }

    /// The file's own name, which [`below`] has made sure is one.
    pub fn file_name(&self) -> String {
        let last = self.url.rsplit('/').next().unwrap_or_default();
        let mut parts = last.split('%');
        let mut name = parts.next().unwrap_or_default().as_bytes().to_vec();
        for part in parts {
            let (code, rest) = part.split_at_checked(2).unwrap_or_default();
            name.extend(u8::from_str_radix(code, 16));
            name.extend(rest.as_bytes());
        }
        String::from_utf8_lossy(&name).into_owned()
    }
}

/// Which files of the archive go where: `from` is a pattern, `to` a folder
/// below `{exe}/` or `{mods}/`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Rule {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub version: String,
    /// `YYYY-MM-DD`, or empty.
    pub released: String,
    pub asset: Asset,
    /// What is known about runtimes, by the registry's names for them.
    pub tried: BTreeMap<String, Tried>,
    pub install: Vec<Rule>,
    /// Settings files the player may have changed.
    pub keep: Vec<String>,
    pub changelog: String,
    /// How the package of a mod for native runtimes is made.
    pub native: Option<Native>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub author: String,
    /// The project's page, which is also who publishes it.
    pub homepage: String,
    /// Empty when the list does not say.
    pub license: String,
    pub kind: Kind,
    pub categories: Vec<String>,
    pub summary: String,
    pub description: String,
    pub how_to_use: String,
    /// What its keys do, as a text for people. `hotkeys` are for comparing.
    pub controls: String,
    /// Addresses of pictures, for `pictures` only.
    pub pictures: Vec<String>,
    /// Its own symbol, an SVG file. The window only shows it as a picture, in
    /// which nothing can run or be loaded.
    pub icon: Option<String>,
    pub hotkeys: Vec<String>,
    pub requires: Vec<Requirement>,
    pub conflicts: Vec<String>,
    pub downloads: u64,
    /// The versions that can be offered, newest first. Never empty.
    pub versions: Vec<Version>,
}

impl Entry {
    pub fn newest(&self) -> &Version {
        &self.versions[0]
    }
}

/// A list that can be used: aVIary's only with its signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalogue {
    pub list: List,
    /// When it was made, `YYYY-MM-DDTHH:MM:SSZ`.
    pub generated: String,
    pub entries: Vec<Entry>,
}

impl Catalogue {
    /// Reuse only signed script recipes. The host and any existing port
    /// always come from PengVIn. Never fall back to an older script release.
    pub(super) fn add_vise_scripts(&mut self, signed: Catalogue) {
        for mut entry in signed.entries {
            if !matches!(entry.requires.as_slice(), [host] if host.id == "vise")
                || self.entry(&entry.id).is_some()
                || !package::script_recipe(entry.newest())
            {
                continue;
            }
            entry.versions.retain(package::script_recipe);
            for version in &mut entry.versions {
                for rule in &mut version.install {
                    rule.to = "{mods}/vise/scripts/".into();
                }
            }
            // Native ports have no comparable download counts.
            entry.downloads = 0;
            self.entries.push(entry);
        }
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// The mod with everything it needs, each after what it needs itself.
    pub fn with_needs<'a>(&'a self, entry: &'a Entry) -> Result<Vec<&'a Entry>, String> {
        fn visit<'a>(
            list: &'a Catalogue,
            entry: &'a Entry,
            seen: &mut BTreeSet<String>,
            order: &mut Vec<&'a Entry>,
        ) -> Result<(), String> {
            // Two mods that need each other are installed together.
            if !seen.insert(entry.id.clone()) {
                return Ok(());
            }
            for needed in &entry.requires {
                let (name, id) = (&entry.name, &needed.id);
                let other = list
                    .entry(id)
                    .ok_or_else(|| format!("{name} needs {id}, which is not in the list."))?;
                let newest = &other.newest().version;
                if let Some(min) = &needed.min
                    && compare(newest, min) == Ordering::Less
                {
                    return Err(format!(
                        "{name} needs {} {min}, and the list has {newest}.",
                        other.name
                    ));
                }
                visit(list, other, seen, order)?;
            }
            order.push(entry);
            Ok(())
        }
        let mut order = vec![];
        visit(self, entry, &mut BTreeSet::new(), &mut order)?;
        Ok(order)
    }
}

// ---------------------------------------------------------------- reading ---

/// A text in several languages; the launcher shows the English one.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Text {
    en: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Claims {
    hotkeys: Vec<String>,
}

/// An entry as it is published.
#[derive(Deserialize)]
struct Published {
    id: String,
    name: String,
    author: String,
    homepage: String,
    license: String,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    category: Vec<String>,
    summary: Text,
    #[serde(default)]
    description: Option<Text>,
    #[serde(default)]
    how_to_use: Option<Text>,
    #[serde(default)]
    images: Vec<String>,
    #[serde(default)]
    claims: Claims,
    #[serde(default)]
    requires: Vec<Requirement>,
    #[serde(default)]
    conflicts: Vec<String>,
    #[serde(default)]
    downloads: Option<u64>,
    versions: Vec<Value>,
}

#[derive(Deserialize)]
struct PublishedVersion {
    version: String,
    #[serde(default)]
    released: String,
    asset: Asset,
    #[serde(default)]
    builds: BTreeMap<String, Tried>,
    install: Vec<Rule>,
    #[serde(default)]
    keep_on_update: Vec<String>,
    #[serde(default)]
    changelog: Option<Text>,
}

/// What a version may say. Anything else it asks for, today an installer, a
/// program to start, settings in another mod's file or further downloads, is
/// something this launcher would silently not do.
const VERSION_KEYS: [&str; 10] = [
    "version",
    "released",
    "asset",
    "builds",
    "install",
    "keep_on_update",
    "changelog",
    "reviewed",
    "provides",
    "available",
];
const RULE_KEYS: [&str; 2] = ["from", "to"];

/// Whether `value` says nothing beyond `known`. An unknown key that is off or
/// empty changes nothing.
fn only(value: &Value, known: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.iter().all(|(key, value)| {
            known.contains(&key.as_str())
                || match value {
                    Value::Null | Value::Bool(false) => true,
                    Value::Array(items) => items.is_empty(),
                    Value::Object(items) => items.is_empty(),
                    _ => false,
                }
        })
    })
}

pub(super) fn is_id(text: &str) -> bool {
    (3..=50).contains(&text.len())
        && !text.starts_with('-')
        && !text.ends_with('-')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// One part of an address, without anything that has a meaning in one.
fn is_segment(text: &str) -> bool {
    !matches!(text, "" | "." | "..")
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-+~()!',@".contains(&byte))
}

/// An address below `https://<host>/`, split at the slashes. Percent signs
/// only stand for a character that is harmless in a file name.
pub(super) fn below<'a>(url: &'a str, host: &str) -> Option<Vec<&'a str>> {
    let path = url
        .strip_prefix("https://")?
        .strip_prefix(host)?
        .strip_prefix('/')?;
    let parts: Vec<&str> = path.split('/').collect();
    let safe = |part: &&str| {
        let mut rest = *part;
        let mut plain = String::new();
        while let Some((before, after)) = rest.split_once('%') {
            let code = after
                .get(..2)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            // Letters beyond ASCII, and the space, brackets and so on.
            if code.is_none_or(|code| code < 0x20 || b"./\\%?#:\x7f".contains(&code)) {
                return false;
            }
            plain.push_str(before);
            plain.push('_');
            rest = &after[2..];
        }
        plain.push_str(rest);
        is_segment(&plain)
    };
    (url.len() <= 500 && parts.iter().all(safe)).then_some(parts)
}

/// `owner/name` of a project's page on GitHub.
pub(super) fn project(homepage: &str) -> Option<String> {
    match below(homepage, "github.com")?.as_slice() {
        [owner, name] => Some(format!("{owner}/{name}").to_ascii_lowercase()),
        _ => None,
    }
}

/// The project whose release file or source archive an address names.
pub(super) fn publisher(url: &str) -> Option<String> {
    match below(url, "github.com")?.as_slice() {
        [owner, name, "releases", "download", _, _] | [owner, name, "archive", ..] => {
            Some(format!("{owner}/{name}"))
        }
        _ => None,
    }
}

/// Whether an address names a release file or source archive of `project`.
fn belongs(url: &str, project: &str) -> bool {
    publisher(url).is_some_and(|publisher| publisher.eq_ignore_ascii_case(project))
}

/// A path without a way out of the folder it belongs to.
pub(super) fn is_inside(path: &str) -> bool {
    path.len() <= 300
        && !path.starts_with('/')
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| !matches!(part, "." | ".."))
}

fn is_target(path: &str) -> bool {
    ["{exe}/", "{mods}/"]
        .iter()
        .find_map(|start| path.strip_prefix(start))
        .is_some_and(|rest| is_inside(rest) && !rest.contains(['{', '}', '*']))
}

pub(super) fn is_date(text: &str) -> bool {
    text.len() == 10
        && text.bytes().enumerate().all(|(at, byte)| match at {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// The first `limit` characters.
pub(super) fn shortened(text: String, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

impl PublishedVersion {
    /// `None` for a version that cannot be offered.
    fn read(value: &Value, project: &str) -> Result<Option<Version>, String> {
        let rules = value["install"].as_array().map(Vec::as_slice);
        let offered = value["available"].as_bool() != Some(false)
            && only(value, &VERSION_KEYS)
            && rules.is_some_and(|rules| {
                !rules.is_empty()
                    && rules.iter().all(|rule| {
                        only(rule, &RULE_KEYS)
                            && rule["from"].as_str().is_none_or(package::readable)
                    })
            })
            && value["asset"]["url"]
                .as_str()
                .is_some_and(|url| belongs(url, project));
        if !offered {
            return Ok(None);
        }
        let read = Self::deserialize(value).map_err(|error| error.to_string())?;
        if !read.asset.usable() {
            return Err(format!("{} has no usable digest or size", read.version));
        }
        if read.version.is_empty() || !is_segment(&read.version) || read.version.len() > 60 {
            return Err(format!("the version {:?} is not one", read.version));
        }
        if let Some(rule) = read
            .install
            .iter()
            .find(|rule| rule.from.is_empty() || !is_inside(&rule.from) || !is_target(&rule.to))
        {
            return Err(format!(
                "{:?} to {:?} leaves the mod folder",
                rule.from, rule.to
            ));
        }
        if let Some(rule) = read
            .install
            .iter()
            .find(|rule| package::is_pattern(&rule.from) && !rule.to.ends_with('/'))
        {
            return Err(format!("{:?} is not a folder", rule.to));
        }
        if !read.keep_on_update.iter().all(|path| is_target(path)) {
            return Err("it keeps files outside the mod folder".into());
        }
        Ok(Some(Version {
            version: read.version,
            released: Some(read.released)
                .filter(|day| is_date(day))
                .unwrap_or_default(),
            asset: read.asset,
            tried: read.builds,
            install: read.install,
            keep: read.keep_on_update,
            changelog: shortened(read.changelog.unwrap_or_default().en, 8000),
            native: None,
        }))
    }
}

/// Text in which numbers count as numbers, so `1.10` is after `1.9`.
fn natural(text: &str) -> Vec<(bool, u128, &str)> {
    let mut runs = vec![];
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let digit = first.is_ascii_digit();
        let end = rest
            .find(|next: char| next.is_ascii_digit() != digit)
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        runs.push(match digit.then(|| run.parse()) {
            Some(Ok(number)) => (true, number, ""),
            _ => (false, 0, run),
        });
        rest = after;
    }
    runs
}

/// Compares two version numbers of one mod.
pub fn compare(one: &str, other: &str) -> Ordering {
    let number = launcher_update::Version::parse;
    match (number(one), number(other)) {
        (Some(one), Some(other)) => one.cmp(&other),
        _ => {
            let text = |version: &'_ str| version.trim_start_matches('v').to_owned();
            natural(&text(one)).cmp(&natural(&text(other)))
        }
    }
}

/// Sorts by version number, because the order in the list says nothing. One
/// rule for all of a mod's versions: mixing them would not be an order.
fn newest_first(versions: &mut [Version]) {
    let number = |version: &Version| launcher_update::Version::parse(&version.version);
    let numbered = versions.iter().all(|version| number(version).is_some());
    versions.sort_by(|one, other| {
        let order = if numbered {
            number(other).cmp(&number(one))
        } else {
            let text = |version: &'_ Version| version.version.trim_start_matches('v').to_owned();
            natural(&text(other)).cmp(&natural(&text(one)))
        };
        order.then_with(|| other.released.cmp(&one.released))
    });
}

/// Whether a text can be a name: one line that is not too long.
pub(super) fn named(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= limit && !text.chars().any(char::is_control)
}

/// The entry, or `None` for one that has nothing to offer.
fn read_entry(value: &Value) -> Result<Option<Entry>, String> {
    let read = Published::deserialize(value).map_err(|error| error.to_string())?;
    if !is_id(&read.id) {
        return Err("it has no usable ID".into());
    }
    if !named(&read.name, 100) || !named(&read.author, 100) || !named(&read.license, 200) {
        return Err("its name, author or licence is missing or too long".into());
    }
    let is_ids = |mut ids: std::slice::Iter<'_, String>| ids.all(|id| is_id(id));
    if !read.requires.iter().all(|needed| is_id(&needed.id)) || !is_ids(read.conflicts.iter()) {
        return Err("it needs or excludes something that is not a mod".into());
    }
    // The game plays without network, and stays that way.
    if read
        .category
        .iter()
        .any(|category| matches!(category.as_str(), "coop" | "multiplayer"))
    {
        return Ok(None);
    }
    let Some(project) = project(&read.homepage) else {
        return Ok(None);
    };
    let mut versions = vec![];
    for value in &read.versions {
        versions.extend(PublishedVersion::read(value, &project)?);
    }
    if versions.is_empty() {
        return Ok(None);
    }
    newest_first(&mut versions);
    let mut pictures = read.images;
    pictures.retain(|url| below(url, "raw.githubusercontent.com").is_some());
    pictures.truncate(MAX_PICTURES);
    Ok(Some(Entry {
        id: read.id,
        name: read.name,
        author: read.author,
        homepage: read.homepage,
        license: read.license,
        kind: read.kind,
        categories: read.category,
        summary: shortened(read.summary.en, 300),
        description: shortened(read.description.unwrap_or_default().en, 4000),
        how_to_use: shortened(read.how_to_use.unwrap_or_default().en, 4000),
        controls: String::new(),
        pictures,
        icon: None,
        hotkeys: read.claims.hotkeys,
        requires: read.requires,
        conflicts: read.conflicts,
        downloads: read.downloads.unwrap_or(0),
        versions,
    }))
}

/// Reads a list. An entry with a mistake is left out, so one bad entry does
/// not take the others away; a list this launcher does not understand is
/// refused.
fn parse(bytes: &[u8]) -> Result<Catalogue, String> {
    #[derive(Deserialize)]
    struct Document {
        schema: u64,
        generated: String,
        mods: Vec<Value>,
    }
    let list: Document = serde_json::from_slice(bytes)
        .map_err(|error| format!("the list of mods cannot be read: {error}"))?;
    if list.schema > SCHEMA {
        return Err(format!(
            "the list of mods needs a newer Pierhead (format {})",
            list.schema
        ));
    }
    let time = list.generated.as_bytes();
    let dated = time.len() == 20
        && time[10] == b'T'
        && time[19] == b'Z'
        && is_date(list.generated.get(..10).unwrap_or_default());
    if list.schema != SCHEMA || !dated || list.mods.len() > MAX_ENTRIES {
        return Err("the list of mods is not in the known format".into());
    }
    let mut seen = BTreeSet::new();
    let mut entries = vec![];
    for value in &list.mods {
        match read_entry(value) {
            Ok(Some(entry)) if seen.insert(entry.id.clone()) => entries.push(entry),
            Ok(_) => {}
            Err(error) => eprintln!("The mod {} is left out: {error}", value["id"]),
        }
    }
    Ok(Catalogue {
        list: List::Windows,
        generated: list.generated,
        entries,
    })
}

// ---------------------------------------------------- signature and storage ---

impl Publisher {
    fn verify(&self, list: &[u8], signature: &str) -> Result<(), String> {
        let signed = VerifyingKey::from_bytes(&self.key).ok().and_then(|key| {
            let signature = BASE64.decode(signature.trim()).ok()?;
            let signature = Signature::from_slice(&signature).ok()?;
            key.verify_strict(list, &signature).ok()
        });
        signed.ok_or_else(|| "the list of mods does not carry its publisher's signature".into())
    }

    /// The stored signature and list as they were published, checked.
    fn signed(&self, path: &Path) -> Option<(String, Vec<u8>)> {
        let mut bytes = fs::read(path).ok()?;
        let end = bytes.iter().position(|byte| *byte == b'\n')?;
        let list = bytes.split_off(end + 1);
        let signature = std::str::from_utf8(&bytes[..end]).ok()?;
        self.verify(&list, signature).ok()?;
        Some((signature.to_owned(), list))
    }

    fn stored(&self, path: &Path) -> Option<(String, Catalogue)> {
        let (signature, list) = self.signed(path)?;
        Some((signature, parse(&list).ok()?))
    }

    /// Fetches a newer list with `get` and stores it at `path`. Returns whether
    /// there was one.
    fn update(
        &self,
        path: &Path,
        get: impl Fn(&str, usize) -> Result<Vec<u8>, String>,
    ) -> Result<bool, String> {
        let known = self.stored(path);
        let mut problem = None;
        for address in self.lists {
            let fetched = get(address.signature, 1024).and_then(|signature| {
                let signature = String::from_utf8_lossy(&signature).trim().to_owned();
                if known.as_ref().is_some_and(|(known, _)| *known == signature) {
                    return Ok(None);
                }
                let list = get(address.list, MAX_BYTES)?;
                self.verify(&list, &signature)?;
                Ok(Some((signature, list)))
            });
            match fetched {
                Ok(None) => {
                    unchanged(path);
                    return Ok(false);
                }
                Ok(Some((signature, list))) => {
                    let fetched = parse(&list)?;
                    if let Some((_, known)) = &known
                        && fetched.generated < known.generated
                    {
                        return Err(format!(
                            "the list of mods is older ({}) than the one in use ({})",
                            fetched.generated, known.generated
                        ));
                    }
                    // One file, so signature and list only change together.
                    store(path, &[signature.as_bytes(), b"\n", &list])
                        .map_err(|error| format!("the list of mods cannot be stored: {error}"))?;
                    return Ok(true);
                }
                // The first address says most: it is the one that usually works.
                Err(error) => {
                    problem.get_or_insert(error);
                }
            }
        }
        Err(problem.unwrap_or_default())
    }
}

/// Asked and unchanged, which counts as fetched.
pub(super) fn unchanged(path: &Path) {
    let _ = fs::File::options()
        .append(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
}

pub(super) fn store(path: &Path, parts: &[&[u8]]) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(path);
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    for part in parts {
        file.write_all(part)?;
    }
    file.persist(path)?;
    Ok(())
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

/// The mods of aVIary's stored list for `gallery`, also those that cannot be
/// installed on any runtime here.
fn pictured(data: &Path) -> Vec<gallery::Listed> {
    #[derive(Deserialize)]
    struct Document {
        mods: Vec<Value>,
    }
    let list = AVIARY.signed(&List::Windows.stored_at(data));
    let list = list.and_then(|(_, list)| serde_json::from_slice::<Document>(&list).ok());
    let mods = list.map_or_else(Vec::new, |list| list.mods);
    mods.iter()
        .filter_map(|value| gallery::Listed::deserialize(value).ok())
        .collect()
}

/// The newest list known, without the network. Read once and kept until the
/// stored copy changes, because the page asks for it often.
pub fn current(data: &Path, list: List) -> Option<Arc<Catalogue>> {
    /// The list and what `gallery` found.
    type Modified = (SystemTime, Option<SystemTime>, Option<SystemTime>);
    type Kept = BTreeMap<PathBuf, (Modified, Arc<Catalogue>)>;
    static KEPT: Mutex<Kept> = Mutex::new(BTreeMap::new());
    let path = list.stored_at(data);
    let signed = (list == List::Native)
        .then(|| modified(&List::Windows.stored_at(data)))
        .flatten();
    let modified = (
        modified(&path)?,
        modified(&gallery::stored_at(data)),
        signed,
    );
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, catalogue)) = kept.get(&path)
        && *at == modified
    {
        return Some(catalogue.clone());
    }
    let catalogue = Arc::new(list.read(data)?);
    kept.insert(path, (modified, catalogue.clone()));
    Some(catalogue)
}

/// Fetches the list when that is due, and returns whether it changed. The one
/// in use stays when a new one cannot be fetched or used.
pub fn refresh(tools: &Tools, data: &Path, list: List) -> Result<bool, String> {
    let changed = refresh_one(tools, data, list)?;
    if list == List::Native {
        match refresh_one(tools, data, List::Windows) {
            Ok(scripts) => return Ok(changed || scripts),
            Err(error) => eprintln!("Cannot refresh VISE scripts: {error}"),
        }
    }
    Ok(changed)
}

fn refresh_one(tools: &Tools, data: &Path, list: List) -> Result<bool, String> {
    // Held to the end, so two pages do not fetch it at the same time.
    static ATTEMPTS: [Mutex<Option<Instant>>; 2] = [Mutex::new(None), Mutex::new(None)];
    let mut attempt = ATTEMPTS[list as usize]
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let path = list.stored_at(data);
    let recent = modified(&path).is_some_and(|at| {
        // A clock set back does not stop updates.
        at.elapsed().is_ok_and(|age| age < INTERVAL)
    });
    // Without any list, opening the page again is a reason to try again.
    let tried = attempt.is_some_and(|at| at.elapsed() < INTERVAL) && modified(&path).is_some();
    if recent || tried {
        return Ok(false);
    }
    *attempt = Some(Instant::now());
    let get = |address: &str, limit: usize| get(tools, address, limit);
    match list {
        List::Windows => AVIARY.update(&path, get),
        List::Native => community::update(&path, get),
    }
}

/// Finds the pictures of the mods in the community's list, which names none, and
/// returns whether there are other ones than before. aVIary's own list has them.
pub fn refresh_pictures(tools: &Tools, data: &Path, list: List) -> Result<bool, String> {
    static ATTEMPT: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let Some(known) = current(data, list).filter(|_| list == List::Native) else {
        return Ok(false);
    };
    // Held to the end, so two pages do not look at the same time.
    let mut attempt = ATTEMPT.lock().unwrap_or_else(PoisonError::into_inner);
    let tried = |(at, of): &(Instant, String)| at.elapsed() < INTERVAL && *of == known.generated;
    if attempt.as_ref().is_some_and(tried) {
        return Ok(false);
    }
    *attempt = Some((Instant::now(), known.generated.clone()));
    gallery::update(data, &pictured(data), |address, limit| {
        get(tools, address, limit)
    })
}

fn get(tools: &Tools, address: &str, limit: usize) -> Result<Vec<u8>, String> {
    let output = crate::runtime_install::curl(tools, "Reading the list of mods")?
        .args(["--max-time", "60", "--compressed", "--max-filesize"])
        .arg(limit.to_string())
        // The interface answers with the file itself; other hosts ignore it.
        .args(["--header", "Accept: application/vnd.github.raw"])
        .arg(address)
        .output()
        .map_err(|error| format!("the HTTPS client could not start: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    if output.stdout.len() > limit {
        return Err("the server's answer is too large".into());
    }
    Ok(output.stdout)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use std::cell::RefCell;

    const LIST: &str = "https://first.example/index.json";
    const MIRROR: &str = "https://second.example/index.json";
    const PLACES: &[Address] = &[
        Address {
            list: LIST,
            signature: "https://first.example/index.json.sig",
        },
        Address {
            list: MIRROR,
            signature: "https://second.example/index.json.sig",
        },
    ];

    fn signer() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn publisher() -> Publisher {
        Publisher {
            key: signer().verifying_key().to_bytes(),
            lists: PLACES,
        }
    }

    fn version(number: &str) -> Value {
        json!({
            "version": number,
            "released": "2026-12-20",
            "asset": {
                "url": format!("https://github.com/Someone/Pets/releases/download/v{number}/pets.zip"),
                "sha256": "ab".repeat(32),
                "size": 1000
            },
            "builds": { "larpcity": "untested" },
            "install": [{ "from": "plugins/**", "to": "{mods}/" }],
            "keep_on_update": ["{mods}/pets.ini"],
            "changelog": { "en": "Better pets.", "nl": "Betere dieren." }
        })
    }

    pub(crate) fn published(id: &str) -> Value {
        json!({
            "schema": 1,
            "id": id,
            "name": "Companion Pets",
            "author": "Someone",
            "homepage": "https://github.com/someone/pets",
            "license": "MIT",
            "kind": "mod",
            "category": ["gameplay"],
            "summary": { "en": "A dog that follows you.", "nl": "Een hond." },
            "description": {},
            "how_to_use": null,
            "images": ["https://raw.githubusercontent.com/someone/pets/main/dog%20one.png"],
            "claims": { "files": [], "hotkeys": ["F6"] },
            "requires": [{ "id": "vise", "min": "0.9.5" }],
            "conflicts": [],
            "downloads": 406,
            "versions": [version("1.9.0"), version("1.10.0"), version("1.10.0-beta")]
        })
    }

    fn list(generated: &str, mods: Vec<Value>) -> Vec<u8> {
        json!({ "schema": 1, "generated": generated, "builds": [], "mods": mods })
            .to_string()
            .into_bytes()
    }

    pub(crate) fn catalogue(mods: Vec<Value>) -> Catalogue {
        parse(&list("2026-12-25T07:17:20Z", mods)).unwrap()
    }

    #[test]
    fn vise_scripts_preserve_native_ports_and_exclude_mixed_installs() {
        let mut host = published("vise");
        host["requires"] = json!([]);
        let mut native = catalogue(vec![host, published("existing")]);
        native.list = List::Native;
        let script = |id| {
            let mut item = published(id);
            for version in item["versions"].as_array_mut().unwrap() {
                version["keep_on_update"] = json!([]);
                version["install"] = json!([{"from":"scripts/**","to":"{exe}/scripts/"}]);
            }
            item
        };
        let mut mixed = script("mixed");
        mixed["versions"][1]["install"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from":"helper.dll","to":"{exe}/plugins/"}));
        let mut other = script("another");
        other["requires"] = json!([{"id":"vicehook"}]);
        let mut unrelated = script("unrelated");
        for version in unrelated["versions"].as_array_mut().unwrap() {
            version["install"][0]["from"] = "notscripts/**".into();
        }
        let signed = catalogue(vec![
            script("existing"),
            script("taxi"),
            mixed,
            other,
            unrelated,
        ]);
        let port = native.entry("existing").unwrap().clone();
        native.add_vise_scripts(signed);
        assert_eq!(native.entry("existing"), Some(&port));
        assert_eq!(native.entries.len(), 3);
        assert!(native.entry("taxi").is_some());
    }

    /// The only entry, after `change`.
    fn changed(change: impl FnOnce(&mut Value)) -> Option<Entry> {
        let mut entry = published("companion-pets");
        change(&mut entry);
        catalogue(vec![entry]).entries.pop()
    }

    #[test]
    fn an_entry_says_what_the_page_shows_and_what_an_install_needs() {
        let entry = changed(|_| {}).unwrap();
        assert_eq!(entry.summary, "A dog that follows you.");
        assert_eq!(entry.pictures.len(), 1);
        assert_eq!(entry.requires[0].min.as_deref(), Some("0.9.5"));
        assert_eq!(entry.downloads, 406);
        let newest = entry.newest();
        assert_eq!(newest.version, "1.10.0");
        assert_eq!(newest.tried["larpcity"], Tried::Untested);
        assert_eq!(newest.install[0].to, "{mods}/");
        assert_eq!(newest.asset.file_name(), "pets.zip");
        assert_eq!(newest.changelog, "Better pets.");
        let order: Vec<&str> = entry.versions.iter().map(|v| v.version.as_str()).collect();
        assert_eq!(order, ["1.10.0", "1.10.0-beta", "1.9.0"]);
    }

    #[test]
    fn versions_without_proper_numbers_are_sorted_as_text_with_numbers() {
        let entry = changed(|entry| {
            entry["versions"] = ["p11.99", "p11.187", "p9"].map(version).to_vec().into();
        });
        let order: Vec<String> = entry
            .unwrap()
            .versions
            .into_iter()
            .map(|v| v.version)
            .collect();
        assert_eq!(order, ["p11.187", "p11.99", "p9"]);
    }

    /// Everything that asks for more than putting files in place is not
    /// offered, also when this launcher has never heard of it.
    #[test]
    fn a_version_that_asks_for_more_than_files_is_left_out() {
        type Change = fn(&mut Value);
        let asks: [(&str, Change); 10] = [
            ("installer", |v| {
                v["installer"] = json!({ "file": "Setup.exe" })
            }),
            ("launch", |v| v["launch"] = json!([{ "from": "a.exe" }])),
            ("another mod's settings", |v| {
                v["ini"] = json!([{ "file": "{exe}/vise.ini" }])
            }),
            ("something new", |v| v["run_after"] = json!("setup.lua")),
            ("a program", |v| v["install"][0]["program"] = json!(true)),
            ("a web page", |v| v["install"][0]["web"] = json!(true)),
            ("nothing to place", |v| v["install"] = json!([])),
            ("gone", |v| v["available"] = json!(false)),
            ("an unknown pattern", |v| {
                v["install"][0]["from"] = json!("plugins/[ab].dll")
            }),
            ("another project's file", |v| {
                v["asset"]["url"] =
                    json!("https://github.com/other/pets/releases/download/v1/a.zip");
            }),
        ];
        for (what, change) in asks {
            let entry = changed(|entry| change(&mut entry["versions"][1])).unwrap();
            assert_eq!(entry.newest().version, "1.10.0-beta", "{what}");
            let none = changed(|entry| {
                entry["versions"] = json!([version("1.0.0")]);
                change(&mut entry["versions"][0]);
            });
            assert_eq!(none, None, "{what}");
        }
        // Said, but empty or off, it asks for nothing.
        let entry = changed(|entry| {
            entry["versions"][1]["launch"] = json!([]);
            entry["versions"][1]["installer"] = Value::Null;
            entry["versions"][1]["install"][0]["program"] = json!(false);
        });
        assert_eq!(entry.unwrap().newest().version, "1.10.0");
    }

    #[test]
    fn only_files_of_the_projects_own_github_page_are_offered() {
        for url in [
            "http://github.com/someone/pets/releases/download/v1/a.zip",
            "https://github.com.example.org/someone/pets/releases/download/v1/a.zip",
            "https://github.com@example.org/someone/pets/releases/download/v1/a.zip",
            "https://github.com/someone/pets/releases/download/../../../other/a/a.zip",
            "https://github.com/someone/pets/releases/download/%2e%2e/a.zip",
            "https://github.com/someone/pets/releases/download/v1/a.zip?token=1",
            "https://github.com/someone/pets/raw/main/a.zip",
            "https://git.gtahub.st/someone/pets/releases/download/v1/a.zip",
        ] {
            assert!(!belongs(url, "someone/pets"), "{url}");
        }
        for url in [
            "https://github.com/Someone/Pets/releases/download/v1.0+2/Pets%20(x64).zip",
            "https://github.com/someone/pets/archive/refs/tags/v1.zip",
        ] {
            assert!(belongs(url, "someone/pets"), "{url}");
        }
        assert_eq!(
            changed(|entry| entry["homepage"] = json!("https://git.gtahub.st/a/b")),
            None
        );
        let pictures = changed(|entry| {
            entry["images"] = json!([
                "https://git.gtahub.st/a/b/raw/one.png",
                "https://raw.githubusercontent.com/a/b/main/two.png",
                "https://raw.githubusercontent.com/a/b/../three.png",
                "file:///etc/passwd"
            ]);
        });
        assert_eq!(
            pictures.unwrap().pictures,
            ["https://raw.githubusercontent.com/a/b/main/two.png"]
        );
    }

    #[test]
    fn an_entry_with_a_mistake_does_not_take_the_others_away() {
        type Change = fn(&mut Value);
        let mistakes: [(&str, Change); 11] = [
            ("target above", |e| {
                e["versions"][0]["install"][0]["to"] = json!("{exe}/../up/")
            }),
            ("target elsewhere", |e| {
                e["versions"][0]["install"][0]["to"] = json!("/etc/")
            }),
            ("many files to one name", |e| {
                e["versions"][0]["install"][0]["to"] = json!("{mods}/a.dll")
            }),
            ("source above", |e| {
                e["versions"][0]["install"][0]["from"] = json!("../**")
            }),
            ("kept elsewhere", |e| {
                e["versions"][0]["keep_on_update"] = json!(["/home/a"])
            }),
            ("no digest", |e| {
                e["versions"][0]["asset"]["sha256"] = json!("")
            }),
            ("no size", |e| e["versions"][0]["asset"]["size"] = json!(0)),
            ("odd version", |e| {
                e["versions"][0]["version"] = json!("1/../2")
            }),
            ("odd ID", |e| e["id"] = json!("../pets")),
            ("odd need", |e| e["requires"] = json!([{ "id": "../vise" }])),
            ("no name", |e| e["name"] = json!(" ")),
        ];
        for (what, change) in mistakes {
            let mut wrong = published("companion-pets");
            change(&mut wrong);
            let read = catalogue(vec![
                wrong,
                published("bank-heist"),
                published("bank-heist"),
            ]);
            let ids: Vec<&str> = read.entries.iter().map(|e| e.id.as_str()).collect();
            assert_eq!(ids, ["bank-heist"], "{what}");
        }
        assert_eq!(changed(|entry| entry["category"] = json!(["coop"])), None);
    }

    #[test]
    fn a_list_in_another_format_is_refused() {
        let newer = br#"{"schema":2,"generated":"2026-12-25T07:17:20Z","mods":[]}"#;
        assert!(parse(newer).unwrap_err().contains("newer Pierhead"));
        for list in [
            &b"<html>"[..],
            br#"{"schema":1,"generated":"soon","mods":[]}"#,
            br#"{"schema":0,"generated":"2026-12-25T07:17:20Z","mods":[]}"#,
        ] {
            assert!(parse(list).is_err());
        }
    }

    fn stored_at(data: &Path) -> PathBuf {
        List::Windows.stored_at(data)
    }

    /// A server with what is given for each address, and what was asked of it.
    struct Server {
        files: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Server {
        fn new() -> Self {
            Self {
                files: BTreeMap::new(),
                asked: RefCell::default(),
            }
        }

        /// `signed` is the list the signature is for.
        fn serve(&mut self, address: &str, list: &[u8], signed: &[u8]) {
            let signature = BASE64.encode(signer().sign(signed).to_bytes());
            self.files.insert(address.into(), list.to_vec());
            self.files
                .insert(format!("{address}.sig"), format!("{signature}\n").into());
        }

        fn update(&self, data: &Path) -> Result<bool, String> {
            self.asked.borrow_mut().clear();
            publisher().update(&stored_at(data), |address, _| {
                self.asked.borrow_mut().push(address.to_owned());
                self.files
                    .get(address)
                    .cloned()
                    .ok_or_else(|| "no connection".to_owned())
            })
        }
    }

    #[test]
    fn a_signed_list_is_stored_and_fetched_again_only_when_it_changed() {
        let temp = tempfile::tempdir().unwrap();
        let mut server = Server::new();
        assert_eq!(server.update(temp.path()), Err("no connection".into()));
        assert!(publisher().stored(&stored_at(temp.path())).is_none());

        let first = list("2026-12-24T04:17:00Z", vec![published("companion-pets")]);
        server.serve(LIST, &first, &first);
        assert_eq!(server.update(temp.path()), Ok(true));
        let (_, stored) = publisher().stored(&stored_at(temp.path())).unwrap();
        assert_eq!(stored.entries.len(), 1);

        let before = modified(&stored_at(temp.path())).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(server.update(temp.path()), Ok(false));
        assert_eq!(*server.asked.borrow(), [format!("{LIST}.sig")]);
        assert!(
            modified(&stored_at(temp.path())).unwrap() > before,
            "it counts as fetched"
        );

        let second = list("2026-12-25T04:17:00Z", vec![]);
        server.serve(LIST, &second, &second);
        assert_eq!(server.update(temp.path()), Ok(true));
        assert!(
            publisher()
                .stored(&stored_at(temp.path()))
                .unwrap()
                .1
                .entries
                .is_empty()
        );

        // The old one is still signed, but nobody may bring it back.
        server.serve(LIST, &first, &first);
        assert!(server.update(temp.path()).unwrap_err().contains("older"));
        assert!(
            publisher()
                .stored(&stored_at(temp.path()))
                .unwrap()
                .1
                .entries
                .is_empty()
        );
    }

    #[test]
    fn a_list_without_its_publishers_signature_is_never_used() {
        let temp = tempfile::tempdir().unwrap();
        let old = list("2026-12-24T04:17:00Z", vec![]);
        let new = list("2026-12-25T04:17:00Z", vec![published("companion-pets")]);
        let mut server = Server::new();
        // Right after a publication: the new list with the old signature.
        server.serve(LIST, &new, &old);
        assert!(
            server
                .update(temp.path())
                .unwrap_err()
                .contains("signature")
        );
        assert!(!stored_at(temp.path()).exists());
        server.serve(MIRROR, &new, &new);
        assert_eq!(server.update(temp.path()), Ok(true));
        assert_eq!(
            publisher()
                .stored(&stored_at(temp.path()))
                .unwrap()
                .1
                .entries
                .len(),
            1
        );

        // The stored copy is checked as well.
        let path = stored_at(temp.path());
        let changed = String::from_utf8(fs::read(&path).unwrap())
            .unwrap()
            .replace("ab", "cd");
        fs::write(&path, changed).unwrap();
        assert!(publisher().stored(&stored_at(temp.path())).is_none());
        assert_eq!(server.update(temp.path()), Ok(true), "and replaced");

        // A list signed by someone else.
        assert!(AVIARY.stored(&stored_at(temp.path())).is_none());
        assert!(current(temp.path(), List::Windows).is_none());
    }

    /// `cargo test -- --ignored the_published_list` reads the real lists and
    /// some of their pictures into an empty folder, or the one in `LISTS`.
    #[test]
    #[ignore = "uses the network"]
    fn the_published_lists_can_be_read() {
        use super::super::pictures::{Size, picture};
        let temp = tempfile::tempdir().unwrap();
        let data = std::env::var_os("LISTS").map_or(temp.path().to_owned(), PathBuf::from);
        let tools = Tools::new(BTreeMap::new());
        let fetch = |list: List, some: usize| {
            let start = Instant::now();
            assert_eq!(refresh(&tools, &data, list), Ok(true));
            assert_eq!(refresh(&tools, &data, list), Ok(false));
            let fetched = start.elapsed();
            let found = refresh_pictures(&tools, &data, list);
            assert_eq!(found, Ok(list == List::Native));
            assert_eq!(refresh_pictures(&tools, &data, list), Ok(false));
            let found = start.elapsed() - fetched;
            let catalogue = current(&data, list).unwrap();
            let first = |entry: &Entry| entry.pictures.first().cloned();
            let pictures: Vec<String> = catalogue.entries.iter().filter_map(first).collect();
            println!(
                "{} mods from {} in {fetched:?}, {} with pictures in {found:?}",
                catalogue.entries.len(),
                catalogue.generated,
                pictures.len(),
            );
            assert!(catalogue.entries.len() > 60 && pictures.len() * 3 > catalogue.entries.len());
            let start = Instant::now();
            let addresses: Vec<&String> = pictures.iter().step_by(some).collect();
            let problems: Vec<String> = std::thread::scope(|threads| {
                let show = |address| picture(&tools, &data, address, Size::Small).err();
                let fetches: Vec<_> = addresses
                    .iter()
                    .map(|address| threads.spawn(move || show(address)))
                    .collect();
                fetches
                    .into_iter()
                    .zip(&addresses)
                    .filter_map(|(fetch, address)| {
                        Some(format!("{address}: {}", fetch.join().unwrap()?))
                    })
                    .collect()
            });
            println!(
                "{} pictures in {:?}, not shown: {problems:#?}",
                addresses.len(),
                start.elapsed()
            );
            assert!(problems.len() * 5 < addresses.len());
        };
        // As for somebody who only has a native runtime.
        fetch(List::Native, 1);
        fs::remove_file(List::Windows.stored_at(&data)).unwrap();
        fetch(List::Windows, 6);
    }
}
