//! Builds a mod for native Linux runtimes from its source.
//!
//! Building runs code of the mod's author: a `build.rs` can do anything a
//! program can. So everything but git happens in a container (`bwrap`) that
//! shows the system's programs, one version of Rust and the build's own folder.
//! The user's files, their Cargo login and other programs are not in it. It has
//! network only while Cargo downloads the libraries named in the source, which
//! starts nothing of the mod, and none while the mod is built.
//!
//! The source is the commit the list names. Only the mod's folder and what the
//! mods share is fetched, not the other mods. Nothing stays afterwards but Rust.

use super::native::{Built, Source};
use crate::build_tools::{self, Parts, Search, jobs};
use crate::cancel::CancelToken;
use crate::runtime_build::{git, git_quiet, run, scrub, tail};
use crate::runtime_install::report;
use crate::tools::Tools;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The programs a build starts, besides Rust. Many mods have parts in C++.
pub const PROGRAMS: [&str; 3] = ["git", "cc", "c++"];
/// What a build may need. The largest took 0.5 GB on 25 December 2026.
pub const SPACE: u64 = 1536 * 1024 * 1024;

/// The files of the system a build sees besides its programs: how to find and
/// trust a server, and where libraries and programs are.
const SYSTEM: [&str; 13] = [
    "/etc/alternatives",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/gai.conf",
    "/etc/host.conf",
    "/etc/hosts",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/nsswitch.conf",
    "/etc/pki",
    "/etc/ssl",
    "/var/lib/ca-certificates",
];
/// What leads to the network where it goes through a proxy.
const PROXIES: [&str; 6] = [
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
];

/// The only kind of computer the game runs on.
const PLATFORM: [&str; 2] = ["--target", "x86_64-unknown-linux-gnu"];

/// Builds mods, one after the other.
pub struct Workshop<'a> {
    pub tools: &'a Tools,
    pub search: Search,
    /// Receives the output of the build.
    pub log: PathBuf,
    /// The install it is a part of, for its progress.
    pub id: &'a str,
    pub cancel: &'a CancelToken,
}

