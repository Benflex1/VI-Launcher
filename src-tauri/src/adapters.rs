use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const CONTRACT_VERSION: u32 = 1;
/// Highest manifest schema the loader understands. v1 manifests remain valid.
pub const MANIFEST_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Family {
    Cnf,
    Victory,
    Mock,
}

impl Family {
    pub fn lock(self) -> Option<&'static str> {
        match self {
            Self::Cnf => Some("cnf-larp.lock"),
            Self::Victory => Some("victory-97c995c.lock"),
            Self::Mock => None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDirArg {
    /// Wrapper argument position that receives the game directory. The
    /// audited CNF wrappers use position 2 (`$2`), after the mode at `$1`.
    pub position: u32,
    /// Subdirectory appended to the configured game root, e.g. `GTA6-Build`.
    #[serde(default)]
    pub subpath: Option<String>,
}

/// Shown for a reviewed runtime whose launch root could not be verified
/// against its pinned wrapper bytes. Such a runtime never launches.
pub const UNVERIFIED_LAUNCH_ROOT: &str = "VI Launcher could not verify which installation this runtime's reviewed launch wrapper starts, so it will not launch it. Choose another reviewed runtime on the Runtimes page.";

/// Which installation a runtime's launch wrapper starts. It is part of the
/// descriptor, so for a reviewed runtime it is reviewed together with the
/// pinned wrapper digest: the declaration states what those exact bytes do.
///
/// In JSON this is `"launchRoot": "environment"` or
/// `"launchRoot": {"home": "Games"}`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LaunchRoot {
    /// The wrapper starts the installation named by `VI_INSTALLATION_ROOT`,
    /// so it can start any installation of the runtime.
    Environment,
    /// The wrapper always starts the installation at this folder below the
    /// home directory, whichever installation is selected.
    Home(String),
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub id: String,
    pub output: String,
    pub internal: String,
    pub upscaler: String,
    pub quality: String,
    pub frame_generation: String,
    /// Minimum dedicated VRAM in GiB for this mode, when the descriptor knows it.
    #[serde(default)]
    pub min_vram_gb: Option<u32>,
    /// GPU vendors this mode is validated for, e.g. `["amd","nvidia"]`.
    #[serde(default)]
    pub vendors: Vec<String>,
    /// Descriptor-declared recommendation rank; higher is preferred.
    #[serde(default)]
    pub quality_rank: Option<u32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionSpec {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(skip_serializing)]
    pub env: String,
    pub default: String,
    pub values: BTreeMap<String, String>,
    pub advanced: bool,
    #[serde(default)]
    pub requires_frame_generation: bool,
}

impl OptionSpec {
    pub fn applies_to(&self, mode: &Mode) -> bool {
        !self.requires_frame_generation || mode.frame_generation != "Off"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub enum Preset {
    Recommended,
    Quality,
    #[default]
    Balanced,
    Performance,
    Custom,
}

impl Preset {
    fn key(self) -> Option<&'static str> {
        match self {
            Self::Recommended => Some("Recommended"),
            Self::Quality => Some("Quality"),
            Self::Balanced => Some("Balanced"),
            Self::Performance => Some("Performance"),
            Self::Custom => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub preset: Preset,
    pub mode: String,
    pub options: BTreeMap<String, String>,
    /// Extra environment variables the user set for this runtime. They do
    /// not belong to a preset. See [`env_problem`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// At most this many user environment variables per runtime.
pub const MAX_USER_ENV: usize = 32;

/// Why a user environment variable cannot be set for `adapter`, if it cannot.
/// Reserved names (see [`dangerous_env`]) and names the runtime's descriptor
/// or options set are refused, so nothing is silently overridden.
pub fn env_problem(adapter: &Adapter, name: &str, value: &str) -> Option<String> {
    let valid = name.len() <= 128
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Some(format!(
            "{name:?} is not a variable name. Use letters, digits and '_', starting with a letter."
        ));
    }
    if dangerous_env(name) {
        return Some(format!(
            "{name} is reserved and cannot be set for a runtime."
        ));
    }
    if adapter.fixed_env.contains_key(name) {
        return Some(format!("{name} is set by this runtime's descriptor."));
    }
    if let Some(option) = adapter.options.iter().find(|option| option.env == name) {
        return Some(format!(
            "{name} is set by the {} option. Change it there.",
            option.label
        ));
    }
    if value.len() > 4096 || value.chars().any(char::is_control) {
        return Some(format!(
            "The value of {name} is longer than 4096 bytes or contains control characters."
        ));
    }
    None
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OptionGroup {
    pub id: String,
    pub label: String,
    pub options: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SaveVersioning {
    #[default]
    Plain,
    Numbered,
}

/// Describes how a runtime keeps its saves inside its save profile.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveLayout {
    /// Sub-directory below the save profile, e.g. a game's profile namespace.
    pub namespace: Option<String>,
    pub versioning: Option<SaveVersioning>,
}

impl SaveLayout {
    pub fn namespace(&self) -> &str {
        self.namespace.as_deref().unwrap_or("")
    }

    pub fn numbered(&self) -> bool {
        self.versioning == Some(SaveVersioning::Numbered)
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub path: String,
    pub line: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub wrapper: String,
    pub hash: String,
    pub modes: Vec<String>,
    pub unsupported_options: Vec<String>,
    #[serde(default)]
    pub victory_recorder: bool,
    pub binary: Option<String>,
    pub binary_hash: Option<String>,
    pub hotkey: Option<String>,
    #[serde(default)]
    pub required_files: BTreeMap<String, String>,
}

impl Recording {
    pub fn available(&self, games: &Path) -> bool {
        let binary_valid = match (&self.binary, &self.binary_hash) {
            (Some(path), Some(hash)) => {
                hash_file(&games.join(path)).is_ok_and(|actual| &actual == hash)
            }
            (None, None) => true,
            _ => false,
        };
        binary_valid
            && reviewed_script(&games.join(&self.wrapper), &self.hash).is_ok()
            && self.required_files.iter().all(|(path, hash)| {
                hash_file(&games.join(path)).is_ok_and(|actual| &actual == hash)
            })
    }
}

/// A reviewed directory of replacement shaders. The digest covers every relative path,
/// size and byte, so adding, removing or editing one file blocks launch.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShaderSet {
    pub path: String,
    pub files: usize,
    pub digest: String,
}

impl ShaderSet {
    pub fn verify(&self, games: &Path) -> Result<(), String> {
        let root = crate::storage::checked_dir(games, Path::new(&self.path))
            .map_err(|_| "Replacement shader directory is missing".to_owned())?;
        match shader_digest(&root) {
            Ok((count, digest)) if count == self.files && digest == self.digest => Ok(()),
            _ => Err("Replacement shaders differ from the reviewed set".into()),
        }
    }
}

/// Returns the file count and digest of a shader tree. Links and special files are rejected.
pub fn shader_digest(root: &Path) -> io::Result<(usize, String)> {
    fn collect(root: &Path, dir: &Path, depth: u8, files: &mut Vec<Vec<u8>>) -> io::Result<()> {
        if depth > 4 || files.len() > 4096 {
            return Err(io::Error::other("Unexpected shader tree"));
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = fs::symlink_metadata(entry.path())?.file_type();
            if kind.is_dir() {
                collect(root, &entry.path(), depth + 1, files)?;
            } else if kind.is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_owned();
                files.push(relative.as_os_str().as_encoded_bytes().to_vec());
            } else {
                return Err(io::Error::other("Shader trees may only hold regular files"));
            }
        }
        Ok(())
    }
    let mut files = vec![];
    collect(root, root, 0, &mut files)?;
    files.sort();
    let mut sha = Sha256::new();
    for relative in &files {
        let path = root.join(std::ffi::OsStr::from_bytes(relative));
        let mut file = crate::storage::regular_file(&path)?;
        let size = file.metadata()?.len();
        sha.update((relative.len() as u64).to_le_bytes());
        sha.update(relative);
        sha.update(size.to_le_bytes());
        if io::copy(&mut (&mut file).take(size + 1), &mut sha)? != size {
            return Err(io::Error::other("Shader changed while hashing"));
        }
    }
    Ok((files.len(), format!("{:x}", sha.finalize())))
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskSpec {
    pub wrapper: String,
    pub hash: String,
    pub args: Vec<String>,
    pub review: String,
}

/// What the runtime executable is. A Windows runtime runs under Wine or
/// Proton, chosen by its own wrapper; a native Linux runtime (such as
/// PengVIn) runs as an ELF executable and has no Wine prefix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    #[default]
    Windows,
    NativeLinux,
}

impl Platform {
    pub fn native(self) -> bool {
        self == Self::NativeLinux
    }
}

/// Native mods a runtime's own wrapper loads, declared by a descriptor the
/// user trusted. The wrapper must follow the modded-session protocol
/// (docs/RUNTIME-DESCRIPTORS.md): keep every piece of state in the
/// launcher-owned folders it is given and load the mods from
/// `VI_MOD_DEPLOYMENT`. Reviewed runtimes use compiled-in contracts instead.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeclaredMods {
    /// Lower-case extensions the loader accepts: `dll` and/or `asi` for a
    /// Windows runtime, `so` for a native Linux one.
    pub formats: Vec<String>,
    /// Lower-case plugin hosts that load `.asi` files beside them.
    #[serde(default)]
    pub asi_hosts: Vec<String>,
    /// A folder inside the mods folder that the loader writes to (PengVIn's
    /// `.pengvin/`: which mods are on, hotkeys, per-mod settings and data).
    /// The deployment itself is read-only, so a modded session gets a
    /// launcher-owned folder for it, kept per mod profile.
    #[serde(default)]
    pub state_dir: Option<String>,
}

/// A loader state folder name: one `.`-prefixed path segment, so a loader
/// that skips hidden entries never mistakes it for a mod.
pub fn valid_state_dir(name: &str) -> bool {
    name.len() > 1
        && name.len() <= 64
        && name.starts_with('.')
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Adapter {
    pub version: u32,
    pub id: String,
    pub family: Family,
    pub name: String,
    pub revision: String,
    pub provenance: String,
    /// Optional upstream project URL for manual installation. Never fetched automatically.
    #[serde(default)]
    pub upstream: Option<String>,
    pub wrapper: String,
    pub wrapper_hash: String,
    /// The launch wrapper itself, for a runtime whose folder stays as its own
    /// installer made it. `wrapper` is only its name then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrapper_script: Option<String>,
    pub binary: String,
    pub binary_hash: String,
    /// Empty when the runtime keeps its shader cache outside its folder.
    pub cache_root: String,
    pub cache_compatibility: String,
    pub profile: String,
    pub save_path: String,
    pub modes: Vec<Mode>,
    pub presets: BTreeMap<String, String>,
    pub options: Vec<OptionSpec>,
    #[serde(default)]
    pub fixed_env: BTreeMap<String, String>,
    pub marker: Option<Marker>,
    pub ray_tracing: Option<String>,
    #[serde(default)]
    pub experimental: bool,
    #[serde(default)]
    pub opt_in: bool,
    #[serde(default)]
    pub detailed_timing: bool,
    #[serde(default)]
    pub shared_save_risk: bool,
    pub shader_set: Option<ShaderSet>,
    pub recording: Option<Recording>,
    #[serde(default)]
    pub capture: bool,
    pub benchmark: Option<TaskSpec>,
    pub shader_preparation: Option<TaskSpec>,
    /// Retired source-build review record. Accepted and ignored.
    #[serde(default, rename = "updateReview", skip_serializing)]
    _update_review: Option<serde_json::Value>,
    #[serde(default)]
    pub cnf_memory_watchdog: bool,
    /// Human-readable runtime release, separate from the reviewed revision.
    #[serde(default)]
    pub release: Option<String>,
    /// Named groups for the graphics page. Unknown option IDs are ignored.
    #[serde(default)]
    pub option_groups: Vec<OptionGroup>,
    /// Game files that must exist below the configured game directory.
    #[serde(default)]
    pub required_files: Vec<String>,
    #[serde(default)]
    pub save_layout: SaveLayout,
    /// Telemetry parser IDs. Unknown IDs fall back to the generic parser.
    #[serde(default)]
    pub telemetry: Vec<String>,
    /// Launch behavior profile ID. Unknown IDs use the generic profile.
    #[serde(default)]
    pub launch_profile: String,
    /// Positional host game-directory contract for wrappers that accept one.
    /// The audited CNF wrappers are `launch.sh <mode> [game_dir]`, where the
    /// value is the game build folder (containing the executable).
    #[serde(default)]
    pub game_dir_arg: Option<GameDirArg>,
    /// Which installation the launch, recording and task wrappers start.
    /// Required for reviewed runtimes; see [`LaunchRoot`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_root: Option<LaunchRoot>,
    /// Retired managed-install contract. Accepted and ignored so descriptors
    /// written for 0.7 still load.
    #[serde(default, skip_serializing)]
    pub native_install: Option<serde_json::Value>,
    /// Capability IDs this runtime needs before it can launch.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Legacy entry-point names that indicate this runtime family is already
    /// running outside the launcher. Matched against command-line basenames.
    #[serde(default)]
    pub conflict_processes: Vec<String>,
    /// Fixed process name of the launched game inside the verified scope, when
    /// the runtime uses one. Absent means Stop relies on the scope alone.
    #[serde(default)]
    pub game_process: Option<String>,
    /// Runtime-relative directory holding standalone telemetry writer output.
    #[serde(default)]
    pub telemetry_root: Option<String>,
    /// Filename prefix of standalone telemetry sessions.
    #[serde(default)]
    pub telemetry_prefix: Option<String>,
    /// Runtime-relative audited GPU capture driver directory.
    #[serde(default)]
    pub capture_driver: Option<String>,
    /// Runtime-relative directory receiving audited GPU captures.
    #[serde(default)]
    pub capture_output: Option<String>,
    /// Native mods the runtime's wrapper loads itself; see [`DeclaredMods`].
    #[serde(default)]
    pub mods: Option<DeclaredMods>,
    /// `"native-linux"` for a runtime that runs without Wine or Proton.
    #[serde(default)]
    pub platform: Platform,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeView<'a> {
    pub id: &'a str,
    pub family: Family,
    pub platform: Platform,
    pub name: &'a str,
    pub revision: &'a str,
    pub provenance: &'a str,
    pub upstream: Option<&'a str>,
    pub hash: Option<String>,
    pub expected_hash: &'a str,
    pub cache_compatibility: &'a str,
    pub cache: &'static str,
    pub launch_issue: Option<String>,
    pub experimental: bool,
    pub opt_in: bool,
    pub detailed_timing: bool,
    pub retained_mips_mib: Option<u32>,
    pub ray_tracing: Option<&'a str>,
    pub profile: &'a str,
    pub modes: &'a [Mode],
    pub presets: &'a BTreeMap<String, String>,
    pub options: &'a [OptionSpec],
    pub recording_modes: &'a [String],
    pub recording_hotkey: Option<&'a str>,
    pub recording_unsupported_options: &'a [String],
    pub capture: bool,
    pub benchmark: bool,
    pub shader_preparation: bool,
    pub requires: &'a [String],
    pub option_groups: &'a [OptionGroup],
    pub required_files: &'a [String],
    /// The installed executable differs from the reviewed pin.
    pub hash_mismatch: bool,
    /// The user accepted this exact executable digest.
    pub accepted: bool,
    /// The executable is readable but differs from the reviewed build and was
    /// not accepted. Accept & Play confirms it once, for this digest.
    pub needs_acceptance: bool,
    /// The launch wrapper changed since it was reviewed or accepted, and the
    /// user may accept the current one for this installation.
    pub wrapper_changed: bool,
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut sha = Sha256::new();
    let mut file = crate::storage::regular_file(path)?;
    io::copy(&mut file, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

/// What tells one content of a file from another without reading it.
type Stamp = (u64, u64, u64, i64, i64, i64, i64);

/// The digest of a file to show, read again only when the file changed. A
/// runtime's executable has hundreds of megabytes, and Play looks at it every
/// few seconds. What starts is always hashed again right before
/// ([`crate::session::Active::spawn`]).
fn shown_hash(path: &Path) -> io::Result<String> {
    static KNOWN: Mutex<BTreeMap<PathBuf, (Stamp, String)>> = Mutex::new(BTreeMap::new());
    let stamp = |meta: &fs::Metadata| {
        (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        )
    };
    let before = fs::symlink_metadata(path)?;
    if let Ok(known) = KNOWN.lock()
        && let Some((at, digest)) = known.get(path)
        && *at == stamp(&before)
    {
        return Ok(digest.clone());
    }
    let digest = hash_file(path)?;
    // Another write right after this one may not show in the times.
    let settled = crate::storage::now() as i64 > before.ctime() + 2;
    if settled
        && fs::symlink_metadata(path).is_ok_and(|after| stamp(&after) == stamp(&before))
        && let Ok(mut known) = KNOWN.lock()
    {
        known.insert(path.into(), (stamp(&before), digest.clone()));
    }
    Ok(digest)
}

pub fn reviewed_script(path: &Path, expected: &str) -> Result<Vec<u8>, String> {
    let mut script = Vec::new();
    crate::storage::regular_file(path)
        .and_then(|file| file.take(128 * 1024).read_to_end(&mut script))
        .map_err(|e| format!("Cannot read audited wrapper: {e}"))?;
    if format!("{:x}", Sha256::digest(&script)) != expected {
        return Err(
            "Wrapper changed since review. Launch is disabled until the adapter is reviewed."
                .into(),
        );
    }
    Ok(script)
}

/// Environment variables a user-supplied descriptor must never set: they can
/// affect the launcher's shell, dynamic loader or session before the runtime
/// starts, and are outside a runtime's own configuration surface.
pub fn dangerous_env(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "PATH"
            | "HOME"
            | "SHELL"
            | "BASH_ENV"
            | "ENV"
            | "DISPLAY"
            | "WAYLAND_DISPLAY"
            | "XAUTHORITY"
            | "DBUS_SESSION_BUS_ADDRESS"
            | "XDG_RUNTIME_DIR"
            | "XDG_CONFIG_HOME"
            | "XDG_DATA_HOME"
            | "XDG_CACHE_HOME"
            | "XDG_STATE_HOME"
            | "SSL_CERT_FILE"
            | "SSL_CERT_DIR"
    ) || upper.starts_with("LD_")
        // The launcher's own namespace, such as VI_INSTALLATION_ROOT and the
        // modded-session variables.
        || upper.starts_with("VI_")
        || upper.starts_with("DYLD_")
        || upper.starts_with("BASH_FUNC_")
        || upper.starts_with("PYTHON")
        || upper.starts_with("NODE_")
        || upper.starts_with("GIO_")
}

/// A descriptor path must stay inside its runtime root: relative, with only
/// normal components (no absolute prefixes or `..`).
pub fn safe_relative(relative: &str) -> bool {
    use std::path::Component;
    if relative.is_empty() {
        return false;
    }
    let path = Path::new(relative);
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn descriptor_paths(adapter: &Adapter) -> Vec<&str> {
    let mut paths = vec![
        adapter.wrapper.as_str(),
        adapter.binary.as_str(),
        adapter.save_path.as_str(),
    ];
    if !adapter.cache_root.is_empty() {
        paths.push(&adapter.cache_root);
    }
    if let Some(marker) = &adapter.marker {
        paths.push(&marker.path);
    }
    if let Some(set) = &adapter.shader_set {
        paths.push(&set.path);
    }
    if let Some(recording) = &adapter.recording {
        paths.push(&recording.wrapper);
        paths.extend(recording.binary.as_deref());
        paths.extend(recording.required_files.keys().map(String::as_str));
    }
    for task in [&adapter.benchmark, &adapter.shader_preparation]
        .into_iter()
        .flatten()
    {
        paths.push(&task.wrapper);
    }
    paths.extend(adapter.required_files.iter().map(String::as_str));
    paths.extend(adapter.telemetry_root.as_deref());
    paths.extend(adapter.capture_driver.as_deref());
    paths.extend(adapter.capture_output.as_deref());
    if let Some(namespace) = adapter.save_layout.namespace.as_deref()
        && !namespace.is_empty()
    {
        paths.push(namespace);
    }
    paths
}

/// The largest wrapper that is read and run.
const MAX_WRAPPER: usize = 128 * 1024;

/// The cache status of a runtime that keeps its shader cache elsewhere.
pub const OWN_CACHE: &str = "Kept by the runtime";

/// Validates a user-supplied descriptor before it can be discovered or
/// launched. Built-in reviewed descriptors are trusted by origin and are not
/// subject to this check.
pub fn validate_user_descriptor(adapter: &Adapter) -> Result<(), String> {
    if adapter.named_settings(Preset::Recommended).is_none()
        && adapter.named_settings(Preset::Balanced).is_none()
    {
        return Err("descriptor defines neither a Recommended nor a Balanced preset".into());
    }
    for relative in descriptor_paths(adapter) {
        if !safe_relative(relative) {
            return Err(format!("descriptor has an unsafe path: {relative}"));
        }
    }
    if let Some(script) = &adapter.wrapper_script
        && (!script.starts_with("#!") || script.len() > MAX_WRAPPER || script.contains('\0'))
    {
        return Err(
            "descriptor wrapperScript must be a script of at most 128 KiB that starts with #!"
                .into(),
        );
    }
    if let Some(LaunchRoot::Home(relative)) = &adapter.launch_root
        && !safe_relative(relative)
    {
        return Err(format!(
            "descriptor has an unsafe launchRoot folder: {relative:?}"
        ));
    }
    for key in adapter.fixed_env.keys() {
        if dangerous_env(key) {
            return Err(format!(
                "descriptor sets a reserved environment variable: {key}"
            ));
        }
    }
    for option in &adapter.options {
        if dangerous_env(&option.env) {
            return Err(format!(
                "descriptor option sets a reserved environment variable: {}",
                option.env
            ));
        }
    }
    if adapter.platform.native()
        && adapter
            .requires
            .iter()
            .any(|id| id == crate::capabilities::PROTON)
    {
        return Err("a native-linux runtime cannot require Proton".into());
    }
    if let Some(mods) = &adapter.mods {
        if adapter.platform.native() {
            if mods.formats != ["so"] {
                return Err(
                    "descriptor mods.formats for a native-linux runtime must be [\"so\"]".into(),
                );
            }
            if !mods.asi_hosts.is_empty() {
                return Err("descriptor mods.asiHosts needs a Windows runtime".into());
            }
        } else if mods.formats.is_empty()
            || mods
                .formats
                .iter()
                .any(|format| !matches!(format.as_str(), "dll" | "asi"))
        {
            return Err("descriptor mods.formats may only list \"dll\" and \"asi\"".into());
        }
        if let Some(dir) = &mods.state_dir
            && !valid_state_dir(dir)
        {
            return Err(format!(
                "descriptor mods.stateDir must be one folder name starting with '.': {dir:?}"
            ));
        }
        for host in &mods.asi_hosts {
            let plain = host.len() <= 64
                && host.ends_with(".dll")
                && host
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
            if !plain {
                return Err(format!(
                    "descriptor mods.asiHosts must be lower-case .dll file names: {host:?}"
                ));
            }
        }
        if !crate::storage::id(&format!("{}-modded", adapter.profile)) {
            return Err("descriptor profile cannot name a modded save profile".into());
        }
    }
    Ok(())
}

impl Adapter {
    /// Fills v2 defaults. v1 CNF manifests keep the historical CNF behavior;
    /// other v1 families receive generic defaults instead of inheriting CNF's
    /// save namespace, game files and telemetry parser.
    pub fn normalize(&mut self) {
        if self.version < 2 {
            if self.family == Family::Cnf {
                if self.telemetry.is_empty() {
                    self.telemetry = vec!["cnf-v1".into()];
                }
                if self.launch_profile.is_empty() {
                    self.launch_profile = "cnf".into();
                }
                if self.save_layout.namespace.is_none() {
                    self.save_layout.namespace = Some("7952987A/saves".into());
                }
                if self.save_layout.versioning.is_none() {
                    self.save_layout.versioning = Some(SaveVersioning::Numbered);
                }
                if self.required_files.is_empty() {
                    self.required_files = vec![
                        "GTA6-Build/game_scarlett_master.exe".into(),
                        "GTA6-Build/shaders.rpf".into(),
                    ];
                }
            } else {
                if self.launch_profile.is_empty() {
                    self.launch_profile = "generic".into();
                }
                if self.save_layout.versioning.is_none() {
                    self.save_layout.versioning = Some(SaveVersioning::Plain);
                }
            }
        } else {
            if self.launch_profile.is_empty() {
                self.launch_profile = "generic".into();
            }
            if self.save_layout.versioning.is_none() {
                self.save_layout.versioning = Some(SaveVersioning::Plain);
            }
        }
    }

    /// True when the Saves page may add saves to this runtime's save profile.
    /// The saves must be versioned, so a newer save can be added beside the
    /// existing ones. Every such profile can, the stable one included: adding
    /// never replaces or deletes a save, and the profile is backed up first.
    pub fn receives_saves(&self) -> bool {
        self.save_layout.numbered()
    }

    /// Every runtime-relative path this adapter reads or writes.
    pub fn paths(&self) -> Vec<&str> {
        let mut paths = vec![
            self.wrapper.as_str(),
            self.binary.as_str(),
            self.cache_root.as_str(),
            self.save_path.as_str(),
        ];
        paths.extend(self.marker.iter().map(|marker| marker.path.as_str()));
        if let Some(recording) = &self.recording {
            paths.push(&recording.wrapper);
            paths.extend(recording.binary.as_deref());
            paths.extend(recording.required_files.keys().map(String::as_str));
        }
        paths.extend(
            [&self.benchmark, &self.shader_preparation]
                .into_iter()
                .flatten()
                .map(|task| task.wrapper.as_str()),
        );
        paths.extend(self.required_files.iter().map(String::as_str));
        paths.extend(self.shader_set.iter().map(|set| set.path.as_str()));
        paths.extend(self.telemetry_root.as_deref());
        paths.extend(self.capture_driver.as_deref());
        paths.extend(self.capture_output.as_deref());
        paths
    }

    pub fn task(&self, kind: crate::session::LaunchKind) -> Option<&TaskSpec> {
        use crate::session::LaunchKind;
        match kind {
            LaunchKind::Benchmark => self.benchmark.as_ref(),
            LaunchKind::PrepareShaders => self.shader_preparation.as_ref(),
            _ => None,
        }
        .filter(|recipe| !recipe.review.trim().is_empty())
    }

    pub fn defaults(&self) -> Settings {
        // Built-in descriptors always define a preset. A user descriptor is
        // rejected at import without one, but a descriptor written by an
        // earlier build may still exist; never panic on it.
        self.named_settings(Preset::Recommended)
            .or_else(|| self.named_settings(Preset::Balanced))
            .unwrap_or_else(|| Settings {
                preset: Preset::Balanced,
                mode: String::new(),
                options: self
                    .options
                    .iter()
                    .map(|option| (option.id.clone(), option.default.clone()))
                    .collect(),
                env: BTreeMap::new(),
            })
    }

    pub fn named_settings(&self, preset: Preset) -> Option<Settings> {
        Some(Settings {
            preset,
            mode: self.presets.get(preset.key()?)?.clone(),
            options: self
                .options
                .iter()
                .map(|o| (o.id.clone(), o.default.clone()))
                .collect(),
            env: BTreeMap::new(),
        })
    }

    pub fn reconcile_settings(&self, current: &mut Settings, legacy: bool) {
        let defaults = self.defaults();
        if legacy && self.id == "cnf-v117-amd" && current.preset == Preset::Balanced {
            let mut old = defaults.clone();
            old.preset = Preset::Balanced;
            if *current == old {
                *current = defaults;
                return;
            }
            old.mode = "1440p-fg-bal".into();
            old.options.insert("exposure".into(), "0".into());
            if *current == old {
                *current = defaults;
                return;
            }
        }
        current.options.retain(|id, value| {
            self.options
                .iter()
                .any(|option| option.id == *id && option.values.contains_key(value))
        });
        for (id, value) in defaults.options {
            current.options.entry(id).or_insert(value);
        }
        if !self.modes.iter().any(|mode| mode.id == current.mode) {
            current.mode = defaults.mode;
        }
        if self.validate(current).is_err() {
            current.preset = Preset::Custom;
        }
    }

    pub fn validate<'a>(&'a self, settings: &Settings) -> Result<&'a Mode, String> {
        let mode = self
            .modes
            .iter()
            .find(|mode| mode.id == settings.mode)
            .ok_or("Unsupported graphics combination")?;
        for (id, value) in &settings.options {
            if !self
                .options
                .iter()
                .any(|o| &o.id == id && o.values.contains_key(value))
            {
                return Err(format!("Unsupported value for {id}"));
            }
        }
        if settings.env.len() > MAX_USER_ENV {
            return Err(format!(
                "At most {MAX_USER_ENV} environment variables can be set"
            ));
        }
        if let Some(problem) = settings
            .env
            .iter()
            .find_map(|(name, value)| env_problem(self, name, value))
        {
            return Err(problem);
        }
        if settings.preset != Preset::Custom
            && self.named_settings(settings.preset).is_none_or(|named| {
                named.mode != settings.mode || named.options != settings.options
            })
        {
            return Err(
                "The named preset does not match these settings. Select Custom for overrides."
                    .into(),
            );
        }
        Ok(mode)
    }

    pub fn cache_status(&self, games: &Path) -> &'static str {
        if self.family == Family::Mock {
            return "Synthetic";
        }
        if let Some(marker) = &self.marker {
            let compatible = fs::read_to_string(games.join(&marker.path))
                .is_ok_and(|value| value.lines().any(|line| line == marker.line));
            if !compatible {
                return "Incompatible";
            }
        }
        if self.cache_root.is_empty() {
            return OWN_CACHE;
        }
        let populated = |part| {
            fs::read_dir(games.join(&self.cache_root).join(part))
                .is_ok_and(|mut entries| entries.any(|entry| entry.is_ok()))
        };
        if populated("shaders") && populated("pipelines") {
            "Present"
        } else {
            "Not built yet"
        }
    }

    /// Reads and verifies the launch wrapper. Returns the exact bytes to run.
    ///
    /// The pinned wrapper hash is always accepted. A changed wrapper is only
    /// accepted for non-official trust tiers and only when its current digest
    /// was explicitly remembered. Official runtimes are never weakened.
    pub fn wrapper_bytes(
        &self,
        root: &Path,
        acceptance: &crate::registry::Acceptance<'_>,
    ) -> Result<Vec<u8>, String> {
        let (bytes, actual) = self.read_wrapper(root)?;
        if actual == self.wrapper_hash {
            return Ok(bytes);
        }
        if acceptance.allow_wrapper_change && acceptance.wrapper_digest == Some(actual.as_str()) {
            return Ok(bytes);
        }
        Err(if acceptance.allow_wrapper_change {
            "The launch wrapper changed since you trusted this runtime. Press Accept & Play \
             if you trust it as it is now."
        } else {
            "The launch wrapper changed since it was reviewed. Restore the reviewed file."
        }
        .to_owned())
    }

    /// The launch wrapper's bytes, as they would run, and their digest.
    fn read_wrapper(&self, root: &Path) -> Result<(Vec<u8>, String), String> {
        if let Some(script) = &self.wrapper_script {
            let bytes = script.clone().into_bytes();
            let digest = format!("{:x}", Sha256::digest(&bytes));
            return Ok((bytes, digest));
        }
        let path = root.join(&self.wrapper);
        let file = crate::storage::regular_file(&path)
            .map_err(|error| format!("Cannot read launch wrapper {}: {error}", self.wrapper))?;
        let mut bytes = Vec::new();
        file.take(MAX_WRAPPER as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        Ok((bytes, digest))
    }

    /// The digest a user accepts for the launch wrapper.
    pub fn wrapper_digest(&self, root: &Path) -> Option<String> {
        match &self.wrapper_script {
            Some(_) => self.read_wrapper(root).ok().map(|(_, digest)| digest),
            None => hash_file(&root.join(&self.wrapper)).ok(),
        }
    }

    pub fn view(
        &self,
        games: &Path,
        acceptance: &crate::registry::Acceptance<'_>,
    ) -> RuntimeView<'_> {
        let real = self.family != Family::Mock;
        let hash = real
            .then(|| shown_hash(&games.join(&self.binary)).ok())
            .flatten();
        let cache = self.cache_status(games);
        let hash_mismatch = real && hash.as_deref() != Some(&self.binary_hash);
        let accepted = hash_mismatch
            && hash
                .as_deref()
                .is_some_and(|actual| acceptance.exe_digest == Some(actual));
        let wrapper_issue = if !real {
            None
        } else {
            self.wrapper_bytes(games, acceptance).err()
        };
        // A readable wrapper that differs from both the pin and the accepted
        // digest, where the user may accept wrapper changes.
        let wrapper_changed = real
            && acceptance.allow_wrapper_change
            && self.read_wrapper(games).is_ok_and(|(_, digest)| {
                digest != self.wrapper_hash && acceptance.wrapper_digest != Some(digest.as_str())
            });
        let needs_acceptance = hash_mismatch && !accepted && hash.is_some();
        let launch_issue = if !real {
            None
        } else if hash_mismatch && !accepted {
            Some(if hash.is_none() {
                "Runtime executable is missing. Restore the runtime folder, or choose another runtime on the Runtimes page.".into()
            } else {
                "The executable hash differs from the reviewed build. Accept it once if you trust this file.".into()
            })
        } else if !acceptance.allow_wrapper_change && self.launch_root.is_none() {
            Some(UNVERIFIED_LAUNCH_ROOT.into())
        } else if let Some(error) = self
            .shader_set
            .as_ref()
            .and_then(|set| set.verify(games).err())
        {
            Some(error)
        } else if self.shared_save_risk {
            Some("This experimental wrapper shares Final saves. Launch is disabled until it has an isolated save profile.".into())
        } else if cache == "Incompatible" {
            Some("The expected cache compatibility marker is missing".into())
        } else if self.opt_in
            && crate::storage::checked_dir(games, Path::new(&self.save_path)).is_err()
        {
            Some("The experimental build needs its initialized, isolated save directory.".into())
        } else {
            wrapper_issue
        };
        let recording = self
            .recording
            .as_ref()
            .filter(|recording| real && recording.available(games));
        RuntimeView {
            id: &self.id,
            family: self.family,
            platform: self.platform,
            name: &self.name,
            revision: &self.revision,
            provenance: &self.provenance,
            upstream: self.upstream.as_deref(),
            hash,
            expected_hash: &self.binary_hash,
            cache_compatibility: &self.cache_compatibility,
            cache,
            launch_issue,
            experimental: self.experimental,
            opt_in: self.opt_in,
            detailed_timing: self.detailed_timing,
            retained_mips_mib: self
                .fixed_env
                .get("CNF_KEPT_MIPS_MB")
                .and_then(|value| value.parse().ok()),
            ray_tracing: self.ray_tracing.as_deref(),
            profile: &self.profile,
            modes: &self.modes,
            presets: &self.presets,
            options: &self.options,
            recording_modes: recording.map_or(&[], |rec| &rec.modes),
            recording_hotkey: if real {
                recording.map(|rec| rec.hotkey.as_deref().unwrap_or("F9"))
            } else {
                Some("F8")
            },
            recording_unsupported_options: recording.map_or(&[], |rec| &rec.unsupported_options),
            capture: self.capture
                && real
                && self
                    .capture_driver
                    .as_ref()
                    .is_some_and(|driver| games.join(driver).is_dir()),
            benchmark: !real
                || self
                    .task(crate::session::LaunchKind::Benchmark)
                    .is_some_and(|task| {
                        reviewed_script(&games.join(&task.wrapper), &task.hash).is_ok()
                    }),
            shader_preparation: !real
                || self
                    .task(crate::session::LaunchKind::PrepareShaders)
                    .is_some_and(|task| {
                        reviewed_script(&games.join(&task.wrapper), &task.hash).is_ok()
                    }),
            requires: &self.requires,
            option_groups: &self.option_groups,
            required_files: &self.required_files,
            needs_acceptance,
            hash_mismatch,
            accepted,
            wrapper_changed,
        }
    }
}

pub fn roster(mock: bool) -> Vec<Adapter> {
    let manifests = [
        include_str!("../adapters/cnf-v117-amd.json"),
        include_str!("../adapters/victory-hwrt.json"),
        include_str!("../adapters/cnf-v118-stream.json"),
        include_str!("../adapters/cnf-v123-amd.json"),
        include_str!("../adapters/cnf-v124-amd.json"),
    ];
    let mut roster: Vec<Adapter> = manifests
        .iter()
        .map(|manifest| {
            let mut adapter: Adapter =
                serde_json::from_str(manifest).expect("bundled adapter schema");
            assert!(adapter.version >= 1 && adapter.version <= MANIFEST_VERSION);
            adapter.normalize();
            assert!(
                adapter
                    .options
                    .iter()
                    .all(|option| !option.env.contains("KEPT_MIPS"))
            );
            assert!(adapter.fixed_env.iter().all(|(name, value)| {
                !name.contains("KEPT_MIPS")
                    || (matches!(
                        adapter.id.as_str(),
                        "cnf-v118-stream" | "cnf-v123-amd" | "cnf-v124-amd"
                    ) && name == "CNF_KEPT_MIPS_MB"
                        && value == "1024")
            }));
            adapter
        })
        .collect();
    if mock {
        // Keep the entire dev session on synthetic data, even when real installs exist.
        let mut sample = roster.remove(0);
        sample.id = "mock".into();
        sample.family = Family::Mock;
        sample.name = "CNF · Mock runtime".into();
        sample.revision = "Synthetic dataset".into();
        sample.provenance = "VI Launcher development fixture".into();
        sample.cache_compatibility = "Mock adapter v1".into();
        sample.profile = "mock".into();
        sample.save_path = "mock-saves".into();
        sample.binary_hash.clear();
        sample.recording = None;
        sample.cnf_memory_watchdog = false;
        sample.requires.clear();
        sample.required_files.clear();
        sample.option_groups.clear();
        sample.release = None;
        sample.save_layout = SaveLayout {
            namespace: Some(String::new()),
            versioning: Some(SaveVersioning::Plain),
        };
        return vec![sample];
    }
    roster
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_to_show_follows_the_file() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("game.exe");
        for content in ["one", "two"] {
            // The same length, and possibly the same time.
            std::fs::write(&file, content).unwrap();
            assert_eq!(shown_hash(&file).unwrap(), hash_file(&file).unwrap());
        }
        std::fs::remove_file(&file).unwrap();
        assert!(shown_hash(&file).is_err());
    }

    #[test]
    fn every_reviewed_adapter_declares_only_a_verified_launch_root() {
        // Every registered runtime was verified against its pinned wrappers.
        for adapter in roster(false) {
            assert_eq!(
                adapter.launch_root,
                Some(LaunchRoot::Home("Games".into())),
                "{}",
                adapter.id
            );
        }
        // Every descriptor file in the tree, registered or retired, declares
        // a launch root only where its pinned wrappers could be reviewed.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("adapters");
        let mut seen = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let adapter: Adapter =
                serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap();
            assert_eq!(
                adapter.launch_root,
                Some(LaunchRoot::Home("Games".into())),
                "{}",
                adapter.id
            );
            seen += 1;
        }
        assert_eq!(seen, roster(false).len());
    }

