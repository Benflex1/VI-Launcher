//! Builds PengVIn from its signed source and installs it where its own
//! installer does (roadmap N02).
//!
//! The source comes from Radicle over HTTPS and is checked by [`radicle`]. What
//! follows is PengVIn's own way: its `scripts/install-release.sh` builds in
//! `PengVIn/staging` under `PengVIn/update.lock` and puts the program into
//! `PengVIn/versions`, where PengVIn also keeps the previous one. PengVIn's
//! launcher and its updates therefore work as if it had been installed by its
//! installer, and [`crate::pengvin`] uses the result as it finds it.

use crate::build_tools::{self, Parts, Search, jobs};
use crate::cancel::CancelToken;
use crate::pengvin::{self, Homes};
use crate::runtime_build::{git_quiet, run, scrub, tail};
use crate::runtime_install::{self, report};
use crate::tools::Tools;
use crate::{radicle, staging, storage};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = "scripts/install-release.sh";
/// The first version with that script.
pub const FIRST: &str = "0.3.1";
/// What its script builds, for cargo.
const WHAT: [&str; 7] = [
    "-p",
    "pengvin",
    "--target",
    "x86_64-unknown-linux-gnu",
    "--no-default-features",
    "--features",
    "launcher",
];
/// What a first build takes, and what PengVIn's installer asks for: 5.5 GB were
/// used with PengVIn 0.3.2, libraries included.
const SPACE: u64 = 6 * 1024 * 1024 * 1024;

/// The installed version of PengVIn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The first 12 digits of the commit it was built from.
    pub commit: String,
    /// Its version number, or the commit when it has none.
    pub version: String,
}

impl From<Installed> for runtime_install::Installed {
    fn from(build: Installed) -> Self {
        Self {
            tag: build.version,
            built: Some(runtime_install::Built {
                git_ref: "main".into(),
                commit: build.commit,
            }),
            ..Default::default()
        }
    }
}

/// The version `current` leads to. Nothing is started to find out.
pub fn installed(homes: &Homes) -> Option<Installed> {
    build_in(&fs::canonicalize(homes.folder().join("current")).ok()?)
}

/// The version that can be gone back to: of the builds PengVIn keeps beside the
/// present one, the last that was put there.
pub fn kept(homes: &Homes) -> Option<Installed> {
    kept_build(homes).map(|(_, build)| build)
}

fn kept_build(homes: &Homes) -> Option<(PathBuf, Installed)> {
    let current = fs::canonicalize(homes.folder().join("current")).ok()?;
    let builds = fs::read_dir(current.parent()?).ok()?.flatten();
    builds
        .map(|item| item.path())
        .filter(|folder| *folder != current)
        .filter_map(|folder| {
            let at = fs::metadata(folder.join("pengvin")).ok()?.modified().ok()?;
            let build = build_in(&folder)?;
            Some((at, folder, build))
        })
        .max_by_key(|(at, ..)| *at)
        .map(|(_, folder, build)| (folder, build))
}

/// Makes the kept version the present one, and the other way round.
pub fn go_back(homes: &Homes) -> Result<(), String> {
    let _lock = lock(homes)?;
    let (folder, _) = kept_build(homes)
        .ok_or("Its previous version is not here any more. Nothing was changed.")?;
    let name = folder.file_name().ok_or("The build has no name.")?;
    restore(
        &homes.folder().join("current"),
        Some(&Path::new("versions").join(name)),
    )
    .map_err(|error| format!("The previous PengVIn could not be put in place: {error}"))
}

/// Deletes the kept version and returns the bytes freed.
pub fn remove_kept(homes: &Homes) -> Result<u64, String> {
    let _lock = lock(homes)?;
    kept_build(homes).map_or(Ok(0), |(folder, _)| {
        crate::runtime_build::remove_folder(&folder)
    })
}

