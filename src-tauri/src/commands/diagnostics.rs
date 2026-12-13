//! Commands for Diagnostics: reports, disk usage and saved research results.

use crate::*;

/// Safe host context for a diagnostic report. It matches the fields the issue
/// templates ask for without paths, usernames, logs or save contents.
pub(crate) fn diagnostic_context(state: &Engine) -> serde_json::Value {
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let os_field = |key: &str| {
        os_release.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name == key).then(|| value.trim().trim_matches('"').to_owned())
        })
    };
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let available = |id: &str| {
        state
            .capabilities
            .get(id)
            .is_some_and(|item| item.available)
    };
    let session = if available(capabilities::WAYLAND) {
        "wayland"
    } else if available(capabilities::X11) {
        "x11"
    } else {
        "unknown"
    };
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(80).collect::<String>());
    let capabilities: Vec<_> = state
        .capabilities
        .items()
        .iter()
        .map(|item| {
            serde_json::json!({
                "id": item.id,
                "available": item.available,
            })
        })
        .collect();
    let runtime = state.adapter(&state.prefs.selected).ok().map(|runtime| {
        serde_json::json!({
            "id": runtime.id,
            "name": runtime.name,
            "revision": runtime.revision,
            "version": runtime.version,
            "trust": runtime.trust,
        })
    });
    serde_json::json!({
        "launcher": {
            "version": launcher_update::INSTALLED,
            "dataVersion": data_migration::DATA_VERSION,
            "execution": state.execution,
        },
        "host": {
            "os": os_field("PRETTY_NAME").or_else(|| os_field("NAME")),
            "osId": os_field("ID"),
            "kernel": kernel,
            "arch": std::env::consts::ARCH,
            "session": session,
            "desktop": desktop,
            "gpu": state.gpu.as_ref().map(|gpu| serde_json::json!({
                "name": gpu.name,
                "vendor": format!("{:?}", gpu.vendor),
                "driver": gpu.driver,
            })),
        },
        "capabilities": capabilities,
        "runtime": runtime,
    })
}

#[tauri::command]
pub(crate) fn diagnostic_preview(app: State<'_, App>, id: String) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    let session = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    let mut report = serde_json::json!({
        "version": 2,
        "context": diagnostic_context(&state),
        "session": session,
    });
    redact_report(&mut report, &state.home, &state.runtime_roots);
    Ok(report)
}

/// Recursively redacts a diagnostic report.
///
/// Replaces the home path, every configured runtime root, the username,
/// hostname and UID, and removes values behind sensitive key names. Literal
/// replacements are applied longest-first so a shorter secret cannot leave a
/// longer path partially exposed.
fn redact_report(value: &mut serde_json::Value, home: &Path, roots: &[PathBuf]) {
    let mut literals: Vec<(String, String)> = Vec::new();
    let uid = unsafe { libc::getuid() }.to_string();
    let mut add = |secret: String, replacement: &str| {
        let secret = secret.trim().to_owned();
        if secret.len() >= 2 && !literals.iter().any(|(existing, _)| existing == &secret) {
            literals.push((secret, replacement.to_owned()));
        }
    };

    add(home.display().to_string(), "~");
    for root in roots {
        add(root.display().to_string(), "<runtime-root>");
    }
    if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
        add(name.to_owned(), "<user>");
    }
    if let Ok(user) = std::env::var("USER") {
        add(user, "<user>");
    }
    if let Ok(host) = std::env::var("HOSTNAME") {
        add(host, "<host>");
    } else if let Ok(host) = fs::read_to_string("/etc/hostname") {
        add(host.trim().to_owned(), "<host>");
    }
    // Longest secrets first so /home/user/Games is replaced before "user".
    literals.sort_by_key(|(secret, _)| std::cmp::Reverse(secret.len()));

    redact_value(value, &literals, &uid);
}

