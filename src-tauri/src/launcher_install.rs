//! Installs a newer launcher.
//!
//! One click does what the release page asks for by hand: it downloads the file
//! for this kind of installation, checks it and puts it in place. The file has
//! to be named, with its digest, in the release's `SHA256SUMS`, and that list
//! has to carry the signature of the key below. The key that signs is not on
//! GitHub, so a file that somebody else puts into a release is refused.
//!
//! An AppImage is replaced where it is, after the new one started once, and the
//! old one is kept. A package goes through pacman, behind the system's password
//! prompt. Any other installation gets the command for a terminal.

use crate::cancel::CancelToken;
use crate::launcher_update::{Asset, OFFICIAL_REPO, Release};
use crate::runtime_install::{curl, fetch_file, network_reason, report, sha256_file, sum_for};
use crate::tools::Tools;
use crate::{packages, storage};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Serialize;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The install slot and the progress of an update go by this name.
pub const SLOT: &str = "Pierhead";
/// Where downloads and the replaced AppImage are, in the data folder.
const FOLDER: &str = "launcher-update";
const PREVIOUS: &str = "previous.AppImage";
const SUMS: &str = "SHA256SUMS";
/// `packaging/release-key.pem`, which `scripts/sign-release.sh` belongs to.
const RELEASE_KEY: [u8; 32] = [
    0xcf, 0x4d, 0x07, 0x18, 0x13, 0xa7, 0x48, 0x4a, 0x59, 0x04, 0xe5, 0xf6, 0xa4, 0x81, 0x05, 0xb3,
    0xef, 0xbb, 0xbc, 0x5c, 0x06, 0xf5, 0xfa, 0x75, 0x94, 0xed, 0x05, 0xc3, 0xde, 0x32, 0xff, 0x0e,
];

/// How this launcher was installed, which decides how it is updated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The one file it runs from.
    AppImage(PathBuf),
    /// The package from the release page, installed by pacman.
    Pacman,
    /// Built from source, or installed by something else.
    Other,
}

impl Kind {
    /// Looked up once: after an update, the running program is no longer the
    /// one on the disk.
    pub fn current(tools: &Tools) -> &'static Self {
        static KIND: OnceLock<Kind> = OnceLock::new();
        KIND.get_or_init(|| {
            let program = std::env::current_exe().unwrap_or_default();
            Self::of(
                std::env::var_os("APPIMAGE").as_deref(),
                std::env::var_os("APPDIR").as_deref(),
                &program,
                || pacman_owner(tools, &program).as_deref() == Some(env!("CARGO_PKG_NAME")),
            )
        })
    }

    /// `APPIMAGE` alone is not enough: a launcher that another AppImage
    /// started has that one's.
    fn of(
        image: Option<&OsStr>,
        mounted: Option<&OsStr>,
        program: &Path,
        packaged: impl Fn() -> bool,
    ) -> Self {
        if !cfg!(target_arch = "x86_64") {
            return Self::Other;
        }
        if let (Some(image), Some(mounted)) = (image, mounted)
            && !mounted.is_empty()
            && program.starts_with(mounted)
            && let Ok(image) = Path::new(image).canonicalize()
            && image.is_file()
        {
            return Self::AppImage(image);
        }
        if packaged() {
            Self::Pacman
        } else {
            Self::Other
        }
    }

    /// The release's file for this installation. The name has to say the
    /// release's own version, so that no older file passes for it.
    fn asset<'a>(&self, release: &'a Release) -> Option<&'a Asset> {
        release.assets.iter().find(|asset| match self {
            Self::AppImage(_) => asset
                .name
                .strip_suffix("-x86_64.AppImage")
                .is_some_and(|rest| rest.ends_with(&format!("-{}", release.version))),
            // makepkg allows no hyphen in a version.
            Self::Pacman => asset
                .name
                .strip_suffix("-x86_64.pkg.tar.zst")
                .and_then(|rest| rest.rsplit_once('-'))
                .is_some_and(|(rest, build)| {
                    build.bytes().all(|byte| byte.is_ascii_digit())
                        && rest.ends_with(&format!("-{}", release.version.replace('-', "_")))
                }),
            Self::Other => false,
        })
    }

    /// The command that installs the newest release from a terminal.
    pub fn command(&self) -> String {
        let script = format!(
            "curl -fsSL https://raw.githubusercontent.com/{OFFICIAL_REPO}/master/install.sh | sh"
        );
        match self {
            Self::AppImage(path) => {
                let path = path.to_string_lossy().replace('\'', r"'\''");
                format!("{script} -s -- '{path}'")
            }
            _ => script,
        }
    }
}