fn build_in(folder: &Path) -> Option<Installed> {
    let name = folder.file_name()?.to_str()?;
    let commit = name.split('-').next()?.to_owned();
    if !folder.join("pengvin").is_file() {
        return None;
    }
    let version = fs::read_to_string(folder.join("source/Cargo.toml"))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|manifest| {
            let package = manifest.get("workspace")?.get("package")?;
            Some(package.get("version")?.as_str()?.to_owned())
        })
        .unwrap_or_else(|| commit.clone());
    Some(Installed { commit, version })
}

/// What an install costs, for the question before it. Measured with 8 jobs on
/// a Ryzen with 16 threads: 4.5 minutes, half of it for the last part.
pub fn cost() -> String {
    let jobs = jobs();
    format!(
        "It is built on this computer from the source its maintainer signed. That takes about {} to {} minutes and 6 GB of disk space.",
        40 / jobs,
        80 / jobs
    )
}

/// Deletes the files a build leaves for the next one, and returns the bytes
/// freed. PengVIn and its previous version stay.
pub fn remove_build_files(homes: &Homes) -> Result<u64, String> {
    let _lock = lock(homes)?;
    let folder = homes.folder().join("staging");
    crate::runtime_build::remove_folder(&folder)
}

/// Deletes PengVIn's program, its build files and its menu entries. Saves,
/// settings, mods and photos are not touched.
pub fn remove(homes: &Homes) -> Result<(), String> {
    let _lock = lock(homes)?;
    let folder = homes.folder();
    // Without `current` it is not installed, whatever goes wrong after that.
    let _ = fs::remove_file(folder.join("current"));
    for part in ["versions", "staging", "src", "mirrors"] {
        clear(&folder.join(part))?;
    }
    homes.menu_entries().iter().for_each(|file| {
        let _ = fs::remove_file(file);
    });
    Ok(())
}

fn lock(homes: &Homes) -> Result<storage::Lock, String> {
    storage::lock(&homes.folder().join("update.lock")).map_err(|error| match error.kind() {
        std::io::ErrorKind::WouldBlock => {
            "PengVIn is being updated. Try again when that is finished.".into()
        }
        _ => format!("PengVIn's folder cannot be used: {error}"),
    })
}

/// The programs a build starts, besides Rust.
pub const PROGRAMS: [&str; 4] = ["bash", "git", "cc", "glslangValidator"];

/// One install of PengVIn, or an update of it.
pub struct Build<'a> {
    pub tools: &'a Tools,
    pub homes: &'a Homes,
    /// PengVIn's Radicle ID, from the runtime list.
    pub project: &'a str,
    /// The commit to build, from the signed history. Otherwise the newest.
    pub wanted: Option<&'a str>,
    pub seeds: &'a [&'a str],
    pub search: Search,
    /// Gets what [`Search`] does not find, once there is something to build.
    pub prepare: &'a (dyn Fn() -> Result<(), String> + Sync),
    /// Receives the output of the build.
    pub log: PathBuf,
    pub cancel: &'a CancelToken,
}

