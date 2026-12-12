//! Clean upstream installation and native launch contracts.
//!
//! This is the non-legacy path: a managed installation extracted from an
//! original upstream archive, prepared from a declarative contract, and launched
//! through the runtime's own native entry point. It deliberately does not use
//! the reviewed custom wrappers under `~/Games`, which are machine-local
//! hardening and are treated as legacy/external.
//!
//! Nothing here downloads restricted game content or executes an installer
//! script. Preparation only: selects a compatible FULL asset, validates layout,
//! sets executable bits on declared entry points, creates persistent
//! configuration/save directories, and validates before marking Ready.

use crate::lifecycle::{ReleaseAsset, validate_entry_path};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Distinguishes legacy customized adapters from clean upstream descriptors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Distribution {
    /// A reviewed, machine-local wrapper/runtime layout (the v0.4 adapters).
    #[default]
    Legacy,
    /// A clean managed install from an original upstream archive.
    Upstream,
}

/// Declarative rules for choosing and preparing an upstream release.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallContract {
    /// Asset name must contain one of these (case-insensitive), e.g. "full".
    #[serde(default)]
    pub full_markers: Vec<String>,
    /// Asset names containing any of these are partial updates and excluded
    /// from fresh installation, e.g. "update".
    #[serde(default)]
    pub exclude_markers: Vec<String>,
    /// Required platform token in the asset name, e.g. "linux". Empty = any.
    #[serde(default)]
    pub platform_token: Option<String>,
    /// Preferred GPU token, e.g. "amd". Generic assets are also accepted.
    #[serde(default)]
    pub gpu_token: Option<String>,
    /// Single top-level directory upstream wraps files in; auto-detected when None.
    #[serde(default)]
    pub strip_top_level: Option<String>,
    /// Native entry point relative to the content root.
    pub entry_point: String,
    /// Interpreter for the entry point (e.g. "bash", "proton"). None = direct exec.
    #[serde(default)]
    pub interpreter: Option<String>,
    /// Fixed arguments before the game/save arguments.
    #[serde(default)]
    pub entry_args: Vec<String>,
    /// Files that must exist after extraction/preparation.
    #[serde(default)]
    pub required_files: Vec<String>,
    /// Directories created (and persisted across updates) below the install root.
    #[serde(default)]
    pub persistent_dirs: Vec<String>,
    /// Subdirectory (below a persistent root) used for saves; exposed to launch.
    #[serde(default)]
    pub save_subpath: Option<String>,
    /// Environment variable carrying the host game/build directory.
    #[serde(default)]
    pub game_dir_env: Option<String>,
    /// Environment variable carrying the persistent save directory.
    #[serde(default)]
    pub save_dir_env: Option<String>,
    /// Reviewed SHA-256 digests of upstream release archives, by exact asset
    /// file name. This is the archive pin; it is deliberately separate from
    /// the adapter's executable pin (`binaryHash`), which is checked after
    /// extraction. Only bundled reviewed descriptors can make an install
    /// eligible, so a user descriptor's values never grant trust.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub archives: std::collections::BTreeMap<String, String>,
    /// Reviewed record that the upstream project's distribution terms allow
    /// the launcher to download and install these archives. Like the pins, it
    /// only counts in a bundled reviewed descriptor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization: Option<UpstreamAuthorization>,
}

/// Why the launcher may install a runtime's upstream archives for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpstreamAuthorization {
    /// `owner/name` of the GitHub repository the archives come from. It must
    /// equal the descriptor's upstream repository.
    pub repository: String,
    /// SPDX identifier of the licence the archives are distributed under.
    pub license: String,
    /// Where the review of the distribution terms is recorded.
    pub review: String,
}

