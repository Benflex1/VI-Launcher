import type { CatalogRuntime, DiskUsage, FoundRuntime, Metrics, PublishedVersion, Runtime, RuntimeVersion, Session, SessionTrace, Setup } from '@/lib/api'
import type { ModsView, PreviewView, ProfileModView } from '@/lib/mods'
import { modAnswers } from './mods'
import { makeBackup, makeLauncherUpdate, makePreflight, makeProfile, makeSession, makeSetup, makeStatus, runtime as fixture } from '@/test/fixtures'

/** Made-up answers of the back end: a computer on which everything is set up. */

const GIB = 1024 ** 3
const HOME = '/home/lucia/Games'
const at = (day: number, hour: number, minute = 0) => Date.UTC(2026, 11, day, hour, minute) / 1000

const option = (id: string, label: string, description: string, values: Record<string, string>, initial = Object.keys(values)[0]) =>
  ({ id, label, description, default: initial, values, advanced: false, requiresFrameGeneration: false })

export const larp: Runtime = {
  ...fixture,
  id: 'larpcity', name: 'LarpCity', version: 'v1.9.0', family: 'Victory', profile: 'larpcity', trust: 'user', root: `${HOME}/larpcity`,
  provenance: 'Installed by VI Launcher from https://git.larpcity.xyz/larpcity/larp/releases/tag/v1.9.0',
  upstream: 'https://git.larpcity.xyz/larpcity/larp', revision: 'v1.9.0', rayTracing: null, shaderPreparation: true,
  cacheCompatibility: 'kept between versions',
  modes: [
    { id: '1440p', output: '2560x1440', internal: '1707 × 960', upscaler: 'FSR 4', quality: 'Quality', frameGeneration: 'Off' },
    { id: '1440p-fg', output: '2560x1440', internal: '1505 × 847', upscaler: 'FSR 4', quality: 'Balanced', frameGeneration: '2×' },
    { id: '1080p', output: '1920x1080', internal: '1280 × 720', upscaler: 'FSR 4', quality: 'Quality', frameGeneration: 'Off' },
  ],
  presets: { Recommended: '1440p', Quality: '1440p', Balanced: '1440p-fg', Performance: '1080p' },
  options: [
    option('display', 'Display mode', 'How the game uses the screen.', { borderless: 'Borderless', fullscreen: 'Full screen', windowed: 'Window' }),
    option('fps', 'Frame rate', 'The most pictures the game draws in a second.', { game: 'Set in the game', 60: '60 FPS', 120: '120 FPS' }, 'game'),
    option('sharpening', 'Sharpening', 'Sharpens the upscaled picture.', { off: 'Off', low: 'Low', high: 'High' }),
    option('network', 'Network', 'Blocked keeps the game off the network.', { blocked: 'Blocked', allowed: 'Allowed' }),
    option('memory', 'Texture memory', 'How much memory textures may take.', { auto: 'Automatic', small: 'At most 6 GiB' }),
  ],
  optionGroups: [
    { id: 'display', label: 'Display', options: ['display', 'fps'] }, { id: 'rendering', label: 'Rendering', options: ['sharpening'] },
    { id: 'network', label: 'Network', options: ['network'] },
  ],
  contract: { ...fixture.contract!, installationId: 'larpcity.1', capabilities: { ...fixture.contract!.capabilities, mods: { state: 'available' } as never } },
}
export const pengvin: Runtime = {
  ...larp, id: 'pengvin', name: 'PengVIn', version: '0.3.1', profile: 'pengvin', root: `${HOME}/pengvin`, upstream: null, revision: '0.3.1',
  provenance: 'Built by VI Launcher from pengvin 0.3.1', shaderPreparation: false, options: [], optionGroups: [],
}
export const cnf: Runtime = { ...fixture, name: 'CNF v1.1.7', version: 'v117-amd', root: `${HOME}/cnf-v117`, cacheCompatibility: 'fixed to this build' }

export const setup: Setup = makeSetup({
  prefs: { selected: larp.id, settings: { [larp.id]: { preset: 'Recommended', mode: '1440p', options: {} } } },
  runtimes: [larp, pengvin, cnf],
  installations: [larp, pengvin, cnf].map(({ id, version, root }) => ({ installationId: `${id}.1`, runtimeId: id, version, root, source: 'user' as never, active: true })),
  health: [
    { id: 'wayland', label: 'Wayland', available: true, detail: 'A Wayland session is running.', hint: '' },
    { id: 'gpu', label: 'Vulkan', available: true, detail: 'RADV, Mesa 26.3.2', hint: '' },
    { id: 'audio', label: 'Sound', available: true, detail: 'PipeWire', hint: '' },
    { id: 'bubblewrap', label: 'Bubblewrap', available: true, detail: '/usr/bin/bwrap', hint: '' },
    { id: 'gamescope', label: 'Gamescope', available: false, detail: 'gamescope was not found', hint: 'Install it to use its scaling' },
  ],
  gpuName: 'AMD Radeon RX 7900 XTX',
  recommendation: { modeId: '1440p', preset: 'Recommended', hardwareAware: true, reason: 'It suits your AMD Radeon RX 7900 XTX.' },
  runtimeRoot: HOME, runtimeRoots: [`${HOME}/more-runtimes`], gameDirectory: `${HOME}/vi`,
})

