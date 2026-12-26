import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Signal } from './controller'
import type { SteamArt } from './steam-art'

export type Preset = 'Recommended' | 'Quality' | 'Balanced' | 'Performance' | 'Custom'
export type Kind = 'Play' | 'DiagnosticPlay' | 'Record' | 'Capture' | 'Benchmark' | 'PrepareShaders'
export type Settings = { preset: Preset; mode: string; options: Record<string, string>; env?: Record<string, string> }
export type Mode = {
  id: string
  output: string
  internal: string
  upscaler: string
  quality: string
  frameGeneration: string
}
export type Option = {
  id: string
  label: string
  description: string
  default: string
  values: Record<string, string>
  advanced: boolean
  requiresFrameGeneration: boolean
}
export type Capability = { id: string; label: string; available: boolean; detail: string; hint: string }
export type OptionGroup = { id: string; label: string; options: string[] }
export type ContractSource = 'reviewed' | 'imported' | 'userSupplied'
export type Installation = {
  /**
   * Stable `<runtime-id>.<16 hex>` identifier, persisted in the launcher state
   * the first time the installation is seen. Relocation keeps it.
   */
  installationId: string
  runtimeId: string; version: string; root: string
  source: ContractSource
  active: boolean
}

/** A runtime whose selected installation was not found; launches use another one. */
export type MissingActive = { runtimeId: string; root: string; using: string }

/** A runtime the user removed, which is still in its folder. */
export type RemovedRuntime = { runtimeId: string; name: string; root: string }

/** An installation record whose folder was not found. Kept, never deleted. */
export type DetachedInstallation = {
  installationId: string
  runtimeId: string; root: string
  backups: number
  accepted: boolean
}
/** Launcher-derived runtime contract (C01). See docs/ARCHITECTURE.md. */
export type RuntimeContract = {
  version: number
  installationId: string
  source: ContractSource
  capabilities: {
    launch: { play: boolean; diagnosticTiming: boolean; record: boolean; capture: boolean; benchmark: boolean; shaderPreparation: boolean }
    telemetry: boolean
    saves: { profile: string; savePath: string; sharedRisk: boolean }
    mods: { state: 'undeclared' } | { state: 'unavailable'; why: string; reason: string } | { state: 'available'; contract: unknown }
  }
  paths: { protected: string[]; state: string[]; conflicts: [string, string][] }
}
/** What first-run setup found for the folder the user chose. */
export type FirstRun = {
  gameDirectory: string
  gameFilesFound: boolean
  runtime: string | null
  imported: boolean
}

