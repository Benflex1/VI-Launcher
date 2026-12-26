//! Mod domain types, `vi-mod.json` validation, file classification, PE
//! inspection and package scanning.
//!
//! The only supported mechanism is CNF's native plugin loader (`.dll`/`.asi`
//! from a `mods` folder, see `docs/archive/MOD-SUPPORT-RESEARCH.md`). The reviewed
//! wrappers disable it with `LARP_NO_MODS=1`, so [`assess`] reports every
//! current runtime as unavailable; it never infers support and takes
//! availability only from the shared [`crate::mod_contract::ModSupport`].

use crate::adapters::{Adapter, Family};
use crate::cancel::CancelToken;
use crate::mod_contract::{ModContract, ModSupport};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::FileTypeExt;
use std::path::{Component, Path};

/// Optional launcher-side manifest inside a mod package.
pub const MANIFEST_FILE: &str = "vi-mod.json";
pub const MANIFEST_SCHEMA: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_TEXT: usize = 200;
const MAX_DESCRIPTION: usize = 2000;
const MAX_LIST: usize = 32;

// The largest listed mods have 1 GB in one archive or some thousand files.
pub const MAX_PACKAGE_FILES: usize = 16_384;
pub const MAX_PACKAGE_DEPTH: usize = 8;
pub const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Runtime availability

/// Why a runtime installation can or cannot use mods. `Available` is only
/// ever derived from the shared capability (a reviewed contract or a
/// trusted runtime's declaration)
/// ([`crate::mod_contract::ModSupport`]); the research findings below only
/// explain why a runtime without one cannot use mods.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Availability {
    Available {
        contract: Box<ModContract>,
    },
    /// A reviewed contract exists but is not usable (not reviewed, wrapper
    /// mismatch, not verified end to end, or invalid).
    Unavailable {
        reason: String,
    },
    /// The build contains a loader but no reviewed wrapper enables it.
    LoaderDisabled {
        reason: String,
    },
    /// No loader exists in this build or runtime family.
    NoLoader {
        reason: String,
    },
    /// The launcher has no research for this build (user descriptors).
    Unknown {
        reason: String,
    },
}

impl Availability {
    pub fn contract(&self) -> Option<&ModContract> {
        match self {
            Self::Available { contract, .. } => Some(contract),
            _ => None,
        }
    }

    /// Why the runtime cannot use mods.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Available { .. } => None,
            Self::Unavailable { reason }
            | Self::LoaderDisabled { reason }
            | Self::NoLoader { reason }
            | Self::Unknown { reason } => Some(reason),
        }
    }
}

/// CNF adapters whose source contains the native plugin loader (verified for
/// the v1.1.8-stream, v1.2.3-linux.1 and v1.2.4-linux bases).
const CNF_WITH_LOADER: &[&str] = &["cnf-v118-stream", "cnf-v123-amd", "cnf-v124-amd"];
/// CNF adapters built from source without the loader.
const CNF_WITHOUT_LOADER: &[&str] = &["cnf-v117-amd"];

/// Assesses mod availability for one installation from the shared
/// [`ModSupport`]. Support is never inferred from research: without a
/// reviewed, verified contract no runtime is `Available`.
pub fn assess(adapter: &Adapter, support: &ModSupport) -> Availability {
    match support {
        ModSupport::Available { contract } => {
            return Availability::Available {
                contract: contract.clone(),
            };
        }
        ModSupport::Unavailable { reason, .. } => {
            return Availability::Unavailable {
                reason: (*reason).to_owned(),
            };
        }
        ModSupport::Undeclared => {}
    }
    match adapter.family {
        Family::Victory => Availability::NoLoader {
            reason: "VIctory builds have no mod loader.".into(),
        },
        Family::Mock => Availability::NoLoader {
            reason: "The synthetic runtime does not load mods.".into(),
        },
        Family::Cnf if CNF_WITH_LOADER.contains(&adapter.id.as_str()) => {
            Availability::LoaderDisabled {
                reason: "This build can load .dll/.asi mods, but its reviewed launch wrapper \
                         disables them (LARP_NO_MODS=1). A reviewed modded launch mode is required."
                    .into(),
            }
        }
        Family::Cnf if CNF_WITHOUT_LOADER.contains(&adapter.id.as_str()) => {
            Availability::NoLoader {
                reason: "This CNF build predates the mod loader.".into(),
            }
        }
        Family::Cnf => Availability::Unknown {
            reason: "Mod support for this build has not been researched.".into(),
        },
    }
}

// ---------------------------------------------------------------------------
// Manifest

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManifestFamily {
    Cnf,
    Victory,
}

