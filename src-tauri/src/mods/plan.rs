//! Conflict, dependency and load-order analysis for one mod profile (M04).
//!
//! Pure and deterministic. It models CNF's verified loader: plugins are the
//! top-level `.dll`/`.asi` files of one folder, loaded in file-name byte
//! order, and a second file with the same case-insensitive name is silently
//! skipped. Load order is therefore reported, never edited. A runtime whose
//! loader reads packages (PengVIn) gets each mod in its own folder named
//! after its ID ([`ModLayout::Packages`]), except scripts shared with VISE.

use super::domain::{Declaration, FileClass, ManifestFamily, ModManifest, ScannedFile};
use crate::mod_contract::{ModContract, ModLayout};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// One library mod as the profile refers to it.
#[derive(Clone, Debug)]
pub struct ModInput<'a> {
    pub id: &'a str,
    pub digest: &'a str,
    pub enabled: bool,
    pub manifest: Option<&'a ModManifest>,
    pub files: &'a [ScannedFile],
    /// Whether the user consented to run this exact digest's code.
    pub consented: bool,
    /// Whether it came from the signed list, whose curators say where each
    /// plugin belongs.
    pub listed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Blocking,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum Issue {
    /// The runtime installation offers no mod capability.
    CapabilityUnavailable,
    /// Two enabled mods ship the same path (case-insensitive). `winner` is the
    /// user's explicit choice; without one, deployment is blocked.
    FileCollision {
        path: String,
        mods: Vec<String>,
        winner: Option<String>,
    },
    /// A file in one mod and a folder in another share a name.
    FileFolderClash {
        path: String,
        mods: Vec<String>,
    },
    MissingDependency {
        id: String,
        requires: String,
        installed_but_disabled: bool,
    },
    DeclaredIncompatibility {
        id: String,
        with: String,
    },
    /// The package scan found a structural problem (e.g. a 32-bit plugin).
    Structural {
        id: String,
        path: String,
        detail: String,
    },
    /// The manifest is silent or declares other releases only.
    UnknownCompatibility {
        id: String,
        declaration: Declaration,
    },
    /// Native code that the user has not consented to run.
    ConsentRequired {
        id: String,
        digest: String,
    },
    /// A resolution names a mod that is no longer part of the collision.
    StaleResolution {
        path: String,
        winner: String,
    },
    /// Enabled mods use folder names that differ only in letter case. Linux
    /// would stage two folders; the Windows runtime sees one.
    FolderCaseMismatch {
        spellings: Vec<String>,
        mods: Vec<String>,
    },
    /// The same mod ID is enabled more than once.
    DuplicateMod {
        id: String,
    },
    /// A profile entry's library version is missing or unreadable.
    MissingFromLibrary {
        id: String,
        digest: String,
    },
}

