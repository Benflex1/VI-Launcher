use crate::{
    adapters::{Family, hash_file},
    storage,
    tools::Tools,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Benchmark {
    id: String,
    suite: &'static str,
    variant: String,
    workload: String,
    backend: String,
    pacing: String,
    profile: String,
    valid: bool,
    fps: Option<f64>,
    one_percent_low: Option<f64>,
    tenth_percent_low: Option<f64>,
    hitches: Option<u64>,
    source: String,
    exe_hash: String,
    cache_set: String,
    window: Option<f64>,
}

fn field(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(500)
        .collect()
}

fn positive(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite() && *n > 0.0)
}

fn parse_victory(id: String, value: &Value) -> Benchmark {
    let coherent = value
        .pointer("/measurement/coherence/coherent")
        .and_then(Value::as_bool)
        != Some(false);
    let sample = |path| {
        if coherent {
            positive(value.pointer(path))
        } else {
            None
        }
    };
    Benchmark {
        id,
        suite: "Victory",
        variant: field(value, "/variant"),
        workload: field(value, "/workload"),
        backend: field(value, "/request/backend"),
        pacing: field(value, "/request/pacing"),
        profile: field(value, "/request/profile"),
        valid: coherent && value["valid"].as_bool().unwrap_or(false),
        fps: sample("/measurement/reported_fps")
            .or_else(|| sample("/measurement/frame_times/average_fps")),
        one_percent_low: sample("/measurement/frame_times/one_percent_low_fps"),
        tenth_percent_low: sample("/measurement/frame_times/point_one_percent_low_fps"),
        hitches: value
            .pointer("/measurement/hitches/ge50_ms")
            .and_then(Value::as_u64),
        source: field(value, "/measurement/fps_source"),
        exe_hash: field(value, "/request/exe_sha256"),
        cache_set: field(value, "/request/cache_set"),
        window: positive(value.pointer("/request/measure_s")),
    }
}

fn parse_cnf(id: String, value: &Value) -> Benchmark {
    let fps = positive(value.pointer("/metrics/real_fps"))
        .or_else(|| positive(value.pointer("/metrics/fps")));
    Benchmark {
        id,
        suite: "CNF",
        variant: field(value, "/preset"),
        workload: field(value, "/workload"),
        backend: field(value, "/backend"),
        pacing: field(value, "/pacing"),
        profile: field(value, "/console"),
        valid: (value["segment_done"] == true || value["valid"] == true)
            && value["errors"].as_u64() == Some(0)
            && fps.is_some(),
        fps,
        one_percent_low: positive(value.pointer("/metrics/low1_real_fps"))
            .or_else(|| positive(value.pointer("/metrics/low1_fps"))),
        tenth_percent_low: positive(value.pointer("/metrics/low01_fps")),
        hitches: value.pointer("/metrics/ge50_ms").and_then(Value::as_u64),
        source: "Real presents".into(),
        exe_hash: field(value, "/exe_sha256"),
        cache_set: field(value, "/cache_set"),
        window: positive(value.pointer("/metrics/duration_s")),
    }
}

pub fn benchmarks(games: &Path) -> Vec<Benchmark> {
    let mut result = vec![];
    for (relative, file, cnf) in [
        ("victory-bench/runs", "result.json", false),
        ("cnf-eval/bench/runs", "summary.json", true),
        ("cnf-eval/bench/openworld", "summary.json", true),
        ("cnf-eval/bench/mem-investigate", "summary.json", true),
    ] {
        let Ok(dir) = storage::checked_dir(games, Path::new(relative)) else {
            continue;
        };
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        let mut items: Vec<_> = items
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .collect();
        items.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));
        for entry in items.into_iter().take(60) {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !storage::id(&id) {
                continue;
            }
            let Ok(value) = storage::json::<Value>(&entry.path().join(file)) else {
                continue;
            };
            let id = if cnf { format!("CNF/{id}") } else { id };
            result.push(if cnf {
                parse_cnf(id, &value)
            } else {
                parse_victory(id, &value)
            });
        }
    }
    result.sort_by(|a, b| {
        b.id.split('/')
            .next_back()
            .cmp(&a.id.split('/').next_back())
    });
    result
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub id: String,
    pub archived: bool,
    name: String,
    kind: &'static str,
    bytes: u64,
    modified: u64,
}

