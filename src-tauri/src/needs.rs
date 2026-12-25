//! What a runtime needs besides its own package, and how the launcher gets it.
//!
//! What this computer has is used. The rest comes from two places: programs
//! that can live in a folder are downloaded into `tools` in the launcher's data
//! folder, as one fixed version from its publisher whose digest is compiled in
//! here, and everything else is a package of the distribution
//! ([`crate::packages`]). Nothing outside the data folder is changed by the
//! launcher itself.

use crate::build_tools::{Search, rust_folders};
use crate::cancel::CancelToken;
use crate::mods::compile;
use crate::packages::{self, System};
use crate::pengvin_build;
use crate::runtime_build::{run, scrub, tail};
use crate::runtime_install::{self, fetch_file, network_reason, report, sha256_file};
use crate::runtime_list::Kind;
use crate::staging::{StagingArea, ensure_free_space, remove_tree};
use crate::storage;
use crate::tools::{Tools, is_executable};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Folder below the launcher's data folder for the programs in this file.
pub const TOOLS: &str = "tools";
/// Set for a wrapper when the launcher names the Proton to use.
pub const PROTON_ENV: &str = "VI_PROTON";
/// `cabextract` inside a GE-Proton or proton-cachyos.
const CABEXTRACT: &str = "protonfixes/files/bin/cabextract";

/// One version of a program, as an archive.
#[derive(Debug, PartialEq, Eq)]
struct Pinned {
    name: &'static str,
    /// What the names of its folders start with, in any version.
    family: &'static str,
    version: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
    /// The disk space it takes once unpacked.
    space: u64,
    /// The program in its folder.
    program: &'static str,
}

const UMU: Pinned = Pinned {
    name: "umu-launcher",
    family: "umu-launcher-",
    version: "1.4.4",
    url: "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar",
    size: 430_080,
    sha256: "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851",
    space: 1 << 20,
    program: "umu-run",
};

const PROTON: Pinned = Pinned {
    name: "GE-Proton",
    family: "GE-Proton",
    version: "11-19",
    url: "https://github.com/GloriousEggroll/proton-ge-custom/releases/download/GE-Proton11-19/GE-Proton11-19-x86_64.tar.gz",
    size: 599_002_993,
    sha256: "84f8a906b3bf0597489050ddc709f205ba13668debeb412e26c921675b877f9f",
    space: 1_700_000_000,
    program: "proton",
};

/// Builds programs for Windows with clang. It downloads Microsoft's SDK, whose
/// license the user accepts with it.
const XWIN: Pinned = Pinned {
    name: "cargo-xwin",
    family: "cargo-xwin-",
    version: "0.25.0",
    url: "https://github.com/rust-cross/cargo-xwin/releases/download/v0.25.0/cargo-xwin-v0.25.0.x86_64-unknown-linux-musl.tar.gz",
    size: 3_766_961,
    sha256: "0f09f9df77889309550cf868f38172b3adc103f6509078c1130c145fc3016a85",
    space: 10 << 20,
    program: "cargo-xwin",
};

/// Microsoft's shader compiler. Needs glibc 2.38.
const DXC: Pinned = Pinned {
    name: "DirectX Shader Compiler",
    family: "dxc-",
    version: "1.10.2611",
    url: "https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.10.2611/linux_dxc_2026_11_25.x86_x64.tar.gz",
    size: 13_397_882,
    sha256: "71ee050836a94a9086dd8dfae37c7aa82e7bec55743f4601c3c38d6fb648f005",
    space: 40 << 20,
    program: "bin/dxc",
};

/// What a build of LarpCity starts, besides Rust and the two above.
const BUILD_PROGRAMS: [&str; 5] = ["git", "cc", "clang", "lld-link", "llvm-lib"];

/// Rust's installer. It checks what it downloads against Rust's own list.
const RUSTUP: Pinned = Pinned {
    name: "Rust",
    family: "rustup-init-",
    version: "1.29.4",
    url: "https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init",
    size: 21_372_136,
    sha256: "dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13",
    space: 0,
    program: "",
};

impl Pinned {
    fn folder(&self) -> String {
        format!("{}{}", self.family, self.version)
    }

    /// What its program is called.
    fn command(&self) -> &'static str {
        self.program.rsplit('/').next().unwrap_or(self.program)
    }

    /// Every version in the launcher's folder, the one named here first.
    fn versions(&self, tools: &Path) -> Vec<PathBuf> {
        let current = tools.join(self.folder());
        let mut found: Vec<PathBuf> = fs::read_dir(tools)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|item| item.file_name().to_string_lossy().starts_with(self.family))
            .map(|item| item.path())
            .collect();
        found.sort_by_key(|path| (*path != current, path.clone()));
        found
    }

    /// The version in the launcher's folder that can be used. One from an
    /// earlier launcher works until the next install or update replaces it.
    fn own(&self, tools: &Path) -> Option<PathBuf> {
        self.versions(tools)
            .into_iter()
            .find(|folder| is_executable(&folder.join(self.program)))
    }

    fn is_current(&self, tools: &Path) -> bool {
        is_executable(&tools.join(self.folder()).join(self.program))
    }

    fn fetch(
        &self,
        tools: &Tools,
        folder: &Path,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        if self.is_current(folder) {
            return Ok(());
        }
        let archive = self.download(tools, folder, id, cancel)?;
        self.unpack(&archive, folder, id, cancel)
    }

    /// Downloads and checks it. A download that stopped is continued.
    fn download(
        &self,
        tools: &Tools,
        folder: &Path,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<PathBuf, String> {
        ensure_free_space(folder, self.size + self.space)?;
        let phase = format!("Downloading {}", self.name);
        let archive = folder.join(format!(".{}.part", self.folder()));
        let explain = |stderr: &str| {
            let host = self.url.split('/').nth(2).unwrap_or_default();
            format!(
                "Could not get {}: {} What was downloaded is kept for the next try.",
                self.name,
                network_reason(host, stderr)
            )
        };
        report(id, &phase, 0, self.size);
        fetch_file(
            tools,
            self.url,
            self.size,
            &archive,
            cancel,
            |received| report(id, &phase, received, self.size),
            explain,
        )?;
        report(id, &format!("Checking {}", self.name), 0, 0);
        if sha256_file(&archive)? != self.sha256 {
            let _ = fs::remove_file(&archive);
            return Err(format!(
                "The downloaded {} is not the file Pierhead knows, so it was deleted. Try again.",
                self.name
            ));
        }
        Ok(archive)
    }

    fn unpack(
        &self,
        archive: &Path,
        folder: &Path,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        let failed = |error: std::io::Error| format!("{} cannot be unpacked: {error}", self.name);
        let phase = format!("Unpacking {}", self.name);
        let area = StagingArea::new(&folder.join(".staging")).map_err(failed)?;
        area.sweep();
        let staging = area.create("tool").map_err(failed)?;
        let file = Watched {
            file: storage::regular_file(archive).map_err(failed)?,
            read: 0,
            progress: |read| report(id, &phase, read, self.size),
            cancel,
        };
        let file = std::io::BufReader::with_capacity(1 << 18, file);
        let input: Box<dyn Read> = if self.url.ends_with(".gz") {
            Box::new(flate2::read::GzDecoder::new(file))
        } else {
            Box::new(file)
        };
        let unpacked = tar::Archive::new(input).unpack(staging.path());
        cancel.check()?;
        unpacked.map_err(failed)?;
        let top: Vec<PathBuf> = fs::read_dir(staging.path())
            .map_err(failed)?
            .flatten()
            .map(|item| item.path())
            .collect();
        // Some publishers put everything into one folder, others do not.
        let name = if is_executable(&staging.path().join(self.program)) {
            None
        } else {
            let [top] = top.as_slice() else {
                return Err(format!("{} has an unknown layout.", self.name));
            };
            if !is_executable(&top.join(self.program)) {
                return Err(format!("{} has an unknown layout.", self.name));
            }
            top.file_name().and_then(|name| name.to_str())
        };
        let target = folder.join(self.folder());
        // Something incomplete, or it would have been used.
        if fs::symlink_metadata(&target).is_ok() {
            remove_tree(&target).map_err(failed)?;
        }
        staging.commit(name, &target).map_err(failed)?;
        let _ = fs::remove_file(archive);
        Ok(())
    }
}

