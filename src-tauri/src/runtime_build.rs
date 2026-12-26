//! Builds a community runtime from its source instead of downloading the
//! project's release package. The program and its shaders come from the
//! project's own `linux/build.sh`; the few third-party files a package needs
//! come from their publishers, checked against digests written here.

use crate::build_tools::{self, Parts, Search, jobs};
use crate::cancel::{CANCELLED, CancelToken};
use crate::runtime_install;
use crate::runtime_list::{Entry, Source};
use crate::tools::Tools;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// A third-party file of a package, from its publisher.
#[derive(Clone, Debug)]
pub struct Pin {
    /// Where it goes, relative to the package (`app/`).
    pub path: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// What the community runtimes are built for.
const TARGET: &str = "x86_64-pc-windows-msvc";

/// How a runtime's source becomes its package.
#[derive(Debug)]
pub struct Recipe {
    /// The Linux package is built from the `release/linux-<tag>` branch the
    /// release notes name, not from the release tag (LarpCity).
    pub branch: bool,
    /// The built program: from the checkout, to the package.
    pub exe: (&'static str, &'static str),
    /// The cargo package it is made from.
    pub package: &'static str,
    /// Single files from the checkout, to the package.
    pub copies: &'static [(&'static str, &'static str)],
    /// Folders from the checkout, to the package.
    pub dirs: &'static [(&'static str, &'static str)],
    pub pins: &'static [Pin],
}

/// VODKA's portable package, as its `linux/package.py` lists it.
pub const VODKA: Recipe = Recipe {
    branch: false,
    exe: (
        "target/x86_64-pc-windows-msvc/release/vodka.exe",
        "vodka.exe",
    ),
    package: "vodka",
    copies: &[
        ("LICENSE", "LICENSE"),
        ("README.md", "README.md"),
        ("CHANGELOG.md", "CHANGELOG.md"),
        (
            "licenses/D3D12MA-LICENSE.txt",
            "licenses/D3D12MA-LICENSE.txt",
        ),
        (
            "licenses/D3D12MA-NOTICES.txt",
            "licenses/D3D12MA-NOTICES.txt",
        ),
        (
            "licenses/VI-Ultrawide-CREDITS.txt",
            "licenses/VI-Ultrawide-CREDITS.txt",
        ),
        ("linux/common.sh", "linux/common.sh"),
        ("linux/run.sh", "linux/run.sh"),
        ("linux/setup.sh", "linux/setup.sh"),
        ("linux/README.md", "linux/README.md"),
    ],
    dirs: &[("target/shader-replace", "shader-replace")],
    pins: &[],
};

macro_rules! dlss {
    ($file:literal) => {
        concat!(
            "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/",
            $file
        )
    };
}

macro_rules! fsr {
    ($file:literal) => {
        concat!(
            "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/",
            $file
        )
    };
}

/// AMD FidelityFX SDK 2.4.0 for VODKA, whose package ships none: the same
/// files LarpCity ships and VODKA's own `scripts/get-runtimes.ps1` pins, in
/// the `fsr/` folder its `linux/run.sh` looks in beside `vodka.exe`.
pub const VODKA_FSR: &[Pin] = &[
    Pin {
        path: "fsr/LICENSE.md",
        url: "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/docs/license.md",
        sha256: "32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb",
        size: 65_770,
    },
    Pin {
        path: "fsr/amd_fidelityfx_upscaler_dx12.dll",
        url: fsr!("amd_fidelityfx_upscaler_dx12.dll"),
        sha256: "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
        size: 57_664_272,
    },
    Pin {
        path: "fsr/amd_fidelityfx_framegeneration_dx12.dll",
        url: fsr!("amd_fidelityfx_framegeneration_dx12.dll"),
        sha256: "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
        size: 29_679_376,
    },
    // Last: VODKA's run.sh turns FSR on once the loader exists.
    Pin {
        path: "fsr/amd_fidelityfx_loader_dx12.dll",
        url: fsr!("amd_fidelityfx_loader_dx12.dll"),
        sha256: "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
        size: 39_184,
    },
];

/// LarpCity's Linux package. DLSS 310.9.16 and FidelityFX SDK 2.4.0 are the
/// versions its v1.3.1 package ships, byte for byte.
pub const LARPCITY: Recipe = Recipe {
    branch: true,
    exe: (
        "target/x86_64-pc-windows-msvc/release/larp.exe",
        "bin/larp.exe",
    ),
    package: "larp",
    copies: &[
        ("LICENSE", "LICENSE"),
        ("README.md", "README.md"),
        ("docs/linux.md", "docs/linux.md"),
    ],
    dirs: &[
        ("target/shader-replace", "bin/shader-replace"),
        ("linux", "linux"),
    ],
    pins: &[
        Pin {
            path: "bin/dlss/nvngx_dlss.dll",
            url: dlss!("nvngx_dlss.dll"),
            sha256: "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
            size: 58_956_912,
        },
        Pin {
            path: "bin/dlss/nvngx_dlssd.dll",
            url: dlss!("nvngx_dlssd.dll"),
            sha256: "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
            size: 48_343_664,
        },
        Pin {
            path: "bin/dlss/nvngx_dlssg.dll",
            url: dlss!("nvngx_dlssg.dll"),
            sha256: "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7",
            size: 7_506_544,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_loader_dx12.dll",
            url: fsr!("amd_fidelityfx_loader_dx12.dll"),
            sha256: "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
            size: 39_184,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_upscaler_dx12.dll",
            url: fsr!("amd_fidelityfx_upscaler_dx12.dll"),
            sha256: "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
            size: 57_664_272,
        },
        Pin {
            path: "bin/fsr/amd_fidelityfx_framegeneration_dx12.dll",
            url: fsr!("amd_fidelityfx_framegeneration_dx12.dll"),
            sha256: "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
            size: 29_679_376,
        },
    ],
};

/// What a first build takes: LarpCity 1.3.1 used 3.2 GB while it unpacked
/// Microsoft's SDK, its own Rust included.
const SPACE: u64 = 4 * 1024 * 1024 * 1024;

/// What a build costs, for the question before it. Measured with 8 jobs on a
/// Ryzen with 16 threads: 2 minutes for LarpCity 1.3.1, downloads included.
pub fn cost(recipe: &Recipe) -> String {
    let jobs = jobs();
    let mut text = format!(
        "It is built on this computer with the project's own script, from the source of its newest release. That takes about {} to {} minutes and 4 GB of disk space, and downloads Microsoft's Windows SDK, whose license you accept with it.",
        (16 / jobs).max(2),
        40 / jobs
    );
    if !recipe.pins.is_empty() {
        text.push_str(" DLSS and FSR come from NVIDIA and AMD.");
    }
    text
}

/// The address `git` clones the project from.
pub fn git_url(entry: &Entry) -> String {
    format!("{}.git", entry.web())
}

/// The full git ref a release is built from, and the commit its notes say
/// it was built at, when they say so.
///
/// VODKA builds its release tag. LarpCity's Linux package comes from the
/// `release/linux-<tag>` branch its release notes name with the commit:
/// "`release/linux-v1.3.1` @ `616b4395f154`".
pub fn source_ref(
    entry: &Entry,
    tag: &str,
    notes: &str,
) -> Result<(String, Option<String>), String> {
    let recipe = entry
        .build()
        .ok_or_else(|| format!("{} cannot be built from source", entry.name))?;
    if !recipe.branch {
        return Ok((format!("refs/tags/{tag}"), None));
    }
    let branch = format!("release/linux-{tag}");
    let missing = || {
        format!(
            "The {} {tag} release notes do not name its Linux source. Nothing was installed.",
            entry.name
        )
    };
    let named = format!("`{branch}` @ `");
    let start = notes.find(&named).ok_or_else(missing)? + named.len();
    let commit = notes[start..].split('`').next().unwrap_or_default();
    if !(7..=40).contains(&commit.len())
        || !commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(missing());
    }
    Ok((format!("refs/heads/{branch}"), Some(commit.to_owned())))
}