impl ManifestFamily {
    /// The manifest family a runtime family is declared as; the synthetic
    /// runtime has none.
    pub fn of(family: Family) -> Option<Self> {
        match family {
            Family::Cnf => Some(Self::Cnf),
            Family::Victory => Some(Self::Victory),
            Family::Mock => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeTarget {
    pub family: ManifestFamily,
    #[serde(default)]
    pub releases: Vec<String>,
}

/// `vi-mod.json`: a launcher convention, not an upstream format. Every
/// statement in it is the author's declaration, never verified compatibility.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModManifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub runtimes: Vec<RuntimeTarget>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
}

/// Mod and library identifiers share the launcher's ID alphabet.
pub fn valid_id(value: &str) -> bool {
    crate::storage::id(value)
}

fn text_problem(field: &str, value: &str, limit: usize) -> Option<String> {
    if value.trim().is_empty() {
        Some(format!("{field} is empty"))
    } else if value.chars().count() > limit {
        Some(format!("{field} is longer than {limit} characters"))
    } else if value.chars().any(|c| c.is_control() && c != '\n') {
        Some(format!("{field} contains control characters"))
    } else {
        None
    }
}

impl ModManifest {
    /// Returns every rule the manifest breaks; empty means valid.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.schema != MANIFEST_SCHEMA {
            problems.push(format!(
                "Unsupported manifest schema {} (this launcher reads schema {MANIFEST_SCHEMA})",
                self.schema
            ));
        }
        if !valid_id(&self.id) {
            problems.push("id must be 1–100 letters, digits, '-' or '_'".into());
        }
        problems.extend(text_problem("name", &self.name, MAX_TEXT));
        for (field, value) in [("version", &self.version), ("license", &self.license)] {
            if let Some(value) = value {
                problems.extend(text_problem(field, value, MAX_TEXT));
            }
        }
        if let Some(description) = &self.description {
            problems.extend(text_problem("description", description, MAX_DESCRIPTION));
        }
        for (field, list) in [
            ("authors", &self.authors),
            ("requires", &self.requires),
            ("conflicts", &self.conflicts),
        ] {
            if list.len() > MAX_LIST {
                problems.push(format!("{field} has more than {MAX_LIST} entries"));
            }
        }
        for author in &self.authors {
            problems.extend(text_problem("author", author, MAX_TEXT));
        }
        for (field, list) in [("requires", &self.requires), ("conflicts", &self.conflicts)] {
            for id in list {
                if !valid_id(id) {
                    problems.push(format!("{field} entry '{id}' is not a valid mod id"));
                } else if id == &self.id {
                    problems.push(format!("{field} names the mod itself"));
                }
            }
        }
        if let Some(both) = self.requires.iter().find(|id| self.conflicts.contains(id)) {
            problems.push(format!("'{both}' is both required and conflicting"));
        }
        if self.runtimes.len() > MAX_LIST {
            problems.push(format!("runtimes has more than {MAX_LIST} entries"));
        }
        for target in &self.runtimes {
            if target.releases.len() > MAX_LIST {
                problems.push(format!(
                    "runtime releases have more than {MAX_LIST} entries"
                ));
            }
            for release in &target.releases {
                problems.extend(text_problem("runtime release", release, MAX_TEXT));
            }
        }
        if let Some(homepage) = &self.homepage
            && (!homepage.starts_with("https://")
                || homepage.len() > 500
                || homepage
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control()))
        {
            problems.push("homepage must be an https:// URL without spaces".into());
        }
        problems
    }

    /// What the manifest declares about one reviewed release.
    pub fn declares(&self, family: ManifestFamily, release: &str) -> Declaration {
        if self.runtimes.is_empty() {
            return Declaration::Silent;
        }
        let family_targets: Vec<_> = self
            .runtimes
            .iter()
            .filter(|t| t.family == family)
            .collect();
        if family_targets.is_empty() {
            return Declaration::OtherRuntimes;
        }
        if family_targets
            .iter()
            .any(|t| t.releases.is_empty() || t.releases.iter().any(|r| r == release))
        {
            Declaration::ThisRelease
        } else {
            Declaration::OtherReleases
        }
    }
}

/// A manifest's runtime declaration for one release. Even `ThisRelease` is
/// only the author's claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Declaration {
    Silent,
    ThisRelease,
    OtherReleases,
    OtherRuntimes,
}

impl Declaration {
    /// What a package says about a runtime, whose family and release may be
    /// unknown.
    pub fn of(
        manifest: Option<&ModManifest>,
        family: Option<ManifestFamily>,
        release: Option<&str>,
    ) -> Self {
        match (manifest, family.zip(release)) {
            (Some(manifest), Some((family, release))) => manifest.declares(family, release),
            (Some(manifest), None) if !manifest.runtimes.is_empty() => Self::OtherRuntimes,
            _ => Self::Silent,
        }
    }
}

/// Parses and validates `vi-mod.json` bytes.
pub fn parse_manifest(bytes: &[u8]) -> Result<ModManifest, Vec<String>> {
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(vec![format!("{MANIFEST_FILE} is larger than 64 KiB")]);
    }
    let manifest: ModManifest = serde_json::from_slice(bytes)
        .map_err(|error| vec![format!("{MANIFEST_FILE} is invalid: {error}")])?;
    let problems = manifest.problems();
    if problems.is_empty() {
        Ok(manifest)
    } else {
        Err(problems)
    }
}

// ---------------------------------------------------------------------------
// File classification

/// What a file inside a mod package is, for the native plugin mechanisms:
/// CNF's `.dll`/`.asi` loader and PengVIn's `.so` packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileClass {
    /// Top-level `.dll`/`.asi`/`.so`: loaded by the runtime. Executes code.
    NativePlugin,
    /// A library below the top level: neither loader recurses, so it is not
    /// loaded by the runtime (it may be loaded by another plugin).
    NestedLibrary,
    /// Any other regular file. Copied, never loaded by the runtime.
    Data,
    /// The optional `vi-mod.json`.
    Manifest,
    /// Installers and scripts. Rejected: never auto-run.
    Installer,
    /// Shadows a wrapper-provided or loader-special module. Rejected.
    ProtectedName,
    /// Shader replacement files; the reviewed set is integrity-pinned. Rejected.
    ShaderReplacement,
    /// Game archives; no runtime mechanism and the game mount is read-only. Rejected.
    GameArchive,
}

impl FileClass {
    pub fn rejected(self) -> bool {
        matches!(
            self,
            Self::Installer | Self::ProtectedName | Self::ShaderReplacement | Self::GameArchive
        )
    }

    pub fn executes_code(self) -> bool {
        matches!(self, Self::NativePlugin | Self::NestedLibrary)
    }
}

