mod adapters;
// Shared foundation (docs/RUNTIME-MOD-CONTRACT.md); some interfaces are used
// only by tests until C02a and M02-M05 consume them.
#[cfg_attr(not(test), allow(dead_code))]
mod archive;
mod builder;
// Shared foundation (docs/RUNTIME-MOD-CONTRACT.md); some interfaces are used
// only by tests until C02a and M02-M05 consume them.
#[cfg_attr(not(test), allow(dead_code))]
mod cancel;
mod capabilities;
mod contract;
mod coordination;
mod data_migration;
mod descriptor_check;
mod execution;
mod folders;
mod gpu;
mod host;
mod host_config;
mod import_journal;
mod importer;
mod installations;
mod launcher_update;
mod layout;
mod lifecycle;
mod managed;
mod migration;
// Shared foundation (docs/RUNTIME-MOD-CONTRACT.md); some interfaces are used
// only by tests until C02a and M02-M05 consume them.
#[cfg_attr(not(test), allow(dead_code))]
mod mod_contract;
// v0.8 mod management (docs/MOD-MANAGEMENT-DESIGN.md). Reachable only from the
// Mods page commands; never from session start or launch.
#[cfg_attr(not(test), allow(dead_code))]
mod mods;
mod native;
mod paths;
mod platform;
mod preflight;
mod recommend;
mod registry;
mod research;
mod runtime_profile;
mod session;
mod sidecar;
// Shared foundation (docs/RUNTIME-MOD-CONTRACT.md); some interfaces are used
// only by tests until C02a and M02-M05 consume them.
#[cfg_attr(not(test), allow(dead_code))]
mod staging;
mod storage;
mod telemetry;
mod tools;
// Shared foundation (docs/RUNTIME-MOD-CONTRACT.md); some interfaces are used
// only by tests until C02a and M02-M05 consume them.
#[cfg_attr(not(test), allow(dead_code))]
mod transaction;
mod tray;

use adapters::{Adapter, Settings};
use capabilities::{Capability, HostCapabilities};
use execution::ExecutionMode;
use gpu::GpuDevice;
use host_config::HostConfig;
use paths::AppPaths;
use registry::{Origin, Registry, RegistryState, Runtime, Trust};
use serde::{Deserialize, Serialize};
use session::{Active, LaunchContext, LaunchKind, Summary};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tauri::{Manager, State};
use tools::Tools;

pub(crate) type App = Arc<Mutex<Engine>>;
type Result<T> = std::result::Result<T, String>;
pub(crate) const PREFERENCES_VERSION: u32 = 2;
const SNAPSHOT_LIMITS: [u32; 5] = [3, 5, 10, 20, 50];
const DEFAULT_SNAPSHOT_LIMIT: u32 = 10;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Preferences {
    pub(crate) version: u32,
    pub(crate) selected: String,
    pub(crate) previous: Option<String>,
    pub(crate) approved: BTreeSet<String>,
    pub(crate) settings: BTreeMap<String, Settings>,
    /// Automatic pre-session snapshots kept per save profile. `None` means the default.
    pub(crate) snapshot_limit: Option<u32>,
    /// Keep the screen awake during gameplay. `None` means the default, which is on.
    pub(crate) keep_awake: Option<bool>,
    /// Hold the performance power profile during gameplay. Off unless chosen.
    pub(crate) performance_profile: bool,
    /// Launcher-owned memory watchdog. `None` keeps the runtime default;
    /// `Some(false)` disables it for runtimes that support the toggle.
    #[serde(default)]
    pub(crate) watchdog_enabled: Option<bool>,
    /// First-launch setup has been completed or explicitly skipped.
    #[serde(default)]
    pub(crate) onboarded: bool,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub(crate) extra: BTreeMap<String, serde_json::Value>,
}

impl Preferences {
    fn snapshot_limit(&self) -> u32 {
        self.snapshot_limit
            .filter(|limit| SNAPSHOT_LIMITS.contains(limit))
            .unwrap_or(DEFAULT_SNAPSHOT_LIMIT)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Setup<'a> {
    version: u32,
    mock: bool,
    dev_tools: bool,
    prefs: &'a Preferences,
    runtimes: Vec<registry::RuntimeSummary<'a>>,
    installations: Vec<registry::InstallationView>,
    /// Installation records whose folder was not found. Kept, never deleted.
    detached: Vec<registry::DetachedView>,
    missing_active: Vec<registry::MissingActive>,
    discovered: Vec<adapters::Discovered>,
    health: Vec<Capability>,
    gpu_name: Option<String>,
    recommendation: recommend::Recommendation,
    runtime_root: String,
    runtime_roots: Vec<String>,
    game_directory: String,
    execution: ExecutionMode,
    needs_setup: bool,
    legacy_data: Option<String>,
    snapshot_limit: u32,
    snapshot_limits: [u32; 5],
    keep_awake: bool,
    keep_awake_available: bool,
    performance_profile: bool,
    performance_available: bool,
    watchdog_enabled: bool,
    /// Why this host is outside the supported configuration, when it is.
    unsupported_host: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    game_pid: Option<u32>,
    active: Option<Summary>,
    history: Vec<Summary>,
    logs: Vec<String>,
    external: Option<String>,
    notice: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
    runtime: Vec<String>,
    isolated: bool,
    available: bool,
    inventory: Option<storage::Inventory>,
    newest_save: Option<u64>,
}

pub(crate) struct Engine {
    home: PathBuf,
    game_directory: PathBuf,
    runtime_roots: Vec<PathBuf>,
    data: PathBuf,
    config: PathBuf,
    mock: bool,
    /// Developer research and build tooling is available only here.
    dev: bool,
    tools: Tools,
    gpu: Option<GpuDevice>,
    capabilities: HostCapabilities,
    execution: ExecutionMode,
    registry: Registry,
    adapters: Vec<Runtime>,
    prefs: Preferences,
    status: Status,
    active: Option<Active>,
    external_at: Instant,
    operation: Arc<AtomicBool>,
    /// Shader cache walks by adapter ID, dropped whenever a session ends.
    cache_details: BTreeMap<String, (Instant, Option<preflight::CacheDetails>)>,
    /// Desktop notifications waiting for the monitor thread, as (title, body).
    notifications: Vec<(String, String)>,
    /// Screen and power profile holds for the active gameplay session.
    holds: Option<host::Holds>,
    /// Test-only subscriber that records installation-change events.
    #[cfg(test)]
    event_recorder: Option<tests::EventRecorder>,
    /// Test-only modded launch contribution.
    #[cfg(test)]
    contribution: Option<tests::FixedContribution>,
    /// Test-only mod support, standing in for the compiled-in contracts,
    /// which are empty and unverified.
    #[cfg(test)]
    mod_support: Option<mod_contract::ModSupport>,
    _instance: storage::Lock,
}

/// Which mutable state a gameplay session uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SessionKind {
    /// The installation's own saves and caches.
    #[default]
    Vanilla,
    /// The selected mod profile's deployment and separate modded state.
    Modded,
}