const metrics = (fps: number, low: number): Metrics => {
  const { metrics } = makeSession()
  return {
    ...metrics, realFps: fps, frameMs: 1000 / fps, cpuPrepMs: 4.2, hostPsiSome: .4, hostPsiFull: .1, hostSwapInPages: 0, hostSwapOutPages: 0,
    frameStats: { lowOne: low, lowTenth: low * .8, hitches: 3, samples: 2048 }, totalHitches: 3,
    scopeAnonBytes: 6.1 * GIB, scopeFileBytes: 1.8 * GIB, peaks: { ramBytes: 9.4 * GIB, vramBytes: 13.2 * GIB, gttBytes: 2.6 * GIB },
  }
}
const session = (id: string, started: number, seconds: number, fps: number, more: Partial<Session> = {}) => makeSession({
  id, started, seconds, runtime: 'LarpCity v1.9.0', runtimeId: larp.id, graphicsMode: '2560 × 1440', outcome: 'Completed',
  metrics: metrics(fps, fps * .76), hasLog: true, hasTrace: true, ...more,
})
export const active = session('now', at(25, 18, 5), 1512, 71, { outcome: 'Running' })
export const history = [
  session('last', at(24, 20, 28), 4320, 71),
  session('before', at(23, 19, 2), 2710, 66, { kind: 'DiagnosticPlay' }),
  session('crash', at(22, 18, 5), 95, 58, { outcome: 'Failed', exitCode: 139, explanation: 'The game stopped by itself. Its log ends with a segmentation fault.' }),
  session('penguin', at(21, 21, 40), 5400, 63, { runtime: 'PengVIn 0.3.1', runtimeId: pengvin.id }),
]
export const logs = Array.from({ length: 60 }, (_, line) => `[${String(Math.floor(line / 4)).padStart(2, '0')}:${String(line * 15 % 60).padStart(2, '0')}] frame ${line * 211}: ${line % 7 ? 'presented' : 'streaming 12 textures from the archive'}`)

const listed = (id: string, name: string, url: string, summary: string, more: Partial<CatalogRuntime> = {}): CatalogRuntime =>
  ({ id, name, url, summary, note: null, installed: null, ...more })
export const catalog: CatalogRuntime[] = [
  listed('larpcity', 'LarpCity', larp.upstream!, 'The upstream larp runtime, Linux package. Works on AMD, NVIDIA and Intel cards.', {
    installed: { tag: 'v1.9.0', asset: 'larp-linux.tar.zst', sha256: 'a'.repeat(64), installedAt: at(20, 12) }, present: true, previous: 'v1.8.2',
    buildCost: 'Building takes about 20 minutes and 6 GiB of space.',
  }),
  listed('victory-bogdy', 'VIctory Bogdy', 'https://git.victorybogdy.com/ByBogdy/victory-bogdy', 'VIctory-based runtime for AMD Radeon cards only, RX 6000 and newer.', {
    recommended: 'It is made for your AMD Radeon RX 7900 XTX.', note: 'Its shaders are prepared before the first start.',
    missing: { downloads: [{ name: 'Proton', size: 540 * 1024 ** 2 }], packages: [], command: null, help: null, optional: false },
  }),
  listed('pengvin', 'PengVIn', 'https://radicle.example.invalid/pengvin', 'Native Linux runtime, no Proton needed.', {
    installed: { tag: '0.3.1', asset: 'source', sha256: 'b'.repeat(64), installedAt: at(18, 12), built: { gitRef: 'main', commit: 'c'.repeat(40) } }, present: true, buildFiles: true,
    cost: 'It is built on this computer, which takes about 15 minutes.',
  }),
  listed('vodka', 'VODKA', 'https://github.com/example/vodka', 'VIctory-based runtime with FSR.', { retired: 'Its developer ended the project on 24 December 2026. An installed copy keeps working.' }),
]
export const found: FoundRuntime[] = []
/** What came after the installed version of LarpCity. */
export const newer: PublishedVersion[] = [
  { id: 'v1.9.1', version: 'v1.9.1', prerelease: false, released: '2026-12-22', size: 1_290_000_000,
    changelog: '## Fixed\n\n- Radio stations keep playing after a mission\n- The map opens faster on the first start\n\n## Known\n\n- HDR needs a display that reports it' },
]

