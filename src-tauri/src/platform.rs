//! Minimal platform boundary.
//!
//! Only operations that genuinely differ between Linux and Windows live here.
//! The Linux release implements them with Unix and XDG conventions. Windows
//! variants use the cheapest real implementation (Known Folders, PATH
//! semantics) and unsupported operations return errors rather than panicking.

use std::path::{Path, PathBuf};

pub const APP_DIR: &str = "vi-launcher";
pub const MOCK_APP_DIR: &str = "vi-launcher-mock";

pub fn app_dir(mock: bool) -> &'static str {
    if mock { MOCK_APP_DIR } else { APP_DIR }
}

/// Chooses an absolute configured directory or the platform fallback.
pub fn resolve_dir(configured: Option<PathBuf>, fallback: impl FnOnce() -> PathBuf) -> PathBuf {
    configured
        .filter(|path| path.is_absolute())
        .unwrap_or_else(fallback)
}

/// Why this host is outside the supported configuration, if it is. The launcher
/// still starts so the user sees an explanation instead of a crash, but play
/// is not promised to work.
pub fn unsupported_reason() -> Option<String> {
    unsupported_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn unsupported_for(os: &str, arch: &str) -> Option<String> {
    if os != "linux" {
        return Some(format!(
            "VI Launcher supports Linux only; this system reports {os}. Runtimes will not launch here."
        ));
    }
    (arch != "x86_64").then(|| {
        format!(
            "VI Launcher supports 64-bit Intel/AMD (x86_64) Linux only; this computer is {arch}. \
             You can browse settings, but supported runtimes are not expected to launch."
        )
    })
}

pub fn home_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        env_dir("USERPROFILE")
    } else {
        env_dir("HOME")
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

pub fn config_home(home: &Path) -> PathBuf {
    if cfg!(windows) {
        resolve_dir(env_dir("APPDATA"), || home.join("AppData/Roaming"))
    } else {
        resolve_dir(env_dir("XDG_CONFIG_HOME"), || home.join(".config"))
    }
}

pub fn data_home(home: &Path) -> PathBuf {
    if cfg!(windows) {
        resolve_dir(env_dir("LOCALAPPDATA"), || home.join("AppData/Local"))
    } else {
        resolve_dir(env_dir("XDG_DATA_HOME"), || home.join(".local/share"))
    }
}

/// Per-user runtime directory for sockets and locks. Uses `XDG_RUNTIME_DIR`
/// when set and an existing `/run/user/<uid>` otherwise. A session without
/// either (no logind) falls back to a directory inside the user's own data
/// directory, which no other user can pre-create. Only when no home directory
/// is known does it use a predictable path below the platform temp directory.
pub fn runtime_dir(uid: u32) -> PathBuf {
    resolve_dir(env_dir("XDG_RUNTIME_DIR"), || {
        if cfg!(unix) {
            let run = PathBuf::from(format!("/run/user/{uid}"));
            runtime_fallback(uid, run.is_dir().then_some(run), home_dir().as_deref())
        } else {
            std::env::temp_dir()
        }
    })
}

fn runtime_fallback(uid: u32, logind: Option<PathBuf>, home: Option<&Path>) -> PathBuf {
    match (logind, home) {
        (Some(run), _) => run,
        (None, Some(home)) => data_home(home).join(APP_DIR).join("run"),
        (None, None) => std::env::temp_dir().join(format!("vi-launcher-{uid}")),
    }
}

#[cfg(unix)]
pub fn current_uid() -> u32 {
    unsafe { libc::geteuid() }
}

#[cfg(not(unix))]
pub fn current_uid() -> u32 {
    0
}

/// Executable file names to try for a command on this platform.
pub fn executable_names(name: &str) -> Vec<String> {
    if cfg!(windows) && Path::new(name).extension().is_none() {
        vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
            name.to_owned(),
        ]
    } else {
        vec![name.to_owned()]
    }
}

/// Conventional binary directories used when PATH is unset or incomplete.
pub fn fallback_bin_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        env_dir("SystemRoot")
            .map(|root| vec![root.join("System32")])
            .unwrap_or_default()
    } else {
        ["/usr/local/bin", "/usr/bin", "/bin"]
            .map(PathBuf::from)
            .to_vec()
    }
}

pub fn default_path() -> std::ffi::OsString {
    std::env::join_paths(fallback_bin_dirs()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_directories_must_be_absolute() {
        let fallback = || PathBuf::from("/fallback");
        assert_eq!(
            resolve_dir(Some(PathBuf::from("/custom")), fallback),
            PathBuf::from("/custom")
        );
        assert_eq!(
            resolve_dir(Some(PathBuf::from("relative")), fallback),
            PathBuf::from("/fallback")
        );
        assert_eq!(resolve_dir(None, fallback), PathBuf::from("/fallback"));
    }

    #[test]
    fn platform_path_conventions_are_explicit() {
        assert_eq!(executable_names("bash"), vec!["bash".to_owned()]);
        assert!(!fallback_bin_dirs().is_empty());
        let joined = std::env::join_paths(fallback_bin_dirs()).unwrap();
        assert!(joined.to_string_lossy().contains(':') || cfg!(windows));
    }

    #[test]
    fn only_linux_x86_64_is_a_supported_host() {
        assert_eq!(unsupported_for("linux", "x86_64"), None);
        assert!(
            unsupported_for("linux", "aarch64")
                .unwrap()
                .contains("aarch64")
        );
        assert!(unsupported_for("linux", "x86").unwrap().contains("x86_64"));
        assert!(
            unsupported_for("macos", "aarch64")
                .unwrap()
                .contains("Linux only")
        );
    }

    #[test]
    fn a_session_without_logind_uses_the_private_data_directory() {
        let home = Path::new("/home/player");
        let fallback = runtime_fallback(1000, None, Some(home));
        assert!(fallback.starts_with(data_home(home)));
        assert!(fallback.ends_with("vi-launcher/run"));
        assert_eq!(
            runtime_fallback(1000, Some("/run/user/1000".into()), Some(home)),
            PathBuf::from("/run/user/1000")
        );
        assert!(runtime_fallback(1000, None, None).ends_with("vi-launcher-1000"));
    }

    #[test]
    fn runtime_dir_prefers_an_absolute_xdg_override() {
        // The environment is not mutated here; resolve_dir carries the logic.
        assert_eq!(
            resolve_dir(Some(PathBuf::from("/tmp/runtime")), || PathBuf::from(
                "/run/user/1000"
            )),
            PathBuf::from("/tmp/runtime")
        );
        assert_eq!(
            resolve_dir(None, || PathBuf::from("/run/user/1000")),
            PathBuf::from("/run/user/1000")
        );
    }
}