impl Build<'_> {
    /// Installs the newest signed release. Returns whether there was anything
    /// to do. The installed version works until the new one replaces it, and
    /// comes back when the new one does not start.
    pub fn install(&self) -> Result<bool, String> {
        let folder = self.homes.folder();
        let staging = folder.join("staging");
        fs::create_dir_all(&staging)
            .map_err(|error| format!("{} cannot be used: {error}", staging.display()))?;
        let _lock = lock(self.homes)?;
        report(pengvin::ID, "Looking for the newest signed release", 0, 0);
        let signed =
            radicle::signed_branch(self.tools, self.project, self.seeds, &staging, self.cancel)?;
        let had = installed(self.homes);
        let commit = self.wanted.unwrap_or(&signed.commit);
        if had
            .as_ref()
            .is_some_and(|had| commit.starts_with(&had.commit))
        {
            return Ok(false);
        }
        self.check_needs(&staging)?;

        report(pengvin::ID, "Downloading the source", 0, 0);
        let source = staging.join("source");
        clear(&source)?;
        let result = self.source(&signed, &source, had.as_ref()).and_then(|()| {
            self.toolchain(&source)?;
            self.build(&source, &staging.join("target"))
        });
        // A finished install has moved it; anything else starts over.
        clear(&source)?;
        result.map(|()| true)
    }

    fn command(&self, program: &str) -> Result<Command, String> {
        let mut command = self.search.command(program)?;
        self.homes.set(&mut command);
        Ok(command)
    }

    /// Everything that can be known before minutes of building.
    fn check_needs(&self, staging: &Path) -> Result<(), String> {
        (self.prepare)()?;
        let mut missing = self.search.missing(&PROGRAMS);
        if !self.search.has_rust() {
            missing.push("rustup");
        }
        if !missing.is_empty() {
            return Err(format!(
                "Building PengVIn needs {}, and {} not found.",
                missing.join(", "),
                if missing.len() == 1 {
                    "it was"
                } else {
                    "they were"
                }
            ));
        }
        // An earlier build left most of it.
        if !staging.join("target").is_dir() {
            staging::ensure_free_space(staging, SPACE)?;
        }
        Ok(())
    }

    fn source(
        &self,
        signed: &radicle::Signed,
        source: &Path,
        had: Option<&Installed>,
    ) -> Result<(), String> {
        fs::create_dir(source).map_err(|error| error.to_string())?;
        git_quiet(self.tools, source, &["init", "-q", "--template="])?;
        let name = "refs/heads/main";
        radicle::fetch(self.tools, signed, source, name, self.cancel, |line| {
            // `Receiving objects:  42% (…)`
            let percent = line
                .strip_prefix("Receiving objects:")
                .and_then(|rest| rest.split('%').next()?.trim().parse().ok());
            if let Some(percent) = percent {
                report(pengvin::ID, "Downloading the source", percent, 100);
            }
        })?;
        // The version the user chose has to be one the maintainer signed for.
        if let Some(wanted) = self.wanted {
            let signed_for = ["merge-base", "--is-ancestor", wanted, &signed.commit];
            if !radicle::is_commit(wanted) || git_quiet(self.tools, source, &signed_for).is_err() {
                return Err(
                    "That version is not in the history PengVIn's maintainer signed. Nothing was changed."
                        .into(),
                );
            }
        } else if let Some(had) = had {
            // A server may hold back the newest release, but not go behind the
            // one that is installed.
            let follows = ["merge-base", "--is-ancestor", &had.commit, &signed.commit];
            if git_quiet(self.tools, source, &follows).is_err() {
                return Err(format!(
                    "The newest signed release does not follow the installed version ({}), which may come from another channel or your own build. Update it in PengVIn's own launcher. Nothing was changed.",
                    had.version
                ));
            }
        }
        let commit = self.wanted.unwrap_or(&signed.commit);
        let checkout = ["checkout", "-q", "--detach", commit];
        git_quiet(self.tools, source, &checkout)?;
        if !source.join(SCRIPT).is_file() {
            return Err(
                "This version of PengVIn is built in a way that Pierhead does not know. Nothing was changed."
                    .into(),
            );
        }
        Ok(())
    }

    /// The Rust version the source asks for, from rustup.
    fn toolchain(&self, source: &Path) -> Result<(), String> {
        let channel = build_tools::channel(source)
            .ok_or("PengVIn's source does not say which Rust it needs.")?;
        build_tools::get_rust(
            &|program| self.command(program),
            &channel,
            &["rustfmt", "clippy"],
            pengvin::ID,
            &self.log,
            self.cancel,
        )
    }

    fn build(&self, source: &Path, target: &Path) -> Result<(), String> {
        report(pengvin::ID, "Downloading libraries", 0, 0);
        let mut cargo = self.command("cargo")?;
        cargo.current_dir(source);
        let parts = Parts::count(cargo, &WHAT, &self.log, self.cancel)?;
        let current = self.homes.folder().join("current");
        let kept = fs::read_link(&current).ok();
        let builds = self.homes.folder().join("versions");
        let before = names(&builds);
        report(pengvin::ID, "Building", 0, parts);
        let mut command = self.command("bash")?;
        command
            .arg(SCRIPT)
            .arg(target)
            .arg("--progress")
            .current_dir(source);
        let mut parts = Parts::new("pengvin", parts);
        let built = run(command, &self.log, self.cancel, |line| {
            if line == "::pengvin::install" {
                report(pengvin::ID, "Installing", 0, 0);
            } else if let Some((phase, done, total)) = parts.phase(line) {
                report(pengvin::ID, phase, done, total);
            }
        });
        let result = match built {
            Ok(status) if status.success() => self.starts(&current),
            Ok(_) => Err(format!(
                "PengVIn could not be built. The last lines of {}:\n{}",
                self.log.display(),
                tail(&self.log, 20)
            )),
            Err(error) => Err(error),
        };
        if result.is_err() && fs::read_link(&current).ok() != kept {
            restore(&current, kept.as_deref())
                .map_err(|error| format!("The previous PengVIn could not be restored: {error}"))?;
        }
        // One that does not work is not a version to go back to.
        if result.is_err() {
            for new in names(&builds).difference(&before) {
                let _ = clear(&builds.join(new));
            }
        }
        result
    }

    fn starts(&self, current: &Path) -> Result<(), String> {
        let mut command = Command::new(current.join("pengvin"));
        scrub(&mut command);
        self.homes.set(&mut command);
        let output = command.arg("--version").stdin(Stdio::null()).output();
        if output.is_ok_and(|output| output.status.success()) {
            return Ok(());
        }
        Err("The new PengVIn does not start, so the previous one was kept.".into())
    }
}

