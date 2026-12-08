//! Portable application directories.
//!
//! The existing data directory keeps its layout so an upgrade never relocates
//! preferences, sessions, saves or backups. The configuration directory is new
//! and only holds host overrides (`host.json`).

use crate::platform;
use std::path::{Path, PathBuf};

pub const HOST_CONFIG: &str = "host.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl AppPaths {
    /// Resolves the XDG (Linux) or Known Folder (Windows) locations.
    pub fn resolve(home: &Path, mock: bool) -> Self {
        let app = platform::app_dir(mock);
        Self {
            config: platform::config_home(home).join(app),
            data: platform::data_home(home).join(app),
        }
    }

    /// Explicit roots, used by tests and by callers that already resolved them.
    pub fn from_roots(config: PathBuf, data: PathBuf) -> Self {
        Self { config, data }
    }

    pub fn host_config(&self) -> PathBuf {
        self.config.join(HOST_CONFIG)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_directories_follow_platform_conventions() {
        let home = Path::new("/home/player");
        let real = AppPaths::resolve(home, false);
        assert!(real.config.is_absolute() && real.data.is_absolute());
        assert!(real.config.ends_with("vi-launcher"));
        assert!(real.data.ends_with("vi-launcher"));
        assert_eq!(real.host_config(), real.config.join("host.json"));
        let mock = AppPaths::resolve(home, true);
        assert!(mock.config.ends_with("vi-launcher-mock"));
        assert!(mock.data.ends_with("vi-launcher-mock"));
    }

    #[test]
    fn explicit_roots_are_kept_verbatim() {
        let paths = AppPaths::from_roots("/tmp/c".into(), "/tmp/d".into());
        assert_eq!(paths.config, PathBuf::from("/tmp/c"));
        assert_eq!(paths.data, PathBuf::from("/tmp/d"));
        assert_eq!(paths.host_config(), PathBuf::from("/tmp/c/host.json"));
    }
}