    /// The launcher checks `requiredFiles` below the configured game
    /// directory, and a positional wrapper receives that directory plus
    /// `subpath`. Both must name the same tree: every required file lies
    /// below the forwarded folder, so the wrapper checks what the launcher
    /// checked, and the reviewed CNF wrappers find each file directly in the
    /// folder they receive as `$2`.
    #[test]
    fn a_forwarded_game_directory_is_the_tree_the_launcher_checked() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("adapters");
        let mut forwarded = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let adapter: Adapter =
                serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap();
            let Some(contract) = &adapter.game_dir_arg else {
                continue;
            };
            assert!(!adapter.required_files.is_empty(), "{}", adapter.id);
            let below = contract
                .subpath
                .as_deref()
                .map_or_else(std::path::PathBuf::new, std::path::PathBuf::from);
            for file in &adapter.required_files {
                let rest = Path::new(file).strip_prefix(&below).unwrap_or_else(|_| {
                    panic!("{}: {file} is not below {}", adapter.id, below.display())
                });
                // The reviewed wrappers test `$game/<file>` directly.
                assert_eq!(rest.components().count(), 1, "{}: {file}", adapter.id);
            }
            forwarded += 1;
        }
        assert_eq!(forwarded, 4);
    }

    #[test]
    fn a_reviewed_runtime_without_a_launch_root_is_refused_before_play() {
        let root = tempfile::tempdir().unwrap();
        let mut adapter = roster(false).remove(0);
        adapter.launch_root = None;
        let view = adapter.view(root.path(), &crate::registry::Acceptance::default());
        // The executable is missing here too; that is reported first.
        assert!(view.launch_issue.is_some());
        fs::create_dir_all(root.path().join(&adapter.binary).parent().unwrap()).unwrap();
        fs::write(root.path().join(&adapter.binary), b"build").unwrap();
        let digest = hash_file(&root.path().join(&adapter.binary)).unwrap();
        let accepted = crate::registry::Acceptance {
            exe_digest: Some(&digest),
            ..Default::default()
        };
        assert_eq!(
            adapter.view(root.path(), &accepted).launch_issue.as_deref(),
            Some(UNVERIFIED_LAUNCH_ROOT)
        );
        // A user runtime falls back to the wrapper configuration check.
        let user = crate::registry::Acceptance {
            allow_wrapper_change: true,
            ..accepted
        };
        assert_ne!(
            adapter.view(root.path(), &user).launch_issue.as_deref(),
            Some(UNVERIFIED_LAUNCH_ROOT)
        );
    }

    #[test]
    fn launch_roots_parse_and_stay_below_home() {
        let parse = |json: &str| serde_json::from_str::<LaunchRoot>(json).unwrap();
        assert_eq!(parse(r#""environment""#), LaunchRoot::Environment);
        assert_eq!(
            parse(r#"{"home":"Games/cnf"}"#),
            LaunchRoot::Home("Games/cnf".into())
        );
        let mut adapter = roster(false).remove(0);
        adapter.wrapper_hash.clear();
        adapter.binary_hash.clear();
        for bad in ["/abs", "../up", "", "Games/../x"] {
            adapter.launch_root = Some(LaunchRoot::Home(bad.into()));
            let error = validate_user_descriptor(&adapter).unwrap_err();
            assert!(error.contains("launchRoot"), "{bad}: {error}");
        }
        adapter.launch_root = Some(LaunchRoot::Home("Games/cnf-eval/runtime".into()));
        assert!(validate_user_descriptor(&adapter).is_ok());
    }

    #[test]
    fn the_launcher_environment_namespace_is_reserved() {
        for name in [
            "VI_INSTALLATION_ROOT",
            "vi_installation_root",
            "VI_MOD_MOUNT",
            "VI_SESSION",
        ] {
            assert!(dangerous_env(name), "{name}");
        }
        assert!(!dangerous_env("LARP_FRAME_RATE"));
    }

    #[test]
    fn only_retained_builds_are_registered_for_real_launches() {
        let roster = roster(false);
        assert_eq!(
            roster.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            [
                "cnf-v117-amd",
                "victory-hwrt",
                "cnf-v118-stream",
                "cnf-v123-amd",
                "cnf-v124-amd"
            ]
        );
        assert!(
            roster
                .iter()
                .all(|a| a.shader_preparation.is_none() && !a.capture)
        );
    }

    #[test]
    fn v117_uses_its_own_pins_and_no_cnf_profile_enables_aggressive_mip_eviction() {
        let roster = roster(false);
        let amd = roster
            .iter()
            .find(|adapter| adapter.id == "cnf-v117-amd")
            .unwrap();
        assert!(amd.cnf_memory_watchdog);
        let recorder = amd.recording.as_ref().unwrap();
        assert_eq!(recorder.hotkey.as_deref(), Some("F8"));
        assert_ne!(recorder.hash, amd.wrapper_hash);
        assert!(amd.cache_root.ends_with("/cache-v117-amd"));
        let defaults = amd.defaults();
        let mode = amd.validate(&defaults).unwrap();
        assert_eq!(mode.id, "1440p-fg-qual");
        assert_eq!(defaults.options["display"], "borderless");
        assert_eq!(defaults.options["console"], "series-x");
        assert_eq!(defaults.options["exposure"], "1");
        assert_eq!(defaults.options["fg-generator"], "fsr");
        assert_eq!(defaults.options["sparse"], "0");
        assert_eq!(defaults.options["alias"], "1");
        assert!(recorder.modes.contains(&mode.id));
        assert!(
            roster
                .iter()
                .filter(|adapter| adapter.family == Family::Cnf)
                .all(|adapter| adapter
                    .options
                    .iter()
                    .all(|option| !option.env.contains("KEPT_MIPS")))
        );
    }

    #[test]
    fn v123_candidate_has_isolated_pins_and_never_replaces_the_fallbacks() {
        let roster = roster(false);
        let v123 = roster.iter().find(|a| a.id == "cnf-v123-amd").unwrap();
        assert_eq!(
            v123.binary_hash,
            "70dbfa1badd73abf09aa2745d826d4e27509d87302e98c7b2d9cd35873b57bdb"
        );
        assert_eq!(
            v123.wrapper_hash,
            "ca3bb0b54f63ccae5824c69d40b830542090480663ee8ab1626d74bf2efb61fc"
        );
        assert!(v123.opt_in && v123.experimental && v123.cnf_memory_watchdog);
        let recording = v123.recording.as_ref().unwrap();
        assert_eq!(
            recording.hash,
            "6b0801fc87e2e7e4535a61305870476b0c9c5d9ddc79129ec7dd7fb49cb9244d"
        );
        assert_eq!(recording.hotkey.as_deref(), Some("F8"));
        assert_eq!(
            recording.modes,
            v123.modes
                .iter()
                .map(|mode| mode.id.clone())
                .collect::<Vec<_>>()
        );
        assert!(recording.unsupported_options.is_empty());
        assert_eq!(v123.profile, "cnf-v123");
        assert!(v123.save_path.ends_with("/data-v123") && v123.cache_root.ends_with("/cache-v123"));
        for other in roster
            .iter()
            .filter(|a| a.family == Family::Cnf && a.id != v123.id)
        {
            assert_ne!(other.save_path, v123.save_path);
            assert_ne!(other.cache_root, v123.cache_root);
            assert_ne!(other.profile, v123.profile);
            assert_ne!(other.binary_hash, v123.binary_hash);
        }
        // Stable fallback and comparison build keep their reviewed pins and Recommended preset.
        let stable = roster.iter().find(|a| a.id == "cnf-v117-amd").unwrap();
        assert!(!stable.opt_in && stable.recording.is_some());
        assert_eq!(
            stable.binary_hash,
            "713c40fdacef1ebfdb67c621c375427e64ddc5e9518fbe1a58f20f607957a9b8"
        );
        let stream = roster.iter().find(|a| a.id == "cnf-v118-stream").unwrap();
        assert_eq!(
            stream.binary_hash,
            "9522361eef4f6497e1497783630c0588b39e34472f0d1bb4a917eb2fd53d9199"
        );
        let recommended = v123.named_settings(Preset::Recommended).unwrap();
        assert_eq!(recommended.mode, "1440p-fg-qual");
        assert_eq!(v123.validate(&recommended).unwrap().frame_generation, "2×");
        assert_eq!(
            v123.ray_tracing.as_deref(),
            Some("Xbox Series X (DXR 1.1 / Console RT Defaults)")
        );
        let set = v123.shader_set.as_ref().unwrap();
        assert_eq!(set.files, 247);
        assert!(set.path.ends_with("app-cnf-v123/shader-replace"));
    }

    #[test]
    fn runtime_layouts_process_names_and_telemetry_sources_are_declared() {
        let roster = roster(false);
        let sidecar: Vec<_> = roster
            .iter()
            .filter(|adapter| adapter.telemetry_root.is_some())
            .map(|adapter| adapter.id.as_str())
            .collect();
        assert_eq!(sidecar, ["cnf-v118-stream", "cnf-v123-amd", "cnf-v124-amd"]);
        assert!(
            roster
                .iter()
                .filter(|adapter| adapter.telemetry_root.is_some())
                .all(|adapter| adapter.telemetry_prefix.is_some())
        );
        assert!(roster.iter().all(|adapter| {
            !adapter.conflict_processes.is_empty()
                && adapter
                    .conflict_processes
                    .iter()
                    .all(|name| !name.is_empty() && !name.contains('/'))
        }));
        assert!(
            roster
                .iter()
                .all(|adapter| adapter.game_process.as_deref() == Some("main"))
        );
    }

    #[test]
    fn shader_set_rejects_any_changed_added_removed_or_linked_file() {
        let games = tempfile::tempdir().unwrap();
        let root = games.path().join("shaders");
        fs::create_dir_all(root.join("heap")).unwrap();
        fs::write(root.join("a.dxil"), b"portable").unwrap();
        fs::write(root.join("heap/a.dxil"), b"wide").unwrap();
        let (files, digest) = shader_digest(&root).unwrap();
        let set = ShaderSet {
            path: "shaders".into(),
            files,
            digest,
        };
        assert!(set.verify(games.path()).is_ok());
        fs::write(root.join("heap/a.dxil"), b"wid3").unwrap();
        assert!(set.verify(games.path()).is_err());
        fs::write(root.join("heap/a.dxil"), b"wide").unwrap();
        fs::write(root.join("extra.dxil"), b"x").unwrap();
        assert!(set.verify(games.path()).is_err());
        fs::remove_file(root.join("extra.dxil")).unwrap();
        fs::rename(root.join("a.dxil"), root.join("b.dxil")).unwrap();
        assert!(set.verify(games.path()).is_err());
        fs::rename(root.join("b.dxil"), root.join("a.dxil")).unwrap();
        assert!(set.verify(games.path()).is_ok());
        std::os::unix::fs::symlink("/etc/hostname", root.join("link.dxil")).unwrap();
        assert!(set.verify(games.path()).is_err());
        fs::remove_file(root.join("link.dxil")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(set.verify(games.path()).is_err());
    }

    #[test]
    fn recording_rejects_missing_or_changed_sdk_files() {
        let games = tempfile::tempdir().unwrap();
        let wrapper = games.path().join("record.sh");
        fs::write(&wrapper, b"#!/usr/bin/bash\n").unwrap();
        let sdk = games.path().join("sdk.dll");
        fs::write(&sdk, b"reviewed recording SDK").unwrap();
        let recording = Recording {
            wrapper: "record.sh".into(),
            hash: hash_file(&wrapper).unwrap(),
            modes: vec![],
            unsupported_options: vec![],
            victory_recorder: false,
            binary: None,
            binary_hash: None,
            hotkey: None,
            required_files: [("sdk.dll".into(), hash_file(&sdk).unwrap())].into(),
        };
        assert!(recording.available(games.path()));
        fs::write(&sdk, b"changed").unwrap();
        assert!(!recording.available(games.path()));
        fs::remove_file(sdk).unwrap();
        assert!(!recording.available(games.path()));
    }

    #[test]
    fn manifest_v1_keeps_historical_defaults_and_v2_is_generic() {
        let raw = include_str!("../adapters/cnf-v117-amd.json");
        let v1 = raw.replacen("\"version\": 2,", "\"version\": 1,", 1);
        let mut adapter: Adapter = serde_json::from_str(&v1).unwrap();
        adapter.normalize();
        assert_eq!(adapter.telemetry, ["cnf-v1"]);
        assert_eq!(adapter.launch_profile, "cnf");
        assert_eq!(adapter.save_layout.namespace(), "7952987A/saves");
        assert!(adapter.save_layout.numbered());
        assert_eq!(adapter.required_files.len(), 2);

        let mut adapter: Adapter = serde_json::from_str(raw).unwrap();
        adapter.normalize();
        assert_eq!(adapter.version, 2);
        assert_eq!(adapter.launch_profile, "cnf");
        assert_eq!(adapter.save_layout.namespace(), "7952987A/saves");
        assert!(adapter.save_layout.numbered());
        assert!(!adapter.option_groups.is_empty());

        // A v1 non-CNF manifest must not inherit CNF's game files, saves or parser.
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../adapters/victory-hwrt.json")).unwrap();
        value["version"] = 1.into();
        value["telemetry"] = serde_json::json!([]);
        value["launchProfile"] = "".into();
        let object = value.as_object_mut().unwrap();
        object.remove("requiredFiles");
        object.remove("saveLayout");
        let mut adapter: Adapter = serde_json::from_value(value).unwrap();
        adapter.normalize();
        assert_eq!(adapter.launch_profile, "generic");
        assert!(adapter.telemetry.is_empty());
        assert!(adapter.required_files.is_empty());
        assert_eq!(adapter.save_layout.namespace(), "");
        assert!(!adapter.save_layout.numbered());
    }

    #[test]
    fn manifests_cannot_declare_their_own_trust() {
        let raw = include_str!("../adapters/cnf-v117-amd.json");
        let tampered = raw.replacen(
            "\"version\": 2,",
            "\"version\": 2,\n  \"trust\": \"official\",",
            1,
        );
        assert!(serde_json::from_str::<Adapter>(&tampered).is_err());
    }

    #[test]
    fn legacy_adapters_require_only_launch_contracts() {
        let roster = roster(false);
        for adapter in &roster {
            assert!(
                !adapter.requires.iter().any(|id| id == "audio"),
                "{}",
                adapter.id
            );
        }
        let cnf = roster.iter().find(|a| a.id == "cnf-v117-amd").unwrap();
        for id in [
            "wayland",
            "systemd",
            "gpu",
            "ntsync",
            "bubblewrap",
            "proton",
        ] {
            assert!(cnf.requires.iter().any(|item| item == id), "{id}");
        }
    }

    #[test]
    fn remembered_acceptance_clears_only_the_hash_mismatch() {
        use sha2::{Digest, Sha256};
        let root = tempfile::tempdir().unwrap();
        let wrapper = root.path().join("wrap.sh");
        fs::write(&wrapper, b"#!/usr/bin/bash\nexit 0\n").unwrap();
        let wrapper_hash = format!("{:x}", Sha256::digest(fs::read(&wrapper).unwrap()));
        fs::write(root.path().join("game.exe"), b"actual build").unwrap();
        let actual = format!("{:x}", Sha256::digest(b"actual build"));
        let raw = include_str!("../adapters/cnf-v117-amd.json")
            .replace("cnf-eval/runtime/launch-cnf-v117.sh", "wrap.sh")
            .replace(
                "abe19e8dd44d289f35abc813f7eb682fa599b87ad8483aa1f41070c2183e80f1",
                &wrapper_hash,
            )
            .replace("cnf-eval/runtime/app-cnf-v117-amd/larp-v117-amd.exe", "game.exe")
            .replace("cnf-eval/runtime/state/cache-v117-amd", "cache")
            .replace("cnf-eval/runtime/state/data", "saves")
            .replace("\"profile\": \"cnf\"", "\"profile\": \"fixture\"")
            .replace(
                "\"requires\": [\"wayland\", \"systemd\", \"gpu\", \"ntsync\", \"bubblewrap\", \"proton\"]",
                "\"requires\": []",
            );
        let mut adapter: Adapter = serde_json::from_str(&raw).unwrap();
        adapter.normalize();
        let view = adapter.view(root.path(), &crate::registry::Acceptance::default());
        assert!(view.hash_mismatch && !view.accepted);
        assert!(view.launch_issue.unwrap().contains("hash"));
        let accepted = crate::registry::Acceptance {
            exe_digest: Some(&actual),
            ..Default::default()
        };
        let view = adapter.view(root.path(), &accepted);
        assert!(view.hash_mismatch && view.accepted);
        assert_eq!(view.launch_issue, None);
        let wrong = crate::registry::Acceptance {
            exe_digest: Some("wrong"),
            ..Default::default()
        };
        assert!(adapter.view(root.path(), &wrong).launch_issue.is_some());

        // A wrapper changed under an accepted executable can be accepted
        // again, but only where wrapper changes are allowed at all.
        fs::write(&wrapper, b"#!/usr/bin/bash\nexit 1\n").unwrap();
        let changed = format!("{:x}", Sha256::digest(fs::read(&wrapper).unwrap()));
        let user = crate::registry::Acceptance {
            exe_digest: Some(&actual),
            wrapper_digest: None,
            allow_wrapper_change: true,
        };
        let view = adapter.view(root.path(), &user);
        assert!(view.accepted && view.wrapper_changed);
        assert!(view.launch_issue.unwrap().contains("wrapper changed"));
        let official = crate::registry::Acceptance {
            allow_wrapper_change: false,
            ..user
        };
        assert!(!adapter.view(root.path(), &official).wrapper_changed);
        let accepted_again = crate::registry::Acceptance {
            wrapper_digest: Some(&changed),
            ..user
        };
        let view = adapter.view(root.path(), &accepted_again);
        assert!(!view.wrapper_changed);
        assert_eq!(view.launch_issue, None);
    }

    #[test]
    fn user_descriptors_without_a_recommended_or_balanced_preset_are_rejected() {
        let mut adapter = roster(false).remove(0);
        adapter.presets.clear();
        assert_eq!(
            validate_user_descriptor(&adapter).unwrap_err(),
            "descriptor defines neither a Recommended nor a Balanced preset"
        );
        adapter
            .presets
            .insert("Quality".into(), adapter.modes[0].id.clone());
        assert!(validate_user_descriptor(&adapter).is_err());
        adapter
            .presets
            .insert("Balanced".into(), adapter.modes[0].id.clone());
        assert!(validate_user_descriptor(&adapter).is_ok());
    }

    #[test]
    fn declared_mods_name_only_native_plugin_formats_and_plain_hosts() {
        let mut adapter = roster(false).remove(0);
        let declare = |formats: &[&str], hosts: &[&str]| {
            Some(DeclaredMods {
                formats: formats.iter().map(|s| s.to_string()).collect(),
                asi_hosts: hosts.iter().map(|s| s.to_string()).collect(),
                state_dir: None,
            })
        };
        adapter.mods = declare(&["dll", "asi"], &["vicehook.dll"]);
        assert!(validate_user_descriptor(&adapter).is_ok());
        for (formats, hosts) in [
            (&[][..], &[][..]),
            (&["exe"][..], &[][..]),
            (&["dll"][..], &["../x.dll"][..]),
            (&["dll"][..], &["ViceHook.dll"][..]),
            (&["dll"][..], &["host.asi"][..]),
        ] {
            adapter.mods = declare(formats, hosts);
            assert!(
                validate_user_descriptor(&adapter).is_err(),
                "{formats:?} {hosts:?}"
            );
        }
        let parsed: DeclaredMods =
            serde_json::from_str(r#"{"formats":["asi"],"asiHosts":["vicehook.dll"]}"#).unwrap();
        assert_eq!(parsed.asi_hosts, ["vicehook.dll"]);
        assert!(
            serde_json::from_str::<DeclaredMods>(r#"{"formats":["asi"],"mount":"/x"}"#).is_err()
        );
    }

    /// A native Linux runtime loads `.so` packages only, needs no Proton,
    /// and may name a writable loader folder inside its mods folder.
    #[test]
    fn native_linux_descriptors_load_so_packages_without_proton() {
        let mut adapter = roster(false).remove(0);
        adapter
            .requires
            .retain(|id| id != crate::capabilities::PROTON);
        let json = r#"{"formats":["so"],"stateDir":".pengvin"}"#;
        adapter.mods = Some(serde_json::from_str(json).unwrap());
        // A Windows runtime cannot load .so mods.
        assert!(validate_user_descriptor(&adapter).is_err());
        adapter.platform = serde_json::from_str("\"native-linux\"").unwrap();
        assert_eq!(adapter.platform, Platform::NativeLinux);
        assert!(validate_user_descriptor(&adapter).is_ok());
        assert_eq!(
            adapter.mods.as_ref().unwrap().state_dir.as_deref(),
            Some(".pengvin")
        );
        for bad in [
            r#"{"formats":["dll"]}"#,
            r#"{"formats":["so","dll"]}"#,
            r#"{"formats":["so"],"asiHosts":["vicehook.dll"]}"#,
            r#"{"formats":["so"],"stateDir":"pengvin"}"#,
            r#"{"formats":["so"],"stateDir":".."}"#,
            r#"{"formats":["so"],"stateDir":".a/b"}"#,
            r#"{"formats":["so"],"stateDir":"."}"#,
        ] {
            adapter.mods = Some(serde_json::from_str(bad).unwrap());
            assert!(validate_user_descriptor(&adapter).is_err(), "{bad}");
        }
        adapter.mods = None;
        adapter.requires.push(crate::capabilities::PROTON.into());
        assert_eq!(
            validate_user_descriptor(&adapter).unwrap_err(),
            "a native-linux runtime cannot require Proton"
        );
        // Absent means a Windows runtime, as every earlier descriptor is.
        assert_eq!(roster(false)[0].platform, Platform::Windows);
        assert!(serde_json::from_str::<Platform>("\"linux\"").is_err());
    }

    #[test]
    fn reviewed_descriptors_also_meet_the_untrusted_descriptor_rules() {
        // Reviewed metadata is trusted by origin, but it must never rely on
        // that: every bundled descriptor passes the user-descriptor checks.
        for adapter in roster(false) {
            assert!(
                validate_user_descriptor(&adapter).is_ok(),
                "{}: {:?}",
                adapter.id,
                validate_user_descriptor(&adapter)
            );
            assert!(crate::storage::id(&adapter.id) && !adapter.id.contains('.'));
            assert!(adapter.version >= 1 && adapter.version <= MANIFEST_VERSION);
            assert!(
                adapter.native_install.is_none(),
                "{}: a bundled native install contract needs the C02 review first",
                adapter.id
            );
        }
    }

    #[test]
    fn descriptor_defaults_never_panic_without_presets() {
        // A descriptor written by an earlier build may still exist on disk;
        // loading it must not abort every startup.
        let mut adapter = roster(false).remove(0);
        adapter.presets.clear();
        let defaults = adapter.defaults();
        assert_eq!(defaults.preset, Preset::Balanced);
        assert!(defaults.mode.is_empty());
        assert_eq!(defaults.options.len(), adapter.options.len());
    }
}
