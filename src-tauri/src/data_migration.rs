//! Versioned, recoverable migration of launcher data.
//!
//! This module owns the persistent document set under the data and configuration
//! directories. It never touches runtime installations, game files or save
//! profiles. A migration is:
//!
//! 1. serialized with a lock in the data directory;
//! 2. validated completely before anything is written;
//! 3. preceded by a byte-for-byte backup and a pending journal;
//! 4. applied with atomic replacement per document;
//! 5. finished by writing the dataset marker last;
//! 6. recovered from the journal on the next start if it was interrupted.
//!
//! Unsupported newer schemas are rejected without changing files. Malformed
//! documents are rejected without resetting them to defaults.

use crate::adapters::{Adapter, Settings};
use crate::contract::InstallationId;
use crate::host_config::{HOST_CONFIG, HOST_VERSION, HostConfig};
use crate::installations::{INSTALLATIONS, InstallationRecord, Installations};
use crate::paths::AppPaths;
use crate::registry::{LegacyRegistryState, Origin, REGISTRY_VERSION, RegistryState};
use crate::session::{SESSIONS_VERSION, SessionsDocument};
use crate::storage;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Current dataset schema. Individual documents also carry their own version.
pub const DATA_VERSION: u32 = 4;
/// Current preferences schema. Version 0 is the oldest unversioned format.
pub const PREFERENCES_VERSION: u32 = crate::PREFERENCES_VERSION;

const PREFERENCES: &str = "preferences.json";
const SESSIONS: &str = "sessions.json";
const REGISTRY: &str = "registry.json";
const RECORDINGS: &str = "recordings.json";
const ACTIVE_VERSIONS: &str = "active-versions.json";
const MARKER: &str = "data-version.json";
/// Dataset 4 (M03): mod profiles, owned by `mods::profiles`.
const MOD_PROFILES: &str = crate::mods::profiles::DOCUMENT;
const MIGRATIONS: &str = "migrations";
const JOURNAL: &str = "pending.json";
const MIGRATION_LOCK: &str = "migrations.lock";
const JOURNAL_VERSION: u32 = 1;
const MAX_DOCUMENT_BYTES: u64 = 16 * 1024 * 1024;

/// Outcome for diagnostics and regression tests. Production startup only needs
/// success or failure, so not every field is read by the engine.
#[allow(dead_code)]
#[derive(Debug)]
pub struct Report {
    pub from: u32,
    pub to: u32,
    pub migrated: bool,
    pub recovered: bool,
    pub backup: Option<PathBuf>,
    pub files: Vec<&'static str>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    version: u32,
    updated: u64,
    #[serde(flatten, default)]
    extra: Map<String, Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    version: u32,
    from: u32,
    to: u32,
    created: u64,
    directory: String,
    /// Document key -> whether the file existed before the migration.
    files: BTreeMap<String, bool>,
}

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    AfterBackup,
    AfterPreferences,
    AfterRegistry,
    AfterSessions,
    AfterHost,
    AfterActiveVersions,
    AfterInstallations,
    AfterMarker,
}

/// Document inventory, backed up and journaled together. The marker is
/// written last.
const DOCUMENTS: [(&str, &str); 9] = [
    ("preferences", PREFERENCES),
    ("sessions", SESSIONS),
    ("registry", REGISTRY),
    ("recordings", RECORDINGS),
    ("host", HOST_CONFIG),
    ("activeVersions", ACTIVE_VERSIONS),
    ("installations", INSTALLATIONS),
    ("modProfiles", MOD_PROFILES),
    ("marker", MARKER),
];

/// Documents added after the journal format was introduced. A journal from an
/// older launcher does not list them.
const ADDED_DOCUMENTS: [&str; 2] = ["installations", "modProfiles"];

/// `registry.json` as found on disk.
#[derive(Clone, Debug)]
enum RegistryDocument {
    /// Schemas 1 and 2: roots and acceptance per runtime ID.
    Legacy(LegacyRegistryState),
    /// Schema 3: installation identifiers.
    Current(RegistryState),
}

impl RegistryDocument {
    fn version(&self) -> u32 {
        match self {
            Self::Legacy(state) => state.version,
            Self::Current(state) => state.version,
        }
    }
}

fn document_path(paths: &AppPaths, key: &str) -> Option<PathBuf> {
    let name = DOCUMENTS
        .iter()
        .find(|(document, _)| *document == key)
        .map(|(_, name)| *name)?;
    Some(match key {
        "host" => paths.config.join(name),
        _ => paths.data.join(name),
    })
}

struct Inspected {
    preferences: Option<Value>,
    preference_version: u32,
    sessions: Option<SessionsDocument>,
    registry: Option<RegistryDocument>,
    recordings: Option<BTreeSet<String>>,
    host: Option<HostConfig>,
    active: Option<ActivePointers>,
    installations: Option<Installations>,
    /// Dataset 4 adds the document and nothing older wrote it, so there is
    /// nothing to transform. It is backed up and journaled with every other
    /// document but never validated here: mod state must not be able to stop
    /// the launcher (or vanilla play) from starting. The Mods page reports an
    /// unreadable document instead.
    mod_profiles: bool,
    marker: Option<Marker>,
}

impl Inspected {
    fn has_documents(&self) -> bool {
        self.preferences.is_some()
            || self.sessions.is_some()
            || self.registry.is_some()
            || self.recordings.is_some()
            || self.host.is_some()
            || self.active.is_some()
            || self.installations.is_some()
            || self.mod_profiles
    }

    fn lowest_version(&self, marker: u32) -> u32 {
        let mut version = marker;
        if self.preferences.is_some() {
            version = version.min(self.preference_version);
        }
        if let Some(sessions) = &self.sessions {
            version = version.min(sessions.version);
        }
        if let Some(registry) = &self.registry {
            version = version.min(registry.version());
        }
        if let Some(host) = &self.host {
            version = version.min(host.version.max(1));
        }
        if let Some(active) = &self.active {
            version = version.min(active.version.max(1));
        }
        version
    }

    fn needs_migration(&self, marker: Option<&Marker>) -> bool {
        let marker_current = marker.is_some_and(|marker| marker.version >= DATA_VERSION);
        let preferences_current = self
            .preferences
            .as_ref()
            .is_none_or(|_| self.preference_version >= PREFERENCES_VERSION);
        let sessions_current = self
            .sessions
            .as_ref()
            .is_none_or(|document| document.version >= SESSIONS_VERSION);
        let registry_current = self
            .registry
            .as_ref()
            .is_none_or(|state| state.version() >= REGISTRY_VERSION);
        let host_current = self
            .host
            .as_ref()
            .is_none_or(|host| host.version >= HOST_VERSION);
        let active_current = self
            .active
            .as_ref()
            .is_none_or(|pointers| pointers.version >= ACTIVE_VERSIONS_VERSION);
        !(marker_current
            && preferences_current
            && sessions_current
            && registry_current
            && host_current
            && active_current)
    }
}

fn unsafe_document(path: &Path, error: impl std::fmt::Display) -> String {
    format!(
        "Cannot read {}: {error}. The file was not changed. Restore it from a migration backup or repair it before starting VI Launcher.",
        path.display()
    )
}

fn newer_document(path: &Path, version: u32, supported: u32) -> String {
    format!(
        "{} uses schema {}; this launcher supports up to {}. Update VI Launcher. The file was not changed.",
        path.display(),
        version,
        supported
    )
}

fn read_marker(data: &Path) -> Result<Option<Marker>, String> {
    let path = data.join(MARKER);
    match storage::json::<Marker>(&path) {
        Ok(marker) => {
            if marker.version == 0 {
                return Err(format!(
                    "{} has an invalid dataset version. The file was not changed.",
                    path.display()
                ));
            }
            if marker.version > DATA_VERSION {
                return Err(newer_document(&path, marker.version, DATA_VERSION));
            }
            Ok(Some(marker))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unsafe_document(&path, error)),
    }
}