/// Selects the single best fresh-install asset from a real upstream release.
///
/// Rules encode the observed larpcity layout: FULL archives only, exclude
/// UPDATE patches, match the requested platform, prefer a GPU-specific asset
/// but accept a generic one. Returns None when no complete compatible asset
/// exists (e.g. only Windows/UPDATE/Flatpak), so the caller keeps the runtime
/// import-only with an explanation.
pub fn select_full_asset<'a>(
    assets: &'a [ReleaseAsset],
    platform: Option<&str>,
    gpu_vendor: Option<&str>,
    contract: &InstallContract,
) -> Option<&'a ReleaseAsset> {
    let name = |a: &ReleaseAsset| a.name.to_ascii_lowercase();
    let is_full = |a: &ReleaseAsset| {
        let n = name(a);
        let full = contract
            .full_markers
            .iter()
            .any(|m| n.contains(&m.to_ascii_lowercase()))
            || (contract.full_markers.is_empty() && !n.contains("update"));
        let excluded = contract
            .exclude_markers
            .iter()
            .any(|m| n.contains(&m.to_ascii_lowercase()));
        full && !excluded
    };
    let platform_ok = |a: &ReleaseAsset| match (&contract.platform_token, platform) {
        (Some(token), Some(wanted)) => {
            let n = name(a);
            n.contains(&token.to_ascii_lowercase())
                || (!n.contains("linux") && !n.contains("windows"))
                || token.eq_ignore_ascii_case(wanted) && !n.contains("windows")
        }
        _ => true,
    };
    let gpu_rank = |a: &ReleaseAsset| -> u8 {
        let n = name(a);
        match (&contract.gpu_token, gpu_vendor) {
            (Some(token), Some(vendor)) if !token.is_empty() => {
                let t = token.to_ascii_lowercase();
                if n.contains(&t) || (vendor == "amd" && (n.contains("-amd") || n.contains("amd-")))
                {
                    2
                } else if n.contains("amd") || n.contains("nvidia") {
                    0
                } else {
                    1 // generic build
                }
            }
            _ => 1,
        }
    };

    let mut candidates: Vec<&ReleaseAsset> = assets
        .iter()
        .filter(|a| {
            let n = name(a);
            let archive = n.ends_with(".zip") || n.ends_with(".tar.gz") || n.ends_with(".tgz");
            archive && is_full(a) && platform_ok(a)
        })
        .collect();
    candidates.sort_by(|a, b| gpu_rank(b).cmp(&gpu_rank(a)).then(b.size.cmp(&a.size)));
    candidates.into_iter().next()
}

/// Result of successful preparation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedInstall {
    pub root: PathBuf,
    pub entry_point: PathBuf,
    pub save_dir: PathBuf,
    pub config_dir: PathBuf,
}

/// File name of the Ready marker written into prepared content.
pub const READY_MARKER: &str = "install-ready.json";

/// Extracts and prepares an upstream archive into an already-created, empty
/// version directory. On any failure the caller removes the directory; no
/// previous version is touched because versions are sibling directories.
///
/// This is the single-call form used by tests; production stages extraction
/// through the managed store and then calls [`finalize_installed`].
#[cfg(test)]
pub fn prepare_installation(
    archive: &Path,
    version_dir: &Path,
    contract: &InstallContract,
) -> Result<PreparedInstall, String> {
    validate_entry_path(Path::new(&contract.entry_point))?;
    for file in &contract.required_files {
        validate_entry_path(Path::new(file))?;
    }
    crate::lifecycle::safe_extract_generic(archive, version_dir)?;
    finalize_installed(version_dir, contract)
}

/// Prepares an already-extracted directory in place: flatten, validate, set
/// permissions, create persistent dirs below it and write the Ready marker.
/// The managed store uses [`prepare_staged`] instead, which keeps state
/// outside the installation.
#[cfg(test)]
pub fn finalize_installed(
    version_dir: &Path,
    contract: &InstallContract,
) -> Result<PreparedInstall, String> {
    validate_entry_path(Path::new(&contract.entry_point))?;
    for file in &contract.required_files {
        validate_entry_path(Path::new(file))?;
    }
    if let Some(wrapper) = &contract.strip_top_level {
        validate_entry_path(Path::new(wrapper))?;
    }

    // Flatten a single wrapped top-level directory.
    let mut root = version_dir.to_path_buf();
    if let Some(wrapper) = &contract.strip_top_level {
        let wrapped = version_dir.join(wrapper);
        if wrapped.is_dir() {
            root = wrapped;
        }
    } else if let Ok(entries) = fs::read_dir(version_dir) {
        let items: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_name() != READY_MARKER)
            .collect();
        if items.len() == 1 && items[0].file_type().is_ok_and(|t| t.is_dir()) {
            root = items[0].path();
        }
    }

    prepare_staged(&root, &root, &root, contract)
}