export type LegacyReport = {
  source: string; target: string; alreadyImported: boolean
  preferences: boolean; sessions: boolean; registry: boolean; hostConfig: boolean
  backups: number; traces: number; logs: number; reports: number
  skippedExisting: string[]; runtimeRoots: string[]
}
export type Runtime = {
  id: string
  family: 'Cnf' | 'Victory' | 'Mock'
  name: string
  revision: string
  provenance: string
  upstream: string | null
  hash: string | null
  expectedHash: string
  cacheCompatibility: string
  cache: string
  launchIssue: string | null
  experimental: boolean
  optIn: boolean
  detailedTiming: boolean
  retainedMipsMib: number | null
  rayTracing: string | null
  profile: string
  modes: Mode[]
  presets: Partial<Record<Exclude<Preset, 'Custom'>, string>>
  options: Option[]
  recordingHotkey: string | null
  recordingModes: string[]
  recordingUnsupportedOptions: string[]
  capture: boolean
  benchmark: boolean
  shaderPreparation: boolean
  requires: string[]
  requiredFiles: string[]
  /** 'native-linux': runs as a Linux program, without Wine or Proton. */
  platform?: 'windows' | 'native-linux'
  optionGroups: OptionGroup[]
  version: string
  root: string
  trust: 'official' | 'legacy' | 'user'
  hashMismatch: boolean
  accepted: boolean
  /** The executable differs from the reviewed build and was not accepted yet: Play offers Accept & Play. */
  needsAcceptance: boolean
  /** The wrapper changed since it was reviewed or accepted, and may be accepted. */
  wrapperChanged: boolean
  contract: RuntimeContract
  /** Set when the runtime is the user's own and can be removed. `folderStays`
   * says why its folder cannot go to the trash. */
  removal?: { folderStays: string | null } | null
}
export type Setup = {
  version: number
  mock: boolean
  devTools: boolean
  prefs: { selected: string; settings: Record<string, Settings> }
  runtimes: Runtime[]
  installations: Installation[]
  detached: DetachedInstallation[]
  /** Runtimes whose selected installation was not found, and the one used instead. */
  missingActive: MissingActive[]
  /** Runtimes the user removed that are still in their folders. */
  removed?: RemovedRuntime[]
  health: Capability[]
  gpuName: string | null
  /** Graphics recommendation for the selected runtime on this hardware. */
  recommendation: { modeId: string; preset: string; hardwareAware: boolean; reason: string }
  runtimeRoot: string
  runtimeRoots: string[]
  gameDirectory: string
  execution: 'standard' | 'managed' | 'sandboxed'
  needsSetup: boolean
  legacyData: string | null
  snapshotLimit: number
  snapshotLimits: number[]
  backupAfter: boolean
  /** The whole screen with larger text, for a handheld or a TV. */
  fullScreen: boolean
  keepAwake: boolean
  keepAwakeAvailable: boolean
  performanceProfile: boolean
  performanceAvailable: boolean
  watchdogEnabled: boolean
  /** Play loads the active mod profile when it has enabled mods. */
  playWithMods: boolean
  /** Set when this computer is outside the supported configuration. */
  unsupportedHost: string | null
}
export type Metrics = {
  realFps: number | null
  frameMs: number | null
  generatedFps: number | null
  ramBytes: number | null
  vramBytes: number | null
  gttBytes: number | null
  ramLimit: number | null
  vramTotal: number | null
  gttTotal: number | null
  pressure: string | null
  hostAvailable: number | null
  scopeAnonBytes: number | null
  scopeFileBytes: number | null
  hostSwapInPages: number | null
  hostSwapOutPages: number | null
  hostPsiSome: number | null
  hostPsiFull: number | null
  frameStats: { lowOne: number | null; lowTenth: number | null; hitches: number | null; samples: number }
  peaks: MemoryPeaks
  cpuPrepMs: number | null
  runtimeMemory: RuntimeMemory | null
  periodicFps: boolean
  totalHitches: number | null
  sidecar: SidecarTotals | null
}
export type MemoryPeaks = { ramBytes: number | null; vramBytes: number | null; gttBytes: number | null }
export type RuntimeMemory = {
  atMs: number | null
  heapMib: number | null
  heapTakenMib: number | null
  retainedMipMib: number | null
  viewsShapes: number | null
  viewsIndex: number | null
  viewsOwnerless: number | null
  viewsFree: number | null
  mipsHit: number | null
  mipsMiss: number | null
  mipsDrop: number | null
  mipsDropMib: number | null
  mipsLoadMib: number | null
  mipsQuarantine: number | null
}
export type TelemetrySample = MemoryPeaks & {
  atMs: number
  realFps: number | null
  generatedFps: number | null
  frameMs: number | null
  cpuPrepMs: number | null
  scopeAnonBytes: number | null
  scopeFileBytes: number | null
  pssBytes: number | null
  privateDirtyBytes: number | null
  hostAvailable: number | null
  hostPsiFull: number | null
  hostPsiSome: number | null
  swapInPages: number | null
  swapOutPages: number | null
  runtimeMemory: RuntimeMemory | null
}
export type SessionTrace = { samples: TelemetrySample[]; hitches: {atMs: number; frameUs: number}[] }
export type SidecarTotals = {
  peakRuntimeMemory: RuntimeMemory | null
  minAvailableBytes: number | null
  swapInPages: number | null
  swapOutPages: number | null
  minMeterFps: number | null
  maxPrepMs: number | null
  maxGpuMs: number | null
  p50Ms: number | null
  p95Ms: number | null
  p99Ms: number | null
  p999Ms: number | null
  hitches100Ms: number | null
}
export type CnfSource = {id: string; runtime: string; mode: string; completed: boolean}
export type CnfSnapshot = {mode: string; started: number; seconds: number; complete: boolean; metrics: Metrics; trace: SessionTrace}
export type Session = {
  id: string
  runtime: string
  runtimeId: string
  revision: string
  graphicsMode: string
  kind: Kind
  started: number
  seconds: number
  outcome: string
  exitCode: number | null
  explanation: string | null
  metrics: Metrics
  synthetic: boolean
  progress: { phase: string; completed: number; total: number } | null
  /** Reported by the generated wrapper of an installed runtime; absent elsewhere. */
  network?: NetworkAccess | null
  preSessionBackup: boolean
  /** Found running when the launcher started again after closing during the session. */
  recovered?: boolean
  hasTrace: boolean
  hasLog: boolean
  performanceProfile: boolean
}
export type NetworkAccess =
  | { state: 'blocked' | 'allowed'; reason?: null }
  | { state: 'open'; reason: 'setup' | 'no-bubblewrap' | 'no-namespace' }
