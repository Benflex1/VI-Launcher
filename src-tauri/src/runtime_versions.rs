//! The versions of a runtime (roadmap R01): what its project publishes, whether
//! it stays on the one it has, and what the last change of version was.
//!
//! What is remembered can be lost without harm: an update is offered again, or
//! Play asks once whether a version can be trusted.

use crate::cancel::CancelToken;
use crate::launcher_update::{AUTO_INTERVAL, FAILURE_BACKOFF, Version};
use crate::radicle::{self, Told};
use crate::runtime_install::{Installed, Published, is_older, notes};
use crate::runtime_list::{Entry, Source};
use crate::session::Summary;
use crate::storage;
use crate::tools::Tools;
use crate::{pengvin_build, runtime_source};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Duration;

const DOCUMENT: &str = "runtime-versions.json";
const SCHEMA: u32 = 1;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Document {
    version: u32,
    /// Runtimes that keep the version they have.
    stays: BTreeSet<String>,
    changes: BTreeMap<String, Change>,
    /// When the projects were asked for newer versions, and what they said.
    looked: Option<u64>,
    /// One of them did not answer then.
    unanswered: bool,
    found: BTreeMap<String, Found>,
}

/// The versions after the installed one, as of the last look.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    /// The project that was asked, and the version there was then ([`key`]).
    project: String,
    have: String,
    newer: Vec<Published>,
}

/// So many newer versions are remembered, with so much text of each.
const NEWER: usize = 10;
const TEXT: usize = 16 * 1024;
/// How long a server may take to say what there is.
const PATIENCE: Duration = Duration::from_secs(30);

/// Why one of several things could not be looked up.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub name: String,
    pub reason: String,
}

/// The last time the launcher exchanged the version of a runtime.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub at: u64,
    /// The version that was replaced ([`key`]).
    pub from: String,
    /// The program of that version, when the user had trusted it.
    pub trusted: Option<String>,
    /// The user went back to it, so the replaced version is no way out.
    pub back: bool,
}

/// Names exactly one version of a runtime.
pub fn key(installed: &Installed) -> String {
    match &installed.built {
        Some(built) => built.commit.clone(),
        None => format!("{} {}", installed.tag, installed.sha256),
    }
}

fn load(data: &Path) -> Document {
    storage::json(&data.join(DOCUMENT))
        .ok()
        .filter(|document: &Document| document.version <= SCHEMA)
        .unwrap_or_default()
}

fn edit(data: &Path, change: impl FnOnce(&mut Document)) -> Result<(), String> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut document = load(data);
    change(&mut document);
    document.version = SCHEMA;
    storage::write_json(&data.join(DOCUMENT), &document)
        .map_err(|error| format!("Could not remember the choice of version: {error}"))
}

/// Whether the user keeps the runtime on its version.
pub fn stays(data: &Path, id: &str) -> bool {
    load(data).stays.contains(id)
}

pub fn set_stays(data: &Path, id: &str, stays: bool) -> Result<(), String> {
    edit(data, |document| {
        if stays {
            document.stays.insert(id.to_owned());
        } else {
            document.stays.remove(id);
        }
    })
}

/// Remembers that the version of a runtime was exchanged.
pub fn changed(data: &Path, id: &str, change: Change) -> Result<(), String> {
    edit(data, |document| {
        document.changes.insert(id.to_owned(), change);
    })
}

/// Forgets a runtime that was deleted.
pub fn forget(data: &Path, id: &str) {
    if let Err(error) = edit(data, |document| {
        document.stays.remove(id);
        document.changes.remove(id);
        document.found.remove(id);
    }) {
        eprintln!("{error}");
    }
}

/// The digest `kept` had when the user trusted it, if it is the version that was
/// replaced last.
pub fn trusted_before(data: &Path, id: &str, kept: &Installed) -> Option<String> {
    let change = load(data).changes.remove(id)?;
    (change.from == key(kept)).then_some(change.trusted)?
}

/// Whether `kept` is the way out after a failed start: it was replaced by the
/// present version, and that one has not gone well since.
pub fn is_way_out(data: &Path, id: &str, kept: &Installed, history: &[Summary]) -> bool {
    load(data).changes.get(id).is_some_and(|change| {
        !change.back
            && change.from == key(kept)
            && !history.iter().any(|session| {
                session.runtime_id == id && session.started >= change.at && session.went_well()
            })
    })
}

