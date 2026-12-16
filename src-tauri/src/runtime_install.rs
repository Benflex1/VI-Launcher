//! One-click installation of community runtimes.
//!
//! The catalogue is fixed and compiled in: five upstream projects, each with the
//! rule that picks its release asset and the way the launcher starts it. An
//! install always takes the project's newest release:
//!
//! 1. The release is read from the GitHub API. The tag and asset names are
//!    validated, and the download link is built from them, never taken from the
//!    response.
//! 2. The asset is downloaded over HTTPS only and must match the SHA-256 GitHub
//!    records for it. A release without a recorded digest is refused.
//! 3. Archives are unpacked with [`crate::archive`] into a staging folder;
//!    nothing in them runs during the install.
//! 4. The package replaces `app/` in `<data>/runtimes/<id>`. `state/` (prefix,
//!    saves and caches) is kept across updates.
//! 5. A wrapper (`vi-launch.sh`) and a descriptor (`vi-runtime.json`) are
//!    written beside it, and the folder is imported like any user runtime.
//!
//! Nobody reviewed these runtimes. They are user-supplied runtimes in every
//! respect: the first Play asks to accept the executable digest, and the user
//! is told to make sure the project is safe before installing it.

use crate::archive::{self, Format, Policy};
use crate::cancel::CancelToken;
use crate::staging::StagingArea;
use crate::storage;
use crate::tools::Tools;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

/// Folder below the launcher data folder that holds installed runtimes.
pub const RUNTIMES: &str = "runtimes";
/// Generated launch wrapper, relative to the installation.
pub const WRAPPER: &str = "vi-launch.sh";
/// Generated descriptor, relative to the installation.
pub const DESCRIPTOR: &str = "vi-runtime.json";
/// Record of the installed release, relative to the installation.
const RECORD: &str = "vi-install.json";
/// Every generated descriptor's provenance starts with this, which is how a
/// later install recognises a descriptor it may replace.
pub const PROVENANCE: &str = "Installed by VI Launcher from ";
/// The largest release asset the launcher downloads.
const MAX_ASSET: u64 = 2 * 1024 * 1024 * 1024;
/// The environment variable that carries the console profile option.
const CONSOLE_ENV: &str = "RUNTIME_CONSOLE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asset {
    Exact(&'static str),
    Pattern {
        prefix: &'static str,
        suffix: &'static str,
    },
}

impl Asset {
    fn matches(self, name: &str) -> bool {
        match self {
            Self::Exact(exact) => name == exact,
            Self::Pattern { prefix, suffix } => {
                name.len() > prefix.len() + suffix.len()
                    && name.starts_with(prefix)
                    && name.ends_with(suffix)
            }
        }
    }
}

/// How a package is started. Each kind has its own wrapper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    /// larp release package with its own `linux/run.sh` (LarpCity).
    LarpLinux,
    /// VODKA portable package with `linux/run.sh`.
    Vodka,
    /// Windows-only larp package started through umu-run (larp-amd).
    LarpWindows,
    /// Single Windows executable with a `play` command (MiniXS).
    MiniXs,
    /// Flatpak bundle of the project's own launcher (VIctory-xmem).
    Xmemlauncher,
}

/// One project in the catalogue.
#[derive(Debug)]
pub struct Entry {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub summary: &'static str,
    pub note: Option<&'static str>,
    /// `None` takes the newest non-prerelease release; a tag names a rolling
    /// release that is replaced in place upstream.
    tag: Option<&'static str>,
    asset: Asset,
    launch: Launch,
}

pub const CATALOG: [Entry; 5] = [
    Entry {
        id: "vodka",
        name: "VODKA",
        repo: "skuza-oss/vodka",
        summary: "Portable runtime with its own Linux scripts.",
        note: None,
        tag: None,
        asset: Asset::Exact("vodka-win64.zip"),
        launch: Launch::Vodka,
    },
    Entry {
        id: "larpcity",
        name: "LarpCity",
        repo: "larpcity/larp",
        summary: "The upstream larp runtime, Linux package.",
        note: None,
        tag: None,
        asset: Asset::Pattern {
            prefix: "larp-",
            suffix: "-linux-linux-FULL.zip",
        },
        launch: Launch::LarpLinux,
    },
    Entry {
        id: "larp-amd",
        name: "larp-amd",
        repo: "iceboerg00/larp-amd",
        summary: "larp with fixes for AMD graphics cards.",
        note: Some("Made for AMD graphics cards. Runs through Proton with umu-run."),
        tag: None,
        asset: Asset::Pattern {
            prefix: "larp-amd-",
            suffix: ".zip",
        },
        launch: Launch::LarpWindows,
    },
    Entry {
        id: "minixs",
        name: "MiniXS",
        repo: "Androtim/MiniXS",
        summary: "larp-based runtime tuned for low memory use.",
        note: Some(
            "Runs through Proton with umu-run. Fetches the D3D12 Agility SDK on first Play.",
        ),
        tag: None,
        asset: Asset::Exact("MiniXS.exe"),
        launch: Launch::MiniXs,
    },
    Entry {
        id: "victory-xmem",
        name: "VIctory-xmem",
        repo: "lobomfz/VIctory-xmem",
        summary: "Installs Xmemlauncher, the project's own launcher, which builds and starts the runtime.",
        note: Some(
            "AMD RDNA 2 or newer only. Needs Flatpak. Play opens Xmemlauncher, which builds a patched graphics driver (about 20 GB) and keeps its own settings and saves.",
        ),
        tag: Some("xmemlauncher-latest"),
        asset: Asset::Exact("xmemlauncher-x86_64.flatpak"),
        launch: Launch::Xmemlauncher,
    },
];

