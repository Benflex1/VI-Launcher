import type { LauncherUpdate, PlayState, Setup } from '@/lib/api'
import { makeLatestSaves, makeLauncherUpdate, makePreflight, makeStatus, newerRelease } from '@/test/fixtures'
import { active, catalog, cnf, found, history, larp, logs, mods, newer, setup } from './answers'
import { native, updates } from './mods'
import type { Hand } from './main'

type Case = { answers?: Record<string, unknown>; show?: (hand: Hand) => Promise<unknown> }

const never = () => new Promise(() => undefined)
const play = (play: PlayState, more: Parameters<typeof makeStatus>[0] = {}) => ({ session_status: makeStatus({ history, logs, ...more, play }) })
const withSetup = (more: Partial<Setup>) => ({ setup_data: { ...setup, ...more } })
const on = (page: string, then?: Case['show'], answers?: Case['answers']): Case =>
  ({ answers, show: async hand => { await hand.open(page); await then?.(hand) } })
const ownUpdate = (more: Partial<LauncherUpdate> = {}) => makeLauncherUpdate({
  installed: '0.11.0', status: 'available', available: { ...newerRelease, version: '0.12.0', name: 'Pierhead v0.12.0', prerelease: false },
  installedPrerelease: false, channel: 'stable', lastChecked: 1_798_190_000, othersChecked: 1_798_190_000, ...more,
})
const newVersion = (install: Partial<LauncherUpdate['install']> = {}) => ({ launcher_update_view: ownUpdate({ install: { ...makeLauncherUpdate().install, ...install } }) })
/** A runtime of the user's own, which can be removed. */
const own = (folderStays: string | null) => withSetup({ runtimes: setup.runtimes.map(runtime => runtime.id === cnf.id ? { ...runtime, trust: 'user', removal: { folderStays } } : runtime) })
/** More than the list has room for, some with names that need two lines. */
const many = withSetup({ runtimes: [...setup.runtimes, ...['v1.1.7-amd + PR #595', 'stable-4.2-rc1 with a name of its own', 'stable-4.1', 'stable-4', 'v1.1.6-amd', 'v1.1.5', 'v1.1.4-nvidia', 'v1.1.3']
  .map((version, at) => ({ ...cnf, id: `cnf-${at}`, name: `CNF ${version}`, version, root: `/home/lucia/Games/cnf-${at}`, needsAcceptance: at % 2 === 0 }))] })
const firstRun = { ...withSetup({ needsSetup: true, runtimes: [], installations: [], prefs: { selected: '', settings: {} } }), runtime_catalog: catalog.map(runtime => ({ ...runtime, installed: null })) }
const missing = { downloads: [{ name: 'umu-launcher', size: 0 }], packages: ['bubblewrap', 'zstd'], command: 'pkexec pacman -S --needed --noconfirm bubblewrap zstd', help: null, optional: false }

/** CineCam brought Hookline along. */
/** The mods as they were before `updates`. */
const older = { ...mods, profiles: { ...mods.profiles!, profiles: mods.profiles!.profiles.map(profile => ({ ...profile, mods: profile.mods.map(mod => ({
  ...mod, enabled: true, version: updates.find(update => update.offer.id === mod.id)?.offer.steps[0].replaces?.version ?? mod.version })) })) } }
/** Runtimes, mods and Pierhead have newer versions. */
const newVersions = {
  ...newVersion({ kind: 'package' }), mods_updates: updates, mods_state: older, mods_all_updates: [{ installation: 'larpcity.1', name: 'LarpCity', updates }],
  runtime_catalog: catalog.map(runtime => runtime.id === 'larpcity' ? { ...runtime, newer } : runtime.id === 'pengvin' ? { ...runtime, stays: true } : runtime),
}
const needing = { ...mods, library: [
  ...mods.library.map(mod => mod.id === 'cinecam' ? { ...mod, versions: mod.versions.map(version => ({ ...version, manifest: { requires: ['hookline'] } })) } : mod),
  { ...mods.library[0], id: 'hookline', name: 'Hookline', versions: mods.library[0].versions.map(version => ({ ...version, digest: 'hookline' })) },
], profiles: { ...mods.profiles!, profiles: mods.profiles!.profiles.map(profile => ({ ...profile, mods: [...profile.mods, { ...profile.mods[0], id: 'hookline', name: 'Hookline', digest: 'hookline', version: '3.2.1' }].filter(mod => profile.mods.length && mod) })) } }

