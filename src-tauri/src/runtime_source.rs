//! What a project's own host last said about it.
//!
//! A project can disappear before the [runtime list](crate::runtime_list) says
//! so. When an install or update is refused, the host is asked about the
//! project itself: a release that is missing is not a project that is gone.
//! *Blocked* and *gone* are remembered for exactly that project page, until its
//! host answers again or the list names another page. Installed copies are not
//! touched, and nothing looks for a mirror.

use crate::runtime_install::{
    Published, Refused, Release, Wanted, curl, fetch_published, fetch_release,
};
use crate::runtime_list::Entry;
use crate::storage;
use crate::tools::Tools;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const DOCUMENT: &str = "runtime-sources.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Gone {
    Blocked,
    Missing,
}

#[derive(Debug, Deserialize, Serialize)]
struct Mark {
    project: String,
    gone: Gone,
}

fn marks(data: &Path) -> BTreeMap<String, Mark> {
    storage::json(&data.join(DOCUMENT)).unwrap_or_default()
}

/// Remembers what the host of `entry` said, or that it answers again. Losing
/// this costs one more refused install, so a failure is only logged.
fn remember(data: &Path, entry: &Entry, gone: Option<Gone>) {
    let mut marks = marks(data);
    let before = marks.remove(&entry.id);
    if before.is_none() && gone.is_none() {
        return;
    }
    if let Some(gone) = gone {
        let project = entry.web();
        marks.insert(entry.id.clone(), Mark { project, gone });
    }
    if let Err(error) = storage::write_json(&data.join(DOCUMENT), &marks) {
        eprintln!("The state of {} was not saved: {error}", entry.name);
    }
}

/// Why `entry` cannot be installed or updated, if its host said so.
pub fn reason(data: &Path, entry: &Entry) -> Option<String> {
    let mark = marks(data).remove(&entry.id)?;
    let host = entry.host_name();
    (mark.project == entry.web()).then(|| {
        let what = match mark.gone {
            Gone::Blocked => format!("{host} has blocked this project"),
            Gone::Missing => format!("This project is no longer on {host}"),
        };
        format!(
            "{what}, so it cannot be installed or updated. An installed copy keeps working. \
             If the project announces a new home, the runtime list will name it."
        )
    })
}

/// The release an install of `entry` takes.
pub fn release(
    tools: &Tools,
    data: &Path,
    entry: &Entry,
    wanted: Wanted,
) -> Result<Release, String> {
    let asked = fetch_release(tools, entry, wanted);
    answered(tools, data, entry, asked).map_err(|error| {
        let end = "Nothing was installed.";
        if error.ends_with(end) {
            error
        } else {
            format!("{error} {end}")
        }
    })
}

/// The versions of `entry` that can be installed, the newest first.
pub fn published(tools: &Tools, data: &Path, entry: &Entry) -> Result<Vec<Published>, String> {
    answered(tools, data, entry, fetch_published(tools, entry))
}

/// What a project's host answered. When it refuses, this finds out whether the
/// project itself is blocked or gone, and remembers it.
fn answered<T>(
    tools: &Tools,
    data: &Path,
    entry: &Entry,
    answer: Result<T, Refused>,
) -> Result<T, String> {
    let refused = match answer {
        Ok(answer) => {
            remember(data, entry, None);
            return Ok(answer);
        }
        Err(refused) => refused,
    };
    // A project marked before may be back without a usable release.
    let marked = marks(data).contains_key(&entry.id);
    if !marked && !matches!(refused.status, Some(403 | 404 | 410 | 451)) {
        return Err(refused.message);
    }
    let gone = match look_up(tools, entry) {
        Answer::Gone(gone) => gone,
        Answer::There => {
            remember(data, entry, None);
            return Err(refused.message);
        }
        Answer::Unclear => return Err(refused.message),
    };
    remember(data, entry, Some(gone));
    let host = entry.host_name();
    let what = match gone {
        Gone::Blocked => format!("{host} has blocked the project."),
        Gone::Missing => format!("the project is no longer on {host}."),
    };
    Err(format!("Could not get {}: {what}", entry.name))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    There,
    Gone(Gone),
    /// No answer, or one that says nothing about the project.
    Unclear,
}

/// Asks the host about the project itself.
fn look_up(tools: &Tools, entry: &Entry) -> Answer {
    ask(tools, entry).map_or(Answer::Unclear, |(status, body)| verdict(status, &body))
}

fn ask(tools: &Tools, entry: &Entry) -> Option<(u16, String)> {
    let output = curl(tools, "Installing runtimes")
        .ok()?
        // The answer's text matters here, also with an error status.
        .args(["--no-fail", "--max-time", "15", "--max-filesize", "1048576"])
        .args(["--write-out", "\n%{http_code}"])
        .arg(entry.api())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let answer = String::from_utf8_lossy(&output.stdout);
    let (body, status) = answer.rsplit_once('\n')?;
    Some((status.trim().parse().ok()?, body.to_owned()))
}