pub fn artifacts(games: &Path) -> Vec<Artifact> {
    let groups = [
        ("cnf-eval/recordings", Some("input.jsonl"), "CNF input"),
        (
            "victory-bench/recordings",
            Some("input.jsonl"),
            "VIctory input",
        ),
        (
            "victory-xmem-runtime-97c995c-fg/captures",
            None,
            "GPU capture",
        ),
    ];
    let mut result = vec![];
    for (relative, filename, kind) in groups {
        let Ok(dir) = storage::checked_dir(games, Path::new(relative)) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries
            .flatten()
            .take(200)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        {
            let path = entry.path();
            let files: Vec<_> = if let Some(name) = filename {
                vec![path.join(name)]
            } else {
                let Ok(files) = fs::read_dir(&path) else {
                    continue;
                };
                files
                    .flatten()
                    .take(80)
                    .map(|file| file.path())
                    .filter(|file| file.extension().is_some_and(|ext| ext == "rgp"))
                    .collect()
            };
            for file in files {
                let Ok(metadata) = fs::symlink_metadata(&file) else {
                    continue;
                };
                if !metadata.is_file() {
                    continue;
                }
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |time| time.as_secs());
                let name = if filename.is_some() {
                    entry.file_name().to_string_lossy().into_owned()
                } else {
                    format!(
                        "{}/{}",
                        entry.file_name().to_string_lossy(),
                        file.file_name().unwrap_or_default().to_string_lossy()
                    )
                };
                use sha2::{Digest, Sha256};
                let id = format!("{:x}", Sha256::digest(format!("{kind}\0{name}")));
                result.push(Artifact {
                    id,
                    archived: false,
                    name,
                    kind,
                    bytes: metadata.len(),
                    modified,
                });
            }
        }
    }
    result.sort_by_key(|artifact| std::cmp::Reverse(artifact.modified));
    result.truncate(100);
    result
}

fn upstream(family: Family) -> Result<(&'static str, &'static str), String> {
    match family {
        Family::Cnf => Ok(("gamingwithhomie/larp", "&sha=linux-test")),
        Family::Victory => Ok(("lobomfz/VIctory-xmem", "")),
        Family::Mock => Err("Synthetic mode does not contact upstream services".into()),
    }
}

pub(crate) fn curl(
    tools: &Tools,
    url: &str,
    max_bytes: u64,
    destination: Option<&Path>,
) -> Result<Vec<u8>, String> {
    curl_for(
        tools,
        "Downloading runtime sources",
        url,
        max_bytes,
        destination,
    )
}

/// Like `curl`, with the purpose named in the "curl is missing" message.
pub(crate) fn curl_for(
    tools: &Tools,
    purpose: &str,
    url: &str,
    max_bytes: u64,
    destination: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let mut command = tools.command("curl", purpose)?;
    command
        .env_clear()
        .env("PATH", tools.path_env())
        .stdin(Stdio::null())
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--connect-timeout",
            "6",
            "--max-time",
            "35",
            "--max-filesize",
            &max_bytes.to_string(),
            "--user-agent",
            "VI-Launcher/0.1",
            "--request",
            "GET",
        ]);
    if let Some(path) = destination {
        command.arg("--output").arg(path);
    }
    let output = command
        .arg(url)
        .output()
        .map_err(|e| format!("HTTPS client unavailable: {e}"))?;
    if !output.status.success() {
        return Err(describe_failure(
            output.status.code(),
            &String::from_utf8_lossy(&output.stderr),
            url,
        ));
    }
    Ok(output.stdout)
}