fn inspect(paths: &AppPaths) -> Result<Inspected, String> {
    let preferences_path = paths.data.join(PREFERENCES);
    let preferences = match storage::json::<Value>(&preferences_path) {
        Ok(value) => {
            if !value.is_object() {
                return Err(unsafe_document(&preferences_path, "expected a JSON object"));
            }
            let version = value.get("version").and_then(Value::as_u64).unwrap_or(0) as u32;
            if version > PREFERENCES_VERSION {
                return Err(newer_document(
                    &preferences_path,
                    version,
                    PREFERENCES_VERSION,
                ));
            }
            // Validate known shapes now, before writing anything.
            serde_json::from_value::<crate::Preferences>(value.clone())
                .map_err(|error| unsafe_document(&preferences_path, error))?;
            Some(value)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&preferences_path, error)),
    };
    let preference_version = preferences
        .as_ref()
        .and_then(|value| value.get("version"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;

    let sessions = crate::session::read_sessions(&paths.data.join(SESSIONS))?;

    let registry_path = paths.data.join(REGISTRY);
    let registry = match storage::json::<Value>(&registry_path) {
        Ok(value) => {
            if !value.is_object() {
                return Err(unsafe_document(&registry_path, "expected a JSON object"));
            }
            // A missing version in an otherwise valid file is schema 1.
            let version = value
                .get("version")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            if version > REGISTRY_VERSION {
                return Err(newer_document(&registry_path, version, REGISTRY_VERSION));
            }
            Some(if version < 3 {
                let mut state: LegacyRegistryState = serde_json::from_value(value)
                    .map_err(|error| unsafe_document(&registry_path, error))?;
                state.version = version;
                RegistryDocument::Legacy(state)
            } else {
                RegistryDocument::Current(
                    serde_json::from_value(value)
                        .map_err(|error| unsafe_document(&registry_path, error))?,
                )
            })
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&registry_path, error)),
    };

    let recordings_path = paths.data.join(RECORDINGS);
    let recordings = match fs::symlink_metadata(&recordings_path) {
        Ok(_) => Some(load_recordings(&recordings_path)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&recordings_path, error)),
    };

    let host_path = paths.config.join(HOST_CONFIG);
    let host = match fs::symlink_metadata(&host_path) {
        Ok(_) => {
            let host = HostConfig::load(&host_path)?;
            if host.version > HOST_VERSION {
                return Err(newer_document(&host_path, host.version, HOST_VERSION));
            }
            Some(host)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&host_path, error)),
    };

    let active_path = paths.data.join(ACTIVE_VERSIONS);
    let active = match fs::symlink_metadata(&active_path) {
        Ok(_) => {
            let mut pointers = ActivePointers::load(&active_path)?;
            if pointers.version > ACTIVE_VERSIONS_VERSION {
                return Err(newer_document(
                    &active_path,
                    pointers.version,
                    ACTIVE_VERSIONS_VERSION,
                ));
            }
            pointers.version = pointers.version.max(1);
            Some(pointers)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&active_path, error)),
    };

    let installations_path = paths.data.join(INSTALLATIONS);
    let installations = match fs::symlink_metadata(&installations_path) {
        Ok(_) => Some(Installations::load(&installations_path)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(unsafe_document(&installations_path, error)),
    };

    let mod_profiles_path = paths.data.join(MOD_PROFILES);
    let mod_profiles = match fs::symlink_metadata(&mod_profiles_path) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(unsafe_document(&mod_profiles_path, error)),
    };

    Ok(Inspected {
        preferences,
        preference_version,
        sessions,
        registry,
        recordings,
        host,
        active,
        installations,
        mod_profiles,
        marker: read_marker(&paths.data)?,
    })
}

/// Loads the archived-recording ID set without replacing malformed data.
pub fn load_recordings(path: &Path) -> Result<BTreeSet<String>, String> {
    match storage::json::<BTreeSet<String>>(path) {
        Ok(recordings) => Ok(recordings),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(unsafe_document(path, error)),
    }
}

pub fn save_recordings(path: &Path, recordings: &BTreeSet<String>) -> io::Result<()> {
    storage::write_json(path, recordings)
}

fn reconcile_cnf_defaults(value: &mut Value) -> Result<(), String> {
    let Some(settings) = value.get_mut("settings") else {
        return Ok(());
    };
    let Some(settings) = settings.as_object_mut() else {
        return Err("preferences settings must be an object. The file was not changed.".into());
    };
    let roster: Vec<Adapter> = crate::adapters::roster(false);
    for (id, raw) in settings.iter_mut() {
        let mut current: Settings = serde_json::from_value(raw.clone())
            .map_err(|error| format!("Invalid preferences for {id}: {error}"))?;
        if let Some(adapter) = roster.iter().find(|adapter| &adapter.id == id) {
            adapter.reconcile_settings(&mut current, true);
            *raw = serde_json::to_value(current)
                .map_err(|error| format!("Cannot rewrite preferences for {id}: {error}"))?;
        }
    }
    Ok(())
}

fn apply(
    paths: &AppPaths,
    inspected: &Inspected,
    fault: Option<Fault>,
) -> Result<Vec<&'static str>, String> {
    let mut changed = vec![];
    if let Some(mut value) = inspected.preferences.clone()
        && inspected.preference_version < PREFERENCES_VERSION
    {
        if inspected.preference_version == 0 {
            reconcile_cnf_defaults(&mut value)?;
        }
        value["version"] = json!(PREFERENCES_VERSION);
        storage::write_json(&paths.data.join(PREFERENCES), &value)
            .map_err(|error| format!("Cannot write preferences: {error}"))?;
        changed.push("preferences");
        if fault == Some(Fault::AfterPreferences) {
            return Err("injected failure after preferences".into());
        }
    }

    if let Some(document) = &inspected.sessions
        && document.version < SESSIONS_VERSION
    {
        crate::session::write_sessions_document(&paths.data.join(SESSIONS), document)
            .map_err(|error| format!("Cannot write session history: {error}"))?;
        changed.push("sessions");
        if fault == Some(Fault::AfterSessions) {
            return Err("injected failure after sessions".into());
        }
    }

    let legacy = match &inspected.registry {
        Some(RegistryDocument::Legacy(state)) => Some(state.clone()),
        Some(RegistryDocument::Current(_)) => None,
        // Managed pointers without a registry still need a registry.
        None => inspected
            .active
            .as_ref()
            .map(|_| LegacyRegistryState::default()),
    };
    if let Some(legacy) = legacy {
        let (registry, installations) = fold_registry(
            paths,
            &legacy,
            inspected.active.as_ref(),
            inspected.preferences.as_ref(),
            inspected.installations.clone(),
        );
        let mut installations = installations;
        installations
            .save(&paths.data.join(INSTALLATIONS))
            .map_err(|error| format!("Cannot write installation records: {error}"))?;
        changed.push("installations");
        if fault == Some(Fault::AfterInstallations) {
            return Err("injected failure after installation records".into());
        }
        storage::write_json(&paths.data.join(REGISTRY), &registry)
            .map_err(|error| format!("Cannot write registry: {error}"))?;
        changed.push("registry");
        if fault == Some(Fault::AfterRegistry) {
            return Err("injected failure after registry".into());
        }
    }

    if let Some(host) = &inspected.host
        && host.version < HOST_VERSION
    {
        let mut host = host.clone();
        host.version = HOST_VERSION;
        storage::write_json(&paths.config.join(HOST_CONFIG), &host)
            .map_err(|error| format!("Cannot write host configuration: {error}"))?;
        changed.push("host");
        if fault == Some(Fault::AfterHost) {
            return Err("injected failure after host configuration".into());
        }
    }

    if let Some(active) = &inspected.active
        && active.version < ACTIVE_VERSIONS_VERSION
    {
        let mut active = active.clone();
        active.version = ACTIVE_VERSIONS_VERSION;
        storage::write_json(&paths.data.join(ACTIVE_VERSIONS), &active)
            .map_err(|error| format!("Cannot write active versions: {error}"))?;
        changed.push("activeVersions");
        if fault == Some(Fault::AfterActiveVersions) {
            return Err("injected failure after active versions".into());
        }
    }
    Ok(changed)
}