impl Engine {
    fn new(home: PathBuf, paths: AppPaths, mock: bool) -> Result<Self> {
        let dev = development_mode(mock);
        // The synthetic root overlap check must happen before any migration
        // writes, so a misconfigured mock data directory cannot create files in
        // a runtime root.
        if mock {
            let host = HostConfig::load(&paths.host_config())?;
            let roots = host.runtime_roots(&home);
            storage::check_mock_root(&paths.data, &roots[0]).map_err(err)?;
        }
        storage::private_dir(&paths.data).map_err(err)?;
        // Hold the instance lock before migration so a second launcher cannot
        // rewrite the documents while this process owns them in memory.
        let instance = storage::lock(&paths.data.join("instance.lock"))
            .map_err(|error| format!("Cannot acquire the launcher instance lock: {error}"))?;
        // A journal from an interrupted runtime import is resolved before any
        // migration or discovery reads the documents it protects.
        let import_notice = import_journal::recover(&paths.config, &paths.data).map_err(err)?;
        data_migration::run(&paths)?;
        let host = HostConfig::load(&paths.host_config())?;
        let config = paths.config;
        let data = paths.data;
        let tools = Tools::new(host.tools.clone());
        let gpus = gpu::enumerate();
        let gpu = gpu::select(&gpus, host.gpu.as_deref()).cloned();
        let gpu_notice = host.gpu.as_ref().filter(|_| gpu.is_none()).map(|wanted| {
            format!(
                "The configured GPU '{wanted}' was not found. GPU memory readings are unavailable."
            )
        });
        let startup_notice = match (import_notice, gpu_notice) {
            (Some(import), Some(gpu)) => Some(format!("{import} {gpu}")),
            (Some(notice), None) | (None, Some(notice)) => Some(notice),
            (None, None) => None,
        };
        let capabilities = HostCapabilities::detect(&tools, &gpus, &home, host.proton.as_deref());
        let execution = host.execution;
        let mut runtime_roots = host.runtime_roots(&home);
        let mut game_directory = host.game_directory(&home);
        storage::sweep_trash(&data.join("backups"));
        storage::sweep_backup_staging(&data);
        // Finish or roll back interrupted managed installs, repairs and
        // removals before discovery reads the managed store. Anything that
        // cannot be resolved stays and blocks the operations it affects.
        let store = managed::ManagedStore::new(&data);
        let _ = store.recover();
        let transaction_notice = match store.unresolved() {
            Ok(unresolved) => unresolved.first().map(transaction::Unresolved::message),
            Err(error) => Some(error),
        };
        let startup_notice = match (startup_notice, transaction_notice) {
            (Some(first), Some(second)) => Some(format!("{first} {second}")),
            (first, second) => first.or(second),
        };
        // Abandoned mod imports. Never fails startup; interrupted mod
        // deployments were handled by the shared transaction store above.
        mods::service::ModService::new(&data).startup();
        storage::sweep_session_temp(&data);
        if mock {
            let fixture = data.join("fixture");
            let save = fixture.join("mock-saves");
            storage::private_dir(&fixture).map_err(err)?;
            if !save.exists() {
                storage::private_dir(&save).map_err(err)?;
                fs::write(
                    save.join("synthetic-slot.txt"),
                    "VI Launcher save fixture\n",
                )
                .map_err(err)?;
            }
            let recording = fixture.join("cnf-eval/recordings/controller-demo");
            if !recording.exists() {
                storage::private_dir(&recording).map_err(err)?;
                fs::write(recording.join("input.jsonl"), "{\"synthetic\":true}\n").map_err(err)?;
            }
            fs::create_dir_all(fixture.join("cnf-eval/src/larp-amd")).map_err(err)?;
            write_mock_benchmarks(&fixture)?;
            runtime_roots = vec![fixture.clone()];
            game_directory = fixture;
        }
        let preferences_path = data.join("preferences.json");
        let stored = match storage::json::<Preferences>(&preferences_path) {
            Ok(prefs) => Some(prefs),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(format!(
                    "Cannot read {}: {error}. The file was not changed. Restore it from a migration backup or repair it before starting VI Launcher.",
                    preferences_path.display()
                ));
            }
        };
        let needs_migration = stored
            .as_ref()
            .is_some_and(|prefs| prefs.version < PREFERENCES_VERSION);
        let mut prefs = stored.unwrap_or_default();
        let stored_history = session::read_sessions(&data.join("sessions.json"))?;
        let can_prune = stored_history.is_some();
        let mut history = stored_history
            .map(|document| document.sessions)
            .unwrap_or_default();
        history.truncate(50);
        if can_prune {
            prune_session_traces(&data, &history);
        }
        let (adapters, registry) =
            Self::detect(&runtime_roots, &config, &data, mock, &mut prefs, None)?;
        if !mock {
            for adapter in &adapters {
                let profile = adapter.root.join(&adapter.save_path);
                if let Some(parent) = profile.parent()
                    && parent.starts_with(&adapter.root)
                {
                    storage::sweep_restore_staging(parent);
                }
            }
        }
        if needs_migration {
            storage::write_json(&preferences_path, &prefs)
                .map_err(|error| format!("Cannot migrate launcher preferences: {error}"))?;
        }
        let mut state = Self {
            home,
            game_directory,
            runtime_roots,
            data,
            config,
            mock,
            dev,
            tools,
            gpu,
            capabilities,
            execution,
            registry,
            adapters,
            prefs,
            active: None,
            external_at: Instant::now(),
            operation: Arc::new(AtomicBool::new(false)),
            cache_details: BTreeMap::new(),
            notifications: vec![],
            holds: None,
            #[cfg(test)]
            event_recorder: None,
            #[cfg(test)]
            contribution: None,
            #[cfg(test)]
            mod_support: None,
            _instance: instance,
            status: Status {
                game_pid: None,
                active: None,
                history,
                logs: vec![],
                external: None,
                notice: startup_notice,
            },
        };
        let rules = state.process_rules();
        state.status.external = session::external_conflict(state.mock, &rules).map(str::to_owned);
        Ok(state)
    }

    /// Descriptor-provided process names plus the roots they may belong to.
    /// A process only counts as a runtime when it is rooted inside an
    /// installation, so common names such as `main` cannot block a launch.
    fn process_rules(&self) -> session::ProcessRules {
        let home = fs::canonicalize(&self.home).unwrap_or_else(|_| self.home.clone());
        let mut roots: Vec<PathBuf> = self
            .runtime_roots
            .iter()
            .chain(self.adapters.iter().map(|adapter| &adapter.root))
            .chain(std::iter::once(&self.game_directory))
            .filter_map(|root| fs::canonicalize(root).ok())
            // A root that covers the whole filesystem or the user's home would
            // make every process look like a runtime; discovery may still use
            // it, but process ownership must stay specific.
            .filter(|root| root != Path::new("/") && root != &home)
            .collect();
        roots.sort();
        roots.dedup();
        let mut conflict: Vec<String> = self
            .adapters
            .iter()
            .flat_map(|adapter| adapter.conflict_processes.iter().cloned())
            .collect();
        conflict.sort();
        conflict.dedup();
        session::ProcessRules {
            conflict,
            game: self
                .adapters
                .iter()
                .find(|adapter| adapter.id == self.prefs.selected)
                .and_then(|adapter| adapter.game_process.clone()),
            roots,
        }
    }

    fn detect(
        runtime_roots: &[PathBuf],
        config: &Path,
        data: &Path,
        mock: bool,
        prefs: &mut Preferences,
        importing: Option<(&str, &Path)>,
    ) -> Result<(Vec<Runtime>, Registry)> {
        let registry_path = data.join("registry.json");
        let (adapters, registry) = if mock {
            let root = data.join("fixture");
            let roster: Vec<Runtime> = adapters::roster(true)
                .into_iter()
                .filter(|adapter| {
                    adapter.id != "mock-candidate" || prefs.approved.contains(&adapter.id)
                })
                .map(|adapter| Runtime {
                    installation: None,
                    version: adapter
                        .release
                        .clone()
                        .unwrap_or_else(|| adapter.revision.clone()),
                    adapter,
                    root: root.clone(),
                    origin: Origin::External,
                    trust: Trust::Official,
                    distribution: native::Distribution::Legacy,
                })
                .collect();
            let registry = Registry::discover(
                &[],
                &[],
                &data.join("runtimes"),
                RegistryState::default(),
                installations::Installations::default(),
                &[],
                registry_path,
                None,
            );
            (roster, registry)
        } else {
            let mut descriptors: Vec<registry::Descriptor> = adapters::roster(false)
                .into_iter()
                .map(|adapter| registry::Descriptor {
                    adapter,
                    trust: Trust::Official,
                })
                .collect();
            descriptors.extend(registry::user_descriptors(config));
            let state = RegistryState::load(&registry_path)?;
            let records =
                installations::Installations::load(&data.join(installations::INSTALLATIONS))?;
            let backups = storage::backups(data);
            let mod_state = storage::canonical_or_given(&data.join(mods::deploy::MOD_STATE));
            let sources: Vec<installations::BackupSource> = backups
                .iter()
                .map(|backup| installations::BackupSource {
                    id: &backup.id,
                    profile: &backup.profile,
                    root: backup.root.as_deref().map(Path::new),
                    mod_state: Some(&mod_state),
                })
                .collect();
            let mut registry = Registry::discover(
                &descriptors,
                runtime_roots,
                &data.join("runtimes"),
                state,
                records,
                &sources,
                registry_path,
                importing,
            );
            registry.persist()?;
            (registry.active(), registry)
        };
        let mut registry = registry;
        for adapter in &adapters {
            if let Some(current) = prefs.settings.get_mut(&adapter.id) {
                adapter.reconcile_settings(current, prefs.version < PREFERENCES_VERSION);
            }
        }
        prefs.version = prefs.version.max(PREFERENCES_VERSION);
        for adapter in &adapters {
            prefs
                .settings
                .entry(adapter.id.clone())
                .or_insert_with(|| adapter.defaults());
        }
        // Settings belong to the active installation. An installation without
        // its own settings starts from the runtime's current ones.
        if !mock {
            for adapter in &adapters {
                match registry.settings(adapter).cloned() {
                    Some(mut saved) => {
                        adapter.reconcile_settings(&mut saved, false);
                        if adapter.validate(&saved).is_ok() {
                            prefs.settings.insert(adapter.id.clone(), saved);
                        }
                    }
                    None => {
                        if let Some(current) = prefs.settings.get(&adapter.id).cloned() {
                            registry.set_settings(adapter, current)?;
                        }
                    }
                }
            }
        }
        if !adapters.iter().any(|adapter| adapter.id == prefs.selected) {
            prefs.selected = adapters
                .iter()
                .find(|adapter| !adapter.opt_in)
                .map_or_else(String::new, |adapter| adapter.id.clone());
        }
        Ok((adapters, registry))
    }

    /// Re-runs discovery after descriptors or registry state changed.
    /// Every runtime an update could activate, including staged opt-in builds
    /// that are installed but not currently selected.
    fn approval_candidates(&self) -> Vec<Runtime> {
        if self.mock {
            let root = self.data.join("fixture");
            adapters::roster(true)
                .into_iter()
                .map(|adapter| Runtime {
                    installation: None,
                    version: adapter
                        .release
                        .clone()
                        .unwrap_or_else(|| adapter.revision.clone()),
                    adapter,
                    root: root.clone(),
                    origin: Origin::External,
                    trust: Trust::Official,
                    distribution: native::Distribution::Legacy,
                })
                .collect()
        } else {
            self.registry.installations().to_vec()
        }
    }

    /// Ensures an imported runtime folder is discoverable. Descriptor paths are
    /// relative to an installation root, so the exact folder must be a root;
    /// being nested below a broader configured root is not enough. The folder
    /// is added and persisted when it is not already present. This prevents a
    /// half-import where the descriptor is saved but the installation cannot be
    /// selected.
    fn ensure_runtime_root(&mut self, folder: &Path) -> Result<bool> {
        let canonical = fs::canonicalize(folder)
            .map_err(|error| format!("Cannot resolve {}: {error}", folder.display()))?;
        let covered = self
            .runtime_roots
            .iter()
            .any(|root| fs::canonicalize(root).is_ok_and(|root| root == canonical));
        if covered {
            return Ok(false);
        }
        // Keep a configured root that is missing right now (an unmounted
        // drive or share): only the implicit default is dropped when absent.
        let implicit_default = self.home.join("Games");
        let mut roots: Vec<PathBuf> = self
            .runtime_roots
            .iter()
            .filter(|root| root.is_dir() || root.as_path() != implicit_default.as_path())
            .cloned()
            .collect();
        roots.push(folder.to_path_buf());
        let config = HostConfig::persist(
            &self.config.join(crate::paths::HOST_CONFIG),
            roots,
            Some(self.game_directory.clone()),
            self.execution,
        )?;
        self.runtime_roots = config.runtime_roots(&self.home);
        Ok(true)
    }

    /// Imports a folder that has no descriptor of its own by registering the
    /// nearest installation root of a bundled reviewed layout. The applied
    /// adapter and its integrity pins stay unchanged: importing never accepts a
    /// build, so a different executable remains visible as a launch issue until
    /// the user explicitly accepts it.
    fn import_supported_layout(&mut self, folder: &Path) -> Result<String> {
        let templates = adapters::roster(false);
        let found = layout::detect(folder, &templates, Some(&self.home)).ok_or_else(|| {
            format!(
                "No supported runtime layout was found in {} or up to {} parent folders. \
                 Supported layouts expect their reviewed files at these relative paths: {}. \
                 For other builds, place a vi-runtime.json descriptor in the selected folder. \
                 Nothing was changed.",
                folder.display(),
                layout::ANCESTOR_LIMIT,
                layout::supported(&templates)
            )
        })?;
        let snapshot = self.import_snapshot();
        let root_changed = self.would_change_root(&found.root)?;
        self.begin_import(&snapshot, root_changed, None)?;
        let root_changed = match self.ensure_runtime_root(&found.root) {
            Ok(changed) => changed,
            Err(error) => return Err(self.rollback_import(snapshot, root_changed, error)),
        };
        #[cfg(test)]
        if IMPORT_CRASH.with(|fault| fault.get()) == 1 {
            panic!("injected interruption after the runtime root was saved");
        }
        let result = (|| -> Result<String> {
            self.refresh()?;
            #[cfg(test)]
            if IMPORT_CRASH.with(|fault| fault.get()) == 4 {
                panic!("injected interruption after the installation record was saved");
            }
            self.registry.select(&found.adapter_id, &found.root)?;
            #[cfg(test)]
            if IMPORT_FAULT.with(|fault| fault.get()) {
                return Err("injected failure after the selection was saved".into());
            }
            #[cfg(test)]
            if IMPORT_CRASH.with(|fault| fault.get()) == 3 {
                panic!("injected interruption after the active pointer was saved");
            }
            self.refresh()?;
            Ok(found.adapter_id.clone())
        })();
        match result {
            Ok(id) => self.finish_import(snapshot, root_changed, id),
            Err(error) => Err(self.rollback_import(snapshot, root_changed, error)),
        }
    }

    /// Imports an existing runtime folder in place.
    ///
    /// The operation is transactional: if any later step fails (descriptor
    /// write, discovery, installation selection), the descriptor created by
    /// this import is removed and the previous runtime roots/host config are
    /// restored. A folder outside the configured roots is registered as a root
    /// first, so the runtime is selectable. Importing a second installation for
    /// an already-known runtime is supported when its descriptor bytes match;
    /// a different descriptor with the same id is rejected before any change.
    ///
    /// The import holds the operation lease. Its selection is reported to
    /// installation-change subscribers with `after_change(Activate)` only: the
    /// new installation has no identity to ask about before discovery.
    fn import_runtime(&mut self, folder: &Path, descriptor: Option<&Path>) -> Result<String> {
        if self.active.is_some() {
            return Err("Stop the session before importing a runtime".into());
        }
        let _lease = self.exclusive()?;
        let before: BTreeMap<String, contract::InstallationId> = self
            .registry
            .active()
            .iter()
            .map(|runtime| (runtime.id.clone(), runtime.installation_id()))
            .collect();
        let id = self.import_runtime_locked(folder, descriptor)?;
        if let Some(new) = self.active_installation(&id) {
            let old = before.get(&id);
            if old != Some(&new) {
                self.after_installation_change(
                    old.unwrap_or(&new),
                    &new,
                    mod_contract::InstallationChange::Activate,
                );
            }
        }
        Ok(id)
    }

    fn import_runtime_locked(
        &mut self,
        folder: &Path,
        descriptor: Option<&Path>,
    ) -> Result<String> {
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("Choose an absolute path to an existing runtime folder".into());
        }
        let descriptor_path = descriptor
            .map(Path::to_path_buf)
            .unwrap_or_else(|| folder.join("vi-runtime.json"));
        if !descriptor_path.is_file() {
            if descriptor.is_some() {
                return Err(format!(
                    "Cannot read {}: the descriptor does not exist",
                    descriptor_path.display()
                ));
            }
            return self.import_supported_layout(folder);
        }
        let mut adapter: Adapter = storage::json(&descriptor_path)
            .map_err(|error| format!("Cannot read {}: {error}", descriptor_path.display()))?;
        if adapter.version == 0 || adapter.version > adapters::MANIFEST_VERSION {
            return Err(format!(
                "The runtime descriptor uses manifest schema {}; this launcher supports up to {}. Update VI Launcher. Nothing was changed.",
                adapter.version,
                adapters::MANIFEST_VERSION
            ));
        }
        adapter.normalize();
        if !storage::id(&adapter.id) {
            return Err("The runtime descriptor has an invalid ID".into());
        }
        adapters::validate_user_descriptor(&adapter)?;
        if !folder.join(&adapter.wrapper).is_file() && !folder.join(&adapter.binary).is_file() {
            return Err(
                "The folder does not contain the descriptor's wrapper or executable".into(),
            );
        }

        let descriptors = self.config.join("runtimes");
        storage::private_dir(&descriptors).map_err(err)?;
        let destination = descriptors.join(format!("{}.json", adapter.id));

        // Bounded read of the descriptor bytes, used both for the copy and to
        // recognise an identical descriptor from an earlier installation.
        let file = storage::regular_file(&descriptor_path).map_err(err)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(file, 2 * 1024 * 1024 + 1),
            &mut bytes,
        )
        .map_err(err)?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err("The runtime descriptor is too large".into());
        }
        let shared = match fs::symlink_metadata(&destination) {
            Ok(_) => {
                let existing = fs::read(&destination).map_err(err)?;
                if existing != bytes {
                    return Err(format!(
                        "A different descriptor named {} already exists. Remove it from {} before importing a conflicting runtime.",
                        adapter.id,
                        descriptors.display()
                    ));
                }
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(err(error)),
        };

        let snapshot = self.import_snapshot();
        let root_changed = self.would_change_root(folder)?;
        self.begin_import(
            &snapshot,
            root_changed,
            Some(import_journal::DescriptorRecord {
                name: adapter.id.clone(),
                digest: import_journal::digest(&bytes),
                created: !shared,
            }),
        )?;
        let root_changed = match self.ensure_runtime_root(folder) {
            Ok(changed) => changed,
            Err(error) => return Err(self.rollback_import(snapshot, root_changed, error)),
        };
        #[cfg(test)]
        if IMPORT_CRASH.with(|fault| fault.get()) == 1 {
            panic!("injected interruption after the runtime root was saved");
        }

        let result = (|| -> Result<String> {
            if !shared {
                let mut target = tempfile::NamedTempFile::new_in(&descriptors).map_err(err)?;
                use std::io::Write;
                target.write_all(&bytes).map_err(err)?;
                target.as_file().sync_all().map_err(err)?;
                match target.persist_noclobber(&destination) {
                    Ok(_) => {}
                    Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                        // A concurrent import wrote the same or a different file.
                        let existing = fs::read(&destination).map_err(err)?;
                        if existing != bytes {
                            return Err(format!(
                                "A different descriptor named {} was created during import",
                                adapter.id
                            ));
                        }
                    }
                    Err(error) => return Err(err(error.error)),
                }
            }
            #[cfg(test)]
            if IMPORT_CRASH.with(|fault| fault.get()) == 2 {
                panic!("injected interruption after the descriptor was saved");
            }
            self.refresh_importing(Some((&adapter.id, folder)))?;
            #[cfg(test)]
            if IMPORT_CRASH.with(|fault| fault.get()) == 4 {
                panic!("injected interruption after the installation record was saved");
            }
            self.registry.select(&adapter.id, folder)?;
            #[cfg(test)]
            if IMPORT_FAULT.with(|fault| fault.get()) {
                return Err("injected failure after the selection was saved".into());
            }
            #[cfg(test)]
            if IMPORT_CRASH.with(|fault| fault.get()) == 3 {
                panic!("injected interruption after the active pointer was saved");
            }
            self.refresh()?;
            Ok(adapter.id.clone())
        })();

        match result {
            Ok(id) => self.finish_import(snapshot, root_changed, id),
            Err(error) => {
                // Roll back only what this import created.
                if !shared {
                    let same = fs::read(&destination).is_ok_and(|existing| existing == bytes);
                    if same {
                        let _ = fs::remove_file(&destination);
                    }
                }
                Err(self.rollback_import(snapshot, root_changed, error))
            }
        }
    }

    /// Whether registering this folder would add a runtime root. Read-only and
    /// computed before the journal so recovery knows if `host.json` changes.
    fn would_change_root(&self, folder: &Path) -> Result<bool> {
        let canonical = fs::canonicalize(folder)
            .map_err(|error| format!("Cannot resolve {}: {error}", folder.display()))?;
        Ok(!self
            .runtime_roots
            .iter()
            .any(|root| fs::canonicalize(root).is_ok_and(|root| root == canonical)))
    }

    /// Writes the transaction journal before the first mutation of an import.
    fn begin_import(
        &self,
        snapshot: &ImportSnapshot,
        root_changed: bool,
        descriptor: Option<import_journal::DescriptorRecord>,
    ) -> Result<()> {
        let mut journal = import_journal::Journal::new(root_changed);
        journal.host = snapshot
            .host
            .as_ref()
            .map(|before| import_journal::FileSnapshot {
                before: before.clone(),
            });
        journal.registry = snapshot
            .registry
            .as_ref()
            .map(|before| import_journal::FileSnapshot {
                before: before.clone(),
            });
        journal.installations =
            snapshot
                .installations
                .as_ref()
                .map(|before| import_journal::FileSnapshot {
                    before: before.clone(),
                });
        journal.descriptor = descriptor;
        import_journal::write(&self.data, &journal)
    }

    /// Commits an import by clearing its journal. If that fails the import is
    /// rolled back, because a journal left behind would undo it on the next start.
    fn finish_import(
        &mut self,
        snapshot: ImportSnapshot,
        root_changed: bool,
        id: String,
    ) -> Result<String> {
        match import_journal::clear(&self.data) {
            Ok(()) => Ok(id),
            Err(error) => Err(self.rollback_import(
                snapshot,
                root_changed,
                format!("The runtime was imported but its transaction journal could not be cleared: {error}"),
            )),
        }
    }

    /// Captures everything an import can change outside the descriptor: the
    /// host configuration, the active-runtime pointer file and the in-memory
    /// copies derived from them.
    fn import_snapshot(&self) -> ImportSnapshot {
        let read = |path: &Path| match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => fs::read(path).ok().map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(None),
            // A directory, link or unreadable file is never overwritten.
            _ => None,
        };
        let host_path = self.config.join(crate::paths::HOST_CONFIG);
        let registry_path = self.data.join("registry.json");
        let installations_path = self.data.join(installations::INSTALLATIONS);
        ImportSnapshot {
            host: read(&host_path),
            registry: read(&registry_path),
            installations: read(&installations_path),
            host_path,
            registry_path,
            installations_path,
            roots: self.runtime_roots.clone(),
            game: self.game_directory.clone(),
            execution: self.execution,
        }
    }

    /// Restores the snapshot with atomic writes. A failed restore step is
    /// reported in the returned message together with the file that needs
    /// attention, instead of being ignored.
    fn rollback_import(
        &mut self,
        snapshot: ImportSnapshot,
        root_changed: bool,
        error: String,
    ) -> String {
        let mut problems = Vec::new();
        let mut restore = |path: &Path, previous: &Option<Option<Vec<u8>>>| {
            let outcome = match previous {
                Some(Some(bytes)) => storage::write_bytes(path, bytes),
                Some(None) => match fs::remove_file(path) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                    _ => Ok(()),
                },
                None => return,
            };
            if let Err(error) = outcome {
                problems.push(format!("{}: {error}", path.display()));
            }
        };
        if root_changed {
            restore(&snapshot.host_path, &snapshot.host);
            self.runtime_roots = snapshot.roots;
            self.game_directory = snapshot.game;
            self.execution = snapshot.execution;
        }
        restore(&snapshot.registry_path, &snapshot.registry);
        restore(&snapshot.installations_path, &snapshot.installations);
        if let Err(refresh) = self.refresh() {
            problems.push(format!("reloading the restored state failed: {refresh}"));
        }
        if problems.is_empty()
            && let Err(error) = import_journal::clear(&self.data)
        {
            problems.push(error);
        }
        if problems.is_empty() {
            error
        } else {
            format!(
                "{error}. The previous configuration could not be fully restored ({}). \
                 Restart VI Launcher; if the runtime list looks wrong, check these files.",
                problems.join("; ")
            )
        }
    }

    fn refresh(&mut self) -> Result<()> {
        self.refresh_importing(None)
    }

    /// Re-runs discovery. `importing` names a runtime and the folder it is
    /// being imported from, which its descriptor may register.
    fn refresh_importing(&mut self, importing: Option<(&str, &Path)>) -> Result<()> {
        let (adapters, registry) = Self::detect(
            &self.runtime_roots,
            &self.config,
            &self.data,
            self.mock,
            &mut self.prefs,
            importing,
        )?;
        self.adapters = adapters;
        self.registry = registry;
        Ok(())
    }

    fn adapter(&self, id: &str) -> Result<&Runtime> {
        self.adapters
            .iter()
            .find(|adapter| adapter.id == id)
            .ok_or("Unknown runtime".into())
    }

    /// Builds the integrity acceptance for a runtime. Official reviewed
    /// runtimes never allow a changed wrapper; legacy/user runtimes may use a
    /// wrapper digest the user explicitly accepted.
    fn acceptance(&self, runtime: &Runtime) -> registry::Acceptance<'_> {
        let accepted = self.registry.accepted(runtime);
        registry::Acceptance {
            exe_digest: accepted.map(|item| item.sha256.as_str()),
            wrapper_digest: accepted.and_then(|item| item.wrapper_sha256.as_deref()),
            allow_wrapper_change: !matches!(runtime.trust, Trust::Official),
        }
    }

    fn profile(&self, id: &str) -> Result<PathBuf> {
        let adapter = self.profile_owner(id)?;
        storage::checked_dir(&adapter.root, Path::new(&adapter.save_path)).map_err(err)
    }

    /// Every backup, with the installation it belongs to. Several
    /// installations can share one save profile name.
    fn backup_views(&self) -> Vec<BackupView> {
        storage::backups(&self.data)
            .into_iter()
            .map(|backup| BackupView {
                installation_id: self
                    .registry
                    .backup_owner(&backup, &self.data)
                    .map(|id| id.as_str().to_owned()),
                backup,
            })
            .collect()
    }

    /// The installation whose save profile `id` names. Several installations
    /// can share a profile name. Save operations must target the installation
    /// that is actually selected, not the first one discovery happened to
    /// return.
    fn profile_owner(&self, id: &str) -> Result<&Runtime> {
        self.adapters
            .iter()
            .find(|adapter| adapter.id == self.prefs.selected && adapter.profile == id)
            .or_else(|| self.adapters.iter().find(|adapter| adapter.profile == id))
            .ok_or_else(|| "Unknown save profile".into())
    }

    /// The relocations a restore of `backup` into profile `id` may map the
    /// backup's recorded folder through. A backup that belongs to another
    /// installation is refused: after a relocation, a new installation can
    /// occupy the old folder, so paths alone cannot tell the two apart. Only
    /// the target installation's own backups follow its verified relocation
    /// history, oldest first. Backups without an owner get no mapping, so the
    /// recorded folder must match the selected profile exactly.
    fn restore_moves(&self, id: &str, backup: &str) -> Result<Vec<(PathBuf, PathBuf)>> {
        let target = self.profile_owner(id)?.installation.as_ref();
        let Some(backup) = storage::backups(&self.data)
            .into_iter()
            .find(|item| item.id == backup)
        else {
            // The restore itself reports the missing or unreadable backup.
            return Ok(Vec::new());
        };
        let owner = self.registry.backup_owner(&backup, &self.data);
        match (owner, target) {
            (Some(owner), Some(target)) if owner == *target => Ok(self
                .registry
                .record(target)
                .map(|record| {
                    record
                        .relocations
                        .iter()
                        .map(|moved| (moved.from.clone(), moved.to.clone()))
                        .collect()
                })
                .unwrap_or_default()),
            (Some(owner), _) => {
                let folder = self
                    .registry
                    .record(&owner)
                    .map(|record| record.root.display().to_string())
                    .unwrap_or_else(|| owner.as_str().to_owned());
                Err(format!(
                    "This backup belongs to another installation of this runtime ({folder}). Select that installation to restore it. Nothing was changed."
                ))
            }
            (None, _) => Ok(Vec::new()),
        }
    }

    fn tick(&mut self) {
        if let Some(active) = &mut self.active {
            let finished = match active.poll() {
                Ok(finished) => finished,
                Err(error) => {
                    self.status.notice = Some(format!("Session supervision error: {error}"));
                    false
                }
            };
            self.status.active = Some(active.summary.clone());
            self.status.game_pid = active.game_pid();
            self.status.logs = active.logs();
            if finished {
                self.holds = None;
                self.cache_details.clear();
                let active = self.active.take().unwrap();
                self.status.active = None;
                self.status.game_pid = None;
                if active.summary.synthetic
                    && active.summary.kind == LaunchKind::Benchmark
                    && active.summary.outcome == "Completed"
                {
                    let result = self
                        .game_directory
                        .join("victory-bench/runs")
                        .join(format!("{}-mock-measured", active.summary.id));
                    if let Err(error) = record_mock_benchmark(&result, &active.summary) {
                        self.status.notice = Some(format!(
                            "Could not save synthetic benchmark result: {error}"
                        ));
                    }
                }
                let trace = active.take_trace();
                let logs = active.events();
                self.notifications
                    .extend(session_notification(&active.summary));
                if let Err(error) = self.remember_session_with_log(active.summary, trace, &logs) {
                    self.status.notice = Some(error);
                }
            }
        } else if self.external_at.elapsed() >= Duration::from_secs(5) {
            let rules = self.process_rules();
            self.status.external = session::external_conflict(self.mock, &rules).map(str::to_owned);
            self.external_at = Instant::now();
        }
    }

    fn remember_session_with_log(
        &mut self,
        mut summary: Summary,
        trace: telemetry::Trace,
        logs: &[String],
    ) -> Result<()> {
        if !logs.is_empty() {
            let mut text = logs.join("\n");
            text.push('\n');
            // A missing log never hides the session, so a write failure only drops the log.
            summary.has_log =
                storage::write_text(&self.data.join(format!("log-{}.txt", summary.id)), &text)
                    .is_ok();
        }
        self.remember_session(summary, trace)
    }

    fn remember_session(&mut self, mut summary: Summary, trace: telemetry::Trace) -> Result<()> {
        let trace_error = if trace.is_empty() {
            None
        } else {
            let path = self.data.join(format!("trace-{}.json", summary.id));
            match storage::write_json(&path, &trace) {
                Ok(()) => {
                    summary.has_trace = true;
                    None
                }
                Err(error) => Some(format!("Cannot persist session telemetry: {error}")),
            }
        };
        self.status.history.insert(0, summary);
        self.status.history.truncate(50);
        session::save_sessions(&self.data.join("sessions.json"), &self.status.history)
            .map_err(|error| format!("Cannot persist session history: {error}"))?;
        prune_session_traces(&self.data, &self.status.history);
        trace_error.map_or(Ok(()), Err)
    }

    fn launch(&mut self, kind: LaunchKind) -> Result<()> {
        self.launch_session(kind, SessionKind::Vanilla)
    }

    /// The registered modded launch contribution: mod management's live
    /// deployment of the selected profile. It is asked only after the
    /// runtime contract reports verified mod support, so every modded launch
    /// is still refused while no runtime has one.
    fn launch_contribution(&self) -> Option<Box<dyn mod_contract::LaunchContribution + '_>> {
        #[cfg(test)]
        if let Some(contribution) = &self.contribution {
            return Some(Box::new(contribution.clone()));
        }
        Some(Box::new(mods::service::ModService::new(&self.data)))
    }

    /// Authorizes a modded session for `runtime` or explains why not. The
    /// runtime's reviewed mod support is checked first, so a runtime without
    /// a verified contract is refused whatever mod management reports.
    fn authorize_modded(&self, runtime: &Runtime) -> Result<mod_contract::AuthorizedModLaunch> {
        let support = self.mod_support(runtime);
        if support.contract().is_none() {
            return Err(mod_contract::MODDED_LAUNCH_UNAVAILABLE.into());
        }
        let installation = runtime.installation_id();
        let contribution = self
            .launch_contribution()
            .ok_or(mod_contract::MODDED_LAUNCH_UNAVAILABLE)?;
        contribution
            .for_launch(&installation)?
            .authorize(
                &installation,
                &support,
                &self.data.join("mods").join("deploy"),
                &self.data.join("mod-state"),
            )?
            .ok_or_else(|| "Select a mod profile and deploy it before a modded session".into())
    }

    /// The runtime's reviewed mod support, as its runtime contract reports it.
    fn mod_support(&self, runtime: &Runtime) -> mod_contract::ModSupport {
        #[cfg(test)]
        if let Some(support) = &self.mod_support {
            return support.clone();
        }
        contract::RuntimeContract::of(runtime, contract::LifecyclePolicy::CURRENT)
            .capabilities
            .mods
    }

    fn launch_session(&mut self, kind: LaunchKind, session: SessionKind) -> Result<()> {
        self.tick();
        if kind == LaunchKind::Benchmark {
            // Research benchmarks are developer tooling; saved benchmark
            // results are already hidden from release builds.
            require_dev(self)?;
        }
        if self.active.is_some() {
            return Err("A launcher session is already running".into());
        }
        let adapter = self.adapter(&self.prefs.selected)?;
        self.transaction_gate(adapter)?;
        let settings = self
            .prefs
            .settings
            .get(&adapter.id)
            .ok_or("Runtime settings are unavailable")?;
        let modded = match session {
            SessionKind::Vanilla => None,
            SessionKind::Modded => {
                if !matches!(kind, LaunchKind::Play | LaunchKind::DiagnosticPlay) {
                    return Err("Only Play and Diagnostic Play can start a modded session".into());
                }
                Some(self.authorize_modded(adapter)?)
            }
        };
        let profile = modded
            .as_ref()
            .map_or_else(|| adapter.profile.clone(), |m| m.backup_profile.clone());
        let processes = self.process_rules();
        let context = LaunchContext {
            runtime_root: &adapter.root,
            game_directory: &self.game_directory,
            home: &self.home,
            app: &self.data,
            tools: &self.tools,
            gpu: self.gpu.as_ref(),
            capabilities: &self.capabilities,
            execution: self.execution,
            acceptance: self.acceptance(adapter),
            watchdog: self.prefs.watchdog_enabled.unwrap_or(true),
            processes: &processes,
            native_launch: contract::ManagedInstall::decide(
                contract::LifecyclePolicy::CURRENT,
                adapter.contract_source(),
                adapter,
            )
            .eligible,
            modded: modded.as_ref(),
        };
        let mut active = Active::spawn(adapter, settings, kind, context)?;
        let gameplay = matches!(
            kind,
            LaunchKind::Play
                | LaunchKind::DiagnosticPlay
                | LaunchKind::Record
                | LaunchKind::Capture
        );
        let mut problems = vec![];
        if gameplay && !self.mock {
            let (holds, failed) = host::Holds::start(
                &self.tools,
                self.prefs.keep_awake.unwrap_or(true),
                self.prefs.performance_profile,
            );
            active.summary.performance_profile = holds.performance;
            self.holds = Some(holds);
            problems = failed;
        }
        self.status.active = Some(active.summary.clone());
        self.status.logs.clear();
        self.status.external = None;
        self.status.notice = (!problems.is_empty()).then(|| problems.join(" "));
        if active.summary.pre_session_backup {
            let limit = self.prefs.snapshot_limit() as usize;
            if let Err(error) = storage::prune_automatic(&self.data, &profile, limit) {
                self.status.notice = Some(format!("Could not remove old save snapshots: {error}"));
            }
        }
        self.active = Some(active);
        Ok(())
    }

    fn exclusive(&self) -> Result<OperationLease> {
        if self.active.is_some() {
            return Err("Stop the active session before a runtime operation".into());
        }
        let rules = self.process_rules();
        let locks = session::idle_locks(&self.data, self.mock, &rules)?;
        self.operation.store(true, Ordering::Release);
        Ok(OperationLease {
            flag: self.operation.clone(),
            _locks: locks,
        })
    }

    /// Subscribers to installation changes: mod management, which never
    /// transfers enabled mods or consent and disarms an installation whose
    /// relocated executable is not known to be identical. Every caller holds
    /// the operation lease.
    fn installation_events(&self) -> Vec<Box<dyn mod_contract::InstallationEvents + '_>> {
        #[cfg(test)]
        if let Some(recorder) = &self.event_recorder {
            return vec![Box::new(recorder.clone())];
        }
        vec![Box::new(mods::service::ModEvents {
            service: mods::service::ModService::new(&self.data),
        })]
    }

    /// Asks every subscriber before an installation changes. A refusal stops
    /// the operation before anything is written.
    fn before_installation_change(
        &self,
        id: &contract::InstallationId,
        change: mod_contract::InstallationChange,
    ) -> Result<()> {
        for events in self.installation_events() {
            events.before_change(id, change)?;
        }
        Ok(())
    }

    /// Tells every subscriber about a change that has been saved.
    fn after_installation_change(
        &self,
        old: &contract::InstallationId,
        new: &contract::InstallationId,
        change: mod_contract::InstallationChange,
    ) {
        for events in self.installation_events() {
            events.after_change(old, new, change);
        }
    }

    /// Refuses an operation on `runtime` while an unresolved transaction may
    /// have left its files half moved. Transactions only ever write the
    /// launcher's own data folder, so external installations are never
    /// affected and their vanilla play stays available.
    fn transaction_gate(&self, runtime: &Runtime) -> Result<()> {
        if runtime.origin != Origin::Managed {
            return Ok(());
        }
        let id = runtime.installation_id();
        let unresolved = managed::ManagedStore::new(&self.data).unresolved()?;
        match unresolved.iter().find(|blocked| blocked.affects(&id)) {
            Some(blocked) => Err(blocked.message()),
            None => Ok(()),
        }
    }

    /// The installation the registry currently resolves as active.
    fn active_installation(&self, runtime_id: &str) -> Option<contract::InstallationId> {
        self.registry
            .active()
            .iter()
            .find(|runtime| runtime.id == runtime_id)
            .map(Runtime::installation_id)
    }

    /// Makes `target` the active installation of `runtime_id`, with the
    /// `Activate` events around the registry write. The caller holds the
    /// operation lease.
    fn activate_installation(
        &mut self,
        runtime_id: &str,
        target: &Runtime,
        select: impl FnOnce(&mut Registry) -> Result<()>,
    ) -> Result<()> {
        self.transaction_gate(target)?;
        let new = target.installation_id();
        let old = self.active_installation(runtime_id);
        let changes = old.as_ref() != Some(&new);
        if changes {
            self.before_installation_change(&new, mod_contract::InstallationChange::Activate)?;
        }
        select(&mut self.registry)?;
        self.refresh()?;
        if changes {
            self.after_installation_change(
                old.as_ref().unwrap_or(&new),
                &new,
                mod_contract::InstallationChange::Activate,
            );
        }
        Ok(())
    }

    /// Selects an installation of a runtime.
    fn select_installation(&mut self, runtime_id: &str, root: &Path) -> Result<()> {
        if self.active.is_some() {
            return Err("Stop the session before changing an installation".into());
        }
        let _lease = self.exclusive()?;
        let target = self
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.id == runtime_id && runtime.root == root)
            .cloned()
            .ok_or("That runtime installation is not registered")?;
        self.activate_installation(runtime_id, &target, |registry| {
            registry.select(runtime_id, root)
        })
    }

    /// Switches back to the most recent earlier installation that is still
    /// present and returns its version label.
    fn rollback_installation(&mut self, runtime_id: &str) -> Result<Option<String>> {
        if self.active.is_some() {
            return Err("Stop the running session before rolling back".into());
        }
        let _lease = self.exclusive()?;
        let Some(target) = self.registry.rollback_target(runtime_id).cloned() else {
            return Ok(None);
        };
        self.activate_installation(runtime_id, &target, |registry| {
            registry.select(runtime_id, &target.root)
        })?;
        Ok(Some(target.version))
    }

    /// Re-attaches a detached installation record to the installation now
    /// found in another folder. Returns whether acceptance was kept.
    fn relocate_installation(
        &mut self,
        detached: &contract::InstallationId,
        current: &contract::InstallationId,
    ) -> Result<bool> {
        if self.active.is_some() {
            return Err("Stop the session before moving an installation".into());
        }
        let _lease = self.exclusive()?;
        let relocation = self.registry.relocate(detached, current)?;
        self.refresh()?;
        self.after_installation_change(
            detached,
            detached,
            mod_contract::InstallationChange::Relocate {
                executable_identical: relocation.executable_identical,
            },
        );
        Ok(relocation.acceptance_kept)
    }

    /// Removes the record of a missing installation at the user's request.
    /// Subscribers may refuse. Backups are kept; no file changes.
    fn forget_installation(&mut self, id: &contract::InstallationId) -> Result<()> {
        if self.active.is_some() {
            return Err("Stop the session before forgetting an installation".into());
        }
        let _lease = self.exclusive()?;
        if !self
            .registry
            .detached()
            .iter()
            .any(|item| &item.installation_id == id)
        {
            return Err("Only a missing installation can be forgotten".into());
        }
        self.before_installation_change(id, mod_contract::InstallationChange::Forget)?;
        self.registry.forget_installation(id)?;
        self.refresh()?;
        self.after_installation_change(id, id, mod_contract::InstallationChange::Forget);
        Ok(())
    }

    /// The persisted identity of a managed version: the registry's record for
    /// its folder, or the derived identity before discovery has recorded it.
    fn managed_installation(
        &self,
        runtime_id: &str,
        version: &str,
    ) -> Result<contract::InstallationId> {
        let store = managed::ManagedStore::new(&self.data);
        let root = store.version_dir(runtime_id, version)?;
        self.registry
            .installations()
            .iter()
            .find(|runtime| runtime.id == runtime_id && runtime.root == root)
            .map(Runtime::installation_id)
            .map_or_else(|| store.installation_id(runtime_id, version), Ok)
    }

    /// Removes a launcher-owned managed version. Its records stay, so the
    /// installation is shown as detached afterwards.
    fn remove_managed_version(&mut self, runtime_id: &str, version: &str) -> Result<u64> {
        if self.active.is_some() {
            return Err("Stop the running session before removing a version".into());
        }
        // Removal only deletes launcher-owned managed versions, so it stays
        // available for cleanup, but never concurrently with another operation.
        let _lease = self.exclusive()?;
        let store = managed::ManagedStore::new(&self.data);
        let target = store.version_dir(runtime_id, version)?;
        let id = self.managed_installation(runtime_id, version)?;
        let active = self
            .registry
            .active()
            .iter()
            .any(|runtime| runtime.id == runtime_id && runtime.root == target);
        // The launcher's own checks come first; subscribers are asked only
        // about a removal that would otherwise go ahead.
        store.removable(runtime_id, version, active)?;
        store.ready()?;
        self.before_installation_change(&id, mod_contract::InstallationChange::Remove)?;
        let removed = store.remove_version(runtime_id, version, active)?;
        self.refresh()?;
        self.after_installation_change(&id, &id, mod_contract::InstallationChange::Remove);
        Ok(removed)
    }

    fn approve(
        &mut self,
        family: adapters::Family,
        revision: &str,
        confirmation: &str,
    ) -> Result<()> {
        let _lease = self.exclusive()?;
        let candidate = research::validate_candidate(family, revision, &self.data)?;
        if candidate.sha256 != confirmation {
            return Err("Approval must match the validated executable SHA-256".into());
        }
        let candidates = self.approval_candidates();
        let matched = candidates
            .iter()
            .find(|adapter| {
                adapter.family == family
                    && adapter.accepts_update(revision, &candidate.sha256)
                    && (self.mock
                        || adapter
                            .view(&adapter.root, &self.acceptance(adapter))
                            .launch_issue
                            .is_none())
            })
            .cloned()
            .ok_or("No installed audited adapter matches this executable. Review and register an adapter before activation.")?;
        let prior = self.prefs.clone();
        self.prefs.approved.insert(matched.id.clone());
        self.prefs
            .settings
            .entry(matched.id.clone())
            .or_insert_with(|| matched.defaults());
        if self.prefs.selected != matched.id {
            self.prefs.previous = Some(std::mem::replace(
                &mut self.prefs.selected,
                matched.id.clone(),
            ));
        }
        if let Err(error) = storage::write_json(&self.data.join("preferences.json"), &self.prefs) {
            self.prefs = prior;
            return Err(err(error));
        }
        self.refresh()?;
        Ok(())
    }

    fn select(&mut self, id: String) -> Result<()> {
        self.adapter(&id)?;
        if self.active.is_some() {
            return Err("Stop the session before changing runtime".into());
        }
        if self.prefs.selected == id {
            return Ok(());
        }
        let previous = self.prefs.previous.clone();
        let old = std::mem::replace(&mut self.prefs.selected, id);
        self.prefs.previous = Some(old.clone());
        if let Err(error) = storage::write_json(&self.data.join("preferences.json"), &self.prefs) {
            self.prefs.selected = old;
            self.prefs.previous = previous;
            return Err(err(error));
        }
        Ok(())
    }

    /// Validates and persists graphics settings for a runtime.
    fn save_settings(&mut self, id: &str, settings: Settings) -> Result<()> {
        let runtime = self.adapter(id)?.clone();
        runtime.validate(&settings)?;
        if !self.mock {
            self.registry.set_settings(&runtime, settings.clone())?;
        }
        let previous = self.prefs.settings.insert(id.to_owned(), settings);
        if let Err(error) = storage::write_json(&self.data.join("preferences.json"), &self.prefs) {
            match previous {
                Some(previous) => {
                    self.prefs.settings.insert(id.to_owned(), previous);
                }
                None => {
                    self.prefs.settings.remove(id);
                }
            }
            return Err(err(error));
        }
        Ok(())
    }
}

/// Removes per-session trace and log files whose session left the history.
fn prune_session_traces(data: &Path, history: &[Summary]) {
    let traces: BTreeSet<_> = history
        .iter()
        .filter(|session| session.has_trace)
        .map(|session| session.id.as_str())
        .collect();
    let logs: BTreeSet<_> = history
        .iter()
        .filter(|session| session.has_log)
        .map(|session| session.id.as_str())
        .collect();
    if let Ok(entries) = fs::read_dir(data) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let stale = [("trace-", ".json", &traces), ("log-", ".txt", &logs)]
                .into_iter()
                .any(|(prefix, suffix, keep)| {
                    name.strip_prefix(prefix)
                        .and_then(|name| name.strip_suffix(suffix))
                        .is_some_and(|id| storage::id(id) && !keep.contains(id))
                });
            if stale && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Which finished sessions deserve a desktop notification. A Stop the player chose and a
/// game the player quit normally need none.
fn session_notification(summary: &Summary) -> Option<(String, String)> {
    match (summary.outcome.as_str(), summary.kind) {
        ("Failed", _) => Some((
            format!("{} session ended unexpectedly", summary.runtime),
            summary.explanation.clone().unwrap_or_else(|| {
                format!(
                    "Exit code {}",
                    summary
                        .exit_code
                        .map_or_else(|| "unknown".into(), |code| code.to_string())
                )
            }),
        )),
        ("Completed", LaunchKind::PrepareShaders) => Some((
            "Shaders prepared".into(),
            format!("{} is ready to play.", summary.runtime),
        )),
        ("Completed", LaunchKind::Benchmark) => Some((
            "Benchmark finished".into(),
            summary.metrics.real_fps.map_or_else(
                || summary.runtime.clone(),
                |fps| format!("{} · {fps:.1} FPS", summary.runtime),
            ),
        )),
        _ => None,
    }
}

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;

#[tauri::command]
fn session_log(app: State<'_, App>, id: String) -> Result<Vec<String>> {
    let state = engine(&app)?;
    let summary = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    if !summary.has_log {
        return Err("No log was saved for this session".into());
    }
    let file = storage::regular_file(&state.data.join(format!("log-{id}.txt"))).map_err(err)?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, MAX_LOG_BYTES), &mut text)
        .map_err(err)?;
    Ok(text.lines().map(str::to_owned).collect())
}

