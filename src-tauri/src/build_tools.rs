//! What a build on this computer runs with: where its programs are, how many
//! compilers run at once, and how far it is.

use crate::cancel::CancelToken;
use crate::runtime_build::{run, scrub, tail};
use crate::runtime_install::report;
use crate::tools::{self, Tools};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How many compilers run at once: each may take 2 GB, as in PengVIn's own
/// installer.
pub fn jobs() -> u64 {
    let processors = std::thread::available_parallelism().map_or(1, |count| count.get() as u64);
    let memory = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            let line = text
                .lines()
                .find(|line| line.starts_with("MemAvailable:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .map_or(1, |kilobytes| kilobytes / (2 * 1024 * 1024));
    memory.clamp(1, 8).min(processors)
}

/// Where rustup puts the user's Rust.
pub fn cargo_home(home: &Path) -> PathBuf {
    std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".cargo"))
}

/// Where a build finds its programs.
#[derive(Clone, Debug)]
pub struct Search {
    path: OsString,
    /// The launcher's own Rust, on a computer without rustup.
    own_rust: Option<PathBuf>,
}

impl Search {
    /// PATH with rustup's folder in front, as in PengVIn's installer: a
    /// launcher started from the application menu often has a PATH without it.
    /// `cargo`: see [`cargo_home`].
    pub fn of(cargo: &Path, tools: &Tools, own_rust: &Path) -> Self {
        Self::in_path(
            std::iter::once(cargo.join("bin"))
                .chain(tools.folders())
                .collect(),
            own_rust,
        )
    }

    pub fn in_path(mut folders: Vec<PathBuf>, own_rust: &Path) -> Self {
        let join = |folders: &[PathBuf]| std::env::join_paths(folders).unwrap_or_default();
        let mut search = Self {
            path: join(&folders),
            own_rust: None,
        };
        if !search.has_rust() {
            folders.insert(0, own_rust.join("cargo/bin"));
            search = Self {
                path: join(&folders),
                own_rust: Some(own_rust.to_path_buf()),
            };
        }
        search
    }

    pub fn find(&self, program: &str) -> Option<PathBuf> {
        tools::find_in(program, &self.path, &Default::default(), &[])
    }

