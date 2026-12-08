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
    /// Runtime installation root. Defaults to `~/Games` for compatibility.
    pub runtime_root: Option<PathBuf>,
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
        if let Some(proton) = &self.proton {
            absolute("proton", proton)?;
        }
        for (name, tool) in &self.tools {
            absolute(&format!("tools.{name}"), tool)?;
        }
        Ok(())
    }

    pub fn runtime_root(&self, home: &Path) -> PathBuf {
        self.runtime_root
            .clone()
            .unwrap_or_else(|| home.join("Games"))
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
            config.runtime_root(Path::new("/home/p")),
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
            config.runtime_root(Path::new("/home/p")),
            PathBuf::from("/srv/games")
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
