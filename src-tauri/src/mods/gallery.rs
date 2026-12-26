//! Pictures for the mods of the community's list, which names none.
//!
//! aVIary's signed list knows many of the same mods and says which pictures
//! they have. For the others there is the README of the mod's own project on
//! GitHub, and what that shows is taken. Both only lead to addresses at GitHub.
//! `pictures` fetches and decodes them like those of the other list.
//!
//! A picture only counts when it is certain whose it is: a README that several
//! mods share is left alone, and a mod of the same name by somebody else is
//! another mod. A mod without any shows its symbol in the window.

use super::catalogue::{self, Catalogue, MAX_PICTURES, below, is_inside, project, store};
use super::community;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A README is read again after this long.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_README: usize = 1024 * 1024;
/// Requests at the same time.
const AT_ONCE: usize = 8;

/// A mod, as far as it takes to find its pictures.
#[derive(Debug)]
pub(super) struct Wanted {
    pub id: String,
    pub name: String,
    pub author: String,
    /// `owner/name` of its own project on GitHub, in small letters.
    pub project: Option<String>,
}

/// The same of a mod in aVIary's list, which also has the pictures.
#[derive(Debug, Deserialize)]
pub(super) struct Listed {
    id: String,
    name: String,
    author: String,
    homepage: String,
    #[serde(default)]
    images: Vec<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct Stored {
    /// What the README of a project shows.
    readmes: BTreeMap<String, Readme>,
    /// The pictures of each mod that has any.
    mods: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Readme {
    /// When it was read, in seconds.
    read: u64,
    pictures: Vec<String>,
}

pub(super) fn stored_at(data: &Path) -> PathBuf {
    data.join(catalogue::FOLDER).join("community-pictures.json")
}

fn load(data: &Path) -> Stored {
    fs::read(stored_at(data))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// Gives the mods of the community's list the pictures that were found.
pub(super) fn fill(data: &Path, list: &mut Catalogue) {
    let mut found = load(data).mods;
    for entry in &mut list.entries {
        entry.pictures = found.remove(&entry.id).unwrap_or_default();
        entry.pictures.retain(|address| usable(address));
        entry.pictures.truncate(MAX_PICTURES);
    }
}

// ----------------------------------------------------------------- matching ---

/// Only the letters and digits, so that "Real Places" is "real-places".
fn letters(name: &str) -> String {
    let letters = name.chars().filter(|letter| letter.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Whether `author` is one of those a text names, such as "ana (port by bo)".
fn names(text: &str, author: &str) -> bool {
    let words = |text: &str| {
        let words = text.split(|letter: char| !letter.is_alphanumeric());
        let words: Vec<String> = words
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        format!(" {} ", words.join(" "))
    };
    author.trim().len() > 2 && words(text).contains(&words(author))
}

/// Whether it is the same mod: called the same, and by the same people.
fn same(wanted: &Wanted, listed: &Listed) -> bool {
    let called = wanted.id == listed.id || letters(&wanted.name) == letters(&listed.name);
    let known = project(&listed.homepage);
    called && (known.is_some() && known == wanted.project || names(&wanted.author, &listed.author))
}

// ------------------------------------------------------------------ READMEs ---

/// Whether an address is one of a picture at GitHub: a file of a project, or
/// something its author put into a text there.
fn usable(address: &str) -> bool {
    let attached = |host: &str| below(address, host).is_some_and(|parts| parts.len() > 1);
    below(address, "raw.githubusercontent.com").is_some_and(|parts| parts.len() > 3)
        || attached("user-images.githubusercontent.com")
        || matches!(
            below(address, "github.com").as_deref(),
            Some(["user-attachments", "assets", _])
        )
}

/// The address of a picture that the README of `project` shows. `None` for
/// other servers, and for what is no picture of the mod.
fn address(shown: &str, project: &str) -> Option<String> {
    let shown = shown.split(['?', '#']).next()?;
    let address = if let Some(parts) = below(shown, "github.com") {
        match parts.as_slice() {
            [owner, name, "blob" | "raw", file @ ..] => format!(
                "https://raw.githubusercontent.com/{owner}/{name}/{}",
                file.join("/")
            ),
            _ => shown.to_owned(),
        }
    } else if shown.contains("://") {
        shown.to_owned()
    } else {
        let path = shown.trim_start_matches("./").trim_start_matches('/');
        if path.is_empty() || !is_inside(path) {
            return None;
        }
        let path = path.replace(' ', "%20");
        format!("https://raw.githubusercontent.com/{project}/HEAD/{path}")
    };
    let small = address.to_ascii_lowercase();
    // Vector files are not decoded, and these are signs that lead elsewhere.
    let sign = [
        "badge", "ko-fi", "kofi", "discord", "patreon", "paypal", "coffee", "donate",
    ];
    let of_the_mod = !small.ends_with(".svg") && !sign.iter().any(|sign| small.contains(sign));
    (of_the_mod && usable(&address)).then_some(address)
}

/// What stands between `![…](` and `)`.
fn in_markdown(text: &str) -> Option<&str> {
    let rest = text[text.find(']')?..].strip_prefix("](")?.trim_start();
    match rest.strip_prefix('<') {
        Some(rest) => rest.split('>').next(),
        None => rest
            .split(|end: char| end == ')' || end.is_whitespace())
            .next(),
    }
}

/// The `src` of the tag a text begins with.
fn in_tag(text: &str) -> Option<&str> {
    let tag = &text[..text.find('>')?];
    // The letters keep their places.
    let small = tag.to_ascii_lowercase();
    let at = small
        .match_indices("src=")
        .map(|(at, _)| at)
        .find(|at| small[..*at].ends_with(|before: char| before.is_ascii_whitespace()))?;
    let value = &tag[at + 4..];
    match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next(),
        _ => value.split_ascii_whitespace().next(),
    }
}

/// The pictures a README shows, in its order.
fn shown(readme: &str, project: &str) -> Vec<String> {
    let mut found = vec![];
    let mut rest = readme;
    while let Some(at) = rest.find(['!', '<']) {
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let picture = if rest.starts_with("![") {
            in_markdown(rest)
        } else if rest
            .get(..4)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("<img"))
        {
            in_tag(rest)
        } else {
            None
        };
        if let Some(address) = picture.and_then(|picture| address(picture.trim(), project))
            && !found.contains(&address)
        {
            found.push(address);
        }
        rest = &rest[1..];
    }
    found.truncate(MAX_PICTURES);
    found
}

// ----------------------------------------------------------------- updating ---

/// Finds the pictures of the mods in the community's stored list, in aVIary's
/// (`listed`) and in the READMEs, which `get` reads when they are not known or
/// old. Returns whether a mod has other pictures now.
pub(super) fn update(
    data: &Path,
    listed: &[Listed],
    get: impl Fn(&str, usize) -> Result<Vec<u8>, String> + Sync,
) -> Result<bool, String> {
    let Some(wanted) = community::wanted(data) else {
        return Ok(false);
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let known = load(data);
    let mut mods = BTreeMap::new();
    let mut readmes = BTreeMap::new();
    let mut open = vec![];
    for mod_ in &wanted {
        let mut pictures = if listed.is_empty() {
            // Without that list, what it said before stays.
            known.mods.get(&mod_.id).cloned().unwrap_or_default()
        } else {
            let entries = listed.iter().filter(|listed| same(mod_, listed));
            entries.flat_map(|listed| listed.images.clone()).collect()
        };
        pictures.retain(|address| usable(address));
        pictures.truncate(MAX_PICTURES);
        if !pictures.is_empty() {
            mods.insert(mod_.id.clone(), pictures);
            continue;
        }
        let Some(project) = &mod_.project else {
            continue;
        };
        let shared = |other: &&Wanted| other.project.as_ref() == Some(project);
        if wanted.iter().filter(shared).count() == 1 {
            open.push((mod_, project));
        }
    }
    let due: Vec<&String> = open
        .iter()
        .map(|(_, project)| *project)
        .filter(|project| {
            // A clock set back does not stop it.
            let read = known.readmes.get(*project).map(|readme| readme.read);
            read.is_none_or(|read| read > now || now - read > FRESH.as_secs())
        })
        .collect();
    for some in due.chunks(AT_ONCE) {
        let read = |project: &str| {
            let address = format!("https://raw.githubusercontent.com/{project}/HEAD/README.md");
            get(&address, MAX_README).ok()
        };
        let read = &read;
        let texts: Vec<Option<Vec<u8>>> = std::thread::scope(|threads| {
            let running: Vec<_> = some
                .iter()
                .map(|project| threads.spawn(move || read(project)))
                .collect();
            let ended = running.into_iter().map(|thread| thread.join());
            ended.map(|text| text.ok().flatten()).collect()
        });
        // No connection: the next ones would only wait for nothing too.
        if some.len() == AT_ONCE && texts.iter().all(Option::is_none) {
            break;
        }
        for (project, text) in some.iter().zip(texts) {
            if let Some(text) = text {
                let pictures = shown(&String::from_utf8_lossy(&text), project);
                readmes.insert(
                    (*project).clone(),
                    Readme {
                        read: now,
                        pictures,
                    },
                );
            }
        }
    }
    for (mod_, project) in open {
        // One that could not be read stays what it was.
        let readme = readmes.get(project).or_else(|| known.readmes.get(project));
        if let Some(readme) = readme.cloned() {
            if !readme.pictures.is_empty() {
                mods.insert(mod_.id.clone(), readme.pictures.clone());
            }
            readmes.insert(project.clone(), readme);
        }
    }
    let changed = mods != known.mods;
    if changed || !due.is_empty() {
        let text =
            serde_json::to_vec(&Stored { readmes, mods }).map_err(|error| error.to_string())?;
        store(&stored_at(data), &[&text])
            .map_err(|error| format!("the pictures of the mods cannot be stored: {error}"))?;
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "gallery_tests.rs"]
mod tests;