impl Workshop<'_> {
    /// Builds the mod `name` in the empty folder `at`.
    pub fn build(
        &self,
        name: &str,
        library: &str,
        source: &Source,
        at: &Path,
    ) -> Result<Built, String> {
        // Links in what a build leaves are only seen in a path without any.
        let at = at.canonicalize().map_err(|error| error.to_string())?;
        for folder in ["source", "target", "cargo"] {
            fs::create_dir(at.join(folder)).map_err(|error| error.to_string())?;
        }
        let checkout = at.join("source");
        report(self.id, &format!("Getting the source of {name}"), 0, 0);
        self.fetch(source, &checkout)?;
        let folder = real(&checkout, &source.folder)
            .filter(|folder| folder.join("Cargo.toml").is_file())
            .ok_or("its source is not where the list says")?;

        let rust = self.rust(source, &checkout, &folder)?;
        // A workspace is built from its top, everything else from its folder.
        let start = match source.part {
            Some(_) => "",
            None => source.folder.as_str(),
        };
        let manifest = Path::new("source").join(start).join("Cargo.toml");
        let part = || source.part.iter().flat_map(|part| ["--package", part]);
        let failed = |what: &str| {
            format!(
                "{what}. The last lines of {}:\n{}",
                self.log.display(),
                tail(&self.log, 15)
            )
        };

        report(self.id, &format!("Downloading libraries for {name}"), 0, 0);
        // Not from the source: Cargo would read settings there, which can name
        // programs to start.
        let mut fetch = self.contained(&at, &rust, "", true)?;
        fetch.arg("fetch").args(PLATFORM);
        fetch.arg("--manifest-path").arg(&manifest);
        // Without a lock file this makes one, which counts from then on.
        if at.join(&manifest).with_file_name("Cargo.lock").is_file() {
            fetch.arg("--locked");
        }
        if !run(fetch, &self.log, self.cancel, |_| {})?.success() {
            return Err(failed("the libraries it needs could not be downloaded"));
        }

        let start = format!("source/{start}");
        let cargo = || self.contained(&at, &rust, &start, false);
        let what: Vec<&str> = PLATFORM.into_iter().chain(part()).collect();
        let count = Parts::count(cargo()?, &what, &self.log, self.cancel)?;
        // The community's own mods define it: as fast to play, sooner built.
        let quick = fs::read_to_string(at.join(manifest))
            .is_ok_and(|text| text.contains("[profile.quick]"));
        let profile = if quick { "quick" } else { "release" };
        let mut build = cargo()?;
        build
            .args(["build", "--locked", "--offline", "--profile", profile])
            .args(["--target-dir", "/build/target"])
            .args(part());
        report(self.id, "Building", 0, count);
        let mut parts = Parts::new("", count);
        let built = run(build, &self.log, self.cancel, |line| {
            if let Some((phase, done, total)) = parts.phase(line) {
                report(self.id, phase, done, total);
            }
        })?;
        if !built.success() {
            return Err(failed("it could not be built"));
        }
        // What is taken from here on was made by the mod's own build.
        let library = real(&at, &format!("target/{profile}/{library}"));
        Ok(Built {
            library: library.ok_or("its source made no library of the name the list gives")?,
            folder: real(&checkout, &source.folder).ok_or("its source is gone after the build")?,
        })
    }

    fn fetch(&self, source: &Source, to: &Path) -> Result<(), String> {
        let quiet = |args: &[&str]| git_quiet(self.tools, to, args);
        // The user's settings can hold logins and programs that a file in the
        // source could ask for.
        let git = || {
            let mut git = git(self.tools, to)?;
            git.env("GIT_CONFIG_GLOBAL", "/dev/null");
            git.env("GIT_CONFIG_NOSYSTEM", "1");
            Ok::<Command, String>(git)
        };
        quiet(&["init", "-q", "--template="])?;
        for (key, value) in [
            ("remote.origin.url", source.repository.as_str()),
            // Files are fetched when they are checked out, so what is left out
            // there is not downloaded either.
            ("remote.origin.promisor", "true"),
            ("remote.origin.partialclonefilter", "blob:none"),
            ("core.sparseCheckout", "true"),
        ] {
            quiet(&["config", key, value])?;
        }
        let wanted: String = std::iter::once("/*\n".to_owned())
            .chain(source.others.iter().map(|other| format!("!/{other}/\n")))
            .collect();
        let info = to.join(".git/info");
        fs::create_dir_all(&info)
            .and_then(|()| fs::write(info.join("sparse-checkout"), wanted))
            .map_err(|error| error.to_string())?;
        let mut fetch = git()?;
        fetch
            .args(["fetch", "-q", "--depth", "1", "--no-tags"])
            .args(["--filter=blob:none", "origin", &source.commit]);
        let mut checkout = git()?;
        checkout.args(["checkout", "-q", "--detach", &source.commit]);
        for step in [fetch, checkout] {
            if !run(step, &self.log, self.cancel, |_| {})?.success() {
                return Err(format!(
                    "its source could not be downloaded: {}",
                    tail(&self.log, 3)
                ));
            }
        }
        Ok(())
    }

    /// The folder of the Rust version to build with.
    fn rust(&self, source: &Source, checkout: &Path, folder: &Path) -> Result<PathBuf, String> {
        // A project of its own may ask for another version than the list. Only
        // a number says which one that is.
        let own = source.others.is_empty().then(|| {
            build_tools::channel(checkout)
                .or_else(|| build_tools::channel(folder))
                .filter(|channel| channel.starts_with(|first: char| first.is_ascii_digit()))
        });
        let channel = own.flatten().unwrap_or_else(|| source.rust.clone());
        let command = |program: &str| self.search.command(program);
        build_tools::get_rust(&command, &channel, &[], self.id, &self.log, self.cancel)?;
        let cargo = command("rustup")?
            .args(["which", "--toolchain", &channel, "cargo"])
            .output()
            .map_err(|error| error.to_string())?;
        // `<folder>/bin/cargo`
        PathBuf::from(String::from_utf8_lossy(&cargo.stdout).trim())
            .canonicalize()
            .ok()
            .and_then(|cargo| Some(cargo.parent()?.parent()?.to_owned()))
            .ok_or_else(|| format!("Rust {channel} was not found after its installation"))
    }

    /// Starts Cargo in the folder `start` of the build, where it sees nothing of
    /// the user. `at` is the folder of the build outside.
    fn contained(
        &self,
        at: &Path,
        rust: &Path,
        start: &str,
        online: bool,
    ) -> Result<Command, String> {
        let mut command = self.tools.command("bwrap", "Building a mod")?;
        scrub(&mut command);
        command.args(["--unshare-all", "--die-with-parent", "--new-session"]);
        command.args(["--cap-drop", "ALL", "--clearenv"]);
        command.args(["--ro-bind", "/usr", "/usr"]);
        // Links into /usr nearly everywhere.
        for folder in ["/bin", "/sbin", "/lib", "/lib32", "/lib64"] {
            if let Ok(to) = fs::read_link(folder) {
                command.arg("--symlink").arg(to).arg(folder);
            } else if Path::new(folder).is_dir() {
                command.args(["--ro-bind", folder, folder]);
            }
        }
        for path in SYSTEM {
            command.args(["--ro-bind-try", path, path]);
        }
        command.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
        command.arg("--ro-bind").arg(rust).arg("/rust");
        for folder in ["source", "target", "cargo"] {
            command
                .arg("--bind")
                .arg(at.join(folder))
                .arg(format!("/build/{folder}"));
        }
        let jobs = jobs().to_string();
        for (name, value) in [
            ("PATH", "/rust/bin:/usr/local/bin:/usr/bin:/bin"),
            ("HOME", "/tmp"),
            ("LANG", "C.UTF-8"),
            ("CARGO_HOME", "/build/cargo"),
            ("CARGO_BUILD_JOBS", &jobs),
            // Nothing is built a second time.
            ("CARGO_INCREMENTAL", "0"),
            ("CARGO_TERM_COLOR", "never"),
            ("CARGO_TERM_PROGRESS_WHEN", "never"),
        ] {
            command.args(["--setenv", name, value]);
        }
        if online {
            command.arg("--share-net");
            // Often a link to a folder that is not there.
            if let Ok(servers) = fs::canonicalize("/etc/resolv.conf") {
                command
                    .arg("--ro-bind")
                    .arg(servers)
                    .arg("/etc/resolv.conf");
            }
            for name in PROXIES {
                if let Some(value) = std::env::var_os(name) {
                    command.arg("--setenv").arg(name).arg(value);
                }
            }
        }
        command.arg("--chdir").arg(Path::new("/build").join(start));
        command.args(["--", "cargo"]);
        Ok(command)
    }
}

