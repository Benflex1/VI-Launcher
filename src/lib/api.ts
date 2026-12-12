import { invoke } from '@tauri-apps/api/core'

/** `candidate`: an unverified contract enabled only for internal acceptance
 * testing. Never presented as verified or trusted. */
export type ModVerification = 'verified' | 'candidate'

export type Preset = 'Recommended' | 'Quality' | 'Balanced' | 'Performance' | 'Custom'
export type Kind = 'Play' | 'DiagnosticPlay' | 'Record' | 'Capture' | 'Benchmark' | 'PrepareShaders'
export type Settings = { preset: Preset; mode: string; options: Record<string, string> }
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
export type ContractSource = 'reviewed' | 'imported' | 'userSupplied' | 'managed'
export type Installation = {
  /**
   * Stable `<runtime-id>.<16 hex>` identifier, persisted in installations.json
   * the first time the installation is seen. Relocation keeps it.
   */
  installationId: string
  runtimeId: string; version: string; root: string; origin: 'external' | 'managed'
  source: ContractSource
  active: boolean
}

/** A runtime whose selected installation was not found; launches use another one. */
export type MissingActive = { runtimeId: string; root: string; using: string }

/** An installation record whose folder was not found. Kept, never deleted. */
export type DetachedInstallation = {
  installationId: string
  runtimeId: string; root: string; origin: 'external' | 'managed'
  backups: number
  accepted: boolean
}
/** Launcher-derived runtime contract (C01). See docs/RUNTIME-LIFECYCLE-DESIGN.md. */
export type RuntimeContract = {
  version: number
  installationId: string
  source: ContractSource
  capabilities: {
    launch: { play: boolean; diagnosticTiming: boolean; record: boolean; capture: boolean; benchmark: boolean; shaderPreparation: boolean }
    telemetry: boolean
    saves: { profile: string; savePath: string; sharedRisk: boolean }
    nativeInstall: boolean
    mods: { state: 'undeclared' } | { state: 'unavailable'; why: string; reason: string } | { state: 'available'; contract: unknown; verification: ModVerification }
  }
  paths: { protected: string[]; state: string[]; conflicts: [string, string][] }
  managedInstall: { eligible: boolean; reason: string | null }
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
  optionGroups: OptionGroup[]
  version: string
  root: string
  trust: 'official' | 'legacy' | 'user'
  origin: 'external' | 'managed'
  hashMismatch: boolean
  accepted: boolean
  /** The wrapper changed since it was reviewed or accepted, and may be accepted. */
  wrapperChanged: boolean
  distribution: 'legacy' | 'upstream'
  contract: RuntimeContract
}
export type Setup = {
  version: number
  mock: boolean
  devTools: boolean
  prefs: { selected: string; previous: string | null; settings: Record<string, Settings> }
  runtimes: Runtime[]
  installations: Installation[]
  detached: DetachedInstallation[]
  /** Runtimes whose selected installation was not found, and the one used instead. */
  missingActive: MissingActive[]
  discovered: { name: string; kind: string; path: string }[]
  health: Capability[]
  gpuName: string | null
  runtimeRoot: string
  runtimeRoots: string[]
  gameDirectory: string
  execution: 'standard' | 'managed' | 'sandboxed'
  needsSetup: boolean
  legacyData: string | null
  snapshotLimit: number
  snapshotLimits: number[]
  keepAwake: boolean
  keepAwakeAvailable: boolean
  performanceProfile: boolean
  performanceAvailable: boolean
  watchdogEnabled: boolean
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
  preSessionBackup: boolean
  hasTrace: boolean
  hasLog: boolean
  performanceProfile: boolean
}
export type Status = { gamePid: number | null; active: Session | null; history: Session[]; logs: string[]; external: string | null; notice: string | null }
export type Inventory = { files: number; bytes: number }
export type Profile = { id: string; runtime: string[]; isolated: boolean; available: boolean; inventory: Inventory | null; newestSave: number | null }
export type Backup = {
  id: string; profile: string; created: number; reason: string; inventory: Inventory
  /** The installation this backup belongs to; null for shared or legacy backups. */
  installationId?: string | null
}
export type MigrationItem = { container: string; action: 'Add' | 'Identical' | 'Skip'; fromVersion: number; toVersion: number | null; bytes: number; reason: string }
export type MigrationPlan = { items: MigrationItem[]; additions: number }
export type MigrationOutcome = { plan: MigrationPlan; backup: Backup | null; copied: number }
export type BackupFile = { name: string; bytes: number }
export type PreflightCheck = { id: 'game' | 'controller' | 'memory' | 'vram' | 'cache'; label: string; state: 'Ok' | 'Warn' | 'Fail'; detail: string }
export type CacheDetails = { bytes: number; files: number; updated: number | null }
export type Preflight = { runtime: string; checks: PreflightCheck[]; cache: CacheDetails | null }
export type StagedUsage = { group: string; revision: string; bytes: number; built: boolean }
export type FolderUsage = { name: string; path: string; bytes: number; complete: boolean; uses: string[] }
export type DiskUsage = {
  scanned: number
  dataPath: string
  launcher: { id: string; label: string; bytes: number }[]
  updates: StagedUsage[]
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
export type Upstream = {
  repo: string
  changes: { sha: string; message: string; date: string }[]
  releases: { tag: string; title: string; notes: string; date: string }[]
  releaseError: string | null
  changeError: string | null
}
export type Staged = { revision: string; sha256: string; location: string; workspace: string | null; built: boolean }
export type Candidate = { revision: string; sha256: string; bytes: number; eligible: boolean }

export type ReleaseAsset = { name: string; url: string; size: number; digestUrl: string | null }
export type ReleaseInfo = { tag: string; name: string; prerelease: boolean; publishedAt: string; notes: string; assets: ReleaseAsset[] }
export type InstalledVersion = {
  id: string; version: string; path: string; adapterId: string
  installationId: string
  /** `null` for a directory without a launcher install record. */
  generation: number | null
}
export type Verification = { missing: string[]; changed: string[] }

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
  endpoint: string
  lastChecked: number | null
  status: 'never' | 'upToDate' | 'available'
  /** The newer release, even when the notification is dismissed or snoozed. */
  available: LauncherRelease | null
  hidden: 'dismissed' | 'snoozed' | null
  snoozedUntil: number | null
  error: string | null
}