/// An archive that says how far it was read, and ends when that is cancelled.
struct Watched<'a, P> {
    file: fs::File,
    read: u64,
    progress: P,
    cancel: &'a CancelToken,
}

impl<P: Fn(u64)> Read for Watched<'_, P> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.cancel.check().map_err(std::io::Error::other)?;
        let read = self.file.read(buffer)?;
        self.read += read as u64;
        (self.progress)(self.read);
        Ok(read)
    }
}

/// A download in the question before an install.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Download {
    pub name: &'static str,
    /// Bytes, or 0 when they are not known before.
    pub size: u64,
}

/// What a runtime needs that this computer does not have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    /// Fetched into the launcher's folder.
    pub downloads: Vec<Download>,
    /// Packages of the distribution.
    pub packages: Vec<&'static str>,
    /// Installs the packages. Shown before it runs.
    pub command: Option<String>,
    /// What to do when the launcher cannot install them.
    pub help: Option<String>,
    /// The runtime starts without the packages too.
    pub optional: bool,
    /// Why the system itself has to allow something.
    pub why: Option<&'static str>,
}

const PROFILE_WHY: &str = "Ubuntu lets the game's container start only with this AppArmor profile. It is Ubuntu's own, and newer versions turn it on by themselves.";

/// What is about to happen, which decides what has to be there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// A first install: everything, also what the runtime can do without.
    Install,
    /// An update of what is there.
    Update,
    /// Building the runtime from its source, for the first time or again.
    Build,
    /// Building a mod for a native runtime.
    Mod,
    /// Starting the installation in this folder. Whatever starts today must
    /// not ask for more.
    Play(&'a Path),
}

/// [`Missing`] before it is put into words.
#[derive(Default)]
struct Lack {
    downloads: Vec<&'static Pinned>,
    rust: bool,
    programs: Vec<&'static str>,
    optional: Vec<&'static str>,
}

/// A Proton on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Proton {
    pub name: String,
    pub path: PathBuf,
}

/// The version of a GE-Proton folder: `GE-Proton11-19-x86_64` is 11, 19.
fn ge_version(name: &str) -> Option<(u32, u32)> {
    let mut parts = name.strip_prefix("GE-Proton")?.split(['-', '.']);
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The version and date of a proton-cachyos, from the `version` file:
/// `1797453517 cachyos-11.0-20261204-slr`.
fn cachyos_version(folder: &Path) -> Option<(u32, u32)> {
    let text = fs::read_to_string(folder.join("version")).ok()?;
    let mut parts = text.split("cachyos-").nth(1)?.trim().split('-');
    let major = parts.next()?.split('.').next()?.parse().ok()?;
    Some((major, parts.next()?.parse().ok()?))
}

impl Proton {
    fn at(path: PathBuf) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_owned();
        is_executable(&path.join("proton")).then_some(Self { name, path })
    }

    /// Whether Steam itself keeps it, as it does with Valve's own.
    fn in_steam_library(&self) -> bool {
        self.path
            .parent()
            .is_some_and(|parent| parent.ends_with("steamapps/common"))
    }

    /// Whether it translates all of the game's shaders. Before GE-Proton
    /// 11-16 and the proton-cachyos of 20 November 2026 some of them crash the
    /// graphics driver, and so they do with Valve's numbered versions.
    /// (LarpCity's `linux/common.sh` is where this is known from.)
    fn good(&self) -> bool {
        if self.in_steam_library() {
            return self.name == "Proton - Experimental";
        }
        ge_version(&self.name).is_some_and(|version| version >= (11, 16))
            || self.name.starts_with("proton-cachyos")
                && cachyos_version(&self.path).is_some_and(|version| version >= (11, 20_261_120))
    }

    /// Whether the start scripts of `kind` take it on their own.
    fn taken_by(&self, kind: Kind, nvidia: bool) -> bool {
        let ge = ge_version(&self.name).is_some();
        if self.in_steam_library() {
            return self.name.starts_with("Proton ");
        }
        match kind {
            Kind::VictoryBogdy => {
                ge || self.name.starts_with("Proton-") || self.name.starts_with("Proton ")
            }
            Kind::LarpLinux | Kind::Vodka => {
                let known = ge
                    || self.name.starts_with("proton-cachyos")
                    || self.name.starts_with("proton-") && self.path.starts_with("/usr");
                // They leave out the ones known to crash other drivers.
                known && (nvidia || !self.known_to_crash())
            }
            Kind::Pengvin => false,
        }
    }

    fn known_to_crash(&self) -> bool {
        ge_version(&self.name).is_some_and(|(major, minor)| major == 11 && minor < 16)
            || cachyos_version(&self.path)
                .is_some_and(|(major, date)| major == 11 && date < 20_261_120)
    }
}

/// The Proton builds that Steam, ProtonUp-Qt and the distribution installed,
/// also in Steam's libraries on other disks.
fn protons(home: &Path, shared: &Path) -> Vec<Proton> {
    let steam = [
        ".local/share/Steam",
        ".steam/root",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ];
    let mut roots: Vec<PathBuf> = steam.iter().map(|path| home.join(path)).collect();
    for root in roots.clone() {
        let list = fs::read_to_string(root.join("steamapps/libraryfolders.vdf"));
        // `"path"		"/mnt/games/SteamLibrary"`
        roots.extend(list.unwrap_or_default().lines().filter_map(|line| {
            let path = line.trim().strip_prefix("\"path\"")?.trim();
            Some(PathBuf::from(path.trim_matches('"')))
        }));
    }
    let mut folders: Vec<PathBuf> = roots
        .iter()
        .flat_map(|root| {
            [
                root.join("compatibilitytools.d"),
                root.join("steamapps/common"),
            ]
        })
        .collect();
    folders.push(shared.to_path_buf());
    let mut seen = HashSet::new();
    let mut found = vec![];
    for folder in folders {
        let mut here: Vec<Proton> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|item| Proton::at(item.path()))
            .filter(|proton| seen.insert(storage::canonical_or_given(&proton.path)))
            .collect();
        here.sort_by(|a, b| a.name.cmp(&b.name));
        found.append(&mut here);
    }
    found
}