/// Prepares extracted content without moving it.
///
/// `content` is where the files are now (a staging directory), `final_root`
/// is where they will be placed, and `state_root` holds the persistent
/// configuration and save directories. Keeping state outside the installation
/// lets a repair replace a whole generation without touching saves, and keeps
/// modded and vanilla state separable. The Ready marker records final paths.
pub fn prepare_staged(
    content: &Path,
    final_root: &Path,
    state_root: &Path,
    contract: &InstallContract,
) -> Result<PreparedInstall, String> {
    let entry_point = crate::archive::resolve_below(content, &contract.entry_point)?;
    if !fs::symlink_metadata(&entry_point).is_ok_and(|meta| meta.is_file()) {
        return Err(format!(
            "Native entry point '{}' was not found in the upstream archive",
            contract.entry_point
        ));
    }
    for file in &contract.required_files {
        let path = crate::archive::resolve_below(content, file)?;
        if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            return Err(format!("Upstream archive is missing required file: {file}"));
        }
    }

    // Executable permission for the entry point and any declared native bins.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut paths = vec![entry_point.clone()];
        for arg in &contract.entry_args {
            if !arg.starts_with('-')
                && !arg.contains('=')
                && let Ok(candidate) = crate::archive::resolve_below(content, arg)
                && fs::symlink_metadata(&candidate).is_ok_and(|meta| meta.is_file())
            {
                paths.push(candidate);
            }
        }
        for path in paths {
            if let Ok(meta) = fs::metadata(&path) {
                let mut perms = meta.permissions();
                let mode = perms.mode() | 0o755;
                perms.set_mode(mode);
                let _ = fs::set_permissions(&path, perms);
            }
        }
    }

    // Persistent, writable config/save directories, kept across updates and
    // repairs because they live under the state root.
    let config_dir = state_root.join("vi-config");
    fs::create_dir_all(&config_dir).map_err(|e| e.to_string())?;
    let save_dir = match &contract.save_subpath {
        Some(sub) => {
            validate_entry_path(Path::new(sub))?;
            state_root.join(sub)
        }
        None => state_root.join("vi-saves"),
    };
    fs::create_dir_all(&save_dir).map_err(|e| e.to_string())?;
    for dir in &contract.persistent_dirs {
        validate_entry_path(Path::new(dir))?;
        fs::create_dir_all(state_root.join(dir)).map_err(|e| e.to_string())?;
    }

    let relative = entry_point
        .strip_prefix(content)
        .map_err(|_| "Entry point escaped the installation".to_owned())?;
    let prepared = PreparedInstall {
        root: final_root.to_path_buf(),
        entry_point: final_root.join(relative),
        save_dir,
        config_dir,
    };
    let marker = content.join(READY_MARKER);
    let _ = fs::remove_file(&marker);
    fs::write(
        &marker,
        serde_json::to_vec_pretty(&prepared).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(prepared)
}

/// Builds the native launch command for a prepared managed installation.
/// No reviewed wrapper hash and no `~/Games` path are involved. The archive's
/// own entry point is the trusted interface, with integrity established at
/// download time. Persistent save/config directories are passed explicitly.
///
/// The environment is cleared and rebuilt minimally; callers that need host
/// display/session variables (the GUI launch path) add them via
/// [`native_host_environment`] after construction.
pub fn native_command(
    prepared: &PreparedInstall,
    contract: &InstallContract,
    game_dir: Option<&Path>,
) -> Result<std::process::Command, String> {
    let mut command = match &contract.interpreter {
        Some(interpreter) => {
            let mut c = std::process::Command::new(interpreter);
            c.arg(&prepared.entry_point);
            c
        }
        None => std::process::Command::new(&prepared.entry_point),
    };
    command.current_dir(&prepared.root);
    command.args(&contract.entry_args);
    if let (Some(var), Some(dir)) = (&contract.game_dir_env, game_dir) {
        command.env(var, dir);
    }
    if let Some(var) = &contract.save_dir_env {
        command.env(var, &prepared.save_dir);
    }
    command.env("VI_CONFIG_DIR", &prepared.config_dir);
    command.env_clear();
    command.env("PATH", std::env::var_os("PATH").unwrap_or_default());
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    Ok(command)
}