/** What Play shows and offers. The back end decides it. */
export type PlayState =
  | { state: 'ready' | 'running' | 'stopping' }
  /** Cancel ends it. `total` is 0 while the end is not known. */
  | { state: 'preparing'; task: 'start' | 'setUp' | 'shaders'; phase: string; received: number; total: number }
  /** Nothing can start. `fix` is what to offer; without one it passes by itself. */
  | { state: 'blocked'; reason: string; fix: 'accept' | 'gameFolder' | 'runtimes' | 'checkAgain' | null }
  | { state: 'setupMissing'; missing: Missing }
  /** The last start, or the last session if it has one. */
  | { state: 'failed'; reason: string; session: string | null; mods: ModSuspects | null; /** The version to go back to when the present one may be the reason. */ previous?: string | null }
/** The mods of a failed session, compared with the last one that went well. */
export type ModSuspects = {
  /** There was one with the same mod profile. */
  compared: boolean
  changed: { name: string; version: string | null; updated: boolean; versionBefore: string | null }[]
  /** How one click takes the changes back; null when it cannot. */
  undo: 'turnOff' | 'goBack' | 'both' | null
}
export type Status = {
  /** Null until it was read for the first time. */
  play: PlayState | null
  gamePid: number | null; active: Session | null; history: Session[]; logs: string[]; external: string | null; notice: string | null
}
/** Where a runtime can be started from without opening the launcher first. */
export type Shortcuts = {
  menu: boolean
  /** Null without a Steam that can start the launcher; `steamNote` says why. */
  steam: boolean | null
  steamNote: string | null
}
export type Inventory = { files: number; bytes: number }
/** `modded`: the saves of one mod profile, kept apart from vanilla saves. */
export type Profile = { id: string; runtime: string[]; isolated: boolean; acceptsSaves: boolean; modded: boolean; available: boolean; inventory: Inventory | null; newestSave: number | null }
export type Backup = {
  id: string; profile: string; created: number; reason: string; inventory: Inventory
  /** What the user calls it. */
  name?: string
  /** The installation this backup belongs to; null for shared or legacy backups. */
  installationId?: string | null
}
export type MigrationItem = { container: string; action: 'Add' | 'Identical' | 'Skip'; fromVersion: number; toVersion: number | null; writeVersion: number | null; overridable: boolean; bytes: number; reason: string }
export type MigrationPlan = { items: MigrationItem[]; additions: number; overridable: number }
export type MigrationOutcome = { plan: MigrationPlan; backup: Backup | null; copied: number }
/** More recent progress in another runtime's profile, which the selected runtime (`target`) could continue with. */
export type LatestSaves = {
  target: string; source: string
  /** The runtime that has them. */
  name: string
  saved: number
  /** When the game last saved in the target, if it ever did. */
  held: number | null
  /** The target has progress of its own that these saves would keep from loading. */
  review: boolean
}
export type BackupFile = { name: string; bytes: number }
export type PreflightCheck = { id: 'controller' | 'memory' | 'vram' | 'cache'; label: string; state: 'Ok' | 'Warn' | 'Fail'; detail: string }
export type CacheDetails = { bytes: number; files: number; updated: number | null }
export type Preflight = { runtime: string; checks: PreflightCheck[]; cache: CacheDetails | null }
/** What a runtime needs besides its own package and this computer lacks. */
export type Missing = {
  /** Fetched into the launcher's folder. A size of 0 is not known before. */
  downloads: { name: string; size: number }[]
  /** Packages of the distribution. */
  packages: string[]
  /** Installs them as administrator. Shown before, and sent back unchanged. */
  command: string | null
  /** What to do when the launcher cannot install them. */
  help: string | null
  /** The runtime starts without the packages too. */
  optional: boolean
  /** Why the system itself has to allow something. */
  why?: string | null
}
export type Protons = { chosen: string | null; found: { name: string; path: string }[] }
export type FolderUsage = { name: string; path: string; bytes: number; complete: boolean; uses: string[] }
export type DiskUsage = {
  scanned: number
  dataPath: string
  launcher: { id: string; label: string; bytes: number }[]
  gamesPath: string
  games: FolderUsage[]
}
export type Benchmark = {
  id: string
  suite: 'Victory' | 'CNF'
  variant: string
  workload: string
  backend: string
  pacing: string
  profile: string
  valid: boolean
  fps: number | null
  onePercentLow: number | null
  tenthPercentLow: number | null
  hitches: number | null
  window: number | null
  source: string
  exeHash: string
  cacheSet: string
}
export type Artifact = { id: string; archived: boolean; name: string; kind: string; bytes: number; modified: number }