export type DirectoryCheck = {
  valid: boolean
  reason?: string
  canCreate?: boolean
  writable?: boolean
  detail?: { hasExpectedLayout?: boolean; note?: string }
}

export type SessionKind = 'vanilla' | 'modded'

export const api = {
  setup: () => invoke<Setup>('setup_data'),
  rescan: () => invoke<void>('rescan_runtimes'),
  status: (includeLogs = false) => invoke<Status>('session_status', { includeLogs }),
  sessionLog: (id: string) => invoke<string[]>('session_log', { id }),
  trace: (id: string) => invoke<SessionTrace | null>('session_trace', { id }),
  cnfSources: () => invoke<CnfSource[]>('cnf_telemetry_sources'),
  cnfSnapshot: (id: string) => invoke<CnfSnapshot>('cnf_telemetry_snapshot', { id }),
  importCnf: (id: string) => invoke<Session[]>('import_cnf_telemetry', { id }),
  minimize: () => invoke<boolean>('minimize_launcher'),
  window: (action: 'drag' | 'minimize' | 'maximize' | 'close') => invoke<void>('window_control', { action }),
  select: (id: string) => invoke<void>('select_runtime', { id }),
  accept: (id: string) => invoke<void>('accept_runtime', { id }),
  completeSetup: () => invoke<void>('complete_setup'),
  saveHostSettings: (runtimeRoots: string[], gameDirectory: string | null, execution: 'standard' | 'managed' | 'sandboxed') =>
    invoke<{ runtimeRoots: string[]; gameDirectory: string; execution: string }>('save_host_settings', { runtimeRoots, gameDirectory, execution }),
  validateDirectory: (path: string, kind: 'runtime' | 'game') =>
    invoke<DirectoryCheck>('validate_directory', { path, kind }),
  createDirectory: (path: string) => invoke<string>('create_directory', { path }),
  launcherUpdate: () => invoke<LauncherUpdate>('launcher_update_view'),
  checkLauncherUpdate: (automatic: boolean) => invoke<LauncherUpdate>('launcher_update_check', { automatic }),
  launcherUpdateSettings: (autoCheck: boolean, channel: UpdateChannel | null) =>
    invoke<LauncherUpdate>('launcher_update_settings', { autoCheck, channel }),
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
  importRuntime: (folder: string, descriptor?: string) => invoke<string>('import_runtime', { folder, descriptor }),
  rollback: () => invoke<void>('rollback_runtime'),
  settings: (id: string, settings: Settings) => invoke<void>('save_settings', { id, settings }),
  /** `session` defaults to vanilla. A modded session is refused unless the
   * runtime has a verified mod contract and a deployed, consented profile. */
  launch: (kind: Kind, session?: SessionKind) =>
    invoke<void>('launch', session ? { kind, session } : { kind }),
  stop: () => invoke<void>('stop'),
  capture: () => invoke<void>('gpu_capture'),
  saves: () => invoke<[Profile[], Backup[]]>('saves'),
  planMigration: (source: string, target: string) => invoke<MigrationPlan>('plan_save_migration', { source, target }),
  migrateSaves: (source: string, target: string) => invoke<MigrationOutcome>('migrate_saves', { source, target, confirmation: target }),
  inspect: (id: string) => invoke<BackupFile[]>('inspect_backup', { id }),
  backup: (profile: string) => invoke<Backup>('create_backup', { profile }),
  restore: (profile: string, id: string) => invoke<Backup>('restore_backup', { profile, id, confirmation: id }),
  deleteBackup: (id: string) => invoke<Backup>('delete_backup', { id, confirmation: id }),
  snapshotLimit: (limit: number) => invoke<number>('set_snapshot_limit', { limit }),
  sessionOptions: (keepAwake: boolean, performanceProfile: boolean) => invoke<void>('set_session_options', { keepAwake, performanceProfile }),
  setWatchdog: (enabled: boolean) => invoke<void>('set_watchdog', { enabled }),
  preflight: () => invoke<Preflight>('preflight'),
  diskUsage: () => invoke<DiskUsage>('disk_usage'),
  deleteStaged: (group: string, revision: string) => invoke<void>('delete_staged_update', { group, revision }),
  benchmarks: () => invoke<Benchmark[]>('saved_benchmarks'),
  artifacts: () => invoke<Artifact[]>('saved_artifacts'),
  archiveRecording: (id: string, archived: boolean) => invoke<void>('archive_recording', { id, archived }),
  export: (id: string) => invoke<string>('export_report', { id }),
  check: (id: string) => invoke<Upstream>('check_updates', { id }),
  download: (id: string, revision: string) => invoke<Staged>('download_source', { id, revision }),
  staged: (id: string) => invoke<Staged[]>('staged_updates', { id }),
  prepare: (id: string, revision: string) => invoke<Staged>('prepare_workspace', { id, revision }),
  candidate: (id: string, revision: string) => invoke<Candidate>('inspect_candidate', { id, revision }),
  build: (id: string, revision: string) => invoke<Candidate>('build_candidate', { id, revision }),
  buildLog: (id: string, revision: string) => invoke<string>('build_log', { id, revision }),
  activate: (id: string, revision: string, confirmation: string) => invoke<void>('activate_candidate', { id, revision, confirmation }),
  lifecycleReleases: (id: string) => invoke<ReleaseInfo[]>('lifecycle_releases', { id }),
  lifecycleDownload: (id: string, asset: ReleaseAsset, version: string) =>
    invoke<InstalledVersion>('lifecycle_download', { id, asset, version }),
  lifecycleActivate: (id: string, version: string) => invoke<void>('lifecycle_activate', { id, version }),
  lifecycleRollback: (id: string) => invoke<string | null>('lifecycle_rollback', { id }),
  lifecycleRemove: (id: string, version: string) => invoke<number>('lifecycle_remove', { id, version }),
  lifecycleRepair: (id: string, version: string) => invoke<InstalledVersion>('lifecycle_repair', { id, version }),
  lifecycleVerify: (id: string, version: string) => invoke<Verification>('lifecycle_verify', { id, version }),
  managedVersions: (id: string) => invoke<InstalledVersion[]>('managed_versions', { id }),
  managedDiskUsage: () => invoke<number>('managed_disk_usage'),
}
