//! Builds a community runtime from its source instead of downloading the
//! project's release package. The program and its shaders come from the
//! project's own `linux/build.sh`; the few third-party files a package needs
//! come from their publishers, checked against digests written here.

// The build steps that read every field arrive over the next commits.
#![allow(dead_code)]

use crate::cancel::{CANCELLED, CancelToken};
use crate::runtime_install::{self, Entry, Source};
use crate::tools::Tools;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// What to install when the build tools are missing, on Arch Linux.
const ARCH_TOOLS: &str =
    "On Arch Linux: sudo pacman -S rustup clang lld llvm cargo-xwin directx-shader-compiler";

/// A third-party file of a package, from its publisher.
#[derive(Debug)]
pub struct Pin {
    /// Where it goes, relative to the package (`app/`).
    pub path: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// How a runtime's source becomes its package.
#[derive(Debug)]
pub struct Recipe {
    /// The Linux package is built from the `release/linux-<tag>` branch the
    /// release notes name, not from the release tag (LarpCity).
    pub branch: bool,
    /// The built program: from the checkout, to the package.
    pub exe: (&'static str, &'static str),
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

/// LarpCity's Linux package. DLSS 310.9.16 and FidelityFX SDK 2.4.0 are the
/// versions its v1.3.1 package ships, byte for byte.
pub const LARPCITY: Recipe = Recipe {
    branch: true,
    exe: (
        "target/x86_64-pc-windows-msvc/release/larp.exe",
        "bin/larp.exe",
    ),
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
        .build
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
        Source::GitHub => Ok(String::new()),
        Source::Gtahub | Source::LarpCity => {
            let url = format!(
                "{}/api/v1/repos/{}/releases/tags/{tag}",
                entry.source.web(),
                entry.repo
            );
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
fn run(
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
        while let Some(end) = pending.find('\n') {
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
fn tail(log: &Path, count: usize) -> String {
    let text = fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

fn git(tools: &Tools, dir: &Path) -> Result<Command, String> {
    let mut command = tools.command("git", "Building runtimes from source")?;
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

fn git_quiet(tools: &Tools, dir: &Path, args: &[&str]) -> Result<String, String> {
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

/// Runs the project's own tool check, `linux/build.sh --check-deps`.
pub fn check_tools(tools: &Tools, src: &Path) -> Result<(), String> {
    let output = tools
        .command("bash", "Building runtimes from source")?
        .args(["linux/build.sh", "--check-deps"])
        .current_dir(src)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("The tool check could not start: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let said = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr).trim(),
        String::from_utf8_lossy(&output.stdout).trim()
    );
    Err(format!(
        "The build tools are not ready:\n{}\n\n{ARCH_TOOLS}",
        said.trim()
    ))
}

/// Runs the project's `linux/build.sh` in the checkout, with its output in
/// `log` and each crate it compiles reported as progress.
pub fn build(
    tools: &Tools,
    entry: &Entry,
    src: &Path,
    log: &Path,
    cancel: &CancelToken,
) -> Result<(), String> {
    let mut command = tools.command("bash", "Building runtimes from source")?;
    command
        .arg("linux/build.sh")
        .current_dir(src)
        // cargo-xwin downloads Microsoft's SDK only once its license is
        // accepted; the build warning said so before the user started it.
        .env("XWIN_ACCEPT_LICENSE", "1")
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_TERM_PROGRESS_WHEN", "never");
    let mut compiled = 0;
    let status = run(command, log, cancel, |line| {
        let line = line.trim();
        if line.starts_with("Compiling ") {
            compiled += 1;
            runtime_install::report(entry.id, &format!("Building · {line}"), compiled, 0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vodka_builds_its_tag_and_larpcity_the_linux_branch_its_notes_name() {
        let vodka = runtime_install::entry("vodka").unwrap();
        assert_eq!(
            source_ref(vodka, "v0.7.6", "").unwrap(),
            ("refs/tags/v0.7.6".into(), None)
        );
        let larpcity = runtime_install::entry("larpcity").unwrap();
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
                runtime_install::entry("victory-bogdy").unwrap(),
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
        let vodka = runtime_install::entry("vodka").unwrap();
        let log = root.path().join("build/build.log");
        let src = checked_out(
            root.path(),
            "#!/bin/bash\necho \"   Compiling larp-gpu v0.1.0\"\necho broken >&2\nexit 3\n",
        );
        let error = build(&Tools::default(), vodka, &src, &log, &CancelToken::new()).unwrap_err();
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
            build(&Tools::default(), vodka, &src, &log, &token).unwrap_err(),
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
    fn missing_build_tools_are_named_with_the_arch_command() {
        let root = tempfile::tempdir().unwrap();
        let src = checked_out(
            root.path(),
            "#!/bin/bash\nif [[ $1 == --check-deps ]]; then echo 'Missing cargo-xwin.' >&2; exit 1; fi\n",
        );
        let error = check_tools(&Tools::default(), &src).unwrap_err();
        assert!(error.contains("Missing cargo-xwin."), "{error}");
        assert!(
            error.contains("pacman -S rustup clang lld llvm cargo-xwin directx-shader-compiler"),
            "{error}"
        );
        let ok = checked_out(&root.path().join("ok"), "#!/bin/bash\nexit 0\n");
        assert!(check_tools(&Tools::default(), &ok).is_ok());
    }
}
