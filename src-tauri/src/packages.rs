//! Installs what only the distribution can provide.
//!
//! The command comes from the tables here and from nowhere else: which program
//! is missing decides which package it names. It is shown word for word before
//! it runs, and the system's own password prompt (`pkexec`) stands between the
//! launcher and administrator rights. Where that is not possible, the same
//! command is shown for a terminal.
//!
//! The package names were checked in containers of Arch, Debian 13, Ubuntu
//! 24.04, Fedora 45 and openSUSE Tumbleweed on 25 December 2026.

use crate::tools::Tools;
use std::path::Path;
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
}

/// Not a program but the AppArmor profile that lets `bwrap` make containers,
/// where the system lets no other program do it.
pub const PROFILE: &str = "bwrap-userns-restrict";
const PROFILES: &str = "/etc/apparmor.d";
const RESTRICTION: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

/// A program and the package that brings it, for each [`Family`] in turn.
const PACKAGES: [(&str, [&str; 4]); 11] = [
    ("bwrap", ["bubblewrap"; 4]),
    (PROFILE, ["apparmor-profiles"; 4]),
    ("cabextract", ["cabextract"; 4]),
    ("c++", ["gcc", "g++", "gcc-c++", "gcc-c++"]),
    ("cc", ["gcc"; 4]),
    ("clang", ["clang"; 4]),
    ("git", ["git"; 4]),
    (
        "glslangValidator",
        ["glslang", "glslang-tools", "glslang", "glslang-devel"],
    ),
    ("lld-link", ["lld"; 4]),
    ("llvm-lib", ["llvm"; 4]),
    ("python3", ["python", "python3", "python3", "python3"]),
];

/// What this computer can do about missing packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    family: Option<Family>,
    /// The system itself is an image that takes no packages.
    fixed: bool,
    /// Only programs with an AppArmor profile may make containers, as in
    /// Ubuntu since 23.10. Other families have no such switch.
    pub confined: bool,
    /// `bwrap` has such a profile. Ubuntu turns it on by itself since 25.04;
    /// before, it lies unused in a package.
    pub profile: bool,
}

impl System {
    pub fn current() -> Self {
        let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let restriction = std::fs::read_to_string(RESTRICTION).unwrap_or_default();
        let profile = std::fs::read_dir(PROFILES)
            .into_iter()
            .flatten()
            .flatten()
            .any(|file| file.file_name().to_string_lossy().starts_with("bwrap"));
        let system = Self::of(&text, Path::new("/run/ostree-booted").exists());
        Self {
            confined: system.family == Some(Family::Debian) && restriction.trim() == "1",
            profile,
            ..system
        }
    }

    pub(crate) fn of(os_release: &str, image: bool) -> Self {
        let field = |name: &str| {
            os_release
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
                .unwrap_or_default()
                .replace(['"', '\''], "")
        };
        let own = field("ID");
        let like = format!("{own} {}", field("ID_LIKE"));
        let family = like.split_whitespace().find_map(|id| match id {
            "arch" => Some(Family::Arch),
            "debian" | "ubuntu" => Some(Family::Debian),
            "fedora" => Some(Family::Fedora),
            "suse" | "opensuse" => Some(Family::Suse),
            _ => None,
        });
        Self {
            family,
            fixed: image || own == "steamos",
            confined: false,
            profile: false,
        }
    }

