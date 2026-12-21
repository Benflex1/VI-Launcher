//! Offline runtime-descriptor validation (C05).
//!
//! `vi-launcher --validate-descriptor <file> [--json]` checks a
//! `vi-runtime.json` with exactly the rules the launcher applies when it
//! imports or discovers a user descriptor, without touching launcher data,
//! runtime folders or the network. It also states what a user descriptor can
//! never do: it is always "user-supplied", it cannot make a runtime reviewed
//! or qualify it for managed installation. It may declare that its own
//! wrapper loads mods (`"mods"`), which the user trusts with the runtime.

use crate::adapters::{self, Adapter};
use serde::Serialize;
use std::path::Path;

/// Same bound as runtime import.
pub const MAX_DESCRIPTOR_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub level: Level,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub valid: bool,
    pub id: Option<String>,
    pub manifest_version: Option<u32>,
    pub findings: Vec<Finding>,
}

impl Report {
    fn push(&mut self, level: Level, message: impl Into<String>) {
        self.findings.push(Finding {
            level,
            message: message.into(),
        });
    }

    fn fail(mut self, message: impl Into<String>) -> Self {
        self.push(Level::Error, message);
        self.valid = false;
        self
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        let verdict = if self.valid { "valid" } else { "NOT valid" };
        match &self.id {
            Some(id) => out.push_str(&format!("Descriptor {id}: {verdict}\n")),
            None => out.push_str(&format!("Descriptor: {verdict}\n")),
        }
        for finding in &self.findings {
            let label = match finding.level {
                Level::Error => "error",
                Level::Warning => "warning",
                Level::Note => "note",
            };
            out.push_str(&format!("  {label}: {}\n", finding.message));
        }
        out
    }
}

/// Validates descriptor bytes. Never reads anything else.
pub fn check_bytes(bytes: &[u8]) -> Report {
    let report = Report {
        valid: true,
        id: None,
        manifest_version: None,
        findings: vec![],
    };
    if bytes.len() > MAX_DESCRIPTOR_BYTES {
        return report.fail("The descriptor is larger than 2 MiB");
    }
    let mut adapter: Adapter = match serde_json::from_slice(bytes) {
        Ok(adapter) => adapter,
        Err(error) => return report.fail(format!("Not a valid descriptor: {error}")),
    };
    let mut report = Report {
        id: Some(adapter.id.clone()),
        manifest_version: Some(adapter.version),
        ..report
    };
    if adapter.version == 0 || adapter.version > adapters::MANIFEST_VERSION {
        return report.fail(format!(
            "Manifest schema {} is not supported; this launcher reads schemas 1 to {}",
            adapter.version,
            adapters::MANIFEST_VERSION
        ));
    }
    if adapter.version < adapters::MANIFEST_VERSION {
        report.push(
            Level::Warning,
            format!(
                "Manifest schema {} is filled with schema {} defaults when loaded",
                adapter.version,
                adapters::MANIFEST_VERSION
            ),
        );
    }
    adapter.normalize();
    if !crate::storage::id(&adapter.id) {
        return report.fail(
            "The ID must use lowercase letters, digits, '.', '-' or '_' and start with a letter or digit",
        );
    }
    if let Err(error) = adapters::validate_user_descriptor(&adapter) {
        return report.fail(capitalize(&error));
    }

    if adapters::roster(false)
        .iter()
        .any(|reviewed| reviewed.id == adapter.id)
    {
        report.push(
            Level::Warning,
            "The ID belongs to a bundled reviewed runtime. In a folder where the reviewed descriptor also matches, the reviewed one is used; choose a distinct ID",
        );
    }
    if adapter.wrapper_hash.is_empty() && adapter.binary_hash.is_empty() {
        report.push(
            Level::Note,
            "No wrapper or executable pin: the user is asked to accept the executable digest before the first launch",
        );
    }
    report.push(
        Level::Note,
        "Imported as user-supplied. A descriptor cannot make a runtime reviewed",
    );
    if adapter.platform.native() {
        report.push(
            Level::Note,
            "A native Linux runtime: no Wine prefix, and Proton is not needed",
        );
    }
    if let Some(mods) = &adapter.mods {
        let folders = if adapter.platform.native() {
            "saves and settings folders"
        } else {
            "saves, Wine prefix and settings folders"
        };
        report.push(
            Level::Note,
            format!(
                "Declares its own mod loading: modded Play runs this wrapper with VI_SESSION=modded and launcher-owned {folders}{}, which it must use instead of its own",
                mods.state_dir.as_deref().map_or(String::new(), |dir| format!(
                    ", plus a folder to bind writable at {dir} inside the mods folder"
                ))
            ),
        );
    }
    if adapter.native_install.is_some() {
        report.push(
            Level::Note,
            "nativeInstall is ignored: VI Launcher does not install runtimes",
        );
    }
    report
}