/// Dataset 3: turns per-runtime roots, acceptance and managed pointers into
/// installation records and identifier-based registry selections.
///
/// - An active root becomes that installation's record, seeded with the
///   derived identifier, the runtime's settings and its acceptance.
/// - An `active-versions.json` pointer selects the managed installation only
///   when the registry has no selection for that runtime; previous pointers
///   become rollback history. The file itself is left untouched as a backup.
/// - Acceptance for a runtime without an active root cannot be tied to one
///   installation and stays unassigned (never copied).
fn fold_registry(
    paths: &AppPaths,
    legacy: &LegacyRegistryState,
    pointers: Option<&ActivePointers>,
    preferences: Option<&Value>,
    existing: Option<Installations>,
) -> (RegistryState, Installations) {
    let managed = paths.data.join("runtimes");
    let mut records = existing.unwrap_or_default();
    let mut state = RegistryState {
        extra: legacy.extra.clone(),
        ..RegistryState::default()
    };
    let mut skipped = Map::new();
    let seed = |records: &mut Installations, runtime: &str, root: &Path| {
        if let Some(id) = records.find(runtime, root) {
            return Some(id.clone());
        }
        let origin = if root.starts_with(&managed) {
            Origin::Managed
        } else {
            Origin::External
        };
        let id = InstallationId::derive(runtime, origin, root);
        // A runtime ID this launcher cannot use produces no identifier.
        InstallationId::parse(id.as_str()).ok()?;
        records
            .records
            .entry(id.clone())
            .or_insert_with(|| InstallationRecord::new(runtime, origin, root));
        Some(id)
    };
    let settings = |runtime: &str| {
        preferences
            .and_then(|value| value.get("settings"))
            .and_then(|settings| settings.get(runtime))
            .and_then(|value| serde_json::from_value::<Settings>(value.clone()).ok())
    };

    let mut accepted = legacy.accepted.clone();
    for (runtime, root) in &legacy.active {
        let Some(id) = seed(&mut records, runtime, root) else {
            skipped.insert(runtime.clone(), json!(root));
            continue;
        };
        let record = records.records.get_mut(&id).expect("seeded");
        if record.settings.is_none() {
            record.settings = settings(runtime);
        }
        if let Some(acceptance) = accepted.remove(runtime)
            && record.accepted.is_none()
        {
            record.accepted = Some(acceptance);
        }
        state.active.insert(runtime.clone(), id);
    }

    if let Some(pointers) = pointers {
        let root = |runtime: &str, version: &str| {
            safe_version(version)
                .ok()
                .filter(|_| storage::id(runtime))
                .map(|version| managed.join(runtime).join(version))
        };
        for (runtime, version) in &pointers.active {
            let Some(path) = root(runtime, version) else {
                continue;
            };
            let Some(id) = seed(&mut records, runtime, &path) else {
                continue;
            };
            match state.active.get(runtime) {
                None => {
                    if let Some(record) = records.records.get_mut(&id)
                        && record.settings.is_none()
                    {
                        record.settings = settings(runtime);
                    }
                    state.active.insert(runtime.clone(), id);
                }
                Some(current) if *current != id => {
                    state.history.entry(runtime.clone()).or_default().push(id);
                }
                Some(_) => {}
            }
        }
        for (runtime, version) in &pointers.previous {
            let Some(path) = root(runtime, version) else {
                continue;
            };
            let Some(id) = seed(&mut records, runtime, &path) else {
                continue;
            };
            let history = state.history.entry(runtime.clone()).or_default();
            if state.active.get(runtime) != Some(&id) && !history.contains(&id) {
                history.push(id);
            }
        }
    }

    for (runtime, acceptance) in accepted {
        records
            .unassigned
            .accepted
            .entry(runtime)
            .or_insert(acceptance);
    }
    if !skipped.is_empty() {
        state
            .extra
            .insert("unmigratedActive".into(), Value::Object(skipped));
    }
    (state, records)
}

fn write_marker(data: &Path, extra: Map<String, Value>) -> Result<(), String> {
    storage::write_json(
        &data.join(MARKER),
        &Marker {
            version: DATA_VERSION,
            updated: storage::now(),
            extra,
        },
    )
    .map_err(|error| format!("Cannot write dataset version: {error}"))
}

fn copy_limited(source: &Path, target: &Path) -> io::Result<()> {
    let mut input = storage::regular_file(source)?;
    let size = input.metadata()?.len();
    if size > MAX_DOCUMENT_BYTES {
        return Err(io::Error::other(
            "Document exceeds the migration size limit",
        ));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)?;
    let copied = io::copy(&mut (&mut input).take(size + 1), &mut output)?;
    if copied != size {
        return Err(io::Error::other("Document changed while copying"));
    }
    output.sync_all()
}

fn restore_file(backup: &Path, target: &Path) -> io::Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("Document has no parent"))?;
    storage::private_dir(parent)?;
    let mut input = storage::regular_file(backup)?;
    let size = input.metadata()?.len();
    if size > MAX_DOCUMENT_BYTES {
        return Err(io::Error::other("Backup exceeds the migration size limit"));
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let copied = io::copy(&mut (&mut input).take(size + 1), &mut temp)?;
    if copied != size {
        return Err(io::Error::other("Backup changed while restoring"));
    }
    temp.as_file().sync_all()?;
    temp.persist(target)?;
    fs::File::open(parent)?.sync_all()
}

fn backup_documents(
    paths: &AppPaths,
    from: u32,
    marker_existed: bool,
) -> Result<(PathBuf, Journal), String> {
    let root = paths.data.join(MIGRATIONS);
    storage::private_dir(&root).map_err(|error| error.to_string())?;
    let base = format!("from-{from}-to-{DATA_VERSION}-{}", storage::now());
    let mut directory = base.clone();
    let mut index = 1;
    while root.join(&directory).exists() {
        directory = format!("{base}-{index}");
        index += 1;
    }
    if !storage::id(&directory) {
        return Err("Cannot choose a safe migration backup directory".into());
    }
    let backup = root.join(&directory);
    storage::private_dir(&backup).map_err(|error| error.to_string())?;

    let mut files = BTreeMap::new();
    for (key, _) in DOCUMENTS {
        let path = document_path(paths, key).ok_or("Unknown migration document")?;
        let existed = path.is_file() || (key == "marker" && marker_existed);
        files.insert(key.to_owned(), existed);
        if existed {
            copy_limited(&path, &backup.join(key))
                .map_err(|error| format!("Cannot back up {}: {error}", path.display()))?;
        }
    }
    // The marker's existence is included above through the dedicated flag.
    let journal = Journal {
        version: JOURNAL_VERSION,
        from,
        to: DATA_VERSION,
        created: storage::now(),
        directory: directory.clone(),
        files,
    };
    storage::write_json(&root.join(JOURNAL), &journal)
        .map_err(|error| format!("Cannot write the migration journal: {error}"))?;
    Ok((backup, journal))
}