#[tauri::command]
fn session_trace(app: State<'_, App>, id: String) -> Result<Option<telemetry::Trace>> {
    let state = engine(&app)?;
    let summary = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    if !summary.has_trace {
        return Ok(None);
    }
    storage::json(&state.data.join(format!("trace-{id}.json")))
        .map(Some)
        .map_err(err)
}

#[tauri::command]
async fn cnf_telemetry_sources(app: State<'_, App>) -> Result<Vec<sidecar::Source>> {
    let specs = {
        let state = engine(&app)?;
        sidecar::specs(&state.adapters, &state.runtime_roots)
    };
    tauri::async_runtime::spawn_blocking(move || sidecar::sources(&specs))
        .await
        .map_err(err)
}

#[tauri::command]
async fn cnf_telemetry_snapshot(app: State<'_, App>, id: String) -> Result<sidecar::Snapshot> {
    let specs = {
        let state = engine(&app)?;
        sidecar::specs(&state.adapters, &state.runtime_roots)
    };
    tauri::async_runtime::spawn_blocking(move || sidecar::read(&specs, &id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn import_cnf_telemetry(app: State<'_, App>, id: String) -> Result<Vec<Summary>> {
    let state = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let specs = {
            let state = engine(&state)?;
            sidecar::specs(&state.adapters, &state.runtime_roots)
        };
        let source = id;
        let snapshot = sidecar::read(&specs, &source).map_err(err)?;
        if !snapshot.complete || snapshot.trace.samples.is_empty() {
            return Err("The sidecar session needs a completed JSON report and CSV samples".into());
        }
        let mut state = engine(&state)?;
        let id = format!("sidecar-{source}");
        if state.status.history.iter().any(|entry| entry.id == id) {
            return Ok(state.status.history.clone());
        }
        let (runtime_id, label) =
            sidecar::runtime(&specs, &source).ok_or("Unknown CNF telemetry source")?;
        let summary = Summary {
            id,
            runtime: label,
            runtime_id,
            revision: "Standalone sidecar · executable unverified".into(),
            graphics_mode: snapshot.mode,
            kind: if snapshot.metrics.frame_stats.samples > 0 {
                LaunchKind::DiagnosticPlay
            } else {
                LaunchKind::Play
            },
            started: snapshot.started,
            seconds: snapshot.seconds,
            outcome: "Imported".into(),
            exit_code: None,
            explanation: None,
            metrics: snapshot.metrics,
            synthetic: state.mock,
            progress: None,
            pre_session_backup: false,
            has_trace: false,
            has_log: false,
            performance_profile: false,
            extra: Default::default(),
        };
        state.remember_session(summary, snapshot.trace)?;
        Ok(state.status.history.clone())
    })
    .await
    .map_err(err)?
}

fn record_mock_benchmark(result: &Path, session: &Summary) -> Result<()> {
    storage::private_dir(result).map_err(err)?;
    storage::write_json(&result.join("result.json"), &serde_json::json!({
        "valid": true, "variant": "Synthetic measured", "workload": "synthetic",
        "request": { "backend": "offscreen", "pacing": "title", "profile": "mock",
            "exe_sha256": "synthetic-build", "cache_set": "mock", "measure_s": session.seconds },
        "measurement": { "reported_fps": session.metrics.real_fps, "fps_source": "synthetic",
            "frame_times": { "one_percent_low_fps": session.metrics.frame_stats.low_one,
                "point_one_percent_low_fps": session.metrics.frame_stats.low_tenth },
            "hitches": { "ge50_ms": session.metrics.frame_stats.hitches } }
    })).map_err(err)
}

fn write_mock_benchmarks(fixture: &Path) -> Result<()> {
    for (name, variant, fps) in [
        ("20261206-120000-mock-quality", "Synthetic quality", 61.8),
        ("20261206-120100-mock-balanced", "Synthetic balanced", 69.6),
    ] {
        let run = fixture.join("victory-bench/runs").join(name);
        if run.exists() {
            continue;
        }
        storage::private_dir(&run).map_err(err)?;
        storage::write_json(
            &run.join("result.json"),
            &serde_json::json!({
                "valid": true, "variant": variant, "workload": "synthetic",
                "request": { "backend": "offscreen", "pacing": "title", "profile": "mock",
                    "exe_sha256": "synthetic-build", "cache_set": "mock", "measure_s": 12 },
                "measurement": { "reported_fps": fps, "fps_source": "synthetic",
                    "frame_times": { "one_percent_low_fps": fps * 0.84 } }
            }),
        )
        .map_err(err)?;
    }
    let cnf = fixture.join("cnf-eval/bench/runs/20261206-120200-mock-cnf");
    if !cnf.exists() {
        storage::private_dir(&cnf).map_err(err)?;
        storage::write_json(&cnf.join("summary.json"), &serde_json::json!({
            "preset": "Synthetic CNF", "segment_done": true, "errors": 0,
            "metrics": { "real_fps": 50.8, "low1_real_fps": 37.2, "ge50_ms": 4, "duration_s": 12 }
        })).map_err(err)?;
    }
    Ok(())
}

struct OperationLease {
    flag: Arc<AtomicBool>,
    _locks: session::RuntimeLease,
}

impl Drop for OperationLease {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::Release);
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Developer tooling stays available for the synthetic runtime and for an
/// explicit local opt-in. A packaged build never exposes research paths or the
/// source download/build pipeline by default.
fn development_mode(mock: bool) -> bool {
    mock || std::env::var_os("VI_LAUNCHER_DEV").is_some_and(|value| {
        value
            .to_str()
            .is_some_and(|value| value == "1" || value == "true")
    })
}

fn require_dev(state: &Engine) -> Result<()> {
    if state.dev {
        Ok(())
    } else {
        Err(
            "This is part of the development runtime workflow and is disabled in release builds. \
             Set VI_LAUNCHER_DEV=1 before starting VI Launcher to enable it."
                .into(),
        )
    }
}

/// Actionable startup text for data loading or migration failures. It is shown
/// in a native dialog and written to stderr. Runtime installations, game files
/// and save profiles are outside this path and are never modified.
fn startup_failure_message(error: &str, data: &Path) -> String {
    // host.json problems are not data migration problems; their own text
    // already names the file and the recovery.
    if error.contains(crate::paths::HOST_CONFIG) && !error.to_ascii_lowercase().contains("migrat") {
        return format!(
            "VI Launcher could not read its host settings.\n\n{error}\n\n\
             After fixing or moving the file, start VI Launcher again.\n\n\
             Runtime installations, game files and saves were not modified."
        );
    }
    let migration = [
        "migration",
        "schema",
        "data-version",
        "journal",
        "was not changed",
        "supports up to",
        "newer",
    ]
    .iter()
    .any(|needle| error.to_ascii_lowercase().contains(needle));
    if !migration {
        return format!(
            "VI Launcher could not start.\n\n{error}\n\n\
             Close any other running VI Launcher instance and try again. If the problem persists, \
             start VI Launcher from a terminal to see the full message.\n\n\
             Runtime installations, game files and saves were not modified."
        );
    }
    format!(
        "VI Launcher stopped while preparing its saved data.\n\n\
         {error}\n\n\
         Recovery:\n\
         - Do not delete {migrations} or its pending.json journal.\n\
         - The original bytes of migrated documents are in the latest from-*-to-* backup.\n\
         - Repair the named file, or restore it from that backup, then start VI Launcher again.\n\
         - If the error says the data was written by a newer VI Launcher, update VI Launcher. \
         Older releases do not read newer data; downgrading requires restoring the pre-migration backup.\n\n\
         Runtime installations, game files and saves were not modified.",
        migrations = data.join("migrations").display()
    )
}

struct ImportSnapshot {
    host_path: PathBuf,
    registry_path: PathBuf,
    /// `None`: not a regular file, never touched. `Some(None)`: did not exist.
    host: Option<Option<Vec<u8>>>,
    registry: Option<Option<Vec<u8>>>,
    /// Records discovery may add during an import; restored with the registry
    /// so a failed import leaves no detached record behind.
    installations_path: PathBuf,
    installations: Option<Option<Vec<u8>>>,
    roots: Vec<PathBuf>,
    game: PathBuf,
    execution: ExecutionMode,
}

#[cfg(test)]
thread_local! {
    /// Lets tests interrupt an import after the active pointer was saved.
    static IMPORT_FAULT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Simulates an abrupt process death between individual import writes:
    /// 1 after `host.json`, 2 after the descriptor, 3 after `registry.json`.
    static IMPORT_CRASH: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

pub(crate) fn engine<'a>(app: &'a App) -> Result<MutexGuard<'a, Engine>> {
    app.lock().map_err(|_| "Launcher state unavailable".into())
}

#[tauri::command]
fn setup_data(app: State<'_, App>) -> Result<serde_json::Value> {
    engine(&app)?.setup_json()
}

impl Engine {
    /// The setup payload the frontend renders.
    fn setup_json(&self) -> Result<serde_json::Value> {
        let state = self;
        serde_json::to_value(Setup {
            version: adapters::CONTRACT_VERSION,
            mock: state.mock,
            dev_tools: state.dev,
            prefs: &state.prefs,
            runtimes: state
                .adapters
                .iter()
                .map(|a| registry::RuntimeSummary {
                    view: a.view(&a.root, &state.acceptance(a)),
                    trust: a.trust,
                    origin: a.origin,
                    distribution: a.distribution,
                    version: &a.version,
                    root: a.root.display().to_string(),
                    contract: contract::RuntimeContract::of(a, contract::LifecyclePolicy::CURRENT),
                })
                .collect(),
            installations: state.registry.installation_views(&state.adapters),
            detached: state.registry.detached(),
            missing_active: state.registry.missing_active(),
            discovered: if state.dev {
                let mut seen = std::collections::BTreeSet::new();
                state
                    .runtime_roots
                    .iter()
                    .flat_map(|root| adapters::dev_discover_forks(root))
                    .filter(|item| seen.insert(item.path.clone()))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            },
            health: state.capabilities.items().to_vec(),
            gpu_name: state.gpu.as_ref().map(|gpu| gpu.name.clone()),
            recommendation: {
                let selected = state
                    .adapters
                    .iter()
                    .find(|runtime| runtime.id == state.prefs.selected);
                match selected {
                    Some(runtime) => recommend::recommend(&runtime.adapter, state.gpu.as_ref()),
                    None => recommend::Recommendation {
                        mode_id: String::new(),
                        preset: String::new(),
                        hardware_aware: false,
                        reason: "No runtime is selected.".into(),
                    },
                }
            },
            runtime_root: state
                .runtime_roots
                .first()
                .map(|root| root.display().to_string())
                .unwrap_or_default(),
            runtime_roots: state
                .runtime_roots
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
            game_directory: state.game_directory.display().to_string(),
            execution: state.execution,
            needs_setup: !state.prefs.onboarded,
            legacy_data: importer::detect_legacy_data(&state.home, &state.data)
                .map(|path| path.display().to_string()),
            snapshot_limit: state.prefs.snapshot_limit(),
            snapshot_limits: SNAPSHOT_LIMITS,
            keep_awake: state.prefs.keep_awake.unwrap_or(true),
            keep_awake_available: host::keep_awake_available(&state.tools),
            performance_profile: state.prefs.performance_profile,
            performance_available: host::performance_available(&state.tools),
            watchdog_enabled: state.prefs.watchdog_enabled.unwrap_or(true),
            unsupported_host: platform::unsupported_reason(),
        })
        .map_err(err)
    }
}

#[tauri::command]
fn complete_setup(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    state.prefs.onboarded = true;
    storage::write_json(&state.data.join("preferences.json"), &state.prefs)
        .map_err(|error| format!("Cannot save setup choice: {error}"))?;
    Ok(())
}

#[tauri::command]
fn save_host_settings(
    app: State<'_, App>,
    runtime_roots: Vec<String>,
    game_directory: Option<String>,
    execution: ExecutionMode,
) -> Result<serde_json::Value> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before changing host settings".into());
    }
    let roots: Vec<PathBuf> = runtime_roots.into_iter().map(PathBuf::from).collect();
    let game = game_directory
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from);
    let config = HostConfig::save(
        &state.config.join(crate::paths::HOST_CONFIG),
        roots,
        game,
        execution,
    )?;
    state.execution = config.execution;
    state.runtime_roots = config.runtime_roots(&state.home);
    state.game_directory = config.game_directory(&state.home);
    state.tools = Tools::new(config.tools.clone());
    state.refresh()?;
    Ok(serde_json::json!({
        "runtimeRoots": state.runtime_roots.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
        "gameDirectory": state.game_directory.display().to_string(),
        "execution": state.execution,
    }))
}

#[tauri::command]
fn validate_directory(
    app: State<'_, App>,
    path: String,
    kind: String,
) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    let path = PathBuf::from(&path);
    let check = folders::inspect(&path);
    if !check.valid {
        return Ok(serde_json::json!({
            "valid": false,
            "reason": check.reason,
            "canCreate": check.can_create,
        }));
    }
    let writable = check.writable;
    let mut detail = serde_json::Map::new();
    if kind == "game" {
        // Expected game files come from the installed runtime descriptors, so
        // no single game's folder name is assumed here.
        let required: Vec<&String> = state
            .adapters
            .iter()
            .flat_map(|adapter| adapter.required_files.iter())
            .collect();
        let has_expected = required
            .iter()
            .any(|file| path.join(file.as_str()).is_file());
        detail.insert(
            "hasExpectedLayout".into(),
            serde_json::Value::Bool(has_expected),
        );
        if !required.is_empty() && !has_expected {
            detail.insert(
                "note".into(),
                serde_json::Value::String(format!(
                    "This folder does not contain any game file the installed runtimes declare (for example {}). Choose the folder that contains the game build, or check the runtime's own layout instructions.",
                    required[0]
                )),
            );
        }
    } else if kind == "runtime" {
        let mut layouts = adapters::roster(false);
        layouts.extend(
            registry::user_descriptors(&state.config)
                .into_iter()
                .map(|descriptor| descriptor.adapter),
        );
        if let Some(found) = layout::detect(&path, &layouts, Some(&state.home)) {
            detail.insert("hasExpectedLayout".into(), serde_json::Value::Bool(true));
            detail.insert(
                "note".into(),
                serde_json::Value::String(format!(
                    "Recognized the {} layout. Import the folder to register {}. Nothing is executed by the check.",
                    found.adapter_name,
                    found.root.display()
                )),
            );
        }
    }
    Ok(serde_json::json!({ "valid": true, "writable": writable, "detail": detail }))
}

/// Serialises load-modify-save of the update notification document. It is never
/// held while waiting for the network.
static UPDATE_DOCUMENT: Mutex<()> = Mutex::new(());

fn update_guard() -> std::sync::MutexGuard<'static, ()> {
    UPDATE_DOCUMENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn installed_version() -> Result<launcher_update::Version> {
    launcher_update::Version::parse(launcher_update::INSTALLED)
        .ok_or_else(|| "This build has an invalid version number".to_owned())
}

fn update_snapshot(app: &App) -> Result<(PathBuf, Tools, bool, bool)> {
    let state = engine(app)?;
    Ok((
        state.data.clone(),
        state.tools.clone(),
        state.mock,
        state.active.is_some(),
    ))
}

fn current_update_view(data: &Path) -> Result<launcher_update::View> {
    let installed = installed_version()?;
    let state = launcher_update::State::load(data);
    Ok(launcher_update::view(
        &state,
        &installed,
        launcher_update::INSTALLED,
        storage::now(),
    ))
}

/// Current update notification state. Never touches the network.
#[tauri::command]
fn launcher_update_view(app: State<'_, App>) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    current_update_view(&data)
}

/// Reads the official release list. `automatic` checks only run when the user
/// opted in, at most once a day, never during a session and never after a
/// recent failure; manual checks always run. A failed check is reported inside
/// the returned view, together with the last good result.
#[tauri::command]
async fn launcher_update_check(
    app: State<'_, App>,
    automatic: bool,
) -> Result<launcher_update::View> {
    let (data, tools, mock, active) = update_snapshot(app.inner())?;
    if mock {
        if automatic {
            let _guard = update_guard();
            return current_update_view(&data);
        }
        return Err("Update checks are disabled in synthetic mode.".into());
    }
    let installed = installed_version()?;
    if automatic {
        let _guard = update_guard();
        let state = launcher_update::State::load(&data);
        if active || !state.auto_due(storage::now()) {
            return current_update_view(&data);
        }
    }
    let outcome = tauri::async_runtime::spawn_blocking(move || launcher_update::fetch(&tools))
        .await
        .map_err(err)?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    let _ = launcher_update::apply_check(&mut state, &installed, storage::now(), outcome);
    state.save(&data)?;
    current_update_view(&data)
}

/// Turns the daily automatic check on or off and selects the channel.
#[tauri::command]
fn launcher_update_settings(
    app: State<'_, App>,
    auto_check: bool,
    channel: Option<launcher_update::Channel>,
) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.set_preferences(auto_check, channel);
    state.save(&data)?;
    current_update_view(&data)
}

/// Hides the notification for one version. Newer versions are announced again.
#[tauri::command]
fn launcher_update_dismiss(
    app: State<'_, App>,
    version: String,
    remind_later: bool,
) -> Result<launcher_update::View> {
    let (data, ..) = update_snapshot(app.inner())?;
    if launcher_update::Version::parse(&version).is_none() {
        return Err("Unknown release version".into());
    }
    let _guard = update_guard();
    let mut state = launcher_update::State::load(&data);
    state.dismiss(&version, remind_later, storage::now());
    state.save(&data)?;
    current_update_view(&data)
}

/// Opens an official release page or asset link in the default browser. Only
/// links built by the update module are accepted; the browser, not the
/// launcher, downloads anything.
#[tauri::command]
fn open_release_link(app: State<'_, App>, url: String) -> Result<()> {
    if !launcher_update::is_official_link(&url) {
        return Err("Only official VI Launcher release links can be opened.".into());
    }
    let (_, tools, ..) = update_snapshot(app.inner())?;
    let opener = tools.find("xdg-open").ok_or(
        "No browser opener (xdg-open) was found. Use Copy link and paste it into your browser.",
    )?;
    std::process::Command::new(opener)
        .arg(&url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open the browser: {error}. Use Copy link instead."))
}

/// Creates a missing folder the user chose in the first-run or settings pages.
#[tauri::command]
fn create_directory(path: String) -> Result<String> {
    folders::create(Path::new(&path)).map(|created| created.display().to_string())
}

#[tauri::command]
async fn import_legacy_gui(app: State<'_, App>, source: String) -> Result<importer::Report> {
    let (data, config, home, roots) = {
        let state = engine(app.inner())?;
        (
            state.data.clone(),
            state.config.clone(),
            state.home.clone(),
            state.runtime_roots.clone(),
        )
    };
    let source_config = crate::platform::config_home(&home).join(crate::platform::APP_DIR);
    let report = tauri::async_runtime::spawn_blocking(move || {
        importer::import(Path::new(&source), &data, &source_config, &config, &roots)
    })
    .await
    .map_err(err)??;
    let mut state = engine(app.inner())?;
    state.refresh()?;
    Ok(report)
}

/// Safe host context for a diagnostic report. It matches the fields the issue
/// templates ask for without paths, usernames, logs or save contents.
fn diagnostic_context(state: &Engine) -> serde_json::Value {
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let os_field = |key: &str| {
        os_release.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name == key).then(|| value.trim().trim_matches('"').to_owned())
        })
    };
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let available = |id: &str| {
        state
            .capabilities
            .get(id)
            .is_some_and(|item| item.available)
    };
    let session = if available(capabilities::WAYLAND) {
        "wayland"
    } else if available(capabilities::X11) {
        "x11"
    } else {
        "unknown"
    };
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(80).collect::<String>());
    let capabilities: Vec<_> = state
        .capabilities
        .items()
        .iter()
        .map(|item| {
            serde_json::json!({
                "id": item.id,
                "available": item.available,
            })
        })
        .collect();
    let runtime = state.adapter(&state.prefs.selected).ok().map(|runtime| {
        serde_json::json!({
            "id": runtime.id,
            "name": runtime.name,
            "revision": runtime.revision,
            "version": runtime.version,
            "trust": runtime.trust,
            "origin": runtime.origin,
            "distribution": runtime.distribution,
        })
    });
    serde_json::json!({
        "launcher": {
            "version": launcher_update::INSTALLED,
            "dataVersion": data_migration::DATA_VERSION,
            "execution": state.execution,
            // An internal acceptance candidate is never verified; name it so a
            // report from such a session cannot be mistaken for production.
            "modCandidate": mod_contract::ModPolicy::current().candidate,
        },
        "host": {
            "os": os_field("PRETTY_NAME").or_else(|| os_field("NAME")),
            "osId": os_field("ID"),
            "kernel": kernel,
            "arch": std::env::consts::ARCH,
            "session": session,
            "desktop": desktop,
            "gpu": state.gpu.as_ref().map(|gpu| serde_json::json!({
                "name": gpu.name,
                "vendor": format!("{:?}", gpu.vendor),
                "driver": gpu.driver,
            })),
        },
        "capabilities": capabilities,
        "runtime": runtime,
    })
}

#[tauri::command]
fn diagnostic_preview(app: State<'_, App>, id: String) -> Result<serde_json::Value> {
    let state = engine(&app)?;
    let session = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    let mut report = serde_json::json!({
        "version": 2,
        "context": diagnostic_context(&state),
        "session": session,
    });
    redact_report(&mut report, &state.home, &state.runtime_roots);
    Ok(report)
}

/// Recursively redacts a diagnostic report.
///
/// Replaces the home path, every configured runtime root, the username,
/// hostname and UID, and removes values behind sensitive key names. Literal
/// replacements are applied longest-first so a shorter secret cannot leave a
/// longer path partially exposed.
fn redact_report(value: &mut serde_json::Value, home: &Path, roots: &[PathBuf]) {
    let mut literals: Vec<(String, String)> = Vec::new();
    let uid = unsafe { libc::getuid() }.to_string();
    let mut add = |secret: String, replacement: &str| {
        let secret = secret.trim().to_owned();
        if secret.len() >= 2 && !literals.iter().any(|(existing, _)| existing == &secret) {
            literals.push((secret, replacement.to_owned()));
        }
    };

    add(home.display().to_string(), "~");
    for root in roots {
        add(root.display().to_string(), "<runtime-root>");
    }
    if let Some(name) = home.file_name().and_then(|n| n.to_str()) {
        add(name.to_owned(), "<user>");
    }
    if let Ok(user) = std::env::var("USER") {
        add(user, "<user>");
    }
    if let Ok(host) = std::env::var("HOSTNAME") {
        add(host, "<host>");
    } else if let Ok(host) = fs::read_to_string("/etc/hostname") {
        add(host.trim().to_owned(), "<host>");
    }
    // Longest secrets first so /home/user/Games is replaced before "user".
    literals.sort_by_key(|(secret, _)| std::cmp::Reverse(secret.len()));

    redact_value(value, &literals, &uid);
}

/// Replaces a standalone token. A numeric UID must not be rewritten inside a
/// digest, revision or version such as `3f1000ab`.
fn replace_token(text: &mut String, token: &str, replacement: &str) {
    if token.is_empty() {
        return;
    }
    let current = std::mem::take(text);
    let mut rest = current.as_str();
    let mut out = String::with_capacity(current.len());
    while let Some(index) = rest.find(token) {
        let before = rest[..index].chars().next_back();
        let after = rest[index + token.len()..].chars().next();
        out.push_str(&rest[..index]);
        if before.is_none_or(|c| !c.is_ascii_alphanumeric())
            && after.is_none_or(|c| !c.is_ascii_alphanumeric())
        {
            out.push_str(replacement);
        } else {
            out.push_str(token);
        }
        rest = &rest[index + token.len()..];
    }
    out.push_str(rest);
    *text = out;
}