export type LauncherRelease = {
  tag: string; version: string; name: string; prerelease: boolean; publishedAt: string; notes: string
  pageUrl: string; assets: { name: string; url: string; size: number }[]
}
export type UpdateChannel = 'stable' | 'prerelease'
export type LauncherUpdate = {
  installed: string
  installedPrerelease: boolean
  channel: UpdateChannel
  autoCheck: boolean
  /** The daily check asks the projects of the runtimes and mods too. */
  everything: boolean
  /** A new version is installed after the daily check; only an AppImage can. */
  autoInstall: boolean
  endpoint: string
  lastChecked: number | null
  status: 'never' | 'upToDate' | 'available'
  /** The newer release, even when the notification is dismissed or snoozed. */
  available: LauncherRelease | null
  hidden: 'dismissed' | 'snoozed' | null
  snoozedUntil: number | null
  error: string | null
  install: {
    kind: 'appImage' | 'package' | 'other'
    /** Installs the newest release from a terminal. */
    command: string
    /** The version that is installed and waits for a restart. */
    ready: string | null
    /** The AppImage the last update replaced. */
    previous: string | null
  }
  /** When the projects of the runtimes and mods were last asked; `lastChecked` is about Pierhead. */
  othersChecked: number | null
}

/** What a check found. The newer runtimes and mods are in their lists. */
export type Checked = {
  launcher: LauncherUpdate
  /** Who did not answer, and why. */
  problems: UpdateProblem[]
}
export type UpdateProblem = { name: string; reason: string }

export type DirectoryCheck = {
  valid: boolean
  reason?: string
  canCreate?: boolean
  writable?: boolean
  detail?: { hasExpectedLayout?: boolean; note?: string }
}