const INSTALLER_EXTENSIONS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "ps1", "psm1", "sh", "vbs", "vbe", "js", "jse", "wsf", "com",
    "scr", "lnk", "reg", "pif", "cpl", "desktop", "appimage", "run",
];
/// Wrapper-provided runtime DLLs and loader-special names (research §Protected).
const PROTECTED_NAMES: &[&str] = &[
    "winmm.dll",
    "mfgunlocker.dll",
    "d3d12.dll",
    "d3d12core.dll",
    "dxgi.dll",
    "d3dcompiler_47.dll",
    "larp.exe",
];
const PROTECTED_PREFIXES: &[&str] = &["amd_fidelityfx_", "sl."];

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// Classifies one package-relative path (components joined with `/`).
pub fn classify(relative: &str) -> FileClass {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let lower = name.to_ascii_lowercase();
    let top_level = !relative.contains('/');
    if top_level && lower == MANIFEST_FILE {
        return FileClass::Manifest;
    }
    let ext = extension(&lower);
    let library = matches!(ext.as_deref(), Some("dll" | "asi" | "so"));
    if library
        && (PROTECTED_NAMES.contains(&lower.as_str())
            || PROTECTED_PREFIXES.iter().any(|p| lower.starts_with(p)))
    {
        return FileClass::ProtectedName;
    }
    match ext.as_deref() {
        Some("dll" | "asi" | "so") if top_level => FileClass::NativePlugin,
        Some("dll" | "asi" | "so") => FileClass::NestedLibrary,
        Some("dxil" | "views" | "interface") => FileClass::ShaderReplacement,
        Some("rpf") => FileClass::GameArchive,
        Some(ext) if INSTALLER_EXTENSIONS.contains(&ext) => FileClass::Installer,
        _ => FileClass::Data,
    }
}

// ---------------------------------------------------------------------------
// PE inspection

/// Header facts of a Windows image. Read only; nothing is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeInfo {
    pub machine: u16,
    pub pe32_plus: bool,
    pub dll: bool,
}

pub const MACHINE_X64: u16 = 0x8664;
pub const MACHINE_I386: u16 = 0x014c;

impl PeInfo {
    /// Whether `larp.exe` (an x64 process) can load this image as a plugin.
    pub fn loadable_x64_plugin(&self) -> bool {
        self.machine == MACHINE_X64 && self.pe32_plus && self.dll
    }

    pub fn describe(&self) -> &'static str {
        match (self.machine, self.dll) {
            (MACHINE_X64, true) if self.pe32_plus => "x64 DLL",
            (MACHINE_X64, false) => "x64 executable image, not a DLL",
            (MACHINE_I386, _) => "32-bit x86 image; cannot load into the 64-bit runtime",
            _ => "PE image for an unsupported machine",
        }
    }
}

/// Reads the PE header of `reader`. `None` means not a PE image.
pub fn inspect_pe(reader: &mut (impl Read + Seek), len: u64) -> io::Result<Option<PeInfo>> {
    if len < 64 {
        return Ok(None);
    }
    let mut dos = [0u8; 64];
    reader.seek(SeekFrom::Start(0))?;
    reader.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(None);
    }
    let offset = u64::from(u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]));
    if offset < 64 || offset.saturating_add(26) > len {
        return Ok(None);
    }
    let mut header = [0u8; 26];
    reader.seek(SeekFrom::Start(offset))?;
    reader.read_exact(&mut header)?;
    if &header[..4] != b"PE\0\0" {
        return Ok(None);
    }
    let machine = u16::from_le_bytes([header[4], header[5]]);
    let characteristics = u16::from_le_bytes([header[22], header[23]]);
    let magic = u16::from_le_bytes([header[24], header[25]]);
    Ok(Some(PeInfo {
        machine,
        pe32_plus: magic == 0x020b,
        dll: characteristics & 0x2000 != 0,
    }))
}

// ---------------------------------------------------------------------------
// ELF inspection

/// Header facts of a Linux ELF image. Read only; nothing is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ElfInfo {
    pub machine: u16,
    /// ELFCLASS64, little-endian.
    pub elf64_le: bool,
    /// `ET_DYN`: a shared object (a library or a position-independent
    /// executable; the loader's `dlopen` decides which it accepts).
    pub shared: bool,
}

pub const ELF_MACHINE_X86_64: u16 = 62;

impl ElfInfo {
    /// Whether PengVIn (an x86-64 process) can `dlopen` this image.
    pub fn loadable_x64_library(&self) -> bool {
        self.elf64_le && self.machine == ELF_MACHINE_X86_64 && self.shared
    }

    pub fn describe(&self) -> &'static str {
        if !self.elf64_le {
            "32-bit or big-endian ELF image; cannot load into the 64-bit runtime"
        } else if self.machine != ELF_MACHINE_X86_64 {
            "ELF image for another processor than x86-64"
        } else if !self.shared {
            "x86-64 ELF executable or object, not a shared library"
        } else {
            "x86-64 shared library"
        }
    }
}

/// Reads the ELF header of `reader`. `None` means not an ELF image.
pub fn inspect_elf(reader: &mut (impl Read + Seek), len: u64) -> io::Result<Option<ElfInfo>> {
    if len < 20 {
        return Ok(None);
    }
    let mut header = [0u8; 20];
    reader.seek(SeekFrom::Start(0))?;
    reader.read_exact(&mut header)?;
    if &header[..4] != b"\x7fELF" {
        return Ok(None);
    }
    let elf64_le = header[4] == 2 && header[5] == 1;
    let half = |at: usize| {
        if header[5] == 2 {
            u16::from_be_bytes([header[at], header[at + 1]])
        } else {
            u16::from_le_bytes([header[at], header[at + 1]])
        }
    };
    Ok(Some(ElfInfo {
        machine: half(18),
        elf64_le,
        shared: half(16) == 3,
    }))
}

/// Whether a file starts with the DOS `MZ` signature that every Windows
/// image needs, or the ELF signature of a Linux one. Deliberately looser
/// than [`inspect_pe`] and [`inspect_elf`]: the loader accepts headers that
/// parser rejects (overlapping or tiny images), so a data file is treated as
/// possibly executable on the signature alone.
fn starts_like_executable(reader: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut magic = [0u8; 4];
    reader.seek(SeekFrom::Start(0))?;
    let mut read = 0;
    while read < magic.len() {
        match reader.read(&mut magic[read..])? {
            0 => break,
            n => read += n,
        }
    }
    Ok(magic[..read].starts_with(b"MZ") || magic[..read] == *b"\x7fELF")
}

/// Whether a package path names a Linux shared library (`.so`).
pub fn is_shared_object(path: &str) -> bool {
    extension(&path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase()).as_deref()
        == Some("so")
}