fn names(folder: &Path) -> BTreeSet<OsString> {
    let items = fs::read_dir(folder).into_iter().flatten().flatten();
    items.map(|item| item.file_name()).collect()
}

fn clear(folder: &Path) -> Result<(), String> {
    match fs::symlink_metadata(folder) {
        Err(_) => Ok(()),
        Ok(_) => staging::remove_tree(folder)
            .map_err(|error| format!("Could not delete {}: {error}", folder.display())),
    }
}

/// Points `current` back at `kept`, in one step.
fn restore(current: &Path, kept: Option<&Path>) -> std::io::Result<()> {
    let Some(kept) = kept else {
        return fs::remove_file(current);
    };
    let next = current.with_file_name(".current.vi-launcher");
    let _ = fs::remove_file(&next);
    std::os::unix::fs::symlink(kept, &next)?;
    fs::rename(&next, current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pengvin::tests::executable;
    use crate::radicle::tests::Project;

    const BUILD: &str = r#"set -euo pipefail
echo "::pengvin::build"
echo "   Compiling a v1"
echo "   Compiling pengvin v0.9 ($PWD)"
data=$XDG_DATA_HOME/PengVIn
[[ $1 == "$data/staging/target" && $2 == --progress ]]
mkdir -p "$1"
if [[ -f slow ]]; then sleep 30; fi
build=versions/$(git rev-parse HEAD | cut -c1-12)-cafe0123
mkdir -p "$data/$build"
install -m755 program "$data/$build/pengvin"
mv "$PWD" "$data/$build/source"
ln -sfT "$build" "$data/current"
"#;

    struct World {
        folder: tempfile::TempDir,
        homes: Homes,
        project: Project,
        cancel: CancelToken,
    }

    impl World {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let server = folder.path().join("server");
            fs::create_dir(&server).unwrap();
            for tool in ["cc", "glslangValidator", "rustup"] {
                executable(&folder.path().join("bin").join(tool), "#!/bin/sh\n");
            }
            let tree = "#!/bin/sh\nprintf 'pengvin v0.9 (/x)\\na v1\\nb v2\\na v1 (*)\\n'\n";
            executable(&folder.path().join("bin/cargo"), tree);
            Self {
                homes: Homes::new(&folder.path().join("home"), |_| None),
                project: Project::new(&server, "PengVIn", 3),
                cancel: CancelToken::new(),
                folder,
            }
        }

        fn release(&self, version: &str, program: &str, more: &[(&str, &str)]) -> String {
            let manifest = format!("[workspace.package]\nversion = \"{version}\"\n");
            let mut files = vec![
                ("Cargo.toml", manifest.as_str()),
                (
                    "rust-toolchain.toml",
                    "[toolchain]\nchannel = \"1.100.1\"\n",
                ),
                ("program", program),
                (SCRIPT, BUILD),
            ];
            files.extend(more);
            let commit = self.project.push(&files);
            self.project.sign(&commit);
            commit
        }

        fn install(&self) -> Result<bool, String> {
            self.build(None)
        }

        fn build(&self, wanted: Option<&str>) -> Result<bool, String> {
            let bin = self.folder.path().join("bin");
            let path = vec![bin, "/usr/bin".into(), "/bin".into()];
            Build {
                tools: &Tools::default(),
                homes: &self.homes,
                project: &self.project.id,
                wanted,
                seeds: &[&self.project.seed],
                search: Search::in_path(path, Path::new("/nonexistent")),
                prepare: &|| Ok(()),
                log: self.folder.path().join("build.log"),
                cancel: &self.cancel,
            }
            .install()
        }

        fn version(&self) -> Option<String> {
            installed(&self.homes).map(|installed| installed.version)
        }
    }

    const WORKS: &str = "#!/bin/sh\n";

    #[test]
    fn the_newest_signed_release_is_built_once_and_then_updated() {
        let world = World::new();
        assert_eq!(installed(&world.homes), None);
        let first = world.release("0.1.0", WORKS, &[]);
        assert_eq!(world.install(), Ok(true));
        let version = installed(&world.homes).unwrap();
        assert_eq!(version.version, "0.1.0");
        assert!(first.starts_with(&version.commit) && version.commit.len() == 12);
        assert!(!world.homes.folder().join("staging/source").exists());
        assert_eq!(world.install(), Ok(false), "nothing new");

        world.release("0.2.0", WORKS, &[]);
        assert_eq!(world.install(), Ok(true));
        assert_eq!(world.version().unwrap(), "0.2.0");

        // What a build leaves behind can go; the program stays.
        let target = world.homes.folder().join("staging/target/object");
        fs::write(target, [0; 100]).unwrap();
        assert_eq!(remove_build_files(&world.homes), Ok(100));
        assert_eq!(world.version().unwrap(), "0.2.0");
    }

    #[test]
    fn a_chosen_version_is_built_and_the_one_before_is_a_way_back() {
        let world = World::new();
        let versions = || {
            (
                world.version().unwrap(),
                kept(&world.homes).map(|kept| kept.version),
            )
        };
        let first = world.release("0.1.0", WORKS, &[]);
        let second = world.release("0.2.0", WORKS, &[]);
        assert!(go_back(&world.homes).is_err(), "nothing is installed");
        world.install().unwrap();
        assert_eq!(versions(), ("0.2.0".into(), None));
        assert!(go_back(&world.homes).unwrap_err().contains("not here"));

        assert_eq!(world.build(Some(&first)), Ok(true));
        assert_eq!(versions(), ("0.1.0".into(), Some("0.2.0".into())));
        assert_eq!(world.build(Some(&first)), Ok(false), "it is there");
        go_back(&world.homes).unwrap();
        assert_eq!(versions(), ("0.2.0".into(), Some("0.1.0".into())));
        assert!(second.starts_with(&installed(&world.homes).unwrap().commit));

        // Pushed to the server, but not what the maintainer signed.
        let manifest = "[workspace.package]\nversion = \"6.6.6\"\n";
        let stranger = world.project.push(&[("Cargo.toml", manifest)]);
        for wanted in [stranger.as_str(), "--orphan", &"0".repeat(40)] {
            let error = world.build(Some(wanted)).unwrap_err();
            assert!(error.contains("signed"), "{error}");
        }
        assert_eq!(versions(), ("0.2.0".into(), Some("0.1.0".into())));

        assert!(remove_kept(&world.homes).unwrap() > 0);
        assert_eq!(versions(), ("0.2.0".into(), None));
        assert_eq!(remove_kept(&world.homes), Ok(0));
    }

    #[test]
    fn a_release_that_fails_leaves_the_installed_one() {
        let world = World::new();
        world.release("0.1.0", WORKS, &[]);
        world.install().unwrap();

        world.release("0.2.0", "#!/bin/sh\nexit 1\n", &[]);
        assert!(world.install().unwrap_err().contains("does not start"));
        assert_eq!(world.version().unwrap(), "0.1.0");
        assert_eq!(kept(&world.homes), None, "it is no version to go back to");

        world.release(
            "0.3.0",
            WORKS,
            &[(SCRIPT, "echo no such library\nexit 40\n")],
        );
        assert!(world.install().unwrap_err().contains("no such library"));
        assert_eq!(world.version().unwrap(), "0.1.0");

        world.release("0.4.0", WORKS, &[("slow", "")]);
        std::thread::scope(|scope| {
            let build = scope.spawn(|| world.install());
            let log = world.folder.path().join("build.log");
            while !fs::read_to_string(&log).is_ok_and(|text| text.contains("Compiling pengvin")) {
                assert!(!build.is_finished());
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            world.cancel.cancel();
            assert!(build.join().unwrap().is_err());
        });
        assert_eq!(world.version().unwrap(), "0.1.0");
        assert!(!world.homes.folder().join("staging/source").exists());
    }

    /// The launcher's own Rust in `VI_TEST_TOOLS_HOME`, as
    /// `needs::tests::live_tools_are_downloaded_and_run` leaves it.
    #[test]
    #[ignore = "downloads a Rust version; set VI_TEST_TOOLS_HOME"]
    fn live_own_rust_gets_the_version_a_source_asks_for() {
        let data = PathBuf::from(std::env::var("VI_TEST_TOOLS_HOME").unwrap());
        let source = tempfile::tempdir().unwrap();
        fs::write(
            source.path().join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"1.98.0\"\n",
        )
        .unwrap();
        let build = Build {
            tools: &Tools::default(),
            homes: &Homes::new(source.path(), |_| None),
            project: "",
            wanted: None,
            seeds: &[],
            search: Search::in_path(vec![], &crate::needs::rust(&data)),
            prepare: &|| Ok(()),
            log: source.path().join("log"),
            cancel: &CancelToken::new(),
        };
        assert!(build.search.has_rust());
        build.toolchain(source.path()).unwrap();
        let mut cargo = build.command("cargo").unwrap();
        let said = cargo
            .arg("--version")
            .current_dir(source.path())
            .output()
            .unwrap();
        println!("{said:?}");
        assert!(said.stdout.starts_with(b"cargo 1.98.0"));
    }

    /// The real thing, in the home folder `VI_TEST_PENGVIN_HOME`, which should be
    /// an empty disposable one. Takes minutes and 6 GB, and runs PengVIn's build
    /// scripts: use a sandbox.
    #[test]
    #[ignore = "downloads and builds PengVIn; set VI_TEST_PENGVIN_HOME"]
    fn live_pengvin_is_built_and_installed() {
        let home = PathBuf::from(std::env::var("VI_TEST_PENGVIN_HOME").unwrap());
        let (tools, homes) = (Tools::default(), Homes::new(&home, |_| None));
        let list = crate::runtime_list::built_in();
        let cancel = CancelToken::new();
        let build = Build {
            tools: &tools,
            homes: &homes,
            project: &list.entry(pengvin::ID).unwrap().repo,
            wanted: None,
            seeds: &radicle::SEEDS,
            search: Search::of(&home.join(".cargo"), &tools, &home.join("rust")),
            prepare: &|| Ok(()),
            log: home.join("build.log"),
            cancel: &cancel,
        };
        let _slot = crate::runtime_install::Slot::claim(pengvin::ID).unwrap();
        let begun = std::time::Instant::now();
        std::thread::scope(|scope| {
            let install = scope.spawn(|| build.install());
            let mut said = None;
            while !install.is_finished() {
                let now = crate::runtime_install::progress();
                if now != said {
                    println!("{:>4} s {now:?}", begun.elapsed().as_secs());
                    said = now;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            assert_eq!(install.join().unwrap(), Ok(true));
        });
        println!("{:?} after {:?}", installed(&homes), begun.elapsed());
        assert!(pengvin::find(&homes).unwrap().is_ok());
        assert_eq!(build.install(), Ok(false));
    }

    /// A build from PengVIn's other channel, or one the user made.
    #[test]
    fn a_version_that_is_not_in_the_signed_history_is_not_replaced() {
        let world = World::new();
        world.release("0.1.0", WORKS, &[]);
        world.install().unwrap();
        let folder = world.homes.folder();
        fs::rename(
            fs::canonicalize(folder.join("current")).unwrap(),
            folder.join("versions/0123456789ab-cafe0123"),
        )
        .unwrap();
        restore(
            &folder.join("current"),
            Some(Path::new("versions/0123456789ab-cafe0123")),
        )
        .unwrap();
        world.release("0.2.0", WORKS, &[]);
        assert!(world.install().unwrap_err().contains("another channel"));
        assert_eq!(world.version().unwrap(), "0.1.0");
    }

    #[test]
    fn what_is_missing_is_said_before_the_build() {
        let world = World::new();
        world.release("0.1.0", WORKS, &[]);
        staging::FREE_SPACE_OVERRIDE.with(|free| free.set(Some(SPACE)));
        assert!(
            world
                .install()
                .unwrap_err()
                .contains("Not enough disk space")
        );
        staging::FREE_SPACE_OVERRIDE.with(|free| free.set(None));

        let held = lock(&world.homes).unwrap();
        assert!(world.install().unwrap_err().contains("is being updated"));
        drop(held);

        fs::remove_file(world.folder.path().join("bin/rustup")).unwrap();
        let rust = world.folder.path().join("rust");
        let mut build = Build {
            tools: &Tools::default(),
            homes: &world.homes,
            project: &world.project.id,
            wanted: None,
            seeds: &[],
            search: Search::in_path(vec![world.folder.path().join("bin")], &rust),
            prepare: &|| Ok(()),
            log: world.folder.path().join("build.log"),
            cancel: &world.cancel,
        };
        let problem = build.check_needs(world.folder.path()).unwrap_err();
        assert!(problem.contains("needs bash, git, rustup,"), "{problem}");
        build.prepare = &|| Err("The password prompt was closed.".into());
        let problem = build.check_needs(world.folder.path()).unwrap_err();
        assert_eq!(problem, "The password prompt was closed.");
        assert!(!world.folder.path().join("build.log").exists());
    }

    #[test]
    fn deleting_it_keeps_saves_and_settings() {
        let world = World::new();
        world.release("0.1.0", WORKS, &[]);
        world.install().unwrap();
        let folder = world.homes.folder();
        for kept in ["saves/1/data", "mods/one/mod.so", "photos/a.png"] {
            fs::create_dir_all(folder.join(kept).parent().unwrap()).unwrap();
            fs::write(folder.join(kept), "mine").unwrap();
        }
        let entry = &world.homes.menu_entries()[0];
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(entry, "[Desktop Entry]").unwrap();
        remove(&world.homes).unwrap();
        assert_eq!(installed(&world.homes), None);
        assert!(!entry.exists() && !folder.join("versions").exists());
        for kept in ["saves/1/data", "mods/one/mod.so", "photos/a.png"] {
            assert_eq!(fs::read_to_string(folder.join(kept)).unwrap(), "mine");
        }
    }
}