fn recover_pending(paths: &AppPaths) -> Result<(), String> {
    let root = paths.data.join(MIGRATIONS);
    let journal_path = root.join(JOURNAL);
    let journal: Journal = match storage::json(&journal_path) {
        Ok(journal) => journal,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "Cannot read the pending migration journal {}: {error}. Do not delete it; repair or restore the migration backup manually.",
                journal_path.display()
            ));
        }
    };
    if journal.version != JOURNAL_VERSION {
        return Err(format!(
            "The pending migration journal uses unsupported version {}. Do not delete it.",
            journal.version
        ));
    }
    if journal.to > DATA_VERSION {
        return Err(format!(
            "The pending migration targets dataset {}; this launcher supports up to {}. Update VI Launcher.",
            journal.to, DATA_VERSION
        ));
    }
    if !storage::id(&journal.directory)
        || !journal
            .files
            .keys()
            .all(|key| DOCUMENTS.iter().any(|(document, _)| document == key))
        || !DOCUMENTS
            .iter()
            .all(|(key, _)| journal.files.contains_key(*key) || ADDED_DOCUMENTS.contains(key))
    {
        return Err("The pending migration journal is invalid. Do not delete it.".into());
    }
    let backup = root.join(&journal.directory);
    for (key, existed) in &journal.files {
        let target = document_path(paths, key).ok_or("Unknown migration document")?;
        if *existed {
            let source = backup.join(key);
            restore_file(&source, &target).map_err(|error| {
                format!(
                    "Cannot restore {} from {}: {error}. The migration journal and backup were kept.",
                    target.display(),
                    source.display()
                )
            })?;
        } else if let Ok(metadata) = fs::symlink_metadata(&target) {
            if !metadata.is_file() {
                return Err(format!(
                    "Cannot remove {} during migration recovery because it is not a regular file. Do not delete it.",
                    target.display()
                ));
            }
            fs::remove_file(&target).map_err(|error| {
                format!(
                    "Cannot remove {} during migration recovery: {error}",
                    target.display()
                )
            })?;
            if let Some(parent) = target.parent() {
                let _ = fs::File::open(parent).and_then(|dir| dir.sync_all());
            }
        }
    }
    fs::remove_file(&journal_path).map_err(|error| {
        format!(
            "Data was restored but the migration journal {} could not be removed: {error}",
            journal_path.display()
        )
    })?;
    let _ = fs::File::open(&root).and_then(|dir| dir.sync_all());
    Ok(())
}

/// Migrates the launcher's persistent documents before the engine reads them.
pub fn run(paths: &AppPaths) -> Result<Report, String> {
    run_with(paths, None)
}

fn run_with(paths: &AppPaths, fault: Option<Fault>) -> Result<Report, String> {
    storage::private_dir(&paths.data).map_err(|error| error.to_string())?;
    storage::private_dir(&paths.config).map_err(|error| error.to_string())?;
    let _lock = storage::lock(&paths.data.join(MIGRATION_LOCK)).map_err(|_| {
        "Another VI Launcher is preparing its data. Close the other instance and try again."
            .to_owned()
    })?;

    let mut recovered = false;
    let migrations = paths.data.join(MIGRATIONS);
    match fs::symlink_metadata(migrations.join(JOURNAL)) {
        Ok(_) => {
            recover_pending(paths)?;
            recovered = true;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Cannot inspect the migration journal: {error}. The files were not changed."
            ));
        }
    }

    let inspected = inspect(paths)?;
    let marker = inspected.marker.as_ref();
    let marker_version = marker.map_or(0, |marker| marker.version);
    // The marker names the dataset. Document schemas are numbered per
    // document, so they only identify a dataset that predates the marker.
    // A partially applied migration is still completed, because
    // needs_migration checks every document.
    let from = if marker.is_some() {
        marker_version
    } else {
        inspected.lowest_version(DATA_VERSION)
    };
    if from > DATA_VERSION {
        return Err(format!(
            "Launcher data uses dataset {from}; this launcher supports up to {DATA_VERSION}. Update VI Launcher. No files were changed."
        ));
    }

    if !inspected.needs_migration(marker) {
        return Ok(Report {
            from,
            to: DATA_VERSION,
            migrated: recovered,
            recovered,
            backup: None,
            files: vec![],
        });
    }

    // A fresh install or a marker-only change needs no document backup.
    if !inspected.has_documents() {
        if fault == Some(Fault::AfterMarker) {
            return Err("injected failure before the dataset marker".into());
        }
        write_marker(
            &paths.data,
            marker
                .map(|marker| marker.extra.clone())
                .unwrap_or_default(),
        )?;
        return Ok(Report {
            from,
            to: DATA_VERSION,
            migrated: true,
            recovered,
            backup: None,
            files: vec!["marker"],
        });
    }

    let (backup, _journal) = backup_documents(paths, from, marker.is_some())?;
    if fault == Some(Fault::AfterBackup) {
        return Err("injected failure after backup".into());
    }

    let result = apply(paths, &inspected, fault).and_then(|mut files| {
        write_marker(
            &paths.data,
            marker
                .map(|marker| marker.extra.clone())
                .unwrap_or_default(),
        )?;
        files.push("marker");
        if fault == Some(Fault::AfterMarker) {
            return Err("injected failure after the dataset marker".into());
        }
        let verified = inspect(paths)?;
        if verified.needs_migration(verified.marker.as_ref()) {
            return Err("Migration did not reach the current schema. The backup was kept.".into());
        }
        Ok(files)
    });

    match result {
        Ok(files) => {
            fs::remove_file(paths.data.join(MIGRATIONS).join(JOURNAL)).map_err(|error| {
                format!(
                    "The migration succeeded but the journal could not be removed: {error}. The backup is at {}.",
                    backup.display()
                )
            })?;
            let _ = fs::File::open(paths.data.join(MIGRATIONS))
                .and_then(|directory| directory.sync_all());
            Ok(Report {
                from,
                to: DATA_VERSION,
                migrated: true,
                recovered,
                backup: Some(backup),
                files,
            })
        }
        Err(error) => {
            // Injected failures intentionally leave the journal so the next
            // start exercises recovery. Real failures try the same recovery now.
            if fault.is_none() {
                match recover_pending(paths) {
                    Ok(()) => {
                        return Err(format!(
                            "{error} The original files were restored from {}.",
                            backup.display()
                        ));
                    }
                    Err(recovery) => {
                        return Err(format!(
                            "{error} Automatic recovery also failed: {recovery} The backup is at {}. Do not delete it.",
                            backup.display()
                        ));
                    }
                }
            }
            Err(error)
        }
    }
}

/// Current active-version pointer schema. Files without a version are schema 1.
const ACTIVE_VERSIONS_VERSION: u32 = 2;

/// Managed-version pointers written by dataset 2 (`active-versions.json`).
/// Dataset 3 folds them into the registry and keeps the file unchanged as a
/// backup; this type is only read by the migration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ActivePointers {
    #[serde(default = "legacy_active_versions")]
    pub version: u32,
    pub active: BTreeMap<String, String>,
    pub previous: BTreeMap<String, String>,
    /// Unknown fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

fn legacy_active_versions() -> u32 {
    1
}