export type SessionKind = 'vanilla' | 'modded'
/** A runtime Pierhead can install from its project's newest GitHub release. */
export type CatalogRuntime = {
  id: string
  name: string
  url: string
  summary: string
  note: string | null
  installed: {
    tag: string; asset: string; sha256: string; installedAt: number
    built?: { gitRef: string; commit: string } | null
    /** Why the installed package cannot be traced to its tag, if it cannot. */
    sourceWarning?: string | null
    /** Files the launcher adds (VODKA's FSR) that the last install or update could not fetch. */
    extrasWarning?: string | null
  } | null
  /** The version before the last change of version, still on this computer. */
  previous?: string | null
  /** The user keeps it on its version. */
  stays?: boolean
  /** The versions after the installed one, newest first, from the last check. An update takes the first. */
  newer?: PublishedVersion[]
  /** Something of an install is left to delete. */
  present?: boolean
  /** It can be built from source instead of downloaded: how long that takes and what it needs. LarpCity. */
  buildCost?: string | null
  /** A build left files that can be removed. */
  buildFiles?: boolean
  /** Installing it means building it: how long that takes and what it needs. PengVIn. */
  cost?: string | null
  /** The project page the installed copy came from, when the list now names another. */
  movedFrom?: string | null
  /** What this computer lacks to run it, for example "a processor with AVX2". */
  unmet?: string[]
  /** What installing or updating it brings along. */
  missing?: Missing | null
  /** What building it from source brings along. */
  buildMissing?: Missing | null
  /** Why this is the one to take on this computer. At most one runtime has it. */
  recommended?: string | null
  /** Why it can no longer be installed, updated or built: its project ended or left the list. */
  retired?: string | null
  /** Why its host does not offer the project any more. Unlike `retired`, trying again may help. */
  unavailable?: string | null
}
/** A version of a runtime that its project publishes and Pierhead can install. */
export type PublishedVersion = {
  id: string; version: string; prerelease: boolean
  /** Empty when nobody said. */
  released: string
  /** 0 for one that is built. */
  size: number
  changelog: string
}
export type RuntimeVersion = PublishedVersion & { here: 'present' | 'previous' | null }
/** A runtime another installer put on this computer, which the launcher can use where it is. */
export type FoundRuntime = {
  id: string
  name: string
  root: string | null
  /** Why the launcher cannot use it. */
  problem: string | null
}
export type InstallProgress = { id: string; phase: string; received: number; total: number }
export type InstallOutcome = { id: string; tag: string; unchanged: boolean }