/// True for a link the launcher may hand to the browser: an `https` URL with
/// a host, no credentials and only printable ASCII. Runtime project and
/// release pages are opened this way.
pub fn is_web_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    url.len() <= 2048
        && !host.is_empty()
        && !host.contains('@')
        && url.bytes().all(|byte| {
            byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\' | b'`' | b'<' | b'>')
        })
}

pub fn entry(id: &str) -> Result<&'static Entry, String> {
    CATALOG
        .iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("{id} is not a runtime VI Launcher can install"))
}

/// The release an install takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub asset: String,
    pub size: u64,
    pub sha256: String,
    /// GitHub's update time, which tells a rolling release's versions apart.
    pub updated: String,
}

/// What `vi-install.json` records about the installed release.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub tag: String,
    pub asset: String,
    pub sha256: String,
    #[serde(default)]
    pub updated: String,
    pub installed_at: u64,
}

/// A catalogue entry as the Runtimes page shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    pub id: &'static str,
    pub name: &'static str,
    pub url: String,
    pub summary: &'static str,
    pub note: Option<&'static str>,
    pub installed: Option<Installed>,
}

pub fn root(data: &Path, id: &str) -> PathBuf {
    data.join(RUNTIMES).join(id)
}

pub fn installed(data: &Path, id: &str) -> Option<Installed> {
    storage::json(&root(data, id).join(RECORD)).ok()
}

pub fn catalog(data: &Path) -> Vec<CatalogView> {
    CATALOG
        .iter()
        .map(|entry| CatalogView {
            id: entry.id,
            name: entry.name,
            url: format!("https://github.com/{}", entry.repo),
            summary: entry.summary,
            note: entry.note,
            installed: installed(data, entry.id),
        })
        .collect()
}

/// The install in progress, for the progress bar. One install runs at a time.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub phase: String,
    pub received: u64,
    pub total: u64,
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

pub fn progress() -> Option<Progress> {
    PROGRESS.lock().ok().and_then(|progress| progress.clone())
}

/// Updates the progress of the install that holds the slot for `id`.
fn report(id: &str, phase: &str, received: u64, total: u64) {
    if let Ok(mut progress) = PROGRESS.lock()
        && let Some(current) = progress.as_mut()
        && current.id == id
    {
        current.phase = phase.into();
        current.received = received;
        current.total = total;
    }
}

/// Claims the single install slot until dropped.
#[derive(Debug)]
pub struct Slot;

impl Slot {
    pub fn claim(id: &str) -> Result<Self, String> {
        let mut progress = PROGRESS
            .lock()
            .map_err(|_| "Install state unavailable".to_owned())?;
        if let Some(current) = progress.as_ref() {
            return Err(format!(
                "Another runtime ({}) is being installed. Wait until it finishes.",
                current.id
            ));
        }
        *progress = Some(Progress {
            id: id.into(),
            phase: "Checking the newest release".into(),
            received: 0,
            total: 0,
        });
        Ok(Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut progress) = PROGRESS.lock() {
            *progress = None;
        }
    }
}

/// A tag or asset name that can be placed in a URL path and a file name.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

fn api_url(entry: &Entry) -> String {
    match entry.tag {
        Some(tag) => format!(
            "https://api.github.com/repos/{}/releases/tags/{tag}",
            entry.repo
        ),
        None => format!(
            "https://api.github.com/repos/{}/releases/latest",
            entry.repo
        ),
    }
}

/// The download link, built from validated names only.
pub fn download_url(entry: &Entry, release: &Release) -> String {
    format!(
        "https://github.com/{}/releases/download/{}/{}",
        entry.repo, release.tag, release.asset
    )
}

/// Reads one release from the GitHub API response.
fn parse_release(entry: &Entry, body: &[u8]) -> Result<Release, String> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| format!("GitHub returned an unreadable release for {}", entry.name))?;
    if value["draft"].as_bool() == Some(true) {
        return Err(format!("The newest {} release is a draft", entry.name));
    }
    let tag = value["tag_name"].as_str().unwrap_or_default();
    if !safe_name(tag) || entry.tag.is_some_and(|expected| expected != tag) {
        return Err(format!(
            "The newest {} release has an unexpected tag",
            entry.name
        ));
    }
    let assets = value["assets"].as_array().cloned().unwrap_or_default();
    let mut matching = assets.iter().filter(|asset| {
        asset["name"]
            .as_str()
            .is_some_and(|name| entry.asset.matches(name))
    });
    let asset = matching.next().ok_or_else(|| {
        format!(
            "The newest {} release ({tag}) has no package for Linux that VI Launcher knows",
            entry.name
        )
    })?;
    if matching.next().is_some() {
        return Err(format!(
            "The newest {} release ({tag}) has more than one matching package",
            entry.name
        ));
    }
    let name = asset["name"].as_str().unwrap_or_default();
    if !safe_name(name) {
        return Err(format!(
            "The {} package has an unexpected file name",
            entry.name
        ));
    }
    let size = asset["size"].as_u64().unwrap_or(0);
    if size == 0 || size > MAX_ASSET {
        return Err(format!(
            "The {} package is empty or larger than 2 GiB",
            entry.name
        ));
    }
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| {
            format!(
                "GitHub has no SHA-256 for the {} package, so it cannot be verified. Nothing was installed.",
                entry.name
            )
        })?;
    Ok(Release {
        tag: tag.into(),
        asset: name.into(),
        size,
        sha256,
        updated: asset["updated_at"].as_str().unwrap_or_default().into(),
    })
}

fn curl(tools: &Tools, purpose: &str) -> Result<std::process::Command, String> {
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
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--user-agent",
            "VI-Launcher",
        ]);
    Ok(command)
}

/// Asks GitHub for the release an install of `entry` would take.
pub fn fetch_release(tools: &Tools, entry: &Entry) -> Result<Release, String> {
    let output = curl(tools, "Installing runtimes")?
        .args([
            "--max-time",
            "30",
            "--max-filesize",
            "4194304",
            "--header",
            "Accept: application/vnd.github+json",
        ])
        .arg(api_url(entry))
        .output()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    if !output.status.success() {
        return Err(network_error(
            &String::from_utf8_lossy(&output.stderr),
            entry,
        ));
    }
    parse_release(entry, &output.stdout)
}

fn network_error(stderr: &str, entry: &Entry) -> String {
    let reason = if stderr.contains("403") || stderr.contains("429") {
        "GitHub refused the request because of its rate limit. Try again in an hour."
    } else if stderr.contains("404") {
        "GitHub did not find the release."
    } else if stderr.contains("resolve host") || stderr.contains("connect") {
        "GitHub could not be reached. Check the network connection."
    } else if stderr.contains("timed out") {
        "The connection timed out."
    } else {
        "The download failed."
    };
    format!(
        "Could not get {}: {reason} Nothing was installed.",
        entry.name
    )
}

/// Downloads the release asset to `destination` and reports the bytes so far.
fn download(
    tools: &Tools,
    entry: &Entry,
    release: &Release,
    destination: &Path,
) -> Result<(), String> {
    let mut child = curl(tools, "Installing runtimes")?
        .args([
            "--retry",
            "2",
            "--max-time",
            "3600",
            "--max-filesize",
            &release.size.to_string(),
            "--output",
        ])
        .arg(destination)
        .arg(download_url(entry, release))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        let received = fs::metadata(destination).map_or(0, |meta| meta.len());
        report(entry.id, "Downloading", received, release.size);
        std::thread::sleep(Duration::from_millis(250));
    };
    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        return Err(network_error(&stderr, entry));
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = storage::regular_file(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Downloads `release` into a staging folder and verifies and unpacks it.
/// Nothing downloaded runs.
pub fn download_and_stage(
    tools: &Tools,
    data: &Path,
    entry: &Entry,
    release: &Release,
) -> Result<Staged, String> {
    stage(data, entry, release, |path| {
        download(tools, entry, release, path)
    })
}

/// A verified package waiting in a staging folder.
pub struct Staged {
    dir: crate::staging::StagingDir,
    /// The package root below the staging folder, `app` or `app/<top folder>`.
    package: String,
}

/// Downloads with `fetch` into a staging folder below `<data>/runtimes`,
/// verifies the digest and unpacks the package.
fn stage(
    data: &Path,
    entry: &Entry,
    release: &Release,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Staged, String> {
    let runtimes = data.join(RUNTIMES);
    storage::private_dir(&runtimes).map_err(|error| error.to_string())?;
    let area = StagingArea::new(&runtimes.join(".staging")).map_err(|error| error.to_string())?;
    let dir = area.create(entry.id).map_err(|error| error.to_string())?;
    let file = dir.path().join(&release.asset);
    fetch(&file)?;
    report(entry.id, "Verifying", release.size, release.size);
    let digest = sha256_file(&file)?;
    if digest != release.sha256 {
        return Err(format!(
            "The downloaded {} package does not match the SHA-256 GitHub records for it. Nothing was installed.",
            entry.name
        ));
    }
    let app = dir.path().join("app");
    fs::create_dir(&app).map_err(|error| error.to_string())?;
    let mut package = "app".to_owned();
    match Format::from_name(&release.asset) {
        Some(format) => {
            report(entry.id, "Unpacking", release.size, release.size);
            archive::extract(&file, format, &app, Policy::RUNTIME, &CancelToken::new()).map_err(
                |error| format!("The {} package cannot be unpacked: {error}", entry.name),
            )?;
            // A package with a single top folder (LarpCity's `Larp/`) is used
            // from that folder.
            let entries: Vec<_> = fs::read_dir(&app)
                .map_err(|error| error.to_string())?
                .flatten()
                .collect();
            if let [only] = entries.as_slice()
                && only.file_type().is_ok_and(|kind| kind.is_dir())
                && let Some(name) = only.file_name().to_str()
            {
                package = format!("app/{name}");
            }
            fs::remove_file(&file).map_err(|error| error.to_string())?;
        }
        None => fs::rename(&file, app.join(&release.asset)).map_err(|error| error.to_string())?,
    }
    let staged = Staged { dir, package };
    let executable = binary(entry, release);
    if !staged
        .dir
        .path()
        .join(&staged.package)
        .join(&executable)
        .is_file()
    {
        return Err(format!(
            "The {} package does not contain {executable}. Its layout changed; VI Launcher cannot start it yet.",
            entry.name
        ));
    }
    if let Some(script) = linux_script(entry)
        && !staged
            .dir
            .path()
            .join(&staged.package)
            .join(script)
            .is_file()
    {
        return Err(format!(
            "The {} package does not contain {script}. Its layout changed; VI Launcher cannot start it yet.",
            entry.name
        ));
    }
    Ok(staged)
}

/// Stages `bytes` as the downloaded release file.
#[cfg(test)]
pub fn stage_bytes(
    data: &Path,
    entry: &Entry,
    release: &Release,
    bytes: &[u8],
) -> Result<Staged, String> {
    stage(data, entry, release, |path| {
        fs::write(path, bytes).map_err(|error| error.to_string())
    })
}

/// The executable whose digest Accept & Play shows, relative to the package.
fn binary(entry: &Entry, release: &Release) -> String {
    match entry.launch {
        Launch::LarpLinux | Launch::LarpWindows => "bin/larp.exe".into(),
        Launch::Vodka => "vodka.exe".into(),
        Launch::MiniXs | Launch::Xmemlauncher => release.asset.clone(),
    }
}

fn linux_script(entry: &Entry) -> Option<&'static str> {
    matches!(entry.launch, Launch::LarpLinux | Launch::Vodka).then_some("linux/run.sh")
}

/// Puts a staged package in place of the installed one and writes the
/// wrapper, descriptor and install record. `state/` is never touched. The
/// caller holds the launcher's operation lease and no session is running.
pub fn place(
    data: &Path,
    entry: &Entry,
    release: &Release,
    staged: Staged,
) -> Result<PathBuf, String> {
    let root = root(data, entry.id);
    storage::private_dir(&root).map_err(|error| error.to_string())?;
    // The save and cache folders the descriptor names exist before the
    // first Play, so Saves can list and back them up.
    for folder in ["state/data", "state/cache"] {
        fs::create_dir_all(root.join(folder)).map_err(|error| error.to_string())?;
    }
    let app = root.join("app");
    let old = root.join("app.old");
    if fs::symlink_metadata(&old).is_ok() {
        crate::staging::remove_tree(&old).map_err(|error| error.to_string())?;
    }
    if fs::symlink_metadata(&app).is_ok() {
        fs::rename(&app, &old).map_err(|error| error.to_string())?;
    }
    let package = staged.package.clone();
    if let Err(error) = staged.dir.commit(Some(&package), &app) {
        if fs::symlink_metadata(&old).is_ok() {
            let _ = fs::rename(&old, &app);
        }
        return Err(format!(
            "Could not put the new {} in place: {error}",
            entry.name
        ));
    }
    let _ = crate::staging::remove_tree(&old);

    write_launch_files(&root, entry, release)?;
    storage::write_json(
        &root.join(RECORD),
        &Installed {
            tag: release.tag.clone(),
            asset: release.asset.clone(),
            sha256: release.sha256.clone(),
            updated: release.updated.clone(),
            installed_at: storage::now(),
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(root)
}

/// Writes the wrapper and descriptor this launcher generates for `release`.
/// An update to the newest release that is already installed rewrites them
/// too, so fixes to the generated files reach installs without a download.
pub fn write_launch_files(root: &Path, entry: &Entry, release: &Release) -> Result<(), String> {
    let wrapper = root.join(WRAPPER);
    storage::write_text(&wrapper, &wrapper_script(entry, release))
        .map_err(|error| error.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    let descriptor = serde_json::to_string_pretty(&descriptor(entry, release))
        .map_err(|error| error.to_string())?;
    storage::write_text(&root.join(DESCRIPTOR), &format!("{descriptor}\n"))
        .map_err(|error| error.to_string())
}

impl Installed {
    /// The release this record describes, as far as the generated launch
    /// files need it.
    pub fn release(&self) -> Release {
        Release {
            tag: self.tag.clone(),
            asset: self.asset.clone(),
            size: 0,
            sha256: self.sha256.clone(),
            updated: self.updated.clone(),
        }
    }
}

/// True when the wrapper and descriptor in `root` are exactly the ones this
/// launcher generates for `release`.
pub fn launch_files_current(root: &Path, entry: &Entry, release: &Release) -> bool {
    let Ok(descriptor) = serde_json::to_string_pretty(&descriptor(entry, release)) else {
        return false;
    };
    fs::read_to_string(root.join(WRAPPER)).is_ok_and(|text| text == wrapper_script(entry, release))
        && fs::read_to_string(root.join(DESCRIPTOR))
            .is_ok_and(|text| text == format!("{descriptor}\n"))
}

/// True when `installed` already is `release`.
pub fn current(installed: Option<&Installed>, release: &Release) -> bool {
    installed
        .is_some_and(|installed| installed.tag == release.tag && installed.sha256 == release.sha256)
}

/// The value of every game setting below that leaves it to the game: the
/// wrapper then sets no variable, and the setting stays in the game's own menu
/// (F10). A variable fixes the setting for the session and locks it there.
const IN_GAME: &str = "game";
const IN_GAME_LABEL: &str = "Set in the game (F10)";

/// The game settings that a larp-based runtime takes from `LARP_*` variables,
/// as its own settings table (`crates/larp-game/src/settings.rs`) declares
/// them. Each runtime's list holds only the values that runtime accepts.
/// LarpCity's run.sh sets its own defaults, so it keeps its own options above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GameSettings {
    resolutions: &'static [&'static str],
    frame_rates: &'static [&'static str],
    /// `LARP_DISPLAY_MODE` (borderless or windowed).
    window_mode: bool,
    /// XeSS as an upscaler and a frame generator.
    xess: bool,
    /// The `ultra quality` upscaler mode.
    ultra_quality: bool,
}

impl GameSettings {
    fn of(launch: Launch) -> Option<Self> {
        match launch {
            // skuza-oss/vodka v0.7.6.
            Launch::Vodka => Some(Self {
                resolutions: &[
                    "3840x2400",
                    "3840x2160",
                    "3440x1440",
                    "2560x1600",
                    "2560x1440",
                    "1920x1200",
                    "1920x1080",
                    "1680x1050",
                    "1664x936",
                    "1280x800",
                    "1280x720",
                ],
                frame_rates: &["20", "30", "40", "60"],
                window_mode: true,
                xess: true,
                ultra_quality: true,
            }),
            // iceboerg00/larp-amd as of 2026-12-07.
            Launch::LarpWindows => Some(Self {
                resolutions: &[
                    "3840x2160",
                    "5120x1440",
                    "3840x1600",
                    "3440x1440",
                    "2560x1440",
                    "2560x1080",
                    "1920x1080",
                    "1664x936",
                    "1280x720",
                ],
                frame_rates: &["30", "40", "60"],
                window_mode: false,
                xess: false,
                ultra_quality: false,
            }),
            // LarpCity has its own options, MiniXS's settings could not be
            // checked, and Xmemlauncher keeps its own.
            Launch::LarpLinux | Launch::MiniXs | Launch::Xmemlauncher => None,
        }
    }

    fn options(self) -> Vec<Value> {
        let choice =
            |id: &str, label: &str, description: &str, env: &str, values: Vec<(String, String)>| {
                let mut all = serde_json::Map::new();
                all.insert(IN_GAME.into(), IN_GAME_LABEL.into());
                for (value, name) in values {
                    all.insert(value, name.into());
                }
                json!({
                    "id": id,
                    "label": label,
                    "description": description,
                    "env": env,
                    "default": IN_GAME,
                    "values": all,
                    "advanced": false
                })
            };
        let own = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(value, name)| ((*value).to_owned(), (*name).to_owned()))
                .collect::<Vec<_>>()
        };
        let mut upscalers = vec![
            ("off", "The game's own"),
            ("dlss", "NVIDIA DLSS"),
            ("fsr", "AMD FSR"),
        ];
        let mut generators = vec![("dlss", "NVIDIA DLSS"), ("fsr", "AMD FSR")];
        if self.xess {
            upscalers.push(("xess", "Intel XeSS"));
            generators.push(("xess", "Intel XeSS"));
        }
        let mut modes = vec![("native", "Native (anti-aliasing only)")];
        if self.ultra_quality {
            modes.push(("ultra-quality", "Ultra quality"));
        }
        modes.extend([
            ("quality", "Quality"),
            ("balanced", "Balanced"),
            ("performance", "Performance"),
            ("ultra-performance", "Ultra performance"),
        ]);
        let mut options = vec![choice(
            "resolution",
            "Output resolution",
            "The size of the game's window and picture. It is set once, at start.",
            "RUNTIME_RESOLUTION",
            self.resolutions
                .iter()
                .map(|size| ((*size).to_owned(), size.replace('x', " × ")))
                .collect(),
        )];
        if self.window_mode {
            options.push(choice(
                "window-mode",
                "Window mode",
                "Borderless fills the monitor. Alt+Enter switches while playing.",
                "RUNTIME_DISPLAY_MODE",
                own(&[("borderless", "Borderless"), ("windowed", "Windowed")]),
            ));
        }
        options.extend([
            choice(
                "fps",
                "Frame rate",
                "Frames a second the game aims for.",
                "RUNTIME_FRAME_RATE",
                self.frame_rates
                    .iter()
                    .map(|rate| ((*rate).to_owned(), format!("{rate} FPS")))
                    .collect(),
            ),
            choice(
                "upscaler",
                "Upscaler",
                "What upscales the picture in place of the game's own.",
                "RUNTIME_UPSCALER",
                own(&upscalers),
            ),
            choice(
                "upscaler-mode",
                "Upscaler mode",
                "Render size while an upscaler runs. Lower sizes are faster and less sharp.",
                "RUNTIME_UPSCALER_MODE",
                own(&modes),
            ),
            choice(
                "sharpening",
                "Upscaler sharpening",
                "Sharpening of the upscaled picture. None with the game's own upscaler.",
                "RUNTIME_SHARPENING",
                own(&[
                    ("off", "Off"),
                    ("0.2", "0.2"),
                    ("0.4", "0.4"),
                    ("0.6", "0.6"),
                    ("0.8", "0.8"),
                    ("1", "1.0"),
                ]),
            ),
            choice(
                "frame-generation",
                "Frame generation",
                "Pictures generated between the game's frames. Needs an upscaler other than the game's own.",
                "RUNTIME_FRAME_GENERATION",
                own(&[("off", "Off"), ("2x", "2×"), ("3x", "3×"), ("4x", "4×")]),
            ),
            choice(
                "frame-generator",
                "Frame generator",
                "What generates the extra pictures. FSR makes one between each pair of frames.",
                "RUNTIME_FRAME_GENERATOR",
                own(&generators),
            ),
            choice(
                "reflex",
                "NVIDIA Reflex",
                "Lowers input latency on NVIDIA cards. Boost also keeps the card at its highest clock.",
                "RUNTIME_REFLEX",
                own(&[("off", "Off"), ("on", "On"), ("boost", "On + Boost")]),
            ),
        ]);
        options
    }

    fn groups(self) -> Value {
        let display = if self.window_mode {
            json!(["resolution", "window-mode", "fps"])
        } else {
            json!(["resolution", "fps"])
        };
        json!([
            { "id": "display", "label": "Display", "options": display },
            {
                "id": "rendering",
                "label": "Rendering",
                "options": [
                    "upscaler", "upscaler-mode", "sharpening",
                    "frame-generation", "frame-generator", "reflex", "console"
                ]
            }
        ])
    }
}

/// The user-supplied descriptor for an installed release.
fn descriptor(entry: &Entry, release: &Release) -> Value {
    let console = json!({
        "id": "console",
        "label": "Console profile",
        "description": "The console the game is told it runs on. Series S uses less memory.",
        "env": CONSOLE_ENV,
        "default": "series-x",
        "values": { "series-x": "Series X", "series-s": "Series S" },
        "advanced": false
    });
    let xmem = entry.launch == Launch::Xmemlauncher;
    // LarpCity's run.sh sets these through the environment, which locks them
    // in the game's own settings menu (F10): the launcher offers them instead.
    let larpcity = entry.launch == Launch::LarpLinux;
    // LarpCity and VODKA load native mods themselves; their wrappers follow
    // the modded-session protocol (PRELUDE).
    let mods = matches!(entry.launch, Launch::LarpLinux | Launch::Vodka)
        .then(|| json!({ "formats": ["dll", "asi"], "asiHosts": ["vicehook.dll"] }));
    let mut options = if xmem { vec![] } else { vec![console] };
    let mut groups = json!([]);
    if larpcity {
        options.extend([
            json!({
                "id": "upscaler",
                "label": "Upscaler",
                "description": "What upscales the picture. Automatic uses FSR on AMD cards and DLSS on NVIDIA cards that have it.",
                "env": "RUNTIME_UPSCALER",
                "default": "auto",
                "values": { "auto": "Automatic", "fsr": "AMD FSR", "dlss": "NVIDIA DLSS", "off": "The game's own" },
                "advanced": false
            }),
            json!({
                "id": "upscaler-mode",
                "label": "Upscaler mode",
                "description": "Render size while FSR or DLSS upscales. Lower sizes are faster and less sharp.",
                "env": "RUNTIME_UPSCALER_MODE",
                "default": "balanced",
                "values": {
                    "native": "Native (anti-aliasing only)",
                    "ultra-quality": "Ultra quality",
                    "quality": "Quality",
                    "balanced": "Balanced",
                    "performance": "Performance",
                    "ultra-performance": "Ultra performance"
                },
                "advanced": false
            }),
            json!({
                "id": "fps",
                "label": "Frame rate",
                "description": "Frames a second the game aims for. The game's own is 30.",
                "env": "RUNTIME_FRAME_RATE",
                "default": "60",
                "values": { "30": "30 FPS", "40": "40 FPS", "60": "60 FPS", "120": "120 FPS", "240": "240 FPS" },
                "advanced": false
            }),
        ]);
        groups = json!([
            { "id": "display", "label": "Display", "options": ["fps"] },
            { "id": "rendering", "label": "Rendering", "options": ["upscaler", "upscaler-mode", "console"] }
        ]);
    } else if let Some(game) = GameSettings::of(entry.launch) {
        options.extend(game.options());
        groups = game.groups();
    }
    // The larp-based runtimes keep the game's own data folder in state/data:
    // versioned saves in `7952987A/saves`, as the CNF builds do, so Saves can
    // add saves from another profile. Xmemlauncher keeps its saves elsewhere.
    let save_layout = if xmem {
        json!({ "versioning": "plain" })
    } else {
        json!({ "namespace": "7952987A/saves", "versioning": "numbered" })
    };
    let mut descriptor = json!({
        "version": 2,
        "id": entry.id,
        "family": if xmem { "Victory" } else { "Cnf" },
        "name": entry.name,
        "revision": release.tag,
        "release": release.tag,
        "provenance": format!(
            "{PROVENANCE}https://github.com/{}/releases/tag/{} · {} · SHA-256 {}",
            entry.repo, release.tag, release.asset, release.sha256
        ),
        "upstream": format!("https://github.com/{}", entry.repo),
        "wrapper": WRAPPER,
        "wrapperHash": "",
        "launchRoot": "environment",
        "binary": format!("app/{}", binary(entry, release)),
        "binaryHash": "",
        "cacheRoot": "state/cache",
        "cacheCompatibility": format!("{} {}", entry.name, release.tag),
        "profile": entry.id,
        "savePath": "state/data",
        "saveLayout": save_layout,
        "modes": [{
            "id": "default",
            "output": "Set in the game",
            "internal": "Set by the runtime",
            "upscaler": "Runtime default",
            "quality": "Runtime default",
            "frameGeneration": "Runtime default"
        }],
        "presets": { "Recommended": "default" },
        "options": options,
        "optionGroups": groups,
        "marker": null,
        "rayTracing": null,
        "shaderSet": null,
        "recording": null,
        "benchmark": null,
        "shaderPreparation": null,
        "launchProfile": "generic",
        "gameDirArg": { "position": 2 }
    });
    if let Some(mods) = mods {
        descriptor["mods"] = mods;
    }
    descriptor
}

const PRELUDE: &str = r#"#!/usr/bin/env bash
# Generated by VI Launcher for @NAME@ @TAG@ (https://github.com/@REPO@).
# Replaced on every install or update; do not edit.
# Called as: vi-launch.sh <mode> <game folder>
set -euo pipefail
root="${VI_INSTALLATION_ROOT:?VI Launcher did not name the installation}"
app="$root/app"
state="$root/state"
console="${RUNTIME_CONSOLE:-series-x}"
mkdir -p "$state/data" "$state/cache"

# Modded Play (VI_SESSION=modded): VI Launcher names this mod profile's own
# folders for saves, the Wine prefix and settings, and the prepared mods in
# VI_MOD_DEPLOYMENT. The vanilla saves and prefix are never used then; the
# shader cache and the downloaded upscaler files are shared.
marks="$state"
modded=""
mod_folder() {
    local i kind source
    for ((i = 0; i < ${VI_MOD_STATE_COUNT:-0}; i++)); do
        kind="VI_MOD_STATE_${i}_KIND"
        source="VI_MOD_STATE_${i}_SOURCE"
        if [[ "${!kind:-}" == "$1" && -n "${!source:-}" ]]; then
            printf '%s\n' "${!source}"
            return
        fi
    done
    echo "VI Launcher did not name the modded $1 folder." >&2
    return 1
}
if [[ "${VI_SESSION:-}" == modded ]]; then
    modded=1
    mods="${VI_MOD_DEPLOYMENT:?VI Launcher did not name the prepared mods}"
    mod_saves="$(mod_folder saves)"
    mod_prefix="$(mod_folder wine-prefix)"
    mod_config="$(mod_folder config)"
    marks="$mod_config"
fi

# The game executable below the game folder chosen in Settings.
game_exe() {
    local dir="${1:-}" candidate
    if [[ -z "$dir" ]]; then
        echo "No game folder was passed. Choose the game folder in Settings." >&2
        exit 1
    fi
    for candidate in "$dir" "$dir/game" "$dir/GTA6-Build" "$dir/GTA6-Build/game"; do
        if [[ -f "$candidate/game_scarlett_master.exe" ]]; then
            printf '%s\n' "$candidate/game_scarlett_master.exe"
            return
        fi
    done
    echo "game_scarlett_master.exe was not found in $dir. Choose the folder that holds the game files in Settings." >&2
    exit 1
}

wine_path() {
    printf 'Z:%s\n' "${1//\//\\}"
}

# Proton: the path in state/proton-path when it exists. Otherwise the
# runtime's own script chooses (LarpCity and VODKA know which builds break the
# game), or umu-run uses UMU-Proton, which it downloads and keeps current.
use_proton() {
    if [[ -f "$state/proton-path" ]]; then
        PROTONPATH="$(head -n 1 "$state/proton-path")"
        export PROTONPATH
    fi
}

need_umu() {
    if ! command -v umu-run >/dev/null 2>&1; then
        echo "umu-run was not found. Install umu-launcher from your distribution, then press Play again." >&2
        exit 1
    fi
}

# Runs a one-time setup step and remembers that it succeeded, per prefix.
once() {
    local marker="$marks/.$1"
    shift
    if [[ ! -f "$marker" ]]; then
        if "$@"; then
            : >"$marker"
        else
            echo "warning: setup step '$*' failed; continuing" >&2
        fi
    fi
}
"#;

const LARP_LINUX: &str = r#"
exe="$(game_exe "${2:-}")"
export LARP_LINUX_CONFIG="$state/linux.env"
export LARP_LINUX_CACHE="$state/cache"
if [[ -n "$modded" ]]; then
    # larp.exe loads mods from %LOCALAPPDATA%\larp\mods in this own prefix.
    export LARP_LINUX_DATA="$mod_config" WINEPREFIX="$mod_prefix"
    export LARP_LINUX_DLSS_DIR="$state/dlss" LARP_LINUX_FSR_DIR="$state/fsr"
    LARP_DATA_DIR="$(wine_path "$mod_saves")"
    export LARP_DATA_DIR
    export PRESSURE_VESSEL_FILESYSTEMS_RW="${PRESSURE_VESSEL_FILESYSTEMS_RW:+$PRESSURE_VESSEL_FILESYSTEMS_RW:}$mod_saves"
else
    # Mods off on Play means no mods at all.
    export LARP_LINUX_DATA="$state" LARP_NO_MODS=1
fi
# The choices on the Graphics page. run.sh fills in the rest.
case "${RUNTIME_UPSCALER:-auto}" in
    fsr | dlss | off) export LARP_UPSCALER="$RUNTIME_UPSCALER" ;;
esac
case "${RUNTIME_UPSCALER_MODE:-}" in
    native | ultra-quality | quality | balanced | performance | ultra-performance)
        export LARP_UPSCALER_SCALE="${RUNTIME_UPSCALER_MODE//-/ }" ;;
esac
case "${RUNTIME_FRAME_RATE:-}" in
    30 | 40 | 60 | 120 | 240) export LARP_FRAME_RATE="$RUNTIME_FRAME_RATE" ;;
esac
use_proton
need_umu
# setup.sh installs Microsoft's shader compiler with winetricks. Run winetricks
# through umu, so Proton's Wine does it: the system Wine would rewrite the
# Proton prefix and ask to install Wine Mono.
mkdir -p "$state/bin"
cat >"$state/bin/winetricks" <<'SHIM'
#!/usr/bin/env bash
set -euo pipefail
if [[ "${1:-}" == -q ]]; then shift; fi
if [[ -x "${PROTONPATH:-}/protonfixes/winetricks" ]]; then
    WINEPREFIX="$(realpath -m "$WINEPREFIX")"
    export WINEPREFIX
    exec umu-run winetricks "$@"
fi
# A Proton without its own winetricks, such as Proton Experimental: use the
# system one, as LarpCity does, without Wine asking to install Mono or Gecko.
export WINEDLLOVERRIDES="${WINEDLLOVERRIDES:+$WINEDLLOVERRIDES;}mscoree,mshtml="
here="$(dirname "$(realpath "$0")")"
path=":$PATH:"
PATH="${path//:$here:/:}"
PATH="${PATH#:}"
PATH="${PATH%:}"
exec winetricks -q "$@"
SHIM
chmod +x "$state/bin/winetricks"
PATH="$state/bin:$PATH" once setup-done bash "$app/linux/setup.sh"
if [[ -n "$modded" ]]; then
    local_mods="$mod_prefix/pfx/drive_c/users/steamuser/AppData/Local/larp/mods"
    rm -rf -- "$local_mods"
    mkdir -p -- "$local_mods"
    cp -R -- "$mods/." "$local_mods/"
fi
args=()
if [[ "$console" == series-s ]]; then args+=(--console series-s); fi
exec bash "$app/linux/run.sh" "$exe" -- "${args[@]}"
"#;

/// The Graphics page choices of VODKA and larp-amd ([`GameSettings`]) as the
/// runtime's own variables. `game`, or any value the runtime does not take,
/// sets nothing, which leaves that setting to the game's menu.
const GAME_SETTINGS: &str = r#"
# The choices on the Graphics page. "game" leaves a setting to the game (F10).
game_setting() {
    local name="$1" value="$2" allowed
    shift 2
    for allowed in "$@"; do
        if [[ "$value" == "$allowed" ]]; then
            export "$name=$value"
            return
        fi
    done
}
game_setting LARP_RESOLUTION "${RUNTIME_RESOLUTION:-}" \
    3840x2400 3840x2160 5120x1440 3840x1600 3440x1440 2560x1600 2560x1440 \
    2560x1080 1920x1200 1920x1080 1680x1050 1664x936 1280x800 1280x720
game_setting LARP_DISPLAY_MODE "${RUNTIME_DISPLAY_MODE:-}" borderless windowed
game_setting LARP_FRAME_RATE "${RUNTIME_FRAME_RATE:-}" 20 30 40 60
game_setting LARP_UPSCALER "${RUNTIME_UPSCALER:-}" off dlss fsr xess
# The runtime takes the render scale as a number.
case "${RUNTIME_UPSCALER_MODE:-}" in
    native) export LARP_UPSCALER_SCALE=1 ;;
    ultra-quality) export LARP_UPSCALER_SCALE=0.77 ;;
    quality) export LARP_UPSCALER_SCALE=0.667 ;;
    balanced) export LARP_UPSCALER_SCALE=0.58 ;;
    performance) export LARP_UPSCALER_SCALE=0.5 ;;
    ultra-performance) export LARP_UPSCALER_SCALE=0.334 ;;
esac
game_setting LARP_SHARPENING "${RUNTIME_SHARPENING:-}" off 0.2 0.4 0.6 0.8 1
game_setting LARP_FRAME_GENERATION "${RUNTIME_FRAME_GENERATION:-}" off 2x 3x 4x
game_setting LARP_FRAME_GENERATOR "${RUNTIME_FRAME_GENERATOR:-}" dlss fsr xess
game_setting LARP_REFLEX "${RUNTIME_REFLEX:-}" off on boost
"#;

const VODKA: &str = r#"
exe="$(game_exe "${2:-}")"
export LARP_LINUX_CACHE="$state/cache"
if [[ -n "$modded" ]]; then
    export LARP_LINUX_DATA="$mod_saves" WINEPREFIX="$mod_prefix" LARP_MODS_DIR="$mods"
else
    # Mods off on Play means no mods at all.
    export LARP_LINUX_DATA="$state/data" WINEPREFIX="$state/prefix" LARP_NO_MODS=1
fi
use_proton
need_umu
once compiler-installed bash "$app/linux/setup.sh" --install-compiler
args=()
if [[ "$console" == series-s ]]; then args+=(--console series-s); fi
exec bash "$app/linux/run.sh" "$exe" -- "${args[@]}"
"#;

const LARP_WINDOWS: &str = r#"
exe="$(game_exe "${2:-}")"
export WINEPREFIX="$state/prefix" GAMEID=umu-default STORE=none
export LARP_DATA_DIR="$(wine_path "$state/data")"
export LARP_CACHE_DIR="$(wine_path "$state/cache")"
export LARP_FSR_PATH="$(wine_path "$app/bin/fsr")"
export LARP_DLSS_PATH="$(wine_path "$app/bin/dlss")"
export VKD3D_CONFIG="${VKD3D_CONFIG:-pipeline_library_app_cache}"
export PRESSURE_VESSEL_FILESYSTEMS_RW="$root:$(dirname "$exe")"
use_proton
need_umu
args=(run "$(wine_path "$exe")" --execute)
if [[ "$console" == series-s ]]; then args+=(--console series-s); fi
args+=(-- -skipToIIS)
cd "$app"
exec umu-run "$app/bin/larp.exe" "${args[@]}"
"#;

const MINIXS: &str = r#"
exe="$(game_exe "${2:-}")"
export WINEPREFIX="$state/prefix" GAMEID=umu-default STORE=none
export LARP_DATA_DIR="$(wine_path "$state/data")"
export LARP_CACHE_DIR="$(wine_path "$state/cache")"
export PRESSURE_VESSEL_FILESYSTEMS_RW="$root:$(dirname "$exe")"
use_proton
need_umu
cd "$app"
if [[ ! -f "$app/D3D12/D3D12Core.dll" ]]; then
    umu-run "$app/@ASSET@" get-d3d12
fi
args=(play "$(wine_path "$exe")")
if [[ "$console" == series-s ]]; then args+=(--series-s); fi
exec umu-run "$app/@ASSET@" "${args[@]}"
"#;

const XMEMLAUNCHER: &str = r#"
app_id=io.github.tim_van_oudheusden.Xmemlauncher
if ! command -v flatpak >/dev/null 2>&1; then
    echo "Flatpak was not found. Install flatpak from your distribution, then press Play again." >&2
    exit 1
fi
bundle="$app/@ASSET@"
installed="$state/.flatpak-installed"
digest="$(sha256sum "$bundle" | cut -d' ' -f1)"
if [[ "$(cat "$installed" 2>/dev/null || true)" != "$digest" ]]; then
    echo "Installing Xmemlauncher for this user (flatpak install --user)..."
    flatpak install --user --noninteractive --reinstall --bundle "$bundle"
    printf '%s\n' "$digest" >"$installed"
fi
echo "Opening Xmemlauncher. VIctory-xmem is set up and started there."
exec flatpak run "$app_id"
"#;

fn wrapper_script(entry: &Entry, release: &Release) -> String {
    let body = match entry.launch {
        Launch::LarpLinux => LARP_LINUX,
        Launch::Vodka => VODKA,
        Launch::LarpWindows => LARP_WINDOWS,
        Launch::MiniXs => MINIXS,
        Launch::Xmemlauncher => XMEMLAUNCHER,
    };
    let settings = if GameSettings::of(entry.launch).is_some() {
        GAME_SETTINGS
    } else {
        ""
    };
    format!("{PRELUDE}{settings}{body}")
        .replace("@NAME@", entry.name)
        .replace("@TAG@", &release.tag)
        .replace("@REPO@", entry.repo)
        .replace("@ASSET@", &release.asset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::zip_bytes;

    fn release_json(tag: &str, assets: &[(&str, Option<&str>)]) -> Vec<u8> {
        let assets: Vec<Value> = assets
            .iter()
            .map(|(name, digest)| {
                json!({
                    "name": name,
                    "size": 42,
                    "digest": digest,
                    "updated_at": "2026-12-01T00:00:00Z",
                    "browser_download_url": "https://evil.example/payload"
                })
            })
            .collect();
        serde_json::to_vec(&json!({ "tag_name": tag, "draft": false, "assets": assets })).unwrap()
    }

    const DIGEST: &str = "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

    #[test]
    fn the_package_is_picked_by_name_and_the_link_is_built_not_taken() {
        let larpcity = entry("larpcity").unwrap();
        let body = release_json(
            "v1.3.1",
            &[
                ("larp-v1.3.1-windows-FULL.zip", Some(DIGEST)),
                ("larp-v1.3.1-linux-linux-FULL.zip", Some(DIGEST)),
                ("larp-v1.3.1-linux-linux-UPDATE.zip", Some(DIGEST)),
                ("SHA256SUMS.txt", Some(DIGEST)),
            ],
        );
        let release = parse_release(larpcity, &body).unwrap();
        assert_eq!(release.asset, "larp-v1.3.1-linux-linux-FULL.zip");
        assert_eq!(release.sha256, DIGEST[7..].to_ascii_lowercase());
        assert_eq!(
            download_url(larpcity, &release),
            "https://github.com/larpcity/larp/releases/download/v1.3.1/larp-v1.3.1-linux-linux-FULL.zip"
        );
    }

    #[test]
    fn releases_without_a_digest_or_with_unsafe_names_are_refused() {
        let vodka = entry("vodka").unwrap();
        let missing = release_json("v0.7.0", &[("vodka-win64.zip", None)]);
        assert!(
            parse_release(vodka, &missing)
                .unwrap_err()
                .contains("cannot be verified")
        );
        let short = release_json("v0.7.0", &[("vodka-win64.zip", Some("sha256:abc"))]);
        assert!(parse_release(vodka, &short).is_err());
        let traversal = release_json("../../x", &[("vodka-win64.zip", Some(DIGEST))]);
        assert!(parse_release(vodka, &traversal).is_err());
        let none = release_json("v0.7.0", &[("VODKA-Setup.exe", Some(DIGEST))]);
        assert!(
            parse_release(vodka, &none)
                .unwrap_err()
                .contains("no package")
        );
        let larp_amd = entry("larp-amd").unwrap();
        let ambiguous = release_json(
            "amd-4.7.3",
            &[
                ("larp-amd-4.7.3.zip", Some(DIGEST)),
                ("larp-amd-4.7.3-b.zip", Some(DIGEST)),
            ],
        );
        assert!(
            parse_release(larp_amd, &ambiguous)
                .unwrap_err()
                .contains("more than one")
        );
        let xmem = entry("victory-xmem").unwrap();
        let wrong_tag = release_json("v9", &[("xmemlauncher-x86_64.flatpak", Some(DIGEST))]);
        assert!(parse_release(xmem, &wrong_tag).is_err());
        assert!(api_url(xmem).ends_with("/releases/tags/xmemlauncher-latest"));
        assert!(api_url(vodka).ends_with("/releases/latest"));
    }

    fn sample(asset: &str, bytes: &[u8]) -> Release {
        Release {
            tag: "v1.0.0".into(),
            asset: asset.into(),
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            updated: String::new(),
        }
    }

    fn larpcity_zip() -> Vec<u8> {
        zip_bytes(&[
            ("Larp/", None),
            ("Larp/bin/", None),
            ("Larp/bin/larp.exe", Some(b"larp")),
            ("Larp/linux/", None),
            ("Larp/linux/run.sh", Some(b"#!/bin/bash\n")),
        ])
    }

    #[test]
    fn an_install_unpacks_places_and_describes_the_package() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let bytes = larpcity_zip();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", &bytes);
        let staged = stage(data.path(), larpcity, &release, |path| {
            fs::write(path, &bytes).map_err(|error| error.to_string())
        })
        .unwrap();
        let root = place(data.path(), larpcity, &release, staged).unwrap();
        assert!(
            root.join("app/bin/larp.exe").is_file(),
            "single top folder is used"
        );
        assert!(root.join("app/linux/run.sh").is_file());
        let saves = root.join("state/data");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("save.bin"), b"keep").unwrap();

        let mut adapter: crate::adapters::Adapter = storage::json(&root.join(DESCRIPTOR)).unwrap();
        adapter.normalize();
        crate::adapters::validate_user_descriptor(&adapter).unwrap();
        assert!(adapter.provenance.starts_with(PROVENANCE));
        assert_eq!(adapter.binary, "app/bin/larp.exe");
        assert_eq!(
            adapter.launch_root,
            Some(crate::adapters::LaunchRoot::Environment)
        );
        assert!(
            installed(data.path(), "larpcity").is_some_and(|item| current(Some(&item), &release))
        );

        // An update replaces app/ and keeps state/.
        let newer = zip_bytes(&[
            ("Larp/bin/larp.exe", Some(b"larp 2")),
            ("Larp/linux/run.sh", Some(b"#!/bin/bash\n")),
        ]);
        let mut next = release.clone();
        next.tag = "v1.1.0".into();
        next.sha256 = format!("{:x}", Sha256::digest(&newer));
        let staged = stage(data.path(), larpcity, &next, |path| {
            fs::write(path, &newer).map_err(|error| error.to_string())
        })
        .unwrap();
        place(data.path(), larpcity, &next, staged).unwrap();
        assert_eq!(fs::read(root.join("app/bin/larp.exe")).unwrap(), b"larp 2");
        assert_eq!(fs::read(saves.join("save.bin")).unwrap(), b"keep");
        assert!(!root.join("app.old").exists());
        assert_eq!(installed(data.path(), "larpcity").unwrap().tag, "v1.1.0");
    }

    #[test]
    fn a_tampered_download_or_an_unknown_layout_installs_nothing() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let bytes = larpcity_zip();
        let mut release = sample("larp-v1.0.0-linux-linux-FULL.zip", &bytes);
        release.sha256 = "0".repeat(64);
        let error = stage(data.path(), larpcity, &release, |path| {
            fs::write(path, &bytes).map_err(|error| error.to_string())
        })
        .err()
        .unwrap();
        assert!(error.contains("does not match"));

        let vodka = entry("vodka").unwrap();
        let other = zip_bytes(&[("readme.txt", Some(b"hi"))]);
        let release = sample("vodka-win64.zip", &other);
        let error = stage(data.path(), vodka, &release, |path| {
            fs::write(path, &other).map_err(|error| error.to_string())
        })
        .err()
        .unwrap();
        assert!(error.contains("layout changed"));
        assert!(!root(data.path(), "vodka").exists());
        let leftovers = fs::read_dir(data.path().join(RUNTIMES).join(".staging"))
            .unwrap()
            .count();
        assert_eq!(leftovers, 0, "staging is removed on failure");
    }

    #[test]
    fn a_single_executable_is_placed_as_it_is() {
        let data = tempfile::tempdir().unwrap();
        let minixs = entry("minixs").unwrap();
        let release = sample("MiniXS.exe", b"MZ");
        let staged = stage(data.path(), minixs, &release, |path| {
            fs::write(path, b"MZ").map_err(|error| error.to_string())
        })
        .unwrap();
        let root = place(data.path(), minixs, &release, staged).unwrap();
        assert_eq!(fs::read(root.join("app/MiniXS.exe")).unwrap(), b"MZ");
        let script = fs::read_to_string(root.join(WRAPPER)).unwrap();
        assert!(script.contains("\"$app/MiniXS.exe\" get-d3d12"));
        assert!(
            ["@NAME@", "@TAG@", "@REPO@", "@ASSET@"]
                .iter()
                .all(|placeholder| !script.contains(placeholder)),
            "every placeholder is filled"
        );
    }

    #[test]
    fn every_generated_wrapper_is_valid_bash_and_every_descriptor_validates() {
        for entry in &CATALOG {
            let release = Release {
                tag: "v1.0.0".into(),
                asset: match entry.asset {
                    Asset::Exact(name) => name.into(),
                    Asset::Pattern { prefix, suffix } => format!("{prefix}1.0.0{suffix}"),
                },
                size: 1,
                sha256: "a".repeat(64),
                updated: String::new(),
            };
            let script = wrapper_script(entry, &release);
            assert!(script.contains("VI_INSTALLATION_ROOT"), "{}", entry.id);
            assert!(!script.contains("@ASSET@") && !script.contains("@NAME@"));
            let output = std::process::Command::new("bash")
                .arg("-n")
                .arg("-c")
                .arg(&script)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}: {}",
                entry.id,
                String::from_utf8_lossy(&output.stderr)
            );
            let mut adapter: crate::adapters::Adapter =
                serde_json::from_value(descriptor(entry, &release)).unwrap();
            adapter.normalize();
            crate::adapters::validate_user_descriptor(&adapter).unwrap();
            assert!(storage::id(&adapter.id));
            assert!(
                !crate::adapters::roster(false)
                    .iter()
                    .any(|reviewed| reviewed.id == adapter.id),
                "{} must not shadow a reviewed runtime",
                entry.id
            );
        }
    }

    /// LarpCity's run.sh puts its own upscaler and frame rate in the
    /// environment, which locks them in the game's menu; the Graphics page
    /// choices reach it as LarpCity's variables, and unknown values do not.
    #[test]
    fn larpcity_graphics_options_become_its_variables() {
        use std::os::unix::fs::PermissionsExt;
        let larpcity = entry("larpcity").unwrap();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", b"zip");
        let options = descriptor(larpcity, &release)["options"].clone();
        let ids: Vec<&str> = options
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["console", "upscaler", "upscaler-mode", "fps"]);
        let cases = [
            (
                [
                    ("RUNTIME_UPSCALER", "off"),
                    ("RUNTIME_UPSCALER_MODE", "ultra-performance"),
                    ("RUNTIME_FRAME_RATE", "120"),
                ],
                "off|ultra performance|120",
            ),
            (
                [
                    ("RUNTIME_UPSCALER", "auto"),
                    ("RUNTIME_UPSCALER_MODE", "balanced"),
                    ("RUNTIME_FRAME_RATE", "60"),
                ],
                "unset|balanced|60",
            ),
            (
                [
                    ("RUNTIME_UPSCALER", "x;y"),
                    ("RUNTIME_UPSCALER_MODE", "huge"),
                    ("RUNTIME_FRAME_RATE", "999"),
                ],
                "unset|unset|unset",
            ),
        ];
        for (env, expected) in cases {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("larpcity");
            let log = dir.path().join("env");
            for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                let path = root.join(script);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(
                    &path,
                    format!(
                        "echo \"${{LARP_UPSCALER-unset}}|${{LARP_UPSCALER_SCALE-unset}}|${{LARP_FRAME_RATE-unset}}\" >{}\n",
                        log.display()
                    ),
                )
                .unwrap();
            }
            fs::write(root.join(WRAPPER), wrapper_script(larpcity, &release)).unwrap();
            fs::create_dir_all(root.join("state")).unwrap();
            fs::write(root.join("state/.setup-done"), b"").unwrap();
            let game = dir.path().join("game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            fs::write(bin.join("umu-run"), "#!/usr/bin/env bash\n").unwrap();
            fs::set_permissions(bin.join("umu-run"), fs::Permissions::from_mode(0o755)).unwrap();
            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .envs(env)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected);
        }
    }

    /// VODKA and larp-amd take their game settings from `LARP_*` variables.
    /// "Set in the game" and values the runtime does not take set nothing,
    /// and the upscaler mode reaches it as the number it parses.
    #[test]
    fn game_settings_become_the_runtime_variables_and_in_game_sets_nothing() {
        use std::os::unix::fs::PermissionsExt;
        const VARS: [&str; 9] = [
            "LARP_RESOLUTION",
            "LARP_DISPLAY_MODE",
            "LARP_FRAME_RATE",
            "LARP_UPSCALER",
            "LARP_UPSCALER_SCALE",
            "LARP_SHARPENING",
            "LARP_FRAME_GENERATION",
            "LARP_FRAME_GENERATOR",
            "LARP_REFLEX",
        ];
        let chosen = [
            ("RUNTIME_RESOLUTION", "2560x1440"),
            ("RUNTIME_DISPLAY_MODE", "windowed"),
            ("RUNTIME_FRAME_RATE", "40"),
            ("RUNTIME_UPSCALER", "fsr"),
            ("RUNTIME_UPSCALER_MODE", "ultra-performance"),
            ("RUNTIME_SHARPENING", "0.4"),
            ("RUNTIME_FRAME_GENERATION", "2x"),
            ("RUNTIME_FRAME_GENERATOR", "fsr"),
            ("RUNTIME_REFLEX", "off"),
        ];
        let release = sample("v1.0.0.zip", b"zip");
        for id in ["vodka", "larp-amd"] {
            let entry = entry(id).unwrap();
            let descriptor = descriptor(entry, &release);
            let options = descriptor["options"].as_array().unwrap();
            // Every new option leaves the game in charge until it is changed.
            for option in options.iter().filter(|option| option["id"] != "console") {
                assert_eq!(option["default"], IN_GAME, "{id} {}", option["id"]);
                assert!(option["values"][IN_GAME].is_string());
            }
            let grouped: Vec<&str> = descriptor["optionGroups"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|group| group["options"].as_array().unwrap())
                .map(|option| option.as_str().unwrap())
                .collect();
            for option in options {
                assert!(grouped.contains(&option["id"].as_str().unwrap()), "{id}");
            }
            // Each value offered is one the wrapper passes on.
            let script = wrapper_script(entry, &release);
            for option in options.iter().filter(|option| option["id"] != "console") {
                for value in option["values"].as_object().unwrap().keys() {
                    if value != IN_GAME {
                        assert!(script.contains(value.as_str()), "{id}: {value}");
                    }
                }
            }
            let all_game: Vec<(&str, &str)> =
                chosen.iter().map(|(name, _)| (*name, IN_GAME)).collect();
            let unknown: Vec<(&str, &str)> =
                chosen.iter().map(|(name, _)| (*name, "x;y")).collect();
            let cases = [
                (
                    chosen.to_vec(),
                    "2560x1440|windowed|40|fsr|0.334|0.4|2x|fsr|off",
                ),
                (
                    all_game,
                    "unset|unset|unset|unset|unset|unset|unset|unset|unset",
                ),
                (
                    unknown,
                    "unset|unset|unset|unset|unset|unset|unset|unset|unset",
                ),
            ];
            for (env, expected) in cases {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("env");
                let report = format!(
                    "echo \"{}\" >{}\n",
                    VARS.map(|var| format!("${{{var}-unset}}")).join("|"),
                    log.display()
                );
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    let path = root.join(script);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, &report).unwrap();
                }
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                fs::create_dir_all(root.join("state")).unwrap();
                fs::write(root.join("state/.compiler-installed"), b"").unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let bin = dir.path().join("bin");
                fs::create_dir_all(&bin).unwrap();
                // larp-amd starts larp.exe through umu-run, which reports here.
                fs::write(
                    bin.join("umu-run"),
                    format!("#!/usr/bin/env bash\n{report}"),
                )
                .unwrap();
                fs::set_permissions(bin.join("umu-run"), fs::Permissions::from_mode(0o755))
                    .unwrap();
                let output = std::process::Command::new("bash")
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", dir.path())
                    .env("VI_INSTALLATION_ROOT", &root)
                    .envs(env)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected, "{id}");
            }
        }
    }

    /// The larp-based runtimes keep versioned saves, so Saves can add saves
    /// to them; Xmemlauncher keeps its own and receives none.
    #[test]
    fn installed_larp_runtimes_receive_saves_and_their_launch_files_are_recognised() {
        let release = sample("v1.0.0.zip", b"zip");
        for entry in &CATALOG {
            let mut adapter: crate::adapters::Adapter =
                serde_json::from_value(descriptor(entry, &release)).unwrap();
            adapter.normalize();
            assert_eq!(
                adapter.receives_saves(),
                entry.launch != Launch::Xmemlauncher,
                "{}",
                entry.id
            );
            let dir = tempfile::tempdir().unwrap();
            assert!(!launch_files_current(dir.path(), entry, &release));
            write_launch_files(dir.path(), entry, &release).unwrap();
            assert!(launch_files_current(dir.path(), entry, &release));
            let mut newer = release.clone();
            newer.tag = "v2.0.0".into();
            assert!(!launch_files_current(dir.path(), entry, &newer));
        }
    }

    /// LarpCity and VODKA declare their own mod loading. Modded Play keeps
    /// every piece of state in the launcher-named folders and loads the
    /// prepared mods; vanilla Play turns the runtime's loader off.
    #[test]
    fn modded_play_uses_the_launcher_folders_and_vanilla_loads_no_mods() {
        use std::os::unix::fs::PermissionsExt;
        let release = sample("v1.0.0.zip", b"zip");
        for id in ["larpcity", "vodka"] {
            let entry = entry(id).unwrap();
            let declared = descriptor(entry, &release)["mods"].clone();
            assert_eq!(declared["formats"], json!(["dll", "asi"]), "{id}");
            for modded in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("env");
                let report = format!(
                    "echo \"${{WINEPREFIX-unset}}|${{LARP_LINUX_DATA-unset}}|${{LARP_DATA_DIR-unset}}|${{LARP_MODS_DIR-unset}}|${{LARP_NO_MODS-unset}}\" >>{}\n",
                    log.display()
                );
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    let path = root.join(script);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, &report).unwrap();
                }
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let bin = dir.path().join("bin");
                fs::create_dir_all(&bin).unwrap();
                fs::write(bin.join("umu-run"), "#!/usr/bin/env bash\n").unwrap();
                fs::set_permissions(bin.join("umu-run"), fs::Permissions::from_mode(0o755))
                    .unwrap();
                let deploy = dir.path().join("deploy");
                fs::create_dir_all(&deploy).unwrap();
                fs::write(deploy.join("overlay.asi"), b"MZ").unwrap();
                let state = dir.path().join("mod-state");
                let folders = ["00-saves", "01-wine-prefix", "02-config"];
                for folder in folders {
                    fs::create_dir_all(state.join(folder)).unwrap();
                }
                let mut command = std::process::Command::new("bash");
                command
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", dir.path())
                    .env("VI_INSTALLATION_ROOT", &root);
                if modded {
                    command
                        .env("VI_SESSION", "modded")
                        .env("VI_MOD_DEPLOYMENT", &deploy)
                        .env("VI_MOD_STATE_COUNT", "3");
                    for (index, (kind, folder)) in ["saves", "wine-prefix", "config"]
                        .into_iter()
                        .zip(folders)
                        .enumerate()
                    {
                        command
                            .env(format!("VI_MOD_STATE_{index}_KIND"), kind)
                            .env(format!("VI_MOD_STATE_{index}_SOURCE"), state.join(folder));
                    }
                }
                let output = command.output().unwrap();
                assert!(
                    output.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                // setup.sh, then run.sh: both see the same state.
                let lines = fs::read_to_string(&log).unwrap();
                let lines: Vec<&str> = lines.lines().collect();
                assert_eq!(lines.len(), 2, "{id}: {lines:?}");
                assert_eq!(lines[0], lines[1], "{id}");
                let fields: Vec<&str> = lines[1].split('|').collect();
                let (saves, prefix, config) = (
                    state.join("00-saves"),
                    state.join("01-wine-prefix"),
                    state.join("02-config"),
                );
                let windows = |path: &Path| format!("Z:{}", path.display()).replace('/', "\\");
                match (id, modded) {
                    ("larpcity", true) => {
                        assert_eq!(
                            fields,
                            [
                                prefix.to_str().unwrap(),
                                config.to_str().unwrap(),
                                &windows(&saves),
                                "unset",
                                "unset"
                            ]
                        );
                        let loaded = prefix.join(
                            "pfx/drive_c/users/steamuser/AppData/Local/larp/mods/overlay.asi",
                        );
                        assert!(loaded.is_file());
                        assert!(config.join(".setup-done").is_file());
                        assert!(!root.join("state/.setup-done").exists());
                    }
                    ("vodka", true) => {
                        assert_eq!(
                            fields,
                            [
                                prefix.to_str().unwrap(),
                                saves.to_str().unwrap(),
                                "unset",
                                deploy.to_str().unwrap(),
                                "unset"
                            ]
                        );
                        assert!(config.join(".compiler-installed").is_file());
                    }
                    ("larpcity", false) => {
                        assert_eq!(
                            fields,
                            [
                                "unset",
                                root.join("state").to_str().unwrap(),
                                "unset",
                                "unset",
                                "1"
                            ]
                        );
                    }
                    _ => {
                        assert_eq!(
                            fields,
                            [
                                root.join("state/prefix").to_str().unwrap(),
                                root.join("state/data").to_str().unwrap(),
                                "unset",
                                "unset",
                                "1"
                            ]
                        );
                    }
                }
                if !modded {
                    assert!(fs::read_dir(&prefix).unwrap().next().is_none(), "{id}");
                }
            }
        }
    }

    /// A modded session without its folders stops before the runtime runs.
    #[test]
    fn a_modded_session_without_its_folders_does_not_start() {
        let release = sample("v1.0.0.zip", b"zip");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("larpcity");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(WRAPPER),
            wrapper_script(entry("larpcity").unwrap(), &release),
        )
        .unwrap();
        let output = std::process::Command::new("bash")
            .arg(root.join(WRAPPER))
            .arg("play")
            .arg(dir.path())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("VI_INSTALLATION_ROOT", &root)
            .env("VI_SESSION", "modded")
            .env("VI_MOD_DEPLOYMENT", dir.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("did not name the modded saves folder")
        );
    }

    /// The wrappers never pick a Proton themselves: LarpCity and VODKA skip
    /// builds known to crash the game, and umu-run otherwise uses UMU-Proton.
    /// Only `state/proton-path` names one.
    #[test]
    fn only_state_proton_path_chooses_proton() {
        use std::os::unix::fs::PermissionsExt;
        let tool = |path: &Path, body: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("#!/usr/bin/env bash\n{body}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        for id in ["larpcity", "vodka", "larp-amd", "minixs"] {
            let entry = entry(id).unwrap();
            let asset = match entry.asset {
                Asset::Exact(name) => name.to_owned(),
                Asset::Pattern { prefix, suffix } => format!("{prefix}1.0.0{suffix}"),
            };
            let release = sample(&asset, b"x");
            for chosen in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("proton");
                let record = format!("echo \"${{PROTONPATH-unset}}\" >{}", log.display());
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    tool(&root.join(script), &record);
                }
                fs::create_dir_all(root.join("state/pfx")).unwrap();
                fs::create_dir_all(root.join("app/D3D12")).unwrap();
                fs::write(root.join("app/D3D12/D3D12Core.dll"), b"").unwrap();
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let home = dir.path().join("home");
                tool(
                    &home.join(".local/share/Steam/compatibilitytools.d/proton-z/proton"),
                    "true",
                );
                let bin = dir.path().join("bin");
                tool(&bin.join("umu-run"), &record);
                if chosen {
                    fs::write(root.join("state/proton-path"), "/opt/my-proton\n").unwrap();
                }
                let output = std::process::Command::new("bash")
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", &home)
                    .env("VI_INSTALLATION_ROOT", &root)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let expected = if chosen { "/opt/my-proton" } else { "unset" };
                assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected, "{id}");
            }
        }
    }

    /// LarpCity's setup.sh runs `WINEPREFIX=<prefix>/pfx winetricks -q
    /// d3dcompiler_47`. The wrapper routes that through umu, so Proton's Wine
    /// runs it, and falls back to the system winetricks only for a Proton
    /// without its own.
    #[test]
    fn larpcity_setup_runs_winetricks_with_protons_wine() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let tool = |path: &Path, body: &str| {
            fs::write(path, format!("#!/usr/bin/env bash\n{body}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let larpcity = entry("larpcity").unwrap();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", b"zip");
        for own_winetricks in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("larpcity");
            let prefix = root.join("state/pfx");
            fs::create_dir_all(&prefix).unwrap();
            symlink(".", prefix.join("pfx")).unwrap();
            fs::create_dir_all(root.join("app/linux")).unwrap();
            tool(
                &root.join("app/linux/setup.sh"),
                "WINEPREFIX=\"$LARP_LINUX_DATA/pfx/pfx\" winetricks -q d3dcompiler_47",
            );
            tool(&root.join("app/linux/run.sh"), "true");
            fs::write(root.join(WRAPPER), wrapper_script(larpcity, &release)).unwrap();
            let game = dir.path().join("game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let proton = dir.path().join("proton");
            fs::create_dir_all(proton.join("protonfixes")).unwrap();
            if own_winetricks {
                tool(&proton.join("protonfixes/winetricks"), "true");
            }
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            let log = dir.path().join("calls");
            let record = format!(
                "echo \"$(basename \"$0\") $* in $WINEPREFIX${{WINEDLLOVERRIDES:+ with $WINEDLLOVERRIDES}}\" >>{}",
                log.display()
            );
            tool(&bin.join("umu-run"), &record);
            tool(&bin.join("winetricks"), &record);
            fs::write(root.join("state/proton-path"), proton.display().to_string()).unwrap();

            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let calls = fs::read_to_string(&log).unwrap();
            let expected = if own_winetricks {
                format!(
                    "umu-run winetricks d3dcompiler_47 in {}\n",
                    prefix.display()
                )
            } else {
                format!(
                    "winetricks -q d3dcompiler_47 in {}/pfx with mscoree,mshtml=\n",
                    prefix.display()
                )
            };
            assert_eq!(calls, expected);
            assert!(root.join("state/.setup-done").exists());
        }
    }

    #[test]
    fn only_plain_https_links_reach_the_browser() {
        assert!(is_web_link("https://github.com/larpcity/larp"));
        assert!(is_web_link(
            "https://github.com/larpcity/larp/releases/tag/v1.3.1"
        ));
        for bad in [
            "http://github.com/x",
            "file:///etc/passwd",
            "https://",
            "https://user@evil.example/",
            "https://github.com/a b",
            "https://github.com/\"x",
            "javascript:alert(1)",
            "--help",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }

    #[test]
    fn one_install_runs_at_a_time() {
        let slot = Slot::claim("vodka").unwrap();
        assert!(Slot::claim("minixs").unwrap_err().contains("vodka"));
        assert_eq!(progress().unwrap().id, "vodka");
        drop(slot);
        assert!(progress().is_none());
        drop(Slot::claim("minixs").unwrap());
    }
}