    pub fn missing(&self, programs: &[&'static str]) -> Vec<&'static str> {
        let gone = |program: &&str| self.find(program).is_none();
        programs.iter().copied().filter(gone).collect()
    }

    pub fn has_rust(&self) -> bool {
        self.find("rustup").is_some() && self.find("cargo").is_some()
    }

    /// Starts `program` with everything it starts itself found the same way.
    pub fn command(&self, program: &str) -> Result<Command, String> {
        let found = self
            .find(program)
            .ok_or_else(|| format!("{program} was not found."))?;
        let mut command = Command::new(found);
        scrub(&mut command);
        // Set when the launcher itself was started by cargo.
        for name in ["RUSTUP_TOOLCHAIN", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET"] {
            command.env_remove(name);
        }
        command
            .env("PATH", &self.path)
            .envs(self.own_rust.iter().flat_map(|rust| rust_folders(rust)))
            .env("CARGO_TERM_COLOR", "never")
            .env("CARGO_TERM_PROGRESS_WHEN", "never");
        if std::env::var_os("CARGO_BUILD_JOBS").is_none() {
            command.env("CARGO_BUILD_JOBS", jobs().to_string());
        }
        Ok(command)
    }
}

/// The variables that make rustup and cargo stay in the folder `rust`.
pub fn rust_folders(rust: &Path) -> [(&'static str, PathBuf); 2] {
    [
        ("CARGO_HOME", rust.join("cargo")),
        ("RUSTUP_HOME", rust.join("rustup")),
    ]
}

/// The Rust version a source asks for.
pub fn channel(source: &Path) -> Option<String> {
    channel_in(&fs::read_to_string(source.join("rust-toolchain.toml")).ok()?)
}

/// The Rust version the text of a `rust-toolchain.toml` names.
pub fn channel_in(text: &str) -> Option<String> {
    let table = text.parse::<toml::Table>().ok()?;
    let channel = table.get("toolchain")?.get("channel")?.as_str()?;
    (crate::runtime_list::safe_name(channel) && !channel.starts_with('-'))
        .then(|| channel.to_owned())
}

/// Has rustup get the Rust version `channel` with `components`, unless it is
/// there. `command` starts a program of the build, and `id` names the install
/// that waits for it.
pub fn get_rust(
    command: &dyn Fn(&str) -> Result<Command, String>,
    channel: &str,
    components: &[&str],
    id: &str,
    log: &Path,
    cancel: &CancelToken,
) -> Result<(), String> {
    let ready = command("rustup")?
        .args(["run", channel, "cargo", "--version"])
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|output| output.status.success());
    if ready {
        return Ok(());
    }
    report(id, &format!("Downloading Rust {channel}"), 0, 0);
    let mut rustup = command("rustup")?;
    rustup
        .args(["toolchain", "install", channel, "--profile", "minimal"])
        .arg("--no-self-update");
    if !components.is_empty() {
        rustup.args(["--component", &components.join(",")]);
    }
    if run(rustup, log, cancel, |_| {})?.success() {
        return Ok(());
    }
    Err(format!(
        "Rust {channel} could not be downloaded.\n{}",
        tail(log, 5)
    ))
}

/// How far a build is, from cargo's output.
pub struct Parts {
    total: u64,
    done: u64,
    /// The program itself, which cargo builds last.
    program: &'static str,
    /// The program itself has begun. Cargo says so before the others are done.
    itself: bool,
}

impl Parts {
    pub fn new(program: &'static str, total: u64) -> Self {
        Self {
            total,
            done: 0,
            program,
            itself: false,
        }
    }

    /// How many parts a build has, or 0 when cargo does not say. Also downloads
    /// the libraries. `what` names the program, target and features, and
    /// `cargo` runs in the source.
    pub fn count(
        mut cargo: Command,
        what: &[&str],
        log: &Path,
        cancel: &CancelToken,
    ) -> Result<u64, String> {
        cargo.args(["tree", "--locked"]).args(what).args([
            "--edges",
            "normal,build",
            "--prefix",
            "none",
        ]);
        let mut parts = BTreeSet::new();
        let status = run(cargo, log, cancel, |line| {
            let mut words = line.split_whitespace();
            if let (Some(name), Some(version)) = (words.next(), words.next())
                && version.starts_with('v')
            {
                parts.insert(format!("{name} {version}"));
            }
        })?;
        Ok(if status.success() {
            parts.len() as u64
        } else {
            0
        })
    }

    /// The phase to show after this line, with the parts begun and their
    /// number, when it changes.
    pub fn phase(&mut self, line: &str) -> Option<(&'static str, u64, u64)> {
        let name = line.trim_start().strip_prefix("Compiling ")?;
        if name.split_whitespace().next() == Some(self.program) {
            self.itself = true;
        }
        self.done += 1;
        Some(if self.itself && self.done >= self.total {
            // The program itself takes as long as all the others together, and
            // nothing is said meanwhile.
            ("Building the last and largest part", 0, 0)
        } else {
            ("Building", self.done, self.total.max(self.done))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::program;

    #[test]
    fn the_last_part_is_named_once_only_it_is_left() {
        let mut parts = Parts::new("pengvin", 3);
        let last = Some(("Building the last and largest part", 0, 0));
        assert_eq!(parts.phase("  Downloaded a v1.0.0"), None);
        assert_eq!(parts.phase("   Compiling a v1"), Some(("Building", 1, 3)));
        assert_eq!(
            parts.phase("Compiling pengvin v0.3.2 (/x)"),
            Some(("Building", 2, 3))
        );
        assert_eq!(parts.phase("Compiling pengvin-gpu v0.3.2 (/x)"), last);
        // A small program that is built afterwards.
        assert_eq!(parts.phase("Compiling pengvin-priority v0.3.2 (/x)"), last);
        // Cargo did not say how many there are.
        let mut parts = Parts::new("pengvin", 0);
        assert_eq!(parts.phase("Compiling a v1"), Some(("Building", 1, 1)));
    }

    /// The launcher's own Rust comes first where there is no rustup, also
    /// before a cargo of the distribution, and stays in its folder.
    #[test]
    fn its_own_rust_is_used_only_without_rustup() {
        let folder = tempfile::tempdir().unwrap();
        let (system, rust) = (folder.path().join("bin"), folder.path().join("rust"));
        let script = "#!/bin/sh\necho \"$CARGO_HOME\"\n";
        program(&system.join("cargo"), script);
        let search = || Search::in_path(vec![system.clone()], &rust);
        assert!(!search().has_rust());
        for name in ["cargo", "rustup"] {
            program(&rust.join("cargo/bin").join(name), script);
        }
        assert!(search().has_rust());
        assert_eq!(search().find("cargo"), Some(rust.join("cargo/bin/cargo")));
        let said = search().command("cargo").unwrap().output().unwrap().stdout;
        assert_eq!(
            String::from_utf8(said).unwrap().trim(),
            rust.join("cargo").to_str().unwrap()
        );

        program(&system.join("rustup"), script);
        assert_eq!(search().find("cargo"), Some(system.join("cargo")));
        assert_eq!(search().own_rust, None);
    }

    #[test]
    fn a_source_names_its_rust_version() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(channel(folder.path()), None);
        for (text, expected) in [
            ("[toolchain]\nchannel = \"1.98.1\"\n", Some("1.98.1")),
            ("[toolchain]\nchannel = \"--version\"\n", None),
            ("[toolchain]\nchannel = \"../x\"\n", None),
        ] {
            fs::write(folder.path().join("rust-toolchain.toml"), text).unwrap();
            assert_eq!(channel(folder.path()).as_deref(), expected);
        }
    }
}