impl Default for ActivePointers {
    fn default() -> Self {
        Self {
            version: ACTIVE_VERSIONS_VERSION,
            active: BTreeMap::new(),
            previous: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl ActivePointers {
    fn load(path: &Path) -> Result<Self, String> {
        match crate::storage::json::<Self>(path) {
            Ok(pointers) => {
                if pointers.version > ACTIVE_VERSIONS_VERSION {
                    return Err(format!(
                        "{} uses active-version schema {}; this launcher supports up to {}. Update VI Launcher. The file was not changed.",
                        path.display(),
                        pointers.version,
                        ACTIVE_VERSIONS_VERSION
                    ));
                }
                Ok(pointers)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!(
                "Cannot read {}: {error}. The file was not changed.",
                path.display()
            )),
        }
    }
}

/// A managed version folder name as dataset 2 wrote it.
fn safe_version(version: &str) -> Result<String, String> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    {
        return Err("Invalid version string".into());
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/v0.5.0-alpha.1");

    fn fixture(path: &str) -> String {
        fs::read_to_string(Path::new(FIXTURE).join(path)).unwrap()
    }

    fn paths(temp: &tempfile::TempDir) -> AppPaths {
        AppPaths::from_roots(temp.path().join("config"), temp.path().join("data"))
    }

    fn stage(temp: &tempfile::TempDir) -> AppPaths {
        let paths = paths(temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(paths.data.join("backups/100-fixture")).unwrap();
        fs::create_dir_all(paths.data.join("backups/100-fixture/data/slot")).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        for (name, content) in [
            ("preferences.json", fixture("preferences.json")),
            ("sessions.json", fixture("sessions.json")),
            ("registry.json", fixture("registry.json")),
            ("recordings.json", fixture("recordings.json")),
            ("active-versions.json", fixture("active-versions.json")),
        ] {
            fs::write(paths.data.join(name), content).unwrap();
        }
        fs::write(
            paths.data.join("backups/100-fixture/metadata.json"),
            fixture("backup-metadata.json"),
        )
        .unwrap();
        fs::write(
            paths.data.join("backups/100-fixture/data/slot/save"),
            b"fixture save",
        )
        .unwrap();
        fs::write(paths.config.join(HOST_CONFIG), fixture("host.json")).unwrap();
        fs::create_dir_all(paths.config.join("runtimes")).unwrap();
        fs::write(
            paths.config.join("runtimes/qa-fixture.json"),
            fixture("descriptor.json"),
        )
        .unwrap();
        paths
    }

    fn digest_tree(paths: &AppPaths) -> Vec<(String, String)> {
        let mut entries = vec![];
        for name in [
            "preferences.json",
            "sessions.json",
            "registry.json",
            "data-version.json",
        ] {
            let path = paths.data.join(name);
            let text = fs::read_to_string(&path).unwrap_or_else(|_| "<missing>".into());
            entries.push((format!("{}/{}", paths.data.display(), name), text));
        }
        let path = paths.config.join(HOST_CONFIG);
        let text = fs::read_to_string(&path).unwrap_or_else(|_| "<missing>".into());
        entries.push((format!("{}/{}", paths.config.display(), HOST_CONFIG), text));
        entries
    }

    #[test]
    fn previous_release_fixture_upgrades_and_preserves_user_data() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage(&temp);
        let backup_before =
            fs::read(paths.data.join("backups/100-fixture/data/slot/save")).unwrap();

        let report = run(&paths).unwrap();
        assert!(report.migrated && !report.recovered);
        assert_eq!(report.from, 1);
        assert_eq!(report.to, DATA_VERSION);
        assert!(report.backup.is_some());
        assert!(report.files.contains(&"preferences"));

        let marker: Marker = storage::json(&paths.data.join(MARKER)).unwrap();
        assert_eq!(marker.version, DATA_VERSION);
        let preferences: Value = storage::json(&paths.data.join(PREFERENCES)).unwrap();
        assert_eq!(preferences["version"], json!(PREFERENCES_VERSION));
        assert_eq!(preferences["futureField"], json!({"keep": true}));
        assert_eq!(preferences["selected"], json!("cnf-v117-amd"));

        let sessions = crate::session::read_sessions(&paths.data.join(SESSIONS))
            .unwrap()
            .unwrap();
        assert_eq!(sessions.version, SESSIONS_VERSION);
        assert_eq!(sessions.sessions.len(), 1);
        assert_eq!(sessions.sessions[0].outcome, "Stopped");
        assert_eq!(
            sessions.sessions[0].extra["futureSessionField"],
            json!("keep")
        );
        assert_eq!(sessions.sessions[0].metrics.extra["futureMetric"], json!(5));

        let registry: RegistryState = storage::json(&paths.data.join(REGISTRY)).unwrap();
        assert_eq!(registry.version, REGISTRY_VERSION);
        assert_eq!(registry.extra["futureRegistryField"], json!(true));
        assert_eq!(
            registry.active["cnf-v117-amd"],
            InstallationId::derive("cnf-v117-amd", Origin::External, Path::new("/srv/Games"))
        );
        let records = Installations::load(&paths.data.join(INSTALLATIONS)).unwrap();
        assert_eq!(
            records.records[&registry.active["cnf-v117-amd"]].root,
            PathBuf::from("/srv/Games")
        );

        let host = HostConfig::load(&paths.config.join(HOST_CONFIG)).unwrap();
        assert_eq!(host.version, HOST_VERSION);
        assert_eq!(host.runtime_roots, vec![PathBuf::from("/srv/Games")]);

        let active = ActivePointers::load(&paths.data.join(ACTIVE_VERSIONS)).unwrap();
        assert_eq!(active.version, ACTIVE_VERSIONS_VERSION);
        assert_eq!(
            fs::read(paths.data.join("backups/100-fixture/data/slot/save")).unwrap(),
            backup_before
        );
        assert!(
            paths
                .data
                .join("backups/100-fixture/metadata.json")
                .is_file()
        );

        // The immutable recording, descriptor and backup documents were not rewritten.
        assert_eq!(
            fs::read_to_string(paths.data.join(RECORDINGS)).unwrap(),
            fixture("recordings.json")
        );
        assert_eq!(
            fs::read_to_string(paths.config.join("runtimes/qa-fixture.json")).unwrap(),
            fixture("descriptor.json")
        );
    }

    #[test]
    fn a_second_run_is_a_no_op_and_does_not_create_another_backup() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage(&temp);
        run(&paths).unwrap();
        let after_first = digest_tree(&paths);
        let backups: Vec<_> = fs::read_dir(paths.data.join(MIGRATIONS))
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .collect();
        assert_eq!(backups.len(), 1);

        let second = run(&paths).unwrap();
        assert!(!second.migrated && !second.recovered);
        assert_eq!(digest_tree(&paths), after_first);
        assert_eq!(
            fs::read_dir(paths.data.join(MIGRATIONS))
                .unwrap()
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .count(),
            1
        );
    }

    #[test]
    fn interrupted_migration_recovers_the_original_documents() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage(&temp);
        let original = (
            fs::read(paths.data.join(PREFERENCES)).unwrap(),
            fs::read(paths.data.join(SESSIONS)).unwrap(),
        );

        let error = run_with(&paths, Some(Fault::AfterPreferences)).unwrap_err();
        assert!(error.contains("injected"));
        assert!(paths.data.join(MIGRATIONS).join(JOURNAL).is_file());
        // The interrupted run left a partial write behind; recovery must use the
        // backup rather than assuming the files are clean.
        assert_ne!(fs::read(paths.data.join(PREFERENCES)).unwrap(), original.0);

        let report = run(&paths).unwrap();
        assert!(report.recovered);
        assert!(report.migrated);
        // The retried migration preserved the fixture's user data.
        let preferences: Value = storage::json(&paths.data.join(PREFERENCES)).unwrap();
        assert_eq!(preferences["futureField"], json!({"keep": true}));
        let sessions = crate::session::read_sessions(&paths.data.join(SESSIONS))
            .unwrap()
            .unwrap();
        assert_eq!(sessions.sessions.len(), 1);
        assert!(!paths.data.join(MIGRATIONS).join(JOURNAL).exists());
        // The pre-migration bytes remain in the backup.
        let backup = report.backup.unwrap();
        assert_eq!(fs::read(backup.join("preferences")).unwrap(), original.0);
        assert_eq!(fs::read(backup.join("sessions")).unwrap(), original.1);
    }

    #[test]
    fn a_failure_after_the_marker_is_also_recoverable() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage(&temp);
        assert!(run_with(&paths, Some(Fault::AfterMarker)).is_err());
        assert!(paths.data.join(MIGRATIONS).join(JOURNAL).is_file());
        let report = run(&paths).unwrap();
        assert!(report.recovered);
        assert_eq!(
            crate::session::read_sessions(&paths.data.join(SESSIONS))
                .unwrap()
                .unwrap()
                .sessions
                .len(),
            1
        );
    }

