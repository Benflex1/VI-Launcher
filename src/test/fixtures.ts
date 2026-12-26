import type { Backup, LatestSaves, LauncherRelease, LauncherUpdate, PlayState, Preflight, Profile, Runtime, Session, Settings, Setup, Status } from '@/lib/api'

export const runtime: Runtime = {
  id: 'cnf-v117-amd',
  family: 'Cnf',
  name: 'CNF v1.1.7 test',
  revision: 'fixture-revision',
  provenance: 'fixture provenance',
  upstream: 'https://example.invalid/runtime',
  hash: 'a'.repeat(64),
  expectedHash: 'a'.repeat(64),
  cacheCompatibility: 'fixture · cache',
  cache: 'Present',
  launchIssue: null,
  experimental: false,
  optIn: false,
  detailedTiming: true,
  retainedMipsMib: null,
  rayTracing: 'Xbox Series X console defaults',
  profile: 'cnf',
  modes: [
    { id: '1440p', output: '2560x1440', internal: '1707 × 960', upscaler: 'FSR', quality: 'Quality', frameGeneration: '2×' },
    { id: '1080p', output: '1920x1080', internal: '1280 × 720', upscaler: 'FSR', quality: 'Quality', frameGeneration: 'Off' },
  ],
  presets: { Recommended: '1440p', Quality: '1440p', Balanced: '1080p', Performance: '1080p' },
  options: [{
    id: 'display',
    label: 'Display mode',
    description: 'Fixture display choice.',
    default: 'borderless',
    values: { borderless: 'Borderless', windowed: 'Windowed' },
    advanced: false,
    requiresFrameGeneration: false,
  }],
  recordingHotkey: 'F8',
  recordingModes: ['1440p'],
  recordingUnsupportedOptions: [],
  capture: false,
  benchmark: false,
  shaderPreparation: false,
  requires: ['wayland'],
  requiredFiles: [],
  optionGroups: [{ id: 'display', label: 'Display', options: ['display'] }],
  version: 'fixture-1',
  root: '/srv/Games',
  trust: 'official',
  hashMismatch: false,
  accepted: false,
  needsAcceptance: false,
  wrapperChanged: false,
  contract: {
    version: 1,
    installationId: 'cnf-v117-amd.0123456789abcdef',
    source: 'reviewed',
    capabilities: {
      launch: { play: true, diagnosticTiming: true, record: true, capture: false, benchmark: false, shaderPreparation: false },
      telemetry: false,
      saves: { profile: 'cnf', savePath: 'state/data', sharedRisk: false },
      mods: { state: 'undeclared' },
    },
    paths: { protected: ['launch.sh', 'app/game.exe'], state: ['state/cache', 'state/data'], conflicts: [] },
  },
}

export const alternateRuntime: Runtime = {
  ...runtime,
  id: 'victory-hwrt',
  family: 'Victory',
  name: 'VIctory test',
  profile: 'victory-hwrt',
  requires: ['gpu'],
}

export const settings: Settings = {
  preset: 'Recommended',
  mode: '1440p',
  options: { display: 'borderless' },
}

export function makeSettings(overrides: Partial<Settings> = {}): Settings {
  return { preset: 'Recommended', mode: '1440p', options: { display: 'borderless' }, ...overrides }
}

export function makeSetup(overrides: Partial<Setup> = {}): Setup {
  const selected = overrides.prefs?.selected ?? runtime.id
  const runtimes = overrides.runtimes ?? [runtime]
  const selectedRuntime = runtimes.find(item => item.id === selected) ?? runtimes[0]
  return {
    version: 1,
    mock: false,
    devTools: false,
    prefs: {
      selected: selectedRuntime?.id ?? runtime.id,
      settings: selectedRuntime ? { [selectedRuntime.id]: settings } : {},
      ...overrides.prefs,
    },
    runtimes,
    installations: [],
    detached: [],
    missingActive: [],
    health: [{ id: 'wayland', label: 'Wayland', available: true, detail: 'Wayland socket available', hint: '' }],
    gpuName: 'Fixture GPU',
    recommendation: { modeId: 'native', preset: 'Recommended', hardwareAware: false, reason: 'The runtime recommends it.' },
    runtimeRoot: '/srv/Games',
    runtimeRoots: ['/srv/Games'],
    gameDirectory: '/srv/Games',
    execution: 'standard',
    needsSetup: false,
    legacyData: null,
    snapshotLimit: 10,
    snapshotLimits: [3, 5, 10, 20, 50],
    backupAfter: false,
    fullScreen: false,
    keepAwake: true,
    keepAwakeAvailable: true,
    performanceProfile: false,
    performanceAvailable: true,
    watchdogEnabled: true,
    playWithMods: true,
    unsupportedHost: null,
    ...overrides,
  }
}

