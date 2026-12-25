//! Host overrides stored in `$XDG_CONFIG_HOME/vi-launcher/host.json`.
//!
//! Everything is optional. Missing files mean "detect automatically". Paths
//! must be absolute so a relative working directory can never redirect them.

use crate::execution::ExecutionMode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const HOST_CONFIG: &str = "host.json";
/// Current host configuration schema. Files without a version are schema 1.
pub const HOST_VERSION: u32 = 2;

fn legacy_host_version() -> u32 {
    1
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct HostConfig {
    /// Host configuration schema. Older files omit this field.
    #[serde(default = "legacy_host_version")]
    pub version: u32,
    /// Single runtime root kept for compatibility with the first host.json.
    pub runtime_root: Option<PathBuf>,
    /// Ordered runtime installation roots. Falls back to `runtime_root` or `~/Games`.
    pub runtime_roots: Vec<PathBuf>,
    /// The user removed every runtime folder in Settings, so `~/Games` is not
    /// searched either. Written only when set, so older launchers can still
    /// read the file otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_default_root: bool,
    /// Where game files live, when different from the runtime roots.
    pub game_directory: Option<PathBuf>,
    /// The Proton for the runtimes the launcher installed, chosen in Settings.
    pub proton: Option<PathBuf>,
    /// Preferred GPU: PCI slot, render node name, vendor or a name fragment.
    pub gpu: Option<String>,
    /// Execution protection requested by the user.
    pub execution: ExecutionMode,
    /// Executable overrides by tool name, e.g. `"bwrap": "/opt/bin/bwrap"`.
    pub tools: BTreeMap<String, PathBuf>,
}

/// Explains a host.json that cannot be read: what is wrong, which part may
/// come from a newer launcher, and the safe ways back to a working state.
fn read_failure(path: &Path, error: &std::io::Error) -> String {
    use std::io::ErrorKind;
    let detail = error.to_string();
    let reason = if error.kind() == ErrorKind::PermissionDenied {
        "VI Launcher is not allowed to read it. Make it readable by your user \
         (for example `chmod u+rw`), or move it away."
            .to_owned()
    } else if detail.contains("unknown field") {
        format!(
            "It contains a setting this launcher does not know ({detail}). \
             It may have been written by a newer VI Launcher: update VI Launcher, \
             or remove that setting."
        )
    } else if detail.contains("exceeds the size limit") {
        "It is far larger than a configuration file should be. Move it away.".to_owned()
    } else {
        format!(
            "It is not valid configuration ({detail}). Fix the line named in the message \
             with a text editor, or move the file away."
        )
    };
    format!(
        "Cannot read {}. {reason} Moving the file away (for example renaming it to \
         host.json.bak) returns VI Launcher to automatic detection; your runtime folders, \
         game files and saves are not touched. The file was not changed.",
        path.display()
    )
}

impl HostConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        match crate::storage::json::<Self>(path) {
            Ok(config) => {
                if config.version > HOST_VERSION {
                    return Err(format!(
                        "{} uses host configuration schema {}; this launcher supports up to {}. Update VI Launcher. The file was not changed.",
                        path.display(),
                        config.version,
                        HOST_VERSION
                    ));
                }
                config.validate(path)?;
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(read_failure(path, &error)),
        }
    }

    fn validate(&self, path: &Path) -> Result<(), String> {
        let absolute = |name: &str, value: &Path| {
            if value.is_absolute() {
                Ok(())
            } else {
                Err(format!(
                    "{}: {name} must be an absolute path starting with /, got {}. \
                     Choose the folder again in Settings, or edit the file to use a full path. \
                     The file was not changed.",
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
        if self.no_default_root {
            return vec![];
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

    /// Validates and persists host overrides from the settings page. Every
    /// supplied root and game folder must already exist.
    pub fn save(
        config_path: &Path,
        runtime_roots: Vec<PathBuf>,
        game_directory: Option<PathBuf>,
        execution: ExecutionMode,
    ) -> Result<HostConfig, String> {
        for root in &runtime_roots {
            if !root.is_absolute() || !root.is_dir() {
                return Err(format!(
                    "{} is not an existing directory. Create it or choose another folder.",
                    root.display()
                ));
            }
        }
        if let Some(game) = &game_directory
            && (!game.is_absolute() || !game.is_dir())
        {
            return Err(format!(
                "{} is not an existing game directory.",
                game.display()
            ));
        }
        Self::persist(config_path, runtime_roots, game_directory, execution)
    }

    /// Changes only the game directory, keeping every other setting.
    pub fn set_game_directory(config_path: &Path, game: &Path) -> Result<HostConfig, String> {
        if !game.is_absolute() || !game.is_dir() {
            return Err(format!(
                "{} is not an existing game directory.",
                game.display()
            ));
        }
        let mut config = HostConfig::load(config_path)?;
        config.version = HOST_VERSION;
        config.game_directory = Some(game.to_path_buf());
        if let Some(parent) = config_path.parent() {
            crate::storage::private_dir(parent).map_err(|error| error.to_string())?;
        }
        crate::storage::write_json(config_path, &config).map_err(|error| error.to_string())?;
        Ok(config)
    }

    /// Changes only the Proton, `None` for the automatic choice.
    pub fn set_proton(config_path: &Path, proton: Option<PathBuf>) -> Result<(), String> {
        let mut config = HostConfig::load(config_path)?;
        config.version = HOST_VERSION;
        config.proton = proton;
        config.validate(config_path)?;
        if let Some(parent) = config_path.parent() {
            crate::storage::private_dir(parent).map_err(|error| error.to_string())?;
        }
        crate::storage::write_json(config_path, &config).map_err(|error| error.to_string())
    }

    /// Persists overrides without requiring every existing root to be readable
    /// right now. Runtime import uses this so an absent default `~/Games` or a
    /// temporarily unmounted configured root cannot block registering a folder
    /// the user just selected. Paths must still be absolute.
    pub fn persist(
        config_path: &Path,
        runtime_roots: Vec<PathBuf>,
        game_directory: Option<PathBuf>,
        execution: ExecutionMode,
    ) -> Result<HostConfig, String> {
        let mut config = HostConfig::load(config_path)?;
        let roots: Vec<PathBuf> = runtime_roots
            .into_iter()
            .filter(|root| root.is_absolute())
            .collect();
        config.version = HOST_VERSION;
        config.runtime_root = None;
        // Saving an empty list means "no runtime folders", not "the default".
        config.no_default_root = roots.is_empty();
        config.runtime_roots = roots;
        config.game_directory = game_directory.filter(|game| game.is_absolute());
        config.execution = execution;
        config.validate(config_path)?;
        if let Some(parent) = config_path.parent() {
            crate::storage::private_dir(parent).map_err(|error| error.to_string())?;
        }
        crate::storage::write_json(config_path, &config).map_err(|error| error.to_string())?;
        Ok(config)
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
    fn choosing_a_proton_keeps_every_other_setting() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version": 2, "gpu": "AMD", "runtimeRoots": ["/srv/runtimes"]}"#,
        );
        let path = dir.path().join(crate::paths::HOST_CONFIG);
        for proton in [Some(PathBuf::from("/opt/GE-Proton11-19")), None] {
            HostConfig::set_proton(&path, proton.clone()).unwrap();
            let config = HostConfig::load(&path).unwrap();
            assert_eq!(config.proton, proton);
            assert_eq!(config.gpu.as_deref(), Some("AMD"));
            assert_eq!(config.runtime_roots, [PathBuf::from("/srv/runtimes")]);
        }
        assert!(HostConfig::set_proton(&path, Some("relative".into())).is_err());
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
        assert_eq!(config.version, 1);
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

    #[test]
    fn host_errors_explain_how_to_recover_without_touching_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::paths::HOST_CONFIG);
        for (text, expected) in [
            (r#"{"runtimeRoots": ["#, "not valid configuration"),
            (r#"{"futureSetting": 1}"#, "newer VI Launcher"),
            (
                r#"{"runtimeRoot":"games"}"#,
                "Choose the folder again in Settings",
            ),
        ] {
            write(dir.path(), text);
            let error = HostConfig::load(&path).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(error.contains("The file was not changed"), "{error}");
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        // Moving the file away is the documented recovery and must work.
        let error = {
            write(dir.path(), "not json");
            HostConfig::load(&path).unwrap_err()
        };
        assert!(error.contains("host.json.bak") && error.contains("saves are not touched"));
        fs::rename(&path, dir.path().join("host.json.bak")).unwrap();
        assert!(HostConfig::load(&path).is_ok());
    }

    #[test]
    fn an_unreadable_host_file_names_the_permission_problem() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::paths::HOST_CONFIG);
        write(dir.path(), "{}");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        let outcome = HostConfig::load(&path);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        // Root can read anything; elsewhere the message must say why.
        if let Err(error) = outcome {
            assert!(error.contains("not allowed to read"), "{error}");
        }
    }

    #[test]
    fn newer_host_schemas_are_rejected_without_being_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::paths::HOST_CONFIG);
        let text = format!(
            r#"{{"version":{},"execution":"standard"}}"#,
            HOST_VERSION + 1
        );
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(&path, &text).unwrap();
        let error = HostConfig::load(&path).unwrap_err();
        assert!(error.contains("supports up to"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn persist_accepts_missing_roots_but_still_requires_absolute_paths() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join(crate::paths::HOST_CONFIG);
        let absent = dir.path().join("not-mounted-yet");
        let saved = HostConfig::persist(
            &config_path,
            vec![absent.clone()],
            Some(dir.path().join("missing game")),
            ExecutionMode::Standard,
        )
        .unwrap();
        assert_eq!(saved.runtime_roots, vec![absent]);
        assert!(HostConfig::load(&config_path).is_ok());
        assert!(
            HostConfig::persist(
                &config_path,
                vec![PathBuf::from("relative")],
                None,
                ExecutionMode::Standard,
            )
            .unwrap()
            .runtime_roots
            .is_empty()
        );
    }

    #[test]
    fn save_validates_existing_dirs_and_persists_roots_and_execution() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join(crate::paths::HOST_CONFIG);
        let root = dir.path().join("Games");
        let game = dir.path().join("GameFiles");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&game).unwrap();

        // A nonexistent root is rejected and nothing is written.
        assert!(
            HostConfig::save(
                &config_path,
                vec![dir.path().join("missing")],
                None,
                ExecutionMode::Managed,
            )
            .is_err()
        );
        assert!(!config_path.exists());

        let saved = HostConfig::save(
            &config_path,
            vec![root.clone()],
            Some(game.clone()),
            ExecutionMode::Sandboxed,
        )
        .unwrap();
        assert_eq!(saved.version, HOST_VERSION);
        assert_eq!(saved.runtime_roots, vec![root.clone()]);
        assert_eq!(saved.game_directory, Some(game.clone()));
        assert_eq!(saved.execution, ExecutionMode::Sandboxed);

        // Reload from disk and resolve defaults.
        let home = dir.path().join("home");
        let loaded = HostConfig::load(&config_path).unwrap();
        assert_eq!(loaded.runtime_roots(&home), vec![root.clone()]);
        assert_eq!(loaded.game_directory(&home), game);
        assert_eq!(loaded.execution, ExecutionMode::Sandboxed);

        // Removing every folder leaves none, not the default ~/Games, and
        // survives a reload. Adding one again brings back only that one.
        let cleared =
            HostConfig::save(&config_path, vec![], None, ExecutionMode::Standard).unwrap();
        assert!(cleared.runtime_roots(&home).is_empty());
        assert!(
            HostConfig::load(&config_path)
                .unwrap()
                .runtime_roots(&home)
                .is_empty()
        );
        let again = HostConfig::save(
            &config_path,
            vec![root.clone()],
            None,
            ExecutionMode::Standard,
        )
        .unwrap();
        assert_eq!(again.runtime_roots(&home), vec![root]);
        assert!(
            !fs::read_to_string(&config_path)
                .unwrap()
                .contains("noDefaultRoot")
        );
        // A file without the field (every earlier launcher) keeps the default.
        let earlier: HostConfig =
            serde_json::from_str(r#"{"version":2,"runtimeRoots":[]}"#).unwrap();
        assert_eq!(earlier.runtime_roots(&home), vec![home.join("Games")]);
    }
}