// ---------------------------------------------------------------------------
// Package scanning

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScannedFile {
    /// Package-relative path with `/` separators.
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub class: FileClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pe: Option<PeInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elf: Option<ElfInfo>,
}

impl ScannedFile {
    /// Why this native plugin cannot load into its runtime, if it cannot:
    /// an x64 PE DLL for a `.dll`/`.asi`, an x86-64 ELF shared library for
    /// a `.so`.
    pub fn unloadable(&self) -> Option<&'static str> {
        if is_shared_object(&self.path) {
            match self.elf {
                Some(elf) if elf.loadable_x64_library() => None,
                Some(elf) => Some(elf.describe()),
                None => Some("not a Linux ELF image"),
            }
        } else {
            match self.pe {
                Some(pe) if pe.loadable_x64_plugin() => None,
                Some(pe) => Some(pe.describe()),
                None => Some("not a Windows PE image"),
            }
        }
    }
}

/// Version identity of a mod package: SHA-256 over every file's
/// package-relative path, size and content digest, in path byte order.
/// Unlike a raw tree digest it ignores empty folders and file modes, which the
/// runtime never observes, so a folder and its isolated library copy agree.
pub fn content_digest(files: &[ScannedFile]) -> String {
    let mut sorted: Vec<&ScannedFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    let mut sha = Sha256::new();
    sha.update(b"vi-launcher/mod-content/v1\0");
    for file in sorted {
        sha.update((file.path.len() as u64).to_le_bytes());
        sha.update(file.path.as_bytes());
        sha.update(file.size.to_le_bytes());
        sha.update(file.sha256.as_bytes());
    }
    format!("{:x}", sha.finalize())
}

/// A lower-case hex SHA-256 digest.
pub fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Derives a mod ID from a folder or archive name when the package has no
/// manifest: lower case, runs of other characters become `-`, at most 64.
pub fn derive_mod_id(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let stem = [".tar.gz", ".tgz", ".zip"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    let mut id = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            id.push(c);
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let id: String = id.trim_matches('-').chars().take(64).collect();
    let id = id.trim_end_matches('-').to_owned();
    valid_id(&id).then_some(id)
}

/// The package root inside a selected folder: the folder itself, or its only
/// entry when that is a real folder and nothing else is beside it (the common
/// "one wrapper folder" layout). Links are never followed.
pub fn package_root(selected: &Path) -> io::Result<std::path::PathBuf> {
    if !fs::symlink_metadata(selected)?.is_dir() {
        return Err(io::Error::other(
            "Select a real folder, not a link or a file",
        ));
    }
    let mut entries = fs::read_dir(selected)?
        .take(2)
        .collect::<io::Result<Vec<_>>>()?;
    if entries.len() == 1 && entries[0].file_type()?.is_dir() {
        return Ok(entries.remove(0).path());
    }
    Ok(selected.to_path_buf())
}

/// A reason a package cannot be imported as is. Shown in the import preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PackageProblem {
    RejectedFile {
        path: String,
        class: FileClass,
    },
    NotX64Plugin {
        path: String,
        detail: String,
    },
    NestedPlugin {
        path: String,
    },
    /// A data-named file that starts like a program (for example
    /// a DLL renamed to `.bin`). It would not be listed as code in the
    /// consent dialog, so it is refused.
    HiddenExecutable {
        path: String,
    },
    CaseCollision {
        paths: Vec<String>,
    },
    InvalidManifest {
        problems: Vec<String>,
    },
    NoPlugins,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageScan {
    pub files: Vec<ScannedFile>,
    pub manifest: Option<ModManifest>,
    pub problems: Vec<PackageProblem>,
    pub total_bytes: u64,
    /// [`content_digest`] of `files`: the version identity.
    pub digest: String,
}

impl PackageScan {
    pub fn importable(&self) -> bool {
        self.problems.is_empty()
    }

    #[cfg(test)]
    pub fn plugins(&self) -> impl Iterator<Item = &ScannedFile> {
        self.files
            .iter()
            .filter(|f| f.class == FileClass::NativePlugin)
    }
}

/// Structural failures that stop a scan outright. Content problems are
/// reported in [`PackageScan::problems`] instead so the preview can show them.
#[derive(Debug)]
pub enum ScanError {
    Io(io::Error),
    UnsafeEntry(String),
    Limit(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "Cannot read the mod package: {error}"),
            Self::UnsafeEntry(detail) | Self::Limit(detail) => f.write_str(detail),
        }
    }
}

impl From<io::Error> for ScanError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

struct Walk {
    files: Vec<ScannedFile>,
    total: u64,
    /// Data-named files that are executable images.
    hidden: Vec<String>,
}