/// What decides which needs are met, taken from the launcher's state once.
#[derive(Clone, Debug)]
pub struct Computer {
    pub tools: Tools,
    pub home: PathBuf,
    /// Where rustup puts the user's Rust.
    pub cargo: PathBuf,
    pub data: PathBuf,
    pub system: System,
    pub nvidia: bool,
    /// The Proton chosen in Settings.
    pub chosen: Option<PathBuf>,
    /// Where the distribution puts Proton builds for everyone.
    pub shared: PathBuf,
}

pub const SHARED_PROTONS: &str = "/usr/share/steam/compatibilitytools.d";

/// The launcher's folder for programs.
pub fn folder(data: &Path) -> PathBuf {
    data.join(TOOLS)
}

/// The launcher's own Rust, for a computer without rustup.
pub fn rust(data: &Path) -> PathBuf {
    folder(data).join("rust")
}

/// Where the launcher's own programs are found, after everything else.
pub fn programs(data: &Path) -> PathBuf {
    folder(data).join("bin")
}

impl Computer {
    fn folder(&self) -> PathBuf {
        folder(&self.data)
    }

    /// Where a build of PengVIn finds its programs.
    pub fn search(&self) -> Search {
        Search::of(&self.cargo, &self.tools, &rust(&self.data))
    }

    fn own_proton(&self) -> Option<Proton> {
        PROTON.own(&self.folder()).and_then(Proton::at)
    }

    /// The Proton chosen in Settings, while it is there.
    fn chosen(&self) -> Option<Proton> {
        self.chosen.clone().and_then(Proton::at)
    }

    /// Every Proton a runtime can be started with, for Settings.
    pub fn protons(&self) -> Vec<Proton> {
        let mut found = protons(&self.home, &self.shared);
        found.extend(self.own_proton());
        if let Some(chosen) = self.chosen()
            && !found.iter().any(|proton| proton.path == chosen.path)
        {
            found.push(chosen);
        }
        found
    }

    /// The Proton to hand to a runtime of this kind. `None` leaves the choice
    /// to its own script, which knows what suits it best: the launcher's own
    /// one is only for a computer without a suitable one.
    pub fn proton_for(&self, kind: Kind) -> Option<PathBuf> {
        if kind == Kind::Pengvin {
            return None;
        }
        self.chosen()
            .or_else(|| {
                let suits = |proton: &Proton| proton.taken_by(kind, self.nvidia) && proton.good();
                let found = protons(&self.home, &self.shared).iter().any(suits);
                self.own_proton().filter(|_| !found)
            })
            .map(|proton| proton.path)
    }

    /// Whether the runtime is missing a Proton for this step.
    fn lacks_proton(&self, kind: Kind, step: Step) -> bool {
        if self.chosen().is_some() {
            return false;
        }
        let taken: Vec<Proton> = protons(&self.home, &self.shared)
            .into_iter()
            .filter(|proton| proton.taken_by(kind, self.nvidia))
            .collect();
        match step {
            Step::Install | Step::Update | Step::Build | Step::Mod => {
                !taken.iter().any(Proton::good) && !PROTON.is_current(&self.folder())
            }
            Step::Play(root) => {
                // The two places where a user can name one for this runtime.
                let named = root.join("state/proton-path").is_file()
                    || fs::read_to_string(root.join("state/linux.env"))
                        .is_ok_and(|text| text.contains("PROTONPATH"));
                taken.is_empty() && !named && self.own_proton().is_none()
            }
        }
    }

    /// A Proton that brings `cabextract`.
    fn cabextract(&self) -> Option<PathBuf> {
        self.protons()
            .into_iter()
            .map(|proton| proton.path.join(CABEXTRACT))
            .find(|path| is_executable(path))
    }