/// What starts this launcher the next time: the AppImage, or the program.
pub fn program(tools: &Tools) -> PathBuf {
    if let Kind::AppImage(image) = Kind::current(tools) {
        return image.clone();
    }
    // An update that replaced the running program leaves this behind its name.
    const DELETED: &str = " (deleted)";
    let program = std::env::current_exe().unwrap_or_default();
    match program.to_str().and_then(|path| path.strip_suffix(DELETED)) {
        Some(path) => PathBuf::from(path),
        None => program,
    }
}

/// The package that `program` belongs to.
fn pacman_owner(tools: &Tools, program: &Path) -> Option<String> {
    let output = Command::new(tools.find("pacman")?)
        .arg("-Qqo")
        .arg(program)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The version that is in place and waits for a restart.
static READY: Mutex<Option<String>> = Mutex::new(None);

/// What the Updates page has to know about installing.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// `appImage`, `pacman` or `other`.
    pub kind: &'static str,
    /// The command for a terminal.
    pub command: String,
    /// The installed version that a restart brings.
    pub ready: Option<String>,
    /// The AppImage the last update replaced.
    pub previous: Option<PathBuf>,
}

pub fn view(tools: &Tools, data: &Path) -> View {
    let kind = Kind::current(tools);
    let previous = data.join(FOLDER).join(PREVIOUS);
    View {
        kind: match kind {
            Kind::AppImage(_) => "appImage",
            Kind::Pacman => "pacman",
            Kind::Other => "other",
        },
        command: kind.command(),
        ready: READY.lock().ok().and_then(|ready| ready.clone()),
        previous: (matches!(kind, Kind::AppImage(_)) && previous.is_file()).then_some(previous),
    }
}

/// Downloads `release`, checks it and puts it in place of this launcher. The
/// caller holds the install slot under [`SLOT`].
pub fn install(
    tools: &Tools,
    data: &Path,
    kind: &Kind,
    release: &Release,
    cancel: &CancelToken,
) -> Result<(), String> {
    install_signed(tools, data, kind, release, cancel, &RELEASE_KEY)?;
    if let Ok(mut ready) = READY.lock() {
        *ready = Some(release.version.clone());
    }
    Ok(())
}

fn install_signed(
    tools: &Tools,
    data: &Path,
    kind: &Kind,
    release: &Release,
    cancel: &CancelToken,
    key: &[u8; 32],
) -> Result<(), String> {
    let asset = kind.asset(release).ok_or_else(|| {
        format!(
            "Version {} has no file for this kind of installation. Look at its release page.",
            release.version
        )
    })?;
    // Known before 85 MB are downloaded for nothing.
    if let Kind::AppImage(image) = kind {
        writable(image)?;
    }
    report(SLOT, "Checking the signature", 0, 0);
    let digest = signed_digest(tools, release, &asset.name, key)?;
    cancel.check()?;

    let folder = data.join(FOLDER);
    storage::private_dir(&folder).map_err(|error| error.to_string())?;
    let file = folder.join(&asset.name);
    sweep(&folder, &file);
    fetch_file(
        tools,
        &asset.url,
        asset.size,
        &file,
        cancel,
        |received| report(SLOT, "Downloading", received, asset.size),
        |stderr| {
            format!(
                "Could not download the update: {} Nothing was changed.",
                network_reason("github.com", stderr)
            )
        },
    )?;
    if sha256_file(&file)? != digest {
        let _ = fs::remove_file(&file);
        return Err(
            "The download does not match its signed checksum, so it was deleted. Nothing was changed. Try again."
                .into(),
        );
    }
    cancel.check()?;

    report(SLOT, "Installing", 0, 0);
    match kind {
        Kind::AppImage(image) => {
            replace(&file, image, &folder.join(PREVIOUS), &release.version)?;
        }
        Kind::Pacman => packages::install_file(tools, &file, &asset.name, &digest)?,
        Kind::Other => unreachable!("no file was found for it"),
    }
    let _ = fs::remove_file(&file);
    Ok(())
}