/// The notes of a release, which name the source a Gitea-hosted Linux
/// package was built from. GitHub releases need none.
pub fn release_notes(tools: &Tools, entry: &Entry, tag: &str) -> Result<String, String> {
    match entry.source {
        Source::GitHub | Source::Radicle => Ok(String::new()),
        Source::Gitea => {
            let url = format!("{}/releases/tags/{tag}", entry.api());
            let body = runtime_install::fetch_text(tools, entry, &url, "Accept: application/json")?;
            let release: serde_json::Value =
                serde_json::from_slice(&body).map_err(|error| error.to_string())?;
            Ok(release["body"].as_str().unwrap_or_default().to_owned())
        }
    }
}

/// Runs `command` in its own process group with its output in `log`, and
/// hands each complete output line to `on_line`. Cancelling stops the whole
/// group, so compilers the command started stop too.
pub(crate) fn run(
    mut command: Command,
    log: &Path,
    cancel: &CancelToken,
    mut on_line: impl FnMut(&str),
) -> Result<ExitStatus, String> {
    if let Some(parent) = log.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file = File::create(log).map_err(|error| error.to_string())?;
    let output = file.try_clone().map_err(|error| error.to_string())?;
    command
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(file)
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start the build: {error}"))?;
    let mut reader = File::open(log).map_err(|error| error.to_string())?;
    let mut pending = String::new();
    let mut drain = |pending: &mut String| {
        let mut bytes = vec![];
        let _ = reader.read_to_end(&mut bytes);
        pending.push_str(&String::from_utf8_lossy(&bytes));
        // git rewrites its progress line with a carriage return.
        while let Some(end) = pending.find(['\n', '\r']) {
            let line: String = pending.drain(..=end).collect();
            on_line(line.trim_end());
        }
    };
    let group = -(child.id() as i32);
    loop {
        drain(&mut pending);
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            drain(&mut pending);
            // Anything the command left running in its group goes with it.
            unsafe { libc::kill(group, libc::SIGKILL) };
            return Ok(status);
        }
        if cancel.is_cancelled() {
            unsafe { libc::kill(group, libc::SIGTERM) };
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline && child.try_wait().ok().flatten().is_none() {
                std::thread::sleep(Duration::from_millis(100));
            }
            unsafe { libc::kill(group, libc::SIGKILL) };
            let _ = child.wait();
            return Err(CANCELLED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The last `count` lines of a log, for an error message.
pub(crate) fn tail(log: &Path, count: usize) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// Variables that would point git at another repository, or load other
/// libraries into the compilers, such as the ones an AppImage sets.
const SCRUBBED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_CEILING_DIRECTORIES",
    "GIT_NAMESPACE",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "APPDIR",
    "APPIMAGE",
    "APPRUN_RUNTIME",
    "GIO_MODULE_DIR",
    "GDK_PIXBUF_MODULE_FILE",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "PYTHONHOME",
    "PYTHONPATH",
];

/// Keeps the launcher's own environment overrides out of a build command.
pub(crate) fn scrub(command: &mut Command) {
    for key in SCRUBBED {
        command.env_remove(key);
    }
}

pub(crate) fn git(tools: &Tools, dir: &Path) -> Result<Command, String> {
    let mut command = tools.command("git", "Building runtimes from source")?;
    scrub(&mut command);
    command
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "advice.detachedHead=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0");
    Ok(command)
}

pub(crate) fn git_quiet(tools: &Tools, dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = git(tools, dir)?
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("git could not start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Fetches `git_ref` from `url` into the checkout `dir` and returns the
/// commit now checked out. The ignored build output (`target/`) stays, so
/// the next build is incremental; other untracked files are removed.
/// `expect` is a commit prefix the checkout must match.
pub fn checkout(
    tools: &Tools,
    url: &str,
    dir: &Path,
    git_ref: &str,
    expect: Option<&str>,
    cancel: &CancelToken,
) -> Result<String, String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    if dir.join(".git").is_dir() {
        git_quiet(tools, dir, &["remote", "set-url", "origin", url])?;
    } else {
        git_quiet(tools, dir, &["init", "-q"])?;
        git_quiet(tools, dir, &["remote", "add", "origin", url])?;
    }
    let log = dir.with_file_name("git.log");
    let mut fetch = git(tools, dir)?;
    fetch.args([
        "fetch",
        "-q",
        "--depth",
        "1",
        "--no-tags",
        "origin",
        git_ref,
    ]);
    if !run(fetch, &log, cancel, |_| {})?.success() {
        return Err(format!(
            "Could not get {git_ref} from {url}: {} Nothing was installed.",
            tail(&log, 3)
        ));
    }
    git_quiet(
        tools,
        dir,
        &["checkout", "-q", "--force", "--detach", "FETCH_HEAD"],
    )?;
    git_quiet(tools, dir, &["clean", "-q", "-ffd"])?;
    let commit = git_quiet(tools, dir, &["rev-parse", "HEAD"])?;
    if let Some(expect) = expect
        && !commit.starts_with(expect)
    {
        let name = git_ref
            .trim_start_matches("refs/heads/")
            .trim_start_matches("refs/tags/");
        return Err(format!(
            "The {name} branch is now at {}, not {expect} as the release notes say. Nothing was installed.",
            &commit[..12.min(commit.len())]
        ));
    }
    Ok(commit)
}

/// Runs the project's own tool check, which also gets the Rust version its
/// source asks for.
pub fn check_tools(
    search: &Search,
    src: &Path,
    log: &Path,
    cancel: &CancelToken,
) -> Result<(), String> {
    let mut command = search.command("bash")?;
    command
        .args(["linux/build.sh", "--check-deps", "--install-toolchain"])
        .current_dir(src);
    if run(command, log, cancel, |_| {})?.success() {
        return Ok(());
    }
    Err(format!("The build tools are not ready:\n{}", tail(log, 15)))
}

/// Runs the project's `linux/build.sh` in the checkout, with its output in
/// `log` and what it compiles reported as progress.
pub fn build(
    search: &Search,
    entry: &Entry,
    recipe: &Recipe,
    src: &Path,
    log: &Path,
    cancel: &CancelToken,
) -> Result<(), String> {
    let mut count = 0;
    if let Some(channel) = build_tools::channel(src) {
        runtime_install::report(&entry.id, "Downloading libraries", 0, 0);
        let mut cargo = search.command("cargo")?;
        // Named here, rustup does not add what only developers need.
        cargo.current_dir(src).env("RUSTUP_TOOLCHAIN", channel);
        let what = ["-p", recipe.package, "--target", TARGET];
        count = Parts::count(cargo, &what, log, cancel)?;
    }
    runtime_install::report(&entry.id, "Building", 0, count);
    let mut command = search.command("bash")?;
    command
        .arg("linux/build.sh")
        .current_dir(src)
        // cargo-xwin puts Microsoft's SDK there, 900 MB. It goes with the rest
        // of the build files.
        .env("XWIN_CACHE_DIR", src.with_file_name("sdk"))
        // Microsoft's headers refuse a clang older than they were tested with.
        // They work with the one of Ubuntu 24.04. `clang-cl` reads this.
        .env("CL", "/D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH");
    let mut parts = Parts::new(recipe.package, count);
    let status = run(command, log, cancel, |line| {
        if line.contains("Downloading MSVC CRT") {
            // cargo-xwin, before the first build. It takes minutes.
            runtime_install::report(&entry.id, "Getting Microsoft's Windows SDK", 0, 0);
        } else if let Some((phase, done, total)) = parts.phase(line) {
            runtime_install::report(&entry.id, phase, done, total);
        }
    })?;
    if status.success() {
        return Ok(());
    }
    Err(format!(
        "The {} build failed. The last lines of {}:\n{}",
        entry.name,
        log.display(),
        tail(log, 20)
    ))
}

fn pin_matches(path: &Path, pin: &Pin) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == pin.size)
        && runtime_install::sha256_file(path).is_ok_and(|digest| digest == pin.sha256)
}