/// The versions after the installed one that the last look found, the newest
/// first. None for a runtime that stays, and none after its version or its
/// project changed.
pub fn newer(data: &Path, entry: &Entry, installed: &Installed) -> Vec<Published> {
    let mut document = load(data);
    if document.stays.contains(&entry.id) {
        return vec![];
    }
    document
        .found
        .remove(&entry.id)
        .filter(|found| found.project == entry.web() && found.have == key(installed))
        .map(|found| found.newer)
        .unwrap_or_default()
}

/// When the projects of the installed runtimes were last asked.
pub fn looked(data: &Path) -> Option<u64> {
    load(data).looked
}

/// Whether it is time to look again. Projects that did not answer are asked
/// earlier.
pub fn due(data: &Path, now: u64) -> bool {
    let document = load(data);
    let interval = match document.unanswered {
        true => FAILURE_BACKOFF,
        false => AUTO_INTERVAL,
    };
    document
        .looked
        .is_none_or(|at| now.saturating_sub(at) >= interval)
}

/// Asks the projects of these runtimes for newer versions, all at the same time,
/// and remembers the answers. Returns who did not answer; what was known about
/// those stays.
pub fn look(
    tools: &Tools,
    data: &Path,
    runtimes: &[(Entry, Installed)],
    now: u64,
) -> Result<Vec<Problem>, String> {
    let asked = |(entry, installed): &(Entry, Installed)| {
        published(tools, data, entry)
            .map(|versions| Found {
                project: entry.web(),
                have: key(installed),
                newer: after(entry, installed, versions),
            })
            .map_err(|reason| Problem {
                name: entry.name.clone(),
                reason,
            })
    };
    let answers: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = runtimes
            .iter()
            .map(|runtime| scope.spawn(move || asked(runtime)))
            .collect();
        threads.into_iter().map(|thread| thread.join()).collect()
    });
    let mut problems = vec![];
    edit(data, |document| {
        for ((entry, _), answer) in runtimes.iter().zip(answers) {
            match answer {
                Ok(Ok(found)) => {
                    document.found.insert(entry.id.clone(), found);
                }
                Ok(Err(problem)) => problems.push(problem),
                Err(_) => problems.push(Problem {
                    name: entry.name.clone(),
                    reason: "Looking for its versions failed.".into(),
                }),
            }
        }
        document.looked = Some(now);
        document.unanswered = !problems.is_empty();
    })?;
    Ok(problems)
}

/// Those of the published versions that an update of `installed` could take.
fn after(entry: &Entry, installed: &Installed, versions: Vec<Published>) -> Vec<Published> {
    let have = key(installed);
    let own = entry.source == Source::Radicle;
    let is_installed = |version: &Published| match own {
        true => version.id.starts_with(&have),
        false => version.id == installed.tag,
    };
    // A build that is not in the signed history is the user's own.
    if own && !versions.iter().any(is_installed) {
        return vec![];
    }
    versions
        .into_iter()
        .take_while(|version| !is_installed(version))
        .filter(|version| !version.prerelease && (own || !is_older(&version.id, &installed.tag)))
        .take(NEWER)
        .map(|mut version| {
            let end = version.changelog.floor_char_boundary(TEXT);
            version.changelog.truncate(end);
            version
        })
        .collect()
}

/// The versions of `entry` that can be installed, the newest first.
pub fn published(tools: &Tools, data: &Path, entry: &Entry) -> Result<Vec<Published>, String> {
    match entry.source {
        Source::Radicle => {
            let versions = buildable(signed_history(tools, &entry.repo)?);
            if versions.is_empty() {
                return Err(format!(
                    "The servers of {} did not say which versions there are. Try again later.",
                    entry.name
                ));
            }
            Ok(versions)
        }
        _ => runtime_source::published(tools, data, entry),
    }
}

/// The versions of PengVIn with a number that the launcher knows how to build.
fn buildable(versions: Vec<Published>) -> Vec<Published> {
    let first = Version::parse(pengvin_build::FIRST);
    versions
        .into_iter()
        .filter(|version| Version::parse(number(&version.version)) >= first)
        .collect()
}

/// `0.3.3` of `0.3.3 hotfix`.
fn number(version: &str) -> &str {
    version.split(' ').next().unwrap_or_default()
}

/// The releases of a project on Radicle: the commits of its main branch, from
/// the one the maintainer signed. Their texts come from the server and are not
/// signed; a build checks that the commit it takes is in the signed history.
fn signed_history(tools: &Tools, project: &str) -> Result<Vec<Published>, String> {
    let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
    let signed = within(PATIENCE, |cancel| {
        radicle::signed_branch(tools, project, &radicle::SEEDS, scratch.path(), cancel)
    })?;
    let told = radicle::history(tools, &signed, project).unwrap_or_default();
    Ok(releases(&signed.commit, &told))
}