/// Removes what earlier updates left behind, except the kept AppImage and the
/// started download of this one.
fn sweep(folder: &Path, download: &Path) {
    for item in fs::read_dir(folder).into_iter().flatten().flatten() {
        if item.path() != download && item.file_name() != PREVIOUS {
            let _ = fs::remove_file(item.path());
        }
    }
}

/// The digest of `name` from the release's signed list.
fn signed_digest(
    tools: &Tools,
    release: &Release,
    name: &str,
    key: &[u8; 32],
) -> Result<String, String> {
    let sums = small_file(tools, release, SUMS)?;
    let signature = small_file(tools, release, &format!("{SUMS}.sig"))?;
    let signed = VerifyingKey::from_bytes(key).is_ok_and(|key| {
        Signature::from_slice(&signature)
            .is_ok_and(|signature| key.verify_strict(&sums, &signature).is_ok())
    });
    if !signed {
        return Err(
            "The release is not signed with Pierhead's key, so it was not installed. Nothing was changed."
                .into(),
        );
    }
    sum_for(&String::from_utf8_lossy(&sums), name)
        .ok_or_else(|| format!("The signed list does not name {name}, so it was not installed."))
}

fn small_file(tools: &Tools, release: &Release, name: &str) -> Result<Vec<u8>, String> {
    let output = curl(tools, "Updating Pierhead")?
        .args(["--max-time", "30", "--max-filesize", "65536"])
        .arg(format!(
            "https://github.com/{OFFICIAL_REPO}/releases/download/{}/{name}",
            release.tag
        ))
        .output()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(if stderr.contains("returned error: 404") {
        format!("The release has no {name}, so it cannot be checked. Nothing was changed.")
    } else {
        format!(
            "Could not check the update: {} Nothing was changed.",
            network_reason("github.com", &stderr)
        )
    })
}

/// The name next to `image` that the new file has until it takes its place.
fn staged(image: &Path) -> PathBuf {
    let name = image.file_name().unwrap_or_default().to_string_lossy();
    image.with_file_name(format!(".{name}.new"))
}

fn writable(image: &Path) -> Result<(), String> {
    let staged = staged(image);
    fs::File::create(&staged)
        .map(|_| {
            let _ = fs::remove_file(&staged);
        })
        .map_err(|error| {
            format!(
                "Pierhead cannot write to {}: {error}. Move the AppImage to a folder of your own, for example Applications in your home folder, and start it from there.",
                image.parent().unwrap_or(image).display()
            )
        })
}