/// Turns a failed `curl` run into one actionable sentence. The raw tool output
/// (exit codes, "curl: (22) ...") is never shown to users; HTTP statuses from
/// `--fail` are read from its message.
pub(crate) fn describe_failure(code: Option<i32>, stderr: &str, url: &str) -> String {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("the server");
    let status = stderr
        .split("returned error:")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|token| token.parse::<u16>().ok());
    match (status, code) {
        (Some(404 | 410), _) => format!(
            "{host} reports that this repository or release no longer exists or is private (HTTP {}). \
             It may have been renamed, removed or made private by its owner. Existing imported \
             runtimes are not affected; keep using them or check the project page.",
            status.unwrap_or(404)
        ),
        (Some(403 | 429), _) => format!(
            "{host} is limiting requests from this connection (HTTP {}). GitHub allows a small \
             number of anonymous requests per hour. Wait up to an hour and try again.",
            status.unwrap_or(403)
        ),
        (Some(401), _) => format!(
            "{host} requires sign-in for this resource (HTTP 401). VI Launcher does not sign in; \
             the project may have become private."
        ),
        (Some(code @ 500..=599), _) => {
            format!("{host} is having a problem right now (HTTP {code}). Try again later.")
        }
        (Some(code), _) => format!("{host} refused the request (HTTP {code}). Try again later."),
        (None, Some(6 | 7 | 28 | 35 | 52 | 55 | 56)) => format!(
            "Cannot reach {host}. Check your internet connection, VPN or proxy and try again."
        ),
        (None, Some(60 | 58 | 77 | 83)) => format!(
            "The secure connection to {host} could not be verified. Check the system date and \
             certificate store."
        ),
        (None, Some(63)) => {
            "The download was larger than the launcher allows and was stopped.".into()
        }
        (None, _) => format!("The request to {host} failed. Check your connection and try again."),
    }
}