/** Every state a page can be in that looks different. */
export const cases: Record<string, Case> = {
  play: {},
  'play-choose': { show: hand => hand.press('Runtime') },
  'play-presets': { show: hand => hand.press('Graphics preset') },
  'play-more': { show: hand => hand.press('More ways to start') },
  'play-saves': { answers: { ...withSetup({ playWithMods: false }), latest_saves: makeLatestSaves({ target: larp.profile, name: 'PengVIn' }) } },
  'play-checks': { answers: { preflight: makePreflight({ runtime: larp.id, checks: [
    { id: 'memory', label: 'System memory', state: 'Warn', detail: '3.1 GiB free. The game takes about 9 GiB; close other programs first.' },
    { id: 'controller', label: 'Controller', state: 'Ok', detail: 'Xbox controller' },
  ] }) } },
  'play-running': { answers: play({ state: 'running' }, { active }) },
  'play-preparing': { answers: play({ state: 'preparing', task: 'shaders', phase: 'Preparing shaders', received: 9874, total: 25985 }) },
  'play-set-up': { answers: play({ state: 'setupMissing', missing }) },
  'play-accept': { answers: { ...play({ state: 'blocked', fix: 'accept', reason: 'Its files changed.' }), ...withSetup({ runtimes: [{ ...larp, needsAcceptance: true }] }) } },
  'play-no-game': { answers: play({ state: 'blocked', fix: 'gameFolder', reason: 'The game was not found in /home/lucia/Games/vi. Choose the folder that contains game_scarlett_master.exe.' }) },
  'play-failed': { answers: play({ state: 'failed', session: history[2].id, reason: 'The game stopped by itself. Its log ends with a segmentation fault.', mods: null }, { history: history.slice(2) }) },
  'play-failed-version': { answers: play({ state: 'failed', session: history[2].id, reason: 'The game stopped by itself. Its log ends with a segmentation fault.', mods: null, previous: 'v1.8.2' }, { history: history.slice(2) }) },
  'play-failed-mods': { answers: play({ state: 'failed', session: history[2].id, reason: 'The game stopped by itself. Its log ends with a segmentation fault.', mods: { compared: true, undo: 'both', changed: [
    { name: 'Storm Season', version: '1.6', updated: true, versionBefore: '1.5' }, { name: 'Neon Nights', version: '0.9', updated: false, versionBefore: null },
  ] } }, { history: history.slice(2) }) },
  graphics: on('Graphics', hand => hand.press('Memory and compatibility')),
  'graphics-changed': on('Graphics', undefined, withSetup({ prefs: { selected: larp.id, settings: { [larp.id]: { preset: 'Custom', mode: '1080p', options: { sharpening: 'high', fps: '60' }, env: { DXVK_HUD: 'fps' } } } } })),
  runtimes: on('Runtimes', hand => hand.see('VIctory Bogdy')),
  'runtimes-many': on('Runtimes', hand => hand.see('CNF v1.1.7-amd + PR #595'), many),
  'runtimes-one': on('Runtimes', async hand => { await hand.press('LarpCity'); await hand.press('Technical details'); await hand.press('More about LarpCity') }),
  'runtimes-newer': on('Runtimes', hand => hand.press('LarpCity'), { runtime_catalog: newVersions.runtime_catalog }),
  'runtimes-versions': on('Runtimes', async hand => { await hand.press('LarpCity'); await hand.press('All versions'); await hand.press('v1.9.1') }),
  'runtimes-trust': on('Runtimes', async hand => { await hand.press('VIctory Bogdy'); await hand.press('Install VIctory Bogdy') }),
  'runtimes-installing': on('Runtimes', async hand => {
    await hand.press('VIctory Bogdy')
    await hand.press('Install VIctory Bogdy')
    await hand.press('I trust it, install')
    await hand.see('Downloading')
  }, { install_runtime: never }),
  'runtimes-ended': on('Runtimes', hand => hand.press('VODKA')),
  'runtimes-folder': on('Runtimes', async hand => { await hand.press('Use one from a folder'); await hand.press('Type the path') },
    withSetup({ removed: [{ runtimeId: 'cnf-v118', name: 'CNF v118', root: '/home/lucia/Games' }] })),
  'runtimes-own': on('Runtimes', async hand => { await hand.press(cnf.name); await hand.press(`More about ${cnf.name}`) }, own(null)),
  'runtimes-own-stays': on('Runtimes', async hand => { await hand.press(cnf.name); await hand.press(`More about ${cnf.name}`) }, own('Its folder also holds the game, so it stays.')),
  'runtimes-delete-own': on('Runtimes', async hand => { await hand.press(cnf.name); await hand.press(`More about ${cnf.name}`); await hand.press(`Delete ${cnf.name}`) }, own(null)),
  'runtimes-missing': on('Runtimes', hand => hand.press('Missing installations'), withSetup({ detached: [{ installationId: 'larpcity.0', runtimeId: larp.id, root: '/mnt/old-disk/Games/larpcity', backups: 3, accepted: true }] })),
  mods: on('Mods', hand => hand.see('CineCam')),
  'mods-attention': on('Mods', hand => hand.press('Advanced'), { mods_state: { ...mods, profiles: { ...mods.profiles!, profiles: mods.profiles!.profiles.map(profile => ({ ...profile, plan: {
    ...profile.plan, deployable: false, issues: [
      { kind: 'fileCollision', path: 'shared/config.ini', mods: ['cinecam', 'companion-pets'], winner: null, blocking: true },
      { kind: 'missingDependency', id: 'chaos-vi', requires: 'vise', installedButDisabled: false, blocking: true },
    ] } })) } } }),
  'mods-import': on('Mods', async hand => { await hand.press('Add a mod'); await hand.press('From an archive…'); await hand.see('Let this mod run code') }, { 'plugin:dialog|open': '/home/lucia/Downloads/bank-heist-1.2.zip' }),
  'mods-share': on('Mods', async hand => { await hand.press('Share these mods'); await hand.see('Send this line') }),
  'mods-add-list': on('Mods', async hand => { await hand.press('Add a mod'); await hand.press('From a shared list…'); await hand.type('The line somebody shared with you', 'vi-mods/1 storm-season@1.5#aaaaaaaaaaaaaaaa'); await hand.see('Left out') }),
  'mods-elsewhere': on('Mods', async hand => { await hand.press('Use them on another runtime'); await hand.see('Left out') },
    { mods_state: { ...mods, installations: ['LarpCity', 'VIctory Bogdy', 'PengVIn'].map((name, at) => ({ ...mods.installations[0], name, installationId: at ? `other.${at}` : mods.installations[0].installationId })) } }),
  'mods-empty': on('Mods', async hand => { await hand.press('Installed'); await hand.see('No mods installed') }, { mods_state: { ...mods, library: [], profiles: { ...mods.profiles!, profiles: mods.profiles!.profiles.map(profile => ({ ...profile, mods: [] })) } } }),
  'mods-left': on('Mods', async hand => { await hand.press('Remove CineCam'); await hand.see('Nothing else needs') }, { mods_state: needing }),
  'mods-updates': on('Mods', async hand => { await hand.see('3 updates'); await hand.press('What is new') }, { mods_updates: updates, mods_state: older }),
  'mods-updating': on('Mods', async hand => { await hand.press('Update 2 mods'); await hand.see('Downloading') },
    { mods_updates: updates, mods_state: older, mods_accept_offer: never, runtime_install_progress: { id: 'mod:cinecam', phase: 'Downloading CineCam', received: 610 * 1024, total: 1900 * 1024 } }),
  'mod-moved': on('Mods', async hand => { await hand.press('Look at Chaos VI'); await hand.see('no longer from') },
    { mods_updates: updates, mods_state: older, mods_offer: updates[2].offer }),
  'mod-back': on('Mods', async hand => { await hand.press('Companion Pets 1.1.3'); await hand.see('Go back to') }),
  browse: on('Mods', async hand => { await hand.press('Browse'); await hand.see('Storm Season') }),
  'browse-one': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Storm Season'); await hand.see('Also installs'); await hand.press('Earlier versions') }),
  'browse-installing': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Dial In'); await hand.see('Also installs'); await hand.press('Install'); await hand.see('Downloading') },
    { mods_accept_offer: never, runtime_install_progress: { id: 'mod:dial-in', phase: 'Downloading Hookline', received: 610 * 1024, total: 1400 * 1024 } }),
  'browse-installed': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Companion Pets'); await hand.see('Show installed mods') }),
  'browse-nothing': on('Mods', async hand => { await hand.press('Browse'); await hand.type('Search mods', 'submarine'); await hand.see('No mod matches') }),
  'browse-offline': on('Mods', async hand => { await hand.press('Browse'); await hand.see('could not be read') },
    { mods_catalogue: { list: 'windows', generated: null, mods: [], unavailable: null }, mods_refresh_catalogue: () => { throw 'GitHub could not be reached. Check the network connection.' } }),
  'browse-native': on('Mods', async hand => { await hand.press('Browse'); await hand.see('does not vouch') }, native),
  'browse-native-one': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Storm Season'); await hand.see('exactly this code') }, native),
  'browse-native-plain': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Two Lanes'); await hand.see('exactly this code') }, native),
  'browse-native-building': on('Mods', async hand => { await hand.press('Browse'); await hand.press('Storm Season'); await hand.see('exactly this code'); await hand.press('Install'); await hand.see('part 41') },
    { ...native, mods_accept_offer: never, runtime_install_progress: { id: 'mod:storm-season', phase: 'Building', received: 41, total: 96 } }),
  'browse-none': on('Mods', async hand => { await hand.press('Browse'); await hand.see('No mods to browse') },
    { mods_catalogue: { list: 'windows', generated: null, mods: [], unavailable: 'This version of the runtime has no mod loader.' } }),
  saves: on('Saves', hand => hand.see('PengVIn')),
  'saves-one': on('Saves', async hand => { await hand.press('LarpCity'); await hand.press('More about the backup of 24 Dec 2026'); await hand.press('Show its files') }),
  'saves-name': on('Saves', async hand => { await hand.press('LarpCity'); await hand.press('Create backup'); await hand.see('A name helps') }),
  'saves-add': on('Saves', async hand => { await hand.press('LarpCity'); await hand.press('Add latest saves'); await hand.see('already present') }),
  'saves-disk': on('Saves', async hand => { await hand.press('Disk usage'); await hand.press('Scan disk usage'); await hand.see('old-prefix') }),
  diagnostics: on('Diagnostics', hand => hand.press('All numbers'), play({ state: 'running' }, { active })),
  'diagnostics-sessions': on('Diagnostics', async hand => {
    await hand.press('Sessions')
    for (const box of document.querySelectorAll<HTMLElement>('main input[type=checkbox]')) if (/2[34] Dec/.test(box.ariaLabel ?? '')) box.click()
    await hand.press('Timeline')
    await hand.see('Session timeline')
  }),
  'diagnostics-report': { show: async hand => { await hand.press('Full report'); await hand.see('Session timeline') } },
  'diagnostics-recordings': on('Diagnostics', hand => hand.press('Recordings')),
  settings: on('Settings', hand => hand.press('Advanced')),
  updates: on('Settings', async hand => { await hand.press('Open updates'); await hand.see('5 updates') }, newVersions),
  'updates-notes': on('Settings', async hand => { await hand.press('Open updates'); await hand.see('5 updates'); for (const notes of document.querySelectorAll<HTMLElement>('main .update summary')) notes.click() }, newVersions),
  'updates-running': on('Settings', async hand => { await hand.press('Open updates'); await hand.press('Update 4 of 5'); await hand.see('Downloading') },
    { ...newVersions, install_runtime: never }),
  'updates-problems': on('Settings', async hand => { await hand.press('Open updates'); await hand.press('Check for updates'); await hand.see('did not answer') }, { ...newVersions, check_updates: {
    launcher: ownUpdate({ available: null, status: 'upToDate', error: 'Cannot reach api.github.com. Check your internet connection, VPN or proxy and try again.' }),
    problems: [{ name: 'VIctory Bogdy', reason: 'git.victorybogdy.com did not answer in time.' }] } }),
  'updates-none': on('Settings', async hand => { await hand.press('Open updates'); await hand.press('Look once a day') }),
  'updates-restart': on('Settings', hand => hand.press('Open updates'), newVersion({ ready: '0.12.0', previous: '/home/lucia/.local/share/vi-launcher/launcher-update/previous.AppImage' })),
  'updates-by-hand': on('Settings', hand => hand.press('Open updates'), newVersion({ kind: 'other' })),
  'first-run': { answers: firstRun, show: hand => hand.see('Make sure VIctory Bogdy is safe') },
  'first-run-choose': { answers: { ...firstRun, find_game: ['/home/lucia/Games/vi', '/mnt/games/vi-copy'] }, show: async hand => {
    await hand.press('Choose another')
    await hand.press('I already have a runtime')
  } },
  'first-run-installing': { answers: { ...firstRun, install_runtime: never }, show: async hand => { await hand.press('I trust it, install'); await hand.see('Downloading') } },
  'first-run-found': { answers: { ...firstRun, found_runtimes: [...found, { id: 'pengvin', name: 'PengVIn', root: '/home/lucia/.local/share/pengvin', problem: null }] }, show: hand => hand.see('Found on this computer') },
  toast: { answers: { ...play({ state: 'ready' }), session_status: makeStatus({ history, notice: 'The mods could not be prepared. Choose which shared/config.ini to use on the Mods page.' }) }, show: hand => hand.see('could not be prepared') },
}