/// Pure recursive redaction over already-resolved literal secrets.
fn redact_value(value: &mut serde_json::Value, literals: &[(String, String)], uid: &str) {
    const SENSITIVE_KEYS: &[&str] = &[
        "env",
        "environment",
        "token",
        "password",
        "passwd",
        "secret",
        "cookie",
        "authorization",
        "api_key",
        "apikey",
        "credential",
        "credentials",
    ];

    match value {
        serde_json::Value::String(text) => {
            for (secret, replacement) in literals {
                if text.contains(secret.as_str()) {
                    *text = text.replace(secret, replacement);
                }
            }
            replace_token(text, uid, "<uid>");
        }
        serde_json::Value::Array(items) => items
            .iter_mut()
            .for_each(|item| redact_value(item, literals, uid)),
        serde_json::Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                let lower = key.to_ascii_lowercase();
                let sensitive = SENSITIVE_KEYS
                    .iter()
                    .any(|name| lower == *name || lower.ends_with(name) || lower.contains(name));
                if sensitive && !item.is_null() {
                    *item = serde_json::json!("[redacted]");
                } else {
                    redact_value(item, literals, uid);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod redaction_tests {
    use super::{redact_report, redact_value, replace_token};
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn redacts_paths_user_host_uid_and_sensitive_keys() {
        let mut report = json!({
            "runtime": "CNF",
            "path": "/home/alice/Games/cnf-eval/runtime/launch.sh",
            "home": "/home/alice/.local/share/vi-launcher",
            "note": "user alice on host workstation uid 1000",
            "env": { "PATH": "/usr/bin", "TOKEN": "abc123" },
            "nested": { "password": "hunter2", "ok": "/home/alice/Games/x", "proxyToken": "secret" }
        });
        let literals = vec![
            ("/home/alice/Games".to_owned(), "<runtime-root>".to_owned()),
            ("/home/alice".to_owned(), "~".to_owned()),
            ("alice".to_owned(), "<user>".to_owned()),
            ("workstation".to_owned(), "<host>".to_owned()),
        ];
        redact_value(&mut report, &literals, "1000");
        let text = report.to_string();
        assert!(!text.contains("/home/alice"), "home path leaked: {text}");
        assert!(!text.contains("alice"), "username leaked: {text}");
        assert!(!text.contains("workstation"), "hostname leaked: {text}");
        assert!(!text.contains("1000"), "uid leaked: {text}");
        assert!(!text.contains("hunter2") && !text.contains("abc123"));
        assert!(!text.contains("secret"), "compound key leaked: {text}");
        assert!(text.contains("<runtime-root>"));
        assert!(text.contains("[redacted]"));
    }

    #[test]
    fn a_uid_shaped_substring_inside_a_revision_is_preserved() {
        let mut text = "revision 3f1000ab uid 1000".to_owned();
        replace_token(&mut text, "1000", "<uid>");
        assert_eq!(text, "revision 3f1000ab uid <uid>");
    }

    #[test]
    fn the_real_redactor_removes_the_home_path_and_runtime_roots() {
        let mut report = json!({
            "version": 2,
            "session": {
                "runtime": "fixture",
                "revision": "3f1000ab",
                "explanation": "Failed while reading /home/player/Games/fixture/saves"
            },
            "context": { "host": { "kernel": "6.12.0" } }
        });
        redact_report(
            &mut report,
            Path::new("/home/player"),
            &[Path::new("/home/player/Games").to_path_buf()],
        );
        let text = report.to_string();
        assert!(!text.contains("/home/player"), "{text}");
        assert!(text.contains("3f1000ab"), "revision mangled: {text}");
        assert!(text.contains("<runtime-root>"), "{text}");
    }
}

#[tauri::command]
fn rescan_runtimes(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before rescanning runtimes".into());
    }
    state.refresh()
}

#[tauri::command]
fn session_status(app: State<'_, App>, include_logs: Option<bool>) -> Result<serde_json::Value> {
    let state = app.try_lock().map_err(|_| "Launcher work in progress")?;
    let status = &state.status;
    Ok(serde_json::json!({
        "gamePid": status.game_pid, "active": status.active, "history": status.history,
        "logs": if include_logs.unwrap_or(false) { status.logs.as_slice() } else { &[] },
        "external": status.external, "notice": status.notice,
    }))
}

#[tauri::command]
fn select_runtime(app: State<'_, App>, id: String) -> Result<()> {
    engine(&app)?.select(id)
}

#[tauri::command]
fn rollback_runtime(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    let _lease = state.exclusive()?;
    let previous = state
        .prefs
        .previous
        .clone()
        .ok_or("There is no previous runtime selection")?;
    let adapter = state.adapter(&previous)?;
    if let Some(error) = adapter
        .view(&adapter.root, &state.acceptance(adapter))
        .launch_issue
    {
        return Err(error);
    }
    state.select(previous)
}

#[tauri::command]
fn save_settings(app: State<'_, App>, id: String, settings: Settings) -> Result<()> {
    engine(&app)?.save_settings(&id, settings)
}

#[tauri::command]
async fn launch(app: State<'_, App>, kind: LaunchKind, session: Option<SessionKind>) -> Result<()> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine(&app)?.launch_session(kind, session.unwrap_or_default())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn stop(app: State<'_, App>) -> Result<()> {
    let mut state = engine(&app)?;
    state
        .active
        .as_mut()
        .ok_or("There is no session to stop")?
        .stop()
}

#[tauri::command]
fn gpu_capture(app: State<'_, App>) -> Result<()> {
    let state = engine(&app)?;
    let adapter = state.adapter(&state.prefs.selected)?;
    state
        .active
        .as_ref()
        .ok_or("There is no capture session")?
        .trigger_capture(&adapter.root)
}

/// A backup with the installation it belongs to, when that is known.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupView {
    #[serde(flatten)]
    backup: storage::Backup,
    installation_id: Option<String>,
}

#[tauri::command]
fn saves(app: State<'_, App>) -> Result<(Vec<Profile>, Vec<BackupView>)> {
    let state = engine(&app)?;
    let mut seen = BTreeSet::new();
    let profiles = state
        .adapters
        .iter()
        .filter(|a| seen.insert(a.profile.as_str()))
        .map(|a| {
            let path = state.profile(&a.profile).ok();
            Profile {
                id: a.profile.clone(),
                runtime: state
                    .adapters
                    .iter()
                    .filter(|build| build.profile == a.profile)
                    .map(|build| build.name.clone())
                    .collect(),
                isolated: a.profile == "victory-hwrt" || a.opt_in || state.mock,
                available: path.is_some(),
                newest_save: path
                    .as_deref()
                    .and_then(|path| migration::newest_save(path, &a.save_layout)),
                inventory: path.and_then(|path| storage::inventory(&path).ok()),
            }
        })
        .collect();
    Ok((profiles, state.backup_views()))
}

fn save_operation<T: Send + 'static>(
    app: &App,
    profile: String,
    operation: impl FnOnce(&Path, &Path, &str) -> Result<T> + Send + 'static,
) -> Result<impl FnOnce() -> Result<T> + Send + 'static> {
    let state = engine(app)?;
    if state.active.is_some() {
        return Err("Stop the active session before changing saves".into());
    }
    let locks = state.exclusive()?;
    let source = state.profile(&profile)?;
    let data = state.data.clone();
    Ok(move || {
        let _locks = locks;
        operation(&data, &source, &profile)
    })
}

