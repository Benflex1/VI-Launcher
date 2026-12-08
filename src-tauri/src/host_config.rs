//! Host overrides stored in `$XDG_CONFIG_HOME/vi-launcher/host.json`.
//!
//! Everything is optional. Missing files mean "detect automatically". Paths
//! must be absolute so a relative working directory can never redirect them.

use crate::execution::ExecutionMode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct HostConfig {
    /// Single runtime root kept for compatibility with the first host.json.
    pub runtime_root: Option<PathBuf>,
    /// Ordered runtime installation roots. Falls back to `runtime_root` or `~/Games`.
    pub runtime_roots: Vec<PathBuf>,
    /// Where game files live, when different from the runtime roots.
    pub game_directory: Option<PathBuf>,
    /// Proton/compatibility tool directory override.
    pub proton: Option<PathBuf>,
    /// Preferred GPU: PCI slot, render node name, vendor or a name fragment.
    pub gpu: Option<String>,
    /// Execution protection requested by the user.
    pub execution: ExecutionMode,
    /// Executable overrides by tool name, e.g. `"bwrap": "/opt/bin/bwrap"`.
    pub tools: BTreeMap<String, PathBuf>,
}

impl HostConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        match crate::storage::json::<Self>(path) {
            Ok(config) => {
                config.validate(path)?;
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
        }
    }

    fn validate(&self, path: &Path) -> Result<(), String> {
        let absolute = |name: &str, value: &Path| {
            if value.is_absolute() {
                Ok(())
            } else {
                Err(format!(
                    "{}: {name} must be an absolute path, got {}",
                    path.display(),
                    value.display()
                ))
            }
        };
        if let Some(root) = &self.runtime_root {
            absolute("runtimeRoot", root)?;
        }
        for root in &self.runtime_roots {
            absolute("runtimeRoots", root)?;
        }
        if let Some(game) = &self.game_directory {
            absolute("gameDirectory", game)?;
        }
        if let Some(proton) = &self.proton {
            absolute("proton", proton)?;
        }
        for (name, tool) in &self.tools {
            absolute(&format!("tools.{name}"), tool)?;
        }
        Ok(())
    }

    /// Ordered runtime roots. `runtimeRoot` is honored for older configs.
    pub fn runtime_roots(&self, home: &Path) -> Vec<PathBuf> {
        if !self.runtime_roots.is_empty() {
            return self.runtime_roots.clone();
        }
        if let Some(root) = &self.runtime_root {
            return vec![root.clone()];
        }
        vec![home.join("Games")]
    }

    pub fn game_directory(&self, home: &Path) -> PathBuf {
        self.game_directory.clone().unwrap_or_else(|| {
            self.runtime_roots(home)
                .into_iter()
                .next()
                .unwrap_or_else(|| home.join("Games"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(dir: &Path, text: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(crate::paths::HOST_CONFIG), text).unwrap();
    }

    #[test]
    fn missing_configuration_uses_detected_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let config = HostConfig::load(&dir.path().join(crate::paths::HOST_CONFIG)).unwrap();
        assert_eq!(
            config.runtime_roots(Path::new("/home/p")),
            vec![PathBuf::from("/home/p/Games")]
        );
        assert_eq!(
            config.game_directory(Path::new("/home/p")),
            PathBuf::from("/home/p/Games")
        );
        assert!(config.tools.is_empty());
        assert_eq!(config.execution, ExecutionMode::Standard);
    }

    #[test]
    fn overrides_are_parsed_and_relative_paths_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"runtimeRoot":"/srv/games","execution":"managed","tools":{"bwrap":"/opt/bwrap"},"gpu":"0000:03:00.0"}"#,
        );
        let config = HostConfig::load(&dir.path().join(crate::paths::HOST_CONFIG)).unwrap();
        assert_eq!(
            config.runtime_roots(Path::new("/home/p")),
            vec![PathBuf::from("/srv/games")]
        );
        assert_eq!(config.execution, ExecutionMode::Managed);
        assert_eq!(config.tools["bwrap"], PathBuf::from("/opt/bwrap"));
        assert_eq!(config.gpu.as_deref(), Some("0000:03:00.0"));
        write(dir.path(), r#"{"runtimeRoot":"relative/games"}"#);
        assert!(
            HostConfig::load(&dir.path().join(crate::paths::HOST_CONFIG))
                .unwrap_err()
                .contains("absolute")
        );
        write(dir.path(), r#"{"unknownField":true}"#);
        assert!(HostConfig::load(&dir.path().join(crate::paths::HOST_CONFIG)).is_err());
    }
}