/// Reads a GitHub JSON list. A JSON object is GitHub's error format, so its
/// message is translated instead of leaking a deserialization error.
pub(crate) fn parse_list(body: &[u8], repo: &str) -> Result<Vec<Value>, String> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(Value::Object(object)) => {
            let message = object
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            Err(if message.contains("rate limit") {
                "GitHub is limiting requests from this connection. Wait up to an hour and try again."
                    .to_owned()
            } else if message.contains("not found") {
                format!(
                    "The upstream project {repo} is not available. It may have been renamed, removed or made private."
                )
            } else {
                "GitHub returned an unexpected answer. Try again later.".to_owned()
            })
        }
        _ => Err("GitHub returned an unexpected answer. Try again later.".into()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    sha: String,
    message: String,
    date: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    tag: String,
    title: String,
    notes: String,
    date: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upstream {
    pub repo: &'static str,
    changes: Vec<Change>,
    releases: Vec<Release>,
    release_error: Option<String>,
    /// Set when the commit list is unavailable but releases were returned.
    change_error: Option<String>,
}

fn api_list(tools: &Tools, repo: &str, path: &str) -> Result<Vec<Value>, String> {
    parse_list(
        &curl(
            tools,
            &format!("https://api.github.com/repos/{repo}/{path}"),
            1024 * 1024,
            None,
        )?,
        repo,
    )
}

pub fn check(family: Family, tools: &Tools) -> Result<Upstream, String> {
    if family == Family::Mock {
        return Ok(Upstream {
            repo: "Synthetic upstream",
            changes: vec![Change {
                sha: MOCK_REVISION.into(),
                message: "Synthetic runtime update
Exercises build, validation and approval."
                    .into(),
                date: "2026-12-06".into(),
            }],
            releases: vec![],
            release_error: None,
            change_error: None,
        });
    }
    let (repo, branch) = upstream(family)?;
    let (changes, change_error) =
        match api_list(tools, repo, &format!("commits?per_page=8{branch}")) {
            Ok(list) => (
                list.iter()
                    .map(|value| Change {
                        sha: field(value, "/sha"),
                        message: field(value, "/commit/message"),
                        date: field(value, "/commit/committer/date"),
                    })
                    .filter(|change| is_sha(&change.sha))
                    .collect(),
                None,
            ),
            Err(error) => (Vec::new(), Some(error)),
        };
    let mut release_error = None;
    let releases = match api_list(tools, repo, "releases?per_page=5") {
        Ok(releases) => releases
            .iter()
            .map(|value| Release {
                tag: field(value, "/tag_name"),
                title: field(value, "/name"),
                notes: value["body"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(3000)
                    .collect(),
                date: field(value, "/published_at"),
            })
            .collect(),
        Err(error) => {
            release_error = Some(error);
            vec![]
        }
    };
    // Both sources failing means the project is unreachable: report the one
    // cause instead of an empty page.
    if let (Some(error), Some(_)) = (&change_error, &release_error) {
        return Err(error.clone());
    }
    Ok(Upstream {
        repo,
        changes,
        releases,
        release_error,
        change_error,
    })
}

pub const MOCK_REVISION: &str = "0436029000000000000000000000000000000001";

pub fn mock_executable() -> [u8; 128] {
    let mut pe = [0; 128];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 64;
    pe[64..68].copy_from_slice(b"PE\0\0");
    pe[68..70].copy_from_slice(&[0x64, 0x86]);
    pe[86] = 2;
    pe[88..90].copy_from_slice(&[0x0b, 0x02]);
    pe
}

fn is_sha(revision: &str) -> bool {
    revision.len() == 40
        && revision
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Staged {
    revision: String,
    sha256: String,
    location: String,
    workspace: Option<String>,
    #[serde(default)]
    built: bool,
}

pub(crate) fn update_group(family: Family, app: &Path) -> Result<(&'static str, PathBuf), String> {
    let repo = if family == Family::Mock {
        "mock"
    } else {
        upstream(family)?.0
    };
    Ok((repo, app.join("updates").join(repo.replace('/', "_"))))
}

pub(crate) fn checked_revision(revision: &str) -> Result<(), String> {
    if !is_sha(revision) {
        return Err("A full lowercase commit SHA is required".into());
    }
    Ok(())
}

pub fn staged(family: Family, app: &Path) -> Result<Vec<Staged>, String> {
    let (_, group) = update_group(family, app)?;
    let entries = match fs::read_dir(group) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error.to_string()),
    };
    let mut entries: Vec<_> = entries
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry
                    .path()
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(is_sha)
                && entry.path().extension().is_some_and(|ext| ext == "json")
        })
        .collect();
    entries.sort_by_key(|entry| {
        std::cmp::Reverse(entry.metadata().ok().and_then(|m| m.modified().ok()))
    });
    Ok(entries
        .into_iter()
        .take(30)
        .filter_map(|entry| {
            let mut item: Staged = storage::json(&entry.path()).ok()?;
            if !is_sha(&item.revision) || entry.path().file_stem()?.to_str()? != item.revision {
                return None;
            }
            item.built = storage::checked_dir(
                entry.path().parent()?,
                &Path::new(&item.revision).join("output"),
            )
            .ok()
            .is_some_and(|path| storage::regular_file(&path.join("runtime.exe")).is_ok());
            Some(item)
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedUsage {
    pub group: String,
    pub revision: String,
    pub bytes: u64,
    pub built: bool,
}

/// Lists every downloaded revision in every update group with its archive and workspace size.
pub fn staged_usage(
    app: &Path,
    seen: &mut std::collections::HashSet<(u64, u64)>,
) -> Vec<StagedUsage> {
    let Ok(root) = storage::checked_dir(app, Path::new("updates")) else {
        return vec![];
    };
    let mut result = vec![];
    for group in fs::read_dir(&root).into_iter().flatten().flatten() {
        let Some(name) = group.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !storage::id(&name) || !group.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(group.path()).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(revision) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| is_sha(stem) && path.extension().is_some_and(|ext| ext == "json"))
            else {
                continue;
            };
            let mut bytes = 0;
            for part in [
                format!("{revision}.json"),
                format!("{revision}.tar.gz"),
                revision.into(),
            ] {
                let part = group.path().join(part);
                if fs::symlink_metadata(&part).is_ok() {
                    bytes += storage::disk_usage(&part, seen).bytes;
                }
            }
            result.push(StagedUsage {
                group: name.clone(),
                revision: revision.into(),
                bytes,
                built: storage::checked_dir(&group.path(), &Path::new(revision).join("output"))
                    .is_ok_and(|output| storage::regular_file(&output.join("runtime.exe")).is_ok()),
            });
        }
    }
    result.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    result
}

/// Deletes a downloaded revision: its metadata, source archive and build workspace.
/// Activated runtimes live in the reviewed install tree, so this never affects them.
pub fn delete_staged(app: &Path, group: &str, revision: &str) -> Result<(), String> {
    checked_revision(revision)?;
    if !storage::id(group) {
        return Err("Invalid update group".into());
    }
    let dir =
        storage::checked_dir(app, &Path::new("updates").join(group)).map_err(|e| e.to_string())?;
    let _lock = storage::lock(&dir.join("updates.lock"))
        .map_err(|_| "Another update operation is active")?;
    let workspace = dir.join(revision);
    match fs::symlink_metadata(&workspace) {
        Ok(_) => storage::remove_tree(&dir, revision).map_err(|e| e.to_string())?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    for file in [format!("{revision}.tar.gz"), format!("{revision}.json")] {
        match fs::symlink_metadata(dir.join(&file)) {
            Ok(meta) if meta.is_file() => {
                fs::remove_file(dir.join(&file)).map_err(|e| e.to_string())?
            }
            Ok(_) => return Err("Unexpected entry in the update directory".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    storage::sweep_trash(&dir);
    fs::File::open(&dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())
}

pub fn stage(family: Family, revision: &str, app: &Path, tools: &Tools) -> Result<Staged, String> {
    let (repo, group) = update_group(family, app)?;
    checked_revision(revision)?;
    storage::private_dir(&app.join("updates")).map_err(|e| e.to_string())?;
    storage::private_dir(&group).map_err(|e| e.to_string())?;
    let _lock = storage::lock(&group.join("updates.lock"))
        .map_err(|_| "Another update operation is active")?;
    let dest = group.join(format!("{revision}.tar.gz"));
    let tmp = tempfile::NamedTempFile::new_in(&group).map_err(|e| e.to_string())?;
    if family == Family::Mock {
        use std::io::Write;
        tmp.as_file()
            .write_all(b"Synthetic source fixture")
            .map_err(|error| error.to_string())?;
    } else {
        curl(
            tools,
            &format!("https://codeload.github.com/{repo}/tar.gz/{revision}"),
            128 * 1024 * 1024,
            Some(tmp.path()),
        )?;
    }
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    let sha256 = hash_file(tmp.path()).map_err(|e| e.to_string())?;
    match tmp.persist_noclobber(&dest) {
        Ok(_) => {}
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            if hash_file(&dest).map_err(|e| e.to_string())? != sha256 {
                return Err("A different archive already exists for this commit".into());
            }
        }
        Err(e) => return Err(e.to_string()),
    }
    let workspace = group.join(revision);
    let meta = Staged {
        revision: revision.into(),
        sha256,
        location: dest.display().to_string(),
        workspace: workspace.is_dir().then(|| workspace.display().to_string()),
        built: false,
    };
    storage::write_json(&group.join(format!("{revision}.json")), &meta)
        .map_err(|e| e.to_string())?;
    Ok(meta)
}

pub(crate) fn verified_archive(group: &Path, revision: &str) -> Result<(Staged, PathBuf), String> {
    checked_revision(revision)?;
    let archive = group.join(format!("{revision}.tar.gz"));
    let meta: Staged =
        storage::json(&group.join(format!("{revision}.json"))).map_err(|e| e.to_string())?;
    if meta.revision != revision || hash_file(&archive).map_err(|e| e.to_string())? != meta.sha256 {
        return Err("The archive does not match the recorded download".into());
    }
    Ok((meta, archive))
}

pub fn prepare(family: Family, revision: &str, app: &Path) -> Result<Staged, String> {
    let (repo, group) = update_group(family, app)?;
    checked_revision(revision)?;
    let _lock = storage::lock(&group.join("updates.lock"))
        .map_err(|_| "The update directory is unavailable or busy")?;
    let (mut meta, archive) = verified_archive(&group, revision)?;
    let workspace = group.join(revision);
    if !workspace.exists() {
        let temp = tempfile::tempdir_in(&group).map_err(|e| e.to_string())?;
        for dir in ["reviewed-source", "target", "output"] {
            storage::private_dir(&temp.path().join(dir)).map_err(|e| e.to_string())?;
        }
        let instructions = format!(
            "VI Launcher build workspace

Repository: {repo}
Revision: {revision}
Archive: {}
Archive SHA-256: {}

Inspect the staged archive before unpacking it into reviewed-source.
Use a separately reviewed, sandboxed build recipe and direct build products to target.
Place the x64 Windows runtime at output/runtime.exe for static inspection.
Only a separately reviewed adapter can activate an installation.
",
            archive.display(),
            meta.sha256
        );
        fs::write(temp.path().join("BUILD.txt"), instructions).map_err(|e| e.to_string())?;
        fs::rename(temp.path(), &workspace).map_err(|e| e.to_string())?;
    }
    let checked = storage::checked_dir(&group, Path::new(revision)).map_err(|e| e.to_string())?;
    meta.workspace = Some(checked.display().to_string());
    storage::write_json(&group.join(format!("{revision}.json")), &meta)
        .map_err(|e| e.to_string())?;
    Ok(meta)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    revision: String,
    pub sha256: String,
    pub eligible: bool,
    bytes: u64,
}

pub(crate) fn inspect_executable(path: &Path, revision: &str) -> Result<Candidate, String> {
    let mut file = storage::regular_file(path).map_err(|e| e.to_string())?;
    let bytes = file.metadata().map_err(|e| e.to_string())?.len();
    if !(64..=512 * 1024 * 1024).contains(&bytes) {
        return Err("Candidate executable size is outside the inspection limits".into());
    }
    let mut dos = [0; 64];
    file.read_exact(&mut dos).map_err(|e| e.to_string())?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    if &dos[..2] != b"MZ" || offset < 64 || offset + 26 > bytes {
        return Err("Candidate does not contain a valid PE header".into());
    }
    let mut pe = [0; 26];
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut pe))
        .map_err(|e| e.to_string())?;
    let characteristics = u16::from_le_bytes(pe[22..24].try_into().unwrap());
    if &pe[..4] != b"PE\0\0"
        || pe[4..6] != [0x64, 0x86]
        || pe[24..26] != [0x0b, 0x02]
        || characteristics & 0x0002 == 0
        || characteristics & 0x2000 != 0
    {
        return Err("Candidate must be an x64 PE32+ executable".into());
    }
    file.rewind().map_err(|e| e.to_string())?;
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    if std::io::copy(&mut file.take(bytes + 1), &mut hasher).map_err(|e| e.to_string())? != bytes {
        return Err("Candidate executable changed during inspection".into());
    }
    Ok(Candidate {
        revision: revision.into(),
        sha256: format!("{:x}", hasher.finalize()),
        eligible: false,
        bytes,
    })
}

pub fn validate_candidate(family: Family, revision: &str, app: &Path) -> Result<Candidate, String> {
    let (_, group) = update_group(family, app)?;
    checked_revision(revision)?;
    let _lock = storage::lock(&group.join("updates.lock"))
        .map_err(|_| "The update directory is unavailable or busy")?;
    verified_archive(&group, revision)?;
    let output = storage::checked_dir(&group, &Path::new(revision).join("output"))
        .map_err(|e| e.to_string())?;
    inspect_executable(&output.join("runtime.exe"), revision)
}

#[cfg(test)]
mod tests {
    use super::{describe_failure, parse_list};

    const API: &str = "https://api.github.com/repos/o/r/releases";

    #[test]
    fn failures_are_translated_into_actionable_sentences() {
        let cases = [
            (
                Some(22),
                "curl: (22) The requested URL returned error: 404",
                "no longer exists",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 403",
                "limiting requests",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 429",
                "limiting requests",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 503",
                "try again later",
            ),
            (
                Some(6),
                "curl: (6) Could not resolve host: api.github.com",
                "Check your internet",
            ),
            (
                Some(28),
                "curl: (28) Operation timed out",
                "Check your internet",
            ),
            (
                Some(60),
                "curl: (60) SSL certificate problem",
                "could not be verified",
            ),
        ];
        for (code, stderr, expected) in cases {
            let message = describe_failure(code, stderr, API);
            assert!(
                message
                    .to_ascii_lowercase()
                    .contains(&expected.to_ascii_lowercase()),
                "{stderr} -> {message}"
            );
            assert!(
                !message.contains("curl"),
                "raw tool output leaked: {message}"
            );
            assert!(message.contains("api.github.com"));
        }
        assert!(describe_failure(None, "", API).contains("failed"));
    }

    #[test]
    fn github_error_objects_become_readable_messages() {
        let limited =
            br#"{"message":"API rate limit exceeded for 1.2.3.4.","documentation_url":"x"}"#;
        assert!(parse_list(limited, "o/r").unwrap_err().contains("limiting"));
        let missing = br#"{"message":"Not Found"}"#;
        let error = parse_list(missing, "o/r").unwrap_err();
        assert!(error.contains("o/r") && error.contains("not available"));
        for body in [&b"<html>502</html>"[..], b"null", br#"{"message":"weird"}"#] {
            let error = parse_list(body, "o/r").unwrap_err();
            assert!(
                !error.contains("invalid type") && !error.contains("serde"),
                "{error}"
            );
        }
        assert_eq!(parse_list(b"[]", "o/r").unwrap().len(), 0);
    }
    use super::*;

    #[test]
    fn deleting_a_staged_revision_removes_only_that_revision() {
        let dir = tempfile::tempdir().unwrap();
        let group = dir.path().join("updates/mock");
        let (keep, drop) = ("a".repeat(40), "b".repeat(40));
        for revision in [&keep, &drop] {
            fs::create_dir_all(group.join(revision).join("output")).unwrap();
            fs::write(group.join(revision).join("output/runtime.exe"), b"MZ").unwrap();
            fs::write(group.join(format!("{revision}.tar.gz")), b"src").unwrap();
            fs::write(group.join(format!("{revision}.json")), b"{}").unwrap();
        }
        let listed = staged_usage(dir.path(), &mut Default::default());
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|item| item.built && item.group == "mock"));
        assert!(delete_staged(dir.path(), "..", &drop).is_err());
        assert!(delete_staged(dir.path(), "mock", "../x").is_err());
        delete_staged(dir.path(), "mock", &drop).unwrap();
        let listed = staged_usage(dir.path(), &mut Default::default());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].revision, keep);
        assert!(!group.join(&drop).exists() && !group.join(format!("{drop}.tar.gz")).exists());
    }
    #[test]
    fn cnf_import_prefers_real_fps_and_retains_missing_conditions() {
        let fixture = serde_json::json!({"segment_done": true, "errors": 0, "preset": "1080p-fg",
            "metrics":{"real_fps":42.0,"est_disp_fps":84.0,"low1_real_fps":31.0,"ge50_ms":3}});
        let row = parse_cnf("fixture".into(), &fixture);
        assert!(row.valid);
        assert_eq!(row.fps, Some(42.0));
        assert_eq!(row.one_percent_low, Some(31.0));
        assert_eq!(row.hitches, Some(3));
        assert!(row.workload.is_empty() && row.exe_hash.is_empty());
    }

    #[test]
    fn creates_an_isolated_workspace_and_only_inspects_candidate_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let revision = "0436029000000000000000000000000000000000";
        let (_, group) = update_group(Family::Cnf, dir.path()).unwrap();
        storage::private_dir(&group).unwrap();
        let archive = group.join(format!("{revision}.tar.gz"));
        fs::write(&archive, b"inert fixture").unwrap();
        let manifest = Staged {
            revision: revision.into(),
            sha256: hash_file(&archive).unwrap(),
            location: archive.display().to_string(),
            workspace: None,
            built: false,
        };
        storage::write_json(&group.join(format!("{revision}.json")), &manifest).unwrap();
        let workspace = prepare(Family::Cnf, revision, dir.path())
            .unwrap()
            .workspace
            .unwrap();
        assert_eq!(staged(Family::Cnf, dir.path()).unwrap().len(), 1);
        let executable = Path::new(&workspace).join("output/runtime.exe");
        fs::write(&executable, b"#!/usr/bin/bash").unwrap();
        assert!(validate_candidate(Family::Cnf, revision, dir.path()).is_err());
        let mut pe = [0u8; 128];
        pe[..2].copy_from_slice(b"MZ");
        pe[60] = 64;
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&[0x64, 0x86]);
        pe[86] = 2;
        pe[88..90].copy_from_slice(&[0x0b, 0x02]);
        fs::write(&executable, pe).unwrap();
        assert_eq!(
            validate_candidate(Family::Cnf, revision, dir.path())
                .unwrap()
                .bytes,
            128
        );
        fs::write(&archive, b"modified input").unwrap();
        assert!(validate_candidate(Family::Cnf, revision, dir.path()).is_err());
    }

    #[test]
    fn only_fixed_sources_and_full_lowercase_commits() {
        assert!(is_sha("0436029000000000000000000000000000000000"));
        assert!(!is_sha("../shell"));
        assert!(!is_sha(&"A".repeat(40)));
        assert!(upstream(Family::Mock).is_err());
    }
}