    /// What `bwrap` lacks to make a container here.
    fn container(&self) -> Vec<&'static str> {
        let bwrap = self.tools.find("bwrap");
        let works = |bwrap: &PathBuf| {
            Command::new(bwrap)
                .args(["--dev-bind", "/", "/", "--", "true"])
                .stdin(Stdio::null())
                .output()
                .is_ok_and(|output| output.status.success())
        };
        let mut lacks = vec![];
        if bwrap.is_none() {
            lacks.push("bwrap");
        }
        if self.system.confined && !self.system.profile && !bwrap.as_ref().is_some_and(works) {
            lacks.push(packages::PROFILE);
        }
        lacks
    }

    fn lack(&self, kind: Kind, step: Step) -> Lack {
        let has = |program: &str| self.tools.find(program).is_some();
        let playing = matches!(step, Step::Play(_));
        let mut lack = Lack::default();
        if kind == Kind::Pengvin {
            lack.programs = self.container();
            if !playing {
                let search = self.search();
                lack.programs.extend(search.missing(match step {
                    Step::Mod => &compile::PROGRAMS,
                    _ => &pengvin_build::PROGRAMS,
                }));
                lack.rust = !search.has_rust();
            }
            return lack;
        }
        let folder = self.folder();
        // Whether a program has to come from the launcher, and is not there or
        // outdated. An outdated one still starts what it started before.
        let own = |pinned: &Pinned, found: Option<PathBuf>| {
            let own = found.as_ref().is_none_or(|path| path.starts_with(&folder));
            let ready = found.is_some() && (playing || pinned.is_current(&folder));
            (own, !ready)
        };
        let (own_umu, lacks_umu) = own(&UMU, self.tools.find(UMU.command()));
        if own_umu {
            if lacks_umu {
                lack.downloads.push(&UMU);
            }
            if !has("python3") {
                lack.programs.push("python3");
            }
            // Its container needs the system's `bwrap` there. A umu-launcher
            // from a package has seen to that itself.
            if self.system.confined {
                lack.programs.extend(self.container());
            }
        }
        if self.lacks_proton(kind, step) {
            lack.downloads.push(&PROTON);
        }
        // Unpacks Microsoft's shader compiler during the first start.
        let unpacked = match step {
            Step::Play(root) => {
                kind != Kind::VictoryBogdy || root.join("app/d3dcompiler_47.dll").is_file()
            }
            _ => false,
        };
        let brought = lack.downloads.contains(&&PROTON) || self.cabextract().is_some();
        if !unpacked && !has("cabextract") && !brought {
            lack.programs.push("cabextract");
        }
        if step == Step::Build {
            let search = self.search();
            for pinned in [&XWIN, &DXC] {
                if let (true, true) = own(pinned, search.find(pinned.command())) {
                    lack.downloads.push(pinned);
                }
            }
            lack.programs.extend(search.missing(&BUILD_PROGRAMS));
            lack.rust = !search.has_rust();
        }
        // Blocks the network, but not where containers are confined: they
        // cannot hold another one. A build only brings it along.
        let asked = step == Step::Install || step == Step::Build && !lack.programs.is_empty();
        if asked && !self.system.confined && !has("bwrap") {
            lack.optional.push("bwrap");
        }
        lack
    }

    /// What this step needs that is not there, or `None`.
    pub fn missing(&self, kind: Kind, step: Step) -> Option<Missing> {
        let lack = self.lack(kind, step);
        let mut downloads: Vec<Download> = lack
            .downloads
            .iter()
            .map(|pinned| Download {
                name: pinned.name,
                size: pinned.size,
            })
            .collect();
        if lack.rust {
            downloads.push(Download {
                name: "Rust",
                size: 0,
            });
        }
        let optional = lack.programs.is_empty();
        let programs = lack.all_programs();
        let command = self.system.command(&programs);
        // Without a way to install it, something optional is no question.
        let packages = if programs.is_empty() || (optional && command.is_none()) {
            vec![]
        } else {
            self.system.packages(&programs)
        };
        if downloads.is_empty() && packages.is_empty() {
            return None;
        }
        Some(Missing {
            downloads,
            help: (!packages.is_empty()).then(|| self.system.by_hand(&programs)),
            optional: optional && !packages.is_empty(),
            packages,
            command,
            why: programs.contains(&packages::PROFILE).then_some(PROFILE_WHY),
        })
    }

    /// Gets what this step needs. `seen` is the command the user was shown
    /// for the packages, if there was one. Packages come first: their password
    /// prompt belongs to the click that asked for it.
    pub fn get(
        &self,
        kind: Kind,
        step: Step,
        id: &str,
        seen: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        let lack = self.lack(kind, step);
        let programs = lack.all_programs();
        if !programs.is_empty() && (seen.is_some() || !lack.programs.is_empty()) {
            report(id, "Installing packages of your system", 0, 0);
            let installed = self
                .system
                .install(&self.tools, &programs, seen.unwrap_or_default());
            // What is only optional does not stop the install.
            if !lack.programs.is_empty() {
                installed?;
            }
        }
        let folder = self.folder();
        if !lack.downloads.is_empty() || lack.rust {
            storage::private_dir(&folder).map_err(|error| error.to_string())?;
        }
        for pinned in &lack.downloads {
            cancel.check()?;
            pinned.fetch(&self.tools, &folder, id, cancel)?;
        }
        if lack.rust {
            self.fetch_rust(id, cancel)?;
        }
        self.link(kind)?;
        if step == Step::Build {
            self.link_clang()?;
        }
        Ok(())
    }

    /// Installs Rust into the launcher's folder. The user's shell and other
    /// programs do not get to see it. The version a source asks for comes
    /// with its build.
    fn fetch_rust(&self, id: &str, cancel: &CancelToken) -> Result<(), String> {
        let download = RUSTUP.download(&self.tools, &self.folder(), id, cancel)?;
        report(id, "Installing Rust", 0, 0);
        // Under any other name it takes itself for one of Rust's programs.
        let installer = self.folder().join("rustup-init");
        fs::rename(download, &installer).map_err(|error| error.to_string())?;
        fs::set_permissions(&installer, fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
        let mut command = Command::new(&installer);
        scrub(&mut command);
        command
            .args(["-y", "--no-modify-path", "--profile", "minimal"])
            .args(["--default-toolchain", "none"])
            // A Rust of the distribution is no reason to stop.
            .env("RUSTUP_INIT_SKIP_PATH_CHECK", "yes")
            .env_remove("RUSTUP_TOOLCHAIN")
            .envs(rust_folders(&rust(&self.data)));
        let log = self.data.join("rustup.log");
        let status = run(command, &log, cancel, |_| {})?;
        let _ = fs::remove_file(installer);
        if status.success() {
            let _ = fs::remove_file(log);
            return Ok(());
        }
        Err(format!("Rust could not be installed.\n{}", tail(&log, 5)))
    }

    /// Puts the launcher's own programs where they are found.
    fn link(&self, kind: Kind) -> Result<(), String> {
        if kind == Kind::Pengvin {
            return Ok(());
        }
        let folder = self.folder();
        let programs = programs(&self.data);
        let failed = |error: std::io::Error| format!("{}: {error}", programs.display());
        for pinned in LINKED {
            let Some(own) = pinned.own(&folder) else {
                continue;
            };
            storage::private_dir(&programs).map_err(failed)?;
            // Relative, so that the data folder can move.
            let to = Path::new("..")
                .join(own.file_name().unwrap_or_default())
                .join(pinned.program);
            link(&programs.join(pinned.command()), &to).map_err(failed)?;
        }
        if self.tools.find("cabextract").is_none()
            && let Some(cabextract) = self.cabextract()
        {
            storage::private_dir(&programs).map_err(failed)?;
            // A copy, because its Proton can go at any time.
            fs::copy(cabextract, programs.join("cabextract")).map_err(failed)?;
        }
        Ok(())
    }

    /// Debian and Ubuntu have clang without its other name, by which it takes
    /// the arguments of Microsoft's compiler.
    fn link_clang(&self) -> Result<(), String> {
        let (name, search) = ("clang-cl", self.search());
        let programs = programs(&self.data);
        let own = programs.join(name);
        if search.find(name).is_some_and(|found| found != own) {
            return Ok(());
        }
        let Some(clang) = search.find("clang") else {
            return Ok(());
        };
        storage::private_dir(&programs)
            .and_then(|()| link(&own, &clang))
            .map_err(|error| format!("{}: {error}", own.display()))
    }

    /// Prepares a start: programs that are there but not where a runtime
    /// looks. Returns the Proton to hand over.
    pub fn ready(&self, kind: Kind) -> Option<PathBuf> {
        // A start that lacks something says so itself.
        let _ = self.link(kind);
        self.proton_for(kind)
    }

    /// Deletes what no installed runtime needs: versions that were replaced,
    /// and everything `uses` does not name.
    pub fn sweep(&self, uses: Uses) {
        let folder = self.folder();
        let programs = programs(&self.data);
        for (pinned, used) in [
            (&UMU, uses.proton),
            (&PROTON, uses.proton),
            (&XWIN, uses.build),
            (&DXC, uses.build),
        ] {
            let keep = pinned.own(&folder).filter(|_| used);
            for version in pinned.versions(&folder) {
                if Some(&version) != keep.as_ref() {
                    let _ = remove_tree(&version);
                }
            }
            if !used {
                let _ = fs::remove_file(programs.join(pinned.command()));
                let _ = fs::remove_file(folder.join(format!(".{}.part", pinned.folder())));
            }
        }
        if !uses.build {
            let _ = fs::remove_file(programs.join("clang-cl"));
        }
        if !uses.proton {
            let _ = remove_tree(&programs);
            let _ = remove_tree(&folder.join(".staging"));
        }
        if !uses.build && !uses.native {
            let _ = remove_tree(&rust(&self.data));
        }
        // Only when nothing is left in it.
        let _ = fs::remove_dir(&folder);
    }
}