/// Runs something that can be cancelled, and cancels it after a while.
fn within<T>(
    limit: Duration,
    work: impl FnOnce(&CancelToken) -> Result<T, String>,
) -> Result<T, String> {
    let cancel = CancelToken::new();
    let (done, wait) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let cancel = &cancel;
        scope.spawn(move || {
            if wait.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                cancel.cancel();
            }
        });
        let result = work(cancel);
        drop(done);
        match cancel.is_cancelled() {
            true => Err("Its servers did not answer in time. Try again later.".into()),
            false => result,
        }
    })
}

fn releases(signed: &str, told: &[Told]) -> Vec<Published> {
    let mut next = Some(signed);
    let mut list = vec![];
    for commit in told {
        if next != Some(commit.id.as_str()) {
            break;
        }
        next = commit.parents.first().map(String::as_str);
        list.push(Published {
            id: commit.id.clone(),
            version: name(commit),
            prerelease: false,
            released: day(commit.committer.time),
            size: 0,
            changelog: notes(&commit.description),
        });
    }
    if list.is_empty() {
        list.push(Published {
            id: signed.to_owned(),
            version: short(signed).to_owned(),
            prerelease: false,
            released: String::new(),
            size: 0,
            changelog: String::new(),
        });
    }
    list
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// `0.3.3 hotfix` for a commit called "# PengVIn 0.3.3 hotfix". Without a
/// version number in its title it is named by its ID.
fn name(commit: &Told) -> String {
    let mut words = commit
        .summary
        .split_whitespace()
        .skip_while(|word| Version::parse(word).is_none());
    match words.next() {
        Some(number) if words.next() == Some("hotfix") => format!("{number} hotfix"),
        Some(number) => number.to_owned(),
        None => short(&commit.id).to_owned(),
    }
}

/// The day of a Unix time, as `2026-12-26` (Howard Hinnant's `civil_from_days`).
fn day(seconds: u64) -> String {
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let of_era = days % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchKind;
    use crate::runtime_install::Built;

    fn told(id: &str, parent: &str, summary: &str) -> Told {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "summary": summary,
            "description": "## Fixed\n\n- Things\n",
            "parents": [parent],
            "committer": { "time": 1_798_243_200 },
        }))
        .unwrap()
    }

    #[test]
    fn a_choice_is_remembered_and_a_lost_document_does_no_harm() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        assert!(!stays(data, "larpcity"));
        set_stays(data, "larpcity", true).unwrap();
        set_stays(data, "bogdy", true).unwrap();
        set_stays(data, "bogdy", false).unwrap();
        assert!(stays(data, "larpcity") && !stays(data, "bogdy"));
        std::fs::write(data.join(DOCUMENT), "{").unwrap();
        assert!(!stays(data, "larpcity"));
        set_stays(data, "larpcity", true).unwrap();
        assert!(stays(data, "larpcity"));
        forget(data, "larpcity");
        assert!(!stays(data, "larpcity"));
    }

    #[test]
    fn only_the_version_that_was_replaced_is_trusted_and_a_way_out() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        let version = |tag: &str, commit: Option<&str>| Installed {
            tag: tag.into(),
            sha256: "ab".into(),
            built: commit.map(|commit| Built {
                git_ref: "main".into(),
                commit: commit.into(),
            }),
            ..Default::default()
        };
        let old = version("v1", None);
        let mut change = Change {
            at: 100,
            from: key(&old),
            trusted: Some("digest".into()),
            back: false,
        };
        assert_eq!(trusted_before(data, "larpcity", &old), None);
        changed(data, "larpcity", change.clone()).unwrap();
        assert_eq!(
            trusted_before(data, "larpcity", &old).as_deref(),
            Some("digest")
        );
        for other in [version("v2", None), version("v1", Some("0123"))] {
            assert_eq!(trusted_before(data, "larpcity", &other), None);
            assert!(!is_way_out(data, "larpcity", &other, &[]));
        }

        let session = |runtime: &str, started, seconds, outcome| Summary {
            runtime_id: runtime.into(),
            started,
            seconds,
            ..crate::tests::summary("one", LaunchKind::Play, outcome)
        };
        let out = |history: &[Summary]| is_way_out(data, "larpcity", &old, history);
        assert!(out(&[]));
        assert!(out(&[
            session("larpcity", 99, 600, "Completed"),
            session("bogdy", 200, 600, "Completed"),
            session("larpcity", 200, 5, "Completed"),
            session("larpcity", 200, 600, "Failed"),
        ]));
        assert!(!out(&[session("larpcity", 100, 60, "Stopped")]));
        change.back = true;
        changed(data, "larpcity", change).unwrap();
        assert!(!out(&[]));
    }

    #[test]
    fn a_projects_history_is_read_from_the_signed_commit_on() {
        let (a, b, c, d) = (
            "a".repeat(40),
            "b".repeat(40),
            "c".repeat(40),
            "d".repeat(40),
        );
        let history = [
            told(&d, &c, "# PengVIn 0.3.3 hotfix"),
            told(&c, &b, "PengVIn 0.3.3"),
            told(&b, &a, "Tidy up"),
            told(&a, "", "# PengVIn 0.3.0"),
        ];
        let versions = releases(&d, &history);
        let named: Vec<_> = versions.iter().map(|it| it.version.as_str()).collect();
        assert_eq!(named, ["0.3.3 hotfix", "0.3.3", "bbbbbbb", "0.3.0"]);
        assert_eq!(versions[0].id, d);
        assert_eq!(versions[0].released, "2026-12-26");
        assert_eq!(versions[0].changelog, "## Fixed\n\n- Things");
        let can: Vec<_> = buildable(versions).into_iter().map(|it| it.id).collect();
        assert_eq!(
            can,
            [d.clone(), c.clone()],
            "older ones are built differently"
        );

        // A server that tells of other commits is not believed.
        assert_eq!(releases(&d, &history[1..]).len(), 1);
        assert_eq!(releases(&d, &history[1..])[0].version, "ddddddd");
        let gap = [history[0].clone(), history[2].clone()];
        assert_eq!(releases(&d, &gap).len(), 1);
    }

    #[test]
    fn days_are_counted_as_the_calendar_does() {
        for (seconds, expected) in [
            (0, "1970-01-01"),
            (951_782_400, "2000-02-29"),
            (1_709_251_199, "2024-02-29"),
            (1_709_251_200, "2024-03-01"),
            (1_798_761_599, "2026-12-31"),
        ] {
            assert_eq!(day(seconds), expected);
        }
    }

    fn version(id: &str) -> Published {
        Published {
            id: id.into(),
            version: id.into(),
            prerelease: id.contains('-'),
            released: String::new(),
            size: 1,
            changelog: format!("What {id} changes"),
        }
    }

    fn installed(tag: &str) -> Installed {
        Installed {
            tag: tag.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_what_is_newer_and_final_is_an_update() {
        let list = crate::runtime_list::built_in();
        let larpcity = list.entry("larpcity").unwrap();
        let newer = |have: &str, published: &[&str]| -> Vec<String> {
            let versions = published.iter().map(|id| version(id)).collect();
            let found = after(larpcity, &installed(have), versions);
            found.into_iter().map(|version| version.id).collect()
        };
        let published = ["v1.5-rc.1", "v1.4.1", "v1.4.0", "v1.4-rc.2", "v1.3.1"];
        assert_eq!(newer("v1.3.1", &published), ["v1.4.1", "v1.4.0"]);
        assert_eq!(newer("v1.4-rc.2", &published), ["v1.4.1", "v1.4.0"]);
        for have in ["v1.4.1", "v1.5-rc.1"] {
            assert!(newer(have, &published).is_empty(), "{have}");
        }
        // A fix for an older version, a version that is no longer listed, and one
        // that was taken back.
        assert!(newer("v1.4-rc.2", &["v1.3.2", "v1.4-rc.2"]).is_empty());
        assert_eq!(newer("v1.0.0", &published), ["v1.4.1", "v1.4.0", "v1.3.1"]);
        assert!(newer("v1.6.0", &published).is_empty());

        let pengvin = list.entry("pengvin").unwrap();
        let built = |commit: &str| Installed {
            built: Some(Built {
                git_ref: "main".into(),
                commit: commit.into(),
            }),
            ..installed("0.3.1")
        };
        let history = || vec![version("cccc"), version("bbbb"), version("aaaa")];
        let ids = |found: Vec<Published>| found.into_iter().map(|it| it.id).collect::<Vec<_>>();
        assert_eq!(
            ids(after(pengvin, &built("aa"), history())),
            ["cccc", "bbbb"]
        );
        assert!(after(pengvin, &built("cc"), history()).is_empty());
        assert!(
            after(pengvin, &built("ffff"), history()).is_empty(),
            "the user's own"
        );
    }

    /// One host answers and one does not: its runtime keeps what was known.
    #[test]
    fn projects_are_asked_together_and_their_answers_remembered() {
        let temp = tempfile::tempdir().unwrap();
        let (data, curl) = (temp.path(), temp.path().join("curl"));
        let assets =
            r#"[{"name":"SHA256SUMS.txt","size":1},{"name":"larp-x-linux-FULL.zip","size":7}]"#;
        let script = format!(
            r#"#!/bin/sh
for last; do :; done
case "$last" in
  *larpcity*) printf '%s' '[{{"tag_name":"v1.4.0","prerelease":false,"body":"New","assets":{assets}}},{{"tag_name":"v1.3.1","prerelease":false,"assets":{assets}}}]' ;;
  *) echo 'curl: (28) Connection timed out' >&2; exit 28 ;;
esac
"#
        );
        crate::tools::tests::program(&curl, &script);
        let tools = Tools::new([("curl".to_owned(), curl)].into());
        let entry = |id| crate::runtime_list::entry(id).unwrap().clone();
        let (larpcity, bogdy) = (entry("larpcity"), entry("victory-bogdy"));
        let have = [
            (larpcity.clone(), installed("v1.3.1")),
            (bogdy.clone(), installed("v2.0.0")),
        ];
        edit(data, |document| {
            let known = Found {
                project: bogdy.web(),
                have: key(&have[1].1),
                newer: vec![version("v2.1.0")],
            };
            document.found.insert(bogdy.id.clone(), known);
        })
        .unwrap();
        assert!(due(data, 1_000_000));
        let problems = look(&tools, data, &have, 1_000_000).unwrap();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].name, "VIctory Bogdy");
        // Somebody did not answer, so they are asked again before the day is over.
        assert!(!due(data, 1_000_000 + FAILURE_BACKOFF - 1));
        assert!(due(data, 1_000_000 + FAILURE_BACKOFF));
        look(&tools, data, &have[..1], 1_000_000).unwrap();
        assert!(!due(data, 1_000_000 + AUTO_INTERVAL - 1));
        assert!(due(data, 1_000_000 + AUTO_INTERVAL));

        let ids = |entry: &Entry, tag: &str| -> Vec<String> {
            let found = newer(data, entry, &installed(tag));
            found.into_iter().map(|version| version.id).collect()
        };
        assert_eq!(ids(&larpcity, "v1.3.1"), ["v1.4.0"]);
        assert_eq!(newer(data, &larpcity, &have[0].1)[0].changelog, "New");
        assert_eq!(ids(&bogdy, "v2.0.0"), ["v2.1.0"], "what was known stays");
        // It was changed since, moved, or stays.
        assert!(ids(&larpcity, "v1.4.0").is_empty());
        let moved = Entry {
            repo: "somebody/else".into(),
            ..larpcity.clone()
        };
        assert!(ids(&moved, "v1.3.1").is_empty());
        set_stays(data, "larpcity", true).unwrap();
        assert!(ids(&larpcity, "v1.3.1").is_empty());
        set_stays(data, "larpcity", false).unwrap();
        assert_eq!(ids(&larpcity, "v1.3.1"), ["v1.4.0"]);
    }

    #[test]
    fn work_that_takes_too_long_is_cancelled() {
        let slow = |cancel: &CancelToken| {
            while !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok::<_, String>(())
        };
        let error = within(Duration::from_millis(5), slow).unwrap_err();
        assert!(error.contains("in time"), "{error}");
        assert_eq!(within(PATIENCE, |_| Ok(7)), Ok(7));
    }

    /// What the projects say today.
    #[test]
    #[ignore = "asks the hosts of the runtimes"]
    fn live_projects_tell_their_versions() {
        let temp = tempfile::tempdir().unwrap();
        let list = crate::runtime_list::built_in();
        std::thread::scope(|scope| {
            for id in ["larpcity", "victory-bogdy", "pengvin"] {
                let entry = list.entry(id).unwrap();
                scope.spawn(|| match published(&Tools::default(), temp.path(), entry) {
                    Ok(versions) => {
                        for it in versions {
                            println!(
                                "{} {:?} {} {} {} bytes, {} of notes",
                                entry.id,
                                it.version,
                                it.id,
                                it.released,
                                it.size,
                                it.changelog.len()
                            );
                        }
                    }
                    Err(error) => println!("{}: {error}", entry.id),
                });
            }
        });
    }
}