const mod = (id: string, name: string, version: string, enabled = true, settings: string[] = [], more: Partial<ProfileModView> = {}) => ({
  id, name, version, enabled, digest: id.padEnd(64, '0'), consent: 'granted' as const, declaration: 'thisRelease' as const, plugins: [`${id}.asi`], missing: false, newer: null, settings, previous: null, locked: false, ...more,
})
export const mods: ModsView = {
  problem: null, detached: [], installation: 'larpcity.1',
  installations: [
    { installationId: 'larpcity.1', runtimeId: larp.id, name: 'LarpCity', version: 'v1.9.0', root: larp.root, active: true, supported: true, profiles: 2,
      availability: { state: 'available', contract: { adapterId: 'larpcity', release: 'v1.9.0', asiHosts: [], requiresConsent: true, mechanism: 'runtime-declared' } } },
    { installationId: 'cnf-v117-amd.1', runtimeId: cnf.id, name: 'CNF v1.1.7', version: 'v117-amd', root: cnf.root, active: true, supported: false, profiles: 0,
      availability: { state: 'noLoader', reason: 'This build has no mod loader.' } },
  ],
  library: [['cinecam', 'CineCam', '2.4.0'], ['companion-pets', 'Companion Pets', '1.1.3'], ['controller-icons', 'Controller Icons', '2.9'], ['chaos-vi', 'Chaos VI', '1.8']].map(([id, name, version]) => ({
    id, name, versions: [{ digest: id.padEnd(64, '0'), name, version, source: { kind: 'archive' as const, name: `${id}.zip`, asset: 'a' }, importedAt: at(20, 15), totalBytes: 4_300_000,
      files: 12, plugins: [`${id}.asi`], dataFiles: 11, manifest: null, usedBy: [{ installationId: 'larpcity.1', profile: 'Default', detached: false }], deployed: true }],
  })),
  profiles: { installationId: 'larpcity.1', supported: true, selected: 'default', profiles: [
    { id: 'default', name: 'Default', created: at(20, 15), updated: at(24, 15),
      mods: [mod('cinecam', 'CineCam', '2.4.0'), mod('companion-pets', 'Companion Pets', '1.1.3', true, ['companion-pets.ini'], { previous: { version: '1.1.0' } }), mod('controller-icons', 'Controller Icons', '2.9'), mod('chaos-vi', 'Chaos VI', '1.8', false, ['chaos-vi/effects.ini', 'chaos-vi/timer.ini'])],
      plan: { issues: [], loadOrder: [{ file: 'cinecam.asi', modId: 'cinecam' }, { file: 'companion-pets.asi', modId: 'companion-pets' }], staged: 34, deployable: true },
      deployment: null, deploymentProblem: null },
    { id: 'chaos', name: 'Chaos night', created: at(21, 15), updated: at(21, 15), mods: [], plan: { issues: [], loadOrder: [], staged: 0, deployable: true }, deployment: null, deploymentProblem: null },
  ] },
}
export const preview: PreviewView = {
  source: { kind: 'archive', name: 'bank-heist-1.2.zip' }, packageRoot: 'bank-heist', proposedId: 'bank-heist', idEditable: true, digest: 'd'.repeat(64), totalBytes: 9_800_000,
  files: [{ path: 'BankHeist.asi', size: 812_000, class: 'nativePlugin' }, { path: 'bank-heist/vaults.json', size: 24_000, class: 'data' }], problems: [], manifest: null,
  existing: null, otherVersions: [], importable: true,
}

const GAMES: [string, number, string[]][] = [['vi', 148, ['Game folder']], ['larpcity', 9.4, ['LarpCity v1.9.0']], ['pengvin', 3.1, ['PengVIn 0.3.1']], ['old-prefix', 21, []]]
const usage: DiskUsage = {
  scanned: at(25, 17), dataPath: '/home/lucia/.local/share/vi-launcher', gamesPath: HOME,
  launcher: [['backups', 'Save backups', 1.2], ['mods', 'Mods', .4], ['traces', 'Session recordings', .1]].map(([id, label, size]) => ({ id: String(id), label: String(label), bytes: Number(size) * GIB })),
  games: GAMES.map(([name, size, uses]) => ({ name, path: `${HOME}/${name}`, bytes: size * GIB, complete: true, uses })),
}
const trace: SessionTrace = {
  samples: Array.from({ length: 60 }, (_, second) => ({
    atMs: second * 5000, frameMs: 14 + 3 * Math.sin(second / 5), cpuPrepMs: 4, realFps: 71, generatedFps: null, ramBytes: 8 * GIB, vramBytes: (10 + second / 40) * GIB, gttBytes: 2 * GIB,
    hostAvailable: 12 * GIB, hostPsiSome: .4, hostPsiFull: .1, swapInPages: 0, swapOutPages: 0,
  })) as unknown as SessionTrace['samples'],
  hitches: [{ atMs: 92_340, frameUs: 71_000 }],
}

