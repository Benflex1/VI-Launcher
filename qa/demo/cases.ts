import type { LauncherUpdate, PlayState, Setup } from '@/lib/api'
import { makeLatestSaves, makeLauncherUpdate, makePreflight, makeStatus, newerRelease } from '@/test/fixtures'
import { active, catalog, found, history, larp, logs, mods, setup } from './answers'
import type { Hand } from './main'

type Case = { answers?: Record<string, unknown>; show?: (hand: Hand) => Promise<unknown> }

const never = () => new Promise(() => undefined)
const play = (play: PlayState, more: Parameters<typeof makeStatus>[0] = {}) => ({ session_status: makeStatus({ history, logs, ...more, play }) })
const withSetup = (more: Partial<Setup>) => ({ setup_data: { ...setup, ...more } })
const on = (page: string, then?: Case['show'], answers?: Case['answers']): Case =>
  ({ answers, show: async hand => { await hand.open(page); await then?.(hand) } })
const newVersion = (install: Partial<LauncherUpdate['install']> = {}) => ({ launcher_update_view: makeLauncherUpdate({
  installed: '0.11.0', status: 'available', available: { ...newerRelease, version: '0.12.0', name: 'VI Launcher v0.12.0', prerelease: false },
  installedPrerelease: false, channel: 'stable', lastChecked: 1_798_190_000, install: { ...makeLauncherUpdate().install, ...install },
}) })
const firstRun = { ...withSetup({ needsSetup: true, runtimes: [], installations: [], prefs: { selected: '', settings: {} } }), runtime_catalog: catalog.map(runtime => ({ ...runtime, installed: null })) }
const missing = { downloads: [{ name: 'umu-launcher', size: 0 }], packages: ['bubblewrap', 'zstd'], command: 'pkexec pacman -S --needed --noconfirm bubblewrap zstd', help: null, optional: false }

/** Every state a page can be in that looks different. */
export const cases: Record<string, Case> = {
  play: {},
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
  'play-failed': { answers: play({ state: 'failed', session: history[2].id, reason: 'The game stopped by itself. Its log ends with a segmentation fault.' }, { history: history.slice(2) }) },
  graphics: on('Graphics', hand => hand.press('Memory and compatibility')),
  'graphics-changed': on('Graphics', undefined, withSetup({ prefs: { selected: larp.id, settings: { [larp.id]: { preset: 'Custom', mode: '1080p', options: { sharpening: 'high', fps: '60' }, env: { DXVK_HUD: 'fps' } } } } })),
  runtimes: on('Runtimes', hand => hand.see('VIctory Bogdy')),
  'runtimes-one': on('Runtimes', async hand => { await hand.press('LarpCity'); await hand.press('Revision and checksums') }),
  'runtimes-trust': on('Runtimes', async hand => { await hand.press('VIctory Bogdy'); await hand.press('Install VIctory Bogdy') }),
  'runtimes-installing': on('Runtimes', async hand => {
    await hand.press('VIctory Bogdy')
    await hand.press('Install VIctory Bogdy')
    await hand.press('I trust it, install')
    await hand.see('Downloading')
  }, { install_runtime: never }),
  'runtimes-ended': on('Runtimes', hand => hand.press('VODKA')),
  'runtimes-folder': on('Runtimes', async hand => { await hand.press('Use one from a folder'); await hand.press('Type the path') }),
  'runtimes-missing': on('Runtimes', hand => hand.press('Missing installations'), withSetup({ detached: [{ installationId: 'larpcity.0', runtimeId: larp.id, root: '/mnt/old-disk/Games/larpcity', backups: 3, accepted: true }] })),
  mods: on('Mods', hand => hand.see('CineCam')),
  'mods-attention': on('Mods', hand => hand.press('Advanced'), { mods_state: { ...mods, profiles: { ...mods.profiles!, profiles: mods.profiles!.profiles.map(profile => ({ ...profile, plan: {
    ...profile.plan, deployable: false, issues: [
      { kind: 'fileCollision', path: 'shared/config.ini', mods: ['cinecam', 'companion-pets'], winner: null, blocking: true },
      { kind: 'missingDependency', id: 'chaos-vi', requires: 'vise', installedButDisabled: false, blocking: true },
    ] } })) } } }),
  'mods-import': on('Mods', async hand => { await hand.press('Choose archive…'); await hand.see('Let this mod run code') }, { 'plugin:dialog|open': '/home/lucia/Downloads/bank-heist-1.2.zip' }),
  saves: on('Saves', hand => hand.see('PengVIn')),
  'saves-one': on('Saves', async hand => { await hand.press('LarpCity'); await hand.press('24 Dec 2026'); await hand.press('Inspect files') }),
  'saves-add': on('Saves', async hand => { await hand.press('LarpCity'); await hand.press('Add latest saves'); await hand.see('already present') }),
  'saves-disk': on('Saves', async hand => { await hand.press('Disk usage'); await hand.press('Scan disk usage'); await hand.see('old-prefix') }),
  diagnostics: on('Diagnostics', undefined, play({ state: 'running' }, { active })),
  'diagnostics-sessions': on('Diagnostics', async hand => {
    await hand.press('Sessions')
    for (const box of document.querySelectorAll<HTMLElement>('main input[type=checkbox]')) if (/2[34] Dec/.test(box.ariaLabel ?? '')) box.click()
    await hand.press('Timeline')
    await hand.see('Session timeline')
  }),
  'diagnostics-recordings': on('Diagnostics', hand => hand.press('Recordings')),
  settings: on('Settings', hand => hand.press('Advanced')),
  updates: on('Settings', async hand => { await hand.press('Updates'); await hand.press('Release notes'); await hand.press('Update from a terminal instead') }, newVersion()),
  'updates-running': on('Settings', async hand => { await hand.press('Updates'); await hand.press('Update and restart'); await hand.see('Downloading') },
    { ...newVersion(), install_launcher_update: never }),
  'updates-restart': on('Settings', hand => hand.press('Updates'), newVersion({ ready: '0.12.0', previous: '/home/lucia/.local/share/vi-launcher/launcher-update/previous.AppImage' })),
  'updates-by-hand': on('Settings', hand => hand.press('Updates'), newVersion({ kind: 'other' })),
  'first-run': { answers: firstRun, show: hand => hand.see('Make sure VIctory Bogdy is safe') },
  'first-run-choose': { answers: { ...firstRun, find_game: ['/home/lucia/Games/vi', '/mnt/games/vi-copy'] }, show: async hand => {
    await hand.press('Choose another')
    await hand.press('I already have a runtime')
  } },
  'first-run-installing': { answers: { ...firstRun, install_runtime: never }, show: async hand => { await hand.press('I trust it, install'); await hand.see('Downloading') } },
  'first-run-found': { answers: { ...firstRun, found_runtimes: [...found, { id: 'pengvin', name: 'PengVIn', root: '/home/lucia/.local/share/pengvin', problem: null }] }, show: hand => hand.see('Found on this computer') },
  toast: { answers: { ...play({ state: 'ready' }), session_status: makeStatus({ history, notice: 'The mods could not be prepared. Choose which shared/config.ini to use on the Mods page.' }) }, show: hand => hand.see('could not be prepared') },
}