/// Reads and validates a descriptor file. Links and non-regular files are
/// refused like they are on import.
pub fn check_file(path: &Path) -> Report {
    let read = crate::storage::regular_file(path).and_then(|file| {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(file, MAX_DESCRIPTOR_BYTES as u64 + 1),
            &mut bytes,
        )?;
        Ok(bytes)
    });
    match read {
        Ok(bytes) => check_bytes(&bytes),
        Err(error) => Report {
            valid: false,
            id: None,
            manifest_version: None,
            findings: vec![],
        }
        .fail(format!("Cannot read {}: {error}", path.display())),
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// CLI entry: prints the report and fails when the descriptor is invalid.
pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let path = args
        .next()
        .ok_or("--validate-descriptor needs a descriptor file")?;
    let json = args.next().as_deref() == Some("--json");
    let report = check_file(Path::new(&path));
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
        );
    } else {
        print!("{}", report.render());
    }
    if report.valid {
        Ok(())
    } else {
        Err("The descriptor is not valid".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/descriptors");

    fn fixture(name: &str) -> Report {
        check_file(&Path::new(FIXTURES).join(name))
    }

    fn has(report: &Report, level: Level, text: &str) -> bool {
        report
            .findings
            .iter()
            .any(|finding| finding.level == level && finding.message.contains(text))
    }

    #[test]
    fn the_valid_fixtures_pass_with_their_notes() {
        let report = fixture("valid-user.json");
        assert!(report.valid, "{}", report.render());
        assert_eq!(report.id.as_deref(), Some("example-user-runtime"));
        assert!(has(&report, Level::Note, "user-supplied"));
        assert!(has(&report, Level::Note, "accept the executable digest"));

        let native = fixture("valid-native.json");
        assert!(native.valid, "{}", native.render());
        assert!(has(&native, Level::Note, "nativeInstall is ignored"));

        let legacy = fixture("valid-schema1.json");
        assert!(legacy.valid, "{}", legacy.render());
        assert!(has(&legacy, Level::Warning, "schema 1"));
    }

    #[test]
    fn every_invalid_fixture_names_its_problem() {
        for (name, problem) in [
            ("invalid-unsafe-path.json", "unsafe path"),
            ("invalid-reserved-env.json", "reserved environment variable"),
            ("invalid-newer-schema.json", "not supported"),
            ("invalid-unknown-field.json", "unknown field"),
            ("invalid-id.json", "The ID must"),
            (
                "invalid-no-preset.json",
                "neither a Recommended nor a Balanced",
            ),
        ] {
            let report = fixture(name);
            assert!(!report.valid, "{name}");
            assert!(
                has(&report, Level::Error, problem),
                "{name}: {}",
                report.render()
            );
        }
    }

    #[test]
    fn a_bundled_id_is_flagged_and_links_are_refused() {
        let report = fixture("warning-bundled-id.json");
        assert!(report.valid);
        assert!(has(&report, Level::Warning, "bundled reviewed runtime"));

        let temp = tempfile::tempdir().unwrap();
        let link = temp.path().join("link.json");
        std::os::unix::fs::symlink(Path::new(FIXTURES).join("valid-user.json"), &link).unwrap();
        assert!(!check_file(&link).valid);
        assert!(!check_bytes(&vec![b' '; MAX_DESCRIPTOR_BYTES + 1]).valid);
    }

    #[test]
    fn the_validator_agrees_with_runtime_discovery() {
        // Every fixture the validator accepts is discovered as a user
        // descriptor, and every one it rejects is skipped.
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("runtimes");
        std::fs::create_dir_all(&dir).unwrap();
        let mut accepted = vec![];
        for entry in std::fs::read_dir(FIXTURES).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".json") {
                continue;
            }
            let report = check_file(&entry.path());
            std::fs::copy(entry.path(), dir.join(&name)).unwrap();
            if report.valid {
                accepted.push(report.id.unwrap());
            }
        }
        let mut discovered: Vec<String> = crate::registry::user_descriptors(temp.path())
            .into_iter()
            .map(|descriptor| descriptor.adapter.id)
            .collect();
        accepted.sort();
        discovered.sort();
        assert_eq!(discovered, accepted);
    }
}