/// Host session variables a GUI-launched native runtime commonly needs. Kept
/// separate so the pure command builder stays testable without a display.
pub fn native_host_environment() -> Vec<(&'static str, std::ffi::OsString)> {
    let mut vars = vec![];
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        vars.push(("XDG_RUNTIME_DIR", runtime_dir.into()));
    }
    if let Some(display) = std::env::var_os("WAYLAND_DISPLAY") {
        vars.push(("WAYLAND_DISPLAY", display));
    }
    if let Some(display) = std::env::var_os("DISPLAY") {
        vars.push(("DISPLAY", display));
    }
    if let Some(authority) = std::env::var_os("XAUTHORITY") {
        vars.push(("XAUTHORITY", authority));
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::ReleaseAsset;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            url: format!("https://example/{name}"),
            size: 100,
            digest_url: None,
        }
    }

    fn contract() -> InstallContract {
        InstallContract {
            full_markers: vec!["full".into()],
            exclude_markers: vec!["update".into()],
            platform_token: Some("linux".into()),
            gpu_token: Some("amd".into()),
            strip_top_level: None,
            entry_point: "start.sh".into(),
            interpreter: Some("bash".into()),
            entry_args: vec![],
            required_files: vec!["runtime.exe".into()],
            persistent_dirs: vec!["state".into()],
            save_subpath: Some("state/saves".into()),
            game_dir_env: Some("LARP_GAME_DIR".into()),
            save_dir_env: Some("LARP_SAVE_DIR".into()),
            archives: Default::default(),
            authorization: None,
        }
    }

    #[test]
    fn selects_full_linux_asset_and_excludes_update_windows() {
        let assets = vec![
            asset("larp-v1.3.0-windows-FULL.zip"),
            asset("larp-v1.3.0-windows-UPDATE.zip"),
            asset("larp-v1.3.0-linux-FULL.zip"),
            asset("larp-v1.3.0-linux-UPDATE.zip"),
        ];
        let chosen = select_full_asset(&assets, Some("linux"), Some("amd"), &contract()).unwrap();
        assert_eq!(chosen.name, "larp-v1.3.0-linux-FULL.zip");
    }

    #[test]
    fn prefers_amd_asset_but_accepts_generic_and_rejects_update_only() {
        let mut c = contract();
        c.platform_token = None;
        let assets = vec![
            asset("larp-linux-FULL.zip"),
            asset("larp-linux-amd-FULL.zip"),
        ];
        let chosen = select_full_asset(&assets, None, Some("amd"), &c).unwrap();
        assert!(chosen.name.contains("-amd"));

        let generic = vec![asset("larp-linux-FULL.zip")];
        assert!(select_full_asset(&generic, None, Some("nvidia"), &c).is_some());

        let updates = vec![asset("larp-linux-UPDATE.zip")];
        assert!(select_full_asset(&updates, Some("linux"), None, &c).is_none());
    }

    fn build_fixture_archive(dir: &Path) -> PathBuf {
        // Faithful to the observed single-wrapper FULL layout.
        let root = "larp-v1.3.0-linux-rc.1/".to_owned();
        let start_name = format!("{root}start.sh");
        let exe_name = format!("{root}runtime.exe");
        let start: &[u8] = b"#!/bin/bash\necho native-launch \"$@\"\n";
        let exe: &[u8] = b"MZ fixture";
        let files: Vec<(&str, &[u8])> = vec![(&start_name, start), (&exe_name, exe)];
        let tar_gz = dir.join("larp-linux-FULL.tar.gz");
        let file = fs::File::create(&tar_gz).unwrap();
        let enc = GzEncoder::new(file, Compression::fast());
        let mut tar = tar::Builder::new(enc);
        for (name, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, name, data).unwrap();
        }
        tar.finish().unwrap();
        tar_gz
    }

    #[test]
    fn prepares_and_natively_launches_without_games_dependency() {
        let temp = tempfile::tempdir().unwrap();
        let archive = build_fixture_archive(temp.path());
        let version_dir = temp.path().join("managed/cnf/v1.3.0");
        fs::create_dir_all(&version_dir).unwrap();

        let prepared = prepare_installation(&archive, &version_dir, &contract()).unwrap();
        assert!(prepared.root.join("start.sh").is_file());
        assert!(prepared.root.join("runtime.exe").is_file());
        assert!(prepared.save_dir.ends_with("state/saves"));
        assert!(prepared.save_dir.is_dir());
        assert!(prepared.config_dir.is_dir());
        assert!(prepared.root.join("install-ready.json").is_file());

        fs::write(prepared.save_dir.join("progress.dat"), b"v1 progress").unwrap();
        let game_dir = temp.path().join("MyGame");
        fs::create_dir_all(&game_dir).unwrap();
        let mut command = native_command(&prepared, &contract(), Some(&game_dir)).unwrap();
        let output = command.output().expect("native entry point runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("native-launch"));
        assert!(!stdout.contains("/Games"));
        assert_eq!(
            fs::read(prepared.save_dir.join("progress.dat")).unwrap(),
            b"v1 progress"
        );
    }

    #[test]
    fn failed_preparation_leaves_no_ready_marker_and_missing_entry_is_error() {
        let temp = tempfile::tempdir().unwrap();
        let tar_gz = temp.path().join("bad.tar.gz");
        let file = fs::File::create(&tar_gz).unwrap();
        let enc = GzEncoder::new(file, Compression::fast());
        let mut tar = tar::Builder::new(enc);
        let data: &[u8] = b"MZ";
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "runtime.exe", data).unwrap();
        tar.finish().unwrap();

        let version_dir = temp.path().join("managed/cnf/bad");
        fs::create_dir_all(&version_dir).unwrap();
        let result = prepare_installation(&tar_gz, &version_dir, &contract());
        assert!(result.is_err());
        assert!(!version_dir.join("install-ready.json").exists());
    }
}