    #[test]
    fn malformed_documents_are_rejected_without_changes() {
        for name in [PREFERENCES, SESSIONS, REGISTRY, RECORDINGS, ACTIVE_VERSIONS] {
            let temp = tempfile::tempdir().unwrap();
            let paths = paths(&temp);
            fs::create_dir_all(&paths.data).unwrap();
            fs::create_dir_all(&paths.config).unwrap();
            fs::write(paths.data.join(name), b"{ not json").unwrap();
            let before = fs::read(paths.data.join(name)).unwrap();
            let error = run(&paths).unwrap_err();
            assert!(error.contains("was not changed"), "{name}: {error}");
            assert_eq!(fs::read(paths.data.join(name)).unwrap(), before);
            assert!(!paths.data.join(MARKER).exists());
        }
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        fs::create_dir_all(&paths.config).unwrap();
        fs::write(paths.config.join(HOST_CONFIG), b"{ not json").unwrap();
        assert!(run(&paths).is_err());
        assert!(!paths.data.join(MARKER).exists());
    }

    #[test]
    fn unsupported_newer_schemas_are_rejected_without_changes() {
        for (name, version) in [
            (MARKER, DATA_VERSION + 1),
            (PREFERENCES, PREFERENCES_VERSION + 1),
            (REGISTRY, REGISTRY_VERSION + 1),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let paths = paths(&temp);
            fs::create_dir_all(&paths.data).unwrap();
            fs::create_dir_all(&paths.config).unwrap();
            let body = match name {
                MARKER => format!(r#"{{"version":{version},"updated":0}}"#),
                PREFERENCES => format!(r#"{{"version":{version}}}"#),
                REGISTRY => format!(r#"{{"version":{version},"active":{{}},"accepted":{{}}}}"#),
                _ => unreachable!(),
            };
            fs::write(paths.data.join(name), &body).unwrap();
            let error = run(&paths).unwrap_err();
            assert!(
                error.contains("newer") || error.contains("supports up to"),
                "{error}"
            );
            assert_eq!(fs::read_to_string(paths.data.join(name)).unwrap(), body);
        }
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        let body = format!(r#"{{"version":{}}}"#, HOST_VERSION + 1);
        fs::write(paths.config.join(HOST_CONFIG), &body).unwrap();
        assert!(run(&paths).is_err());
        assert_eq!(
            fs::read_to_string(paths.config.join(HOST_CONFIG)).unwrap(),
            body
        );
    }

    #[test]
    fn fresh_install_initializes_the_marker_without_creating_user_documents() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        let report = run(&paths).unwrap();
        assert!(report.migrated);
        let marker: Marker = storage::json(&paths.data.join(MARKER)).unwrap();
        assert_eq!(marker.version, DATA_VERSION);
        for name in [PREFERENCES, SESSIONS, REGISTRY, RECORDINGS, ACTIVE_VERSIONS] {
            assert!(!paths.data.join(name).exists(), "{name}");
        }
        assert!(!paths.data.join(MIGRATIONS).exists());
    }

    #[test]
    fn a_versioned_session_document_round_trips_unknown_fields() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(SESSIONS);
        fs::write(
            &path,
            r#"{"version":2,"sessions":[],"futureEnvelope":{"keep":true}}"#,
        )
        .unwrap();
        let document = crate::session::read_sessions(&path).unwrap().unwrap();
        assert_eq!(document.version, 2);
        assert_eq!(document.extra["futureEnvelope"], json!({"keep": true}));
        crate::session::save_sessions(&path, &[]).unwrap();
        let document = crate::session::read_sessions(&path).unwrap().unwrap();
        assert_eq!(document.extra["futureEnvelope"], json!({"keep": true}));
    }

    #[test]
    fn an_unversioned_zero_legacy_preferences_file_reconciles_cnf_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v117-amd")
            .unwrap();
        let mut legacy = adapter.defaults();
        legacy.preset = crate::adapters::Preset::Balanced;
        legacy.mode = "1440p-fg-bal".into();
        legacy.options.insert("exposure".into(), "0".into());
        let mut settings = Map::new();
        settings.insert(adapter.id.clone(), serde_json::to_value(legacy).unwrap());
        let value = json!({
            "selected": "cnf-v117-amd",
            "settings": settings,
            "keeper": "keep"
        });
        fs::write(paths.data.join(PREFERENCES), value.to_string()).unwrap();
        run(&paths).unwrap();
        let value: Value = storage::json(&paths.data.join(PREFERENCES)).unwrap();
        assert_eq!(value["version"], json!(PREFERENCES_VERSION));
        assert_eq!(value["keeper"], json!("keep"));
        assert_eq!(
            value["settings"]["cnf-v117-amd"]["preset"],
            json!("Recommended")
        );
    }

    #[test]
    fn a_partial_legacy_file_is_never_replaced_with_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        // A valid object with an invalid settings entry is malformed for the
        // launcher; migration must abort rather than save defaults over it.
        fs::write(
            paths.data.join(PREFERENCES),
            r#"{"selected":"cnf-v117-amd","settings":{"cnf-v117-amd":{"unexpected":true}}}"#,
        )
        .unwrap();
        let before = fs::read(paths.data.join(PREFERENCES)).unwrap();
        assert!(run(&paths).is_err());
        assert_eq!(fs::read(paths.data.join(PREFERENCES)).unwrap(), before);
        assert!(!paths.data.join(MARKER).exists());
    }

    #[test]
    fn unsafe_migration_document_types_are_not_followed() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths(&temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        fs::create_dir(paths.data.join(PREFERENCES)).unwrap();
        let error = run(&paths).unwrap_err();
        assert!(error.contains("Cannot read") || error.contains("Expected a regular file"));
        assert!(paths.data.join(PREFERENCES).is_dir());
        assert!(!paths.data.join(MARKER).exists());
    }

    #[test]
    fn migration_backup_and_journal_are_private() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage(&temp);
        run(&paths).unwrap();
        let mode = fs::metadata(paths.data.join(MIGRATIONS))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    const ALPHA3: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/v0.5.0-alpha.3");

    /// Stages the alpha.3 dataset-2 documents. The CNF v1.1.7 settings come
    /// from the bundled descriptor so they are always valid.
    fn stage_alpha3(temp: &tempfile::TempDir) -> (AppPaths, Settings) {
        let paths = paths(temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        let read = |name: &str| fs::read_to_string(Path::new(ALPHA3).join(name)).unwrap();
        let settings = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v117-amd")
            .unwrap()
            .named_settings(crate::adapters::Preset::Quality)
            .unwrap();
        let mut preferences: Value = serde_json::from_str(&read("preferences.json")).unwrap();
        preferences["settings"]["cnf-v117-amd"] = serde_json::to_value(&settings).unwrap();
        fs::write(
            paths.data.join(PREFERENCES),
            serde_json::to_vec_pretty(&preferences).unwrap(),
        )
        .unwrap();
        for name in [
            "registry.json",
            "active-versions.json",
            "sessions.json",
            "data-version.json",
        ] {
            fs::write(paths.data.join(name), read(name)).unwrap();
        }
        fs::write(paths.config.join(HOST_CONFIG), read("host.json")).unwrap();
        (paths, settings)
    }

    fn snapshot(paths: &AppPaths) -> Vec<(&'static str, Option<Vec<u8>>)> {
        DOCUMENTS
            .iter()
            .map(|(key, _)| (*key, fs::read(document_path(paths, key).unwrap()).ok()))
            .collect()
    }

    #[test]
    fn alpha3_registry_and_pointers_fold_into_installation_records() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, settings) = stage_alpha3(&temp);
        let pointers_before = fs::read(paths.data.join(ACTIVE_VERSIONS)).unwrap();

