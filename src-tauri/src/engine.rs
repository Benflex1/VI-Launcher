//! The launcher engine: runtime selection, installations, sessions and saves.
//! Commands in [`crate::commands`] lock it and call into these methods.

use crate::*;

/// What first-run setup found for the game folder the user chose.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FirstRun {
    pub(crate) game_directory: String,
    /// The game files a runtime requires were found.
    pub(crate) game_files_found: bool,
    /// The selected runtime, if any.
    pub(crate) runtime: Option<String>,
    /// The runtime was found near the game and imported now.
    pub(crate) imported: bool,
}

/// A backup with the installation it belongs to, when that is known.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupView {
    #[serde(flatten)]
    pub(crate) backup: storage::Backup,
    pub(crate) installation_id: Option<String>,
}

impl Engine {
    pub(crate) fn new(home: PathBuf, paths: AppPaths, mock: bool) -> Result<Self> {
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
        let migration = data_migration::run(&paths)?;
        let host = HostConfig::load(&paths.host_config())?;
        let config = paths.config;
        let data = paths.data;
        let tools = Tools::new(host.tools.clone()).with_own(needs::programs(&data));
        let gpus = gpu::enumerate();
        let gpu = gpu::select(&gpus, host.gpu.as_deref()).cloned();
        let gpu_notice = host.gpu.as_ref().filter(|_| gpu.is_none()).map(|wanted| {
            format!(
                "The configured GPU '{wanted}' was not found. GPU memory readings are unavailable."
            )
        });
        let startup_notice = match (migration.notice, gpu_notice) {
            (Some(migration), Some(gpu)) => Some(format!("{migration} {gpu}")),
            (Some(notice), None) | (None, Some(notice)) => Some(notice),
            (None, None) => None,
        };
        let execution = host.execution;
        let mut runtime_roots = host.runtime_roots(&home);
        let mut game_directory = host.game_directory(&home);
        storage::sweep_trash(&data.join("backups"));
        storage::sweep_backup_staging(&data);
        // Interrupted mod deployments and abandoned mod imports. Never fails
        // startup.
        mods::service::ModService::new(&data).startup();
        // An update that was stopped halfway, before the runtimes are looked for.
        runtime_kept::repair_all(&data);
        storage::sweep_session_temp(&data);
        if mock {
            let fixture = data.join("fixture");
            let save = fixture.join("mock-saves");
            storage::private_dir(&fixture).map_err(err)?;
            if !save.exists() {
                storage::private_dir(&save).map_err(err)?;
                fs::write(save.join("synthetic-slot.txt"), "Pierhead save fixture\n")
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
        let mut prefs = registry::State::load(&data.join(registry::STATE))?.preferences;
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
            capabilities: HostCapabilities::default(),
            proton: host.proton,
            execution,
            registry,
            adapters,
            prefs,
            active: None,
            external_at: Instant::now(),
            operation: Arc::new(AtomicBool::new(false)),
            ahead: Ahead::default(),
            after: After::default(),
            asked: None,
            leave: Leave::default(),
            cache_details: BTreeMap::new(),
            obstacle: None,
            failure: None,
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
        state.detect_capabilities();
        let rules = state.process_rules();
        state.status.external = session::external_conflict(state.mock, &rules).map(str::to_owned);
        state.recover_session();
        Ok(state)
    }

    /// Finds the session a previous launcher recorded (X08). A session that
    /// still runs is taken over, so Play shows it with Stop and cannot start
    /// a second one; one that ended meanwhile goes into the history.
    fn recover_session(&mut self) {
        let path = self.data.join(session::ACTIVE_SESSION);
        if fs::symlink_metadata(&path).is_err() {
            return;
        }
        let record: session::SessionRecord = match storage::json(&path) {
            Ok(record) => record,
            Err(_) => {
                let _ = fs::remove_file(&path);
                return;
            }
        };
        let game_process = self
            .adapters
            .iter()
            .find(|adapter| adapter.id == record.summary.runtime_id)
            .and_then(|adapter| adapter.game_process.clone());
        let mut ended = record.summary.clone();
        match Active::adopt(
            record,
            &self.tools,
            self.gpu.as_ref(),
            &self.data,
            self.mock,
            game_process,
        ) {
            Ok(Some(active)) => {
                self.status.active = Some(active.summary.clone());
                self.status.game_pid = active.game_pid();
                self.status.external = None;
                self.active = Some(active);
            }
            Ok(None) => {
                let _ = fs::remove_file(&path);
                ended.outcome = "Ended".into();
                ended.recovered = true;
                ended.explanation = Some(
                    "Pierhead closed during this session, and the session ended before the launcher started again, so how it ended is unknown.".into(),
                );
                if let Err(error) = self.remember_session(ended, telemetry::Trace::default()) {
                    self.status.notice = Some(error);
                }
            }
            // The record stays, so the next start tries again.
            Err(error) => {
                self.status.notice = Some(format!(
                    "A session from before Pierhead restarted may still be running, but it could not be taken over: {error}"
                ));
            }
        }
    }

    /// Writes what a restarted launcher needs to find the running session.
    fn record_session(&mut self) {
        let Some(record) = self.active.as_ref().and_then(Active::record) else {
            return;
        };
        if let Err(error) = storage::write_json(&self.data.join(session::ACTIVE_SESSION), &record) {
            self.status.notice = Some(format!(
                "Could not record the running session, so a launcher restart would not find it: {error}"
            ));
        }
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

    pub(crate) fn detect(
        runtime_roots: &[PathBuf],
        config: &Path,
        data: &Path,
        mock: bool,
        prefs: &mut Preferences,
        importing: Option<(&str, &Path)>,
    ) -> Result<(Vec<Runtime>, Registry)> {
        let path = data.join(registry::STATE);
        let mut state = registry::State::load(&path)?;
        // Importing a runtime that was removed takes that back.
        if let Some((id, folder)) = importing {
            state.removed.retain(|removed| {
                (removed.runtime_id.as_str(), removed.root.as_path()) != (id, folder)
            });
        }
        let found = if mock {
            let root = data.join("fixture");
            adapters::roster(true)
                .into_iter()
                .map(|adapter| Runtime::new(adapter, root.clone(), Trust::Official))
                .collect()
        } else {
            let mut descriptors: Vec<registry::Descriptor> = adapters::roster(false)
                .into_iter()
                .map(|adapter| registry::Descriptor {
                    adapter,
                    trust: Trust::Official,
                })
                .collect();
            descriptors.extend(registry::user_descriptors(config));
            registry::find(&descriptors, runtime_roots, &state.installations, importing)
        };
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
        let mut registry = Registry::new(found, state, &sources, path);
        let adapters = registry.active();
        // Settings belong to the active installation. An installation without
        // its own settings starts from the runtime's current ones.
        for adapter in &adapters {
            let current = prefs
                .settings
                .entry(adapter.id.clone())
                .or_insert_with(|| adapter.defaults());
            match registry.settings(adapter).cloned() {
                Some(mut saved) => {
                    adapter.reconcile_settings(&mut saved, false);
                    if adapter.validate(&saved).is_ok() {
                        *current = saved;
                    }
                }
                None => registry.seed_settings(adapter, current.clone()),
            }
        }
        // An import writes its records together with its selection.
        if importing.is_none() {
            registry.persist()?;
        }
        if !adapters.iter().any(|adapter| adapter.id == prefs.selected) {
            prefs.selected = adapters
                .iter()
                .find(|adapter| !adapter.opt_in)
                .map_or_else(String::new, |adapter| adapter.id.clone());
        }
        Ok((adapters, registry))
    }

    /// The game folder that is known without a search: the one in use, or the
    /// one PengVIn uses.
    pub(crate) fn known_game(&self, homes: &pengvin::Homes) -> Option<PathBuf> {
        std::iter::once(self.game_directory.clone())
            .chain(pengvin::game(homes, &self.home))
            .find(|folder| game_folder::inside(folder))
    }

    /// First run: the folder with the game, found by the search or chosen. The
    /// game directory is that folder or the nearest parent with the game. A
    /// runtime is taken from the configured folders when one is already
    /// known, otherwise looked for near the game and imported; it is selected
    /// and starts from the hardware recommendation. Nothing in either folder
    /// is executed or changed.
    pub(crate) fn first_run(&mut self, folder: &Path) -> Result<FirstRun> {
        if self.active.is_some() {
            return Err("Stop the session before changing the game folder".into());
        }
        if !folder.is_absolute() || !folder.is_dir() {
            return Err("Choose the folder that contains your game.".into());
        }
        let templates = adapters::roster(false);
        let found_game = game_folder::directory(folder, &templates);
        let game = match &found_game {
            Some(game) => game.clone(),
            None => fs::canonicalize(folder).map_err(err)?,
        };
        let config =
            HostConfig::set_game_directory(&self.config.join(crate::paths::HOST_CONFIG), &game)?;
        self.game_directory = config.game_directory(&self.home);

        let mut imported = None;
        if self.adapters.is_empty()
            && let Some(found) = layout::find_near(&game, &templates, Some(&self.home))
        {
            // Only the bundled reviewed layout that matched: a descriptor
            // lying near the game is never imported without being chosen.
            imported = Some(self.importing(|engine| {
                engine.register_import(&found.adapter_id, &found.root, None)
            })?);
        }
        let runtime = imported.clone().or_else(|| {
            self.adapters
                .iter()
                .find(|adapter| adapter.id == self.prefs.selected)
                .map(|adapter| adapter.id.clone())
        });
        if let Some(id) = &runtime {
            self.select(id.clone())?;
            if imported.is_some() {
                self.apply_recommendation(id)?;
            }
        }
        Ok(FirstRun {
            game_directory: self.game_directory.display().to_string(),
            game_files_found: found_game.is_some(),
            runtime,
            imported: imported.is_some(),
        })
    }

    /// Starts a runtime's settings from the hardware recommendation.
    fn apply_recommendation(&mut self, id: &str) -> Result<()> {
        let runtime = self.adapter(id)?.clone();
        let recommendation = recommend::recommend(&runtime.adapter, self.gpu.as_ref());
        use adapters::Preset;
        let settings = [
            Preset::Recommended,
            Preset::Quality,
            Preset::Balanced,
            Preset::Performance,
        ]
        .into_iter()
        .filter_map(|preset| runtime.named_settings(preset))
        .find(|settings| settings.mode == recommendation.mode_id)
        .unwrap_or_else(|| Settings {
            preset: Preset::Custom,
            mode: recommendation.mode_id.clone(),
            ..runtime.defaults()
        });
        if runtime.validate(&settings).is_err() {
            return Ok(());
        }
        self.save_settings(id, settings)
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
        self.register_import(&found.adapter_id, &found.root, None)
    }

    /// Discovers the imported installation and makes it active. Its record
    /// and the selection are one write of the state document, so an import
    /// either happened completely or not at all. The folder is not added to
    /// the configured runtime roots: its record keeps it known.
    ///
    /// `created` is a descriptor copy this import wrote, as its path and
    /// bytes. It is removed again when the import fails.
    pub(crate) fn register_import(
        &mut self,
        id: &str,
        folder: &Path,
        created: Option<(&Path, &[u8])>,
    ) -> Result<String> {
        let canonical = fs::canonicalize(folder)
            .map_err(|error| format!("Cannot resolve {}: {error}", folder.display()))?;
        // A folder that is already known keeps the spelling it is known by.
        let root = self
            .runtime_roots
            .iter()
            .chain(
                self.registry
                    .installations()
                    .iter()
                    .map(|runtime| &runtime.root),
            )
            .find(|root| fs::canonicalize(root).is_ok_and(|root| root == canonical))
            .cloned()
            .unwrap_or_else(|| folder.to_path_buf());
        let result = self.refresh_importing(Some((id, &root))).and_then(|()| {
            #[cfg(test)]
            if IMPORT_FAULT.with(|fault| fault.get()) {
                return Err("injected failure before the state was saved".into());
            }
            self.registry.select(id, &root)
        });
        if let Err(error) = result {
            if let Some((path, bytes)) = created
                && fs::read(path).is_ok_and(|existing| existing == bytes)
            {
                let _ = fs::remove_file(path);
            }
            // Memory returns to what is on disk.
            return Err(match self.refresh() {
                Ok(()) => error,
                Err(refresh) => {
                    format!("{error}. Reloading the launcher state also failed: {refresh}")
                }
            });
        }
        self.refresh()?;
        Ok(id.to_owned())
    }

    /// Imports an existing runtime folder in place and makes it active.
    ///
    /// A folder with a `vi-runtime.json` descriptor has the descriptor copied
    /// to the configuration; any other folder must match a bundled reviewed
    /// layout. The installation record and selection are saved in one write
    /// (see [`Engine::register_import`]); a descriptor copy this import made
    /// is removed again if that fails. Importing a second installation for an
    /// already-known runtime is supported when its descriptor bytes match; a
    /// different descriptor with the same id is rejected before any change.
    ///
    /// The import holds the operation lease. Its selection is reported to
    /// installation-change subscribers with `after_change(Activate)` only: the
    /// new installation has no identity to ask about before discovery.
    pub(crate) fn import_runtime(
        &mut self,
        folder: &Path,
        descriptor: Option<&Path>,
    ) -> Result<String> {
        self.importing(|engine| engine.import_runtime_locked(folder, descriptor))
    }

    /// Puts a downloaded runtime release in place (unless `staged` is `None`,
    /// when the newest release is already installed) and imports it as a
    /// user-supplied runtime. A descriptor with the same ID is replaced only
    /// when an earlier install wrote it.
    pub(crate) fn install_runtime(
        &mut self,
        entry: &runtime_list::Entry,
        release: &runtime_install::Release,
        staged: Option<runtime_install::Staged>,
    ) -> Result<String> {
        let existing = self
            .config
            .join("runtimes")
            .join(format!("{}.json", entry.id));
        let data = self.data.clone();
        let had = runtime_install::installed(&data, &entry.id)
            .filter(|_| staged.is_some())
            .map(|had| self.change_from(&entry.id, &had, false));
        let id = self.importing(|engine| {
            let previous = fs::read(&existing).ok();
            if previous.is_some() {
                let ours = descriptor_provenance(&existing)
                    .is_some_and(|text| runtime_install::ours(&text));
                if !ours {
                    return Err(format!(
                        "You already use a {} from a folder of your own. Remove it on the Runtimes page first. Nothing was installed.",
                        entry.name
                    ));
                }
            }
            let replaced = staged.is_some();
            let root = match staged {
                Some(staged) => runtime_install::place(&data, entry, release, staged)?,
                None => runtime_install::renew(&data, entry, release)?,
            };
            let fresh = fs::read(root.join(runtime_install::DESCRIPTOR)).map_err(err)?;
            if previous.is_some_and(|bytes| bytes != fresh) {
                fs::remove_file(&existing).map_err(err)?;
            }
            let id = engine.import_runtime_locked(&root, None)?;
            // The user confirmed they trust the project before its first
            // install and chose to update it since, so the package that is
            // now in place is trusted as it is: Play does not ask again.
            // A new package always replaces the earlier trust.
            if replaced {
                let runtime = engine.adapter(&id)?.clone();
                engine.registry.revoke(&runtime)?;
            }
            engine.trust_runtime(&id)?;
            Ok(id)
        })?;
        self.version_changed(&id, had);
        Ok(id)
    }

    /// The version `id` has now, to remember when it is exchanged.
    pub(crate) fn change_from(
        &self,
        id: &str,
        had: &runtime_install::Installed,
        back: bool,
    ) -> runtime_versions::Change {
        let trusted = self
            .adapter(id)
            .ok()
            .and_then(|runtime| self.registry.accepted(runtime))
            .map(|accepted| accepted.sha256.clone());
        runtime_versions::Change {
            at: storage::now(),
            from: runtime_versions::key(had),
            trusted,
            back,
        }
    }

    /// After the version of a runtime was exchanged: what failed before says
    /// nothing any more.
    pub(crate) fn version_changed(&mut self, id: &str, change: Option<runtime_versions::Change>) {
        self.obstacle = None;
        self.failure.take_if(|failure| failure.runtime == id);
        if let Some(change) = change
            && let Err(error) = runtime_versions::changed(&self.data, id, change)
        {
            self.status.notice = Some(error);
        }
    }

    /// The version a runtime can go back to: the one its last update replaced.
    pub(crate) fn kept_version(&self, id: &str) -> Option<runtime_install::Installed> {
        let root = &self.adapter(id).ok()?.root;
        if *root == runtime_install::root(&self.data, id) {
            return runtime_kept::kept(&self.data, id);
        }
        let homes = pengvin::Homes::of_user(&self.home);
        (self.runtime_of_pengvin(&homes)? == id)
            .then(|| pengvin_build::kept(&homes).map(Into::into))?
    }

    /// Exchanges a runtime's version with the one before it, and returns that
    /// one. Saves, settings and caches stay. It is trusted without a question
    /// only when its program is still the one the user trusted. `back` says that
    /// the user is leaving the present version, not getting an update.
    pub(crate) fn exchange_version(&mut self, id: &str, back: bool) -> Result<String> {
        if self.mock {
            return Err("Runtime installs are disabled in synthetic mode.".into());
        }
        if self.active.is_some() {
            return Err("Stop the session before changing the version".into());
        }
        let kept = self
            .kept_version(id)
            .ok_or("There is no previous version of this runtime to go back to.")?;
        let trusted = runtime_versions::trusted_before(&self.data, id, &kept);
        let homes = pengvin::Homes::of_user(&self.home);
        let own = self.adapter(id)?.root != runtime_install::root(&self.data, id);
        let had = if own {
            pengvin_build::installed(&homes).map(Into::into)
        } else {
            runtime_install::installed(&self.data, id)
        };
        let change = had.map(|had| self.change_from(id, &had, back));
        if own {
            {
                let _lease = self.exclusive()?;
                pengvin_build::go_back(&homes)?;
            }
            self.refresh_pengvin(&homes)?;
            self.refresh()?;
        } else {
            let descriptor = self.config.join("runtimes").join(format!("{id}.json"));
            let data = self.data.clone();
            self.importing(|engine| {
                let present = fs::read_to_string(&descriptor).ok();
                let root = runtime_kept::go_back(&data, id)?;
                if descriptor_provenance(&descriptor)
                    .is_some_and(|text| runtime_install::ours(&text))
                {
                    fs::remove_file(&descriptor).map_err(err)?;
                }
                let imported = engine.import_runtime_locked(&root, None);
                if imported.is_err()
                    && runtime_kept::go_back(&data, id).is_ok()
                    && let Some(present) = present
                {
                    storage::write_text(&descriptor, &present).map_err(err)?;
                    engine.refresh()?;
                }
                imported
            })?;
        }
        let runtime = self.adapter(id)?.clone();
        let program = adapters::hash_file(&runtime.path(&runtime.binary)).ok();
        self.registry.revoke(&runtime)?;
        if program.is_some() && program == trusted {
            self.trust_runtime(id)?;
        }
        self.version_changed(id, change);
        Ok(kept.tag)
    }

    /// Deletes everything of an installed runtime: its folder (the package,
    /// saves, settings, Proton prefix, caches and logs), the descriptor an
    /// install wrote, its trust, its installation records and its mod profiles.
    /// Save backups stay on the Saves page. A descriptor with the same ID that
    /// the user imported is left alone.
    pub(crate) fn delete_runtime(&mut self, id: &str) -> Result<()> {
        if self.active.is_some() {
            return Err("Stop the session before deleting a runtime".into());
        }
        let _lease = self.exclusive()?;
        let descriptor = self.config.join("runtimes").join(format!("{id}.json"));
        let ours = storage::json::<serde_json::Value>(&descriptor)
            .ok()
            .and_then(|value| {
                let provenance = value["provenance"].as_str()?;
                Some(runtime_install::ours(provenance) || pengvin::ours(provenance))
            })
            .unwrap_or(false);
        let here: Vec<_> = self
            .registry
            .installations()
            .iter()
            .filter(|runtime| runtime.id == id)
            .map(Runtime::installation_id)
            .collect();
        for installation in &here {
            self.before_installation_change(
                installation,
                mod_contract::InstallationChange::Remove,
            )?;
        }
        runtime_install::remove(&self.data, id)?;
        runtime_versions::forget(&self.data, id);
        if ours {
            fs::remove_file(&descriptor).map_err(err)?;
        }
        self.registry.forget(id)?;
        self.refresh()?;
        let records: Vec<_> = self
            .registry
            .detached()
            .into_iter()
            .filter(|item| item.runtime_id == id)
            .map(|item| item.installation_id)
            .collect();
        for id in records {
            // Another copy that was missing before keeps its mod profiles, and
            // then its record too.
            let change = if here.contains(&id) {
                mod_contract::InstallationChange::Remove
            } else {
                mod_contract::InstallationChange::Forget
            };
            if self.before_installation_change(&id, change).is_ok() {
                self.registry.forget_installation(&id)?;
                self.after_installation_change(&id, &id, change);
            }
        }
        self.refresh()
    }

    /// Brings the generated wrapper and descriptor of every installed
    /// runtime up to this launcher's version, without a download, so new
    /// settings and fixes reach installs whose project can no longer be
    /// fetched. Each copy keeps the list entry it was installed from: a changed
    /// list takes effect with an update, never by itself. Only an install whose
    /// executable and wrapper are still the ones the user trusted is refreshed;
    /// anything else is left for the user to review on Play. Returns the runtimes refreshed and the problems met.
    pub(crate) fn refresh_installed_runtimes(&mut self) -> (Vec<String>, Vec<String>) {
        let (mut refreshed, mut problems) = (vec![], vec![]);
        if self.mock || self.active.is_some() {
            return (refreshed, problems);
        }
        for id in runtime_install::installed_ids(&self.data) {
            let (Some(installed), Some(entry)) = (
                runtime_install::installed(&self.data, &id),
                runtime_install::installed_entry(&self.data, &id),
            ) else {
                continue;
            };
            let root = runtime_install::root(&self.data, &id);
            let release = installed.release();
            if runtime_install::launch_files_current(&root, &entry, &release) {
                continue;
            }
            let Some(runtime) = self
                .adapters
                .iter()
                .find(|runtime| runtime.id == id && runtime.root == root)
            else {
                continue;
            };
            let Some(accepted) = self.registry.accepted(runtime) else {
                continue;
            };
            let unchanged = |path: &Path, digest: Option<&str>| {
                digest.is_some_and(|digest| {
                    adapters::hash_file(path).is_ok_and(|now| now.eq_ignore_ascii_case(digest))
                })
            };
            if !unchanged(&runtime.path(&runtime.binary), Some(&accepted.sha256))
                || !unchanged(
                    &runtime.path(&runtime.wrapper),
                    accepted.wrapper_sha256.as_deref(),
                )
            {
                continue;
            }
            match self.install_runtime(&entry, &release, None) {
                Ok(_) => refreshed.push(entry.name),
                Err(error) => problems.push(format!("{}: {error}", entry.name)),
            }
        }
        (refreshed, problems)
    }

    /// PengVIn's own installation, when there is one and no runtime uses its
    /// folder yet.
    pub(crate) fn found_pengvin(&self, homes: &pengvin::Homes) -> Option<Result<pengvin::Found>> {
        if self.mock {
            return None;
        }
        let used = |root: &Path| {
            self.adapters
                .iter()
                .any(|runtime| storage::canonical_or_given(&runtime.root) == root)
        };
        pengvin::find(homes).filter(|found| !found.as_ref().is_ok_and(|found| used(&found.root)))
    }

    /// Uses PengVIn's own installation as a runtime and selects it. Called
    /// after the user confirmed the safety warning, so it is trusted as it is
    /// now. Only the launcher's own descriptor is written.
    pub(crate) fn use_pengvin(&mut self, homes: &pengvin::Homes) -> Result<String> {
        let found = pengvin::find(homes)
            .ok_or("PengVIn was not found any more. Nothing was changed.")??;
        let descriptors = self.config.join("runtimes");
        let known = descriptors.join(format!("{}.json", pengvin::ID));
        let data = self.data.clone();
        self.importing(|engine| {
            // One written here earlier is replaced; any other is refused below.
            if descriptor_provenance(&known).is_some_and(|text| pengvin::ours(&text)) {
                fs::remove_file(&known).map_err(err)?;
            }
            let staged = tempfile::tempdir_in(&data).map_err(err)?;
            let descriptor = staged.path().join("vi-runtime.json");
            storage::write_json(&descriptor, &pengvin::descriptor(&found)).map_err(err)?;
            let id = engine.import_runtime_locked(&found.root, Some(&descriptor))?;
            engine.trust_runtime(&id)?;
            Ok(id)
        })
    }

    /// The runtime that uses PengVIn's own installation, if any. Usually the one
    /// [`Self::use_pengvin`] made.
    pub(crate) fn runtime_of_pengvin(&self, homes: &pengvin::Homes) -> Option<String> {
        let folder = storage::canonical_or_given(&homes.folder());
        self.adapters
            .iter()
            .find(|runtime| storage::canonical_or_given(&runtime.root) == folder)
            .map(|runtime| runtime.id.clone())
    }

    /// Whether a PengVIn could be used once it is installed, asked before it is
    /// built.
    pub(crate) fn ready_for_pengvin(&self, homes: &pengvin::Homes) -> Result<()> {
        if let Some(problem) = pengvin::problem(homes) {
            return Err(problem);
        }
        let descriptor = self.config.join("runtimes/pengvin.json");
        let theirs = descriptor.exists()
            && !descriptor_provenance(&descriptor).is_some_and(|text| pengvin::ours(&text));
        if theirs && self.runtime_of_pengvin(homes).is_none() {
            return Err(format!(
                "{} is a runtime you added yourself under the same ID. Rename its ID first.",
                descriptor.display()
            ));
        }
        Ok(())
    }

    /// Uses the PengVIn just installed or updated, and trusts it as it is now:
    /// the user asked for it.
    pub(crate) fn pengvin_installed(&mut self, homes: &pengvin::Homes) -> Result<String> {
        self.refresh_pengvin(homes)?;
        match self.runtime_of_pengvin(homes) {
            Some(id) => self.trust_runtime(&id).map(|()| id),
            None => self.use_pengvin(homes),
        }
    }

    /// Deletes PengVIn's program with its menu entries, and the launcher's
    /// descriptor. Saves, settings, mods and photos stay.
    pub(crate) fn delete_pengvin(&mut self, homes: &pengvin::Homes) -> Result<()> {
        // First, because it refuses during a session. When the program cannot
        // be deleted after that, it is offered again as one that is there.
        self.delete_runtime(pengvin::ID)?;
        pengvin_build::remove(homes)
    }

    /// Follows a changed PengVIn: another profile picked in its launcher, or a
    /// newer wrapper of this launcher. A program that changed is not accepted
    /// here; Play asks about it. Returns whether the descriptor changed.
    pub(crate) fn refresh_pengvin(&mut self, homes: &pengvin::Homes) -> Result<bool> {
        if self.mock || self.active.is_some() {
            return Ok(false);
        }
        let known = self
            .config
            .join("runtimes")
            .join(format!("{}.json", pengvin::ID));
        let Some(Ok(found)) = pengvin::find(homes) else {
            return Ok(false);
        };
        let Some(runtime) = self
            .adapters
            .iter()
            .find(|runtime| {
                runtime.id == pengvin::ID
                    && runtime.trust == Trust::User
                    && pengvin::ours(&runtime.provenance)
                    && storage::canonical_or_given(&runtime.root) == found.root
            })
            .cloned()
        else {
            return Ok(false);
        };
        let fresh = pengvin::descriptor(&found);
        if storage::json::<serde_json::Value>(&known).is_ok_and(|now| now == fresh) {
            return Ok(false);
        }
        // Only the wrapper the user trusted may be replaced by a trusted one.
        let accepted = self.registry.accepted(&runtime).and_then(|accepted| {
            let trusted = accepted.wrapper_sha256.is_some()
                && accepted.wrapper_sha256 == runtime.wrapper_digest(&runtime.root);
            trusted.then(|| accepted.sha256.clone())
        });
        storage::write_json(&known, &fresh).map_err(err)?;
        self.refresh()?;
        if let Some(program) = accepted {
            let runtime = self.adapter(pengvin::ID)?.clone();
            let wrapper = runtime.wrapper_digest(&runtime.root);
            self.registry.accept(&runtime, &program, wrapper)?;
        }
        Ok(true)
    }

    /// Runs one import under the operation lease and reports the selection.
    pub(crate) fn importing(
        &mut self,
        import: impl FnOnce(&mut Self) -> Result<String>,
    ) -> Result<String> {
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
        let id = import(self)?;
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
                "The runtime descriptor uses manifest schema {}; this launcher supports up to {}. Update Pierhead. Nothing was changed.",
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
                        "Another runtime with the ID {} is already in Pierhead, with a different descriptor. Remove it on the Runtimes page first. Its descriptor is {}.",
                        adapter.id,
                        destination.display()
                    ));
                }
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(err(error)),
        };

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
        let created = (!shared).then_some((destination.as_path(), bytes.as_slice()));
        self.register_import(&adapter.id, folder, created)
    }

    pub(crate) fn refresh(&mut self) -> Result<()> {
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

    pub(crate) fn adapter(&self, id: &str) -> Result<&Runtime> {
        self.adapters
            .iter()
            .find(|adapter| adapter.id == id)
            .ok_or("Unknown runtime".into())
    }

    /// Builds the integrity acceptance for a runtime. Official reviewed
    /// runtimes never allow a changed wrapper; legacy/user runtimes may use a
    /// wrapper digest the user explicitly accepted.
    pub(crate) fn acceptance(&self, runtime: &Runtime) -> registry::Acceptance<'_> {
        let accepted = self.registry.accepted(runtime);
        registry::Acceptance {
            exe_digest: accepted.map(|item| item.sha256.as_str()),
            wrapper_digest: accepted.and_then(|item| item.wrapper_sha256.as_deref()),
            allow_wrapper_change: !matches!(runtime.trust, Trust::Official),
        }
    }

    /// A runtime for a page, with everything that keeps it from starting: a
    /// wrapper that starts another folder shows here, not only at Play.
    pub(crate) fn view<'a>(&self, runtime: &'a Runtime) -> adapters::RuntimeView<'a> {
        let acceptance = self.acceptance(runtime);
        let mut view = runtime.view(&runtime.root, &acceptance);
        if !self.mock && view.launch_issue.is_none() {
            view.launch_issue = runtime
                .wrapper_bytes(&runtime.root, &acceptance)
                .and_then(|code| {
                    session::starts_installation(
                        runtime.launch_root.as_ref(),
                        !acceptance.allow_wrapper_change,
                        &code,
                        &runtime.root,
                        &self.home,
                    )
                })
                .err();
        }
        view
    }

    pub(crate) fn profile(&self, id: &str) -> Result<PathBuf> {
        let adapter = self.profile_owner(id)?;
        storage::checked_dir(&adapter.root, Path::new(&adapter.save_path)).map_err(err)
    }

    /// The folder a backup or restore of save profile `id` works on: a
    /// vanilla save profile, or the modded saves of one mod profile.
    pub(crate) fn save_dir(&self, id: &str) -> Result<PathBuf> {
        self.profile(id).or_else(|error| {
            self.modded_saves()
                .into_iter()
                .find(|saves| saves.id == id)
                .map(|saves| saves.path)
                .ok_or(error)
        })
    }

    /// The modded save folders that exist for active installations with
    /// verified mod support. Each is the save profile its backups use,
    /// `<contract profile>-<mod profile>`
    /// (see `ModdedState::backup_profile`).
    pub(crate) fn modded_saves(&self) -> Vec<ModdedSaves<'_>> {
        let mut found = vec![];
        for runtime in &self.adapters {
            let support = self.mod_support(runtime);
            let Some(contract) = support.contract() else {
                continue;
            };
            let state = &contract.modded.state;
            let base = self
                .data
                .join(mods::deploy::MOD_STATE)
                .join(runtime.installation_id().as_str());
            let Ok(entries) = fs::read_dir(&base) else {
                continue;
            };
            for entry in entries.flatten() {
                let Some(mod_profile) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let Ok(id) = state.backup_profile(&mod_profile) else {
                    continue;
                };
                let saves = state
                    .bindings(&entry.path())
                    .into_iter()
                    .find(|binding| binding.slot.kind == mod_contract::StateKind::Saves);
                let Some(relative) = saves
                    .as_ref()
                    .and_then(|binding| binding.source.strip_prefix(&base).ok())
                else {
                    continue;
                };
                // Real directories only: a link never redirects a restore.
                if let Ok(path) = storage::checked_dir(&base, relative) {
                    found.push(ModdedSaves {
                        id,
                        path,
                        runtime,
                        mod_profile,
                    });
                }
            }
        }
        found
    }

    /// Every backup, with the installation it belongs to. Several
    /// installations can share one save profile name.
    pub(crate) fn backup_views(&self) -> Vec<BackupView> {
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
    pub(crate) fn profile_owner(&self, id: &str) -> Result<&Runtime> {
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
    pub(crate) fn restore_moves(&self, id: &str, backup: &str) -> Result<Vec<(PathBuf, PathBuf)>> {
        let modded = self.modded_saves();
        let target = match self.profile_owner(id) {
            Ok(owner) => owner.installation.as_ref(),
            Err(error) => modded
                .iter()
                .find(|saves| saves.id == id)
                .ok_or(error)?
                .runtime
                .installation
                .as_ref(),
        };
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

    pub(crate) fn tick(&mut self) {
        if let Some(failure) = self.after.failure() {
            self.status.notice = Some(failure);
        }
        let mut saves = None;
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
            if !finished && active.scope_changed() {
                self.record_session();
            }
            if finished {
                let _ = fs::remove_file(self.data.join(session::ACTIVE_SESSION));
                self.holds = None;
                self.cache_details.clear();
                let mut active = self.active.take().unwrap();
                saves = active.saves.take();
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
                self.leave = self
                    .leave
                    .after(active.summary.kind, &active.summary.outcome);
                if active.summary.kind.gameplay()
                    && let Some(reason) = &active.summary.explanation
                {
                    self.failure = Some(Failure {
                        runtime: active.summary.runtime_id.clone(),
                        reason: reason.clone(),
                        session: Some(active.summary.id.clone()),
                        mods: self.suspects(&active.summary),
                        previous: self.way_out(&active.summary.runtime_id),
                    });
                }
                let trace = active.take_trace();
                let logs = active.events();
                self.notifications
                    .extend(session_notification(&active.summary));
                if let Err(error) = self.remember_session_with_log(active.summary, trace, &logs) {
                    self.status.notice = Some(error);
                }
            }
        } else if self.external_at.elapsed() >= Duration::from_secs(5)
            // An operation of this launcher holds the same lock.
            && !self.operation.load(Ordering::Acquire)
        {
            let rules = self.process_rules();
            self.status.external = session::external_conflict(self.mock, &rules).map(str::to_owned);
            self.external_at = Instant::now();
        }
        if let Some(saves) = saves
            && self.prefs.backup_after.unwrap_or(false)
        {
            self.back_up_after(saves);
        }
    }

    /// True once, when a launcher that a shortcut started is done.
    pub(crate) fn leaves(&mut self) -> bool {
        let done = self.leave == Leave::Now && !self.operation.load(Ordering::Acquire);
        if done {
            self.leave = Leave::No;
        }
        done
    }

    pub(crate) fn shortcuts(&self) -> Shortcuts {
        Shortcuts::new(
            &self.home,
            &pengvin::Homes::of_user(&self.home),
            launcher_install::program(&self.tools),
        )
    }

    /// Brings the shortcuts in line with the runtimes there are now. It reads
    /// files only, so it can run on its own.
    pub(crate) fn refresh_shortcuts(&self) -> impl FnOnce() + Send + use<> {
        let shortcuts = self.shortcuts();
        let mut states: BTreeMap<_, _> = self
            .registry
            .detached()
            .into_iter()
            .map(|gone| (gone.runtime_id, shortcuts::State::Away))
            .collect();
        for runtime in &self.adapters {
            let here = shortcuts::State::Here(runtime.name.clone());
            states.insert(runtime.id.clone(), here);
        }
        move || {
            shortcuts.refresh(|id| states.get(id).cloned().unwrap_or(shortcuts::State::Gone));
        }
    }

    /// Backs up what a session that just ended saved.
    pub(crate) fn back_up_after(&mut self, saves: session::Saves) {
        let failed = |error: String| format!("Your saves were not backed up: {error}");
        let lease = match self.exclusive() {
            Ok(lease) => lease,
            Err(error) => {
                self.status.notice = Some(failed(error));
                return;
            }
        };
        let data = self.data.clone();
        let limit = self.prefs.snapshot_limit() as usize;
        self.after.run(move || {
            let _lease = lease;
            match saves.back_up(&data, storage::AFTER_SESSION) {
                Ok(()) => {}
                // It ended before it made its save folder.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(failed(err(error))),
            }
            storage::prune_automatic(&data, &saves.profile, limit)
                .map(|_| ())
                .map_err(|error| format!("Could not remove old backups: {error}"))
        });
    }

    pub(crate) fn remember_session_with_log(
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

    pub(crate) fn remember_session(
        &mut self,
        mut summary: Summary,
        trace: telemetry::Trace,
    ) -> Result<()> {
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

    /// The version to go back to after a failed start, if the present one is
    /// the likely reason.
    fn way_out(&self, id: &str) -> Option<String> {
        let kept = self.kept_version(id).filter(|_| !self.mock)?;
        runtime_versions::is_way_out(&self.data, id, &kept, &self.status.history)
            .then_some(kept.tag)
    }

    /// The mods of a failed session, and which of them may be the reason.
    fn suspects(&self, failed: &Summary) -> Option<(LoadedMods, Suspects)> {
        let mods = failed.mods.clone()?;
        let support = self.mod_support(self.adapter(&failed.runtime_id).ok()?);
        let suspects = mods::service::ModService::new(&self.data).suspects(
            &mods,
            &self.status.history,
            support.contract(),
        );
        Some((mods, suspects))
    }

    /// Takes the mod changes back that Play named after a failed session.
    pub(crate) fn take_mods_back(&mut self) -> Result<()> {
        let (mods, suspects) = self
            .failure
            .as_ref()
            .filter(|failure| failure.runtime == self.prefs.selected)
            .and_then(|failure| failure.mods.as_ref())
            .filter(|(_, suspects)| suspects.undo.is_some())
            .ok_or("There are no mod changes to take back")?;
        let support = self.mod_support(self.adapter(&self.prefs.selected)?);
        let contract = support
            .contract()
            .ok_or(mod_contract::MODDED_LAUNCH_UNAVAILABLE)?;
        let _lease = self.exclusive()?;
        mods::service::ModService::new(&self.data).take_back(
            mods,
            suspects,
            contract,
            storage::now(),
        )
    }

    /// What Play shows now. `installing` is the install that runs, if any.
    pub(crate) fn play_state(&mut self, installing: Option<Progress>) -> PlayState {
        if let Some(active) = &mut self.active {
            let playing = active.playing();
            return PlayState::of_session(&active.summary, playing);
        }
        if let Some(progress) = installing.filter(|progress| progress.id == self.prefs.selected) {
            return PlayState::setting_up(progress);
        }
        if let Some(reason) = &self.status.external {
            return PlayState::Blocked {
                reason: reason.clone(),
                fix: None,
            };
        }
        if let Some(obstacle) = self.obstacle() {
            return obstacle;
        }
        match &self.failure {
            Some(failure) if failure.runtime == self.prefs.selected => PlayState::Failed {
                reason: failure.reason.clone(),
                session: failure.session.clone(),
                mods: failure.mods.as_ref().map(|(_, mods)| mods.clone()),
                previous: failure.previous.clone(),
            },
            _ => PlayState::Ready,
        }
    }

    /// What keeps the selected runtime from starting, at most 15 seconds old.
    /// The page has it looked at again after everything it changes.
    fn obstacle(&mut self) -> Option<PlayState> {
        if let Some((at, runtime, obstacle)) = &self.obstacle
            && at.elapsed() < Duration::from_secs(15)
            && *runtime == self.prefs.selected
        {
            return obstacle.clone();
        }
        let obstacle = self.look_for_obstacles();
        self.obstacle = Some((
            Instant::now(),
            self.prefs.selected.clone(),
            obstacle.clone(),
        ));
        obstacle
    }

    pub(crate) fn look_for_obstacles(&self) -> Option<PlayState> {
        let Ok(adapter) = self.adapter(&self.prefs.selected) else {
            return Some(PlayState::Blocked {
                reason: "No runtime is chosen yet.".into(),
                fix: Some(Fix::Runtimes),
            });
        };
        if self.mock {
            return None;
        }
        let view = self.view(adapter);
        let changed = view.needs_acceptance || view.wrapper_changed;
        let kind = self.kind_of(&adapter.id);
        let mut game_files = preflight::lacking_game_files(adapter, &self.game_directory);
        // The scripts of these runtimes look for the game themselves, so their
        // descriptors name no files.
        if game_files.is_empty() && kind.is_some() && !game_folder::inside(&self.game_directory) {
            game_files.push(game_folder::PROGRAM.into());
        }
        Obstacles {
            name: &adapter.name,
            unusable: view.launch_issue.filter(|_| !changed),
            game_files,
            missing: kind
                .and_then(|(kind, root)| self.computer().missing(kind, needs::Step::Play(&root))),
            capabilities: execution::lacks(
                self.execution,
                &adapter.name,
                &adapter.requires,
                &self.capabilities,
            ),
            changed,
        }
        .first()
    }

    /// Starts a session for Play, which shows how it goes and can cancel it.
    pub(crate) fn play(
        &mut self,
        kind: LaunchKind,
        session: SessionKind,
        start: Start,
    ) -> Result<()> {
        if self.active.is_some() {
            return Err("A launcher session is already running".into());
        }
        let runtime = self.prefs.selected.clone();
        if runtime_install::progress().is_some_and(|progress| progress.id == runtime) {
            return Err("The runtime is being set up. Play when that is done.".into());
        }
        self.failure = None;
        self.obstacle = None;
        let result = self.start(kind, session, &start);
        if start.end() {
            return self.active.as_mut().map_or(Ok(()), Active::stop);
        }
        if let Err(reason) = &result
            && kind.gameplay()
        {
            self.failure = Some(Failure {
                reason: reason.clone(),
                session: None,
                mods: None,
                previous: self.way_out(&runtime),
                runtime,
            });
        }
        result
    }

    pub(crate) fn launch(&mut self, kind: LaunchKind) -> Result<()> {
        self.launch_session(kind, SessionKind::Vanilla)
    }

    /// A start that nobody watches.
    pub(crate) fn launch_session(&mut self, kind: LaunchKind, session: SessionKind) -> Result<()> {
        self.start(kind, session, &Start::alone())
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
    /// a verified contract is refused whatever mod management reports. The
    /// active profile is then prepared under the operation lease; a failure
    /// stops the launch rather than starting vanilla.
    fn authorize_modded(
        &self,
        runtime: &Runtime,
        start: &Start,
    ) -> Result<mod_contract::AuthorizedModLaunch> {
        let support = self.mod_support(runtime);
        let Some(contract) = support.contract() else {
            return Err(mod_contract::MODDED_LAUNCH_UNAVAILABLE.into());
        };
        let installation = runtime.installation_id();
        let contribution = self
            .launch_contribution()
            .ok_or(mod_contract::MODDED_LAUNCH_UNAVAILABLE)?;
        self.ahead.finish(start.token())?;
        let _lease = self.exclusive()?;
        contribution.prepare(&installation, contract, storage::now(), start.token())?;
        let launch = contribution.for_launch(&installation)?;
        let mut authorized = launch
            .authorize(
                &installation,
                &support,
                &self.data.join("mods").join("deploy"),
                &self.data.join("mod-state"),
            )?
            .ok_or(mods::service::NO_MODS_ENABLED)?;
        authorized.folder = contribution.folder(&launch, contract, &authorized.state_root)?;
        authorized.loaded = contribution.loaded(&launch);
        Ok(authorized)
    }

    /// The runtime's reviewed mod support, as its runtime contract reports it.
    pub(crate) fn mod_support(&self, runtime: &Runtime) -> mod_contract::ModSupport {
        #[cfg(test)]
        if let Some(support) = &self.mod_support {
            return support.clone();
        }
        contract::RuntimeContract::of(runtime).capabilities.mods
    }

    fn start(&mut self, kind: LaunchKind, session: SessionKind, start: &Start) -> Result<()> {
        self.tick();
        if kind == LaunchKind::Benchmark {
            // Research benchmarks are developer tooling; saved benchmark
            // results are already hidden from release builds.
            require_dev(self)?;
        }
        if self.active.is_some() {
            return Err("A launcher session is already running".into());
        }
        self.after.wait();
        let adapter = self.adapter(&self.prefs.selected)?;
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
                start.phase("Preparing your mods")?;
                Some(self.authorize_modded(adapter, start)?)
            }
        };
        let profile = modded
            .as_ref()
            .map_or_else(|| adapter.profile.clone(), |m| m.backup_profile.clone());
        let processes = self.process_rules();
        let proton = self
            .kind_of(&adapter.id)
            .and_then(|(kind, _)| self.computer().ready(kind));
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
            proton: proton.as_deref(),
            start,
            modded: modded.as_ref(),
        };
        let mut active = Active::spawn(adapter, settings, kind, context)?;
        let mut problems = vec![];
        if kind.gameplay() && !self.mock {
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
        self.record_session();
        Ok(())
    }

    /// What decides which needs of a runtime this computer meets.
    pub(crate) fn computer(&self) -> needs::Computer {
        needs::Computer {
            tools: self.tools.clone(),
            home: self.home.clone(),
            cargo: build_tools::cargo_home(&self.home),
            data: self.data.clone(),
            system: packages::System::current(),
            nvidia: self
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.vendor == gpu::GpuVendor::Nvidia),
            chosen: self.proton.clone(),
            shared: needs::SHARED_PROTONS.into(),
        }
    }

    /// The kind and folder of a runtime the launcher installed and knows the
    /// needs of.
    pub(crate) fn kind_of(&self, id: &str) -> Option<(runtime_list::Kind, PathBuf)> {
        let root = self.adapter(id).ok()?.root.clone();
        if root == runtime_install::root(&self.data, id) {
            let entry = runtime_install::installed_entry(&self.data, id)?;
            return Some((entry.kind, root));
        }
        let homes = pengvin::Homes::of_user(&self.home);
        (self.runtime_of_pengvin(&homes)? == id).then_some((runtime_list::Kind::Pengvin, root))
    }

    /// Looks at this computer again, after programs were installed.
    pub(crate) fn detect_capabilities(&mut self) {
        let protons = self.computer().protons();
        let chosen = protons
            .iter()
            .find(|proton| Some(&proton.path) == self.proton.as_ref());
        self.capabilities = HostCapabilities::detect(
            &self.tools,
            &gpu::enumerate(),
            chosen
                .or(protons.first())
                .map(|proton| proton.path.as_path()),
        );
    }

    /// Deletes the launcher's own programs that no runtime needs any more.
    pub(crate) fn sweep_tools(&mut self) {
        if self.mock || self.active.is_some() {
            return;
        }
        let homes = pengvin::Homes::of_user(&self.home);
        let native = pengvin_build::installed(&homes).is_some()
            || self
                .adapters
                .iter()
                .any(|runtime| runtime.platform.native());
        self.computer().sweep(needs::Uses::of(&self.data, native));
        self.detect_capabilities();
    }

    /// What to prepare for the next Play, if anything ([`Ahead`]).
    pub(crate) fn mods_ahead(&self) -> Option<ahead::Job> {
        let busy = self.active.is_some() || self.operation.load(Ordering::Acquire);
        if busy || !self.prefs.play_with_mods.unwrap_or(true) {
            return None;
        }
        let runtime = self.adapter(&self.prefs.selected).ok()?;
        let support = self.mod_support(runtime);
        let contract = support.contract()?;
        let installation = runtime.installation_id();
        let service = mods::service::ModService::new(&self.data);
        service.behind(&installation, contract).then(|| ahead::Job {
            service,
            installation,
            contract: contract.clone(),
            work: self.ahead.begin(),
        })
    }

    pub(crate) fn exclusive(&self) -> Result<OperationLease> {
        if self.active.is_some() {
            return Err("Stop the active session before a runtime operation".into());
        }
        self.ahead.stop();
        self.after.wait();
        let rules = self.process_rules();
        let locks = session::idle_locks(&self.data, self.mock, &rules)?;
        self.operation.store(true, Ordering::Release);
        Ok(OperationLease {
            flag: self.operation.clone(),
            ahead: self.ahead.clone(),
            _locks: locks,
        })
    }

    /// Subscribers to installation changes: mod management, which never
    /// transfers enabled mods or consent and disarms an installation whose
    /// relocated executable is not known to be identical. Every caller holds
    /// the operation lease.
    pub(crate) fn installation_events(
        &self,
    ) -> Vec<Box<dyn mod_contract::InstallationEvents + '_>> {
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
    pub(crate) fn before_installation_change(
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
    pub(crate) fn after_installation_change(
        &self,
        old: &contract::InstallationId,
        new: &contract::InstallationId,
        change: mod_contract::InstallationChange,
    ) {
        for events in self.installation_events() {
            events.after_change(old, new, change);
        }
    }

    /// The installation the registry currently resolves as active.
    pub(crate) fn active_installation(&self, runtime_id: &str) -> Option<contract::InstallationId> {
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
    pub(crate) fn select_installation(&mut self, runtime_id: &str, root: &Path) -> Result<()> {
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

    /// Re-attaches a detached installation record to the installation now
    /// found in another folder. Returns whether acceptance was kept.
    pub(crate) fn relocate_installation(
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
    pub(crate) fn forget_installation(&mut self, id: &contract::InstallationId) -> Result<()> {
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
        let runtime = self
            .registry
            .record(id)
            .map(|record| record.runtime_id.clone())
            .ok_or("That installation is not recorded")?;
        self.registry.forget_installation(id)?;
        self.refresh()?;
        self.after_installation_change(id, id, mod_contract::InstallationChange::Forget);
        // Another folder may have been found with it meanwhile.
        self.retire_descriptor(&runtime)
    }

    pub(crate) fn select(&mut self, id: String) -> Result<()> {
        self.adapter(&id)?;
        if self.active.is_some() {
            return Err("Stop the session before changing runtime".into());
        }
        if self.prefs.selected == id {
            return Ok(());
        }
        let previous = self.prefs.clone();
        self.prefs.selected = id;
        self.save_preferences(previous)?;
        self.ahead.soon();
        Ok(())
    }

    /// Saves the preferences. If the write fails, memory returns to
    /// `previous`, which matches the file.
    pub(crate) fn save_preferences(&mut self, previous: Preferences) -> Result<()> {
        if let Err(error) = self.registry.save_preferences(&self.prefs) {
            self.prefs = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Accepts the current executable of a runtime's active installation if it
    /// is still the file with `digest`. Official runtimes never accept a
    /// changed wrapper; for other runtimes, `wrapper` accepts the current one
    /// and otherwise an earlier wrapper acceptance is kept.
    pub(crate) fn accept_runtime(&mut self, id: &str, digest: &str, wrapper: bool) -> Result<()> {
        let runtime = self.adapter(id)?.clone();
        let exe = adapters::hash_file(&runtime.path(&runtime.binary))
            .map_err(|error| format!("Cannot read the runtime executable: {error}"))?;
        if !exe.eq_ignore_ascii_case(digest.trim()) {
            return Err(
                "The executable changed since it was shown. Review it again before accepting."
                    .into(),
            );
        }
        let wrapper_digest = if runtime.trust == Trust::Official {
            None
        } else if wrapper {
            runtime.wrapper_digest(&runtime.root)
        } else {
            self.registry
                .accepted(&runtime)
                .and_then(|accepted| accepted.wrapper_sha256.clone())
        };
        self.registry.accept(&runtime, &exe, wrapper_digest)
    }

    /// Records that the user trusts the active installation of a user or
    /// imported runtime as it is now: its executable and wrapper digests.
    /// Called only after the user confirmed the safety warning of an install
    /// or import. Reviewed runtimes keep their pins and are left alone.
    pub(crate) fn trust_runtime(&mut self, id: &str) -> Result<()> {
        let runtime = self.adapter(id)?.clone();
        if runtime.trust == Trust::Official {
            return Ok(());
        }
        let exe = adapters::hash_file(&runtime.path(&runtime.binary))
            .map_err(|error| format!("Cannot read the runtime executable: {error}"))?;
        self.accept_runtime(id, &exe, true)
    }

    /// Validates and persists graphics settings for a runtime.
    pub(crate) fn save_settings(&mut self, id: &str, settings: Settings) -> Result<()> {
        let runtime = self.adapter(id)?.clone();
        runtime.validate(&settings)?;
        self.registry.set_settings(&runtime, settings.clone())?;
        self.prefs.settings.insert(id.to_owned(), settings);
        Ok(())
    }
}

/// Where the runtime of a stored descriptor says it came from.
fn descriptor_provenance(path: &Path) -> Option<String> {
    let descriptor: serde_json::Value = storage::json(path).ok()?;
    descriptor["provenance"].as_str().map(str::to_owned)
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
pub(crate) fn session_notification(summary: &Summary) -> Option<(String, String)> {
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
                |fps| format!("{}: {fps:.1} FPS", summary.runtime),
            ),
        )),
        _ => None,
    }
}

impl Engine {
    /// The setup payload the frontend renders.
    pub(crate) fn setup_json(&self) -> Result<serde_json::Value> {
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
                    view: state.view(a),
                    trust: a.trust,
                    version: &a.version,
                    root: a.root.display().to_string(),
                    contract: contract::RuntimeContract::of(a),
                    removal: state.removal(a),
                })
                .collect(),
            installations: state.registry.installation_views(&state.adapters),
            detached: state.registry.detached(),
            missing_active: state.registry.missing_active(),
            removed: state.registry.removed_views(),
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
            backup_after: state.prefs.backup_after.unwrap_or(false),
            keep_awake: state.prefs.keep_awake.unwrap_or(true),
            keep_awake_available: host::keep_awake_available(&state.tools),
            performance_profile: state.prefs.performance_profile,
            performance_available: host::performance_available(&state.tools),
            watchdog_enabled: state.prefs.watchdog_enabled.unwrap_or(true),
            play_with_mods: state.prefs.play_with_mods.unwrap_or(true),
            full_screen: state.prefs.is_full_screen(),
            unsupported_host: platform::unsupported_reason(),
        })
        .map_err(err)
    }
}