export const api = {
  setup: () => invoke<Setup>('setup_data'),
  rescan: () => invoke<void>('rescan_runtimes'),
  /** During a start only `play` is known. */
  status: (includeLogs = false) => invoke<Pick<Status, 'play'> & Partial<Status>>('session_status', { includeLogs }),
  sessionLog: (id: string) => invoke<string[]>('session_log', { id }),
  trace: (id: string) => invoke<SessionTrace | null>('session_trace', { id }),
  cnfSources: () => invoke<CnfSource[]>('cnf_telemetry_sources'),
  cnfSnapshot: (id: string) => invoke<CnfSnapshot>('cnf_telemetry_snapshot', { id }),
  importCnf: (id: string) => invoke<Session[]>('import_cnf_telemetry', { id }),
  minimize: () => invoke<boolean>('minimize_launcher'),
  window: (action: 'drag' | 'minimize' | 'maximize' | 'close') => invoke<void>('window_control', { action }),
  windowMaximized: () => invoke<boolean>('window_maximized'),
  select: (id: string) => invoke<void>('select_runtime', { id }),
  /** Accepts the executable with `digest` as shown; `wrapper` also accepts a changed wrapper of a user runtime. */
  accept: (id: string, digest: string, wrapper = false) => invoke<void>('accept_runtime', { id, digest, wrapper }),
  completeSetup: () => invoke<void>('complete_setup'),
  /** The known game folder, or every copy of the game on this computer. */
  findGame: () => invoke<string[]>('find_game'),
  firstRun: (folder: string) => invoke<FirstRun>('first_run', { folder }),
  saveHostSettings: (runtimeRoots: string[], gameDirectory: string | null) =>
    invoke<{ runtimeRoots: string[]; gameDirectory: string; execution: string }>('save_host_settings', { runtimeRoots, gameDirectory }),
  validateDirectory: (path: string, kind: 'runtime' | 'game') =>
    invoke<DirectoryCheck>('validate_directory', { path, kind }),
  launcherUpdate: () => invoke<LauncherUpdate>('launcher_update_view'),
  /** Asks who publishes Pierhead, the runtimes and the mods for newer versions.
   * An automatic check does only what the user agreed to, once a day. */
  checkUpdates: (automatic: boolean) => invoke<Checked>('check_updates', { automatic }),
  launcherUpdateSettings: (autoCheck: boolean, everything: boolean, autoInstall: boolean, channel: UpdateChannel | null) =>
    invoke<LauncherUpdate>('launcher_update_settings', { autoCheck, everything, autoInstall, channel }),
  installLauncherUpdate: (automatic: boolean) => invoke<LauncherUpdate>('install_launcher_update', { automatic }),
  restartLauncher: () => invoke<void>('restart_launcher'),
  dismissLauncherUpdate: (version: string, remindLater: boolean) =>
    invoke<LauncherUpdate>('launcher_update_dismiss', { version, remindLater }),
  openReleaseLink: (url: string) => invoke<void>('open_release_link', { url }),
  importLegacy: (source: string) => invoke<LegacyReport>('import_legacy_gui', { source }),
  diagnosticPreview: (id: string) => invoke<unknown>('diagnostic_preview', { id }),
  selectInstallation: (id: string, root: string) => invoke<void>('select_installation', { id, root }),
  /** Returns whether executable acceptance was kept (byte-identical executable). */
  /** Removes the launcher's record of a missing installation; backups and files are kept. */
  forgetMissingInstallation: (id: string) => invoke<void>('forget_missing_installation', { id }),
  relocateInstallation: (detached: string, current: string) =>
    invoke<boolean>('relocate_installation', { detached, current }),
  /** `trusted`: the user confirmed the safety warning, so Play does not ask again. */
  importRuntime: (folder: string, descriptor?: string, trusted?: boolean) =>
    invoke<string>('import_runtime', { folder, descriptor, trusted }),
  openRuntimeFolder: (id: string) => invoke<void>('open_runtime_folder', { id }),
  /** Opens an https link in the desktop browser. */
  openWebLink: (url: string) => invoke<void>('open_web_link', { url }),
  runtimeCatalog: () => invoke<CatalogRuntime[]>('runtime_catalog'),
  /** Fetches the runtime list, at most hourly. True when it changed. */
  refreshRuntimeCatalog: () => invoke<boolean>('refresh_runtime_catalog'),
  foundRuntimes: () => invoke<FoundRuntime[]>('found_runtimes'),
  /** Uses a found runtime. The user has just confirmed the safety warning for it. */
  useFoundRuntime: (id: string) => invoke<string>('use_found_runtime', { id }),
  installProgress: () => invoke<InstallProgress | null>('runtime_install_progress'),
  /** Installs or updates a listed runtime to its project's newest release.
   * `project` is the page the user was shown; `trusted` says that they just
   * confirmed the safety warning for it. `command` is the one they were shown
   * for missing packages. */
  installRuntime: (id: string, project: string, trusted: boolean, command?: string | null, version?: string, stays?: boolean) =>
    invoke<InstallOutcome>('install_runtime', { id, project, trusted, command, version, stays }),
  /** The newest first. Asks the project's host. */
  runtimeVersions: (id: string) => invoke<RuntimeVersion[]>('runtime_versions', { id }),
  /** Exchanges the version with the one before it, and stays on that one. Returns it. */
  goBackRuntime: (id: string) => invoke<string>('go_back_runtime', { id }),
  setRuntimeStays: (id: string, stays: boolean) => invoke<void>('set_runtime_stays', { id, stays }),
  /** Returns the bytes it freed. */
  removePreviousVersion: (id: string) => invoke<number>('remove_previous_version', { id }),
  deleteRuntime: (id: string, name: string) => invoke<void>('delete_runtime', { id, confirmation: name }),
  /** Removes a runtime of the user's own; `trash` takes its folder too.
   * Returns the folder of another copy that is used now. */
  removeRuntime: (id: string, root: string, trash: boolean) => invoke<string | null>('remove_runtime', { id, root, trash }),
  /** Adds a removed runtime again. */
  restoreRuntime: (id: string, root: string) => invoke<void>('restore_runtime', { id, root }),
  buildRuntime: (id: string, project: string, trusted: boolean, command?: string | null) =>
    invoke<InstallOutcome>('build_runtime', { id, project, trusted, command }),
  /** Gets what an installed runtime needs to start (`Preflight.missing`). */
  setUpRuntime: (id: string, command?: string | null) => invoke<void>('set_up_runtime', { id, command }),
  cancelRuntimeInstall: () => invoke<void>('cancel_runtime_install'),
  removeBuildFiles: (id: string) => invoke<number>('remove_build_files', { id }),
  settings: (id: string, settings: Settings) => invoke<void>('save_settings', { id, settings }),
  /** `session` defaults to vanilla. A modded session is refused unless the
   * runtime has a verified mod contract and a deployed, consented profile. */
  launch: (kind: Kind, session?: SessionKind) =>
    invoke<void>('launch', session ? { kind, session } : { kind }),
  stop: () => invoke<void>('stop'),
  capture: () => invoke<void>('gpu_capture'),
  saves: () => invoke<[Profile[], Backup[]]>('saves'),
  planMigration: (source: string, target: string, anyway = false) => invoke<MigrationPlan>('plan_save_migration', { source, target, anyway }),
  migrateSaves: (source: string, target: string, anyway = false) => invoke<MigrationOutcome>('migrate_saves', { source, target, confirmation: target, anyway }),
  latestSaves: () => invoke<LatestSaves | null>('latest_saves'),
  declineLatestSaves: (target: string, saved: number) => invoke<void>('decline_latest_saves', { target, saved }),
  /** `path` is a folder or a save file the user picked; nothing is read before the plan. */
  planImport: (path: string, target: string, anyway = false) => invoke<MigrationPlan>('plan_save_import', { path, target, anyway }),
  importSaves: (path: string, target: string, anyway = false) => invoke<MigrationOutcome>('import_saves', { path, target, confirmation: target, anyway }),
  inspect: (id: string) => invoke<BackupFile[]>('inspect_backup', { id }),
  backup: (profile: string, name = '') => invoke<Backup>('create_backup', { profile, name }),
  /** An empty name takes it away. */
  nameBackup: (id: string, name: string) => invoke<Backup>('name_backup', { id, name }),
  restore: (profile: string, id: string) => invoke<Backup>('restore_backup', { profile, id, confirmation: id }),
  deleteBackup: (id: string) => invoke<Backup>('delete_backup', { id, confirmation: id }),
  /** The runtime that a shortcut asked for, once. */
  askedRuntime: () => invoke<string | null>('asked_runtime'),
  /** Calls `look` whenever a shortcut asks an open launcher for something. */
  onAsked: (look: () => void) => {
    const listening = listen('asked', look)
    listening.catch(() => undefined)
    return () => { listening.then(end => end(), () => undefined) }
  },
  /** Hears what is pressed on a controller while the window is in front. */
  onController: (take: (signal: Signal) => void) => {
    const listening = listen<Signal>('controller', event => take(event.payload))
    listening.catch(() => undefined)
    return () => { listening.then(end => end(), () => undefined) }
  },
  shortcuts: (id: string) => invoke<Shortcuts>('runtime_shortcuts', { id }),
  setMenuEntry: (id: string, wanted: boolean) => invoke<void>('set_menu_entry', { id, wanted }),
  addToSteam: (id: string, art: SteamArt) => invoke<void>('add_to_steam', { id, art }),
  removeFromSteam: (id: string) => invoke<void>('remove_from_steam', { id }),
  /** Fills the screen, with larger text. */
  setFullScreen: (enabled: boolean) => invoke<void>('set_full_screen', { enabled }),
  setBackupAfter: (enabled: boolean) => invoke<void>('set_backup_after', { enabled }),
  snapshotLimit: (limit: number) => invoke<number>('set_snapshot_limit', { limit }),
  sessionOptions: (keepAwake: boolean, performanceProfile: boolean) => invoke<void>('set_session_options', { keepAwake, performanceProfile }),
  setWatchdog: (enabled: boolean) => invoke<void>('set_watchdog', { enabled }),
  setPlayWithMods: (enabled: boolean) => invoke<void>('set_play_with_mods', { enabled }),
  preflight: () => invoke<Preflight>('preflight'),
  protons: () => invoke<Protons>('protons'),
  /** `null` uses the one that suits each runtime. */
  setProton: (path: string | null) => invoke<void>('set_proton', { path }),
  diskUsage: () => invoke<DiskUsage>('disk_usage'),
  benchmarks: () => invoke<Benchmark[]>('saved_benchmarks'),
  artifacts: () => invoke<Artifact[]>('saved_artifacts'),
  archiveRecording: (id: string, archived: boolean) => invoke<void>('archive_recording', { id, archived }),
  export: (id: string) => invoke<string>('export_report', { id }),
}