        let report = run(&paths).unwrap();
        assert!(report.migrated);
        assert_eq!((report.from, report.to), (2, 4));
        assert!(report.files.contains(&"installations"));
        assert!(report.files.contains(&"registry"));

        let registry = RegistryState::load(&paths.data.join(REGISTRY)).unwrap();
        let records = Installations::load(&paths.data.join(INSTALLATIONS)).unwrap();
        assert_eq!(registry.extra["futureRegistryField"], json!(true));

        // An active external root becomes that installation's record, with
        // the runtime's settings and acceptance.
        let external = Path::new("/srv/games/example-cnf");
        let cnf = InstallationId::derive("cnf-v117-amd", Origin::External, external);
        assert_eq!(registry.active["cnf-v117-amd"], cnf);
        let record = &records.records[&cnf];
        assert_eq!(record.root, external);
        assert_eq!(record.origin, Origin::External);
        assert_eq!(record.settings.as_ref(), Some(&settings));
        assert_eq!(record.accepted.as_ref().unwrap().sha256, "1".repeat(64));

        // Managed pointers become a managed record and rollback history.
        let managed = |version: &str| {
            InstallationId::derive(
                "cnf-v124-amd",
                Origin::Managed,
                &paths.data.join("runtimes/cnf-v124-amd").join(version),
            )
        };
        assert_eq!(registry.active["cnf-v124-amd"], managed("v1.2.4"));
        assert_eq!(registry.history["cnf-v124-amd"], vec![managed("v1.2.3")]);
        assert_eq!(records.records[&managed("v1.2.4")].origin, Origin::Managed);

        // Acceptance without an active root is not guessed onto anything.
        let custom = &records.unassigned.accepted["custom-runtime"];
        assert_eq!(custom.sha256, "2".repeat(64));
        assert_eq!(
            custom.wrapper_sha256.as_deref(),
            Some("3".repeat(64).as_str())
        );
        assert!(
            records
                .records
                .values()
                .all(|record| record.runtime_id != "custom-runtime")
        );
        let acceptances = records
            .records
            .values()
            .filter(|record| record.accepted.is_some())
            .count();
        assert_eq!(acceptances, 1);

        // active-versions.json stays as it was, as a read-only backup.
        assert_eq!(
            fs::read(paths.data.join(ACTIVE_VERSIONS)).unwrap(),
            pointers_before
        );