#[tauri::command]
async fn create_backup(app: State<'_, App>, profile: String) -> Result<storage::Backup> {
    let run = save_operation(app.inner(), profile, |app, source, profile| {
        storage::backup(app, source, profile, "Manual backup").map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

/// Resolves a migration's two profiles. Only an isolated candidate may receive saves, so the
/// stable profile can never be a migration target.
fn migration_profiles(
    state: &Engine,
    source: &str,
    target: &str,
) -> Result<(PathBuf, PathBuf, adapters::SaveLayout)> {
    let receiver = state
        .adapters
        .iter()
        .find(|adapter| adapter.profile == target && adapter.opt_in)
        .ok_or("Saves can only be added to a different, isolated candidate profile")?;
    if source == target {
        return Err("Saves can only be added to a different, isolated candidate profile".into());
    }
    Ok((
        state.profile(source)?,
        state.profile(target)?,
        receiver.save_layout.clone(),
    ))
}

#[tauri::command]
async fn plan_save_migration(
    app: State<'_, App>,
    source: String,
    target: String,
) -> Result<migration::Plan> {
    let (from, to, layout) = migration_profiles(&*engine(app.inner())?, &source, &target)?;
    tauri::async_runtime::spawn_blocking(move || migration::plan(&from, &to, &layout).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn migrate_saves(
    app: State<'_, App>,
    source: String,
    target: String,
    confirmation: String,
) -> Result<migration::Outcome> {
    if confirmation != target {
        return Err("Confirm the target profile before migrating".into());
    }
    let (data, from, to, layout, locks) = {
        let state = engine(app.inner())?;
        let (from, to, layout) = migration_profiles(&state, &source, &target)?;
        (state.data.clone(), from, to, layout, state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _locks = locks;
        migration::migrate(&data, &from, &to, &target, &layout).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
async fn inspect_backup(app: State<'_, App>, id: String) -> Result<Vec<storage::BackupFile>> {
    let data = engine(app.inner())?.data.clone();
    tauri::async_runtime::spawn_blocking(move || storage::inspect_backup(&data, &id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
async fn restore_backup(
    app: State<'_, App>,
    profile: String,
    id: String,
    confirmation: String,
) -> Result<storage::Backup> {
    if confirmation != id {
        return Err("Confirm the exact backup before restoring".into());
    }
    let moves = engine(app.inner())?.restore_moves(&profile, &id)?;
    let run = save_operation(app.inner(), profile, move |app, target, profile| {
        storage::restore_relocated(app, target, profile, &id, &moves).map_err(err)
    })?;
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preflight {
    runtime: String,
    checks: Vec<preflight::Check>,
    cache: Option<preflight::CacheDetails>,
}

const CACHE_DETAILS_TTL: Duration = Duration::from_secs(300);

#[tauri::command]
async fn preflight(app: State<'_, App>) -> Result<Preflight> {
    let (adapter, game_directory, mock, memo, gpu) = {
        let state = engine(app.inner())?;
        let adapter = state.adapter(&state.prefs.selected)?.clone();
        let memo = state
            .cache_details
            .get(&adapter.id)
            .filter(|(at, _)| at.elapsed() < CACHE_DETAILS_TTL)
            .map(|(_, details)| details.clone());
        (
            adapter,
            state.game_directory.clone(),
            state.mock,
            memo,
            state.gpu.clone(),
        )
    };
    let id = adapter.id.clone();
    let (checks, cache, fresh) = tauri::async_runtime::spawn_blocking(move || {
        let fresh = memo.is_none();
        let cache = memo.unwrap_or_else(|| {
            (!mock)
                .then(|| preflight::cache_details(&adapter.root.join(&adapter.cache_root)))
                .flatten()
        });
        let status = adapter.cache_status(&adapter.root);
        let devices = fs::read_to_string("/proc/bus/input/devices").ok();
        let meminfo = fs::read_to_string("/proc/meminfo").ok();
        let checks = vec![
            preflight::game_files(&adapter, &game_directory, mock),
            preflight::controller(devices.as_deref()),
            preflight::memory(meminfo.as_deref()),
            preflight::video_memory(gpu.as_ref()),
            preflight::shader_cache(&adapter, status, cache.as_ref()),
        ];
        (checks, cache, fresh)
    })
    .await
    .map_err(err)?;
    if fresh {
        engine(app.inner())?
            .cache_details
            .insert(id.clone(), (Instant::now(), cache.clone()));
    }
    Ok(Preflight {
        runtime: id,
        checks,
        cache,
    })
}

#[tauri::command]
async fn delete_backup(
    app: State<'_, App>,
    id: String,
    confirmation: String,
) -> Result<storage::Backup> {
    if confirmation != id {
        return Err("Confirm the exact backup before deleting it".into());
    }
    let (data, lease) = {
        let state = engine(app.inner())?;
        (state.data.clone(), state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        storage::delete_backup(&data, &id).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn set_session_options(
    app: State<'_, App>,
    keep_awake: bool,
    performance_profile: bool,
) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = (state.prefs.keep_awake, state.prefs.performance_profile);
    state.prefs.keep_awake = Some(keep_awake);
    state.prefs.performance_profile = performance_profile;
    if let Err(error) = storage::write_json(&state.data.join("preferences.json"), &state.prefs) {
        (state.prefs.keep_awake, state.prefs.performance_profile) = previous;
        return Err(err(error));
    }
    Ok(())
}

#[tauri::command]
fn set_watchdog(app: State<'_, App>, enabled: bool) -> Result<()> {
    let mut state = engine(&app)?;
    let previous = state.prefs.watchdog_enabled;
    state.prefs.watchdog_enabled = Some(enabled);
    if let Err(error) = storage::write_json(&state.data.join("preferences.json"), &state.prefs) {
        state.prefs.watchdog_enabled = previous;
        return Err(err(error));
    }
    Ok(())
}

/// Stores the snapshot limit and prunes right away when no session or operation is running.
/// Returns how many snapshots were removed.
#[tauri::command]
fn set_snapshot_limit(app: State<'_, App>, limit: u32) -> Result<usize> {
    if !SNAPSHOT_LIMITS.contains(&limit) {
        return Err("Unsupported snapshot limit".into());
    }
    let mut state = engine(&app)?;
    let previous = state.prefs.snapshot_limit;
    state.prefs.snapshot_limit = Some(limit);
    if let Err(error) = storage::write_json(&state.data.join("preferences.json"), &state.prefs) {
        state.prefs.snapshot_limit = previous;
        return Err(err(error));
    }
    let Ok(_lease) = state.exclusive() else {
        return Ok(0);
    };
    let profiles: BTreeSet<_> = state.adapters.iter().map(|a| a.profile.clone()).collect();
    let mut removed = 0;
    for profile in profiles {
        removed += storage::prune_automatic(&state.data, &profile, limit as usize).map_err(err)?;
    }
    Ok(removed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LauncherUsage {
    id: &'static str,
    label: &'static str,
    bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderUsage {
    name: String,
    path: String,
    bytes: u64,
    complete: bool,
    uses: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskUsage {
    scanned: u64,
    data_path: String,
    launcher: Vec<LauncherUsage>,
    updates: Vec<research::StagedUsage>,
    games_path: String,
    games: Vec<FolderUsage>,
}

/// Top-level folders below a configured runtime root that a reviewed wrapper
/// script mentions, such as `$HOME/Games/victory-amd`. Prefixes are derived
/// from the configured roots instead of assuming one folder name.
fn wrapper_references(script: &Path, home: &Path, roots: &[PathBuf]) -> BTreeSet<String> {
    let Ok(file) = storage::regular_file(script) else {
        return BTreeSet::new();
    };
    let mut text = String::new();
    if std::io::Read::read_to_string(&mut std::io::Read::take(file, 1024 * 1024), &mut text)
        .is_err()
    {
        return BTreeSet::new();
    }
    let mut prefixes = vec![];
    for root in roots {
        // Absolute spelling works for any root, including installations under
        // /opt, /mnt or another drive.
        let literal = root.to_string_lossy();
        let literal = literal.trim_end_matches('/');
        if root.is_absolute() && !literal.is_empty() {
            prefixes.push(format!("{literal}/"));
        }
        let Ok(relative) = root.strip_prefix(home) else {
            continue;
        };
        let relative = relative.to_string_lossy();
        if relative.is_empty() {
            continue;
        }
        prefixes.extend([
            format!("$HOME/{relative}/"),
            format!("${{HOME}}/{relative}/"),
            format!("~/{relative}/"),
        ]);
    }
    let mut found = BTreeSet::new();
    for prefix in &prefixes {
        for (start, _) in text.match_indices(prefix) {
            let name: String = text[start + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                .collect();
            if !name.is_empty() && name != "." && name != ".." {
                found.insert(name);
            }
        }
    }
    found
}

fn top_folder(path: &str) -> Option<&str> {
    match Path::new(path).components().next()? {
        std::path::Component::Normal(name) => name.to_str(),
        _ => None,
    }
}

#[tauri::command]
async fn disk_usage(app: State<'_, App>) -> Result<DiskUsage> {
    let (data, roots, uses) = {
        let state = engine(app.inner())?;
        let mut uses: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut tag = |folder: &str, label: String| {
            uses.entry(folder.to_owned()).or_default().insert(label);
        };
        // Developer research folders only. User installations are labelled from
        // descriptor paths and wrapper references below.
        if state.dev {
            for (path, label) in [
                ("cnf-eval", "Offline build toolchain"),
                ("victory-xmem-build-97c995c", "Offline build toolchain"),
                ("victory-xmem-build-97c995c", "GPU capture tools"),
                ("victory-bench", "Benchmark history"),
                ("cnf-eval", "Benchmark history"),
                ("cnf-eval", "Recordings"),
                ("victory-xmem-runtime-97c995c-fg", "Recordings"),
            ] {
                tag(path, label.into());
            }
        }
        for adapter in &state.adapters {
            for path in adapter.paths() {
                if let Some(folder) = top_folder(path) {
                    tag(folder, adapter.name.clone());
                }
            }
            let mut scripts = vec![adapter.wrapper.as_str()];
            scripts.extend(adapter.recording.iter().map(|rec| rec.wrapper.as_str()));
            for script in scripts {
                for folder in
                    wrapper_references(&adapter.path(script), &state.home, &state.runtime_roots)
                {
                    tag(&folder, adapter.name.clone());
                }
            }
        }
        let mut roots = state.runtime_roots.clone();
        if !roots.contains(&state.game_directory) {
            roots.push(state.game_directory.clone());
        }
        (state.data.clone(), roots, uses)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let mut seen = HashSet::new();
        let mut size = |path: &Path| storage::disk_usage(path, &mut seen).bytes;
        let traces = fs::read_dir(&data)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with("trace-") && name.ends_with(".json"))
            })
            .map(|entry| size(&entry.path()))
            .sum();
        let launcher = vec![
            LauncherUsage {
                id: "backups",
                label: "Save backups",
                bytes: size(&data.join("backups")),
            },
            LauncherUsage {
                id: "updates",
                label: "Update sources and builds",
                bytes: size(&data.join("updates")),
            },
            LauncherUsage {
                id: "traces",
                label: "Session telemetry",
                bytes: traces,
            },
            LauncherUsage {
                id: "reports",
                label: "Exported reports",
                bytes: size(&data.join("reports")),
            },
        ];
        let updates = research::staged_usage(&data, &mut seen);
        let mut folders = vec![];
        let mut seen_paths = HashSet::new();
        for root in &roots {
            let Ok(entries) = fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                    || !seen_paths.insert(entry.path())
                {
                    continue;
                }
                let usage = storage::disk_usage(&entry.path(), &mut seen);
                folders.push(FolderUsage {
                    path: entry.path().display().to_string(),
                    bytes: usage.bytes,
                    complete: usage.complete,
                    uses: uses
                        .get(&name)
                        .map(|set| set.iter().cloned().collect())
                        .unwrap_or_default(),
                    name,
                });
            }
        }
        folders.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        Ok(DiskUsage {
            scanned: storage::now(),
            data_path: data.display().to_string(),
            launcher,
            updates,
            games_path: roots
                .iter()
                .map(|root| root.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
            games: folders,
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
async fn delete_staged_update(app: State<'_, App>, group: String, revision: String) -> Result<()> {
    let (data, lease) = {
        let state = engine(app.inner())?;
        require_dev(&state)?;
        (state.data.clone(), state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        research::delete_staged(&data, &group, &revision)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn saved_benchmarks(app: State<'_, App>) -> Result<Vec<research::Benchmark>> {
    let state = engine(&app)?;
    if !state.dev {
        return Ok(Vec::new());
    }
    Ok(state
        .runtime_roots
        .iter()
        .flat_map(|root| research::benchmarks(root))
        .collect())
}

#[tauri::command]
fn saved_artifacts(app: State<'_, App>) -> Result<Vec<research::Artifact>> {
    let state = engine(&app)?;
    if !state.dev {
        return Ok(Vec::new());
    }
    let archived = data_migration::load_recordings(&state.data.join("recordings.json"))?;
    let mut items: Vec<_> = state
        .runtime_roots
        .iter()
        .flat_map(|root| research::artifacts(root))
        .collect();
    for item in &mut items {
        item.archived = archived.contains(&item.id);
    }
    Ok(items)
}

#[tauri::command]
fn archive_recording(app: State<'_, App>, id: String, archived: bool) -> Result<()> {
    let state = engine(&app)?;
    require_dev(&state)?;
    if !state.runtime_roots.iter().any(|root| {
        research::artifacts(root)
            .iter()
            .any(|artifact| artifact.id == id)
    }) {
        return Err("Recording is unavailable".into());
    }
    let path = state.data.join("recordings.json");
    let mut records = data_migration::load_recordings(&path)?;
    if archived {
        records.insert(id);
    } else {
        records.remove(&id);
    }
    data_migration::save_recordings(&path, &records).map_err(err)
}

#[tauri::command]
fn export_report(app: State<'_, App>, id: String) -> Result<String> {
    let state = engine(&app)?;
    let session = state
        .status
        .history
        .iter()
        .find(|summary| summary.id == id && storage::id(&id))
        .ok_or("Unknown completed session")?;
    let exports = state.data.join("reports");
    storage::private_dir(&exports).map_err(err)?;
    let path = exports.join(format!("session-{id}.json"));
    // Only typed launcher metadata and safe host facts go into the export.
    // Logs, environment variables and saves stay local.
    let mut report = serde_json::json!({
        "version": 2,
        "context": diagnostic_context(&state),
        "session": session,
    });
    redact_report(&mut report, &state.home, &state.runtime_roots);
    storage::write_json(&path, &report).map_err(err)?;
    Ok(path.display().to_string())
}

#[tauri::command]
async fn lifecycle_releases(
    app: State<'_, App>,
    id: String,
) -> Result<Vec<lifecycle::ReleaseInfo>> {
    let (repo, tools, contract, gpu_vendor) = {
        let state = engine(app.inner())?;
        let adapter = state.adapter(&id)?;
        let repo = adapter
            .upstream
            .as_deref()
            .and_then(lifecycle::github_repo)
            .ok_or("This runtime does not declare a GitHub Releases source")?;
        let vendor = state
            .gpu
            .as_ref()
            .map(|gpu| match gpu.vendor {
                gpu::GpuVendor::Amd => "amd",
                gpu::GpuVendor::Nvidia => "nvidia",
                gpu::GpuVendor::Intel => "intel",
                gpu::GpuVendor::Other => "",
            })
            .unwrap_or("");
        (
            repo,
            state.tools.clone(),
            adapter.native_install.clone(),
            vendor.to_owned(),
        )
    };
    let mut releases =
        tauri::async_runtime::spawn_blocking(move || lifecycle::fetch_releases(&tools, &repo))
            .await
            .map_err(err)??;

    // Only offer complete, platform/GPU-compatible fresh-install assets.
    // Partial updates, other platforms and unsupported distributions are
    // filtered out; the runtime remains import-only for those cases.
    if let Some(contract) = &contract {
        for release in &mut releases {
            let assets = std::mem::take(&mut release.assets);
            let platform = contract.platform_token.clone();
            let selected = native::select_full_asset(
                &assets,
                platform.as_deref(),
                Some(&gpu_vendor),
                contract,
            );
            release.assets = selected.into_iter().cloned().collect();
        }
        releases.retain(|release| !release.assets.is_empty());
    }
    Ok(releases)
}

#[tauri::command]
fn managed_versions(app: State<'_, App>, id: String) -> Result<Vec<managed::InstalledVersion>> {
    let state = engine(&app)?;
    Ok(managed::ManagedStore::new(&state.data).list_versions(&id))
}

#[tauri::command]
fn managed_disk_usage(app: State<'_, App>) -> Result<u64> {
    let state = engine(&app)?;
    Ok(managed::ManagedStore::new(&state.data).disk_usage())
}

/// Everything a managed install or repair needs from the engine, taken under
/// one lock so the webview can only name the runtime, release and asset.
struct ManagedSource {
    tools: Tools,
    data: PathBuf,
    repo: String,
    executable: String,
    executable_sha256: Option<String>,
    contract: native::InstallContract,
    _lease: OperationLease,
}

fn managed_source(state: &Engine, id: &str) -> Result<ManagedSource> {
    if state.active.is_some() {
        return Err("Stop the running session before changing runtime installations".into());
    }
    let runtime = state.adapter(id)?;
    // Server-side gate: the webview cannot enable managed installation. It
    // stays disabled until an authorized upstream contract is proven, and it
    // only ever admits bundled reviewed descriptors.
    managed_gate(runtime)?;
    managed::ManagedStore::new(&state.data).ready()?;
    let repo = runtime
        .upstream
        .as_deref()
        .and_then(lifecycle::github_repo)
        .ok_or("This runtime does not declare a GitHub Releases source")?;
    let contract = runtime
        .native_install
        .clone()
        .ok_or(contract::MANAGED_INSTALL_NO_CONTRACT)?;
    let executable = runtime.binary.clone();
    let executable_sha256 = Some(runtime.binary_hash.clone()).filter(|hash| !hash.is_empty());
    let lease = state.exclusive()?;
    Ok(ManagedSource {
        tools: state.tools.clone(),
        data: state.data.clone(),
        repo,
        executable,
        executable_sha256,
        contract,
        _lease: lease,
    })
}

/// Downloads one validated release asset and its upstream checksum, then runs
/// `operation` with the archive. The download is always removed afterwards.
fn with_verified_download<T>(
    source: &ManagedSource,
    id: &str,
    asset: &lifecycle::ReleaseAsset,
    operation: impl FnOnce(&Path, Option<&str>, Option<&str>) -> Result<T>,
) -> Result<T> {
    lifecycle::validate_download_source(&source.repo, asset)?;
    let dir = source.data.join("downloads").join(id);
    let archive = lifecycle::download_asset(&source.tools, asset, &dir)?;
    let result = (|| {
        // The archive pin comes only from the reviewed install contract and is
        // separate from the executable pin. Never from the webview.
        let reviewed = source
            .contract
            .archives
            .get(&asset.name)
            .map(String::as_str);
        let upstream = match &asset.digest_url {
            Some(url) => lifecycle::fetch_checksum(&source.tools, url, &asset.name)?,
            None => None,
        };
        operation(&archive, upstream.as_deref(), reviewed)
    })();
    let _ = fs::remove_file(&archive);
    result
}

#[tauri::command]
async fn lifecycle_download(
    app: State<'_, App>,
    id: String,
    asset: lifecycle::ReleaseAsset,
    version: String,
) -> Result<managed::InstalledVersion> {
    let source = managed_source(&*engine(app.inner())?, &id)?;
    let installed = tauri::async_runtime::spawn_blocking(move || {
        // Sessions and other runtime operations stay excluded until the
        // installation has finished or failed.
        with_verified_download(&source, &id, &asset, |archive, upstream, reviewed| {
            managed::ManagedStore::new(&source.data).install(&managed::InstallRequest {
                runtime_id: &id,
                release: &version,
                archive,
                archive_name: &asset.name,
                upstream_sha256: upstream,
                reviewed_sha256: reviewed,
                executable: &source.executable,
                executable_sha256: source.executable_sha256.as_deref(),
                contract: Some(&source.contract),
                cancel: &cancel::CancelToken::new(),
            })
        })
    })
    .await
    .map_err(err)??;
    engine(app.inner())?.refresh()?;
    Ok(installed)
}

/// Rebuilds a managed release from the exact archive it was installed from
/// and swaps the verified generation in. Saves and settings are untouched.
#[tauri::command]
async fn lifecycle_repair(
    app: State<'_, App>,
    id: String,
    version: String,
) -> Result<managed::InstalledVersion> {
    // The lease is taken with the source and held until the events are sent.
    let (source, installation) = {
        let state = engine(app.inner())?;
        let source = managed_source(&state, &id)?;
        let installation = state.managed_installation(&id, &version)?;
        state
            .before_installation_change(&installation, mod_contract::InstallationChange::Repair)?;
        (source, installation)
    };
    let (repaired, source) = tauri::async_runtime::spawn_blocking(move || {
        let repaired = repair_managed_version(&source, &id, &version);
        (repaired, source)
    })
    .await
    .map_err(err)?;
    let repaired = repaired?;
    {
        let mut state = engine(app.inner())?;
        state.refresh()?;
        state.after_installation_change(
            &installation,
            &installation,
            mod_contract::InstallationChange::Repair,
        );
    }
    drop(source);
    Ok(repaired)
}

/// Downloads the exact archive a managed version was installed from and
/// swaps a verified replacement generation in.
fn repair_managed_version(
    source: &ManagedSource,
    id: &str,
    version: &str,
) -> Result<managed::InstalledVersion> {
    let store = managed::ManagedStore::new(&source.data);
    let record = store
        .record(id, version)?
        .ok_or("This version has no launcher install record, so it cannot be repaired")?;
    let releases = lifecycle::fetch_releases(&source.tools, &source.repo)?;
    let asset = releases
        .into_iter()
        .filter(|release| release.tag == record.release)
        .flat_map(|release| release.assets)
        .find(|asset| asset.name == record.archive.name)
        .ok_or("The release asset this version was installed from is no longer published")?;
    with_verified_download(source, id, &asset, |archive, upstream, reviewed| {
        store.repair(&managed::InstallRequest {
            runtime_id: id,
            release: version,
            archive,
            archive_name: &asset.name,
            upstream_sha256: upstream,
            reviewed_sha256: reviewed,
            executable: &source.executable,
            executable_sha256: source.executable_sha256.as_deref(),
            contract: Some(&source.contract),
            cancel: &cancel::CancelToken::new(),
        })
    })
}

/// Checks a managed release against its install record.
#[tauri::command]
async fn lifecycle_verify(
    app: State<'_, App>,
    id: String,
    version: String,
) -> Result<managed::Verification> {
    let (data, lease) = {
        let state = engine(app.inner())?;
        (state.data.clone(), state.exclusive()?)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        managed::ManagedStore::new(&data).verify(&id, &version)
    })
    .await
    .map_err(err)?
}

/// Refuses managed-store operations the current lifecycle policy does not
/// allow for this runtime. See [`contract::ManagedInstall`].
fn managed_gate(runtime: &Runtime) -> Result<()> {
    contract::ManagedInstall::decide(
        contract::LifecyclePolicy::CURRENT,
        runtime.contract_source(),
        runtime,
    )
    .require()
}

#[tauri::command]
fn lifecycle_activate(app: State<'_, App>, id: String, version: String) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the running session before switching versions".into());
    }
    managed_gate(state.adapter(&id)?)?;
    let _lease = state.exclusive()?;
    let store = managed::ManagedStore::new(&state.data);
    let installed = store.list_versions(&id);
    let target = installed
        .iter()
        .find(|item| item.version == version)
        .ok_or("That managed version is not installed")?;
    if target.generation.is_none() {
        return Err(
            "This version has no launcher install record. Remove it and install it again.".into(),
        );
    }
    if !store.verify(&id, &version)?.healthy() {
        return Err(
            "This version no longer matches its install record. Repair it before switching to it."
                .into(),
        );
    }
    // The registry is the only active-installation record.
    let path = target.path.clone();
    state.refresh()?;
    let runtime = state
        .registry
        .installations()
        .iter()
        .find(|runtime| runtime.id == id && runtime.root == path)
        .cloned()
        .ok_or("That managed version is not a discovered installation")?;
    state.activate_installation(&id, &runtime, |registry| {
        registry
            .select(&id, &path)
            .map_err(|e| format!("Installed, but selection was not saved: {e}"))
    })
}

#[tauri::command]
fn lifecycle_rollback(app: State<'_, App>, id: String) -> Result<Option<String>> {
    let mut state = engine(&app)?;
    managed_gate(state.adapter(&id)?)?;
    // Rollback history lives in the registry. It covers every installation
    // kind, so the previous selection may be external.
    state.rollback_installation(&id)
}

#[tauri::command]
fn lifecycle_remove(app: State<'_, App>, id: String, version: String) -> Result<u64> {
    engine(&app)?.remove_managed_version(&id, &version)
}

#[tauri::command]
async fn check_updates(app: State<'_, App>, id: String) -> Result<research::Upstream> {
    let (family, tools) = {
        let state = engine(app.inner())?;
        (state.adapter(&id)?.family, state.tools.clone())
    };
    tauri::async_runtime::spawn_blocking(move || research::check(family, &tools))
        .await
        .map_err(err)?
}

fn update_context(
    app: &App,
    id: &str,
) -> Result<(adapters::Family, PathBuf, PathBuf, Tools, OperationLease)> {
    let state = engine(app)?;
    require_dev(&state)?;
    let adapter = state.adapter(id)?;
    Ok((
        adapter.family,
        state.data.clone(),
        adapter.root.clone(),
        state.tools.clone(),
        state.exclusive()?,
    ))
}

#[tauri::command]
async fn download_source(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Staged> {
    let (family, data, _, tools, lease) = update_context(app.inner(), &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        research::stage(family, &revision, &data, &tools)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn staged_updates(app: State<'_, App>, id: String) -> Result<Vec<research::Staged>> {
    let state = engine(app.inner())?;
    require_dev(&state)?;
    research::staged(state.adapter(&id)?.family, &state.data)
}

#[tauri::command]
async fn prepare_workspace(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Staged> {
    let (family, data, _, _tools, lease) = update_context(app.inner(), &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        research::prepare(family, &revision, &data)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
async fn inspect_candidate(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Candidate> {
    let (family, data, games, _tools, lease) = update_context(app.inner(), &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let mut candidate = research::validate_candidate(family, &revision, &data)?;
        let mock = family == adapters::Family::Mock;
        candidate.eligible = adapters::roster(mock).into_iter().any(|adapter| {
            adapter.family == family
                && adapter.accepts_update(&revision, &candidate.sha256)
                && (mock
                    || adapter
                        .view(&games, &registry::Acceptance::default())
                        .launch_issue
                        .is_none())
        });
        Ok(candidate)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
async fn build_candidate(
    app: State<'_, App>,
    id: String,
    revision: String,
) -> Result<research::Candidate> {
    let (family, data, games, tools, lease) = update_context(app.inner(), &id)?;
    let short = revision.chars().take(9).collect::<String>();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        builder::build(family, &revision, &data, &games, &tools)
    })
    .await
    .map_err(err)?;
    let notice = match &result {
        Ok(_) => (
            "Offline build finished".into(),
            format!("Revision {short} is ready to validate."),
        ),
        Err(error) => (format!("Offline build of {short} failed"), error.clone()),
    };
    engine(app.inner())?.notifications.push(notice);
    result
}

#[tauri::command]
fn build_log(app: State<'_, App>, id: String, revision: String) -> Result<String> {
    let state = engine(&app)?;
    require_dev(&state)?;
    builder::recent_log(state.adapter(&id)?.family, &revision, &state.data)
}

#[tauri::command]
fn activate_candidate(
    app: State<'_, App>,
    id: String,
    revision: String,
    confirmation: String,
) -> Result<()> {
    let mut state = engine(&app)?;
    require_dev(&state)?;
    let family = state.adapter(&id)?.family;
    state.approve(family, &revision, &confirmation)
}

#[tauri::command]
fn accept_runtime(app: State<'_, App>, id: String) -> Result<()> {
    let mut state = engine(&app)?;
    let (digest, wrapper_digest, allow_wrapper) = {
        let adapter = state.adapter(&id)?;
        let exe = adapters::hash_file(&adapter.path(&adapter.binary))
            .map_err(|error| format!("Cannot read the runtime executable: {error}"))?;
        let wrapper = adapters::hash_file(&adapter.path(&adapter.wrapper)).ok();
        let allow = !matches!(adapter.trust, Trust::Official);
        (exe, if allow { wrapper } else { None }, allow)
    };
    let _ = allow_wrapper;
    let runtime = state.adapter(&id)?.clone();
    state.registry.accept(&runtime, &digest, wrapper_digest)
}

#[tauri::command]
fn import_runtime(
    app: State<'_, App>,
    folder: String,
    descriptor: Option<String>,
) -> Result<String> {
    let folder = PathBuf::from(folder);
    let descriptor = descriptor.map(PathBuf::from);
    engine(&app)?.import_runtime(&folder, descriptor.as_deref())
}

#[tauri::command]
fn select_installation(app: State<'_, App>, id: String, root: String) -> Result<()> {
    engine(&app)?.select_installation(&id, Path::new(&root))
}

/// Removes the record of a missing installation. Its backups are kept and
/// nothing on disk changes.
#[tauri::command]
fn forget_missing_installation(app: State<'_, App>, id: String) -> Result<()> {
    let id = contract::InstallationId::parse(&id)?;
    engine(&app)?.forget_installation(&id)
}

/// Re-associates a detached installation record with the installation now
/// found in another folder. The executable there is hashed; acceptance moves
/// only if it is byte-identical. Nothing is written into either folder.
#[tauri::command]
fn relocate_installation(app: State<'_, App>, detached: String, current: String) -> Result<bool> {
    let detached = contract::InstallationId::parse(&detached)?;
    let current = contract::InstallationId::parse(&current)?;
    engine(&app)?.relocate_installation(&detached, &current)
}

#[tauri::command]
fn forget_installation(app: State<'_, App>, id: String) -> Result<()> {
    let mut state = engine(&app)?;
    if state.active.is_some() {
        return Err("Stop the session before changing the registry".into());
    }
    let _lease = state.exclusive()?;
    state.registry.forget(&id)?;
    state.refresh()
}

fn run_legacy_import(source: &Path) -> Result<()> {
    let home = crate::platform::home_dir().ok_or("Cannot determine the home directory")?;
    let paths = AppPaths::resolve(&home, false);
    storage::private_dir(&paths.data).map_err(err)?;
    let _instance = storage::lock(&paths.data.join("instance.lock")).map_err(|_| {
        "Close the running VI Launcher before importing old launcher data.".to_owned()
    })?;
    data_migration::run(&paths)?;
    let host = HostConfig::load(&paths.host_config())?;
    let roots = host.runtime_roots(&home);
    let source_config = std::env::var_os("VI_LEGACY_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::platform::config_home(&home).join(crate::platform::APP_DIR));
    let report = importer::import(source, &paths.data, &source_config, &paths.config, &roots)?;
    // The importer copies historical documents as-is. Upgrade them now so the
    // command leaves a consistent dataset even if the GUI is started later.
    data_migration::run(&paths)?;
    println!("{}", serde_json::to_string_pretty(&report).map_err(err)?);
    Ok(())
}

fn run_mock_smoke() -> Result<()> {
    let root = tempfile::tempdir().map_err(err)?;
    let mut state = Engine::new(
        root.path().to_owned(),
        AppPaths::from_roots(root.path().join("config"), root.path().join("mock")),
        true,
    )?;
    state.launch(LaunchKind::Play)?;
    if state.launch(LaunchKind::Play).is_ok() {
        return Err("Concurrent launch succeeded".into());
    }
    if state.exclusive().is_ok() {
        return Err("Save or update operation was allowed during gameplay".into());
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        state.tick();
        if state
            .status
            .active
            .as_ref()
            .and_then(|active| active.metrics.real_fps)
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if state.status.logs.is_empty()
        || state
            .status
            .active
            .as_ref()
            .and_then(|a| a.metrics.real_fps)
            .is_none()
    {
        return Err("Synthetic worker did not produce live logs and FPS".into());
    }
    state
        .active
        .as_mut()
        .ok_or("Synthetic worker ended early")?
        .stop()?;
    while Instant::now() < deadline {
        state.tick();
        if state.active.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    let last = state
        .status
        .history
        .first()
        .ok_or("Missing stopped session")?;
    if last.outcome != "Stopped" || !last.synthetic || last.exit_code != Some(0) {
        return Err("Synthetic session did not stop".into());
    }
    if !last.pre_session_backup {
        return Err("Missing synthetic pre-session backup".into());
    }
    for kind in [LaunchKind::Benchmark, LaunchKind::PrepareShaders] {
        state.launch(kind)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            state.tick();
            if state
                .status
                .active
                .as_ref()
                .is_some_and(|job| job.progress.is_some())
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err("Synthetic job did not publish progress".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        state.active.as_mut().unwrap().stop()?;
        while state.active.is_some() && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(40));
        }
        if state.active.is_some()
            || !state
                .status
                .history
                .first()
                .is_some_and(|job| job.kind == kind && job.outcome == "Stopped")
        {
            return Err("Synthetic job failed to cancel".into());
        }
    }
    drop(state);
    let restored = Engine::new(
        root.path().to_owned(),
        AppPaths::from_roots(root.path().join("config"), root.path().join("mock")),
        true,
    )?;
    if restored.status.history.len() != 3 {
        return Err("History did not persist".into());
    }
    let play = restored
        .status
        .history
        .iter()
        .find(|job| job.kind == LaunchKind::Play)
        .ok_or("Missing synthetic play history")?;
    if !play.has_trace || play.metrics.peaks.ram_bytes.is_none() {
        return Err("Synthetic monitoring peaks or time series did not persist".into());
    }
    let trace: telemetry::Trace =
        storage::json(&restored.data.join(format!("trace-{}.json", play.id))).map_err(err)?;
    if trace.samples.is_empty() {
        return Err("Synthetic monitoring time series is empty".into());
    }
    println!(
        "Synthetic play, backup, exclusive leases, telemetry, benchmarks, shader progress, cancellation and history passed."
    );
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--mock-task") => {
            session::mock_task(args.next().as_deref() == Some("benchmark"));
            return Ok(());
        }
        Some("--mock-worker") => {
            session::mock_worker(args.next().as_deref() == Some("1"));
            return Ok(());
        }
        Some("--mock-smoke") => return run_mock_smoke(),
        Some("--validate-descriptor") => return descriptor_check::run(args),
        Some("--import-legacy") => {
            let source = args
                .next()
                .ok_or("--import-legacy needs a source data directory")?;
            run_legacy_import(Path::new(&source))?;
            return Ok(());
        }
        Some(host::HOLD_FLAG) => {
            host::hold_until_exit(&args.next().unwrap_or_default());
            return Ok(());
        }
        _ => {}
    }
    let mock = std::env::var("VI_LAUNCHER_MOCK").as_deref() == Ok("1");
    // Read once, from this process's own environment.
    if let Some(candidate) = &mod_contract::ModPolicy::current().candidate {
        eprintln!(
            "VI Launcher: mod contract candidate {candidate} is enabled for internal acceptance testing; it is not verified"
        );
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let home = app.path().home_dir()?;
            let paths = AppPaths::resolve(&home, mock);
            let data_root = paths.data.clone();
            let engine = match Engine::new(home, paths, mock) {
                Ok(engine) => engine,
                Err(error) => {
                    let message = startup_failure_message(&error, &data_root);
                    eprintln!("{message}");
                    let handle = app.handle().clone();
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    // The dialog is dispatched through the event loop, so
                    // setup must return successfully and leave through the
                    // dialog's acknowledgement. Blocking here (or returning
                    // Err, which Tauri panics on) deadlocks before the message
                    // can be shown.
                    use tauri_plugin_dialog::DialogExt;
                    handle
                        .dialog()
                        .message(message)
                        .title("VI Launcher cannot start")
                        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
                        .show(move |_| std::process::exit(1));
                    return Ok(());
                }
            };
            let app_state = Arc::new(Mutex::new(engine));
            let monitor = Arc::downgrade(&app_state);
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                while let Some(app_state) = monitor.upgrade() {
                    let (delay, notifications, tools) =
                        if let Ok(mut state) = app_state.lock() {
                            state.tick();
                            let delay = if state.active.is_some() { 250 } else { 1000 };
                            (
                                delay,
                                std::mem::take(&mut state.notifications),
                                state.tools.clone(),
                            )
                        } else {
                            (1000, vec![], Tools::default())
                        };
                    drop(app_state);
                    // The in-app message already covers a launcher the player is looking at.
                    let focused = handle
                        .get_webview_window("main")
                        .and_then(|window| window.is_focused().ok())
                        .unwrap_or(false);
                    if !focused {
                        for (title, body) in notifications {
                            tray::notify(&tools, &title, &body);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(delay));
                }
            });
            app.manage(app_state);
            tray::setup(app);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Ok(mut state) = engine(window.state::<App>().inner())
                && (state.active.is_some() || state.operation.load(Ordering::Acquire))
            {
                api.prevent_close();
                state.status.notice =
                    Some("Wait for the current operation or stop the session before closing VI Launcher.".into());
            }
        })
        .invoke_handler(tauri::generate_handler![
            setup_data,
            complete_setup,
            save_host_settings,
            validate_directory,
            create_directory,
            launcher_update_view,
            launcher_update_check,
            launcher_update_settings,
            launcher_update_dismiss,
            open_release_link,
            import_legacy_gui,
            diagnostic_preview,
            tray::minimize_launcher,
            tray::window_control,
            rescan_runtimes,
            session_status,
            session_trace,
            session_log,
            cnf_telemetry_sources,
            cnf_telemetry_snapshot,
            import_cnf_telemetry,
            select_runtime,
            rollback_runtime,
            accept_runtime,
            import_runtime,
            select_installation,
            forget_installation,
            forget_missing_installation,
            mods::commands::mods_state,
            mods::commands::mods_preview,
            mods::commands::mods_import,
            mods::commands::mods_remove_version,
            mods::commands::mods_verify_library,
            mods::commands::mods_edit,
            mods::commands::mods_consent_request,
            mods::commands::mods_grant_consent,
            mods::commands::mods_revoke_consent,
            mods::commands::mods_deploy,
            mods::commands::mods_verify_deployment,
            mods::commands::mods_rollback,
            mods::commands::mods_undeploy,
            mods::commands::mods_adopt_profiles,
            mods::commands::mods_forget_detached,
            save_settings,
            launch,
            stop,
            gpu_capture,
            saves,
            create_backup,
            plan_save_migration,
            migrate_saves,
            inspect_backup,
            restore_backup,
            delete_backup,
            preflight,
            set_session_options,
            set_watchdog,
            set_snapshot_limit,
            disk_usage,
            delete_staged_update,
            saved_benchmarks,
            saved_artifacts,
            archive_recording,
            export_report,
            check_updates,
            lifecycle_releases,
            lifecycle_download,
            lifecycle_repair,
            lifecycle_verify,
            relocate_installation,
            lifecycle_activate,
            lifecycle_rollback,
            lifecycle_remove,
            managed_versions,
            managed_disk_usage,
            download_source,
            staged_updates,
            prepare_workspace,
            inspect_candidate,
            build_candidate,
            build_log,
            activate_candidate
        ])
        .run(tauri::generate_context!())
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use adapters::Preset;

    fn test_engine(home: &Path, data: PathBuf, mock: bool) -> Result<Engine> {
        Engine::new(
            home.to_owned(),
            AppPaths::from_roots(home.join("config"), data),
            mock,
        )
    }

    #[test]
    fn diagnostic_context_carries_host_facts_without_paths() {
        let root = tempfile::tempdir().unwrap();
        let state = test_engine(root.path(), root.path().join("data"), true).unwrap();
        let context = diagnostic_context(&state);
        assert_eq!(
            context["launcher"]["version"],
            serde_json::json!(launcher_update::INSTALLED)
        );
        assert!(context["host"]["arch"].is_string());
        assert!(context["host"]["kernel"].is_string());
        assert!(
            context["capabilities"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        );
        assert!(
            !context.to_string().contains(root.path().to_str().unwrap()),
            "the context leaked a path"
        );
    }

    #[test]
    fn wrapper_references_find_folders_below_configured_roots() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("launch.sh");
        fs::write(
            &script,
            "SDK=\"$HOME/Games/victory-amd/fidelityfx\"\nGAME=${HOME}/Games/GTA6-Build\ncd ~/Games/victory-bench && x\n# $HOME/Games/../etc\n# $HOME/Library/ignored\n",
        )
        .unwrap();
        let home = Path::new("/home/player");
        let roots = [home.join("Games")];
        let found: Vec<_> = wrapper_references(&script, home, &roots)
            .into_iter()
            .collect();
        assert_eq!(found, ["GTA6-Build", "victory-amd", "victory-bench"]);
        // Installations outside HOME are labelled through their absolute path.
        let outside = [PathBuf::from("/opt/games"), PathBuf::from("/mnt/data/")];
        let absolute = dir.path().join("outside.sh");
        fs::write(
            &absolute,
            "cd /opt/games/victory-amd && x\nY=\"/mnt/data/cnf-eval/runtime\"\n# /opt/gamesX/ignored/y\nZ=/opt/other/nope/a\n",
        )
        .unwrap();
        let found: Vec<_> = wrapper_references(&absolute, home, &outside)
            .into_iter()
            .collect();
        assert_eq!(found, ["cnf-eval", "victory-amd"]);
        // Without a matching configured root, no wrapper reference is claimed.
        assert!(
            wrapper_references(&script, home, &[home.join("Elsewhere")])
                .into_iter()
                .next()
                .is_none()
        );
        assert_eq!(top_folder("cnf-eval/runtime/x.sh"), Some("cnf-eval"));
        assert_eq!(top_folder("/etc/passwd"), None);
    }

    fn summary(id: &str, kind: LaunchKind, outcome: &str) -> Summary {
        Summary {
            id: id.into(),
            runtime: "CNF".into(),
            runtime_id: "cnf".into(),
            revision: "r".into(),
            graphics_mode: "m".into(),
            kind,
            started: 1,
            seconds: 60,
            outcome: outcome.into(),
            exit_code: Some(3),
            explanation: None,
            metrics: Default::default(),
            synthetic: true,
            progress: None,
            pre_session_backup: false,
            has_trace: false,
            has_log: false,
            performance_profile: false,
            extra: Default::default(),
        }
    }

    #[test]
    fn notifications_cover_failures_and_finished_tasks_only() {
        let failed = session_notification(&summary("a", LaunchKind::Play, "Failed")).unwrap();
        assert!(failed.0.contains("ended unexpectedly") && failed.1 == "Exit code 3");
        assert!(
            session_notification(&summary("a", LaunchKind::PrepareShaders, "Completed")).is_some()
        );
        assert!(session_notification(&summary("a", LaunchKind::Play, "Completed")).is_none());
        assert!(session_notification(&summary("a", LaunchKind::Play, "Stopped")).is_none());
    }

    #[test]
    fn managed_store_operations_are_refused_for_every_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let state = test_engine(temp.path(), temp.path().join("data"), true).unwrap();
        assert!(!state.adapters.is_empty());
        for runtime in &state.adapters {
            let error = managed_gate(runtime).unwrap_err();
            assert_eq!(error, contract::MANAGED_INSTALL_DISABLED);
            let summary =
                contract::RuntimeContract::of(runtime, contract::LifecyclePolicy::CURRENT);
            assert!(!summary.managed_install.eligible);
        }
        // Reviewed descriptors are refused too, with a native contract added.
        for adapter in adapters::roster(false) {
            let mut runtime = Runtime {
                installation: None,
                adapter,
                root: temp.path().join("Games"),
                origin: Origin::External,
                trust: Trust::Official,
                version: "fixture".into(),
                distribution: native::Distribution::Legacy,
            };
            runtime.adapter.native_install = Some(native::InstallContract {
                entry_point: "run".into(),
                ..Default::default()
            });
            assert!(managed_gate(&runtime).is_err());
        }
    }

    /// Regression for the lifecycle gate: an ordinary imported runtime still
    /// launches through its accepted wrapper, and a planted ready marker in
    /// its folder neither blocks nor redirects that launch.
    #[test]
    fn an_accepted_imported_runtime_still_launches_through_its_wrapper() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let external = home.join("external runtime");
        write_import_fixture(&external, "imported-runtime", "Imported");
        let ran = home.join("wrapper-ran");
        fs::write(
            external.join("wrap.sh"),
            format!(
                "#!/bin/bash\nprintf '%s' \"$VI_INSTALLATION_ROOT\" > '{}'\nexit 0\n",
                ran.to_str().unwrap()
            ),
        )
        .unwrap();
        fs::write(external.join("install-ready.json"), b"{\"version\":1}").unwrap();
        fs::create_dir_all(home.join("Games")).unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let id = state.import_runtime(&external, None).unwrap();
        // Unaccepted bytes are refused before anything runs.
        state.select(id.clone()).unwrap();
        let refused = state.launch(LaunchKind::Play).unwrap_err();
        assert!(!refused.is_empty());
        assert!(!ran.exists());

        let (runtime, digest, wrapper) = {
            let adapter = state.adapter(&id).unwrap();
            (
                adapter.clone(),
                adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
                adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
            )
        };
        state.registry.accept(&runtime, &digest, wrapper).unwrap();
        // Game files live under the runtime's own layout in this fixture.
        state.game_directory = state.adapter(&id).unwrap().root.clone();
        state
            .launch(LaunchKind::Play)
            .expect("imported runtime launches");
        let deadline = Instant::now() + Duration::from_secs(20);
        while state.active.is_some() && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(state.active.is_none(), "the session did not finish");
        // The wrapper is told which installation was verified.
        assert_eq!(
            fs::read_to_string(&ran).unwrap(),
            runtime.root.to_str().unwrap()
        );
        assert!(state.status.history[0].kind == LaunchKind::Play);

        // Acceptance covers those exact bytes only.
        fs::remove_file(&ran).unwrap();
        fs::write(external.join("game.exe"), b"MZ replaced").unwrap();
        assert!(state.launch(LaunchKind::Play).is_err());
        assert!(state.active.is_none() && !ran.exists());
    }

    /// A test stand-in for mod management's deployments.
    #[derive(Clone)]
    pub(super) struct FixedContribution(pub mod_contract::ModLaunch);

    impl mod_contract::LaunchContribution for FixedContribution {
        fn for_launch(
            &self,
            _installation: &contract::InstallationId,
        ) -> Result<mod_contract::ModLaunch> {
            Ok(self.0.clone())
        }
    }

    fn wait_for_session(state: &mut Engine) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while state.active.is_some() && Instant::now() < deadline {
            state.tick();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(state.active.is_none(), "the session did not finish");
    }

    #[test]
    fn a_modded_session_runs_only_the_reviewed_modded_wrapper_with_its_own_state() {
        use mod_contract::*;
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let external = home.join("external runtime");
        write_import_fixture(&external, "imported-runtime", "Imported");
        let vanilla_ran = home.join("vanilla-ran");
        let modded_env = home.join("modded-env");
        fs::write(
            external.join("wrap.sh"),
            format!(
                "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nprintf ok > '{}'\n",
                vanilla_ran.display()
            ),
        )
        .unwrap();
        let modded_wrapper = format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | sort > '{}'\n",
            modded_env.display()
        );
        fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();
        fs::create_dir_all(external.join("saves")).unwrap();
        fs::write(external.join("saves/vanilla.sav"), b"vanilla progress").unwrap();
        fs::create_dir_all(home.join("Games")).unwrap();

        let data = home.join("data");
        let mut state = test_engine(home, data.clone(), false).unwrap();
        let id = state.import_runtime(&external, None).unwrap();
        state.select(id.clone()).unwrap();
        let (runtime, digest, wrapper) = {
            let adapter = state.adapter(&id).unwrap();
            (
                adapter.clone(),
                adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
                adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
            )
        };
        state.registry.accept(&runtime, &digest, wrapper).unwrap();
        state.game_directory = runtime.root.clone();
        let installation = runtime.installation_id();

        // Every current runtime is refused before mod management is asked.
        let deployment = data
            .join("mods/deploy")
            .join(installation.as_str())
            .join("default/g000001");
        fs::create_dir_all(&deployment).unwrap();
        fs::write(deployment.join("A-one.dll"), b"MZ plugin").unwrap();
        let modded = ModLaunch::Modded {
            installation: installation.clone(),
            profile: "default".into(),
            deployment: deployment.clone(),
            digest: storage::tree_digest(&deployment).unwrap(),
            consented: true,
        };
        state.contribution = Some(FixedContribution(modded.clone()));
        let refused = state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .unwrap_err();
        assert_eq!(refused, MODDED_LAUNCH_UNAVAILABLE);

        // A verified contract for this synthetic runtime, test only.
        let contract = ModContract {
            adapter_id: runtime.id.clone(),
            family: runtime.family,
            release: "1.0".into(),
            binary_hash: digest.clone(),
            reviewed_wrapper_hash: runtime.wrapper_hash.clone(),
            revision: 1,
            mechanism: ModMechanism::CnfNativePlugins,
            formats: vec!["dll".into(), "asi".into()],
            architecture: "x64",
            load_order: LoadOrder::FileNameBytes,
            asi_hosts: vec![],
            modded: ModdedLaunch {
                wrapper: "modded.sh".into(),
                wrapper_hash: {
                    use sha2::Digest;
                    format!("{:x}", sha2::Sha256::digest(modded_wrapper.as_bytes()))
                },
                mount: SandboxMount::CnfAppMods,
                state: ModdedState {
                    slots: vec![
                        StateSlot {
                            kind: StateKind::Saves,
                            anchor: StateAnchor::Installation,
                            path: "saves".into(),
                        },
                        StateSlot {
                            kind: StateKind::WinePrefix,
                            anchor: StateAnchor::Home,
                            path: ".wine".into(),
                        },
                    ],
                    wine_prefix: WinePrefix::Isolated,
                    profile: "imported-modded".into(),
                },
            },
            protected_inputs: vec![],
            requires_consent: true,
            review: "synthetic test contract".into(),
        };
        state.mod_support = Some(ModSupport::Available {
            contract: Box::new(contract),
            verification: Verification::Verified,
        });

        // Without a deployed profile there is nothing to authorize.
        state.contribution = Some(FixedContribution(ModLaunch::Vanilla));
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err()
                .contains("deploy")
        );
        // Only Play and Diagnostic Play can be modded.
        state.contribution = Some(FixedContribution(modded.clone()));
        assert!(
            state
                .launch_session(LaunchKind::Capture, SessionKind::Modded)
                .is_err()
        );
        assert!(!vanilla_ran.exists() && !modded_env.exists());

        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .expect("modded session starts");
        wait_for_session(&mut state);
        assert!(!vanilla_ran.exists(), "the vanilla wrapper must not run");
        let state_root = data
            .join("mod-state")
            .join(installation.as_str())
            .join("default");
        let saves = state_root.join("00-saves");
        let prefix = state_root.join("01-wine-prefix");
        assert!(saves.is_dir() && prefix.is_dir());
        let expected = [
            format!("VI_INSTALLATION_ROOT={}", runtime.root.display()),
            format!("VI_MOD_DEPLOYMENT={}", deployment.display()),
            "VI_MOD_MOUNT=/app-cnf/mods".into(),
            "VI_MOD_STATE_0_ANCHOR=installation".into(),
            "VI_MOD_STATE_0_KIND=saves".into(),
            "VI_MOD_STATE_0_PATH=saves".into(),
            format!("VI_MOD_STATE_0_SOURCE={}", saves.display()),
            "VI_MOD_STATE_1_ANCHOR=home".into(),
            "VI_MOD_STATE_1_KIND=wine-prefix".into(),
            "VI_MOD_STATE_1_PATH=.wine".into(),
            format!("VI_MOD_STATE_1_SOURCE={}", prefix.display()),
            "VI_MOD_STATE_COUNT=2".into(),
            "VI_MOD_WINE_PREFIX=isolated".into(),
            "VI_SESSION=modded".into(),
        ];
        assert_eq!(
            fs::read_to_string(&modded_env)
                .unwrap()
                .lines()
                .filter(|line| line.starts_with("VI_"))
                .collect::<Vec<_>>(),
            expected
        );
        // The wrapper inherits nothing from the launcher's own environment
        // (cargo sets CARGO_* for this test process), so no inherited switch
        // can enable anything the reviewed wrapper does not.
        let inherited: Vec<_> = fs::read_to_string(&modded_env)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("CARGO_") || line.starts_with("RUST_"))
            .map(str::to_owned)
            .collect();
        assert!(
            std::env::var_os("CARGO_MANIFEST_DIR").is_some() && inherited.is_empty(),
            "{inherited:?}"
        );
        // Modded saves are backed up under their own profile, and the
        // vanilla save profile is not touched.
        let profiles: Vec<String> = storage::backups(&data)
            .into_iter()
            .map(|backup| backup.profile)
            .collect();
        assert!(profiles.contains(&"imported-modded-default".to_string()));
        assert!(!profiles.contains(&"imported-runtime".to_string()));
        assert_eq!(
            fs::read(external.join("saves/vanilla.sav")).unwrap(),
            b"vanilla progress"
        );

        // A vanilla session afterwards gets no modded environment.
        fs::remove_file(&modded_env).unwrap();
        state
            .launch(LaunchKind::Play)
            .expect("vanilla still launches");
        wait_for_session(&mut state);
        assert!(vanilla_ran.exists() && !modded_env.exists());

        // The modded wrapper is never user-accepted: changed bytes are refused
        // although the vanilla wrapper of this runtime is accepted.
        fs::write(external.join("modded.sh"), "#!/bin/bash\nexit 0\n").unwrap();
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .is_err()
        );
        fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();

        // A modded session runs only the executable its contract names, even
        // when the user accepted the present one for vanilla play.
        let reviewed = state.mod_support.clone();
        if let Some(ModSupport::Available { contract, .. }) = &mut state.mod_support {
            contract.binary_hash = "e".repeat(64);
        }
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err()
                .contains("mod contract was reviewed for")
        );
        state.mod_support = reviewed.clone();

        // The contract's protected runtime inputs: intact, the session starts;
        // changed, missing or added to, it is refused before anything runs.
        fs::create_dir_all(external.join("deps/mesa/lib")).unwrap();
        fs::write(external.join("deps/d3d12.dll"), b"reviewed d3d12").unwrap();
        fs::write(external.join("deps/mesa/lib/radv.so"), b"reviewed radv").unwrap();
        let (files, tree) = adapters::shader_digest(&external.join("deps/mesa")).unwrap();
        let protected = vec![
            mod_contract::ProtectedInput {
                kind: mod_contract::InputKind::File,
                path: "deps/d3d12.dll".into(),
                files: 1,
                digest: adapters::hash_file(&external.join("deps/d3d12.dll")).unwrap(),
            },
            mod_contract::ProtectedInput {
                kind: mod_contract::InputKind::Tree,
                path: "deps/mesa".into(),
                files,
                digest: tree,
            },
        ];
        if let Some(ModSupport::Available { contract, .. }) = &mut state.mod_support {
            contract.protected_inputs = protected;
        }
        fs::remove_file(&modded_env).ok();
        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .expect("modded session starts with intact protected inputs");
        wait_for_session(&mut state);
        assert!(modded_env.exists());
        fs::remove_file(&modded_env).unwrap();
        for (path, bytes) in [
            ("deps/d3d12.dll", Some(&b"changed d3d12"[..])),
            ("deps/mesa/lib/radv.so", Some(&b"changed radv"[..])),
            ("deps/mesa/lib/extra.so", Some(&b""[..])),
            ("deps/d3d12.dll", None),
        ] {
            let target = external.join(path);
            let original = fs::read(&target).ok();
            match bytes {
                Some(bytes) => fs::write(&target, bytes).unwrap(),
                None => fs::remove_file(&target).unwrap(),
            }
            let error = state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err();
            assert!(error.contains("mod contract protects"), "{path}: {error}");
            assert!(!modded_env.exists() && state.active.is_none(), "{path}");
            match original {
                Some(original) => fs::write(&target, original).unwrap(),
                None => fs::remove_file(&target).unwrap(),
            }
        }
        // Vanilla play does not depend on them.
        fs::write(external.join("deps/d3d12.dll"), b"changed d3d12").unwrap();
        state
            .launch(LaunchKind::Play)
            .expect("vanilla ignores the mod contract's inputs");
        wait_for_session(&mut state);
        state.mod_support = reviewed;

        // A deployment changed after it was prepared is refused.
        fs::write(deployment.join("B-two.dll"), b"MZ added").unwrap();
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err()
                .contains("changed")
        );
        assert!(!modded_env.exists() && state.active.is_none());
    }

    #[test]
    fn synthetic_mode_enables_the_development_workflow() {
        assert!(development_mode(true));
        let root = tempfile::tempdir().unwrap();
        let state = test_engine(root.path(), root.path().join("app"), true).unwrap();
        assert!(state.dev);
        assert!(require_dev(&state).is_ok());
    }

    #[test]
    fn startup_failure_message_includes_recovery_and_downgrade_guidance() {
        let message = startup_failure_message(
            "preferences.json uses schema 3; this launcher supports up to 2.",
            Path::new("/srv/launcher"),
        );
        assert!(message.contains("schema 3"));
        assert!(message.contains("/srv/launcher/migrations"));
        assert!(message.contains("pending.json"));
        assert!(message.contains("from-*-to-*"));
        assert!(message.contains("downgrading requires restoring"));
        assert!(message.contains("were not modified"));

        let host = startup_failure_message(
            "Cannot read /home/p/.config/vi-launcher/host.json. It is not valid configuration. The file was not changed.",
            Path::new("/srv/launcher"),
        );
        assert!(host.contains("host settings") && host.contains("start VI Launcher again"));
        assert!(!host.contains("pending.json"), "{host}");

        let generic = startup_failure_message(
            "Cannot acquire the launcher instance lock: busy",
            Path::new("/srv/launcher"),
        );
        assert!(generic.contains("could not start"));
        assert!(!generic.contains("/srv/launcher/migrations"));
        assert!(generic.contains("were not modified"));
    }

    #[test]
    fn session_logs_persist_and_are_pruned_with_history() {
        let root = tempfile::tempdir().unwrap();
        let mut engine = test_engine(root.path(), root.path().join("mock"), true).unwrap();
        let logs = vec!["first".to_owned(), "second".to_owned()];
        engine
            .remember_session_with_log(
                summary("s0", LaunchKind::Play, "Failed"),
                Default::default(),
                &logs,
            )
            .unwrap();
        assert!(engine.status.history[0].has_log);
        assert_eq!(
            fs::read_to_string(engine.data.join("log-s0.txt")).unwrap(),
            "first\nsecond\n"
        );
        for index in 1..=50 {
            engine
                .remember_session_with_log(
                    summary(&format!("s{index}"), LaunchKind::Play, "Stopped"),
                    Default::default(),
                    &logs,
                )
                .unwrap();
        }
        assert!(!engine.data.join("log-s0.txt").exists());
        assert!(engine.data.join("log-s50.txt").exists());
    }

    #[test]
    fn snapshot_limit_falls_back_to_default_for_unknown_values() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.snapshot_limit(), DEFAULT_SNAPSHOT_LIMIT);
        prefs.snapshot_limit = Some(7);
        assert_eq!(prefs.snapshot_limit(), DEFAULT_SNAPSHOT_LIMIT);
        prefs.snapshot_limit = Some(20);
        assert_eq!(prefs.snapshot_limit(), 20);
    }

    #[test]
    #[ignore = "requires local runtime installations; reads files without launching them"]
    fn retained_runtimes_read_only_discovery() {
        let games = PathBuf::from(std::env::var_os("HOME").unwrap()).join("Games");
        let mut prefs = Preferences {
            selected: "victory-final".into(),
            ..Preferences::default()
        };
        let temp = tempfile::tempdir().unwrap();
        let (detected, _) = Engine::detect(
            std::slice::from_ref(&games),
            temp.path(),
            temp.path(),
            false,
            &mut prefs,
            None,
        )
        .unwrap();
        let mut ids: Vec<_> = detected.iter().map(|a| a.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            [
                "cnf-v117-amd",
                "cnf-v118-stream",
                "cnf-v123-amd",
                "cnf-v124-amd",
                "victory-hwrt"
            ]
        );
        assert_eq!(prefs.selected, "cnf-v117-amd");
        for adapter in &detected {
            let view = adapter.view(&adapter.root, &registry::Acceptance::default());
            assert_eq!(view.hash.as_deref(), Some(view.expected_hash));
            assert_eq!(view.launch_issue, None);
            assert_eq!(view.cache, "Present");
            assert!(!view.shader_preparation && !view.capture && !view.benchmark);
            let save = storage::checked_dir(&adapter.root, Path::new(&adapter.save_path)).unwrap();
            let inventory = storage::inventory(&save).unwrap();
            assert!(inventory.files > 0);
            println!(
                "{}: verified wrapper and binary, populated shader cache, {} save files",
                view.name, inventory.files,
            );
            if matches!(
                adapter.id.as_str(),
                "cnf-v117-amd" | "cnf-v123-amd" | "cnf-v124-amd"
            ) {
                assert_eq!(view.recording_hotkey, Some("F8"));
                assert!(
                    view.recording_modes
                        .iter()
                        .any(|mode| mode == "1440p-fg-qual")
                );
                if adapter.opt_in {
                    assert!(view.opt_in && view.detailed_timing);
                    assert_eq!(view.retained_mips_mib, Some(1024));
                    let slot = if adapter.id == "cnf-v124-amd" {
                        "data-v124"
                    } else {
                        "data-v123"
                    };
                    assert!(save.ends_with(slot));
                }
            } else if adapter.family == adapters::Family::Victory {
                assert!(view.recording_modes.is_empty());
                assert_eq!(
                    adapter.fixed_env["VICTORY_EXP_BUILD"],
                    "hwrt-auto-consolidated"
                );
            } else {
                assert!(view.recording_modes.is_empty());
                assert!(view.opt_in && view.detailed_timing);
                assert_eq!(view.retained_mips_mib, Some(1024));
                assert!(save.ends_with("data-v118-stream"), "{}", save.display());
            }
        }
    }

    #[test]
    fn candidate_is_opt_in_and_persists_independently_of_stable() {
        let home = tempfile::tempdir().unwrap();
        let games = home.path().join("Games");
        let app = home.path().join("launcher");
        let candidate = adapters::roster(false)
            .into_iter()
            .find(|a| a.opt_in)
            .unwrap();
        let wrapper = games.join(&candidate.wrapper);
        fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
        fs::write(wrapper, b"fixture").unwrap();
        let mut state = test_engine(home.path(), app.clone(), false).unwrap();
        assert!(state.prefs.selected.is_empty());
        drop(state);
        fs::write(
            games.join("cnf-eval/runtime/launch-cnf-v117.sh"),
            b"fixture",
        )
        .unwrap();
        state = test_engine(home.path(), app.clone(), false).unwrap();
        assert_eq!(state.prefs.selected, "cnf-v117-amd");
        state.select(candidate.id.clone()).unwrap();
        drop(state);
        state = test_engine(home.path(), app, false).unwrap();
        assert_eq!(state.prefs.selected, candidate.id);
        assert_eq!(state.prefs.previous.as_deref(), Some("cnf-v117-amd"));
        assert_eq!(state.prefs.settings[&candidate.id], candidate.defaults());
        assert!(
            !state.prefs.settings["cnf-v117-amd"]
                .options
                .contains_key("present-timing")
        );
    }

    #[test]
    fn all_adapters_validate_defaults_and_reject_unknown_parameters() {
        for adapter in adapters::roster(false) {
            let mut config = adapter.defaults();
            assert!(adapter.validate(&config).is_ok());
            config.preset = Preset::Custom;
            config.options.insert("BASH_ENV".into(), "/tmp/test".into());
            assert!(adapter.validate(&config).is_err());
            config.options.remove("BASH_ENV");
            config.mode = "probe".into();
            assert!(adapter.validate(&config).is_err());
        }
    }

    #[test]
    fn cnf_preferences_migrate_only_known_defaults_and_keep_intentional_values() {
        let games = tempfile::tempdir().unwrap();
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|a| a.id == "cnf-v117-amd")
            .unwrap();
        let wrapper = games.path().join(&adapter.wrapper);
        fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
        fs::write(wrapper, b"discovery fixture").unwrap();
        let defaults = adapter.defaults();
        assert_eq!(defaults.preset, Preset::Recommended);
        let migrate = |old: Settings| {
            let mut prefs = Preferences::default();
            prefs.settings.insert(adapter.id.clone(), old);
            // Fresh launcher data each time, so no installation record from an
            // earlier pass carries settings over.
            let data = tempfile::tempdir().unwrap();
            Engine::detect(
                &[games.path().to_path_buf()],
                games.path(),
                data.path(),
                false,
                &mut prefs,
                None,
            )
            .unwrap();
            assert_eq!(prefs.version, PREFERENCES_VERSION);
            assert!(adapter.validate(&prefs.settings[&adapter.id]).is_ok());
            prefs.settings.remove(&adapter.id).unwrap()
        };
        let mut legacy = defaults.clone();
        legacy.preset = Preset::Balanced;
        assert_eq!(migrate(legacy.clone()), defaults);
        legacy.mode = "1440p-fg-bal".into();
        legacy.options.insert("exposure".into(), "0".into());
        assert_eq!(migrate(legacy.clone()), defaults);

        let quality = adapter.named_settings(Preset::Quality).unwrap();
        assert_eq!(migrate(quality.clone()), quality);
        legacy.preset = Preset::Custom;
        assert_eq!(migrate(legacy.clone()), legacy);

        let mut drifted = adapter.named_settings(Preset::Performance).unwrap();
        drifted.options.insert("exposure".into(), "0".into());
        let migrated = migrate(drifted.clone());
        drifted.preset = Preset::Custom;
        assert_eq!(migrated, drifted);
    }

    #[test]
    fn a_user_descriptor_registers_a_fixture_runtime_without_code_changes() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let runtime = home.join("runtimes/fixture");
        fs::create_dir_all(runtime.join("fixture-runtime")).unwrap();
        fs::write(
            runtime.join("fixture-runtime/wrap.sh"),
            b"#!/bin/bash\nexit 0\n",
        )
        .unwrap();
        let manifest = serde_json::json!({
            "version": 2, "id": "fixture-runtime", "family": "Cnf", "name": "Fixture runtime",
            "revision": "1.0", "provenance": "test fixture", "wrapper": "fixture-runtime/wrap.sh",
            "wrapperHash": "", "binary": "fixture-runtime/game.exe", "binaryHash": "",
            "cacheRoot": "fixture-runtime/cache", "cacheCompatibility": "fixture",
            "profile": "fixture", "savePath": "fixture-runtime/saves",
            "modes": [{"id": "default", "output": "1920x1080", "internal": "1280x720",
                       "upscaler": "none", "quality": "Fixed", "frameGeneration": "Off"}],
            "presets": {"Balanced": "default"},
            "options": [], "marker": null, "rayTracing": null, "shaderSet": null,
            "recording": null, "benchmark": null, "shaderPreparation": null, "updateReview": null
        });
        fs::create_dir_all(home.join("config/runtimes")).unwrap();
        fs::write(
            home.join("config/runtimes/fixture.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(r#"{{"runtimeRoots":["{}"]}}"#, runtime.display()),
        )
        .unwrap();
        let state = test_engine(home, home.join("data"), false).unwrap();
        let fixture = state
            .adapters
            .iter()
            .find(|adapter| adapter.id == "fixture-runtime")
            .unwrap();
        assert_eq!(fixture.root, runtime);
        assert_eq!(fixture.trust, Trust::User);
        assert_eq!(fixture.origin, Origin::External);
    }

    /// The registered contribution is mod management itself: the live
    /// deployment of the profile selected on the Mods page, prepared through
    /// the same service the IPC uses. A synthetic verified contract stands in
    /// for a reviewed runtime (test only).
    #[test]
    fn the_registered_mod_service_contributes_the_selected_live_deployment() {
        use mod_contract::*;
        use mods::library::SourceKind;
        use mods::service::{Edit, ModService};
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let external = home.join("external runtime");
        write_import_fixture(&external, "imported-runtime", "Imported");
        let vanilla_ran = home.join("vanilla-ran");
        let modded_env = home.join("modded-env");
        fs::write(
            external.join("wrap.sh"),
            format!(
                "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nprintf ok > '{}'\n",
                vanilla_ran.display()
            ),
        )
        .unwrap();
        let modded_wrapper = format!(
            "#!/bin/bash\ncd \"$VI_INSTALLATION_ROOT\" || exit 1\nenv | grep -E '^VI_(MOD_DEPLOYMENT|INSTALLATION_ROOT)=' | sort > '{}'\n",
            modded_env.display()
        );
        fs::write(external.join("modded.sh"), &modded_wrapper).unwrap();
        fs::create_dir_all(external.join("saves")).unwrap();
        fs::create_dir_all(home.join("Games")).unwrap();

        let data = home.join("data");
        let mut state = test_engine(home, data.clone(), false).unwrap();
        let id = state.import_runtime(&external, None).unwrap();
        state.select(id.clone()).unwrap();
        let (runtime, digest, wrapper) = {
            let adapter = state.adapter(&id).unwrap();
            (
                adapter.clone(),
                adapters::hash_file(&adapter.path(&adapter.binary)).unwrap(),
                adapters::hash_file(&adapter.path(&adapter.wrapper)).ok(),
            )
        };
        state.registry.accept(&runtime, &digest, wrapper).unwrap();
        state.game_directory = runtime.root.clone();
        let installation = runtime.installation_id();
        let contract = ModContract {
            adapter_id: runtime.id.clone(),
            family: runtime.family,
            release: "1.0".into(),
            binary_hash: digest.clone(),
            reviewed_wrapper_hash: runtime.wrapper_hash.clone(),
            revision: 1,
            mechanism: ModMechanism::CnfNativePlugins,
            formats: vec!["dll".into(), "asi".into()],
            architecture: "x64",
            load_order: LoadOrder::FileNameBytes,
            asi_hosts: vec![],
            modded: ModdedLaunch {
                wrapper: "modded.sh".into(),
                wrapper_hash: {
                    use sha2::Digest;
                    format!("{:x}", sha2::Sha256::digest(modded_wrapper.as_bytes()))
                },
                mount: SandboxMount::CnfAppMods,
                state: ModdedState {
                    slots: vec![StateSlot {
                        kind: StateKind::Saves,
                        anchor: StateAnchor::Installation,
                        path: "saves".into(),
                    }],
                    wine_prefix: WinePrefix::NotUsed,
                    profile: "imported-modded".into(),
                },
            },
            protected_inputs: vec![],
            requires_consent: true,
            review: "synthetic test contract".into(),
        };

        // Prepare a consented, deployed and selected profile through the
        // service, as the Mods page would on a supported installation.
        let service = ModService::new(&data);
        let mut targets = mods::commands::targets(&state);
        for target in &mut targets {
            target.availability = mods::domain::Availability::Available {
                contract: Box::new(contract.clone()),
                verification: mod_contract::Verification::Verified,
            };
        }
        let folder = home.join("mod-source");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("A-one.dll"), mods::domain::tests::x64_dll()).unwrap();
        let cancel = cancel::CancelToken::new();
        let preview = service
            .preview(&folder, SourceKind::Folder, &cancel)
            .unwrap();
        let record = service
            .import(
                &folder,
                SourceKind::Folder,
                &preview.digest,
                None,
                1,
                &cancel,
            )
            .unwrap();
        let inst = installation.as_str();
        for edit in [
            Edit::CreateProfile {
                profile: "default".into(),
                name: "Default".into(),
            },
            Edit::AddMod {
                profile: "default".into(),
                digest: record.digest.clone(),
            },
            Edit::SetEnabled {
                profile: "default".into(),
                mod_id: record.id.clone(),
                enabled: true,
            },
        ] {
            service.edit(&targets, inst, edit, 2).unwrap();
        }
        let request = service
            .consent_request(&targets, inst, &record.digest)
            .unwrap();
        service
            .grant(&targets, inst, &record.digest, &request.identity, 3)
            .unwrap();
        service.deploy(&targets, inst, "default", 4).unwrap();

        // Production support: refused before mod management is asked.
        assert_eq!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err(),
            MODDED_LAUNCH_UNAVAILABLE
        );
        state.mod_support = Some(ModSupport::Available {
            contract: Box::new(contract),
            verification: Verification::Verified,
        });
        // Deployed but not selected: still vanilla, so nothing to authorize.
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .unwrap_err()
                .contains("deploy")
        );
        service
            .edit(
                &targets,
                inst,
                Edit::Select {
                    profile: Some("default".into()),
                },
                5,
            )
            .unwrap();

        // An unreadable profile document refuses the modded session instead
        // of starting it without mods, and vanilla is unaffected.
        let document = data.join(mods::profiles::DOCUMENT);
        let good = fs::read(&document).unwrap();
        fs::write(&document, b"{ not json").unwrap();
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .is_err()
        );
        assert!(!vanilla_ran.exists() && !modded_env.exists());
        fs::write(&document, &good).unwrap();

        state
            .launch_session(LaunchKind::Play, SessionKind::Modded)
            .expect("the selected deployment starts a modded session");
        wait_for_session(&mut state);
        assert!(!vanilla_ran.exists(), "the vanilla wrapper must not run");
        let env = fs::read_to_string(&modded_env).unwrap();
        let mut lines = env.lines();
        assert_eq!(
            lines.next(),
            Some(format!("VI_INSTALLATION_ROOT={}", runtime.root.display()).as_str()),
            "the modded wrapper is pointed at the verified installation"
        );
        let deployed = std::path::PathBuf::from(
            lines
                .next()
                .unwrap()
                .strip_prefix("VI_MOD_DEPLOYMENT=")
                .unwrap(),
        );
        assert!(deployed.starts_with(data.join("mods/deploy").join(inst).join("default")));
        assert_eq!(
            fs::read(deployed.join("A-one.dll")).unwrap(),
            mods::domain::tests::x64_dll()
        );
        fs::remove_file(&modded_env).unwrap();
        // The pre-session backup of the modded saves uses the modded profile
        // and belongs to this installation, although the saves live in
        // launcher data rather than in the installation's folder.
        let modded_backup = state
            .backup_views()
            .into_iter()
            .find(|view| view.backup.profile == "imported-modded-default")
            .expect("a pre-session backup of the modded saves");
        assert_eq!(
            modded_backup.installation_id.as_deref(),
            Some(inst),
            "the modded backup names its installation"
        );
        // It restores neither as a profile of its own nor into the vanilla
        // saves of its installation; the ownership check runs first.
        let modded_id = &modded_backup.backup.id;
        assert!(
            state
                .restore_moves("imported-modded-default", modded_id)
                .unwrap_err()
                .contains("Unknown save profile")
        );
        let moves = state.restore_moves(&runtime.profile, modded_id).unwrap();
        let vanilla = state.profile(&runtime.profile).unwrap();
        let refused =
            storage::restore_relocated(&state.data, &vanilla, &runtime.profile, modded_id, &moves)
                .unwrap_err();
        assert!(
            refused.to_string().contains("different profile"),
            "{refused}"
        );
        // With a second installation of this runtime selected, the modded
        // backup belongs to another installation and is refused outright.
        let second = home.join("second runtime");
        write_import_fixture(&second, "imported-runtime", "Imported");
        fs::create_dir_all(second.join("saves")).unwrap();
        state.import_runtime(&second, None).unwrap();
        state.select_installation(&runtime.id, &second).unwrap();
        assert!(
            state
                .restore_moves(&runtime.profile, modded_id)
                .unwrap_err()
                .contains("another installation")
        );
        state
            .select_installation(&runtime.id, &runtime.root)
            .unwrap();

        // Revoked consent is refused at launch, not only at deploy.
        service.revoke(&targets, inst, &record.id).unwrap();
        assert!(
            state
                .launch_session(LaunchKind::Play, SessionKind::Modded)
                .is_err()
        );
        assert!(!modded_env.exists());
    }

    fn write_import_fixture(dir: &std::path::Path, id: &str, name: &str) -> Vec<u8> {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("wrap.sh"), b"#!/bin/bash\nexit 0\n").unwrap();
        fs::write(dir.join("game.exe"), b"MZ fixture").unwrap();
        let manifest = serde_json::json!({
            "version": 2, "id": id, "family": "Cnf", "name": name,
            "revision": "1.0", "provenance": "test fixture", "wrapper": "wrap.sh",
            "wrapperHash": "", "binary": "game.exe", "binaryHash": "",
            "cacheRoot": "cache", "cacheCompatibility": "fixture",
            "profile": id, "savePath": "saves",
            "modes": [{"id": "default", "output": "1920x1080", "internal": "1280x720",
                       "upscaler": "none", "quality": "Fixed", "frameGeneration": "Off"}],
            "presets": {"Balanced": "default"},
            "options": [], "marker": null, "rayTracing": null, "shaderSet": null,
            "recording": null, "benchmark": null, "shaderPreparation": null, "updateReview": null
        });
        let bytes = serde_json::to_vec_pretty(&manifest).unwrap();
        fs::write(dir.join("vi-runtime.json"), &bytes).unwrap();
        bytes
    }

    fn install_layout(root: &std::path::Path, adapter: &Adapter) {
        for relative in [&adapter.wrapper, &adapter.binary] {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"fixture").unwrap();
        }
    }

    #[test]
    fn clean_install_imports_a_supported_layout_without_a_descriptor() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home with spaces");
        fs::create_dir_all(&home).unwrap();
        let library = root.path().join("Runtime Library/Reviewed");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);
        // The user selects the nested runtime folder, not the shared root.
        let selected = library
            .join(&adapter.binary)
            .parent()
            .unwrap()
            .to_path_buf();

        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        let id = state.import_runtime(&selected, None).unwrap();
        assert_eq!(id, adapter.id);
        assert_eq!(state.adapter(&adapter.id).unwrap().trust, Trust::Official);
        assert_eq!(
            state.adapter(&adapter.id).unwrap().root,
            fs::canonicalize(&library).unwrap()
        );
        assert_eq!(
            state.runtime_roots,
            vec![fs::canonicalize(&library).unwrap()]
        );
        // A fresh HOME never gains a Games folder and the config is isolated.
        assert!(!home.join("Games").exists());
        assert!(home.join("config/host.json").is_file());
        // Recognition never accepts the executable bytes.
        let view = state
            .adapter(&adapter.id)
            .unwrap()
            .view(&library, &registry::Acceptance::default());
        assert!(view.hash_mismatch);
        assert!(view.launch_issue.unwrap().contains("hash"));
    }

    #[test]
    fn nested_layout_roots_are_registered_beside_a_broader_root() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let broader = home.join("Games");
        let library = broader.join("imported/Reviewed");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);
        fs::create_dir_all(&broader).unwrap();
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(r#"{{"runtimeRoots":["{}"]}}"#, broader.display()),
        )
        .unwrap();

        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        let id = state.import_runtime(&library, None).unwrap();
        assert_eq!(id, adapter.id);
        assert!(
            state
                .runtime_roots
                .iter()
                .any(|root| root == &fs::canonicalize(&library).unwrap())
        );
        assert_eq!(
            state.adapter(&adapter.id).unwrap().root,
            fs::canonicalize(&library).unwrap()
        );
    }

    #[test]
    fn existing_reviewed_install_is_discovered_without_import() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let library = home.join("Games");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v117-amd")
            .unwrap();
        install_layout(&library, &adapter);
        let save = library.join(&adapter.save_path);
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("progress.sav"), b"existing progress").unwrap();

        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(
                r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
                library.display(),
                library.display()
            ),
        )
        .unwrap();

        let settings = adapter.defaults();
        let mut prefs = Preferences {
            version: PREFERENCES_VERSION,
            selected: adapter.id.clone(),
            settings: BTreeMap::from([(adapter.id.clone(), settings.clone())]),
            onboarded: true,
            ..Preferences::default()
        };
        prefs
            .extra
            .insert("futurePreference".into(), serde_json::json!({"keep": true}));
        let data = home.join("data");
        fs::create_dir_all(&data).unwrap();
        storage::write_json(&data.join("preferences.json"), &prefs).unwrap();

        let state = test_engine(&home, data.clone(), false).unwrap();
        let runtime = state.adapter(&adapter.id).unwrap();
        assert_eq!(runtime.root, fs::canonicalize(&library).unwrap());
        assert_eq!(runtime.trust, Trust::Official);
        assert_eq!(state.prefs.selected, adapter.id);
        assert_eq!(state.prefs.settings[&adapter.id], settings);
        assert_eq!(
            state.prefs.extra["futurePreference"],
            serde_json::json!({"keep": true})
        );
        assert_eq!(
            fs::read(save.join("progress.sav")).unwrap(),
            b"existing progress"
        );
        drop(state);

        let reopened = test_engine(&home, data, false).unwrap();
        assert_eq!(reopened.prefs.selected, adapter.id);
        assert_eq!(reopened.prefs.settings[&adapter.id], settings);
        assert_eq!(
            reopened.prefs.extra["futurePreference"],
            serde_json::json!({"keep": true})
        );
    }

    #[test]
    fn filename_detection_never_accepts_a_changed_wrapper() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let library = root.path().join("Games");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);

        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        state.import_runtime(&library, None).unwrap();
        let id = adapter.id.clone();
        // Accepting the executable digest must not bless the changed wrapper.
        let actual = {
            let runtime = state.adapter(&id).unwrap();
            assert_eq!(runtime.trust, Trust::Official);
            adapters::hash_file(&runtime.path(&runtime.binary)).unwrap()
        };
        let accepted = state.adapter(&id).unwrap().clone();
        state.registry.accept(&accepted, &actual, None).unwrap();
        let runtime = state.adapter(&id).unwrap();
        let acceptance = state.acceptance(runtime);
        assert!(runtime.wrapper_bytes(&runtime.root, &acceptance).is_err());
        let view = runtime.view(&runtime.root, &acceptance);
        assert!(view.launch_issue.unwrap().contains("wrapper"));
    }

    #[test]
    fn unsupported_layouts_fail_clearly_and_leave_no_state() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let folder = root.path().join("unrelated folder");
        fs::create_dir_all(&folder).unwrap();
        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        let error = state.import_runtime(&folder, None).unwrap_err();
        assert!(error.contains("No supported runtime layout"), "{error}");
        assert!(error.contains("vi-runtime.json"), "{error}");
        assert_eq!(state.runtime_roots, vec![home.join("Games")]);
        assert!(state.registry.installations().is_empty());
        assert!(!home.join("config/host.json").exists());
    }

    #[test]
    fn import_keeps_existing_configuration_and_save_data() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let library = root.path().join("Games");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);
        let save = library.join(&adapter.save_path);
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("progress.sav"), b"irreplaceable").unwrap();
        fs::create_dir_all(home.join("config")).unwrap();
        let host = format!(
            r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
            library.display(),
            library.display()
        );
        fs::write(home.join("config/host.json"), &host).unwrap();

        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        state.import_runtime(&library, None).unwrap();
        let host_path = home.join("config/host.json");
        let loaded = HostConfig::load(&host_path).unwrap();
        assert_eq!(
            loaded.runtime_roots,
            vec![fs::canonicalize(&library).unwrap()]
        );
        assert_eq!(
            loaded.game_directory,
            Some(fs::canonicalize(&library).unwrap())
        );
        assert_eq!(loaded.version, host_config::HOST_VERSION);
        assert_eq!(
            fs::read(save.join("progress.sav")).unwrap(),
            b"irreplaceable"
        );
        assert_eq!(
            state.adapter(&adapter.id).unwrap().root,
            fs::canonicalize(&library).unwrap()
        );
    }

    #[test]
    fn import_keeps_a_configured_root_that_is_currently_missing() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let library = root.path().join("library/Reviewed");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);
        let game = root.path().join("game");
        fs::create_dir_all(&game).unwrap();
        let missing = root.path().join("unmounted-drive");
        fs::create_dir_all(home.join("config")).unwrap();
        let host = format!(
            r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}","execution":"standard"}}"#,
            missing.display(),
            game.display()
        );
        fs::write(home.join("config/host.json"), &host).unwrap();

        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        state.import_runtime(&library, None).unwrap();
        let loaded = HostConfig::load(&home.join("config/host.json")).unwrap();
        // An unmounted configured root is not a reason to forget it.
        assert!(
            loaded.runtime_roots.contains(&missing),
            "{:?}",
            loaded.runtime_roots
        );
        assert!(state.runtime_roots.contains(&missing));
        assert!(
            state
                .runtime_roots
                .contains(&fs::canonicalize(&library).unwrap())
        );
    }

    #[test]
    fn import_rejects_a_newer_descriptor_schema_without_changes() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let runtime = home.join("future-runtime");
        let bytes = write_import_fixture(&runtime, "future-runtime", "Future");
        let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        value["version"] = serde_json::json!(adapters::MANIFEST_VERSION + 1);
        fs::write(
            runtime.join("vi-runtime.json"),
            serde_json::to_vec_pretty(&value).unwrap(),
        )
        .unwrap();
        let host = home.join("config/host.json");
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(&host, r#"{"runtimeRoots":["/tmp/unused"]}"#).unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let host_before = fs::read_to_string(&host).unwrap();
        let error = state.import_runtime(&runtime, None).unwrap_err();
        assert!(error.contains("manifest schema"), "{error}");
        assert!(!home.join("config/runtimes/future-runtime.json").exists());
        assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
        assert!(!state.runtime_roots.iter().any(|root| root == &runtime));
    }

    #[test]
    fn import_outside_roots_registers_root_and_is_idempotent() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let configured = home.join("Games");
        let external = home.join("external-fixture");
        fs::create_dir_all(&configured).unwrap();
        write_import_fixture(&external, "imported-runtime", "Imported");
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
        )
        .unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state
            .import_runtime(&external, None)
            .expect("import succeeds");
        let found = state
            .adapters
            .iter()
            .find(|adapter| adapter.id == "imported-runtime")
            .expect("runtime discovered");
        assert_eq!(found.root, external);
        assert!(state.runtime_roots.iter().any(|root| root == &external));
        assert!(home.join("config/runtimes/imported-runtime.json").is_file());

        // Re-importing the same folder shares the identical descriptor and does
        // not duplicate the root.
        let before = state.runtime_roots.len();
        state
            .import_runtime(&external, None)
            .expect("re-import succeeds");
        assert_eq!(state.runtime_roots.len(), before);
    }

    /// Records installation-change events and can refuse one change kind.
    #[derive(Clone, Default)]
    pub(crate) struct EventRecorder {
        log: Arc<Mutex<Vec<String>>>,
        refuse: Option<mod_contract::InstallationChange>,
    }

    impl EventRecorder {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().unwrap())
        }
    }

    impl mod_contract::InstallationEvents for EventRecorder {
        fn before_change(
            &self,
            id: &contract::InstallationId,
            change: mod_contract::InstallationChange,
        ) -> std::result::Result<(), String> {
            self.log
                .lock()
                .unwrap()
                .push(format!("before {id} {change:?}"));
            if self.refuse == Some(change) {
                return Err("refused by the subscriber".into());
            }
            Ok(())
        }

        fn after_change(
            &self,
            old: &contract::InstallationId,
            new: &contract::InstallationId,
            change: mod_contract::InstallationChange,
        ) {
            self.log
                .lock()
                .unwrap()
                .push(format!("after {old} {new} {change:?}"));
        }
    }

    /// Two installations of one imported runtime, with the second active.
    fn two_installations(home: &Path) -> (Engine, Runtime, Runtime) {
        let first = home.join("Games");
        let second = home.join("second-install");
        write_import_fixture(&first, "multi-runtime", "Multi");
        write_import_fixture(&second, "multi-runtime", "Multi");
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&first, None).unwrap();
        state.import_runtime(&second, None).unwrap();
        let find = |state: &Engine, root: &Path| {
            state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == root)
                .cloned()
                .unwrap()
        };
        let (a, b) = (find(&state, &first), find(&state, &second));
        (state, a, b)
    }

    /// Accepts the active installation's current bytes and plays its layout.
    fn accept_active(state: &mut Engine, id: &str) {
        let adapter = state.adapter(id).unwrap().clone();
        let digest = adapters::hash_file(&adapter.path(&adapter.binary)).unwrap();
        let wrapper = adapters::hash_file(&adapter.path(&adapter.wrapper)).ok();
        state.registry.accept(&adapter, &digest, wrapper).unwrap();
        state.game_directory = adapter.root.clone();
    }

    #[test]
    fn a_wrapper_launches_only_the_installation_it_can_reach() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, b) = two_installations(home);
        let marker = home.join("ran");
        let write_wrappers = |script: String| {
            for installation in [&a, &b] {
                fs::write(installation.root.join("wrap.sh"), &script).unwrap();
            }
        };

        // A wrapper with a fixed folder always starts the first copy.
        write_wrappers(format!(
            "#!/bin/bash\nprintf '%s' \"$HOME/Games\" > '{}'\n",
            marker.display()
        ));
        state.select_installation("multi-runtime", &b.root).unwrap();
        accept_active(&mut state, "multi-runtime");
        let refused = state.launch(LaunchKind::Play).unwrap_err();
        assert!(refused.contains("names a different folder"), "{refused}");
        assert!(state.active.is_none() && !marker.exists());

        state.select_installation("multi-runtime", &a.root).unwrap();
        accept_active(&mut state, "multi-runtime");
        state
            .launch(LaunchKind::Play)
            .expect("the named installation launches");
        wait_for_session(&mut state);
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            home.join("Games").to_str().unwrap()
        );

        // A wrapper that reads VI_INSTALLATION_ROOT starts whichever copy is
        // active, and the launcher names the one it verified.
        fs::remove_file(&marker).unwrap();
        write_wrappers(format!(
            "#!/bin/bash\nprintf '%s' \"$VI_INSTALLATION_ROOT\" > '{}'\n",
            marker.display()
        ));
        state.select_installation("multi-runtime", &b.root).unwrap();
        accept_active(&mut state, "multi-runtime");
        state
            .launch(LaunchKind::Play)
            .expect("a portable wrapper launches");
        wait_for_session(&mut state);
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            b.root.to_str().unwrap()
        );
    }

    #[test]
    fn a_declared_launch_root_decides_by_folder_not_by_wrapper_text() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let marker = home.join("ran");
        let (first, second) = (home.join("Games"), home.join("second-install"));
        let declare = |launch_root: serde_json::Value| {
            for dir in [&first, &second] {
                write_import_fixture(dir, "declared-runtime", "Declared");
                let path = dir.join("vi-runtime.json");
                let mut manifest: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                manifest["launchRoot"] = launch_root.clone();
                fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
                // The text names the variable, but the declaration decides.
                fs::write(
                    dir.join("wrap.sh"),
                    format!(
                        "#!/bin/bash\nprintf '%s' \"${{VI_INSTALLATION_ROOT}}\" > '{}'\n",
                        marker.display()
                    ),
                )
                .unwrap();
            }
        };

        // A wrapper declared to start the copy in ~/Games never starts B,
        // whatever its text says, and the refusal comes before it runs.
        declare(serde_json::json!({"home": "Games"}));
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&first, None).unwrap();
        state.import_runtime(&second, None).unwrap();
        state
            .select_installation("declared-runtime", &second)
            .unwrap();
        accept_active(&mut state, "declared-runtime");
        let refused = state.launch(LaunchKind::Play).unwrap_err();
        assert!(
            refused.contains("always starts the installation in"),
            "{refused}"
        );
        assert!(state.active.is_none() && !marker.exists());
        state
            .select_installation("declared-runtime", &first)
            .unwrap();
        accept_active(&mut state, "declared-runtime");
        state
            .launch(LaunchKind::Play)
            .expect("the declared folder launches");
        wait_for_session(&mut state);
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            first.to_str().unwrap()
        );
    }

    #[test]
    fn a_user_descriptor_registers_only_the_folders_it_was_imported_from() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (first, other, copy) = (home.join("Games"), home.join("other"), home.join("copy"));
        write_import_fixture(&first, "x-runtime", "X");
        // Another runtime's folder that also contains X's files.
        write_import_fixture(&other, "y-runtime", "Y");
        write_import_fixture(&copy, "x-runtime", "X");
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&first, None).unwrap();
        state.import_runtime(&other, None).unwrap();
        let roots = |state: &Engine, id: &str| -> Vec<PathBuf> {
            state
                .registry
                .installations()
                .iter()
                .filter(|runtime| runtime.id == id)
                .map(|runtime| runtime.root.clone())
                .collect()
        };
        assert_eq!(roots(&state, "x-runtime"), std::slice::from_ref(&first));
        assert_eq!(roots(&state, "y-runtime"), std::slice::from_ref(&other));
        // Importing a copy of X explicitly adds it, and it survives a restart.
        state.import_runtime(&copy, None).unwrap();
        drop(state);
        let state = test_engine(home, home.join("data"), false).unwrap();
        let mut found = roots(&state, "x-runtime");
        found.sort();
        assert_eq!(found, [first, copy]);
        assert_eq!(roots(&state, "y-runtime"), [other]);
    }

    #[test]
    fn forgetting_a_missing_installation_keeps_its_backups_and_asks_subscribers() {
        use mod_contract::InstallationChange::Forget;
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, b) = two_installations(home);
        state.select_installation("multi-runtime", &b.root).unwrap();
        let saves = b.root.join("saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot.sav"), b"b progress").unwrap();
        let backup =
            storage::backup(&state.data, &saves, "multi-runtime", "Manual backup").unwrap();
        // A present installation cannot be forgotten.
        assert!(state.forget_installation(&b.installation_id()).is_err());
        drop(state);

        fs::rename(&b.root, home.join("moved-away")).unwrap();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let b_id = b.installation_id();
        assert_eq!(state.registry.detached().len(), 1);
        // A subscriber can refuse, and then nothing changes.
        state.event_recorder = Some(EventRecorder {
            refuse: Some(Forget),
            ..Default::default()
        });
        assert!(state.forget_installation(&b_id).is_err());
        assert_eq!(state.registry.detached().len(), 1);

        let recorder = EventRecorder::default();
        state.event_recorder = Some(recorder.clone());
        state.forget_installation(&b_id).unwrap();
        assert_eq!(
            recorder.take(),
            [
                format!("before {b_id} Forget"),
                format!("after {b_id} {b_id} Forget")
            ]
        );
        assert!(state.registry.detached().is_empty());
        assert!(state.registry.missing_active().is_empty());
        assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
        // The backup stays, now without an owner, and survives a restart.
        drop(state);
        let state = test_engine(home, home.join("data"), false).unwrap();
        assert!(state.registry.detached().is_empty());
        let view = state
            .backup_views()
            .into_iter()
            .find(|view| view.backup.id == backup.id)
            .expect("the backup is kept");
        assert_eq!(view.installation_id, None);
    }

    #[test]
    fn an_interrupted_forget_or_relocation_can_be_repeated() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, _a, b) = two_installations(home);
        state.select_installation("multi-runtime", &b.root).unwrap();
        drop(state);
        let moved = home.join("moved-away");
        fs::rename(&b.root, &moved).unwrap();
        let registry = home.join("data/registry.json");
        // Makes the next registry.json write fail, as a crash would.
        let block = || {
            let saved = fs::read(&registry).unwrap();
            fs::remove_file(&registry).unwrap();
            fs::create_dir_all(registry.join("blocked")).unwrap();
            saved
        };
        let unblock = |saved: Vec<u8>| {
            fs::remove_dir_all(&registry).unwrap();
            fs::write(&registry, saved).unwrap();
        };
        let b_id = b.installation_id();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let saved = block();
        assert!(state.forget_installation(&b_id).is_err());
        unblock(saved);
        drop(state);
        // The record was not dropped behind the selection's back, so the
        // missing installation is still offered and Forget can be repeated.
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        assert_eq!(state.registry.detached().len(), 1);
        assert_eq!(state.registry.missing_active().len(), 1);

        // The same holds for relocation.
        let refresh_at = |state: &mut Engine| {
            state.import_runtime(&moved, None).unwrap();
            state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == moved)
                .map(Runtime::installation_id)
                .unwrap()
        };
        let current = refresh_at(&mut state);
        let saved = block();
        assert!(state.relocate_installation(&b_id, &current).is_err());
        unblock(saved);
        drop(state);
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        assert_eq!(state.registry.detached().len(), 1);
        let current = refresh_at(&mut state);
        state.relocate_installation(&b_id, &current).unwrap();
        assert!(state.registry.detached().is_empty());
        assert_eq!(state.adapter("multi-runtime").unwrap().root, moved);
        state.forget_installation(&b_id).unwrap_err();
    }

    #[test]
    fn mod_profiles_stay_with_their_installation_and_block_forget() {
        use mod_contract::{LaunchContribution, ModLaunch};
        use mods::service::{Edit, FORGET_HAS_PROFILES, ModService};
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, b) = two_installations(home);
        state.select_installation("multi-runtime", &b.root).unwrap();
        let service = ModService::new(&state.data);
        // Selecting a profile needs mod support. Any reviewed contract
        // stands in for it here; nothing is deployed or launched.
        let reviewed = adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        let mut targets = mods::commands::targets(&state);
        for target in &mut targets {
            target.availability = mods::domain::Availability::Available {
                contract: Box::new(mod_contract::tests::synthetic(&reviewed)),
                verification: mod_contract::Verification::Verified,
            };
        }
        let b_id = b.installation_id();
        for edit in [
            Edit::CreateProfile {
                profile: "night".into(),
                name: "Night".into(),
            },
            Edit::Select {
                profile: Some("night".into()),
            },
        ] {
            service.edit(&targets, b_id.as_str(), edit, 1).unwrap();
        }
        drop(state);

        // B goes missing and launches fall back to A. A modded launch of A
        // never picks up B's selected profile.
        fs::rename(&b.root, home.join("moved-away")).unwrap();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
        assert_eq!(
            service.for_launch(&a.installation_id()).unwrap(),
            ModLaunch::Vanilla
        );
        let view = service.view(&mods::commands::targets(&state), None);
        assert_eq!(view.detached.len(), 1);
        assert_eq!(view.detached[0].installation_id, b_id.as_str());

        // Forget is refused through the registered subscriber while B's
        // profiles remain, and nothing changes.
        let refused = state.forget_installation(&b_id).unwrap_err();
        assert_eq!(refused.to_string(), FORGET_HAS_PROFILES);
        assert_eq!(state.registry.detached().len(), 1);
        assert_eq!(
            service
                .view(&mods::commands::targets(&state), None)
                .detached
                .len(),
            1
        );

        // Deleting them on the Mods page lets Forget go ahead.
        service
            .forget_detached(&mods::commands::targets(&state), b_id.as_str())
            .unwrap();
        state.forget_installation(&b_id).unwrap();
        assert!(state.registry.detached().is_empty());
    }

    #[test]
    fn a_missing_selected_installation_is_reported_not_silently_replaced() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, b) = two_installations(home);
        state.select_installation("multi-runtime", &b.root).unwrap();
        assert!(state.registry.missing_active().is_empty());
        drop(state);

        fs::rename(&b.root, home.join("moved-away")).unwrap();
        let state = test_engine(home, home.join("data"), false).unwrap();
        // Launching falls back to the installation that is present, and the
        // fallback is reported so the UI can say so.
        assert_eq!(state.adapter("multi-runtime").unwrap().root, a.root);
        let missing = state.registry.missing_active();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].runtime_id, "multi-runtime");
        assert_eq!(missing[0].root, b.root.display().to_string());
        assert_eq!(missing[0].using, a.root.display().to_string());
    }

    #[test]
    fn each_backup_names_the_installation_it_belongs_to() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (state, a, b) = two_installations(home);
        let mut made = vec![];
        for installation in [&a, &b] {
            let saves = installation.root.join("saves");
            fs::create_dir_all(&saves).unwrap();
            fs::write(saves.join("slot.sav"), installation.root.to_str().unwrap()).unwrap();
            made.push(
                storage::backup(&state.data, &saves, "multi-runtime", "Manual backup").unwrap(),
            );
        }
        // Both share the profile name; the owner tells them apart, also
        // before the next start records them.
        let views = state.backup_views();
        let owner = |id: &str| {
            views
                .iter()
                .find(|view| view.backup.id == id)
                .and_then(|view| view.installation_id.clone())
        };
        assert_eq!(
            owner(&made[0].id),
            Some(a.installation_id().as_str().to_owned())
        );
        assert_eq!(
            owner(&made[1].id),
            Some(b.installation_id().as_str().to_owned())
        );
    }

    #[test]
    fn activation_and_rollback_notify_subscribers_around_the_registry_write() {
        use mod_contract::InstallationChange::Activate;
        let root = tempfile::tempdir().unwrap();
        let (mut state, a, b) = two_installations(root.path());
        let recorder = EventRecorder::default();
        state.event_recorder = Some(recorder.clone());
        let (a_id, b_id) = (a.installation_id(), b.installation_id());

        // Re-importing the active installation changes nothing; importing
        // the other one selects it and reports that after the fact.
        state.import_runtime(&b.root, None).unwrap();
        assert!(recorder.take().is_empty());
        state.import_runtime(&a.root, None).unwrap();
        assert_eq!(recorder.take(), [format!("after {b_id} {a_id} Activate")]);
        state.import_runtime(&b.root, None).unwrap();
        recorder.take();

        state.select_installation("multi-runtime", &a.root).unwrap();
        assert_eq!(
            recorder.take(),
            [
                format!("before {a_id} Activate"),
                format!("after {b_id} {a_id} Activate")
            ]
        );
        // Selecting the active installation again changes nothing.
        state.select_installation("multi-runtime", &a.root).unwrap();
        assert!(recorder.take().is_empty());

        assert_eq!(
            state.rollback_installation("multi-runtime").unwrap(),
            Some(b.version.clone())
        );
        assert_eq!(
            recorder.take(),
            [
                format!("before {b_id} Activate"),
                format!("after {a_id} {b_id} Activate")
            ]
        );

        // A refusal leaves the registry untouched and sends no after event.
        state.event_recorder = Some(EventRecorder {
            refuse: Some(Activate),
            ..recorder.clone()
        });
        let registry = fs::read(state.data.join("registry.json")).unwrap();
        let error = state
            .select_installation("multi-runtime", &a.root)
            .unwrap_err();
        assert!(error.contains("refused"), "{error}");
        assert_eq!(recorder.take(), [format!("before {a_id} Activate")]);
        assert_eq!(
            fs::read(state.data.join("registry.json")).unwrap(),
            registry
        );
        assert_eq!(state.active_installation("multi-runtime"), Some(b_id));
    }

    #[test]
    fn a_relocated_installation_still_restores_its_earlier_backups() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (old, moved) = (
            home.join("old drive/Runtime"),
            home.join("new drive/Runtime"),
        );
        write_import_fixture(&old, "moving-runtime", "Moving");
        fs::create_dir_all(old.join("saves")).unwrap();
        fs::write(old.join("saves/slot"), b"before the move").unwrap();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let id = state.import_runtime(&old, None).unwrap();
        let original = state.adapter(&id).unwrap().installation_id();
        let saves = state.profile("moving-runtime").unwrap();
        let snapshot = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::rename(&old, &moved).unwrap();
        state.import_runtime(&moved, None).unwrap();
        let current = state.adapter(&id).unwrap().installation_id();
        state.relocate_installation(&original, &current).unwrap();
        fs::write(moved.join("saves/slot"), b"after the move").unwrap();

        let target = state.profile("moving-runtime").unwrap();
        let moves = state.restore_moves("moving-runtime", &snapshot.id).unwrap();
        assert_eq!(moves, [(old.clone(), moved.clone())]);
        storage::restore_relocated(&state.data, &target, "moving-runtime", &snapshot.id, &moves)
            .unwrap();
        assert_eq!(
            fs::read(moved.join("saves/slot")).unwrap(),
            b"before the move"
        );
        let record = state.registry.record(&original).unwrap();
        assert!(record.backups.contains(&snapshot.id));
    }

    /// A new installation in a relocated installation's old folder shares the
    /// old paths, so the relocation history must only map the moved
    /// installation's own backups. Neither installation's backups restore into
    /// the other, in either direction.
    #[test]
    fn a_relocation_never_lets_backups_cross_into_another_installation() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (old, moved) = (
            home.join("old drive/Runtime"),
            home.join("new drive/Runtime"),
        );
        write_import_fixture(&old, "moving-runtime", "Moving");
        fs::create_dir_all(old.join("saves")).unwrap();
        fs::write(old.join("saves/slot"), b"A before the move").unwrap();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let id = state.import_runtime(&old, None).unwrap();
        let a = state.adapter(&id).unwrap().installation_id();
        let saves = state.profile("moving-runtime").unwrap();
        let a_backup = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::rename(&old, &moved).unwrap();
        state.import_runtime(&moved, None).unwrap();
        let relocated = state.adapter(&id).unwrap().installation_id();
        state.relocate_installation(&a, &relocated).unwrap();
        fs::write(moved.join("saves/slot"), b"A after the move").unwrap();

        // A fresh installation B appears in A's old folder.
        write_import_fixture(&old, "moving-runtime", "Moving");
        fs::create_dir_all(old.join("saves")).unwrap();
        fs::write(old.join("saves/slot"), b"B").unwrap();
        state.import_runtime(&old, None).unwrap();
        let b = state.adapter(&id).unwrap().installation_id();
        assert_ne!(a, b);
        let saves = state.profile("moving-runtime").unwrap();
        assert!(saves.starts_with(&old));
        let b_backup = storage::backup(&state.data, &saves, "moving-runtime", "Manual").unwrap();

        // B's backup must not restore into A through A's relocation history.
        state.select_installation("moving-runtime", &moved).unwrap();
        let error = state
            .restore_moves("moving-runtime", &b_backup.id)
            .unwrap_err();
        assert!(error.contains("another installation"), "{error}");
        // A's own pre-move backup still restores into A.
        let moves = state.restore_moves("moving-runtime", &a_backup.id).unwrap();
        assert_eq!(moves, [(old.clone(), moved.clone())]);

        // A's pre-move backup names B's folder exactly, but belongs to A.
        state.select_installation("moving-runtime", &old).unwrap();
        let error = state
            .restore_moves("moving-runtime", &a_backup.id)
            .unwrap_err();
        assert!(error.contains("another installation"), "{error}");
        assert_eq!(
            state.restore_moves("moving-runtime", &b_backup.id).unwrap(),
            []
        );
        assert_eq!(
            fs::read(moved.join("saves/slot")).unwrap(),
            b"A after the move"
        );
        assert_eq!(fs::read(old.join("saves/slot")).unwrap(), b"B");
    }

    #[test]
    fn relocation_reports_whether_the_executable_is_identical() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, _) = two_installations(home);
        let original = a.installation_id();
        let digest = adapters::hash_file(&a.path(&a.binary)).unwrap();
        state.registry.accept(&a, &digest, None).unwrap();
        let moved = home.join("moved-install");
        for (bytes, identical) in [(None, true), (Some(&b"MZ other build"[..]), false)] {
            fs::rename(&a.root, &moved).unwrap();
            if let Some(bytes) = bytes {
                fs::write(moved.join("game.exe"), bytes).unwrap();
            }
            let mut roots = state.runtime_roots.clone();
            roots.push(moved.clone());
            HostConfig::persist(
                &state.config.join(crate::paths::HOST_CONFIG),
                roots,
                None,
                state.execution,
            )
            .unwrap();
            drop(state);
            state = test_engine(home, home.join("data"), false).unwrap();
            let current = state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == moved)
                .map(Runtime::installation_id)
                .unwrap();
            let recorder = EventRecorder::default();
            state.event_recorder = Some(recorder.clone());
            let kept = state.relocate_installation(&original, &current).unwrap();
            assert_eq!(kept, identical);
            assert_eq!(
                recorder.take(),
                [format!(
                    "after {original} {original} Relocate {{ executable_identical: {identical} }}"
                )]
            );
            // Move it back for the next case.
            fs::rename(&moved, &a.root).unwrap();
            drop(state);
            state = test_engine(home, home.join("data"), false).unwrap();
            let back = state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == a.root)
                .map(Runtime::installation_id)
                .unwrap();
            state.relocate_installation(&original, &back).unwrap();
            if !identical {
                break;
            }
        }
    }

    /// Without a test recorder the engine notifies mod management, which
    /// keeps armed profiles after an identical relocation and disarms them
    /// only when the executable changed. Other installations are untouched.
    #[test]
    fn relocation_through_the_engine_disarms_mods_only_for_a_changed_executable() {
        use mods::profiles::{InstallationProfiles, ModProfiles, Profile, ProfileMod};
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let (mut state, a, b) = two_installations(home);
        let original = a.installation_id();
        let digest = adapters::hash_file(&a.path(&a.binary)).unwrap();
        state.registry.accept(&a, &digest, None).unwrap();
        let armed = || {
            let mut entry = InstallationProfiles::default();
            entry.profiles.insert(
                "default".into(),
                Profile {
                    name: "Default".into(),
                    mods: vec![ProfileMod {
                        id: "overlay".into(),
                        digest: "a".repeat(64),
                        enabled: true,
                    }],
                    resolutions: Default::default(),
                    created: 1,
                    updated: 1,
                },
            );
            entry.consent.0.insert(
                "c".repeat(64),
                mods::consent::ConsentGrant {
                    mod_id: "overlay".into(),
                    digest: "a".repeat(64),
                    code_files: vec!["overlay.asi".into()],
                    granted_at: 1,
                },
            );
            entry
        };
        let mut document = ModProfiles::default();
        document
            .installations
            .insert(original.as_str().to_string(), armed());
        document
            .installations
            .insert(b.installation_id().as_str().to_string(), armed());
        let path = home.join("data").join("mod-profiles.json");
        document.save(&path).unwrap();
        let profiles = || ModProfiles::load(&path).unwrap();

        let moved = home.join("moved-install");
        for (bytes, identical) in [(None, true), (Some(&b"MZ other build"[..]), false)] {
            fs::rename(&a.root, &moved).unwrap();
            if let Some(bytes) = bytes {
                fs::write(moved.join("game.exe"), bytes).unwrap();
            }
            let mut roots = state.runtime_roots.clone();
            roots.push(moved.clone());
            HostConfig::persist(
                &state.config.join(crate::paths::HOST_CONFIG),
                roots,
                None,
                state.execution,
            )
            .unwrap();
            drop(state);
            state = test_engine(home, home.join("data"), false).unwrap();
            let current = state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == moved)
                .map(Runtime::installation_id)
                .unwrap();
            assert_eq!(
                state.relocate_installation(&original, &current).unwrap(),
                identical
            );
            let after = profiles();
            let entry = &after.installations[original.as_str()];
            assert_eq!(entry.profiles["default"].mods[0].enabled, identical);
            assert_eq!(entry.consent.0.is_empty(), !identical);
            assert_eq!(entry.profiles["default"].mods.len(), 1);
            assert_eq!(after.installations[b.installation_id().as_str()], armed());
            if !identical {
                break;
            }
            fs::rename(&moved, &a.root).unwrap();
            drop(state);
            state = test_engine(home, home.join("data"), false).unwrap();
            let back = state
                .registry
                .installations()
                .iter()
                .find(|runtime| runtime.root == a.root)
                .map(Runtime::installation_id)
                .unwrap();
            state.relocate_installation(&original, &back).unwrap();
        }
    }

    #[test]
    fn removing_a_managed_version_notifies_subscribers_and_respects_a_refusal() {
        use mod_contract::InstallationChange::Remove;
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let store = install_managed(&mut state, &["v1.2.4", "v1.2.3"]);
        let other = store.version_dir("cnf-v124-amd", "v1.2.3").unwrap();
        state.select_installation("cnf-v124-amd", &other).unwrap();
        // The active version is refused before any subscriber is asked.
        let recorder = EventRecorder::default();
        state.event_recorder = Some(recorder.clone());
        assert!(
            state
                .remove_managed_version("cnf-v124-amd", "v1.2.3")
                .is_err()
        );
        assert!(recorder.take().is_empty());
        let id = state
            .managed_installation("cnf-v124-amd", "v1.2.4")
            .unwrap();

        state.event_recorder = Some(EventRecorder {
            refuse: Some(Remove),
            ..Default::default()
        });
        assert!(
            state
                .remove_managed_version("cnf-v124-amd", "v1.2.4")
                .is_err()
        );
        assert!(
            store
                .version_dir("cnf-v124-amd", "v1.2.4")
                .unwrap()
                .is_dir()
        );

        let recorder = EventRecorder::default();
        state.event_recorder = Some(recorder.clone());
        state
            .remove_managed_version("cnf-v124-amd", "v1.2.4")
            .unwrap();
        assert!(
            !store
                .version_dir("cnf-v124-amd", "v1.2.4")
                .unwrap()
                .exists()
        );
        assert_eq!(
            recorder.take(),
            [
                format!("before {id} Remove"),
                format!("after {id} {id} Remove")
            ]
        );
    }

    /// Installs synthetic managed versions of a bundled runtime id.
    fn install_managed(state: &mut Engine, releases: &[&str]) -> managed::ManagedStore {
        use tar::EntryType;
        let bytes = crate::archive::tests::targz_bytes(&[
            ("fixture/", EntryType::Directory, b""),
            (
                "fixture/start.sh",
                EntryType::Regular,
                b"#!/bin/sh\nexit 0\n",
            ),
            ("fixture/runtime.exe", EntryType::Regular, b"MZ synthetic"),
        ]);
        let archive = state.data.join("fixture.tar.gz");
        fs::write(&archive, &bytes).unwrap();
        let sha = import_journal::digest(&bytes);
        let executable = import_journal::digest(b"MZ synthetic");
        let contract = native::InstallContract {
            entry_point: "start.sh".into(),
            required_files: vec!["runtime.exe".into()],
            ..Default::default()
        };
        let store = managed::ManagedStore::new(&state.data);
        for release in releases {
            store
                .install(&managed::InstallRequest {
                    runtime_id: "cnf-v124-amd",
                    release,
                    archive: &archive,
                    archive_name: "fixture.tar.gz",
                    upstream_sha256: Some(&sha),
                    reviewed_sha256: Some(&sha),
                    executable: "runtime.exe",
                    executable_sha256: Some(&executable),
                    contract: Some(&contract),
                    cancel: &cancel::CancelToken::new(),
                })
                .unwrap();
        }
        fs::remove_file(&archive).unwrap();
        state.refresh().unwrap();
        store
    }

    #[test]
    fn an_unresolved_journal_blocks_the_installations_it_may_affect() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let external = home.join("Games");
        write_import_fixture(&external, "imported-runtime", "Imported");
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&external, None).unwrap();
        let store = install_managed(&mut state, &["v1.2.4", "v1.2.3"]);
        let v124 = state
            .managed_installation("cnf-v124-amd", "v1.2.4")
            .unwrap();
        let v123_root = store.version_dir("cnf-v124-amd", "v1.2.3").unwrap();
        let v124_root = store.version_dir("cnf-v124-amd", "v1.2.4").unwrap();
        state
            .select_installation("cnf-v124-amd", &v123_root)
            .unwrap();

        // A removal of v1.2.4 whose rollback never ran.
        let transactions =
            transaction::TransactionStore::new(&state.data.join("transactions")).unwrap();
        let tx = transactions.begin("remove", Some(&v124)).unwrap();
        let open = tx.dir().to_path_buf();
        std::mem::forget(tx);

        let blocked = state
            .select_installation("cnf-v124-amd", &v124_root)
            .unwrap_err();
        assert!(blocked.contains("could not be recovered"), "{blocked}");
        // Any managed-store write is refused while it is unresolved.
        assert!(
            state
                .remove_managed_version("cnf-v124-amd", "v1.2.4")
                .unwrap_err()
                .contains("could not be recovered")
        );
        // An installation the journal does not name is still usable, and an
        // external installation is never affected.
        state
            .select_installation("cnf-v124-amd", &v123_root)
            .unwrap();
        let imported = state
            .registry
            .installations()
            .iter()
            .find(|runtime| runtime.id == "imported-runtime")
            .cloned()
            .unwrap();
        assert!(state.transaction_gate(&imported).is_ok());

        // An unreadable journal names nothing, so every managed installation
        // is affected, and it survives restart recovery with a notice.
        fs::remove_dir_all(&open).unwrap();
        let broken = state.data.join("transactions/op-2147483646-0-0-broken");
        fs::create_dir(&broken).unwrap();
        fs::write(broken.join("journal.json"), b"{not json").unwrap();
        drop(state);
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let notice = state.status.notice.clone().unwrap_or_default();
        assert!(notice.contains("could not be recovered"), "{notice}");
        assert!(
            state
                .select_installation("cnf-v124-amd", &v124_root)
                .is_err()
        );
        let active = state
            .registry
            .active()
            .into_iter()
            .find(|runtime| runtime.id == "cnf-v124-amd")
            .unwrap();
        assert!(state.transaction_gate(&active).is_err());
        state.prefs.selected = "cnf-v124-amd".into();
        assert!(
            state
                .launch(LaunchKind::Play)
                .unwrap_err()
                .contains("could not be recovered")
        );
        assert!(state.transaction_gate(&imported).is_ok());

        fs::remove_dir_all(&broken).unwrap();
        state
            .select_installation("cnf-v124-amd", &v124_root)
            .unwrap();
    }

    #[test]
    fn the_setup_payload_reports_persisted_identity_and_missing_installations() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let old = home.join("Old drive/Example");
        write_import_fixture(&old, "example-runtime", "Example");
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&old, None).unwrap();
        let original = state.active_installation("example-runtime").unwrap();
        drop(state);
        let moved = home.join("Moved example");
        fs::rename(&old, &moved).unwrap();
        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&moved, None).unwrap();

        let setup = state.setup_json().unwrap();
        assert_eq!(setup["detached"][0]["installationId"], original.as_str());
        let current = state.active_installation("example-runtime").unwrap();
        assert_ne!(current, original);
        state.relocate_installation(&original, &current).unwrap();

        // The contract carries the persisted identity, not one derived from
        // the new folder, so the frontend and mod management agree.
        let setup = state.setup_json().unwrap();
        assert!(setup["detached"].as_array().unwrap().is_empty());
        let runtime = setup["runtimes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|runtime| runtime["id"] == "example-runtime")
            .unwrap();
        assert_eq!(runtime["contract"]["installationId"], original.as_str());
        assert_eq!(
            runtime["contract"]["managedInstall"]["reason"],
            contract::MANAGED_INSTALL_DISABLED
        );
    }

    #[test]
    fn shared_descriptor_supports_multiple_installations() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let configured = home.join("Games");
        let second = home.join("second-install");
        fs::create_dir_all(&configured).unwrap();
        write_import_fixture(&configured, "multi-runtime", "Multi");
        write_import_fixture(&second, "multi-runtime", "Multi");
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
        )
        .unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        state.import_runtime(&configured, None).unwrap();
        state.import_runtime(&second, None).unwrap();

        let roots: Vec<_> = state
            .registry
            .installations()
            .iter()
            .filter(|runtime| runtime.id == "multi-runtime")
            .map(|runtime| runtime.root.clone())
            .collect();
        assert!(roots.contains(&configured), "{roots:?}");
        assert!(roots.contains(&second), "{roots:?}");
        let active = state
            .registry
            .active()
            .into_iter()
            .find(|runtime| runtime.id == "multi-runtime")
            .unwrap();
        assert_eq!(active.root, second);
    }

    #[test]
    fn conflicting_descriptor_is_rejected_without_side_effects() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let configured = home.join("Games");
        let external = home.join("external-fixture");
        fs::create_dir_all(&configured).unwrap();
        write_import_fixture(&external, "conflict-runtime", "New name");
        // A valid but different descriptor with the same id already exists.
        let existing = home.join("existing-fixture");
        let existing_bytes = write_import_fixture(&existing, "conflict-runtime", "Old name");
        fs::create_dir_all(home.join("config/runtimes")).unwrap();
        fs::write(
            home.join("config/runtimes/conflict-runtime.json"),
            existing_bytes,
        )
        .unwrap();
        let host = home.join("config/host.json");
        fs::write(
            &host,
            format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
        )
        .unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        // Capture the post-migration configuration; import must restore exactly
        // this state if it fails.
        let host_before = fs::read_to_string(&host).unwrap();
        let error = state.import_runtime(&external, None).unwrap_err();
        assert!(error.contains("different descriptor"), "{error}");
        assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
        assert!(!state.runtime_roots.iter().any(|root| root == &external));
    }

    #[test]
    fn failed_import_rolls_back_descriptor_and_root() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let configured = home.join("Games");
        let external = home.join("external-fixture");
        fs::create_dir_all(&configured).unwrap();
        write_import_fixture(&external, "rollback-runtime", "Rollback");
        fs::create_dir_all(home.join("config")).unwrap();
        let host = home.join("config/host.json");
        fs::write(
            &host,
            format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
        )
        .unwrap();

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        let host_before = fs::read_to_string(&host).unwrap();
        // Force discovery to fail after the descriptor write and root change.
        let registry = home.join("data/registry.json");
        fs::create_dir_all(&registry).unwrap();
        let error = state.import_runtime(&external, None).unwrap_err();
        assert!(!error.is_empty());
        assert!(!home.join("config/runtimes/rollback-runtime.json").exists());
        assert_eq!(fs::read_to_string(&host).unwrap(), host_before);
        assert!(!state.runtime_roots.iter().any(|root| root == &external));
    }

    /// Runs `import` with the injected fault enabled and returns the error.
    fn import_with_fault(state: &mut Engine, folder: &Path, descriptor: Option<&Path>) -> String {
        IMPORT_FAULT.with(|fault| fault.set(true));
        let result = state.import_runtime(folder, descriptor);
        IMPORT_FAULT.with(|fault| fault.set(false));
        result.unwrap_err()
    }

    #[test]
    fn interrupted_descriptor_import_restores_host_registry_and_pointer() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let configured = home.join("Games");
        let external = home.join("external-fixture");
        fs::create_dir_all(&configured).unwrap();
        write_import_fixture(&external, "pointer-runtime", "Pointer");
        fs::create_dir_all(home.join("config")).unwrap();
        let host = home.join("config/host.json");
        fs::write(
            &host,
            format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
        )
        .unwrap();
        let registry = home.join("data/registry.json");

        let mut state = test_engine(home, home.join("data"), false).unwrap();
        // Startup migration may normalise the file; compare against that state.
        let host_text = fs::read_to_string(&host).unwrap();
        // A pre-existing pointer for another runtime must survive untouched.
        fs::write(
            &registry,
            r#"{"version":3,"active":{"other":"other.0123456789abcdef"}}"#,
        )
        .unwrap();
        let registry_before = fs::read(&registry).unwrap();

        let error = import_with_fault(&mut state, &external, None);
        assert!(error.contains("injected"));
        assert!(!error.contains("could not be fully restored"), "{error}");
        assert_eq!(fs::read_to_string(&host).unwrap(), host_text);
        assert_eq!(fs::read(&registry).unwrap(), registry_before);
        assert!(!home.join("config/runtimes/pointer-runtime.json").exists());
        assert!(
            !state
                .registry
                .state()
                .active
                .contains_key("pointer-runtime")
        );
        assert!(!state.runtime_roots.iter().any(|root| root == &external));
    }

    #[test]
    fn interrupted_import_removes_a_pointer_file_that_did_not_exist() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let library = root.path().join("Library");
        let adapter = adapters::roster(false)
            .into_iter()
            .find(|adapter| !adapter.opt_in)
            .unwrap();
        install_layout(&library, &adapter);
        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        assert!(!root.path().join("data/registry.json").exists());

        let error = import_with_fault(&mut state, &library, None);
        assert!(error.contains("injected"));
        assert!(!root.path().join("data/registry.json").exists());
        assert!(!home.join("config/host.json").exists());
        assert!(state.registry.state().active.is_empty());
        // The same folder imports normally afterwards.
        assert_eq!(state.import_runtime(&library, None).unwrap(), adapter.id);
    }

    #[test]
    fn a_process_interruption_between_import_writes_is_recovered_on_start() {
        // The writes are host.json (1), the descriptor (2), installations.json
        // (4) and registry.json (3); a crash after each one is recovered.
        for crash in [1u8, 2, 4, 3] {
            let root = tempfile::tempdir().unwrap();
            let home = root.path().join("home");
            fs::create_dir_all(&home).unwrap();
            let configured = home.join("Games");
            let external = root.path().join("external-fixture");
            fs::create_dir_all(&configured).unwrap();
            write_import_fixture(&external, "crash-runtime", "Crash");
            fs::create_dir_all(home.join("config")).unwrap();
            let host = home.join("config/host.json");
            fs::write(
                &host,
                format!(r#"{{"runtimeRoots":["{}"]}}"#, configured.display()),
            )
            .unwrap();
            let data = root.path().join("data");
            let mut state = test_engine(&home, data.clone(), false).unwrap();
            // Startup migration may normalise the file; compare against that state.
            let host_before = fs::read_to_string(&host).unwrap();
            let registry = data.join("registry.json");
            let registry_before = fs::read(&registry).ok();
            let records = data.join(installations::INSTALLATIONS);
            let records_before = fs::read(&records).ok();

            IMPORT_CRASH.with(|fault| fault.set(crash));
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                state.import_runtime(&external, None)
            }));
            IMPORT_CRASH.with(|fault| fault.set(0));
            assert!(outcome.is_err(), "crash point {crash} did not interrupt");
            assert!(
                data.join(import_journal::DOCUMENT).is_file(),
                "crash point {crash} left no journal"
            );

            // Simulated process death: dropping the engine releases its locks.
            drop(state);
            let mut restarted = test_engine(&home, data.clone(), false).unwrap();
            let notice = restarted.status.notice.clone().unwrap_or_default();
            assert!(
                notice.contains("interrupted runtime import"),
                "crash point {crash}: {notice}"
            );
            assert_eq!(fs::read_to_string(&host).unwrap(), host_before, "{crash}");
            assert_eq!(fs::read(&registry).ok(), registry_before, "{crash}");
            assert_eq!(fs::read(&records).ok(), records_before, "{crash}");
            assert!(
                !home.join("config/runtimes/crash-runtime.json").exists(),
                "crash point {crash} left the descriptor"
            );
            assert!(
                !restarted
                    .registry
                    .state()
                    .active
                    .contains_key("crash-runtime")
            );
            assert!(!restarted.runtime_roots.iter().any(|root| root == &external));
            assert!(!data.join(import_journal::DOCUMENT).exists());
            // Recovery leaves the folder importable.
            assert_eq!(
                restarted.import_runtime(&external, None).unwrap(),
                "crash-runtime"
            );
        }
    }

    #[test]
    fn an_interrupted_layout_import_restores_the_installation_record_on_start() {
        for crash in [1u8, 4, 3] {
            let root = tempfile::tempdir().unwrap();
            let home = root.path().join("home");
            fs::create_dir_all(&home).unwrap();
            let library = root.path().join("Library");
            let adapter = adapters::roster(false)
                .into_iter()
                .find(|adapter| !adapter.opt_in)
                .unwrap();
            install_layout(&library, &adapter);
            let data = root.path().join("data");
            let mut state = test_engine(&home, data.clone(), false).unwrap();
            let records = data.join(installations::INSTALLATIONS);
            let records_before = fs::read(&records).ok();
            let registry_before = fs::read(data.join("registry.json")).ok();

            IMPORT_CRASH.with(|fault| fault.set(crash));
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                state.import_runtime(&library, None)
            }));
            IMPORT_CRASH.with(|fault| fault.set(0));
            assert!(outcome.is_err(), "crash point {crash} did not interrupt");
            if crash != 1 {
                assert_ne!(
                    fs::read(&records).ok(),
                    records_before,
                    "crash point {crash} wrote no installation record"
                );
            }

            drop(state);
            let restarted = test_engine(&home, data.clone(), false).unwrap();
            let notice = restarted.status.notice.clone().unwrap_or_default();
            assert!(notice.contains("interrupted runtime import"), "{notice}");
            assert!(!notice.contains("was not captured"), "{notice}");
            assert_eq!(fs::read(&records).ok(), records_before, "{crash}");
            assert_eq!(
                fs::read(data.join("registry.json")).ok(),
                registry_before,
                "{crash}"
            );
            assert!(!home.join("config/host.json").exists(), "{crash}");
        }
    }

    #[test]
    fn a_rollback_that_cannot_restore_says_which_file_needs_attention() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let mut state = test_engine(&home, root.path().join("data"), false).unwrap();
        let mut snapshot = state.import_snapshot();
        snapshot.registry = Some(Some(b"{\"version\":2}".to_vec()));
        let data = state.data.clone();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();
        let message = state.rollback_import(snapshot, false, "boom".into());
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(message.starts_with("boom."), "{message}");
        assert!(message.contains("could not be fully restored"), "{message}");
        assert!(message.contains("registry.json"), "{message}");
    }

    #[test]
    fn selected_runtime_and_graphics_persist_across_restart() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let mut state = test_engine(root.path(), data.clone(), true).unwrap();
        let id = state.prefs.selected.clone();
        assert_eq!(id, "mock");
        let mut settings = state.prefs.settings[&id].clone();
        settings.preset = Preset::Custom;
        settings.options.insert("display".into(), "windowed".into());
        state.save_settings(&id, settings.clone()).unwrap();
        // Invalid settings are rejected and do not replace the saved value.
        let mut invalid = settings.clone();
        invalid.mode = "does-not-exist".into();
        assert!(state.save_settings(&id, invalid).is_err());
        assert_eq!(state.prefs.settings[&id], settings);
        drop(state);

        let reopened = test_engine(root.path(), data, true).unwrap();
        assert_eq!(reopened.prefs.selected, id);
        assert_eq!(reopened.prefs.settings[&id], settings);
    }

    #[test]
    fn configured_runtime_root_replaces_the_home_games_default() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let runtime = home.join("srv/runtimes");
        fs::create_dir_all(runtime.join("cnf-eval/runtime")).unwrap();
        fs::write(
            runtime.join("cnf-eval/runtime/launch-cnf-v117.sh"),
            b"fixture",
        )
        .unwrap();
        let game = home.join("game-data");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(home.join("config")).unwrap();
        fs::create_dir_all(home.join("config")).unwrap();
        fs::write(
            home.join("config/host.json"),
            format!(
                r#"{{"runtimeRoots":["{}"],"gameDirectory":"{}"}}"#,
                runtime.display(),
                game.display()
            ),
        )
        .unwrap();
        let state = test_engine(home, home.join("data"), false).unwrap();
        assert_eq!(state.runtime_roots, vec![runtime.clone()]);
        assert_eq!(state.game_directory, game);
        assert!(
            state
                .adapters
                .iter()
                .any(|adapter| adapter.id == "cnf-v117-amd")
        );
    }

    #[test]
    fn mock_seeding_refuses_a_nested_link_into_runtime_data() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("mock");
        let runtime = root.path().join("Games/cnf-eval");
        fs::create_dir_all(&runtime).unwrap();
        let fixture = data.join("fixture");
        fs::create_dir_all(&fixture).unwrap();
        symlink(&runtime, fixture.join("cnf-eval")).unwrap();

        let result = test_engine(root.path(), data, true);
        assert!(result.is_err());
        assert_eq!(fs::read_dir(runtime).unwrap().count(), 0);
    }

    #[test]
    fn mock_data_root_cannot_be_created_under_games_through_an_alias() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let games = root.path().join("Games");
        fs::create_dir(&games).unwrap();
        let alias = root.path().join("alias");
        symlink(&games, &alias).unwrap();

        let result = test_engine(root.path(), alias.join("mock"), true);
        assert!(result.is_err());
        assert_eq!(fs::read_dir(games).unwrap().count(), 0);
    }

    #[test]
    fn mock_preferences_are_persisted_without_runtime_files() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        let state = test_engine(root.path(), app.clone(), true).unwrap();
        assert_eq!(state.prefs.selected, "mock");
        assert!(!root.path().join("Games").exists());
        assert_eq!(
            state.profile("mock").unwrap(),
            app.join("fixture/mock-saves")
        );
        assert!(test_engine(root.path(), app.clone(), true).is_err());
        drop(state);
        assert!(test_engine(root.path(), app, true).is_ok());
    }

    #[test]
    fn discovered_source_and_same_hash_from_unreviewed_commit_do_not_grant_trust() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("app");
        let mut state = test_engine(root.path(), data.clone(), true).unwrap();
        assert!(
            adapters::dev_discover_forks(&state.runtime_roots[0])
                .iter()
                .any(|item| item.name == "larp-amd")
        );
        assert!(state.select("larp-amd".into()).is_err());
        let wrong_revision = "0436029000000000000000000000000000000002";
        let family = adapters::Family::Mock;
        research::stage(family, wrong_revision, &data, &Tools::default()).unwrap();
        research::prepare(family, wrong_revision, &data).unwrap();
        let candidate = builder::build(
            family,
            wrong_revision,
            &data,
            &state.runtime_roots[0],
            &Tools::default(),
        )
        .unwrap();
        assert!(
            state
                .approve(family, wrong_revision, &candidate.sha256)
                .is_err()
        );
        assert_eq!(state.prefs.selected, "mock");
    }

    #[test]
    fn synthetic_build_requires_approval_and_remains_rollbackable() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("app");
        let mut state = test_engine(root.path(), data.clone(), true).unwrap();
        let rev = research::MOCK_REVISION;
        let family = adapters::Family::Mock;
        research::stage(family, rev, &data, &Tools::default()).unwrap();
        research::prepare(family, rev, &data).unwrap();
        let candidate = builder::build(
            family,
            rev,
            &data,
            &state.runtime_roots[0],
            &Tools::default(),
        )
        .unwrap();
        assert!(state.select("mock-candidate".into()).is_err());
        assert!(state.approve(family, rev, "wrong hash").is_err());
        state.approve(family, rev, &candidate.sha256).unwrap();
        assert_eq!(state.prefs.selected, "mock-candidate");
        let previous = state.prefs.previous.clone().unwrap();
        assert_eq!(previous, "mock");
        state.select(previous).unwrap();
        drop(state);
        let reopened = test_engine(root.path(), data, true).unwrap();
        assert_eq!(reopened.prefs.selected, "mock");
        assert!(reopened.adapter("mock-candidate").is_ok());
    }

    #[test]
    fn reviewed_wrapper_must_match_exact_content() {
        use sha2::{Digest, Sha256};
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("wrapper.sh");
        let code = b"#!/usr/bin/bash\nexit 0\n";
        fs::write(&script, code).unwrap();
        let expected = format!("{:x}", Sha256::digest(code));
        assert_eq!(adapters::reviewed_script(&script, &expected).unwrap(), code);
        fs::write(&script, b"#!/usr/bin/bash\nexit 1\n").unwrap();
        assert!(adapters::reviewed_script(&script, &expected).is_err());
    }
}