fn walk(
    root: &Path,
    relative: &Path,
    depth: usize,
    state: &mut Walk,
    cancel: &CancelToken,
) -> Result<(), ScanError> {
    if depth > MAX_PACKAGE_DEPTH {
        return Err(ScanError::Limit(format!(
            "The mod package is nested deeper than {MAX_PACKAGE_DEPTH} folders"
        )));
    }
    let mut entries = fs::read_dir(root.join(relative))?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err(ScanError::UnsafeEntry(
                "A file name in the mod package is not valid UTF-8".into(),
            ));
        };
        let child = relative.join(name);
        crate::archive::validate_entry_path(&child).map_err(ScanError::UnsafeEntry)?;
        if child
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(ScanError::UnsafeEntry(format!(
                "Unsafe path in the mod package: {}",
                child.display()
            )));
        }
        let display = child
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(ScanError::UnsafeEntry(format!(
                "Links are not allowed in a mod package: {display}"
            )));
        }
        if kind.is_dir() {
            walk(root, &child, depth + 1, state, cancel)?;
            continue;
        }
        if kind.is_fifo() || kind.is_socket() || kind.is_block_device() || kind.is_char_device() {
            return Err(ScanError::UnsafeEntry(format!(
                "Special files are not allowed in a mod package: {display}"
            )));
        }
        if !kind.is_file() {
            return Err(ScanError::UnsafeEntry(format!(
                "Unsupported entry in the mod package: {display}"
            )));
        }
        if state.files.len() >= MAX_PACKAGE_FILES {
            return Err(ScanError::Limit(format!(
                "The mod package has more than {MAX_PACKAGE_FILES} files"
            )));
        }
        let mut file = crate::storage::regular_file(&root.join(&child))?;
        let size = file.metadata()?.len();
        if size > MAX_FILE_BYTES {
            return Err(ScanError::Limit(format!(
                "{display} is larger than {} MiB",
                MAX_FILE_BYTES / 1024 / 1024
            )));
        }
        state.total = state.total.saturating_add(size);
        if state.total > MAX_PACKAGE_BYTES {
            return Err(ScanError::Limit(format!(
                "The mod package is larger than {} MiB",
                MAX_PACKAGE_BYTES / 1024 / 1024
            )));
        }
        let class = classify(&display);
        let (pe, elf) = if class.executes_code() && is_shared_object(&display) {
            (None, inspect_elf(&mut file, size)?)
        } else if class.executes_code() {
            (inspect_pe(&mut file, size)?, None)
        } else {
            if class == FileClass::Data && starts_like_executable(&mut file)? {
                state.hidden.push(display.clone());
            }
            (None, None)
        };
        file.seek(SeekFrom::Start(0))?;
        let mut hash = Sha256::new();
        if io::copy(&mut cancel.watch((&mut file).take(size + 1)), &mut hash)? != size {
            return Err(ScanError::UnsafeEntry(format!(
                "{display} changed while it was read"
            )));
        }
        state.files.push(ScannedFile {
            path: display,
            size,
            sha256: format!("{:x}", hash.finalize()),
            class,
            pe,
            elf,
        });
    }
    Ok(())
}

/// Scans an extracted or selected mod folder. Never follows links, never
/// executes anything and reads plugin bytes only to hash them and inspect
/// their PE header.
pub fn scan_package(root: &Path) -> Result<PackageScan, ScanError> {
    scan_package_until(root, &CancelToken::new())
}