    /// The packages that bring `programs`. On a distribution the launcher does
    /// not know, a program stands for itself.
    pub fn packages(self, programs: &[&'static str]) -> Vec<&'static str> {
        let mut packages = vec![];
        for program in programs {
            let row = PACKAGES.iter().find(|(name, _)| name == program);
            let package = match (row, self.family) {
                (Some((_, names)), Some(family)) => names[family as usize],
                _ => program,
            };
            if !packages.contains(&package) {
                packages.push(package);
            }
        }
        packages
    }

    /// The commands that install `programs` as administrator.
    fn steps(self, programs: &[&'static str]) -> Option<Vec<String>> {
        if self.fixed || programs.is_empty() {
            return None;
        }
        let packages = self.packages(programs).join(" ");
        Some(match self.family? {
            Family::Arch => vec![format!("pacman -S --needed --noconfirm {packages}")],
            // A new installation has no package list yet.
            Family::Debian => {
                let mut steps = vec![
                    "apt-get update".into(),
                    format!("apt-get install -y {packages}"),
                ];
                if programs.contains(&PROFILE) {
                    let profile = format!("/usr/share/apparmor/extra-profiles/{PROFILE}");
                    // Loaded first, so that nothing is linked that does not load.
                    steps.push(format!("apparmor_parser -r {profile}"));
                    steps.push(format!("ln -sf {profile} {PROFILES}/"));
                }
                steps
            }
            Family::Fedora => vec![format!("dnf install -y {packages}")],
            Family::Suse => vec![format!("zypper --non-interactive install {packages}")],
        })
    }

    /// The command [`install`](Self::install) runs, to show before.
    pub fn command(self, programs: &[&'static str]) -> Option<String> {
        self.steps(programs).map(|steps| steps.join(" && "))
    }

    /// What the user can do without the launcher.
    pub fn by_hand(self, programs: &[&'static str]) -> String {
        if self.fixed {
            return "This system does not take additional packages.".into();
        }
        match self.steps(programs) {
            Some(steps) => {
                let steps: Vec<String> = steps.iter().map(|step| format!("sudo {step}")).collect();
                format!("Run this in a terminal: {}", steps.join(" && "))
            }
            None => format!(
                "Install {} with your distribution's package manager.",
                self.packages(programs).join(" and ")
            ),
        }
    }

    /// Installs `programs` behind the system's password prompt. `seen` is the
    /// command the user was shown; no other one runs.
    pub fn install(
        self,
        tools: &Tools,
        programs: &[&'static str],
        seen: &str,
    ) -> Result<(), String> {
        let command = self
            .command(programs)
            .ok_or_else(|| self.by_hand(programs))?;
        if seen != command {
            return Err("What is missing on this computer changed. Look at it again.".into());
        }
        as_root(
            tools,
            &format!("export DEBIAN_FRONTEND=noninteractive; {command}"),
            &[],
            "The packages could not be installed. An outdated system is the usual reason: update it and try again.",
            &self.by_hand(programs),
        )
    }
}

/// Copies the package where only root can change it, checks it there and
/// installs that copy. The new package may take the place of one with another
/// name, which pacman asks about (`--ask 4` says yes to that question alone).
const INSTALL_FILE: &str = r#"set -e
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
cp -- "$1" "$folder/$2"
echo "$3  $folder/$2" | sha256sum --check --quiet
pacman -U --noconfirm --ask 4 "$folder/$2""#;

/// Installs the downloaded pacman package `file` behind the system's password
/// prompt. `name` is its plain file name and `sha256` its checked digest.
pub fn install_file(tools: &Tools, file: &Path, name: &str, sha256: &str) -> Result<(), String> {
    let file = file.to_string_lossy();
    as_root(
        tools,
        INSTALL_FILE,
        &[&file, name, sha256],
        "The package could not be installed. Nothing was changed.",
        "Install it from a terminal instead.",
    )
}

/// Runs a shell script as administrator, after the system asked for the
/// password.
fn as_root(
    tools: &Tools,
    script: &str,
    arguments: &[&str],
    failed: &str,
    by_hand: &str,
) -> Result<(), String> {
    let pkexec = tools.find("pkexec").ok_or_else(|| {
        format!("Your system has no password prompt for this (pkexec). {by_hand}")
    })?;
    let output = std::process::Command::new(pkexec)
        .args(["/bin/sh", "-c"])
        .arg(format!(
            "export LC_ALL=C.UTF-8 PATH=/usr/sbin:/usr/bin:/sbin:/bin; {script}"
        ))
        .arg("sh")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("The password prompt could not start: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    // pkexec's own answers: the prompt was closed, or there is none.
    Err(match output.status.code() {
        Some(126) => format!(
            "Nothing was installed, because the password prompt was closed. Try again, or: {by_hand}"
        ),
        Some(127) => format!("Your system did not show a password prompt. {by_hand}"),
        _ => {
            let said = [&output.stdout[..], b"\n", &output.stderr[..]].concat();
            let said = String::from_utf8_lossy(&said);
            let lines: Vec<&str> = said
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            format!(
                "{failed} {by_hand}\n{}",
                lines[lines.len().saturating_sub(5)..].join("\n")
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::program;

    const ALL: [&str; 9] = [
        "bwrap",
        "cabextract",
        "cc",
        "clang",
        "git",
        "glslangValidator",
        "lld-link",
        "llvm-lib",
        "python3",
    ];

    fn system(os_release: &str) -> System {
        System::of(os_release, false)
    }

    #[test]
    fn every_supported_family_has_its_own_command() {
        for (os_release, command) in [
            (
                "ID=arch\n",
                "pacman -S --needed --noconfirm bubblewrap cabextract gcc clang git glslang lld llvm python",
            ),
            (
                "ID=cachyos\nID_LIKE=arch\n",
                "pacman -S --needed --noconfirm bubblewrap cabextract gcc clang git glslang lld llvm python",
            ),
            (
                "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n",
                "apt-get update && apt-get install -y bubblewrap cabextract gcc clang git glslang-tools lld llvm python3",
            ),
            (
                "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n",
                "apt-get update && apt-get install -y bubblewrap cabextract gcc clang git glslang-tools lld llvm python3",
            ),
            (
                "ID=fedora\nVERSION_ID=45\n",
                "dnf install -y bubblewrap cabextract gcc clang git glslang lld llvm python3",
            ),
            (
                "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n",
                "zypper --non-interactive install bubblewrap cabextract gcc clang git glslang-devel lld llvm python3",
            ),
        ] {
            assert_eq!(system(os_release).command(&ALL).unwrap(), command);
        }
        let ubuntu = system("ID=ubuntu\nID_LIKE=debian\n");
        assert_eq!(
            ubuntu.by_hand(&["bwrap"]),
            "Run this in a terminal: sudo apt-get update && sudo apt-get install -y bubblewrap"
        );
        assert_eq!(ubuntu.command(&[]), None);
        // Run as it is in a fresh Ubuntu 24.04 on 25 December 2026.
        assert_eq!(
            ubuntu.command(&["bwrap", PROFILE]).unwrap(),
            "apt-get update && apt-get install -y bubblewrap apparmor-profiles && apparmor_parser -r /usr/share/apparmor/extra-profiles/bwrap-userns-restrict && ln -sf /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/"
        );
    }

    /// SteamOS says it is like Arch, but an update would undo the change.
    #[test]
    fn a_system_that_takes_no_packages_gets_no_command() {
        for system in [
            system("ID=steamos\nID_LIKE=arch\n"),
            System::of("ID=bazzite\nID_LIKE=fedora\n", true),
        ] {
            assert_eq!(system.command(&["cc"]), None);
            assert!(
                system
                    .by_hand(&["cc"])
                    .contains("does not take additional packages")
            );
        }
        let unknown = system("ID=nixos\n");
        assert_eq!(unknown.command(&["bwrap", "cc"]), None);
        assert_eq!(
            unknown.by_hand(&["bwrap", "cc"]),
            "Install bwrap and cc with your distribution's package manager."
        );
    }

    #[test]
    fn only_the_command_that_was_shown_runs_and_a_closed_prompt_is_explained() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let pkexec = dir.path().join("pkexec");
        let tools = Tools::new([("pkexec".to_owned(), pkexec.clone())].into());
        let arch = system("ID=arch\n");
        let shown = arch.command(&["bwrap"]).unwrap();
        let answer = |code: i32| {
            let script = format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\necho 'error: target not found' >&2\nexit {code}\n",
                log.display()
            );
            program(&pkexec, &script);
            arch.install(&tools, &["bwrap"], &shown)
        };
        answer(0).unwrap();
        let ran = std::fs::read_to_string(&log).unwrap();
        assert!(ran.starts_with("/bin/sh\n-c\n"), "{ran}");
        assert!(ran.trim_end().ends_with(&format!("; {shown}\nsh")), "{ran}");
        for (code, expected) in [
            (126, "the password prompt was closed"),
            (127, "did not show a password prompt"),
            (1, "error: target not found"),
        ] {
            let error = answer(code).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(
                error.contains("sudo pacman -S --needed --noconfirm bubblewrap"),
                "{error}"
            );
        }

        std::fs::remove_file(&log).unwrap();
        let other = arch.install(&tools, &["bwrap", "cc"], &shown);
        assert!(other.unwrap_err().contains("Look at it again"));
        std::fs::remove_file(&pkexec).unwrap();
        let none = arch.install(&tools, &["bwrap"], &shown).unwrap_err();
        assert!(none.contains("no password prompt"), "{none}");
        assert!(!log.exists());
    }
}
