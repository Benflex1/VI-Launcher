//! A mod set as one line of text: which mods, in which version, by which
//! digest. The same line shares a set with somebody else (B09) and takes it to
//! another runtime (B06). It says what to look for, never where: files come
//! only from the signed list and the user's own library.

use super::catalogue::Catalogue;
use super::domain;
use super::library::ModRecord;
use super::offer::{Offer, Own, foreign_format};
use super::profiles::{DEFAULT_PROFILE, MAX_PROFILE_MODS};
use super::service::{ModService, NO_MODS_ENABLED, Target};
use serde::Serialize;

const MARK: &str = "vi-mods/1";
/// Of a digest, in the line. It only picks from what is already checked.
const DIGITS: usize = 16;
const MAX_TEXT: usize = 64 * 1024;
const NO_SET: &str = "This is not a list of mods. It starts with vi-mods/1.";

/// `id@version#digest`, the version being optional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub id: String,
    pub version: Option<String>,
    /// The start of the listed file's digest, or of the content of a mod from
    /// the user's disk.
    pub digest: String,
}

impl Wanted {
    fn of(record: &ModRecord) -> Self {
        let digest = record.source.asset.as_ref().unwrap_or(&record.digest);
        Self {
            id: record.id.clone(),
            version: record.version.clone(),
            digest: digest[..DIGITS].into(),
        }
    }

    fn is(&self, record: &ModRecord) -> bool {
        *self == Self::of(record)
    }

    fn write(&self) -> String {
        let version = self.version.as_deref().map(encoded);
        let version = version.map_or_else(String::new, |version| format!("@{version}"));
        format!("{}{version}#{}", self.id, self.digest)
    }

    fn read(word: &str) -> Option<Self> {
        let (name, digest) = word.split_once('#')?;
        let (id, version) = match name.split_once('@') {
            Some((id, version)) => (id, Some(decoded(version)?)),
            None => (name, None),
        };
        let hex = |digit: u8| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit);
        (domain::valid_id(id) && digest.len() == DIGITS && digest.bytes().all(hex)).then(|| Self {
            id: id.into(),
            version,
            digest: digest.into(),
        })
    }
}

fn encoded(version: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte);
    version
        .bytes()
        .map(|byte| match plain(byte) {
            true => char::from(byte).to_string(),
            false => format!("%{byte:02X}"),
        })
        .collect()
}

fn decoded(version: &str) -> Option<String> {
    let mut bytes = vec![];
    let mut rest = version.as_bytes();
    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let code = std::str::from_utf8(after.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(code, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(*first);
            rest = after;
        }
    }
    let version = String::from_utf8(bytes).ok()?;
    (!version.is_empty() && version.len() <= 200 && !version.chars().any(char::is_control))
        .then_some(version)
}