        // A second start changes nothing.
        let before = snapshot(&paths);
        let again = run(&paths).unwrap();
        assert!(!again.migrated && again.backup.is_none());
        assert_eq!(snapshot(&paths), before);
    }

    #[test]
    fn an_interrupted_dataset_3_migration_restores_every_document() {
        for fault in [
            Fault::AfterBackup,
            Fault::AfterInstallations,
            Fault::AfterRegistry,
            Fault::AfterMarker,
        ] {
            let temp = tempfile::tempdir().unwrap();
            let (paths, _) = stage_alpha3(&temp);
            let original = snapshot(&paths);
            assert!(run_with(&paths, Some(fault)).is_err(), "{fault:?}");
            recover_pending(&paths).unwrap();
            // installations.json did not exist before, so recovery removed it.
            assert_eq!(snapshot(&paths), original, "{fault:?}");
            let report = run(&paths).unwrap();
            assert!(report.migrated, "{fault:?}");
            assert!(paths.data.join(INSTALLATIONS).is_file());
        }
    }

    #[test]
    fn a_pending_dataset_2_journal_is_still_recovered() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, _) = stage_alpha3(&temp);
        let original = snapshot(&paths);
        // A journal written by the previous release lists no installations.
        let backup = paths.data.join(MIGRATIONS).join("from-1-to-2-1");
        storage::private_dir(&paths.data.join(MIGRATIONS)).unwrap();
        storage::private_dir(&backup).unwrap();
        let mut files = BTreeMap::new();
        for (key, _) in DOCUMENTS
            .iter()
            .filter(|(key, _)| !ADDED_DOCUMENTS.contains(key))
        {
            let source = document_path(&paths, key).unwrap();
            let existed = source.is_file();
            if existed {
                fs::copy(&source, backup.join(key)).unwrap();
            }
            files.insert((*key).to_owned(), existed);
        }
        storage::write_json(
            &paths.data.join(MIGRATIONS).join(JOURNAL),
            &Journal {
                version: JOURNAL_VERSION,
                from: 1,
                to: 2,
                created: 1,
                directory: "from-1-to-2-1".into(),
                files,
            },
        )
        .unwrap();
        fs::write(paths.data.join(PREFERENCES), b"{\"partial\": true}").unwrap();
        recover_pending(&paths).unwrap();
        assert_eq!(snapshot(&paths), original);
    }

    /// A dataset-3 data directory as the lifecycle release leaves it, with a
    /// valid mod-profiles document present.
    fn stage_dataset3_with_mod_profiles(temp: &tempfile::TempDir) -> (AppPaths, Vec<u8>) {
        let (paths, _) = stage_alpha3(temp);
        run(&paths).unwrap();
        let mut marker: Value = storage::json(&paths.data.join(MARKER)).unwrap();
        marker["version"] = json!(3);
        storage::write_json(&paths.data.join(MARKER), &marker).unwrap();
        let installation =
            crate::installations::Installations::load(&paths.data.join(INSTALLATIONS))
                .unwrap()
                .records
                .into_keys()
                .next()
                .unwrap();
        let mut profiles = crate::mods::profiles::ModProfiles::default();
        profiles
            .create_profile(installation.as_str(), "default", "Default", 1)
            .unwrap();
        profiles.save(&paths.data.join(MOD_PROFILES)).unwrap();
        let bytes = fs::read(paths.data.join(MOD_PROFILES)).unwrap();
        (paths, bytes)
    }

    #[test]
    fn dataset_3_moves_to_4_and_keeps_mod_profiles_byte_for_byte() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, profiles) = stage_dataset3_with_mod_profiles(&temp);
        let report = run(&paths).unwrap();
        assert!(report.migrated);
        assert_eq!((report.from, report.to), (3, 4));
        assert_eq!(fs::read(paths.data.join(MOD_PROFILES)).unwrap(), profiles);
        let backup = report.backup.unwrap();
        assert_eq!(fs::read(backup.join("modProfiles")).unwrap(), profiles);
        let marker: Marker = storage::json(&paths.data.join(MARKER)).unwrap();
        assert_eq!(marker.version, 4);
        // Already current: nothing more happens.
        assert!(!run(&paths).unwrap().migrated);
    }

    #[test]
    fn an_interrupted_dataset_4_migration_restores_mod_profiles() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, profiles) = stage_dataset3_with_mod_profiles(&temp);
        let original = snapshot(&paths);
        assert!(run_with(&paths, Some(Fault::AfterBackup)).is_err());
        // A partial write of the profiles document is undone by recovery.
        fs::write(paths.data.join(MOD_PROFILES), b"{").unwrap();
        recover_pending(&paths).unwrap();
        assert_eq!(snapshot(&paths), original);
        assert!(run_with(&paths, Some(Fault::AfterMarker)).is_err());
        let report = run(&paths).unwrap();
        assert!(report.recovered);
        assert_eq!(fs::read(paths.data.join(MOD_PROFILES)).unwrap(), profiles);
    }

    const DATASET3: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/dataset-3");
    /// The placeholder data directory the dataset-3 fixture was written for.
    const DATASET3_DATA: &str = "/home/example/.local/share/vi-launcher";
    const DATASET3_FILES: [&str; 6] = [
        "preferences.json",
        "sessions.json",
        "registry.json",
        "active-versions.json",
        "installations.json",
        "data-version.json",
    ];

    /// Regenerates `fixtures/dataset-3/` from the alpha.3 fixture with the
    /// dataset-3 migration (the PR #3 release shape), with the temporary data
    /// directory replaced by a placeholder. Run explicitly:
    /// `cargo test generate_dataset_3_fixture -- --ignored`.
    #[test]
    #[ignore = "regenerates a checked-in fixture"]
    fn generate_dataset_3_fixture() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, _) = stage_alpha3(&temp);
        run(&paths).unwrap();
        let mut marker: Value = storage::json(&paths.data.join(MARKER)).unwrap();
        marker["version"] = json!(3);
        storage::write_json(&paths.data.join(MARKER), &marker).unwrap();
        let out = Path::new(DATASET3);
        fs::create_dir_all(out).unwrap();
        let data = paths.data.display().to_string();
        for name in DATASET3_FILES {
            let text = fs::read_to_string(paths.data.join(name)).unwrap();
            fs::write(out.join(name), text.replace(&data, DATASET3_DATA)).unwrap();
        }
        fs::copy(paths.config.join(HOST_CONFIG), out.join("host.json")).unwrap();
    }

    fn stage_dataset3(temp: &tempfile::TempDir) -> AppPaths {
        let paths = paths(temp);
        fs::create_dir_all(&paths.data).unwrap();
        fs::create_dir_all(&paths.config).unwrap();
        for name in DATASET3_FILES {
            fs::copy(Path::new(DATASET3).join(name), paths.data.join(name)).unwrap();
        }
        fs::copy(
            Path::new(DATASET3).join("host.json"),
            paths.config.join(HOST_CONFIG),
        )
        .unwrap();
        paths
    }

    /// Document JSON without timestamps written at migration time, with the
    /// data directory replaced by the fixture placeholder and installation
    /// identifiers (derived from the data directory for managed installs)
    /// replaced by `runtime@root`.
    fn normalized(path: &Path, data: &Path) -> Value {
        fn strip(value: &mut Value) {
            match value {
                Value::Object(map) => {
                    map.remove("created");
                    map.remove("updated");
                    map.values_mut().for_each(strip);
                }
                Value::Array(items) => items.iter_mut().for_each(strip),
                _ => {}
            }
        }
        let placeholder = |text: String| text.replace(&data.display().to_string(), DATASET3_DATA);
        let records: Value = serde_json::from_str(&placeholder(
            fs::read_to_string(path.with_file_name("installations.json")).unwrap(),
        ))
        .unwrap();
        let mut text = placeholder(fs::read_to_string(path).unwrap());
        for (id, record) in records["records"].as_object().unwrap() {
            let stable = format!(
                "{}@{}",
                record["runtimeId"].as_str().unwrap(),
                record["root"].as_str().unwrap()
            );
            text = text.replace(id.as_str(), &stable);
        }
        let mut value: Value = serde_json::from_str(&text).unwrap();
        strip(&mut value);
        value
    }

    #[test]
    fn the_dataset_3_release_upgrades_directly_to_4() {
        let temp = tempfile::tempdir().unwrap();
        let paths = stage_dataset3(&temp);
        let before = snapshot(&paths);
        let report = run(&paths).unwrap();
        assert!(report.migrated);
        assert_eq!((report.from, report.to), (3, 4));
        // Only the marker changes; every dataset-3 document is kept byte for
        // byte, and no mod document is created.
        for ((key, old), (_, new)) in before.iter().zip(snapshot(&paths)) {
            if *key != "marker" {
                assert_eq!(old, &new, "{key}");
            }
        }
        assert!(!paths.data.join(MOD_PROFILES).exists());
        let marker: Marker = storage::json(&paths.data.join(MARKER)).unwrap();
        assert_eq!(marker.version, 4);
        RegistryState::load(&paths.data.join(REGISTRY)).unwrap();
        Installations::load(&paths.data.join(INSTALLATIONS)).unwrap();
        assert!(!run(&paths).unwrap().migrated);
    }

    #[test]
    fn dataset_2_to_3_to_4_matches_the_direct_upgrade() {
        // 2 -> 4 in one run produces the dataset-3 release documents.
        let temp = tempfile::tempdir().unwrap();
        let (paths, _) = stage_alpha3(&temp);
        let report = run(&paths).unwrap();
        assert_eq!((report.from, report.to), (2, 4));
        for name in DATASET3_FILES
            .iter()
            .filter(|name| **name != "data-version.json")
        {
            assert_eq!(
                normalized(&paths.data.join(name), &paths.data),
                normalized(&Path::new(DATASET3).join(name), Path::new(DATASET3_DATA)),
                "{name}"
            );
        }
        // 2 -> 3 (the release) and then 3 -> 4 ends in the same documents.
        let stepwise = tempfile::tempdir().unwrap();
        let stepwise = stage_dataset3(&stepwise);
        assert_eq!(run(&stepwise).unwrap().to, 4);
        for name in DATASET3_FILES
            .iter()
            .filter(|name| **name != "data-version.json")
        {
            assert_eq!(
                normalized(&paths.data.join(name), &paths.data),
                normalized(&stepwise.data.join(name), Path::new(DATASET3_DATA)),
                "{name}"
            );
        }
    }

    #[test]
    fn newer_or_malformed_mod_profiles_never_block_migration_or_startup() {
        for document in [
            br#"{"version": 9, "installations": {}}"#.as_slice(),
            br#"{"version": 1, "installations": {"not an id": {}}}"#.as_slice(),
            b"[]".as_slice(),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let (paths, _) = stage_dataset3_with_mod_profiles(&temp);
            fs::write(paths.data.join(MOD_PROFILES), document).unwrap();
            let report = run(&paths).unwrap();
            assert_eq!(report.to, 4);
            // Kept byte for byte and in the backup; only the Mods page reports it.
            assert_eq!(fs::read(paths.data.join(MOD_PROFILES)).unwrap(), document);
            let backup = report.backup.unwrap();
            assert_eq!(fs::read(backup.join("modProfiles")).unwrap(), document);
            assert!(
                crate::mods::profiles::ModProfiles::load(&paths.data.join(MOD_PROFILES)).is_err()
            );
        }
    }

    #[test]
    fn a_newer_installation_document_blocks_migration_without_changes() {
        let temp = tempfile::tempdir().unwrap();
        let (paths, _) = stage_alpha3(&temp);
        fs::write(paths.data.join(INSTALLATIONS), br#"{"version": 9}"#).unwrap();
        let before = snapshot(&paths);
        let error = run(&paths).unwrap_err();
        assert!(error.contains("supports up to"), "{error}");
        assert_eq!(snapshot(&paths), before);
        assert!(!paths.data.join(MIGRATIONS).join(JOURNAL).exists());
    }

    #[test]
    fn the_marker_names_the_source_dataset() {
        // Sessions, host and active-versions stay at schema 2 in dataset 3.
        // The report and backup name must still say dataset 3.
        let temp = tempfile::tempdir().unwrap();
        let (paths, _) = stage_alpha3(&temp);
        run(&paths).unwrap();
        // Before the fix this mixed in document schemas and reported 2.
        let report = run(&paths).unwrap();
        assert_eq!(report.from, DATA_VERSION);
    }

    #[test]
    fn version_constants_match_the_document_owners() {
        assert_eq!(PREFERENCES_VERSION, crate::PREFERENCES_VERSION);
        assert_eq!(REGISTRY_VERSION, crate::registry::REGISTRY_VERSION);
        assert_eq!(SESSIONS_VERSION, crate::session::SESSIONS_VERSION);
        assert_eq!(HOST_VERSION, crate::host_config::HOST_VERSION);
        assert_eq!(ACTIVE_VERSIONS_VERSION, ACTIVE_VERSIONS_VERSION);
        assert_eq!(DATA_VERSION, 4);
        assert_eq!(
            crate::mods::profiles::MOD_PROFILES_VERSION,
            1,
            "mod-profiles.json schema changes need a dataset migration"
        );
        assert_eq!(
            crate::installations::INSTALLATIONS_VERSION,
            1,
            "installations.json schema changes need a dataset migration"
        );
    }
}