/// `path` in `folder`, when it is there and no part of it is a link.
fn real(folder: &Path, path: &str) -> Option<PathBuf> {
    let path = match path {
        "" => folder.to_owned(),
        path => folder.join(path),
    };
    (path.canonicalize().ok()? == path).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Tools;
    use std::collections::BTreeMap;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn arguments(command: &Command) -> Vec<String> {
        let text = |part: &std::ffi::OsStr| part.to_str().unwrap().to_owned();
        command.get_args().map(text).collect()
    }

    #[test]
    fn a_build_sees_its_own_folder_and_no_network() {
        let temp = tempfile::tempdir().unwrap();
        let bwrap = temp.path().join("bwrap");
        fs::write(&bwrap, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&bwrap, fs::Permissions::from_mode(0o755)).unwrap();
        let tools = Tools::new(BTreeMap::from([("bwrap".to_owned(), bwrap)]));
        let cancel = CancelToken::new();
        let workshop = Workshop {
            tools: &tools,
            search: Search::in_path(vec![], temp.path()),
            log: temp.path().join("log"),
            id: "test",
            cancel: &cancel,
        };
        let command = |online| {
            let rust = Path::new("/opt/rust");
            let command = workshop.contained(temp.path(), rust, "source/radio", online);
            arguments(&command.unwrap())
        };
        let offline = command(false);
        assert!(offline.contains(&"--unshare-all".to_owned()));
        assert!(offline.contains(&"--clearenv".to_owned()));
        assert!(!offline.contains(&"--share-net".to_owned()));
        assert!(command(true).contains(&"--share-net".to_owned()));
        assert_eq!(offline[offline.len() - 2..], ["--", "cargo"]);

        // Only the build's three folders can be written to.
        let writable: Vec<_> = offline
            .iter()
            .enumerate()
            .filter(|(_, part)| *part == "--bind")
            .map(|(at, _)| offline[at + 1].clone())
            .collect();
        let own = |name: &str| temp.path().join(name).to_str().unwrap().to_owned();
        assert_eq!(writable, ["source", "target", "cargo"].map(own));
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home".into());
        let shown = offline.iter().filter(|part| part.starts_with(&home));
        assert!(shown.count() <= 3, "{offline:?}");
    }

    #[test]
    fn what_a_build_left_is_found_only_where_it_should_be() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        fs::create_dir_all(folder.join("target/quick")).unwrap();
        fs::write(folder.join("target/quick/lib.so"), "").unwrap();
        symlink("/etc/hostname", folder.join("target/quick/link.so")).unwrap();
        symlink(folder.join("target"), folder.join("other")).unwrap();
        assert!(real(&folder, "target/quick/lib.so").is_some());
        assert_eq!(real(&folder, ""), Some(folder.clone()));
        for path in [
            "target/quick/link.so",
            "other/quick/lib.so",
            "target/../target",
            "gone",
        ] {
            assert_eq!(real(&folder, path), None, "{path}");
        }
    }
}