export function makeSession(overrides: Partial<Session> = {}): Session {
  return {
    id: 'fixture-session',
    runtime: runtime.name,
    runtimeId: runtime.id,
    revision: runtime.revision,
    graphicsMode: '1440p',
    kind: 'Play',
    started: 1_700_000_000,
    seconds: 61,
    outcome: 'Running',
    exitCode: null,
    explanation: null,
    metrics: {
      realFps: 60,
      frameMs: 16.6,
      generatedFps: null,
      ramBytes: 8 * 1024 ** 3,
      vramBytes: 10 * 1024 ** 3,
      gttBytes: 2 * 1024 ** 3,
      ramLimit: null,
      vramTotal: 24 * 1024 ** 3,
      gttTotal: 32 * 1024 ** 3,
      pressure: null,
      hostAvailable: 12 * 1024 ** 3,
      scopeAnonBytes: null,
      scopeFileBytes: null,
      hostSwapInPages: null,
      hostSwapOutPages: null,
      hostPsiSome: null,
      hostPsiFull: null,
      frameStats: { lowOne: null, lowTenth: null, hitches: null, samples: 0 },
      peaks: { ramBytes: null, vramBytes: null, gttBytes: null },
      cpuPrepMs: null,
      runtimeMemory: null,
      periodicFps: false,
      totalHitches: null,
      sidecar: null,
    },
    synthetic: false,
    progress: null,
    preSessionBackup: true,
    hasTrace: false,
    hasLog: false,
    performanceProfile: false,
    ...overrides,
  }
}

export function makeStatus(overrides: Partial<Status> = {}): Status {
  const play: PlayState = overrides.active ? { state: overrides.active.outcome === 'Stopping' ? 'stopping' : 'running' } : { state: 'ready' }
  return { play, gamePid: null, active: null, history: [], logs: [], external: null, notice: null, ...overrides }
}

export function makePreflight(overrides: Partial<Preflight> = {}): Preflight {
  return {
    runtime: runtime.id,
    checks: [
      { id: 'controller', label: 'Controller', state: 'Ok', detail: 'Fixture controller' },
      { id: 'memory', label: 'System memory', state: 'Ok', detail: '12.0 GiB free' },
    ],
    cache: null,
    ...overrides,
  }
}

export function makeProfile(overrides: Partial<Profile> = {}): Profile {
  return {
    id: 'cnf',
    runtime: [runtime.name],
    isolated: false,
    acceptsSaves: false,
    modded: false,
    available: true,
    inventory: { files: 3, bytes: 1024 },
    newestSave: 1_700_000_000,
    ...overrides,
  }
}

export function makeLatestSaves(overrides: Partial<LatestSaves> = {}): LatestSaves {
  return { target: runtime.profile, source: 'pengvin', name: 'PengVIn', saved: 1_700_100_000, held: 1_700_000_000, review: false, ...overrides }
}

export function makeBackup(overrides: Partial<Backup> = {}): Backup {
  return {
    id: '100-fixture',
    profile: 'cnf',
    created: 1_700_000_000,
    reason: 'Before session',
    inventory: { files: 3, bytes: 1024 },
    ...overrides,
  }
}

export function makeLauncherUpdate(overrides: Partial<LauncherUpdate> = {}): LauncherUpdate {
  return {
    installed: '0.5.0-alpha.2',
    installedPrerelease: true,
    channel: 'prerelease',
    autoCheck: false,
    everything: false,
    endpoint: 'https://api.github.com/repositories/1490209194/releases?per_page=30',
    lastChecked: null,
    status: 'never',
    available: null,
    hidden: null,
    snoozedUntil: null,
    error: null,
    autoInstall: false,
    install: { kind: 'appImage', command: 'curl -fsSL https://example.org/install.sh | sh', ready: null, previous: null },
    othersChecked: null,
    ...overrides,
  }
}

export const newerRelease: LauncherRelease = {
  tag: 'v0.6.0-beta.1',
  version: '0.6.0-beta.1',
  name: 'Pierhead v0.6.0-beta.1',
  prerelease: true,
  publishedAt: '2026-12-20T10:00:00Z',
  notes: 'First public beta.\n- Update notifications',
  pageUrl: 'https://github.com/Benflex1/VI-Launcher/releases/tag/v0.6.0-beta.1',
  assets: [{ name: 'VI-Launcher-x86_64.AppImage', size: 52428800, url: 'https://github.com/Benflex1/VI-Launcher/releases/download/v0.6.0-beta.1/VI-Launcher-x86_64.AppImage' }],
}