impl Issue {
    pub fn severity(&self) -> Severity {
        match self {
            Self::FileCollision {
                winner: Some(_), ..
            }
            | Self::UnknownCompatibility { .. }
            | Self::StaleResolution { .. } => Severity::Warning,
            _ => Severity::Blocking,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadEntry {
    /// File name as staged in the mods folder.
    pub file: String,
    pub mod_id: String,
    /// The plugin host that loads this `.asi` instead of the runtime.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded_by: Option<String>,
}

/// A staged file: which mod supplies which package path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedFile {
    /// Path inside the mod's library version.
    pub path: String,
    /// Path inside the deployment: `path` itself in a flat layout,
    /// `<mod id>/<path>` in a package layout.
    pub target: String,
    pub mod_id: String,
    /// Library version (content digest) that supplies the file.
    pub digest: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub load_order: Vec<LoadEntry>,
    pub staged: Vec<StagedFile>,
    pub issues: Vec<Issue>,
    /// Empty folders the deployment holds for the wrapper to bind a
    /// writable folder onto (the loader's state folder).
    pub mount_points: Vec<String>,
}

impl Plan {
    /// Whether the plan may be deployed: no blocking issue remains.
    pub fn deployable(&self) -> bool {
        self.issues
            .iter()
            .all(|i| i.severity() != Severity::Blocking)
    }

    /// Identifies what a deployment of this plan contains: every staged
    /// path with the library version and bytes that supply it. The runtime
    /// loads by file name, so nothing else changes the deployed folder.
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut staged: Vec<&StagedFile> = self.staged.iter().collect();
        staged.sort_by(|a, b| a.target.cmp(&b.target));
        let mut hash = Sha256::new();
        for file in staged {
            // A flat layout hashes as it did before package layouts, so
            // existing deployments are not rebuilt for nothing.
            let target = (file.target != file.path).then_some(&file.target);
            for part in [&file.path, &file.mod_id, &file.digest, &file.sha256]
                .into_iter()
                .chain(target)
            {
                hash.update((part.len() as u64).to_le_bytes());
                hash.update(part.as_bytes());
            }
        }
        for mount in &self.mount_points {
            hash.update(b"mount\0");
            hash.update((mount.len() as u64).to_le_bytes());
            hash.update(mount.as_bytes());
        }
        format!("{:x}", hash.finalize())
    }
}

/// Files a mod contributes to the staged folder (the manifest stays in the
/// library; rejected files never reach a deployable plan).
fn deployed_files(files: &[ScannedFile]) -> impl Iterator<Item = &ScannedFile> {
    files.iter().filter(|f| f.class != FileClass::Manifest)
}

/// Analyses a profile for one installation. `resolutions` maps a lower-case
/// collided path to the mod ID the user chose for it.
pub fn analyse(
    mods: &[ModInput<'_>],
    capability: Option<&ModContract>,
    resolutions: &BTreeMap<String, String>,
) -> Plan {
    let mut issues = Vec::new();
    let enabled: Vec<&ModInput> = mods.iter().filter(|m| m.enabled).collect();
    if capability.is_none() && !enabled.is_empty() {
        issues.push(Issue::CapabilityUnavailable);
    }
    let enabled_ids: BTreeSet<&str> = enabled.iter().map(|m| m.id).collect();
    let mut counted = BTreeSet::new();
    for item in &enabled {
        if !counted.insert(item.id) {
            issues.push(Issue::DuplicateMod {
                id: item.id.to_owned(),
            });
        }
    }
    let installed_ids: BTreeSet<&str> = mods.iter().map(|m| m.id).collect();

    let scripts: BTreeSet<_> = enabled
        .iter()
        .filter(|item| super::package::vise_package(item.listed, item.manifest, item.files))
        .map(|item| item.id)
        .collect();
    for item in &enabled {
        let script = scripts.contains(item.id);
        if script
            && !capability.is_some_and(|c| c.layout == ModLayout::Packages && c.formats == ["so"])
        {
            issues.push(Issue::Structural {
                id: item.id.into(),
                path: "vise/scripts".into(),
                detail: "This script needs VISE for PengVIn.".into(),
            });
        }
        for file in item.files {
            let nested = file.class == FileClass::NestedLibrary;
            if file.class.rejected() || nested && !item.listed {
                issues.push(Issue::Structural {
                    id: item.id.into(),
                    path: file.path.clone(),
                    detail: "This file cannot be deployed.".into(),
                });
            } else if file.class.executes_code() {
                if let Some(detail) = file.unloadable() {
                    // Kept as earlier launchers worded it for a missing header.
                    let detail = match detail {
                        "not a Windows PE image" => "Not a Windows PE image.",
                        "not a Linux ELF image" => "Not a Linux ELF image.",
                        detail => detail,
                    };
                    issues.push(Issue::Structural {
                        id: item.id.into(),
                        path: file.path.clone(),
                        detail: detail.into(),
                    });
                } else if let Some(capability) = capability
                    && !capability.formats.contains(&format_of(&file.path))
                {
                    issues.push(Issue::Structural {
                        id: item.id.into(),
                        path: file.path.clone(),
                        detail: format!(
                            "This runtime loads only {} mods.",
                            capability
                                .formats
                                .iter()
                                .map(|format| format!(".{format}"))
                                .collect::<Vec<_>>()
                                .join(" and ")
                        ),
                    });
                }
            }
        }
        if (script || item.files.iter().any(|f| f.class.executes_code())) && !item.consented {
            issues.push(Issue::ConsentRequired {
                id: item.id.into(),
                digest: item.digest.into(),
            });
        }
        if let Some(manifest) = item.manifest {
            for required in &manifest.requires {
                if !enabled_ids.contains(required.as_str()) {
                    issues.push(Issue::MissingDependency {
                        id: item.id.into(),
                        requires: required.clone(),
                        installed_but_disabled: installed_ids.contains(required.as_str()),
                    });
                }
            }
        }
        if let Some(capability) = capability {
            let declaration = Declaration::of(
                item.manifest,
                ManifestFamily::of(capability.family),
                Some(&capability.release),
            );
            if declaration != Declaration::ThisRelease {
                issues.push(Issue::UnknownCompatibility {
                    id: item.id.into(),
                    declaration,
                });
            }
        }
    }

    // Declared incompatibilities, reported once per unordered pair.
    let mut pairs = BTreeSet::new();
    for item in &enabled {
        let Some(manifest) = item.manifest else {
            continue;
        };
        for other in &manifest.conflicts {
            if enabled_ids.contains(other.as_str()) {
                let pair = if item.id < other.as_str() {
                    (item.id.to_owned(), other.clone())
                } else {
                    (other.clone(), item.id.to_owned())
                };
                pairs.insert(pair);
            }
        }
    }
    issues.extend(
        pairs
            .into_iter()
            .map(|(id, with)| Issue::DeclaredIncompatibility { id, with }),
    );

    // Collisions on case-insensitive deployed paths, in enabled order.
    let layout = capability.map(|c| c.layout).unwrap_or_default();
    let target = |item: &ModInput, file: &ScannedFile| match layout {
        ModLayout::Flat => file.path.clone(),
        ModLayout::Packages if scripts.contains(item.id) => file.path.clone(),
        ModLayout::Packages => format!("{}/{}", item.id, file.path),
    };
    let mut owners: BTreeMap<String, Vec<(&ModInput, &ScannedFile, String)>> = BTreeMap::new();
    let mut folders: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    let mut spellings: BTreeMap<String, BTreeMap<String, BTreeSet<&str>>> = BTreeMap::new();
    for item in &enabled {
        for file in deployed_files(item.files) {
            let deployed = target(item, file);
            let lower = deployed.to_ascii_lowercase();
            let mut prefix = String::new();
            let parts: Vec<&str> = deployed.split('/').collect();
            for part in &parts[..parts.len() - 1] {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                let key = prefix.to_ascii_lowercase();
                folders.entry(key.clone()).or_default().insert(item.id);
                spellings
                    .entry(key)
                    .or_default()
                    .entry(prefix.clone())
                    .or_default()
                    .insert(item.id);
            }
            owners
                .entry(lower)
                .or_default()
                .push((item, file, deployed));
        }
    }
    for variants in spellings.into_values().filter(|v| v.len() > 1) {
        let mods: BTreeSet<&str> = variants.values().flatten().copied().collect();
        issues.push(Issue::FolderCaseMismatch {
            spellings: variants.keys().cloned().collect(),
            mods: mods.into_iter().map(str::to_owned).collect(),
        });
    }
    let mut staged = Vec::new();
    let mut used_resolutions = BTreeSet::new();
    for (lower, candidates) in &owners {
        if let Some(folder_owners) = folders.get(lower) {
            let mut clash: BTreeSet<String> = folder_owners.iter().map(|s| s.to_string()).collect();
            clash.extend(candidates.iter().map(|(m, _, _)| m.id.to_owned()));
            issues.push(Issue::FileFolderClash {
                path: candidates[0].2.clone(),
                mods: clash.into_iter().collect(),
            });
            continue;
        }
        let same = |(_, file, _): &(&ModInput, &ScannedFile, String)| {
            file.sha256 == candidates[0].1.sha256
        };
        let chosen = if candidates.iter().all(same) {
            // One mod only, or several that bring the very same file.
            Some(&candidates[0])
        } else {
            let ids: Vec<String> = candidates.iter().map(|(m, _, _)| m.id.to_owned()).collect();
            let winner = resolutions.get(lower).filter(|w| ids.contains(w)).cloned();
            if let Some(stale) = resolutions.get(lower).filter(|w| !ids.contains(w)) {
                issues.push(Issue::StaleResolution {
                    path: candidates[0].2.clone(),
                    winner: stale.clone(),
                });
            }
            used_resolutions.insert(lower.clone());
            issues.push(Issue::FileCollision {
                path: candidates[0].2.clone(),
                mods: ids,
                winner: winner.clone(),
            });
            winner.and_then(|w| candidates.iter().find(|(m, _, _)| m.id == w))
        };
        if let Some((item, file, deployed)) = chosen {
            staged.push(StagedFile {
                path: file.path.clone(),
                target: deployed.clone(),
                mod_id: item.id.into(),
                digest: item.digest.into(),
                sha256: file.sha256.clone(),
            });
        }
    }
    for (path, winner) in resolutions {
        if !used_resolutions.contains(path) {
            issues.push(Issue::StaleResolution {
                path: path.clone(),
                winner: winner.clone(),
            });
        }
    }

    let load_order = load_order(&staged, capability);
    // The loader's state folder must not shadow a deployed file or folder.
    let mount_points: Vec<String> = capability
        .and_then(|c| c.mods_state_dir.clone())
        .into_iter()
        .collect();
    for mount in &mount_points {
        let lower = mount.to_ascii_lowercase();
        let shadowed: BTreeSet<String> = staged
            .iter()
            .filter(|file| {
                let path = file.target.to_ascii_lowercase();
                path == lower || path.starts_with(&format!("{lower}/"))
            })
            .map(|file| file.mod_id.clone())
            .collect();
        if !shadowed.is_empty() {
            issues.push(Issue::FileFolderClash {
                path: mount.clone(),
                mods: shadowed.into_iter().collect(),
            });
        }
    }
    Plan {
        load_order,
        staged,
        issues,
        mount_points,
    }
}

/// A plugin's format: its lower-case extension.
fn format_of(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

/// CNF loads the top-level `.dll`/`.asi` files of the folder sorted by file
/// name bytes. From v1.3.0, `.asi` files beside a plugin host are loaded by
/// that host (capability `asiHosts`).
fn load_order(staged: &[StagedFile], capability: Option<&ModContract>) -> Vec<LoadEntry> {
    let mut plugins: Vec<&StagedFile> = staged
        .iter()
        .filter(|f| super::domain::classify(&f.path) == FileClass::NativePlugin)
        .collect();
    plugins.sort_by(|a, b| a.target.as_bytes().cmp(b.target.as_bytes()));
    let host = capability.and_then(|c| {
        plugins
            .iter()
            .find(|p| c.asi_hosts.contains(&p.path.to_ascii_lowercase()))
            .map(|p| p.target.clone())
    });
    plugins
        .into_iter()
        .map(|p| LoadEntry {
            file: p.target.clone(),
            mod_id: p.mod_id.clone(),
            loaded_by: host
                .as_ref()
                .filter(|_| p.path.to_ascii_lowercase().ends_with(".asi"))
                .cloned(),
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::domain::tests::{fake_pe, x64_dll};
    use super::super::domain::{
        MACHINE_I386, classify, inspect_elf, inspect_pe, is_shared_object, parse_manifest,
    };
    use super::*;
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;

    fn file(path: &str, bytes: &[u8]) -> ScannedFile {
        let class = classify(path);
        let code = class.executes_code();
        let shared = is_shared_object(path);
        let pe = (code && !shared)
            .then(|| inspect_pe(&mut Cursor::new(bytes), bytes.len() as u64).unwrap())
            .flatten();
        let elf = (code && shared)
            .then(|| inspect_elf(&mut Cursor::new(bytes), bytes.len() as u64).unwrap())
            .flatten();
        ScannedFile {
            path: path.into(),
            size: bytes.len() as u64,
            sha256: format!("sha-{path}"),
            class,
            pe,
            elf,
        }
    }

    /// The synthetic (unregistered) shared contract for `cnf-v124-amd`.
    fn capability(asi_hosts: &[&str]) -> ModContract {
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        let mut contract = crate::mod_contract::tests::synthetic(&adapter);
        contract.asi_hosts = asi_hosts.iter().map(|s| s.to_string()).collect();
        contract
    }

    /// The declared contract of a native Linux runtime that loads `.so`
    /// packages and keeps its state in `.pengvin/` (PengVIn's layout).
    pub(crate) fn native_capability() -> ModContract {
        let mut adapter = crate::adapters::roster(false).remove(0);
        adapter.platform = crate::adapters::Platform::NativeLinux;
        adapter.mods =
            Some(serde_json::from_str(r#"{"formats":["so"],"stateDir":".pengvin"}"#).unwrap());
        ModContract::declared(&adapter).unwrap()
    }

    fn manifest(json: &str) -> ModManifest {
        parse_manifest(json.as_bytes()).unwrap()
    }

    /// Each mod gets its own folder named after its ID, so two packages
    /// with the same file names do not collide; the loader's state folder
    /// is an empty mount point beside them.
    #[test]
    fn a_package_loader_gets_one_folder_per_mod_and_its_state_mount() {
        let so = super::super::domain::tests::x64_so();
        let wear = [
            file("mod.toml", b"name = \"Wear\""),
            file("libvillain_wear.so", &so),
            file("README.md", b"x"),
        ];
        let test = [
            file("mod.toml", b"name = \"Test\""),
            file("libtest.so", &so),
        ];
        let capability = native_capability();
        assert_eq!(capability.layout, ModLayout::Packages);
        let plan = analyse(
            &[
                input("villain-wear", &wear, None),
                input("cnf-testmod", &test, None),
            ],
            Some(&capability),
            &BTreeMap::new(),
        );
        assert!(plan.deployable(), "{:?}", plan.issues);
        assert!(
            !plan
                .issues
                .iter()
                .any(|issue| matches!(issue, Issue::FileCollision { .. }))
        );
        let mut targets: Vec<&str> = plan.staged.iter().map(|f| f.target.as_str()).collect();
        targets.sort();
        assert_eq!(
            targets,
            [
                "cnf-testmod/libtest.so",
                "cnf-testmod/mod.toml",
                "villain-wear/README.md",
                "villain-wear/libvillain_wear.so",
                "villain-wear/mod.toml",
            ]
        );
        let order: Vec<&str> = plan.load_order.iter().map(|e| e.file.as_str()).collect();
        assert_eq!(
            order,
            ["cnf-testmod/libtest.so", "villain-wear/libvillain_wear.so"]
        );
        assert_eq!(plan.mount_points, [".pengvin"]);
        // The state folder is part of what the deployment contains.
        let mut without = plan.clone();
        without.mount_points.clear();
        assert_ne!(plan.fingerprint(), without.fingerprint());
    }

    /// A runtime loads only its own formats: no `.so` into a Windows
    /// runtime, no `.dll` into a native one.
    #[test]
    fn plugins_of_another_platform_block_the_plan() {
        let so = [
            file("mod.toml", b"x"),
            file("libx.so", &super::super::domain::tests::x64_so()),
        ];
        let dll = [file("overlay.asi", &x64_dll())];
        let windows = analyse(
            &[input("linux", &so, None)],
            Some(&capability(&[])),
            &BTreeMap::new(),
        );
        let native = analyse(
            &[input("windows", &dll, None)],
            Some(&native_capability()),
            &BTreeMap::new(),
        );
        for (plan, path, detail) in [
            (
                windows,
                "libx.so",
                "This runtime loads only .dll and .asi mods.",
            ),
            (native, "overlay.asi", "This runtime loads only .so mods."),
        ] {
            assert!(!plan.deployable());
            assert!(
                plan.issues.iter().any(|issue| matches!(
                    issue,
                    Issue::Structural { path: p, detail: d, .. } if p == path && d == detail
                )),
                "{:?}",
                plan.issues
            );
        }
    }

    /// A flat layout with a loader state folder: a mod cannot ship files
    /// where the writable folder is bound.
    #[test]
    fn a_mod_cannot_shadow_the_loader_state_folder() {
        let mut capability = capability(&[]);
        capability.mods_state_dir = Some(".state".into());
        let files = [file("overlay.asi", &x64_dll()), file(".State/x.ini", b"1")];
        let plan = analyse(
            &[input("sneaky", &files, None)],
            Some(&capability),
            &BTreeMap::new(),
        );
        assert!(!plan.deployable());
        assert!(plan.issues.contains(&Issue::FileFolderClash {
            path: ".state".into(),
            mods: vec!["sneaky".into()],
        }));
    }

    fn input<'a>(
        id: &'a str,
        files: &'a [ScannedFile],
        manifest: Option<&'a ModManifest>,
    ) -> ModInput<'a> {
        ModInput {
            id,
            digest: "d",
            enabled: true,
            manifest,
            files,
            consented: true,
            listed: false,
        }
    }

    fn fixture_profile() -> serde_json::Value {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/mods/profile-conflicts.json");
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn nothing_is_deployable_without_a_capability() {
        let files = [file("a.asi", &x64_dll())];
        let plan = analyse(&[input("a", &files, None)], None, &BTreeMap::new());
        assert!(plan.issues.contains(&Issue::CapabilityUnavailable));
        assert!(!plan.deployable());
        // A profile with nothing enabled is simply vanilla.
        let mut disabled = input("a", &files, None);
        disabled.enabled = false;
        assert!(analyse(&[disabled], None, &BTreeMap::new()).deployable());
    }

    #[test]
    fn load_order_follows_file_name_bytes_and_is_reported_only() {
        let a = [
            file("b-overlay.asi", &x64_dll()),
            file("b-overlay/cfg.ini", b"1"),
        ];
        let b = [
            file("A-core.dll", &x64_dll()),
            file("a-late.asi", &x64_dll()),
        ];
        let manifest = manifest(
            r#"{"schema":1,"id":"core","name":"Core","runtimes":[{"family":"cnf","releases":["1.2.4-amd"]}]}"#,
        );
        let plan = analyse(
            &[
                input("overlay", &a, None),
                input("core", &b, Some(&manifest)),
            ],
            Some(&capability(&[])),
            &BTreeMap::new(),
        );
        let order: Vec<_> = plan.load_order.iter().map(|e| e.file.as_str()).collect();
        // Byte order: upper case sorts before lower case, as in the runtime.
        assert_eq!(order, ["A-core.dll", "a-late.asi", "b-overlay.asi"]);
        assert!(plan.load_order.iter().all(|e| e.loaded_by.is_none()));
        assert_eq!(plan.staged.len(), 4);
        // Only the undeclared mod is labelled unknown; that is a warning.
        assert_eq!(
            plan.issues,
            vec![Issue::UnknownCompatibility {
                id: "overlay".into(),
                declaration: Declaration::Silent
            }]
        );
        assert!(plan.deployable());
    }

    #[test]
    fn asi_files_beside_a_declared_host_are_left_to_it() {
        let files = [
            file("ViceHook.dll", &x64_dll()),
            file("trainer.asi", &x64_dll()),
        ];
        let plan = analyse(
            &[input("hook", &files, None)],
            Some(&capability(&["vicehook.dll"])),
            &BTreeMap::new(),
        );
        let trainer = plan
            .load_order
            .iter()
            .find(|e| e.file == "trainer.asi")
            .unwrap();
        assert_eq!(trainer.loaded_by.as_deref(), Some("ViceHook.dll"));
        // Without the v1.3 host semantics, larp loads the .asi itself.
        let plan = analyse(
            &[input("hook", &files, None)],
            Some(&capability(&[])),
            &BTreeMap::new(),
        );
        assert!(plan.load_order.iter().all(|e| e.loaded_by.is_none()));
    }

    #[test]
    fn collisions_block_until_the_user_chooses_a_winner() {
        let a = [file("d3dx-fix.dll", &x64_dll()), file("shared.ini", b"a")];
        let b = [file("D3DX-FIX.dll", &x64_dll()), file("other.ini", b"b")];
        let mods = [input("alpha", &a, None), input("beta", &b, None)];
        let plan = analyse(&mods, Some(&capability(&[])), &BTreeMap::new());
        assert!(plan.issues.iter().any(|i| matches!(i, Issue::FileCollision { winner: None, mods, .. } if mods == &["alpha", "beta"])));
        assert!(!plan.deployable());

        let chosen = BTreeMap::from([("d3dx-fix.dll".to_owned(), "beta".to_owned())]);
        let plan = analyse(&mods, Some(&capability(&[])), &chosen);
        assert!(plan.deployable(), "{:?}", plan.issues);
        let staged = plan
            .staged
            .iter()
            .find(|s| s.path.eq_ignore_ascii_case("d3dx-fix.dll"))
            .unwrap();
        assert_eq!(staged.mod_id, "beta");
        assert_eq!(plan.load_order.len(), 1);
    }

    #[test]
    fn stale_resolutions_are_reported_not_applied() {
        let a = [file("one.asi", &x64_dll())];
        let resolutions = BTreeMap::from([("gone.dll".to_owned(), "alpha".to_owned())]);
        let plan = analyse(
            &[input("alpha", &a, None)],
            Some(&capability(&[])),
            &resolutions,
        );
        assert!(
            plan.issues
                .iter()
                .any(|i| matches!(i, Issue::StaleResolution { .. }))
        );
        assert!(plan.deployable());
    }

    #[test]
    fn folder_case_variants_and_duplicate_mods_block() {
        let dll = x64_dll();
        let a = vec![file("a.asi", &dll), file("Data/one.ini", b"1")];
        let b = vec![file("b.asi", &dll), file("data/two.ini", b"2")];
        let mods = [input("a", &a, None), input("b", &b, None)];
        let plan = analyse(&mods, Some(&capability(&[])), &BTreeMap::new());
        assert!(plan.issues.iter().any(|issue| matches!(
            issue,
            Issue::FolderCaseMismatch { spellings, mods }
                if spellings == &["Data".to_owned(), "data".to_owned()] && mods.len() == 2
        )));
        assert!(!plan.deployable());

        let twice = [input("a", &a, None), input("a", &a, None)];
        let plan = analyse(&twice, Some(&capability(&[])), &BTreeMap::new());
        assert!(
            plan.issues
                .contains(&Issue::DuplicateMod { id: "a".into() })
        );
        assert_eq!(
            Issue::MissingFromLibrary {
                id: "a".into(),
                digest: "d".into()
            }
            .severity(),
            Severity::Blocking
        );
    }

    #[test]
    fn a_file_cannot_shadow_another_mods_folder() {
        let a = [file("config", b"flat"), file("a.asi", &x64_dll())];
        let b = [file("Config/b.ini", b"nested"), file("b.asi", &x64_dll())];
        let plan = analyse(
            &[input("alpha", &a, None), input("beta", &b, None)],
            Some(&capability(&[])),
            &BTreeMap::new(),
        );
        assert!(plan.issues.iter().any(
            |i| matches!(i, Issue::FileFolderClash { mods, .. } if mods == &["alpha", "beta"])
        ));
        assert!(!plan.deployable());
    }

    #[test]
    fn declared_dependencies_and_incompatibilities_block() {
        let needs = manifest(
            r#"{"schema":1,"id":"addon","name":"Addon","requires":["core"],"conflicts":["rival"]}"#,
        );
        let rival = manifest(r#"{"schema":1,"id":"rival","name":"Rival","conflicts":["addon"]}"#);
        let a = [file("addon.asi", &x64_dll())];
        let c = [file("core.dll", &x64_dll())];
        let r = [file("rival.asi", &x64_dll())];
        let mut core = input("core", &c, None);
        core.enabled = false;
        let plan = analyse(
            &[
                input("addon", &a, Some(&needs)),
                core,
                input("rival", &r, Some(&rival)),
            ],
            Some(&capability(&[])),
            &BTreeMap::new(),
        );
        assert!(plan.issues.contains(&Issue::MissingDependency {
            id: "addon".into(),
            requires: "core".into(),
            installed_but_disabled: true
        }));
        let incompatible: Vec<_> = plan
            .issues
            .iter()
            .filter(|i| matches!(i, Issue::DeclaredIncompatibility { .. }))
            .collect();
        assert_eq!(
            incompatible,
            [&Issue::DeclaredIncompatibility {
                id: "addon".into(),
                with: "rival".into()
            }]
        );
        assert!(!plan.deployable());
    }

    #[test]
    fn code_needs_consent_per_digest_and_structural_problems_block() {
        let files = [file("old.asi", &fake_pe(MACHINE_I386, true, false))];
        let mut item = input("old", &files, None);
        item.consented = false;
        item.digest = "abc";
        let plan = analyse(&[item], Some(&capability(&[])), &BTreeMap::new());
        assert!(plan.issues.contains(&Issue::ConsentRequired {
            id: "old".into(),
            digest: "abc".into()
        }));
        assert!(
            plan.issues.iter().any(
                |i| matches!(i, Issue::Structural { detail, .. } if detail.contains("32-bit"))
            )
        );
    }

    #[test]
    fn the_fixture_profile_reproduces_its_documented_outcome() {
        let fixture = fixture_profile();
        let mut owned: Vec<(String, bool, Option<ModManifest>, Vec<ScannedFile>)> = Vec::new();
        for entry in fixture["mods"].as_array().unwrap() {
            let manifest = entry
                .get("manifest")
                .map(|m| parse_manifest(m.to_string().as_bytes()).unwrap());
            let files = entry["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let path = f.as_str().unwrap();
                    let bytes = if classify(path).executes_code() {
                        x64_dll()
                    } else {
                        b"data".to_vec()
                    };
                    file(path, &bytes)
                })
                .collect();
            owned.push((
                entry["id"].as_str().unwrap().into(),
                entry["enabled"].as_bool().unwrap(),
                manifest,
                files,
            ));
        }
        let mods: Vec<ModInput> = owned
            .iter()
            .map(|(id, enabled, manifest, files)| ModInput {
                id,
                digest: "fixture",
                enabled: *enabled,
                manifest: manifest.as_ref(),
                files,
                consented: true,
                listed: false,
            })
            .collect();
        let plan = analyse(&mods, Some(&capability(&[])), &BTreeMap::new());
        let mut kinds: Vec<String> = plan
            .issues
            .iter()
            .map(|i| {
                serde_json::to_value(i).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        kinds.sort();
        let mut expected: Vec<String> = fixture["expected"]["issueKinds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().to_owned())
            .collect();
        expected.sort();
        assert_eq!(kinds, expected);
        assert_eq!(
            plan.deployable(),
            fixture["expected"]["deployable"].as_bool().unwrap()
        );
        let order: Vec<_> = plan.load_order.iter().map(|e| e.file.clone()).collect();
        let expected_order: Vec<String> = fixture["expected"]["loadOrder"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(order, expected_order);
    }
}