/// Puts `new` in the place of `image` and keeps the replaced file as `previous`.
/// Until the last step, `image` is untouched.
fn replace(new: &Path, image: &Path, previous: &Path, version: &str) -> Result<(), String> {
    let staged = staged(image);
    let result = (|| {
        let failed = |error: std::io::Error| format!("The update could not be installed: {error}");
        fs::copy(new, &staged).map_err(failed)?;
        let mode = fs::metadata(image).map_err(failed)?.permissions().mode();
        fs::set_permissions(&staged, fs::Permissions::from_mode(mode | 0o500)).map_err(failed)?;
        fs::File::open(&staged)
            .and_then(|file| file.sync_all())
            .map_err(failed)?;
        starts(&staged, version)?;
        let _ = fs::remove_file(previous);
        // A second name for the same file where the disk is the same one.
        fs::hard_link(image, previous)
            .or_else(|_| fs::copy(image, previous).map(|_| ()))
            .map_err(failed)?;
        fs::rename(&staged, image).map_err(failed)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

/// Whether the new launcher runs on this computer: it has to say its version.
fn starts(program: &Path, version: &str) -> Result<(), String> {
    let refused = |reason: &str| {
        format!(
            "Version {version} does not start on this computer ({reason}), so the installed one stays."
        )
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut child = loop {
        let mut command = Command::new(program);
        outside_image(&mut command);
        match command
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => break child,
            // Another thread started a program while the file was written, and
            // that one has not let go of it yet.
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(refused(&error.to_string())),
        }
    };
    while child
        .try_wait()
        .map_err(|error| error.to_string())?
        .is_none()
    {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(refused("no answer"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let said = String::from_utf8_lossy(&output.stdout);
    if output.status.success() && said.split_whitespace().last() == Some(version) {
        Ok(())
    } else {
        Err(refused("it did not say its version"))
    }
}

/// Starts the installed launcher as soon as this process has ended, which is
/// up to the caller.
pub fn restart(kind: &Kind) -> Result<(), String> {
    let program = match kind {
        Kind::AppImage(image) => image.clone(),
        Kind::Pacman => Path::new("/usr/bin").join(env!("CARGO_PKG_NAME")),
        Kind::Other => return Err("Close Pierhead and start it again.".into()),
    };
    after_exit(&program, std::process::id())
}

/// The new launcher needs the lock that the old one holds until its end.
fn after_exit(program: &Path, process: u32) -> Result<(), String> {
    const WAIT: &str = r#"n=0
while kill -0 "$1" 2>/dev/null && [ "$n" -lt 200 ]; do sleep 0.1; n=$((n + 1)); done
exec "$2""#;
    let mut command = Command::new("/bin/sh");
    outside_image(&mut command);
    command
        .args(["-c", WAIT, "sh", &process.to_string()])
        .arg(program)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not restart ({error}). Close Pierhead and start it again."))
}

/// Takes the folders of the AppImage this launcher runs from out of a child's
/// environment: they are gone once the launcher has ended.
fn outside_image(command: &mut Command) {
    let Some(mounted) = std::env::var_os("APPDIR").filter(|folder| !folder.is_empty()) else {
        return;
    };
    for (key, value) in std::env::vars_os() {
        match without(&value, Path::new(&mounted)) {
            Some(rest) if rest == value => {}
            Some(rest) => {
                command.env(key, rest);
            }
            None => {
                command.env_remove(key);
            }
        }
    }
    command.env_remove("APPIMAGE").env_remove("APPDIR");
}

/// A list of paths without those in `folder`. Nothing is left when all were.
fn without(value: &OsStr, folder: &Path) -> Option<OsString> {
    let inside = |path: &PathBuf| path.starts_with(folder);
    let paths: Vec<PathBuf> = std::env::split_paths(value).collect();
    if !paths.iter().any(inside) {
        return Some(value.to_owned());
    }
    let rest: Vec<PathBuf> = paths
        .into_iter()
        .filter(|path| !inside(path) && !path.as_os_str().is_empty())
        .collect();
    (!rest.is_empty())
        .then(|| std::env::join_paths(rest).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::program;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};

    const IMAGE: &str = "pierhead-1.1.0-x86_64.AppImage";
    const PACKAGE: &str = "pierhead-1.1.0-1-x86_64.pkg.tar.zst";

    fn release(version: &str, names: &[&str]) -> Release {
        let asset = |name: &&str| Asset {
            name: (*name).into(),
            url: format!("https://github.com/{OFFICIAL_REPO}/releases/download/v{version}/{name}"),
            size: 0,
        };
        Release {
            tag: format!("v{version}"),
            version: version.into(),
            name: String::new(),
            prerelease: false,
            published_at: String::new(),
            notes: String::new(),
            page_url: String::new(),
            assets: names.iter().map(asset).collect(),
        }
    }

    /// A release on a host that a `curl` of its own answers for.
    struct World {
        folder: tempfile::TempDir,
        tools: Tools,
        key: SigningKey,
    }

    impl World {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let at = |name: &str| folder.path().join(name);
            fs::create_dir(at("host")).unwrap();
            fs::create_dir(at("data")).unwrap();
            program(
                &at("curl"),
                &format!(
                    r#"#!/bin/sh
for url; do :; done
file='{}'/$(basename "$url")
[ -f "$file" ] || {{ echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22; }}
while [ $# -gt 0 ]; do [ "$1" = --output ] && exec cp "$file" "$2"; shift; done
exec cat "$file"
"#,
                    at("host").display()
                ),
            );
            program(
                &at("pkexec"),
                &format!(
                    "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
                    at("asked").display()
                ),
            );
            let tools = ["curl", "pkexec"].map(|name| (name.to_owned(), folder.path().join(name)));
            Self {
                tools: Tools::new(tools.into()),
                key: SigningKey::from_bytes(&[7; 32]),
                folder,
            }
        }

        fn at(&self, name: &str) -> PathBuf {
            self.folder.path().join(name)
        }

        /// Puts a file into the release and signs the list with it.
        fn publish(&self, name: &str, text: &str) {
            fs::write(self.at("host").join(name), text).unwrap();
            let sums = format!("{:x}  {name}\n", Sha256::digest(text));
            let signature = self.key.sign(sums.as_bytes()).to_bytes();
            fs::write(self.at("host").join(SUMS), sums).unwrap();
            fs::write(self.at("host").join("SHA256SUMS.sig"), signature).unwrap();
        }

        /// The launcher that is installed.
        fn image(&self) -> PathBuf {
            let image = self.at("My Launcher.AppImage");
            fs::write(&image, "old").unwrap();
            fs::set_permissions(&image, fs::Permissions::from_mode(0o750)).unwrap();
            image
        }

        fn update(&self, kind: &Kind, name: &str) -> Result<(), String> {
            let mut release = release("1.1.0", &[name]);
            release.assets[0].size =
                fs::metadata(self.at("host").join(name)).map_or(1, |meta| meta.len());
            install_signed(
                &self.tools,
                &self.at("data"),
                kind,
                &release,
                &CancelToken::new(),
                self.key.verifying_key().as_bytes(),
            )
        }

        fn names(&self, folder: &str) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.at(folder))
                .into_iter()
                .flatten()
                .map(|item| item.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    const NEW: &str = "#!/bin/sh\n[ \"$1\" = --version ] && echo 'Pierhead 1.1.0'\n";

    #[test]
    fn an_appimage_is_replaced_where_it_is_and_the_old_one_is_kept() {
        let world = World::new();
        let image = world.image();
        world.publish(IMAGE, NEW);
        fs::create_dir(world.at("data/launcher-update")).unwrap();
        fs::write(world.at("data/launcher-update/older-download"), "x").unwrap();
        world.update(&Kind::AppImage(image.clone()), IMAGE).unwrap();
        assert_eq!(fs::read_to_string(&image).unwrap(), NEW);
        let mode = fs::metadata(&image).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
        // Neither the download nor the file it was written to first stays.
        assert_eq!(world.names("data/launcher-update"), [PREVIOUS]);
        let previous = world.at("data/launcher-update").join(PREVIOUS);
        assert_eq!(fs::read_to_string(previous).unwrap(), "old");
        assert!(!staged(&image).exists());
    }

    #[test]
    fn a_file_that_is_not_signed_or_does_not_start_changes_nothing() {
        type Damage = fn(&World);
        let cases: [(&str, &str, Damage); 7] = [
            ("not signed with Pierhead's key", NEW, |world| {
                let other = SigningKey::from_bytes(&[8; 32]);
                let sums = fs::read(world.at("host/SHA256SUMS")).unwrap();
                let signature = other.sign(&sums).to_bytes();
                fs::write(world.at("host/SHA256SUMS.sig"), signature).unwrap();
            }),
            ("not signed with Pierhead's key", NEW, |world| {
                fs::write(world.at("host/SHA256SUMS.sig"), "short").unwrap();
            }),
            ("has no SHA256SUMS.sig", NEW, |world| {
                fs::remove_file(world.at("host/SHA256SUMS.sig")).unwrap();
            }),
            ("does not match its signed checksum", NEW, |world| {
                fs::write(world.at("host").join(IMAGE), "changed later").unwrap();
            }),
            ("does not name", NEW, |world| {
                world.publish("pierhead-1.0.0-x86_64.AppImage", NEW);
            }),
            (
                "does not start on this computer",
                "#!/bin/sh\nexit 1\n",
                |_| {},
            ),
            (
                "did not say its version",
                "#!/bin/sh\necho Pierhead 1.0.0\n",
                |_| {},
            ),
        ];
        for (expected, text, damage) in cases {
            let world = World::new();
            let image = world.image();
            world.publish(IMAGE, text);
            damage(&world);
            let error = world
                .update(&Kind::AppImage(image.clone()), IMAGE)
                .unwrap_err();
            assert!(error.contains(expected), "{expected}: {error}");
            assert_eq!(fs::read_to_string(&image).unwrap(), "old", "{expected}");
            assert!(!staged(&image).exists(), "{expected}");
            assert!(!world.at("data/launcher-update").join(PREVIOUS).exists());
        }
    }

    #[test]
    fn a_folder_the_launcher_cannot_write_to_is_named_before_the_download() {
        let world = World::new();
        world.publish(IMAGE, NEW);
        let folder = world.at("opt");
        fs::create_dir(&folder).unwrap();
        let image = folder.join("launcher.AppImage");
        fs::write(&image, "old").unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
        // Root may write everywhere.
        if fs::File::create(folder.join("probe")).is_ok() {
            return;
        }
        let error = world.update(&Kind::AppImage(image), IMAGE).unwrap_err();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(error.contains("cannot write to"), "{error}");
        assert!(error.contains(&folder.display().to_string()), "{error}");
        assert!(world.names("data").is_empty());
    }

    #[test]
    fn a_package_goes_to_pacman_with_its_checked_digest() {
        let world = World::new();
        world.publish(PACKAGE, "package");
        world.update(&Kind::Pacman, PACKAGE).unwrap();
        let asked = fs::read_to_string(world.at("asked")).unwrap();
        let file = world.at("data/launcher-update").join(PACKAGE);
        assert!(asked.starts_with("/bin/sh\n-c\n"), "{asked}");
        assert!(asked.contains("pacman -U --noconfirm"), "{asked}");
        let arguments = format!(
            "\nsh\n{}\n{PACKAGE}\n{:x}\n",
            file.display(),
            Sha256::digest("package")
        );
        assert!(asked.ends_with(&arguments), "{asked}");
        assert!(world.names("data/launcher-update").is_empty());
    }

    #[test]
    fn the_file_has_to_be_for_this_installation_and_this_version() {
        let image = Kind::AppImage("/x".into());
        let names = [
            "SHA256SUMS",
            "pierhead-1.1.0.tar.gz",
            "pierhead-1.0.0-x86_64.AppImage",
            "pierhead-11.1.0-x86_64.AppImage",
            PACKAGE,
            IMAGE,
        ];
        let found = |kind: &Kind, version: &str, names: &[&str]| {
            kind.asset(&release(version, names))
                .map(|asset| asset.name.clone())
        };
        assert_eq!(found(&image, "1.1.0", &names).as_deref(), Some(IMAGE));
        assert_eq!(
            found(&Kind::Pacman, "1.1.0", &names).as_deref(),
            Some(PACKAGE)
        );
        assert_eq!(found(&Kind::Other, "1.1.0", &names), None);
        assert_eq!(found(&image, "1.2.0", &names), None);
        assert_eq!(found(&Kind::Pacman, "1.2.0", &names), None);
        let test = "vi-launcher-1.2.0_rc1-2-x86_64.pkg.tar.zst";
        assert_eq!(
            found(&Kind::Pacman, "1.2.0-rc1", &[test]).as_deref(),
            Some(test)
        );
        assert_eq!(found(&Kind::Pacman, "1.2.0", &[test]), None);
    }

    #[test]
    fn the_kind_of_installation_is_recognised() {
        let folder = tempfile::tempdir().unwrap();
        let image = folder.path().join("it's.AppImage");
        fs::write(&image, "").unwrap();
        let image = image.canonicalize().unwrap();
        let of = |mounted: &str, program: &str, packaged: bool| {
            Kind::of(
                Some(image.as_os_str()),
                Some(OsStr::new(mounted)),
                Path::new(program),
                || packaged,
            )
        };
        let own = of("/tmp/.mount_x", "/tmp/.mount_x/usr/bin/vi-launcher", false);
        assert_eq!(own, Kind::AppImage(image.clone()));
        assert!(
            own.command().ends_with(r"it'\''s.AppImage'"),
            "{}",
            own.command()
        );
        // Started by a program that is itself an AppImage.
        assert_eq!(
            of("/tmp/.mount_x", "/usr/bin/vi-launcher", true),
            Kind::Pacman
        );
        assert_eq!(of("", "/home/me/target/vi-launcher", false), Kind::Other);
        assert!(Kind::Other.command().ends_with("/install.sh | sh"));
    }

    #[test]
    fn the_new_launcher_starts_when_the_old_one_has_ended() {
        let folder = tempfile::tempdir().unwrap();
        let (new, started) = (folder.path().join("new"), folder.path().join("started"));
        program(&new, &format!("#!/bin/sh\n: > '{}'\n", started.display()));
        let mut old = Command::new("sleep").arg("0.5").spawn().unwrap();
        after_exit(&new, old.id()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!started.exists());
        old.wait().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !started.exists() {
            assert!(Instant::now() < deadline, "it did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn nothing_of_the_mounted_image_reaches_the_next_launcher() {
        let folder = Path::new("/tmp/.mount_x");
        let left = |value: &str| {
            without(OsStr::new(value), folder).map(|rest| rest.into_string().unwrap())
        };
        assert_eq!(
            left("plain text: as it is").unwrap(),
            "plain text: as it is"
        );
        assert_eq!(
            left("/tmp/.mount_x/usr/bin:/usr/bin:/bin").unwrap(),
            "/usr/bin:/bin"
        );
        assert_eq!(left("/tmp/.mount_x/usr/lib:"), None);
        assert_eq!(left("/tmp/.mount_x"), None);
    }

    #[test]
    fn the_published_key_is_the_one_that_is_checked() {
        let pem = include_str!("../../packaging/release-key.pem");
        let text = pem.lines().find(|line| !line.starts_with('-')).unwrap();
        let mut bits = vec![];
        for byte in text.trim_end_matches('=').bytes() {
            let value = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
                .iter()
                .position(|known| *known == byte)
                .unwrap();
            bits.extend((0..6).rev().map(|bit| value >> bit & 1));
        }
        let (whole, _) = bits.as_chunks::<8>();
        let bytes: Vec<u8> = whole
            .iter()
            .map(|bits| bits.iter().fold(0, |byte, bit| byte << 1 | *bit as u8))
            .collect();
        assert_eq!(bytes[bytes.len() - 32..], RELEASE_KEY);
        let script = include_str!("../../install.sh");
        assert!(script.contains(pem.trim()), "install.sh has another key");
    }
}
