use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

pub const CONTRACT_VERSION: u32 = 1;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum Family {
    Cnf,
    Victory,
    Mock,
}

impl Family {
    pub fn lock(self) -> Option<&'static str> {
        match self {
            Self::Cnf => Some("cnf-larp.lock"),
            Self::Victory => Some("victory-97c995c.lock"),
            Self::Mock => None,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub id: String,
    pub output: String,
    pub internal: String,
    pub upscaler: String,
    pub quality: String,
    pub frame_generation: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionSpec {
    pub id: String,
    pub label: String,
    pub description: String,
    #[serde(skip_serializing)]
    pub env: String,
    pub default: String,
    pub values: BTreeMap<String, String>,
    pub advanced: bool,
    #[serde(default)]
    pub requires_frame_generation: bool,
}

impl OptionSpec {
    pub fn applies_to(&self, mode: &Mode) -> bool {
        !self.requires_frame_generation || mode.frame_generation != "Off"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub enum Preset {
    Recommended,
    Quality,
    #[default]
    Balanced,
    Performance,
    Custom,
}

impl Preset {
    fn key(self) -> Option<&'static str> {
        match self {
            Self::Recommended => Some("Recommended"),
            Self::Quality => Some("Quality"),
            Self::Balanced => Some("Balanced"),
            Self::Performance => Some("Performance"),
            Self::Custom => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub preset: Preset,
    pub mode: String,
    pub options: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub path: String,
    pub line: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub wrapper: String,
    pub hash: String,
    pub modes: Vec<String>,
    pub unsupported_options: Vec<String>,
    #[serde(default)]
    pub victory_recorder: bool,
    pub binary: Option<String>,
    pub binary_hash: Option<String>,
    pub hotkey: Option<String>,
    #[serde(default)]
    pub required_files: BTreeMap<String, String>,
}

impl Recording {
    pub fn available(&self, games: &Path) -> bool {
        let binary_valid = match (&self.binary, &self.binary_hash) {
            (Some(path), Some(hash)) => {
                hash_file(&games.join(path)).is_ok_and(|actual| &actual == hash)
            }
            (None, None) => true,
            _ => false,
        };
        binary_valid
            && reviewed_script(&games.join(&self.wrapper), &self.hash).is_ok()
            && self.required_files.iter().all(|(path, hash)| {
                hash_file(&games.join(path)).is_ok_and(|actual| &actual == hash)
            })
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskSpec {
    pub wrapper: String,
    pub hash: String,
    pub args: Vec<String>,
    pub review: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateReview {
    pub commit: String,
    pub report: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    pub name: String,
    pub kind: &'static str,
    pub path: String,
}

pub fn discover(games: &Path) -> Vec<Discovered> {
    let folders = [
        ("cnf-eval/src", "larp-", "Source checkout"),
        ("cnf-eval/runtime", "app-cnf-v", "Staged runtime"),
    ];
    let mut result = vec![];
    for (relative, prefix, kind) in folders {
        let Ok(dir) = crate::storage::checked_dir(games, Path::new(relative)) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten().take(100) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix)
                || !crate::storage::id(&name)
                || !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || matches!(
                    name.as_str(),
                    "larp-v116-fix"
                        | "app-cnf-v116"
                        | "app-cnf-v117-amd"
                        | "larp-v118-stream"
                        | "app-cnf-v118-stream"
                )
            {
                continue;
            }
            result.push(Discovered {
                path: format!("{relative}/{name}"),
                name,
                kind,
            });
        }
    }
    result.sort_by(|a, b| a.path.cmp(&b.path));
    result
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Adapter {
    pub version: u32,
    pub id: String,
    pub family: Family,
    pub name: String,
    pub revision: String,
    pub provenance: String,
    pub wrapper: String,
    pub wrapper_hash: String,
    pub binary: String,
    pub binary_hash: String,
    pub cache_root: String,
    pub cache_compatibility: String,
    pub profile: String,
    pub save_path: String,
    pub modes: Vec<Mode>,
    pub presets: BTreeMap<String, String>,
    pub options: Vec<OptionSpec>,
    #[serde(default)]
    pub fixed_env: BTreeMap<String, String>,
    pub marker: Option<Marker>,
    pub ray_tracing: Option<String>,
    #[serde(default)]
    pub experimental: bool,
    #[serde(default)]
    pub opt_in: bool,
    #[serde(default)]
    pub detailed_timing: bool,
    #[serde(default)]
    pub shared_save_risk: bool,
    pub recording: Option<Recording>,
    #[serde(default)]
    pub capture: bool,
    pub benchmark: Option<TaskSpec>,
    pub shader_preparation: Option<TaskSpec>,
    pub update_review: Option<UpdateReview>,
    #[serde(default)]
    pub cnf_memory_watchdog: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeView<'a> {
    pub id: &'a str,
    pub family: Family,
    pub name: &'a str,
    pub revision: &'a str,
    pub provenance: &'a str,
    pub hash: Option<String>,
    pub expected_hash: &'a str,
    pub cache_compatibility: &'a str,
    pub cache: &'static str,
    pub launch_issue: Option<String>,
    pub experimental: bool,
    pub opt_in: bool,
    pub detailed_timing: bool,
    pub retained_mips_mib: Option<u32>,
    pub ray_tracing: Option<&'a str>,
    pub profile: &'a str,
    pub modes: &'a [Mode],
    pub presets: &'a BTreeMap<String, String>,
    pub options: &'a [OptionSpec],
    pub recording_modes: &'a [String],
    pub recording_hotkey: Option<&'a str>,
    pub recording_unsupported_options: &'a [String],
    pub capture: bool,
    pub benchmark: bool,
    pub shader_preparation: bool,
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut sha = Sha256::new();
    let mut file = crate::storage::regular_file(path)?;
    io::copy(&mut file, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

pub fn reviewed_script(path: &Path, expected: &str) -> Result<Vec<u8>, String> {
    let mut script = Vec::new();
    crate::storage::regular_file(path)
        .and_then(|file| file.take(128 * 1024).read_to_end(&mut script))
        .map_err(|e| format!("Cannot read audited wrapper: {e}"))?;
    if format!("{:x}", Sha256::digest(&script)) != expected {
        return Err(
            "Wrapper changed since review. Launch is disabled until the adapter is reviewed."
                .into(),
        );
    }
    Ok(script)
}

impl Adapter {
    /// Every runtime-relative path this adapter reads or writes.
    pub fn paths(&self) -> Vec<&str> {
        let mut paths = vec![
            self.wrapper.as_str(),
            self.binary.as_str(),
            self.cache_root.as_str(),
            self.save_path.as_str(),
        ];
        paths.extend(self.marker.iter().map(|marker| marker.path.as_str()));
        if let Some(recording) = &self.recording {
            paths.push(&recording.wrapper);
            paths.extend(recording.binary.as_deref());
            paths.extend(recording.required_files.keys().map(String::as_str));
        }
        paths.extend(
            [&self.benchmark, &self.shader_preparation]
                .into_iter()
                .flatten()
                .map(|task| task.wrapper.as_str()),
        );
        paths
    }

    pub fn task(&self, kind: crate::session::LaunchKind) -> Option<&TaskSpec> {
        use crate::session::LaunchKind;
        match kind {
            LaunchKind::Benchmark => self.benchmark.as_ref(),
            LaunchKind::PrepareShaders => self.shader_preparation.as_ref(),
            _ => None,
        }
        .filter(|recipe| !recipe.review.trim().is_empty())
    }

    pub fn accepts_update(&self, revision: &str, sha: &str) -> bool {
        self.binary_hash == sha
            && self
                .update_review
                .as_ref()
                .is_some_and(|review| review.commit == revision && !review.report.trim().is_empty())
    }

    pub fn defaults(&self) -> Settings {
        self.named_settings(Preset::Recommended)
            .or_else(|| self.named_settings(Preset::Balanced))
            .expect("adapter must define a Balanced preset")
    }

    pub fn named_settings(&self, preset: Preset) -> Option<Settings> {
        Some(Settings {
            preset,
            mode: self.presets.get(preset.key()?)?.clone(),
            options: self
                .options
                .iter()
                .map(|o| (o.id.clone(), o.default.clone()))
                .collect(),
        })
    }

    pub fn reconcile_settings(&self, current: &mut Settings, legacy: bool) {
        let defaults = self.defaults();
        if legacy && self.id == "cnf-v117-amd" && current.preset == Preset::Balanced {
            let mut old = defaults.clone();
            old.preset = Preset::Balanced;
            if *current == old {
                *current = defaults;
                return;
            }
            old.mode = "1440p-fg-bal".into();
            old.options.insert("exposure".into(), "0".into());
            if *current == old {
                *current = defaults;
                return;
            }
        }
        current.options.retain(|id, value| {
            self.options
                .iter()
                .any(|option| option.id == *id && option.values.contains_key(value))
        });
        for (id, value) in defaults.options {
            current.options.entry(id).or_insert(value);
        }
        if !self.modes.iter().any(|mode| mode.id == current.mode) {
            current.mode = defaults.mode;
        }
        if self.validate(current).is_err() {
            current.preset = Preset::Custom;
        }
    }

    pub fn validate<'a>(&'a self, settings: &Settings) -> Result<&'a Mode, String> {
        let mode = self
            .modes
            .iter()
            .find(|mode| mode.id == settings.mode)
            .ok_or("Unsupported graphics combination")?;
        for (id, value) in &settings.options {
            if !self
                .options
                .iter()
                .any(|o| &o.id == id && o.values.contains_key(value))
            {
                return Err(format!("Unsupported value for {id}"));
            }
        }
        if settings.preset != Preset::Custom
            && self.named_settings(settings.preset).is_none_or(|named| {
                named.mode != settings.mode || named.options != settings.options
            })
        {
            return Err(
                "The named preset does not match these settings. Select Custom for overrides."
                    .into(),
            );
        }
        Ok(mode)
    }

    pub fn cache_status(&self, games: &Path) -> &'static str {
        if self.family == Family::Mock {
            return "Synthetic";
        }
        if let Some(marker) = &self.marker {
            let compatible = fs::read_to_string(games.join(&marker.path))
                .is_ok_and(|value| value.lines().any(|line| line == marker.line));
            if !compatible {
                return "Incompatible";
            }
        }
        let populated = |part| {
            fs::read_dir(games.join(&self.cache_root).join(part))
                .is_ok_and(|mut entries| entries.any(|entry| entry.is_ok()))
        };
        if populated("shaders") && populated("pipelines") {
            "Present"
        } else {
            "Incomplete"
        }
    }

    pub fn view(&self, games: &Path) -> RuntimeView<'_> {
        let real = self.family != Family::Mock;
        let hash = real
            .then(|| hash_file(&games.join(&self.binary)).ok())
            .flatten();
        let cache = self.cache_status(games);
        let launch_issue = if !real {
            None
        } else if hash.as_deref() != Some(&self.binary_hash) {
            Some(if hash.is_none() {
                "Runtime executable is missing".into()
            } else {
                "Runtime executable hash differs from the reviewed build".into()
            })
        } else if self.shared_save_risk {
            Some("This experimental wrapper shares Final saves. Launch is disabled until it has an isolated save profile.".into())
        } else if cache == "Incompatible" {
            Some("The expected cache compatibility marker is missing".into())
        } else if self.opt_in
            && crate::storage::checked_dir(games, Path::new(&self.save_path)).is_err()
        {
            Some("The experimental build needs its initialized, isolated save directory.".into())
        } else {
            reviewed_script(&games.join(&self.wrapper), &self.wrapper_hash).err()
        };
        let recording = self
            .recording
            .as_ref()
            .filter(|recording| real && recording.available(games));
        RuntimeView {
            id: &self.id,
            family: self.family,
            name: &self.name,
            revision: &self.revision,
            provenance: &self.provenance,
            hash,
            expected_hash: &self.binary_hash,
            cache_compatibility: &self.cache_compatibility,
            cache,
            launch_issue,
            experimental: self.experimental,
            opt_in: self.opt_in,
            detailed_timing: self.detailed_timing,
            retained_mips_mib: self
                .fixed_env
                .get("CNF_KEPT_MIPS_MB")
                .and_then(|value| value.parse().ok()),
            ray_tracing: self.ray_tracing.as_deref(),
            profile: &self.profile,
            modes: &self.modes,
            presets: &self.presets,
            options: &self.options,
            recording_modes: recording.map_or(&[], |rec| &rec.modes),
            recording_hotkey: if real {
                recording.map(|rec| rec.hotkey.as_deref().unwrap_or("F9"))
            } else {
                Some("F8")
            },
            recording_unsupported_options: recording.map_or(&[], |rec| &rec.unsupported_options),
            capture: self.capture
                && real
                && games
                    .join("victory-xmem-build-97c995c/deps/mesa-inst-sqtt")
                    .is_dir(),
            benchmark: !real
                || self
                    .task(crate::session::LaunchKind::Benchmark)
                    .is_some_and(|task| {
                        reviewed_script(&games.join(&task.wrapper), &task.hash).is_ok()
                    }),
            shader_preparation: !real
                || self
                    .task(crate::session::LaunchKind::PrepareShaders)
                    .is_some_and(|task| {
                        reviewed_script(&games.join(&task.wrapper), &task.hash).is_ok()
                    }),
        }
    }
}

pub fn roster(mock: bool) -> Vec<Adapter> {
    let manifests = [
        include_str!("../adapters/cnf-v117-amd.json"),
        include_str!("../adapters/victory-hwrt.json"),
        include_str!("../adapters/cnf-v118-stream.json"),
    ];
    let mut roster: Vec<Adapter> = manifests
        .iter()
        .map(|manifest| {
            let adapter: Adapter = serde_json::from_str(manifest).expect("bundled adapter schema");
            assert_eq!(adapter.version, CONTRACT_VERSION);
            assert!(
                adapter
                    .options
                    .iter()
                    .all(|option| !option.env.contains("KEPT_MIPS"))
            );
            assert!(adapter.fixed_env.iter().all(|(name, value)| {
                !name.contains("KEPT_MIPS")
                    || (adapter.id == "cnf-v118-stream"
                        && name == "CNF_KEPT_MIPS_MB"
                        && value == "1024")
            }));
            adapter
        })
        .collect();
    if mock {
        // Keep the entire dev session on synthetic data, even when real installs exist.
        let mut sample = roster.remove(0);
        sample.id = "mock".into();
        sample.family = Family::Mock;
        sample.name = "CNF · Mock runtime".into();
        sample.revision = "Synthetic dataset".into();
        sample.provenance = "VI Launcher development fixture".into();
        sample.cache_compatibility = "Mock adapter v1".into();
        sample.profile = "mock".into();
        sample.save_path = "mock-saves".into();
        sample.binary_hash.clear();
        sample.recording = None;
        sample.cnf_memory_watchdog = false;
        let mut candidate = sample.clone();
        candidate.id = "mock-candidate".into();
        candidate.name = "CNF · Mock candidate".into();
        candidate.revision = crate::research::MOCK_REVISION.into();
        candidate.binary_hash = format!("{:x}", Sha256::digest(crate::research::mock_executable()));
        candidate.update_review = Some(UpdateReview {
            commit: crate::research::MOCK_REVISION.into(),
            report: "Synthetic-only approved fixture".into(),
        });
        return vec![sample, candidate];
    }
    roster
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_retained_builds_are_registered_for_real_launches() {
        let roster = roster(false);
        assert_eq!(
            roster.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["cnf-v117-amd", "victory-hwrt", "cnf-v118-stream"]
        );
        assert!(
            roster
                .iter()
                .all(|a| a.shader_preparation.is_none() && !a.capture)
        );
    }

    #[test]
    fn v117_uses_its_own_pins_and_no_cnf_profile_enables_aggressive_mip_eviction() {
        let roster = roster(false);
        let amd = roster
            .iter()
            .find(|adapter| adapter.id == "cnf-v117-amd")
            .unwrap();
        assert!(amd.cnf_memory_watchdog);
        let recorder = amd.recording.as_ref().unwrap();
        assert_eq!(recorder.hotkey.as_deref(), Some("F8"));
        assert_ne!(recorder.hash, amd.wrapper_hash);
        assert!(amd.cache_root.ends_with("/cache-v117-amd"));
        let defaults = amd.defaults();
        let mode = amd.validate(&defaults).unwrap();
        assert_eq!(mode.id, "1440p-fg-qual");
        assert_eq!(defaults.options["display"], "borderless");
        assert_eq!(defaults.options["console"], "series-x");
        assert_eq!(defaults.options["exposure"], "1");
        assert_eq!(defaults.options["fg-generator"], "fsr");
        assert_eq!(defaults.options["sparse"], "0");
        assert_eq!(defaults.options["alias"], "1");
        assert!(recorder.modes.contains(&mode.id));
        assert!(
            roster
                .iter()
                .filter(|adapter| adapter.family == Family::Cnf)
                .all(|adapter| adapter
                    .options
                    .iter()
                    .all(|option| !option.env.contains("KEPT_MIPS")))
        );
    }

    #[test]
    fn recording_rejects_missing_or_changed_sdk_files() {
        let games = tempfile::tempdir().unwrap();
        let wrapper = games.path().join("record.sh");
        fs::write(&wrapper, b"#!/usr/bin/bash\n").unwrap();
        let sdk = games.path().join("sdk.dll");
        fs::write(&sdk, b"reviewed recording SDK").unwrap();
        let recording = Recording {
            wrapper: "record.sh".into(),
            hash: hash_file(&wrapper).unwrap(),
            modes: vec![],
            unsupported_options: vec![],
            victory_recorder: false,
            binary: None,
            binary_hash: None,
            hotkey: None,
            required_files: [("sdk.dll".into(), hash_file(&sdk).unwrap())].into(),
        };
        assert!(recording.available(games.path()));
        fs::write(&sdk, b"changed").unwrap();
        assert!(!recording.available(games.path()));
        fs::remove_file(sdk).unwrap();
        assert!(!recording.available(games.path()));
    }
}