pub fn write(mods: &[Wanted]) -> String {
    std::iter::once(MARK.to_owned())
        .chain(mods.iter().map(Wanted::write))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads a line back. It may come out of a chat, in quotes or broken into
/// several lines, with something said before it.
pub fn read(text: &str) -> Result<Vec<Wanted>, String> {
    if text.len() > MAX_TEXT {
        return Err(NO_SET.into());
    }
    let mut words = text
        .split_whitespace()
        .map(|word| word.trim_matches(['`', '"', '\'', '“', '”']))
        .filter(|word| !word.is_empty())
        .skip_while(|word| !word.starts_with("vi-mods/"));
    match words.next() {
        Some(MARK) => {}
        Some(_) => return Err("This list of mods was made by a newer launcher.".into()),
        None => return Err(NO_SET.into()),
    }
    let mut mods: Vec<Wanted> = vec![];
    for word in words {
        let item = Wanted::read(word)
            .ok_or_else(|| format!("The list is damaged at “{word}”. Copy all of it again."))?;
        if mods.iter().all(|other| other.id != item.id) {
            mods.push(item);
        }
    }
    if mods.is_empty() {
        return Err("This list has no mods.".into());
    }
    if mods.len() > MAX_PROFILE_MODS {
        return Err(format!("A list can have {MAX_PROFILE_MODS} mods at most."));
    }
    Ok(mods)
}

/// What becomes of one mod of a set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "fate", rename_all = "camelCase")]
pub enum Fate {
    /// It is there and on, maybe in another version.
    On {
        has: Option<String>,
    },
    /// The list has it. `gets` is the version that is installed.
    Install {
        gets: String,
    },
    /// From the user's own library. Its code still has to be allowed here.
    Own,
    Missing {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetMod {
    pub id: String,
    pub name: String,
    /// The version in the set.
    pub version: Option<String>,
    #[serde(flatten)]
    pub fate: Fate,
}

/// What adding a mod set to an installation does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetOffer {
    pub mods: Vec<SetMod>,
    /// The mod profile they are added to.
    pub profile: String,
    /// `None` when there is nothing to install.
    pub offer: Option<Offer>,
}

impl ModService {
    /// The mods that are on in the profile Play uses, as one line.
    pub fn share(&self, installation: &str) -> Result<String, String> {
        let document = self.profiles()?;
        let mods = document
            .installations
            .get(installation)
            .and_then(|entry| Some(&entry.profiles[entry.active()?].mods))
            .ok_or(NO_MODS_ENABLED)?;
        let on = mods.iter().filter(|item| item.enabled);
        let mods: Vec<Wanted> = on
            .map(|item| Ok(Wanted::of(&self.library.record(&item.digest)?)))
            .collect::<Result<_, String>>()?;
        if mods.is_empty() {
            return Err(NO_MODS_ENABLED.into());
        }
        Ok(write(&mods))
    }

    /// Works out what adding `set` does. Needs no network and changes nothing.
    /// A mod that cannot be had is named with the reason and does not keep the
    /// others from being installed.
    pub fn set_offer(
        &self,
        targets: &[Target],
        catalogue: &Catalogue,
        installation: &str,
        set: &[Wanted],
    ) -> Result<SetOffer, String> {
        let target = Self::target(targets, installation)?;
        if let Some(reason) = target.availability.reason() {
            return Err(reason.to_owned());
        }
        let contract = target.availability.contract();
        let formats = contract.map_or(&[][..], |contract| &contract.formats);
        let (document, records) = (self.profiles()?, self.library.records());
        let profile = document
            .installations
            .get(installation)
            .and_then(|entry| Some(&entry.profiles[entry.active()?]));
        let work_out = |ids: &[String], own: &[Own]| {
            Self::work_out(target, catalogue, &document, &records, ids, own)
        };

        let mut ids: Vec<String> = vec![];
        let mut own: Vec<Own> = vec![];
        let mut mods = vec![];
        for item in set {
            let present = profile
                .and_then(|profile| profile.mods.iter().find(|had| had.id == item.id))
                .filter(|had| had.enabled)
                .and_then(|had| records.iter().find(|record| record.digest == had.digest));
            let ours = records.iter().find(|record| item.is(record));
            let listed = catalogue.entry(&item.id);
            let name = present
                .or(ours)
                .map(|record| record.name.clone())
                .or(listed.map(|entry| entry.name.clone()));
            // A mod from the user's disk stays what it is, even when the list
            // has one of that name.
            let disk = ours.filter(|record| record.source.asset.is_none());
            let fate = if let Some(record) = present {
                Fate::On {
                    has: record.version.clone(),
                }
            } else if let Some(record) = disk {
                let paths = record.files.iter().map(|file| file.path.as_str());
                match foreign_format(formats, paths) {
                    Some(format) => Fate::Missing {
                        reason: format!(
                            "It is a .{format} mod, which {} does not load.",
                            target.name
                        ),
                    },
                    None => {
                        own.push(Own {
                            id: record.id.clone(),
                            digest: record.digest.clone(),
                        });
                        Fate::Own
                    }
                }
            } else if let Some(entry) = listed {
                ids.push(item.id.clone());
                match work_out(&ids, &[]) {
                    Ok(_) => Fate::Install {
                        gets: entry.newest().version.clone(),
                    },
                    Err(reason) => {
                        ids.pop();
                        Fate::Missing { reason }
                    }
                }
            } else {
                Fate::Missing {
                    reason: "It is not in the list of mods. Ask whoever shared it for the file."
                        .into(),
                }
            };
            mods.push(SetMod {
                name: name.unwrap_or_else(|| item.id.clone()),
                id: item.id.clone(),
                version: item.version.clone(),
                fate,
            });
        }
        let nothing = ids.is_empty() && own.is_empty();
        Ok(SetOffer {
            mods,
            profile: profile
                .map_or(DEFAULT_PROFILE.1, |profile| &profile.name)
                .into(),
            offer: (!nothing).then(|| work_out(&ids, &own)).transpose()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(id: &str, version: Option<&str>, digest: &str) -> Wanted {
        Wanted {
            id: id.into(),
            version: version.map(Into::into),
            digest: digest.repeat(DIGITS),
        }
    }

    #[test]
    fn a_set_is_one_line_and_reads_back() {
        let set = [
            wanted("storm-season", Some("1.6.0-rc+2"), "a"),
            wanted("no_version", None, "0"),
            wanted("odd", Some("v2 (final) @ 100 % #é"), "f"),
        ];
        let line = write(&set);
        assert!(line.starts_with(
            "vi-mods/1 storm-season@1.6.0-rc+2#aaaaaaaaaaaaaaaa no_version#0000000000000000 odd@v2%20"
        ));
        assert_eq!(line.split(' ').count(), 4, "{line}");
        assert_eq!(read(&line).unwrap(), set);
        // Out of a chat.
        let quoted = format!("try these:\n`{}`\n", line.replace(' ', "\n  "));
        assert_eq!(read(&quoted).unwrap(), set);
        // Twice the same mod is one.
        assert_eq!(read(&format!("{line} odd#1111111111111111")).unwrap(), set);
    }

    #[test]
    fn a_line_that_is_none_says_so() {
        let refused = |text: &str| read(text).unwrap_err();
        assert_eq!(refused(""), NO_SET);
        assert_eq!(refused("https://example.com/mods"), NO_SET);
        assert_eq!(refused(&"x".repeat(MAX_TEXT + 1)), NO_SET);
        assert!(refused("vi-mods/2 pets#aaaaaaaaaaaaaaaa").contains("newer launcher"));
        assert!(refused("vi-mods/1").contains("no mods"));
        for word in [
            "pets",
            "pets#aaaa",
            "pets#AAAAAAAAAAAAAAAA",
            "../pets#aaaaaaaaaaaaaaaa",
            "pets@#aaaaaaaaaaaaaaaa",
            "pets@1%#aaaaaaaaaaaaaaaa",
            "pets@%0A#aaaaaaaaaaaaaaaa",
            "pets@%FF#aaaaaaaaaaaaaaaa",
        ] {
            let error = refused(&format!("vi-mods/1 {word}"));
            assert!(error.contains("damaged"), "{word}: {error}");
        }
        let many: String = (0..=MAX_PROFILE_MODS)
            .map(|at| format!(" mod-{at}#aaaaaaaaaaaaaaaa"))
            .collect();
        assert!(refused(&format!("{MARK}{many}")).contains("at most"));
    }
}