/// The programs that are found by their name.
const LINKED: [&Pinned; 3] = [&UMU, &XWIN, &DXC];

/// Makes `at` a link to `to`, whatever it was before.
fn link(at: &Path, to: &Path) -> std::io::Result<()> {
    if fs::read_link(at).is_ok_and(|now| now == to) {
        return Ok(());
    }
    let _ = fs::remove_file(at);
    std::os::unix::fs::symlink(to, at)
}

impl Lack {
    fn all_programs(&self) -> Vec<&'static str> {
        [&self.programs[..], &self.optional[..]].concat()
    }
}

/// What the installed runtimes use of the launcher's own programs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Uses {
    /// One of them runs with Proton.
    pub proton: bool,
    /// One of them was built here, or a build of it left its files.
    pub build: bool,
    /// One of them is a native Linux runtime: PengVIn is built, and so are most
    /// mods for all of them.
    pub native: bool,
}

impl Uses {
    pub fn of(data: &Path, native: bool) -> Self {
        let ids = runtime_install::installed_ids(data);
        let built = |id: &String| {
            runtime_install::installed(data, id).is_some_and(|had| had.built.is_some())
                || runtime_install::has_build_files(data, id)
        };
        Self {
            proton: ids
                .iter()
                .any(|id| runtime_install::installed(data, id).is_some()),
            build: ids.iter().any(built),
            native,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::program;

    /// A computer in a folder: `bin` is its PATH and `home` its home folder.
    struct World {
        folder: tempfile::TempDir,
        computer: Computer,
    }

    impl World {
        fn new(os_release: &str) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let at = |name: &str| folder.path().join(name);
            fs::create_dir_all(at("data")).unwrap();
            let computer = Computer {
                tools: Tools::default()
                    .in_system(at("bin"))
                    .with_own(programs(&at("data"))),
                home: at("home"),
                cargo: at("home/.cargo"),
                data: at("data"),
                system: System::of(os_release, false),
                nvidia: false,
                chosen: None,
                shared: at("shared"),
            };
            Self { folder, computer }
        }

        fn has(&self, programs: &[&str]) {
            for name in programs {
                program(&self.folder.path().join("bin").join(name), "#!/bin/sh\n");
            }
        }

        fn steam(&self, name: &str) -> PathBuf {
            let folder = if name.starts_with("Proton ") {
                "steamapps/common"
            } else {
                "compatibilitytools.d"
            };
            let steam = self.computer.home.join(".local/share/Steam");
            proton(&steam.join(folder).join(name), "")
        }

        /// What is missing, in short.
        fn asks(&self, kind: Kind, step: Step) -> (Vec<&'static str>, Vec<&'static str>) {
            let missing = self.computer.missing(kind, step).unwrap_or_default();
            let downloads = missing.downloads.iter().map(|download| download.name);
            (downloads.collect(), missing.packages)
        }
    }

    fn proton(folder: &Path, version: &str) -> PathBuf {
        program(&folder.join("proton"), "#!/bin/sh\n");
        fs::write(folder.join("version"), version).unwrap();
        folder.to_owned()
    }

    const ARCH: &str = "ID=arch\n";

    #[test]
    fn a_first_install_brings_what_is_not_there() {
        let world = World::new(ARCH);
        let missing = |kind| world.computer.missing(kind, Step::Install);
        let all = missing(Kind::LarpLinux).unwrap();
        assert_eq!(
            all.downloads,
            [
                Download {
                    name: "umu-launcher",
                    size: 430_080
                },
                Download {
                    name: "GE-Proton",
                    size: 599_002_993
                }
            ]
        );
        // GE-Proton brings cabextract.
        assert_eq!(all.packages, ["python", "bubblewrap"]);
        assert_eq!(
            all.command.as_deref(),
            Some("pacman -S --needed --noconfirm python bubblewrap")
        );
        assert!(!all.optional);

        world.has(&["python3"]);
        let all = missing(Kind::LarpLinux).unwrap();
        assert!(all.optional && all.packages == ["bubblewrap"]);
        assert_eq!(
            world.asks(Kind::LarpLinux, Step::Update),
            (vec!["umu-launcher", "GE-Proton"], vec![])
        );

        world.has(&["umu-run", "bwrap"]);
        world.steam("Proton - Experimental");
        assert_eq!(
            world.asks(Kind::VictoryBogdy, Step::Install),
            (vec![], vec!["cabextract"])
        );
        world.has(&["cabextract"]);
        assert_eq!(missing(Kind::VictoryBogdy), None);
        assert_eq!(missing(Kind::LarpLinux), None);
    }

    #[test]
    fn pengvin_needs_its_build_tools_only_to_be_built() {
        let world = World::new("ID=ubuntu\nID_LIKE=debian\n");
        let packages = |step| world.asks(Kind::Pengvin, step).1;
        assert_eq!(
            packages(Step::Update),
            ["bubblewrap", "bash", "git", "gcc", "glslang-tools"]
        );
        assert_eq!(packages(Step::Play(Path::new("/x"))), ["bubblewrap"]);
        world.has(&["bwrap", "bash", "git", "cc", "glslangValidator"]);
        assert!(packages(Step::Update).is_empty());
        assert_eq!(
            world
                .computer
                .missing(Kind::Pengvin, Step::Play(Path::new("/x"))),
            None
        );
    }

    #[test]
    fn a_native_mod_needs_compilers_only_to_be_built() {
        let world = World::new(ARCH);
        let missing = || world.computer.missing(Kind::Pengvin, Step::Mod);
        let all = missing().unwrap();
        assert_eq!(all.packages, ["bubblewrap", "git", "gcc"], "each once");
        assert_eq!(all.downloads[0].name, "Rust");
        assert!(!all.optional);
        world.has(&["bwrap", "git", "cc", "rustup", "cargo"]);
        // Some distributions have the C++ compiler in a package of its own.
        assert_eq!(missing().unwrap().packages, ["gcc"]);
        world.has(&["c++"]);
        assert_eq!(missing(), None);
    }

    #[test]
    fn a_build_from_source_brings_its_tools_and_a_start_does_not() {
        let world = World::new("ID=ubuntu\nID_LIKE=debian\n");
        world.has(&["umu-run", "cabextract", "bwrap"]);
        world.steam("GE-Proton11-16");
        assert_eq!(
            world.asks(Kind::LarpLinux, Step::Build),
            (
                vec!["cargo-xwin", "DirectX Shader Compiler", "Rust"],
                vec!["git", "gcc", "clang", "lld", "llvm"]
            )
        );
        assert_eq!(world.computer.missing(Kind::LarpLinux, Step::Update), None);

        // What the user or the distribution installed is used.
        world.has(&["git", "cc", "clang", "lld-link", "llvm-lib"]);
        world.has(&["cargo-xwin", "dxc", "rustup", "cargo"]);
        assert_eq!(world.computer.missing(Kind::LarpLinux, Step::Build), None);

        // Debian's clang has no `clang-cl`.
        world.computer.link_clang().unwrap();
        let own = programs(&world.computer.data).join("clang-cl");
        let bin = world.folder.path().join("bin");
        assert_eq!(fs::read_link(&own).unwrap(), bin.join("clang"));
        fs::remove_file(&own).unwrap();
        world.has(&["clang-cl"]);
        world.computer.link_clang().unwrap();
        assert!(!own.exists());
    }

    /// Ubuntu 24.04. Without this, umu-launcher ends with "setting up uid map:
    /// Permission denied" there.
    #[test]
    fn a_system_that_confines_containers_needs_bubblewrap_and_its_profile() {
        let mut world = World::new("ID=ubuntu\nID_LIKE=debian\n");
        world.has(&["python3", "cabextract"]);
        world.steam("GE-Proton11-16");
        world.computer.system.confined = true;
        let play = Step::Play(Path::new("/x"));
        let both = (
            vec!["umu-launcher"],
            vec!["bubblewrap", "apparmor-profiles"],
        );
        assert_eq!(world.asks(Kind::LarpLinux, Step::Install), both);
        assert_eq!(world.asks(Kind::LarpLinux, play), both);
        assert_eq!(world.asks(Kind::Pengvin, play).1, both.1);
        let missing = world.computer.missing(Kind::LarpLinux, play).unwrap();
        assert!(!missing.optional && missing.why.is_some());

        // Newer versions have the profile, and then bubblewrap is enough.
        world.computer.system.profile = true;
        assert_eq!(world.asks(Kind::Pengvin, play).1, ["bubblewrap"]);
        world.computer.system.profile = false;

        let bwrap = world.folder.path().join("bin/bwrap");
        program(&bwrap, "#!/bin/sh\nexit 1\n");
        assert_eq!(world.asks(Kind::Pengvin, play).1, ["apparmor-profiles"]);
        // The user has allowed it in another way.
        world.has(&["bwrap"]);
        assert_eq!(world.computer.missing(Kind::Pengvin, play), None);

        // A umu-launcher from a package brings the profile along.
        fs::remove_file(bwrap).unwrap();
        world.has(&["umu-run"]);
        assert_eq!(world.computer.missing(Kind::LarpLinux, Step::Install), None);
    }

    /// Nobody can be helped with a package the launcher cannot install and the
    /// runtime does not need.
    #[test]
    fn an_optional_package_is_not_mentioned_where_it_cannot_be_installed() {
        for os_release in ["ID=nixos\n", "ID=steamos\nID_LIKE=arch\n"] {
            let world = World::new(os_release);
            world.has(&["umu-run", "cabextract"]);
            world.steam("GE-Proton11-16");
            assert_eq!(world.computer.missing(Kind::LarpLinux, Step::Install), None);
            fs::remove_file(world.folder.path().join("bin/umu-run")).unwrap();
            let missing = world.computer.missing(Kind::LarpLinux, Step::Install);
            let missing = missing.unwrap();
            assert_eq!(missing.command, None);
            assert!(!missing.optional && missing.help.is_some());
        }
    }

    #[test]
    fn a_runtime_that_starts_today_asks_for_nothing() {
        let world = World::new(ARCH);
        let root = world.folder.path().join("runtime");
        fs::create_dir_all(root.join("app")).unwrap();
        fs::create_dir_all(root.join("state")).unwrap();
        let play = Step::Play(&root);
        assert_eq!(
            world.asks(Kind::LarpLinux, play),
            (vec!["umu-launcher", "GE-Proton"], vec!["python"])
        );
        world.has(&["umu-run"]);
        // Its script takes this one, although a new install would get better.
        world.steam("Proton 10.0");
        assert_eq!(world.asks(Kind::LarpLinux, play), (vec![], vec![]));
        assert_eq!(world.asks(Kind::LarpLinux, Step::Update).0, ["GE-Proton"]);
        assert_eq!(world.computer.proton_for(Kind::LarpLinux), None);
        // Bogdy's own setup stops without it.
        assert_eq!(world.asks(Kind::VictoryBogdy, play).1, ["cabextract"]);
        fs::write(root.join("app/d3dcompiler_47.dll"), "").unwrap();
        assert_eq!(world.computer.missing(Kind::VictoryBogdy, play), None);

        // A Proton the user named for this runtime.
        fs::remove_dir_all(&world.computer.home).unwrap();
        assert_eq!(world.asks(Kind::LarpLinux, play).0, ["GE-Proton"]);
        for name in ["proton-path", "linux.env"] {
            let file = root.join("state").join(name);
            fs::write(&file, "PROTONPATH=/opt/proton\n").unwrap();
            assert_eq!(world.computer.missing(Kind::LarpLinux, play), None);
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn a_proton_counts_when_it_runs_the_game_and_the_runtime_takes_it() {
        let folder = tempfile::tempdir().unwrap();
        // Good, LarpCity on AMD, LarpCity on NVIDIA, Bogdy.
        for (place, version, expected) in [
            ("c.d/GE-Proton11-19-x86_64", "", [true, true, true, true]),
            ("c.d/GE-Proton11-16", "", [true, true, true, true]),
            ("c.d/GE-Proton12-1", "", [true, true, true, true]),
            ("c.d/GE-Proton11-6-x86_64", "", [false, false, true, true]),
            ("c.d/GE-Proton10-34", "", [false, true, true, true]),
            (
                "c.d/proton-cachyos-slr",
                "1797453517 cachyos-11.0-20261204-slr\n",
                [true, true, true, false],
            ),
            (
                "c.d/proton-cachyos",
                "1 cachyos-11.0-20261015-slr\n",
                [false, false, true, false],
            ),
            (
                "steamapps/common/Proton - Experimental",
                "",
                [true, true, true, true],
            ),
            (
                "steamapps/common/Proton 11.0",
                "",
                [false, true, true, true],
            ),
            ("c.d/luxtorpeda", "", [false, false, false, false]),
        ] {
            let it = Proton::at(proton(&folder.path().join(place), version)).unwrap();
            let found = [
                it.good(),
                it.taken_by(Kind::LarpLinux, false),
                it.taken_by(Kind::LarpLinux, true),
                it.taken_by(Kind::VictoryBogdy, false),
            ];
            assert_eq!(found, expected, "{place}");
        }
        assert_eq!(Proton::at(folder.path().join("c.d")), None);
    }

    #[test]
    fn protons_are_found_once_in_steam_its_libraries_and_the_system() {
        let world = World::new(ARCH);
        let found = || {
            let protons = world.computer.protons().into_iter();
            protons.map(|proton| proton.name).collect::<Vec<_>>()
        };
        assert!(found().is_empty());
        world.steam("GE-Proton11-16");
        world.steam("Proton 10.0");
        let steam = world.computer.home.join(".local/share/Steam");
        // `~/.steam/root` is a link to it.
        fs::create_dir_all(world.computer.home.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&steam, world.computer.home.join(".steam/root")).unwrap();
        let library = world.folder.path().join("disk/SteamLibrary");
        proton(&library.join("steamapps/common/Proton - Experimental"), "");
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
                library.display()
            ),
        )
        .unwrap();
        proton(&world.computer.shared.join("proton-cachyos-slr"), "");
        assert_eq!(
            found(),
            [
                "GE-Proton11-16",
                "Proton 10.0",
                "Proton - Experimental",
                "proton-cachyos-slr"
            ]
        );
    }

    #[test]
    fn the_own_proton_is_used_when_no_other_suits_or_when_it_was_chosen() {
        let mut world = World::new(ARCH);
        let own = proton(&world.computer.folder().join("GE-Proton11-19"), "");
        let used = |world: &World| world.computer.proton_for(Kind::LarpLinux);
        assert_eq!(used(&world), Some(own.clone()));
        world.steam("GE-Proton11-6");
        assert_eq!(used(&world), Some(own.clone()), "it would crash");
        world.steam("GE-Proton11-17");
        assert_eq!(used(&world), None, "its script finds that one");
        assert_eq!(world.computer.proton_for(Kind::Pengvin), None);

        world.computer.chosen = Some(own.clone());
        assert_eq!(used(&world), Some(own));
        world.computer.chosen = Some("/gone".into());
        assert_eq!(used(&world), None);
    }

    /// An archive as the publishers make them, and a curl that serves it.
    fn published(world: &mut World, bytes: &[u8]) -> Pinned {
        let served = world.folder.path().join("served");
        fs::write(&served, bytes).unwrap();
        let curl = world.folder.path().join("curl");
        // Goes on after what is there, and stops half way while `slow` exists.
        program(
            &curl,
            &format!(
                r#"#!/bin/sh
PATH=/usr/bin:/bin
while [ $# -gt 1 ]; do
    if [ "$1" = --output ]; then out="$2"; fi
    if [ "$1" = --continue-at ]; then go_on="$2"; fi
    shift
done
[ "$go_on" = - ] || exit 2
have=0
if [ -f "$out" ]; then have="$(wc -c <"$out")"; fi
if [ -e '{0}.slow' ]; then
    head -c 100 '{0}' >"$out"
    echo 'curl: (28) Operation timed out' >&2
    exit 28
fi
tail -c "+$((have + 1))" '{0}' >>"$out"
"#,
                served.display()
            ),
        );
        world.computer.tools = Tools::new([("curl".to_owned(), curl)].into())
            .in_system(world.folder.path().join("bin"))
            .with_own(programs(&world.computer.data));
        Pinned {
            url: "https://example.org/umu.tar.gz",
            size: bytes.len() as u64,
            sha256: sha256_file(&served).unwrap().leak(),
            ..UMU
        }
    }

    fn package(top: &str) -> Vec<u8> {
        let mut package = tar::Builder::new(flate2::write::GzEncoder::new(
            vec![],
            flate2::Compression::default(),
        ));
        let mut add = |path: &str, text: &str| {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o755);
            package
                .append_data(&mut header, path, text.as_bytes())
                .unwrap();
        };
        add(&format!("{top}umu-run"), "#!/bin/sh\necho it runs\n");
        add(&format!("{top}more/file"), "text");
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_size(0);
        package
            .append_link(&mut link, format!("{top}umu_run.py"), "umu-run")
            .unwrap();
        package.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_download_goes_on_where_it_stopped_and_is_then_found() {
        let mut world = World::new(ARCH);
        let pinned = published(&mut world, &package("umu/"));
        let folder = world.computer.folder();
        fs::create_dir_all(&folder).unwrap();
        let cancel = CancelToken::new();
        let fetch = |world: &World| pinned.fetch(&world.computer.tools, &folder, "x", &cancel);

        let slow = world.folder.path().join("served.slow");
        fs::write(&slow, "").unwrap();
        let error = fetch(&world).unwrap_err();
        assert!(
            error.contains("timed out") && error.contains("kept"),
            "{error}"
        );
        let part = folder.join(".umu-launcher-1.4.4.part");
        assert_eq!(fs::metadata(&part).unwrap().len(), 100);
        assert_eq!(pinned.own(&folder), None);

        fs::remove_file(slow).unwrap();
        fetch(&world).unwrap();
        assert!(!part.exists());
        assert_eq!(fs::read_dir(folder.join(".staging")).unwrap().count(), 0);

        world.computer.link(Kind::LarpLinux).unwrap();
        let umu = world.computer.tools.find("umu-run").unwrap();
        assert_eq!(umu, folder.join("bin/umu-run"));
        let said = Command::new(umu).output().unwrap();
        assert_eq!(said.stdout, b"it runs\n");
        // The links hold when the data folder moves.
        let moved = world.folder.path().join("moved");
        fs::rename(&world.computer.data, &moved).unwrap();
        assert!(is_executable(&programs(&moved).join("umu-run")));
    }

    #[test]
    fn an_archive_without_a_folder_of_its_own_is_unpacked_into_one() {
        let mut world = World::new(ARCH);
        let pinned = published(&mut world, &package("./"));
        let folder = world.computer.folder();
        fs::create_dir_all(&folder).unwrap();
        pinned
            .fetch(&world.computer.tools, &folder, "x", &CancelToken::new())
            .unwrap();
        assert_eq!(pinned.own(&folder), Some(folder.join("umu-launcher-1.4.4")));
        assert!(folder.join("umu-launcher-1.4.4/more/file").is_file());
    }

    #[test]
    fn another_file_than_the_known_one_is_never_used() {
        let mut world = World::new(ARCH);
        let pinned = published(&mut world, &package("umu/"));
        let folder = world.computer.folder();
        fs::create_dir_all(&folder).unwrap();
        let cancel = CancelToken::new();
        let wrong = Pinned {
            sha256: UMU.sha256,
            ..pinned
        };
        let error = wrong.fetch(&world.computer.tools, &folder, "x", &cancel);
        assert!(error.unwrap_err().contains("not the file Pierhead knows"));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn a_first_install_gets_the_packages_that_were_shown() {
        let mut world = World::new(ARCH);
        world.has(&["umu-run", "cabextract"]);
        world.steam("GE-Proton11-16");
        let pkexec = world.folder.path().join("pkexec");
        let get = |world: &World, step, seen: Option<&str>| {
            let cancel = CancelToken::new();
            let computer = &world.computer;
            computer.get(Kind::LarpLinux, step, "x", seen, &cancel)
        };
        let prompt = |world: &mut World, script: &str| {
            program(&pkexec, script);
            world.computer.tools = Tools::new([("pkexec".to_owned(), pkexec.clone())].into())
                .in_system(world.folder.path().join("bin"));
        };
        let shown = "pacman -S --needed --noconfirm bubblewrap";
        let bwrap = world.folder.path().join("bin/bwrap");
        // Closing the prompt leaves out what the runtime can do without.
        prompt(&mut world, "#!/bin/sh\nexit 126\n");
        get(&world, Step::Install, Some(shown)).unwrap();
        // Nobody was asked.
        prompt(
            &mut world,
            &format!("#!/bin/sh\necho >{}\n", bwrap.display()),
        );
        get(&world, Step::Install, None).unwrap();
        assert!(!bwrap.exists());
        get(&world, Step::Install, Some(shown)).unwrap();
        assert!(bwrap.exists());

        // What it needs is another matter.
        fs::remove_file(world.folder.path().join("bin/umu-run")).unwrap();
        for (seen, reason) in [
            (None, "Look at it again"),
            (Some(shown), "Look at it again"),
        ] {
            let error = get(&world, Step::Install, seen).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        assert!(!world.computer.folder().exists());
    }

    #[test]
    fn programs_go_with_the_last_runtime_that_needs_them() {
        let world = World::new(ARCH);
        let folder = world.computer.folder();
        let names = || {
            let mut names: Vec<String> = fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .map(|item| item.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        for version in ["umu-launcher-1.4.3", "umu-launcher-1.4.4"] {
            program(&folder.join(version).join("umu-run"), "#!/bin/sh\n");
        }
        proton(&folder.join("GE-Proton11-17"), "");
        program(&folder.join("rust/cargo/bin/rustup"), "#!/bin/sh\n");
        world.computer.link(Kind::LarpLinux).unwrap();

        // The older Proton is the only one, so it stays until it is replaced.
        let all = Uses {
            proton: true,
            build: true,
            native: true,
        };
        world.computer.sweep(all);
        assert_eq!(
            names(),
            ["GE-Proton11-17", "bin", "rust", "umu-launcher-1.4.4"]
        );
        // Built from source, a runtime needs what builds it as well.
        for tool in ["cargo-xwin-0.25.0/cargo-xwin", "dxc-1.10.2611/bin/dxc"] {
            program(&folder.join(tool), "#!/bin/sh\n");
        }
        world.computer.link(Kind::LarpLinux).unwrap();
        world.computer.sweep(all);
        assert_eq!(names().len(), 6);
        let programs = programs(&world.computer.data);
        assert!(is_executable(&programs.join("dxc")));
        world.computer.sweep(Uses {
            build: false,
            native: false,
            ..all
        });
        assert_eq!(names(), ["GE-Proton11-17", "bin", "umu-launcher-1.4.4"]);
        let left: Vec<_> = fs::read_dir(&programs).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "only umu-run");

        program(&folder.join("rust/cargo/bin/rustup"), "#!/bin/sh\n");
        world.computer.sweep(Uses {
            native: true,
            ..Uses::default()
        });
        assert_eq!(names(), ["rust"]);
        world.computer.sweep(Uses::default());
        assert!(!folder.exists());
    }

    /// The real downloads, into the empty folder `VI_TEST_TOOLS_HOME`. 600 MB.
    #[test]
    #[ignore = "downloads umu-launcher, GE-Proton and Rust; set VI_TEST_TOOLS_HOME"]
    fn live_tools_are_downloaded_and_run() {
        let data = PathBuf::from(std::env::var("VI_TEST_TOOLS_HOME").unwrap());
        let world = World::new(ARCH);
        let computer = Computer {
            tools: Tools::default().with_own(programs(&data)),
            data: data.clone(),
            ..world.computer.clone()
        };
        let cancel = CancelToken::new();
        let _slot = runtime_install::Slot::claim("x").unwrap();
        fs::create_dir_all(computer.folder()).unwrap();
        for pinned in [&UMU, &PROTON] {
            let begun = std::time::Instant::now();
            pinned
                .fetch(&computer.tools, &computer.folder(), "x", &cancel)
                .unwrap();
            println!("{} after {:?}", pinned.name, begun.elapsed());
        }
        computer.fetch_rust("x", &cancel).unwrap();
        computer.link(Kind::LarpLinux).unwrap();
        assert!(is_executable(&rust(&data).join("cargo/bin/cargo")));
        let umu = Command::new(programs(&data).join("umu-run"))
            .arg("--version")
            .output()
            .unwrap();
        println!("{umu:?}");
        assert!(umu.status.success());
    }

    /// Runs LarpCity's own setup with nothing but the launcher's programs, on
    /// a computer without them: `VI_TEST_TOOLS_HOME` holds an installed
    /// `runtimes/larpcity`. Runs its scripts and Proton, so use a sandbox. The
    /// game is not started.
    #[test]
    #[ignore = "runs LarpCity's setup; set VI_TEST_TOOLS_HOME in a sandbox without umu"]
    fn live_larpcity_is_set_up_with_the_launchers_programs() {
        let data = PathBuf::from(std::env::var("VI_TEST_TOOLS_HOME").unwrap());
        let root = runtime_install::root(&data, "larpcity");
        let computer = Computer {
            tools: Tools::default().with_own(programs(&data)),
            home: std::env::var("HOME").unwrap().into(),
            cargo: crate::build_tools::cargo_home(Path::new(&std::env::var("HOME").unwrap())),
            data,
            system: System::current(),
            nvidia: false,
            chosen: None,
            shared: SHARED_PROTONS.into(),
        };
        let (kind, play) = (Kind::LarpLinux, Step::Play(&root));
        println!("missing: {:?}", computer.missing(kind, play));
        assert!(computer.tools.find("umu-run").is_none(), "not a sandbox");
        let _slot = runtime_install::Slot::claim("larpcity").unwrap();
        computer
            .get(kind, play, "larpcity", None, &CancelToken::new())
            .unwrap();
        assert_eq!(computer.missing(kind, play), None);
        let proton = computer.ready(kind).unwrap();
        println!("{} {:?}", proton.display(), computer.tools.path_env());

        let entry = runtime_install::installed_entry(&computer.data, "larpcity").unwrap();
        let release = runtime_install::installed(&computer.data, "larpcity").unwrap();
        runtime_install::renew(&computer.data, &entry, &release.release()).unwrap();
        let wrapper = fs::read_to_string(root.join(runtime_install::WRAPPER)).unwrap();
        let start = "\noffline bash";
        assert_eq!(wrapper.matches(start).count(), 1);
        let copy = computer.home.join("setup-only.sh");
        fs::write(&copy, wrapper.replace(start, "\necho READY: bash")).unwrap();
        let game = computer.home.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("game_scarlett_master.exe"), "").unwrap();
        let begun = std::time::Instant::now();
        let status = Command::new("bash")
            .arg(copy)
            .arg("play")
            .arg(game)
            .env_clear()
            .env("PATH", computer.tools.path_env())
            .env("LC_ALL", "C.UTF-8")
            .env("HOME", &computer.home)
            .env("XDG_RUNTIME_DIR", std::env::var("XDG_RUNTIME_DIR").unwrap())
            .env("VI_INSTALLATION_ROOT", &root)
            .env(PROTON_ENV, proton)
            .status()
            .unwrap();
        println!("{status} after {:?}", begun.elapsed());
        assert!(status.success() && root.join("state/.setup-done").is_file());
    }
}