/// Puts every pinned file of `recipe` in `cache`, verified. A cached file
/// that still matches is kept; anything else is fetched with `fetch` and
/// must match its digest, or it is removed and nothing is installed.
pub fn fetch_pins(
    pins: &[Pin],
    cache: &Path,
    cancel: &CancelToken,
    fetch: impl Fn(&Pin, &Path) -> Result<(), String>,
) -> Result<(), String> {
    for pin in pins {
        cancel.check()?;
        let path = cache.join(pin.path);
        if pin_matches(&path, pin) {
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let _ = fs::remove_file(&path);
        let part = path.with_file_name(format!(
            "{}.part",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let _ = fs::remove_file(&part);
        let fetched = fetch(pin, &part).and_then(|()| {
            if pin_matches(&part, pin) {
                Ok(())
            } else {
                Err(format!(
                    "{} from {} does not match its pinned SHA-256. Nothing was installed.",
                    pin.path, pin.url
                ))
            }
        });
        if let Err(error) = fetched {
            let _ = fs::remove_file(&part);
            return Err(error);
        }
        fs::rename(&part, &path).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Fetches the files a catalogue runtime's package lacks (VODKA's FSR) into
/// `cache`, like `fetch_pins`. They are optional: a failed download leaves
/// the install or update to go on without them and returns why, so the
/// Runtimes page can say so. A cancellation still stops everything.
pub fn fetch_extras(
    pins: &[Pin],
    cache: &Path,
    cancel: &CancelToken,
    fetch: impl Fn(&Pin, &Path) -> Result<(), String>,
) -> Result<Option<String>, String> {
    match fetch_pins(pins, cache, cancel, fetch) {
        Ok(()) => Ok(None),
        Err(error) if cancel.is_cancelled() => Err(error),
        Err(error) => Ok(Some(format!(
            "AMD FSR could not be downloaded, so FSR settings use the game's own upscaler. Update tries again. {error}"
        ))),
    }
}

/// Downloads one pinned file from its publisher to `path`.
/// Puts pinned files from `cache` (see `fetch_pins`) into a package. A file
/// already there that matches its pin stays; any other is replaced, unless
/// `keep_own` says the package is a new download whose own file it is. Each
/// file is copied beside its place and renamed in, so a reader never sees
/// half of it, in the order `pins` lists them.
pub fn place_extras(
    pins: &[Pin],
    package: &Path,
    cache: &Path,
    keep_own: bool,
) -> Result<(), String> {
    for pin in pins {
        let to = package.join(pin.path);
        if pin_matches(&to, pin) || (keep_own && fs::symlink_metadata(&to).is_ok()) {
            continue;
        }
        let from = cache.join(pin.path);
        if !pin_matches(&from, pin) {
            return Err(format!("{} is missing from the download cache", pin.path));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let part = to.with_file_name(format!(
            "{}.part",
            to.file_name().unwrap_or_default().to_string_lossy()
        ));
        let _ = fs::remove_file(&part);
        copy_file(&from, &part).map_err(|error| match error {
            Copy::Failed(error) => error,
            Copy::Missing | Copy::Link(_) => {
                format!("{} is missing from the download cache", pin.path)
            }
        })?;
        if let Err(error) = fs::rename(&part, &to) {
            let _ = fs::remove_file(&part);
            return Err(format!("Could not put {} in place: {error}", pin.path));
        }
    }
    Ok(())
}

/// True when `package` has every pinned file, exactly.
pub fn extras_in_place(pins: &[Pin], package: &Path) -> bool {
    pins.iter()
        .all(|pin| pin_matches(&package.join(pin.path), pin))
}

pub fn download_pin(tools: &Tools, pin: &Pin, path: &Path) -> Result<(), String> {
    let output = runtime_install::curl(tools, "Downloading pinned runtime files")?
        .args(["--retry", "2", "--max-time", "1800", "--max-filesize"])
        .arg(pin.size.to_string())
        .arg("--output")
        .arg(path)
        .arg(pin.url)
        .output()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "Could not download {}: {} Nothing was installed.",
        pin.url,
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

enum Copy {
    Missing,
    Link(std::path::PathBuf),
    Failed(String),
}

/// Copies a regular file, never a link, with the mode a package gets:
/// scripts executable, everything else not.
fn copy_file(from: &Path, to: &Path) -> Result<(), Copy> {
    use std::os::unix::fs::PermissionsExt;
    let meta = match fs::symlink_metadata(from) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(Copy::Missing),
        Err(error) => return Err(Copy::Failed(error.to_string())),
        Ok(meta) => meta,
    };
    if !meta.is_file() {
        return Err(Copy::Link(from.to_path_buf()));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|error| Copy::Failed(error.to_string()))?;
    }
    fs::copy(from, to).map_err(|error| Copy::Failed(error.to_string()))?;
    let mode = if to.extension().is_some_and(|ext| ext == "sh") {
        0o755
    } else {
        0o644
    };
    fs::set_permissions(to, fs::Permissions::from_mode(mode))
        .map_err(|error| Copy::Failed(error.to_string()))
}

/// Copies a folder of regular files and folders. A link anywhere refuses it.
fn copy_tree(from: &Path, to: &Path) -> Result<(), Copy> {
    let meta = match fs::symlink_metadata(from) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(Copy::Missing),
        Err(error) => return Err(Copy::Failed(error.to_string())),
        Ok(meta) => meta,
    };
    if !meta.is_dir() {
        return Err(Copy::Link(from.to_path_buf()));
    }
    fs::create_dir_all(to).map_err(|error| Copy::Failed(error.to_string()))?;
    for item in fs::read_dir(from).map_err(|error| Copy::Failed(error.to_string()))? {
        let item = item.map_err(|error| Copy::Failed(error.to_string()))?;
        let kind = item
            .file_type()
            .map_err(|error| Copy::Failed(error.to_string()))?;
        let target = to.join(item.file_name());
        if kind.is_dir() {
            copy_tree(&item.path(), &target)?;
        } else {
            copy_file(&item.path(), &target)?;
        }
    }
    Ok(())
}

/// Puts the package together from the build output, the checkout and the
/// verified pins, in the layout of the project's release package, and
/// checks it the way a downloaded package is checked.
pub fn assemble(
    data: &Path,
    entry: &Entry,
    recipe: &Recipe,
    src: &Path,
    pins: &Path,
) -> Result<runtime_install::Staged, String> {
    runtime_install::report(&entry.id, "Assembling", 0, 0);
    let dir = runtime_install::staging(data, &entry.id)?;
    let app = dir.path().join("app");
    fs::create_dir(&app).map_err(|error| error.to_string())?;
    let explain = |from: &str, error: Copy| match error {
        Copy::Missing => format!(
            "The {} build did not produce {from}. Nothing was installed.",
            entry.name
        ),
        Copy::Link(path) => format!("{} is a link. Nothing was installed.", path.display()),
        Copy::Failed(error) => format!("Could not copy {from}: {error}. Nothing was installed."),
    };
    for (from, to) in std::iter::once(&recipe.exe).chain(recipe.copies) {
        copy_file(&src.join(from), &app.join(to)).map_err(|error| explain(from, error))?;
    }
    for (from, to) in recipe.dirs {
        copy_tree(&src.join(from), &app.join(to)).map_err(|error| explain(from, error))?;
    }
    for pin in recipe.pins {
        copy_file(&pins.join(pin.path), &app.join(pin.path))
            .map_err(|error| explain(pin.path, error))?;
    }
    let staged = runtime_install::staged(dir, "app".into());
    runtime_install::check_layout(entry, &staged)?;
    Ok(staged)
}

/// Builds `release` of `entry` from its source and stages the package.
/// Returns the release with the source it was built from, and no package
/// when that commit is the one already installed.
pub fn build_and_stage(
    tools: &Tools,
    search: &Search,
    data: &Path,
    entry: &Entry,
    release: runtime_install::Release,
    installed: Option<&runtime_install::Installed>,
    cancel: &CancelToken,
) -> Result<(runtime_install::Release, Option<runtime_install::Staged>), String> {
    runtime_install::report(&entry.id, "Getting the source", 0, 0);
    let recipe = entry
        .build()
        .ok_or_else(|| format!("{} cannot be built from source", entry.name))?;
    let notes = if recipe.branch {
        release_notes(tools, entry, &release.tag)?
    } else {
        String::new()
    };
    build_and_stage_from(
        tools,
        search,
        &git_url(entry),
        &notes,
        data,
        entry,
        release,
        installed,
        cancel,
        |pin, path| download_pin(tools, pin, path),
    )
}

/// [`build_and_stage`] from the repository at `url`, with the release
/// notes already read and pins fetched with `fetch`.
#[allow(clippy::too_many_arguments)]
fn build_and_stage_from(
    tools: &Tools,
    search: &Search,
    url: &str,
    notes: &str,
    data: &Path,
    entry: &Entry,
    mut release: runtime_install::Release,
    installed: Option<&runtime_install::Installed>,
    cancel: &CancelToken,
    fetch: impl Fn(&Pin, &Path) -> Result<(), String>,
) -> Result<(runtime_install::Release, Option<runtime_install::Staged>), String> {
    let recipe = entry
        .build()
        .ok_or_else(|| format!("{} cannot be built from source", entry.name))?;
    let (git_ref, expect) = source_ref(entry, &release.tag, notes)?;
    let root = runtime_install::root(data, &entry.id);
    crate::storage::private_dir(&root).map_err(|error| error.to_string())?;
    let build_dir = runtime_install::build_folder(data, &entry.id);
    let src = build_dir.join("src");
    let commit = checkout(tools, url, &src, &git_ref, expect.as_deref(), cancel)?;
    release.built = Some(runtime_install::Built {
        git_ref: git_ref
            .trim_start_matches("refs/tags/")
            .trim_start_matches("refs/heads/")
            .to_owned(),
        commit,
    });
    if runtime_install::current(installed, &release)
        && root.join(runtime_install::DESCRIPTOR).is_file()
    {
        return Ok((release, None));
    }
    // An earlier build left most of it.
    if !src.join("target").is_dir() {
        crate::staging::ensure_free_space(&build_dir, SPACE)?;
    }
    let log = build_dir.join("build.log");
    runtime_install::report(&entry.id, "Checking build tools", 0, 0);
    check_tools(search, &src, &log, cancel)?;
    clear_outputs(recipe, &src)?;
    build(search, entry, recipe, &src, &log, cancel)?;
    if !recipe.pins.is_empty() {
        runtime_install::report(&entry.id, "Fetching DLSS and FSR", 0, 0);
    }
    let pins = build_dir.join("pins");
    fetch_pins(recipe.pins, &pins, cancel, fetch)?;
    cancel.check()?;
    let staged = assemble(data, entry, recipe, &src, &pins)?;
    Ok((release, Some(staged)))
}

/// Removes what an earlier build left as the outputs a package takes, so
/// git's ignored `target/` cannot hand an old program or a shader the new
/// release no longer makes to this install. Cargo relinks a missing
/// program and the build scripts rerun for a missing output folder.
fn clear_outputs(recipe: &Recipe, src: &Path) -> Result<(), String> {
    let outputs = std::iter::once(recipe.exe.0).chain(recipe.dirs.iter().map(|(from, _)| *from));
    // Folders the package copies from the source itself, such as `linux/`,
    // are tracked files and stay.
    for output in outputs.filter(|output| output.starts_with("target/")) {
        let path = src.join(output);
        let result = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path),
            Ok(_) => fs::remove_file(&path),
            Err(_) => continue,
        };
        result.map_err(|error| format!("Could not clear {}: {error}", path.display()))?;
    }
    Ok(())
}

/// Deletes an install's checkout, build output and pin cache, and returns
/// the bytes freed. The installed runtime keeps working; the next update
/// builds from scratch.
pub fn remove_build_files(data: &Path, id: &str) -> Result<u64, String> {
    remove_folder(&runtime_install::build_folder(data, id))
}

/// Deletes a folder without following links, and returns the bytes freed. A
/// missing one is not an error.
pub(crate) fn remove_folder(dir: &Path) -> Result<u64, String> {
    let mut bytes = 0u64;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(items) = fs::read_dir(&next) else {
            continue;
        };
        for item in items.flatten() {
            let Ok(meta) = fs::symlink_metadata(item.path()) else {
                continue;
            };
            if meta.is_dir() {
                pending.push(item.path());
            } else {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    match fs::symlink_metadata(dir) {
        Err(_) => Ok(0),
        Ok(meta) if !meta.is_dir() => Err(format!("{} is not a folder", dir.display())),
        Ok(_) => crate::staging::remove_tree(dir)
            .map(|()| bytes)
            .map_err(|error| format!("Could not delete {}: {error}", dir.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_list;

    #[test]
    fn vodka_builds_its_tag_and_larpcity_the_linux_branch_its_notes_name() {
        let vodka = crate::runtime_list::entry("vodka").unwrap();
        assert_eq!(
            source_ref(vodka, "v0.7.6", "").unwrap(),
            ("refs/tags/v0.7.6".into(), None)
        );
        let larpcity = crate::runtime_list::entry("larpcity").unwrap();
        let notes = "Built from `release/v1.3.1` @ `01a5913403c7`, `release/amd-v1.3.1` @ `87f901788e88` and `release/linux-v1.3.1` @ `616b4395f154` (each = its `rc.4`).";
        assert_eq!(
            source_ref(larpcity, "v1.3.1", notes).unwrap(),
            (
                "refs/heads/release/linux-v1.3.1".into(),
                Some("616b4395f154".into())
            )
        );
        let error = source_ref(
            larpcity,
            "v1.3.1",
            "Built from `release/v1.3.1` @ `01a5913403c7`.",
        )
        .unwrap_err();
        assert!(
            error.contains("do not name its Linux source")
                && error.contains("Nothing was installed"),
            "{error}"
        );
        assert!(source_ref(larpcity, "v1.3.1", "`release/linux-v1.3.1` @ `zz`").is_err());
        assert!(
            source_ref(
                crate::runtime_list::entry("victory-bogdy").unwrap(),
                "v2.4.0",
                ""
            )
            .is_err()
        );
        assert_eq!(
            git_url(larpcity),
            "https://git.larpcity.xyz/larpcity/larp.git"
        );
    }

    fn search() -> Search {
        let none = Path::new("/nonexistent");
        Search::of(none, &Tools::default(), none)
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
    }

    /// A project repository with `linux/build.sh` running `script`, tagged
    /// `v1`, and a second commit tagged `v2`.
    fn upstream(root: &std::path::Path, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let repo = root.join("upstream");
        std::fs::create_dir_all(repo.join("linux")).unwrap();
        git(&repo, &["init", "-q"]);
        std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(repo.join("linux/build.sh"), script).unwrap();
        std::fs::set_permissions(
            repo.join("linux/build.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "one"]);
        git(&repo, &["tag", "v1"]);
        std::fs::write(repo.join("README.md"), "two").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "two"]);
        git(&repo, &["tag", "v2"]);
        repo
    }

    fn checked_out(root: &std::path::Path, script: &str) -> std::path::PathBuf {
        let repo = upstream(root, script);
        let src = root.join("build/src");
        checkout(
            &Tools::default(),
            repo.to_str().unwrap(),
            &src,
            "refs/tags/v2",
            None,
            &CancelToken::new(),
        )
        .unwrap();
        src
    }

    #[test]
    fn a_checkout_follows_the_ref_and_keeps_the_build_output() {
        let root = tempfile::tempdir().unwrap();
        let repo = upstream(root.path(), "#!/bin/bash\n");
        let url = repo.to_str().unwrap();
        let src = root.path().join("build/src");
        let token = CancelToken::new();
        let tools = Tools::default();
        let one = checkout(&tools, url, &src, "refs/tags/v1", None, &token).unwrap();
        assert_eq!(one.len(), 40);
        std::fs::create_dir_all(src.join("target")).unwrap();
        std::fs::write(src.join("target/keep"), b"x").unwrap();
        std::fs::write(src.join("stray.txt"), b"x").unwrap();
        let two = checkout(&tools, url, &src, "refs/tags/v2", None, &token).unwrap();
        assert_ne!(one, two);
        assert!(src.join("README.md").is_file());
        assert!(src.join("target/keep").exists(), "ignored target/ survives");
        assert!(
            !src.join("stray.txt").exists(),
            "untracked files are cleaned"
        );
        assert_eq!(
            checkout(&tools, url, &src, "refs/tags/v2", Some(&two[..12]), &token).unwrap(),
            two
        );
        let error =
            checkout(&tools, url, &src, "refs/tags/v2", Some("0000000"), &token).unwrap_err();
        assert!(
            error.contains("not 0000000") && error.contains("Nothing was installed"),
            "{error}"
        );
    }

    #[test]
    fn a_failing_or_cancelled_build_reports_and_stops_its_children() {
        let root = tempfile::tempdir().unwrap();
        let vodka = crate::runtime_list::entry("vodka").unwrap();
        let log = root.path().join("build/build.log");
        let src = checked_out(
            root.path(),
            "#!/bin/bash\necho \"   Compiling larp-gpu v0.1.0\"\necho broken >&2\nexit 3\n",
        );
        let error = build(&search(), vodka, &VODKA, &src, &log, &CancelToken::new()).unwrap_err();
        assert!(error.contains("The VODKA build failed"), "{error}");
        assert!(
            error.contains("Compiling larp-gpu") && error.contains("broken"),
            "{error}"
        );

        let root = tempfile::tempdir().unwrap();
        let src = checked_out(
            root.path(),
            "#!/bin/bash\nsleep 300 &\necho $! > child.pid\nwait\n",
        );
        let token = CancelToken::new();
        let canceller = token.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            canceller.cancel();
        });
        let log = root.path().join("build/build.log");
        assert_eq!(
            build(&search(), vodka, &VODKA, &src, &log, &token).unwrap_err(),
            crate::cancel::CANCELLED
        );
        let child: i32 = std::fs::read_to_string(src.join("child.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_ne!(
            unsafe { libc::kill(child, 0) },
            0,
            "the build's own children are gone"
        );
    }

    #[test]
    fn the_projects_own_check_gets_its_rust_version_and_says_what_is_missing() {
        let root = tempfile::tempdir().unwrap();
        let src = checked_out(
            root.path(),
            "#!/bin/bash\necho \"asked: $*\"\n[[ -e ready ]] || { echo 'Missing cargo-xwin.' >&2; exit 1; }\n",
        );
        let log = root.path().join("build/build.log");
        let check = || check_tools(&search(), &src, &log, &CancelToken::new());
        let error = check().unwrap_err();
        assert!(error.contains("Missing cargo-xwin."), "{error}");
        assert!(
            error.contains("asked: --check-deps --install-toolchain"),
            "{error}"
        );
        fs::write(src.join("ready"), "").unwrap();
        check().unwrap();
    }

    /// A LarpCity checkout after a build, and a pin cache holding the six
    /// pinned files (their bytes do not matter to assembly).
    fn larpcity_build(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let src = root.join("build/src");
        for (path, bytes) in [
            ("target/x86_64-pc-windows-msvc/release/larp.exe", "MZ built"),
            ("target/shader-replace/a.compute.dxil", "dxil"),
            ("linux/run.sh", "#!/bin/bash\n"),
            ("linux/setup.sh", "#!/bin/bash\n"),
            ("linux/tests/x.sh", "#!/bin/bash\n"),
            ("LICENSE", "license"),
            ("README.md", "readme"),
            ("docs/linux.md", "linux"),
        ] {
            fs::create_dir_all(src.join(path).parent().unwrap()).unwrap();
            fs::write(src.join(path), bytes).unwrap();
        }
        let pins = root.join("build/pins");
        for pin in LARPCITY.pins {
            fs::create_dir_all(pins.join(pin.path).parent().unwrap()).unwrap();
            fs::write(pins.join(pin.path), b"pin").unwrap();
        }
        (src, pins)
    }

    fn built_release() -> runtime_install::Release {
        runtime_install::Release {
            tag: "v1.3.1".into(),
            asset: "source".into(),
            size: 0,
            sha256: String::new(),
            updated: String::new(),
            parts: vec![],
            built: Some(runtime_install::Built {
                git_ref: "release/linux-v1.3.1".into(),
                commit: "616b4395f154fcd0c8fc456225a0d1020d921add".into(),
            }),
            source_warning: None,
            extras_warning: None,
        }
    }

    #[test]
    fn a_build_output_is_assembled_in_the_package_layout() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let larpcity = crate::runtime_list::entry("larpcity").unwrap();
        let (src, pins) = larpcity_build(root.path());
        let staged = assemble(&data, larpcity, &LARPCITY, &src, &pins).unwrap();
        let release = built_release();
        let installed = runtime_install::place(&data, larpcity, &release, staged).unwrap();
        for path in [
            "app/bin/larp.exe",
            "app/bin/shader-replace/a.compute.dxil",
            "app/linux/run.sh",
            "app/linux/tests/x.sh",
            "app/docs/linux.md",
            "app/LICENSE",
            "app/bin/dlss/nvngx_dlss.dll",
            "app/bin/fsr/amd_fidelityfx_loader_dx12.dll",
        ] {
            assert!(installed.join(path).is_file(), "{path}");
        }
        assert_eq!(
            fs::read(installed.join("app/bin/larp.exe")).unwrap(),
            b"MZ built"
        );
        let mode = |path: &str| {
            fs::metadata(installed.join(path))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
        };
        assert_eq!(mode("app/linux/run.sh"), 0o755);
        assert_eq!(mode("app/bin/larp.exe"), 0o644);
        let record: runtime_install::Installed =
            crate::storage::json(&installed.join("vi-install.json")).unwrap();
        assert_eq!(record.built, release.built);
    }

    #[test]
    fn a_missing_output_a_link_or_a_wrong_pin_installs_nothing() {
        let larpcity = crate::runtime_list::entry("larpcity").unwrap();
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let (src, pins) = larpcity_build(root.path());
        fs::remove_file(src.join("target/x86_64-pc-windows-msvc/release/larp.exe")).unwrap();
        let error = assemble(&data, larpcity, &LARPCITY, &src, &pins)
            .err()
            .unwrap();
        assert!(
            error.contains("did not produce target/x86_64-pc-windows-msvc/release/larp.exe"),
            "{error}"
        );
        assert!(error.contains("Nothing was installed"), "{error}");

        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let (src, pins) = larpcity_build(root.path());
        fs::remove_file(src.join("linux/run.sh")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("linux/run.sh")).unwrap();
        let error = assemble(&data, larpcity, &LARPCITY, &src, &pins)
            .err()
            .unwrap();
        assert!(error.contains("is a link"), "{error}");
        assert!(!runtime_install::root(&data, "larpcity").exists());

        // A download that does not match its pin is removed, not kept.
        let cache = root.path().join("pins");
        let error = fetch_pins(LARPCITY.pins, &cache, &CancelToken::new(), |_, path| {
            fs::write(path, b"tampered").map_err(|error| error.to_string())
        })
        .unwrap_err();
        assert!(
            error.contains("does not match its pinned SHA-256"),
            "{error}"
        );
        let left: Vec<_> = walk(&cache);
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn only_build_output_is_cleared_before_a_build() {
        let root = tempfile::tempdir().unwrap();
        let src = root.path();
        for path in [
            "linux/build.sh",
            "target/shader-replace/old.dxil",
            "target/x86_64-pc-windows-msvc/release/larp.exe",
            "target/x86_64-pc-windows-msvc/release/deps/kept",
        ] {
            fs::create_dir_all(src.join(path).parent().unwrap()).unwrap();
            fs::write(src.join(path), "x").unwrap();
        }
        clear_outputs(&LARPCITY, src).unwrap();
        assert!(src.join("linux/build.sh").is_file());
        assert!(
            src.join("target/x86_64-pc-windows-msvc/release/deps/kept")
                .is_file()
        );
        assert!(!src.join("target/shader-replace").exists());
        assert!(
            !src.join("target/x86_64-pc-windows-msvc/release/larp.exe")
                .exists()
        );
    }

    #[test]
    fn build_commands_do_not_inherit_git_or_loader_overrides() {
        let mut command = Command::new("true");
        scrub(&mut command);
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        for key in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "APPDIR",
        ] {
            assert!(removed.iter().any(|k| k == key), "{key} in {removed:?}");
        }
    }

    /// Extra pinned files are fetched once into a cache and put into a
    /// package whole: a file that does not match its pin is replaced, unless
    /// it is a new package's own, and nothing half-copied is left behind.
    #[test]
    fn a_failed_extra_download_is_a_warning_but_a_cancellation_stops() {
        let root = tempfile::tempdir().unwrap();
        let pins = [Pin {
            path: "fsr/a.dll",
            url: "https://example.invalid/a.dll",
            sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            size: 1,
        }];
        let offline = |_: &Pin, _: &Path| Err("example.invalid could not be reached.".to_owned());
        let warning = fetch_extras(&pins, root.path(), &CancelToken::new(), offline)
            .unwrap()
            .unwrap();
        assert!(
            warning.starts_with("AMD FSR could not be downloaded"),
            "{warning}"
        );
        assert!(
            warning.ends_with("example.invalid could not be reached."),
            "{warning}"
        );
        assert!(!root.path().join("fsr/a.dll").exists());

        let cancel = CancelToken::new();
        cancel.cancel();
        assert_eq!(
            fetch_extras(&pins, root.path(), &cancel, offline).unwrap_err(),
            crate::cancel::CANCELLED
        );
    }

    #[test]
    fn extras_are_placed_whole_from_the_cache() {
        let root = tempfile::tempdir().unwrap();
        let package = root.path().join("app");
        let cache = root.path().join("pins");
        fs::create_dir_all(package.join("fsr")).unwrap();
        let pins = [Pin {
            path: "fsr/x.dll",
            url: "https://example.invalid/x.dll",
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            size: 5,
        }];
        let fetched = std::cell::Cell::new(0);
        let fetch = |_: &Pin, path: &Path| {
            fetched.set(fetched.get() + 1);
            fs::write(path, b"hello").map_err(|error| error.to_string())
        };
        fetch_pins(&pins, &cache, &CancelToken::new(), fetch).unwrap();
        fetch_pins(&pins, &cache, &CancelToken::new(), fetch).unwrap();
        assert_eq!(fetched.get(), 1);
        // A copy cut short by a crash is replaced.
        fs::write(package.join("fsr/x.dll"), b"hel").unwrap();
        place_extras(&pins, &package, &cache, false).unwrap();
        assert_eq!(fs::read(package.join("fsr/x.dll")).unwrap(), b"hello");
        // A new package's own file of that name is left as it is.
        fs::write(package.join("fsr/x.dll"), b"theirs").unwrap();
        place_extras(&pins, &package, &cache, true).unwrap();
        assert_eq!(fs::read(package.join("fsr/x.dll")).unwrap(), b"theirs");
        let names: Vec<_> = fs::read_dir(package.join("fsr"))
            .unwrap()
            .map(|item| item.unwrap().file_name())
            .collect();
        assert_eq!(names, ["x.dll"]);
    }

    #[test]
    fn a_cached_pin_that_matches_is_not_fetched_again() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("pins");
        let recipe = Recipe {
            pins: &[Pin {
                path: "bin/x.dll",
                url: "https://example.invalid/x.dll",
                sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
                size: 5,
            }],
            ..VODKA
        };
        let fetched = std::cell::Cell::new(0);
        let fetch = |_: &Pin, path: &Path| {
            fetched.set(fetched.get() + 1);
            fs::write(path, b"hello").map_err(|error| error.to_string())
        };
        fetch_pins(recipe.pins, &cache, &CancelToken::new(), fetch).unwrap();
        fetch_pins(recipe.pins, &cache, &CancelToken::new(), fetch).unwrap();
        assert_eq!(fetched.get(), 1);
        assert_eq!(fs::read(cache.join("bin/x.dll")).unwrap(), b"hello");
    }

    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut found = vec![];
        let mut pending = vec![dir.to_path_buf()];
        while let Some(next) = pending.pop() {
            for entry in fs::read_dir(next).into_iter().flatten().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    pending.push(entry.path());
                } else {
                    found.push(entry.path());
                }
            }
        }
        found
    }

    /// A VODKA repository whose build.sh produces the program and a shader.
    fn vodka_upstream(root: &Path) -> std::path::PathBuf {
        let script = "#!/bin/bash\nset -e\nif [[ ${1:-} == --check-deps ]]; then exit 0; fi\necho \"   Compiling vodka v0.7.6\"\nmkdir -p target/x86_64-pc-windows-msvc/release target/shader-replace\necho MZ > target/x86_64-pc-windows-msvc/release/vodka.exe\necho dxil > target/shader-replace/a.compute.dxil\necho built >> ../builds\n";
        let repo = upstream(root, script);
        for (path, text) in VODKA.copies.iter().map(|(from, _)| (*from, "x")) {
            if path != "linux/build.sh" {
                fs::create_dir_all(repo.join(path).parent().unwrap()).unwrap();
                fs::write(repo.join(path), text).unwrap();
            }
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "files"]);
        git(&repo, &["tag", "-f", "v2"]);
        repo
    }

    #[test]
    fn a_release_is_built_staged_and_not_rebuilt_for_the_same_commit() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let vodka = crate::runtime_list::entry("vodka").unwrap();
        let repo = vodka_upstream(root.path());
        let mut release = built_release();
        release.tag = "v2".into();
        release.built = None;
        let token = CancelToken::new();
        let tools = Tools::default();
        let (built, staged) = build_and_stage_from(
            &tools,
            &search(),
            repo.to_str().unwrap(),
            "",
            &data,
            vodka,
            release.clone(),
            None,
            &token,
            |_, _| unreachable!("VODKA pins nothing"),
        )
        .unwrap();
        let built_as = built.built.clone().unwrap();
        assert_eq!(built_as.git_ref, "v2");
        assert_eq!(built_as.commit.len(), 40);
        let staged = staged.expect("a first build stages a package");
        let installed = runtime_install::place(&data, vodka, &built, staged).unwrap();
        assert_eq!(fs::read(installed.join("app/vodka.exe")).unwrap(), b"MZ\n");
        assert!(
            installed
                .join("app/shader-replace/a.compute.dxil")
                .is_file()
        );
        assert!(installed.join("build/build.log").is_file());

        // The same commit again builds nothing.
        let record = runtime_install::installed(&data, "vodka");
        let (_, again) = build_and_stage_from(
            &tools,
            &search(),
            repo.to_str().unwrap(),
            "",
            &data,
            vodka,
            release,
            record.as_ref(),
            &token,
            |_, _| unreachable!(),
        )
        .unwrap();
        assert!(again.is_none());
        let builds = fs::read_to_string(installed.join("build/builds")).unwrap();
        assert_eq!(builds.lines().count(), 1, "built once");

        // A later release builds from a clean output: a shader it no longer
        // makes is not shipped, and a build that makes no program fails
        // instead of installing the previous one.
        let update = |script: &str, tag: &str| {
            fs::write(repo.join("linux/build.sh"), script).unwrap();
            git(&repo, &["commit", "-qam", tag]);
            git(&repo, &["tag", "-f", tag]);
            let mut next = built_release();
            next.tag = tag.into();
            next.built = None;
            let record = runtime_install::installed(&data, "vodka");
            build_and_stage_from(
                &tools,
                &search(),
                repo.to_str().unwrap(),
                "",
                &data,
                vodka,
                next,
                record.as_ref(),
                &token,
                |_, _| unreachable!(),
            )
        };
        let (built3, staged) = update(
            "#!/bin/bash\nset -e\nif [[ ${1:-} == --check-deps ]]; then exit 0; fi\nmkdir -p target/x86_64-pc-windows-msvc/release target/shader-replace\necho MZ3 > target/x86_64-pc-windows-msvc/release/vodka.exe\necho dxil > target/shader-replace/b.compute.dxil\n",
            "v3",
        )
        .unwrap();
        runtime_install::place(&data, vodka, &built3, staged.unwrap()).unwrap();
        let app = installed.join("app");
        assert_eq!(fs::read(app.join("vodka.exe")).unwrap(), b"MZ3\n");
        assert!(app.join("shader-replace/b.compute.dxil").is_file());
        assert!(!app.join("shader-replace/a.compute.dxil").exists());
        let error = update("#!/bin/bash\nexit 0\n", "v4").err().unwrap();
        assert!(error.contains("did not produce"), "{error}");

        assert!(remove_build_files(&data, "vodka").unwrap() > 0);
        assert!(!installed.join("build").exists());
        assert!(installed.join("app/vodka.exe").is_file());
        assert_eq!(remove_build_files(&data, "vodka").unwrap(), 0);
    }

    /// The real thing with the launcher's own tools, in the data folder
    /// `VI_TEST_BUILD_HOME`, which should be an empty disposable one. Takes
    /// minutes and 4 GB, and runs LarpCity's build scripts: use a sandbox.
    #[test]
    #[ignore = "downloads and builds LarpCity; set VI_TEST_BUILD_HOME"]
    fn live_larpcity_is_built_and_installed() {
        use crate::needs::{self, Computer, Step};
        let data = std::path::PathBuf::from(std::env::var("VI_TEST_BUILD_HOME").unwrap());
        let computer = Computer {
            tools: Tools::default().with_own(needs::programs(&data)),
            home: std::env::var("HOME").unwrap().into(),
            cargo: crate::build_tools::cargo_home(Path::new(&std::env::var("HOME").unwrap())),
            data: data.clone(),
            system: crate::packages::System::current(),
            nvidia: false,
            chosen: None,
            shared: needs::SHARED_PROTONS.into(),
        };
        let entry = runtime_list::built_in().entry("larpcity").unwrap().clone();
        println!("{:#?}", computer.missing(entry.kind, Step::Build));
        let _slot = runtime_install::Slot::claim(&entry.id).unwrap();
        let cancel = CancelToken::new();
        let begun = Instant::now();
        let build = || {
            computer.get(entry.kind, Step::Build, &entry.id, None, &cancel)?;
            let installed = runtime_install::installed(&data, &entry.id);
            let wanted = runtime_install::Wanted::Newest { have: None };
            let release = crate::runtime_source::release(&computer.tools, &data, &entry, wanted)?;
            let search = computer.search();
            let had = installed.as_ref();
            build_and_stage(
                &computer.tools,
                &search,
                &data,
                &entry,
                release,
                had,
                &cancel,
            )
        };
        let (release, staged) = std::thread::scope(|scope| {
            let build = scope.spawn(build);
            let mut said = None;
            while !build.is_finished() {
                let now = runtime_install::progress();
                if now != said {
                    println!("{:>4} s {now:?}", begun.elapsed().as_secs());
                    said = now;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            build.join().unwrap().unwrap()
        });
        runtime_install::place(&data, &entry, &release, staged.unwrap()).unwrap();
        println!("{:?} after {:?}", release.built, begun.elapsed());
        assert!(build().unwrap().1.is_none(), "nothing new to build");
    }
}