pub fn scan_package_until(root: &Path, cancel: &CancelToken) -> Result<PackageScan, ScanError> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(ScanError::UnsafeEntry(
            "The mod package root must be a real folder".into(),
        ));
    }
    let mut state = Walk {
        files: Vec::new(),
        total: 0,
        hidden: Vec::new(),
    };
    walk(root, Path::new(""), 0, &mut state, cancel)?;
    let mut problems: Vec<PackageProblem> = state
        .hidden
        .iter()
        .map(|path| PackageProblem::HiddenExecutable { path: path.clone() })
        .collect();
    let mut manifest = None;
    let mut lowered: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &state.files {
        lowered
            .entry(file.path.to_ascii_lowercase())
            .or_default()
            .push(file.path.clone());
        match file.class {
            class if class.rejected() => problems.push(PackageProblem::RejectedFile {
                path: file.path.clone(),
                class,
            }),
            FileClass::NestedLibrary => problems.push(PackageProblem::NestedPlugin {
                path: file.path.clone(),
            }),
            FileClass::NativePlugin => {
                if let Some(detail) = file.unloadable() {
                    problems.push(PackageProblem::NotX64Plugin {
                        path: file.path.clone(),
                        detail: detail.into(),
                    });
                }
            }
            FileClass::Manifest => {
                let bytes = fs::read(root.join(&file.path))?;
                match parse_manifest(&bytes) {
                    Ok(parsed) => manifest = Some(parsed),
                    Err(list) => problems.push(PackageProblem::InvalidManifest { problems: list }),
                }
            }
            _ => {}
        }
    }
    // Folders whose names differ only in case ("Data/" and "data/"), and a
    // file that has the same case-insensitive path as a folder ("Readme" and
    // "README/x"). Linux keeps them apart; the Windows runtime cannot.
    let mut folders: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in &state.files {
        let mut prefix = String::new();
        let parts: Vec<&str> = file.path.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            folders
                .entry(prefix.to_ascii_lowercase())
                .or_default()
                .insert(prefix.clone());
        }
    }
    for (lower, spellings) in &folders {
        if spellings.len() > 1 {
            problems.push(PackageProblem::CaseCollision {
                paths: spellings.iter().map(|p| format!("{p}/")).collect(),
            });
        }
        if let Some(files) = lowered.get(lower) {
            let mut paths = files.clone();
            paths.extend(spellings.iter().map(|p| format!("{p}/")));
            problems.push(PackageProblem::CaseCollision { paths });
        }
    }
    for paths in lowered.into_values().filter(|paths| paths.len() > 1) {
        problems.push(PackageProblem::CaseCollision { paths });
    }
    if !state
        .files
        .iter()
        .any(|f| f.class == FileClass::NativePlugin)
    {
        problems.push(PackageProblem::NoPlugins);
    }
    let digest = content_digest(&state.files);
    Ok(PackageScan {
        files: state.files,
        manifest,
        problems,
        total_bytes: state.total,
        digest,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A minimal synthetic PE header. It contains no code and is never loaded.
    pub(crate) fn fake_pe(machine: u16, dll: bool, pe32_plus: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 512];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&128u32.to_le_bytes());
        bytes[128..132].copy_from_slice(b"PE\0\0");
        bytes[132..134].copy_from_slice(&machine.to_le_bytes());
        let characteristics: u16 = 0x0002 | if dll { 0x2000 } else { 0 };
        bytes[150..152].copy_from_slice(&characteristics.to_le_bytes());
        let magic: u16 = if pe32_plus { 0x020b } else { 0x010b };
        bytes[152..154].copy_from_slice(&magic.to_le_bytes());
        bytes
    }

    pub(crate) fn x64_dll() -> Vec<u8> {
        fake_pe(MACHINE_X64, true, true)
    }

    /// A minimal synthetic ELF header. It contains no code and is never loaded.
    pub(crate) fn fake_elf(machine: u16, elf64: bool, kind: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 256];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = if elf64 { 2 } else { 1 };
        bytes[5] = 1;
        bytes[6] = 1;
        bytes[16..18].copy_from_slice(&kind.to_le_bytes());
        bytes[18..20].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    pub(crate) fn x64_so() -> Vec<u8> {
        fake_elf(ELF_MACHINE_X86_64, true, 3)
    }

    fn fixture(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/mods")
            .join(name);
        fs::read(path).unwrap()
    }

    fn adapter(id: &str) -> Adapter {
        crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == id)
            .unwrap_or_else(|| panic!("adapter {id} is registered"))
    }

    #[test]
    fn no_reviewed_runtime_has_mods_available_without_a_declared_capability() {
        for adapter in crate::adapters::roster(true) {
            let availability = assess(&adapter, &ModSupport::Undeclared);
            assert!(
                availability.contract().is_none(),
                "{} must not be inferred as mod-capable",
                adapter.id
            );
        }
        assert!(matches!(
            assess(&adapter("cnf-v124-amd"), &ModSupport::Undeclared),
            Availability::LoaderDisabled { .. }
        ));
        assert!(matches!(
            assess(&adapter("cnf-v117-amd"), &ModSupport::Undeclared),
            Availability::NoLoader { .. }
        ));
        assert!(matches!(
            assess(&adapter("victory-hwrt"), &ModSupport::Undeclared),
            Availability::NoLoader { .. }
        ));
    }

    #[test]
    fn availability_comes_only_from_the_shared_mod_support() {
        use crate::contract::ContractSource;
        use crate::mod_contract::{ModPolicy, tests::synthetic};
        let target = adapter("cnf-v124-amd");
        let contracts = [synthetic(&target)];
        // Today's policy: reviewed metadata alone is not enough.
        let today = ModSupport::derive(
            ContractSource::Reviewed,
            &target,
            &ModPolicy::production(),
            &contracts,
        );
        assert!(matches!(
            assess(&target, &today),
            Availability::Unavailable { .. }
        ));
        let verified = ModSupport::derive(
            ContractSource::Reviewed,
            &target,
            &ModPolicy::verifying(&contracts),
            &contracts,
        );
        assert!(assess(&target, &verified).contract().is_some());
        // A user-supplied descriptor never gains mod support.
        let user = ModSupport::derive(
            ContractSource::UserSupplied,
            &target,
            &ModPolicy::verifying(&contracts),
            &contracts,
        );
        assert!(assess(&target, &user).contract().is_none());
    }

    #[test]
    fn the_valid_fixture_manifest_parses() {
        let manifest = parse_manifest(&fixture("manifest-valid.json")).unwrap();
        assert_eq!(manifest.id, "example-overlay");
        assert_eq!(
            manifest.declares(ManifestFamily::Cnf, "1.2.4-amd"),
            Declaration::ThisRelease
        );
        assert_eq!(
            manifest.declares(ManifestFamily::Cnf, "1.1.8-stream"),
            Declaration::OtherReleases
        );
        assert_eq!(
            manifest.declares(ManifestFamily::Victory, "hwrt342-consolidated"),
            Declaration::OtherRuntimes
        );
    }

    #[test]
    fn invalid_fixture_manifests_are_rejected_with_reasons() {
        let unknown = parse_manifest(&fixture("manifest-unknown-field.json")).unwrap_err();
        assert!(unknown[0].contains("unknown field"), "{unknown:?}");
        let invalid = parse_manifest(&fixture("manifest-invalid.json")).unwrap_err();
        let joined = invalid.join("\n");
        for expected in [
            "Unsupported manifest schema",
            "requires names the mod itself",
            "both required and conflicting",
            "homepage must be an https:// URL",
        ] {
            assert!(
                joined.contains(expected),
                "missing '{expected}' in {joined}"
            );
        }
        assert!(parse_manifest(&vec![b' '; 70 * 1024]).is_err());
        let bad_id = parse_manifest(br#"{"schema":1,"id":"bad id","name":"B"}"#).unwrap_err();
        assert!(bad_id[0].starts_with("id must be"), "{bad_id:?}");
    }

    #[test]
    fn a_manifest_without_runtimes_declares_nothing() {
        let manifest = parse_manifest(br#"{"schema":1,"id":"a","name":"A"}"#).unwrap();
        assert_eq!(
            manifest.declares(ManifestFamily::Cnf, "1.2.4-amd"),
            Declaration::Silent
        );
        // Nor for a runtime of a family nobody knows.
        assert_eq!(
            Declaration::of(Some(&manifest), None, None),
            Declaration::Silent
        );
        assert_eq!(Declaration::of(None, None, None), Declaration::Silent);
        let elsewhere = parse_manifest(&fixture("manifest-valid.json")).unwrap();
        assert_eq!(
            Declaration::of(Some(&elsewhere), None, None),
            Declaration::OtherRuntimes
        );
    }

    #[test]
    fn classification_follows_the_cnf_loader_and_protected_names() {
        assert_eq!(classify("overlay.dll"), FileClass::NativePlugin);
        assert_eq!(classify("Overlay.ASI"), FileClass::NativePlugin);
        assert_eq!(classify("overlay/helper.dll"), FileClass::NestedLibrary);
        assert_eq!(classify("overlay/config.ini"), FileClass::Data);
        assert_eq!(classify("readme.txt"), FileClass::Data);
        assert_eq!(classify("vi-mod.json"), FileClass::Manifest);
        assert_eq!(classify("docs/vi-mod.json"), FileClass::Data);
        assert_eq!(classify("setup.exe"), FileClass::Installer);
        assert_eq!(classify("install.SH"), FileClass::Installer);
        assert_eq!(classify("tools/patch.ps1"), FileClass::Installer);
        assert_eq!(classify("winmm.dll"), FileClass::ProtectedName);
        assert_eq!(classify("DXGI.dll"), FileClass::ProtectedName);
        assert_eq!(classify("sl.interposer.dll"), FileClass::ProtectedName);
        assert_eq!(
            classify("amd_fidelityfx_loader_dx12.dll"),
            FileClass::ProtectedName
        );
        assert_eq!(
            classify("0123456789abcdef.pixel.dxil"),
            FileClass::ShaderReplacement
        );
        assert_eq!(classify("x64/dlc.rpf"), FileClass::GameArchive);
        assert_eq!(classify(".dll"), FileClass::Data);
    }

    #[test]
    fn pe_inspection_distinguishes_plugin_architectures() {
        let check = |bytes: Vec<u8>| {
            let len = bytes.len() as u64;
            inspect_pe(&mut io::Cursor::new(bytes), len).unwrap()
        };
        assert!(check(x64_dll()).unwrap().loadable_x64_plugin());
        let x86 = check(fake_pe(MACHINE_I386, true, false)).unwrap();
        assert!(!x86.loadable_x64_plugin());
        assert!(x86.describe().contains("32-bit"));
        assert!(
            !check(fake_pe(MACHINE_X64, false, true))
                .unwrap()
                .loadable_x64_plugin()
        );
        assert_eq!(check(b"plain text, not an image".repeat(4)), None);
        let mut truncated = x64_dll();
        truncated[60..64].copy_from_slice(&4000u32.to_le_bytes());
        assert_eq!(check(truncated), None);
    }

    #[test]
    fn elf_inspection_distinguishes_shared_libraries() {
        let check = |bytes: Vec<u8>| {
            let len = bytes.len() as u64;
            inspect_elf(&mut io::Cursor::new(bytes), len).unwrap()
        };
        assert!(check(x64_so()).unwrap().loadable_x64_library());
        let executable = check(fake_elf(ELF_MACHINE_X86_64, true, 2)).unwrap();
        assert!(!executable.loadable_x64_library());
        assert!(executable.describe().contains("not a shared library"));
        let x86 = check(fake_elf(3, false, 3)).unwrap();
        assert!(!x86.loadable_x64_library() && x86.describe().contains("32-bit"));
        let arm = check(fake_elf(183, true, 3)).unwrap();
        assert!(arm.describe().contains("another processor"));
        assert_eq!(check(x64_dll()), None);
        assert_eq!(check(b"\x7fELF".to_vec()), None);
        assert_eq!(check(b"plain text, not an image".repeat(4)), None);
    }

    /// PengVIn's package: `mod.toml` beside an x86-64 `.so`. The library is
    /// code (consent applies); anything else that is an ELF image is refused.
    #[test]
    fn a_native_linux_package_is_a_mod_with_one_shared_library() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "mod.toml",
            b"name = \"Test\"\nlibrary = \"libtest.so\"\n",
        );
        write(dir.path(), "libtest.so", &x64_so());
        write(dir.path(), "icon.svg", b"<svg/>");
        let scan = scan_package(dir.path()).unwrap();
        assert!(scan.importable(), "{:?}", scan.problems);
        let library = scan.plugins().next().unwrap();
        assert_eq!(library.path, "libtest.so");
        assert!(library.class.executes_code() && library.pe.is_none());
        assert!(library.elf.unwrap().loadable_x64_library());
        assert_eq!(classify("lib/libdep.so"), FileClass::NestedLibrary);
        assert_eq!(classify("mod.toml"), FileClass::Data);

        write(dir.path(), "data/helper.bin", &x64_so());
        write(
            dir.path(),
            "libtool.so",
            &fake_elf(ELF_MACHINE_X86_64, true, 2),
        );
        write(dir.path(), "libfake.so", b"not an image at all");
        let scan = scan_package(dir.path()).unwrap();
        let mut found: Vec<String> = scan
            .problems
            .iter()
            .map(|problem| match problem {
                PackageProblem::HiddenExecutable { path } => format!("hidden {path}"),
                PackageProblem::NotX64Plugin { path, detail } => format!("{path}: {detail}"),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                "hidden data/helper.bin",
                "libfake.so: not a Linux ELF image",
                "libtool.so: x86-64 ELF executable or object, not a shared library",
            ]
        );
    }

    fn write(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_clean_package_is_importable_and_its_digest_tracks_content() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "overlay.asi", &x64_dll());
        write(dir.path(), "overlay/config.ini", b"enabled=1\n");
        write(dir.path(), MANIFEST_FILE, &fixture("manifest-valid.json"));
        let scan = scan_package(dir.path()).unwrap();
        assert!(scan.importable(), "{:?}", scan.problems);
        assert_eq!(scan.plugins().count(), 1);
        assert_eq!(scan.manifest.as_ref().unwrap().id, "example-overlay");
        assert_eq!(scan.files.len(), 3);
        let first = scan.digest.clone();
        write(dir.path(), "overlay/config.ini", b"enabled=0\n");
        assert_ne!(scan_package(dir.path()).unwrap().digest, first);
    }

    #[test]
    fn content_problems_are_reported_for_the_preview() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "old32.asi", &fake_pe(MACHINE_I386, true, false));
        write(dir.path(), "notes.dll", b"not an image");
        write(dir.path(), "setup.exe", &fake_pe(MACHINE_X64, false, true));
        write(dir.path(), "dxgi.dll", &x64_dll());
        write(dir.path(), "lib/helper.dll", &x64_dll());
        write(dir.path(), "Data/a.ini", b"1");
        write(dir.path(), "data/A.INI", b"2");
        write(dir.path(), MANIFEST_FILE, b"{\"schema\":2}");
        let scan = scan_package(dir.path()).unwrap();
        assert!(!scan.importable());
        let has = |predicate: &dyn Fn(&PackageProblem) -> bool| scan.problems.iter().any(predicate);
        assert!(has(
            &|p| matches!(p, PackageProblem::NotX64Plugin { path, detail } if path == "old32.asi" && detail.contains("32-bit"))
        ));
        assert!(has(
            &|p| matches!(p, PackageProblem::NotX64Plugin { path, .. } if path == "notes.dll")
        ));
        assert!(has(
            &|p| matches!(p, PackageProblem::RejectedFile { path, class: FileClass::Installer } if path == "setup.exe")
        ));
        assert!(has(
            &|p| matches!(p, PackageProblem::RejectedFile { path, class: FileClass::ProtectedName } if path == "dxgi.dll")
        ));
        assert!(has(
            &|p| matches!(p, PackageProblem::NestedPlugin { path } if path == "lib/helper.dll")
        ));
        assert!(has(
            &|p| matches!(p, PackageProblem::CaseCollision { paths } if paths.len() == 2)
        ));
        assert!(has(&|p| matches!(
            p,
            PackageProblem::InvalidManifest { .. }
        )));
    }

    #[test]
    fn executables_under_data_names_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "overlay.asi", &x64_dll());
        write(dir.path(), "payload/helper.bin", &x64_dll());
        // A tiny image whose PE header overlaps the DOS header (e_lfanew 4)
        // is accepted by the Windows loader but not by `inspect_pe`.
        let mut tiny = vec![0u8; 64];
        tiny[..2].copy_from_slice(b"MZ");
        tiny[4..8].copy_from_slice(b"PE\0\0");
        tiny[60..64].copy_from_slice(&4u32.to_le_bytes());
        write(dir.path(), "tiny.dat", &tiny);
        write(dir.path(), "MZ.txt", b"MZ");
        write(dir.path(), "readme.txt", b"Mostly harmless");
        write(dir.path(), "empty.bin", b"");
        write(dir.path(), "one.bin", b"M");
        let scan = scan_package(dir.path()).unwrap();
        assert!(!scan.importable());
        let hidden: Vec<&str> = scan
            .problems
            .iter()
            .map(|problem| match problem {
                PackageProblem::HiddenExecutable { path } => path.as_str(),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(hidden, ["MZ.txt", "payload/helper.bin", "tiny.dat"]);
        // Without them the package imports; honest plugins are unaffected.
        for path in hidden {
            fs::remove_file(dir.path().join(path)).unwrap();
        }
        assert!(scan_package(dir.path()).unwrap().importable());
    }

    #[test]
    fn case_variant_folders_and_file_folder_clashes_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "overlay.asi", &x64_dll());
        write(dir.path(), "Data/a.ini", b"1");
        write(dir.path(), "data/b.ini", b"2");
        write(dir.path(), "Readme", b"file");
        write(dir.path(), "README/x.txt", b"folder");
        let scan = scan_package(dir.path()).unwrap();
        let collisions: Vec<&Vec<String>> = scan
            .problems
            .iter()
            .filter_map(|p| match p {
                PackageProblem::CaseCollision { paths } => Some(paths),
                _ => None,
            })
            .collect();
        assert!(collisions.contains(&&vec!["Data/".to_owned(), "data/".to_owned()]));
        assert!(collisions.contains(&&vec!["Readme".to_owned(), "README/".to_owned()]));
        assert!(!scan.importable());
    }

    #[test]
    fn content_digest_ignores_empty_folders_and_modes_but_not_names_or_bytes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "overlay.asi", &x64_dll());
        let first = scan_package(dir.path()).unwrap().digest;
        assert!(valid_digest(&first));
        fs::create_dir(dir.path().join("empty")).unwrap();
        fs::set_permissions(
            dir.path().join("overlay.asi"),
            fs::Permissions::from_mode(0o400),
        )
        .unwrap();
        assert_eq!(scan_package(dir.path()).unwrap().digest, first);
        fs::rename(
            dir.path().join("overlay.asi"),
            dir.path().join("Overlay.asi"),
        )
        .unwrap();
        assert_ne!(scan_package(dir.path()).unwrap().digest, first);
    }

    #[test]
    fn mod_ids_derive_from_names_and_package_roots_unwrap_one_folder() {
        assert_eq!(
            derive_mod_id("My Cool Mod v1.2.zip").as_deref(),
            Some("my-cool-mod-v1-2")
        );
        assert_eq!(
            derive_mod_id("overlay_pack.tar.gz").as_deref(),
            Some("overlay_pack")
        );
        assert_eq!(derive_mod_id("...").as_deref(), None);
        assert_eq!(derive_mod_id(&"a".repeat(300)).unwrap().len(), 64);
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "wrapped/overlay.asi", &x64_dll());
        assert_eq!(
            package_root(dir.path()).unwrap(),
            dir.path().join("wrapped")
        );
        write(dir.path(), "loose.txt", b"x");
        assert_eq!(package_root(dir.path()).unwrap(), dir.path());
        let link = tempfile::tempdir().unwrap();
        symlink(dir.path(), link.path().join("l")).unwrap();
        assert!(package_root(&link.path().join("l")).is_err());
    }

    #[test]
    fn a_package_without_plugins_is_not_a_mod_for_this_mechanism() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "readme.txt", b"hello");
        let scan = scan_package(dir.path()).unwrap();
        assert_eq!(scan.problems, vec![PackageProblem::NoPlugins]);
    }

    #[test]
    fn links_and_special_files_stop_the_scan() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "overlay.asi", &x64_dll());
        symlink("/etc/passwd", dir.path().join("passwd.ini")).unwrap();
        assert!(matches!(
            scan_package(dir.path()),
            Err(ScanError::UnsafeEntry(detail)) if detail.contains("Links")
        ));

        let dir = tempfile::tempdir().unwrap();
        let fifo =
            std::ffi::CString::new(dir.path().join("pipe").as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid NUL-terminated path inside a private temporary directory.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(matches!(
            scan_package(dir.path()),
            Err(ScanError::UnsafeEntry(detail)) if detail.contains("Special")
        ));

        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("root-link");
        symlink(dir.path(), &link).unwrap();
        assert!(scan_package(&link).is_err());
    }

    #[test]
    fn package_limits_are_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = String::new();
        for level in 0..=MAX_PACKAGE_DEPTH + 1 {
            deep.push_str(&format!("d{level}/"));
        }
        write(dir.path(), &format!("{deep}x.ini"), b"1");
        assert!(matches!(scan_package(dir.path()), Err(ScanError::Limit(_))));

        let dir = tempfile::tempdir().unwrap();
        for index in 0..=MAX_PACKAGE_FILES {
            write(dir.path(), &format!("f{index}.ini"), b"");
        }
        assert!(matches!(scan_package(dir.path()), Err(ScanError::Limit(_))));
    }
}