/// Replaces a standalone token. A numeric UID must not be rewritten inside a
/// digest, revision or version such as `3f1000ab`.
fn replace_token(text: &mut String, token: &str, replacement: &str) {
    if token.is_empty() {
        return;
    }
    let current = std::mem::take(text);
    let mut rest = current.as_str();
    let mut out = String::with_capacity(current.len());
    while let Some(index) = rest.find(token) {
        let before = rest[..index].chars().next_back();
        let after = rest[index + token.len()..].chars().next();
        out.push_str(&rest[..index]);
        if before.is_none_or(|c| !c.is_ascii_alphanumeric())
            && after.is_none_or(|c| !c.is_ascii_alphanumeric())
        {
            out.push_str(replacement);
        } else {
            out.push_str(token);
        }
        rest = &rest[index + token.len()..];
    }
    out.push_str(rest);
    *text = out;
}

/// Pure recursive redaction over already-resolved literal secrets.
fn redact_value(value: &mut serde_json::Value, literals: &[(String, String)], uid: &str) {
    const SENSITIVE_KEYS: &[&str] = &[
        "env",
        "environment",
        "token",
        "password",
        "passwd",
        "secret",
        "cookie",
        "authorization",
        "api_key",
        "apikey",
        "credential",
        "credentials",
    ];

    match value {
        serde_json::Value::String(text) => {
            for (secret, replacement) in literals {
                if text.contains(secret.as_str()) {
                    *text = text.replace(secret, replacement);
                }
            }
            replace_token(text, uid, "<uid>");
        }
        serde_json::Value::Array(items) => items
            .iter_mut()
            .for_each(|item| redact_value(item, literals, uid)),
        serde_json::Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let sensitive = SENSITIVE_KEYS
                    .iter()
                    .any(|name| lower == *name || lower.ends_with(name) || lower.contains(name));
                if sensitive && !item.is_null() {
                    *item = serde_json::json!("[redacted]");
                } else {
                    redact_value(item, literals, uid);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod redaction_tests {
    use super::{redact_report, redact_value, replace_token};
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn redacts_paths_user_host_uid_and_sensitive_keys() {
        let mut report = json!({
            "runtime": "CNF",
            "path": "/home/alice/Games/cnf-eval/runtime/launch.sh",
            "home": "/home/alice/.local/share/vi-launcher",
            "note": "user alice on host workstation uid 1000",
            "env": { "PATH": "/usr/bin", "TOKEN": "abc123" },
            "nested": { "password": "hunter2", "ok": "/home/alice/Games/x", "proxyToken": "secret" }
        });
        let literals = vec![
            ("/home/alice/Games".to_owned(), "<runtime-root>".to_owned()),
            ("/home/alice".to_owned(), "~".to_owned()),
            ("alice".to_owned(), "<user>".to_owned()),
            ("workstation".to_owned(), "<host>".to_owned()),
        ];
        redact_value(&mut report, &literals, "1000");
        let text = report.to_string();
        assert!(!text.contains("/home/alice"), "home path leaked: {text}");
        assert!(!text.contains("alice"), "username leaked: {text}");
        assert!(!text.contains("workstation"), "hostname leaked: {text}");
        assert!(!text.contains("1000"), "uid leaked: {text}");
        assert!(!text.contains("hunter2") && !text.contains("abc123"));
        assert!(!text.contains("secret"), "compound key leaked: {text}");
        assert!(text.contains("<runtime-root>"));
        assert!(text.contains("[redacted]"));
    }

    #[test]
    fn a_uid_shaped_substring_inside_a_revision_is_preserved() {
        let mut text = "revision 3f1000ab uid 1000".to_owned();
        replace_token(&mut text, "1000", "<uid>");
        assert_eq!(text, "revision 3f1000ab uid <uid>");
    }

    #[test]
    fn the_real_redactor_removes_the_home_path_and_runtime_roots() {
        let mut report = json!({
            "version": 2,
            "session": {
                "runtime": "fixture",
                "revision": "3f1000ab",
                "explanation": "Failed while reading /home/player/Games/fixture/saves"
            },
            "context": { "host": { "kernel": "6.12.0" } }
        });
        redact_report(
            &mut report,
            Path::new("/home/player"),
            &[Path::new("/home/player/Games").to_path_buf()],
        );
        let text = report.to_string();
        assert!(!text.contains("/home/player"), "{text}");
        assert!(text.contains("3f1000ab"), "revision mangled: {text}");
        assert!(text.contains("<runtime-root>"), "{text}");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LauncherUsage {
    id: &'static str,
    label: &'static str,
    bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderUsage {
    name: String,
    path: String,
    bytes: u64,
    complete: bool,
    uses: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiskUsage {
    scanned: u64,
    data_path: String,
    launcher: Vec<LauncherUsage>,
    games_path: String,
    games: Vec<FolderUsage>,
}

/// Top-level folders below a configured runtime root that a reviewed wrapper
/// script mentions, such as `$HOME/Games/victory-amd`. Prefixes are derived
/// from the configured roots instead of assuming one folder name.
pub(crate) fn wrapper_references(
    script: &Path,
    home: &Path,
    roots: &[PathBuf],
) -> BTreeSet<String> {
    let Ok(file) = storage::regular_file(script) else {
        return BTreeSet::new();
    };
    let mut text = String::new();
    if std::io::Read::read_to_string(&mut std::io::Read::take(file, 1024 * 1024), &mut text)
        .is_err()
    {
        return BTreeSet::new();
    }
    let mut prefixes = vec![];
    for root in roots {
        // Absolute spelling works for any root, including installations under
        // /opt, /mnt or another drive.
        let literal = root.to_string_lossy();
        let literal = literal.trim_end_matches('/');
        if root.is_absolute() && !literal.is_empty() {
            prefixes.push(format!("{literal}/"));
        }
        let Ok(relative) = root.strip_prefix(home) else {
            continue;
        };
        let relative = relative.to_string_lossy();
        if relative.is_empty() {
            continue;
        }
        prefixes.extend([
            format!("$HOME/{relative}/"),
            format!("${{HOME}}/{relative}/"),
            format!("~/{relative}/"),
        ]);
    }
    let mut found = BTreeSet::new();
    for prefix in &prefixes {
        for (start, _) in text.match_indices(prefix) {
            let name: String = text[start + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                .collect();
            if !name.is_empty() && name != "." && name != ".." {
                found.insert(name);
            }
        }
    }
    found
}

pub(crate) fn top_folder(path: &str) -> Option<&str> {
    match Path::new(path).components().next()? {
        std::path::Component::Normal(name) => name.to_str(),
        _ => None,
    }
}

#[tauri::command]
pub(crate) async fn disk_usage(app: State<'_, App>) -> Result<DiskUsage> {
    let (data, roots, uses) = {
        let state = engine(app.inner())?;
        let mut uses: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut tag = |folder: &str, label: String| {
            uses.entry(folder.to_owned()).or_default().insert(label);
        };
        // Developer research folders only. User installations are labelled from
        // descriptor paths and wrapper references below.
        if state.dev {
            for (path, label) in [
                ("cnf-eval", "Offline build toolchain"),
                ("victory-xmem-build-97c995c", "Offline build toolchain"),
                ("victory-xmem-build-97c995c", "GPU capture tools"),
                ("victory-bench", "Benchmark history"),
                ("cnf-eval", "Benchmark history"),
                ("cnf-eval", "Recordings"),
                ("victory-xmem-runtime-97c995c-fg", "Recordings"),
            ] {
                tag(path, label.into());
            }
        }
        for adapter in &state.adapters {
            for path in adapter.paths() {
                if let Some(folder) = top_folder(path) {
                    tag(folder, adapter.name.clone());
                }
            }
            let mut scripts = vec![adapter.wrapper.as_str()];
            scripts.extend(adapter.recording.iter().map(|rec| rec.wrapper.as_str()));
            for script in scripts {
                for folder in
                    wrapper_references(&adapter.path(script), &state.home, &state.runtime_roots)
                {
                    tag(&folder, adapter.name.clone());
                }
            }
        }
        let mut roots = state.runtime_roots.clone();
        if !roots.contains(&state.game_directory) {
            roots.push(state.game_directory.clone());
        }
        (state.data.clone(), roots, uses)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let mut seen = HashSet::new();
        let mut size = |path: &Path| storage::disk_usage(path, &mut seen).bytes;
        let traces = fs::read_dir(&data)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with("trace-") && name.ends_with(".json"))
            })
            .map(|entry| size(&entry.path()))
            .sum();
        let launcher = vec![
            LauncherUsage {
                id: "backups",
                label: "Save backups",
                bytes: size(&data.join("backups")),
            },
            LauncherUsage {
                id: "traces",
                label: "Session telemetry",
                bytes: traces,
            },
            LauncherUsage {
                id: "reports",
                label: "Exported reports",
                bytes: size(&data.join("reports")),
            },
        ];
        let mut folders = vec![];
        let mut seen_paths = HashSet::new();
        for root in &roots {
            let Ok(entries) = fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                    || !seen_paths.insert(entry.path())
                {
                    continue;
                }
                let usage = storage::disk_usage(&entry.path(), &mut seen);
                folders.push(FolderUsage {
                    path: entry.path().display().to_string(),
                    bytes: usage.bytes,
                    complete: usage.complete,
                    uses: uses
                        .get(&name)
                        .map(|set| set.iter().cloned().collect())
                        .unwrap_or_default(),
                    name,
                });
            }
        }
        folders.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        Ok(DiskUsage {
            scanned: storage::now(),
            data_path: data.display().to_string(),
            launcher,
            games_path: roots
                .iter()
                .map(|root| root.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            games: folders,
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(crate) fn saved_benchmarks(app: State<'_, App>) -> Result<Vec<research::Benchmark>> {
    let state = engine(&app)?;
    if !state.dev {
        return Ok(Vec::new());
    }
    Ok(state
        .runtime_roots
        .iter()
        .flat_map(|root| research::benchmarks(root))
        .collect())
}

#[tauri::command]
pub(crate) fn saved_artifacts(app: State<'_, App>) -> Result<Vec<research::Artifact>> {
    let state = engine(&app)?;
    if !state.dev {
        return Ok(Vec::new());
    }
    let archived = data_migration::load_recordings(&state.data.join("recordings.json"))?;
    let mut items: Vec<_> = state
        .runtime_roots
        .iter()
        .flat_map(|root| research::artifacts(root))
        .collect();
    for item in &mut items {
        item.archived = archived.contains(&item.id);
    }
    Ok(items)
}

#[tauri::command]
pub(crate) fn archive_recording(app: State<'_, App>, id: String, archived: bool) -> Result<()> {
    let state = engine(&app)?;
    require_dev(&state)?;
    if !state.runtime_roots.iter().any(|root| {
        research::artifacts(root)
            .iter()
            .any(|artifact| artifact.id == id)
    }) {
        return Err("Recording is unavailable".into());
    }
    let path = state.data.join("recordings.json");
    let mut records = data_migration::load_recordings(&path)?;
    if archived {
        records.insert(id);
    } else {
        records.remove(&id);
    }
    data_migration::save_recordings(&path, &records).map_err(err)
}

#[tauri::command]
pub(crate) fn export_report(app: State<'_, App>, id: String) -> Result<String> {
    let state = engine(&app)?;
    let session = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    let exports = state.data.join("reports");
    storage::private_dir(&exports).map_err(err)?;
    let path = exports.join(format!("session-{id}.json"));
    // Only typed launcher metadata and safe host facts go into the export.
    // Logs, environment variables and saves stay local.
    let mut report = serde_json::json!({
        "version": 2,
        "context": diagnostic_context(&state),
        "session": session,
    });
    redact_report(&mut report, &state.home, &state.runtime_roots);
    storage::write_json(&path, &report).map_err(err)?;
    Ok(path.display().to_string())
}