/// GitHub answers 451 for legal blocks and 403 for its own, which only the
/// text tells apart from its rate limit.
fn verdict(status: u16, body: &str) -> Answer {
    let blocked = || {
        serde_json::from_str::<Value>(body).is_ok_and(|answer| {
            answer["message"]
                .as_str()
                .is_some_and(|text| text.to_ascii_lowercase().contains("access blocked"))
        })
    };
    match status {
        200 => Answer::There,
        451 => Answer::Gone(Gone::Blocked),
        403 if blocked() => Answer::Gone(Gone::Blocked),
        404 | 410 => Answer::Gone(Gone::Missing),
        _ => Answer::Unclear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_install::catalog;
    use crate::runtime_list::{List, built_in, entry};
    use std::fs;

    const NEWEST: Wanted = Wanted::Newest { have: None };

    /// A `curl` that answers a release address with `release` and a project
    /// address with `project`: a status, then the text.
    fn host(dir: &Path, release: (u16, &str), project: (u16, &str)) -> Tools {
        let path = dir.join("curl");
        let script = format!(
            r#"#!/bin/sh
fail=1
for last; do [ "$last" = --no-fail ] && fail=0; done
echo "$last" >> '{log}'
case "$last" in
  */releases*) status={}; body='{}' ;;
  *) status={}; body='{}' ;;
esac
if [ $fail = 1 ]; then
  if [ $status -ge 400 ]; then echo "curl: (22) The requested URL returned error: $status" >&2; exit 22; fi
  printf '%s' "$body"
else
  printf '%s\n%s' "$body" $status
fi
"#,
            release.0,
            release.1,
            project.0,
            project.1,
            log = dir.join("asked").display(),
        );
        crate::tools::tests::program(&path, &script);
        Tools::new([("curl".to_owned(), path)].into())
    }

    fn unavailable(data: &Path, list: &List, id: &str) -> Option<String> {
        catalog(data, list, None)
            .into_iter()
            .find(|view| view.id == id)
            .unwrap()
            .unavailable
    }

    #[test]
    fn a_blocked_or_missing_project_is_marked_with_the_reason() {
        for (release_answer, project_answer, expected) in [
            ((451, ""), (451, "{}"), "git.victorybogdy.com has blocked"),
            ((404, ""), (404, "{}"), "no longer on git.victorybogdy.com"),
            (
                (403, ""),
                (403, r#"{"message":"Repository access blocked"}"#),
                "git.victorybogdy.com has blocked",
            ),
        ] {
            let data = tempfile::tempdir().unwrap();
            let bin = tempfile::tempdir().unwrap();
            let tools = host(bin.path(), release_answer, project_answer);
            let bogdy = entry("victory-bogdy").unwrap();
            assert_eq!(unavailable(data.path(), built_in(), &bogdy.id), None);
            let error = release(&tools, data.path(), bogdy, NEWEST).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(error.contains("Nothing was installed"), "{error}");
            let reason = unavailable(data.path(), built_in(), &bogdy.id).unwrap();
            assert!(reason.contains(expected), "{reason}");
            assert!(reason.contains("keeps working"), "{reason}");
            // Others are not affected, and only this host was asked.
            assert_eq!(unavailable(data.path(), built_in(), "larpcity"), None);
            let asked = fs::read_to_string(bin.path().join("asked")).unwrap();
            assert_eq!(asked.lines().count(), 2);
            assert!(
                asked.lines().all(
                    |address| address.starts_with("https://git.victorybogdy.com/api/v1/repos/")
                ),
                "{asked}"
            );
        }
    }

    /// A project without a usable release, a rate limit, a host in trouble or
    /// no network say nothing about the project.
    #[test]
    fn other_refusals_leave_the_entry_as_it_is() {
        for (release_answer, project_answer, expected) in [
            ((404, ""), (200, "{}"), "did not find the release"),
            (
                (403, ""),
                (403, r#"{"message":"API rate limit exceeded"}"#),
                "rate limit",
            ),
            ((404, ""), (503, ""), "did not find the release"),
            ((503, ""), (404, "{}"), "The download failed"),
        ] {
            let data = tempfile::tempdir().unwrap();
            let bin = tempfile::tempdir().unwrap();
            let tools = host(bin.path(), release_answer, project_answer);
            let larp = entry("larpcity").unwrap();
            let error = release(&tools, data.path(), larp, NEWEST).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert_eq!(unavailable(data.path(), built_in(), &larp.id), None);
        }
    }

    #[test]
    fn the_mark_ends_when_the_host_answers_or_the_project_moves() {
        let data = tempfile::tempdir().unwrap();
        let larp = entry("larpcity").unwrap();
        remember(data.path(), larp, Some(Gone::Blocked));
        assert!(unavailable(data.path(), built_in(), "larpcity").is_some());

        // The list names the project's new home.
        let mut moved = built_in().clone();
        let entry = moved
            .entries
            .iter_mut()
            .find(|entry| entry.id == "larpcity")
            .unwrap();
        entry.repo = "larpcity/new-home".into();
        assert_eq!(unavailable(data.path(), &moved, "larpcity"), None);

        // Its old host answers again, even without a release this launcher can
        // install. No answer at all does not end the mark.
        let bin = tempfile::tempdir().unwrap();
        let tools = host(bin.path(), (503, ""), (503, ""));
        release(&tools, data.path(), larp, NEWEST).unwrap_err();
        assert!(unavailable(data.path(), built_in(), "larpcity").is_some());
        let bin = tempfile::tempdir().unwrap();
        let tools = host(bin.path(), (200, "[]"), (200, "{}"));
        release(&tools, data.path(), larp, NEWEST).unwrap_err();
        assert_eq!(unavailable(data.path(), built_in(), "larpcity"), None);

        // A file that cannot be read counts as nothing known.
        fs::write(data.path().join(DOCUMENT), b"{\"larpcity\":").unwrap();
        assert_eq!(unavailable(data.path(), built_in(), "larpcity"), None);
        remember(data.path(), larp, Some(Gone::Missing));
        assert!(unavailable(data.path(), built_in(), "larpcity").is_some());
    }
}