export const answers: Record<string, unknown> = {
  setup_data: setup,
  session_status: makeStatus({ history, logs }),
  preflight: makePreflight({ runtime: larp.id }),
  latest_saves: null,
  launcher_update_view: makeLauncherUpdate({ installed: '0.9.5', installedPrerelease: false, channel: 'stable', status: 'upToDate', lastChecked: at(25, 9), othersChecked: at(25, 9) }),
  mods_all_updates: [],
  runtime_catalog: catalog,
  refresh_runtime_catalog: false,
  runtime_versions: [
    { id: 'v2.0-rc.1', version: 'v2.0-rc.1', prerelease: true, released: '2026-12-23', size: 1_340_000_000, changelog: '- A new renderer for Intel cards', here: null },
    { ...newer[0], here: null },
    { id: 'v1.9.0', version: 'v1.9.0', prerelease: false, released: '2026-12-20', size: 1_290_000_000, changelog: '- Mods can declare their settings files', here: 'present' },
    { id: 'v1.8.2', version: 'v1.8.2', prerelease: false, released: '2026-12-11', size: 1_270_000_000, changelog: '', here: 'previous' },
    { id: 'v1.8.0', version: 'v1.8.0', prerelease: false, released: '2026-12-02', size: 1_260_000_000, changelog: '- First version with FSR 4', here: null },
  ] satisfies RuntimeVersion[],
  found_runtimes: found,
  runtime_install_progress: { id: 'victory-bogdy', phase: 'Downloading', received: 181 * 1024 ** 2, total: 292 * 1024 ** 2 },
  protons: { chosen: null, found: [{ name: 'GE-Proton11-16', path: '/home/lucia/.steam/GE-Proton11-16' }] },
  mods_state: mods,
  mods_preview: preview,
  ...modAnswers,
  saves: [
    [
      makeProfile({ id: 'larpcity', runtime: ['LarpCity'], acceptsSaves: true, newestSave: at(24, 21, 40), inventory: { files: 14, bytes: 6_100_000 } }),
      makeProfile({ id: 'pengvin', runtime: ['PengVIn'], acceptsSaves: true, newestSave: at(21, 23, 10), inventory: { files: 11, bytes: 5_300_000 } }),
      makeProfile({ id: 'cnf', runtime: ['CNF v1.1.7'], available: false, inventory: null, newestSave: null }),
      makeProfile({ id: 'larpcity-modded-default', runtime: ['LarpCity with mods, Default'], modded: true, newestSave: at(20, 18, 2) }),
    ],
    [
      makeBackup({ id: '1-larpcity', profile: 'larpcity', created: at(24, 20, 28), inventory: { files: 14, bytes: 6_100_000 }, installationId: 'larpcity.1' }),
      makeBackup({ id: '2-larpcity', profile: 'larpcity', created: at(23, 19, 2), inventory: { files: 14, bytes: 6_000_000 }, installationId: 'larpcity.1' }),
      makeBackup({ id: '3-larpcity', profile: 'larpcity', created: at(20, 12, 4), reason: 'Manual backup', name: 'Before the last mission', inventory: { files: 12, bytes: 5_200_000 }, installationId: 'larpcity.1' }),
    ],
  ],
  plan_save_migration: { additions: 1, overridable: 0, items: [
    { container: '7952987A/saves/slot-1', action: 'Add', fromVersion: 21, toVersion: null, writeVersion: 21, overridable: false, bytes: 400_000, reason: 'Newer than the one that is there' },
    { container: '7952987A/saves/slot-2', action: 'Identical', fromVersion: 9, toVersion: 9, writeVersion: null, overridable: false, bytes: 400_000, reason: 'The same save is there already' },
  ] },
  runtime_shortcuts: { menu: true, steam: false, steamNote: null },
  inspect_backup: [{ name: '7952987A/saves/slot-1/manifest', bytes: 912 }, { name: '7952987A/saves/slot-1/player', bytes: 402_000 }],
  disk_usage: usage,
  session_trace: trace,
  session_log: logs,
  saved_benchmarks: [],
  saved_artifacts: [{ id: 'r1', archived: false, name: 'larpcity-2026-12-23.rec', kind: 'Input recording', bytes: 12_000_000, modified: at(23, 20) }],
  cnf_telemetry_sources: [],
  find_game: [`${HOME}/vi`],
  first_run: { gameDirectory: `${HOME}/vi`, gameFilesFound: true, runtime: null, imported: false },
}
