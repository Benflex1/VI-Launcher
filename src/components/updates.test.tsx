import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'
import { api, type CatalogRuntime, type LauncherUpdate } from '@/lib/api'
import { modsApi, type Installed, type Offer, type RuntimeUpdates, type Update } from '@/lib/mods'
import { useModInstalls } from './mod-browser'
import { useRuntimeInstalls } from './runtime-install'
import { UpdatesPage, useUpdates } from './updates'
import { makeLauncherUpdate, newerRelease } from '@/test/fixtures'
import { actionsOf, choose, optionsOf, pick } from '@/test/menus'

const run = async (action: () => Promise<void>) => { await action() }
const available = (overrides: Partial<LauncherUpdate> = {}) =>
  makeLauncherUpdate({ status: 'available', available: newerRelease, lastChecked: 1_800_000_000, othersChecked: 1_800_000_000, ...overrides })
const installedBy = (install: Partial<LauncherUpdate['install']>) =>
  available({ install: { ...makeLauncherUpdate().install, ...install } })

const larp = (more: Partial<CatalogRuntime> = {}): CatalogRuntime => ({
  id: 'larpcity', name: 'LarpCity', url: 'https://git.larpcity.xyz/larpcity/larp', summary: '', note: null,
  installed: { tag: 'v1.3', asset: 'a', sha256: '', installedAt: 0 },
  newer: [
    { id: 'v1.4.1', version: 'v1.4.1', prerelease: false, released: '2026-12-24', size: 1024 ** 3, changelog: '- The radio plays again' },
    { id: 'v1.4', version: 'v1.4', prerelease: false, released: '2026-12-20', size: 1024 ** 3, changelog: '' },
  ], ...more,
})
const penguin = larp({ id: 'pengvin', name: 'PengVIn' })
const mod = (id: string, name: string, plain = true, more: Partial<Offer> = {}): Update => ({
  plain, card: null, notes: [{ version: '1.6', released: '2026-12-24', size: 2048, changelog: `- ${name} got better` }],
  offer: { installation: 'larpcity.1', id, name, identity: `new-${id}`, download: 2048, turnsOff: [], sharedHotkeys: [], missing: null, steps: [{
    id, name, author: '', homepage: `https://github.com/new/${id}`, license: 'MIT', version: '1.6', download: 2048, built: false, digest: null, asset: 'a',
    replaces: { version: '1.5', listed: true, movedFrom: plain ? null : `https://github.com/old/${id}` } }], ...more },
})
const done = (name: string): Installed => ({ name, profile: 'Default', enabled: true, issues: [], kept: false }) as unknown as Installed

type World = { update?: LauncherUpdate | null; catalog?: CatalogRuntime[]; mods?: Update[]; playing?: boolean; mock?: boolean; back?: () => void; openMod?: () => void }

function Shell({ playing = false, mock = false, back = vi.fn(), openMod = vi.fn() }: World) {
  const [said, setSaid] = useState('')
  const installs = useRuntimeInstalls({ say: setSaid, onInstalled: async () => undefined, onDeleted: vi.fn() })
  const modInstalls = useModInstalls({ say: setSaid, onInstalled: async () => true })
  const updates = useUpdates({ on: !mock, atMods: false, installs, modInstalls, say: (text, error) => setSaid(`${error ? 'Problem: ' : ''}${text}`) })
  return <><UpdatesPage updates={updates} installs={installs} modInstalls={modInstalls} run={run} pending={false} playing={playing} mock={mock} back={back} openMod={openMod} />
    <output>{said}</output><p>Count {updates.count}</p></>
}

/** What is newer now. Tests change it the way an install does. */
let world: { catalog: CatalogRuntime[]; mods: Update[] }
/** The page with this much to update; `order` tells what was asked of the back end. */
async function mount({ update = makeLauncherUpdate(), catalog = [], mods = [], ...rest }: World = {}) {
  world = { catalog, mods }
  const order: string[] = []
  vi.spyOn(api, 'launcherUpdate').mockImplementation(async () => { if (!update) throw 'busy'; return update })
  vi.spyOn(api, 'runtimeCatalog').mockImplementation(async () => world.catalog)
  vi.spyOn(api, 'foundRuntimes').mockResolvedValue([])
  vi.spyOn(modsApi, 'allUpdates').mockImplementation(async (): Promise<RuntimeUpdates[]> => world.mods.length ? [{ installation: 'larpcity.1', name: 'LarpCity', updates: world.mods }] : [])
  vi.spyOn(modsApi, 'updates').mockImplementation(async () => world.mods)
  const check = vi.spyOn(api, 'checkUpdates').mockImplementation(async () => ({ launcher: update!, problems: [] }))
  const runtime = vi.spyOn(api, 'installRuntime').mockImplementation(async (id, _url, _trusted, _command, version) => {
    order.push(id)
    world.catalog = world.catalog.map(runtime => runtime.id === id ? { ...runtime, newer: [] } : runtime)
    return { id, tag: version ?? '', unchanged: false }
  })
  const accept = vi.spyOn(modsApi, 'acceptOffer').mockImplementation(async offer => {
    order.push(offer.id)
    world.mods = world.mods.filter(update => update.offer.id !== offer.id)
    return done(offer.name)
  })
  const own = vi.spyOn(api, 'installLauncherUpdate').mockImplementation(async () => { order.push('pierhead'); return { ...update!, install: { ...update!.install, ready: newerRelease.version } } })
  const restart = vi.spyOn(api, 'restartLauncher').mockImplementation(async () => { order.push('restart') })
  const view = render(<Shell {...rest} />)
  await act(async () => undefined)
  return { ...view, order, check, runtime, accept, own, restart }
}
const press = (name: string | RegExp) => userEvent.click(screen.getByRole('button', { name }))
const item = (name: string) => within(screen.getByRole('group', { name }))
const said = () => screen.getByRole('status', { name: '' }).textContent

describe('Everything that can be updated', () => {
  it('lists the runtimes, their mods and Pierhead with what is new', async () => {
    await mount({ update: available(), catalog: [larp(), larp({ id: 'other', name: 'Other', newer: [] })], mods: [mod('storm', 'Storm Season')] })
    expect(screen.getByRole('heading', { name: '3 updates' })).toBeInTheDocument()
    expect(screen.getByText('Count 3')).toBeInTheDocument()
    expect(item('LarpCity').getByText('v1.3 to v1.4.1, 1.00 GiB to download')).toBeInTheDocument()
    expect(item('LarpCity').getByText('The radio plays again')).toBeInTheDocument()
    expect(item('LarpCity').getByText('Nothing was written about this version.')).toBeInTheDocument()
    expect(item('Storm Season').getByText('Mod for LarpCity, 1.5 to 1.6, 2.0 KiB to download')).toBeInTheDocument()
    expect(item('Pierhead').getByText('0.5.0-alpha.2 to 0.6.0-beta.1, a pre-release')).toBeInTheDocument()
    expect(item('Pierhead').getByText(/First public beta/)).toBeInTheDocument()
    expect(screen.queryByRole('group', { name: 'Other' })).toBeNull()
  })

  it('updates one runtime to the version it named, and nothing else', async () => {
    const { runtime, order } = await mount({ update: available(), catalog: [larp(), penguin] })
    await press('Update LarpCity')
    expect(runtime).toHaveBeenCalledExactlyOnceWith('larpcity', 'https://git.larpcity.xyz/larpcity/larp', false, undefined, 'v1.4.1', false)
    await waitFor(() => expect(screen.queryByRole('group', { name: 'LarpCity' })).toBeNull())
    expect(screen.getByRole('group', { name: 'PengVIn' })).toBeInTheDocument()
    expect(order).toEqual(['larpcity'])
  })

  it('makes all of them with one click, Pierhead last', async () => {
    const { order } = await mount({ update: available(), catalog: [larp(), penguin], mods: [mod('storm', 'Storm Season'), mod('radio', 'Dial In')] })
    expect(screen.getByText(/Pierhead restarts at the end/)).toBeInTheDocument()
    await press('Update all')
    await waitFor(() => expect(order).toEqual(['larpcity', 'pengvin', 'storm', 'radio', 'pierhead', 'restart']))
  })

  it('goes on after a failure, says what it was and does not restart over it', async () => {
    const { order, runtime } = await mount({ update: available(), catalog: [larp(), penguin], mods: [mod('storm', 'Storm Season')] })
    runtime.mockImplementationOnce(async () => { throw 'The download does not match its SHA-256. Nothing was changed.' })
    await press('Update all')
    await screen.findByText(/^Problem: /)
    expect(order).toEqual(['pengvin', 'storm', 'pierhead'])
    expect(said()).toBe('Problem: The download does not match its SHA-256. Nothing was changed. PengVIn v1.4.1 is installed. Updated Storm Season. '
      + 'Pierhead 0.6.0-beta.1 is installed and starts the next time you open it.')
    expect(screen.getByRole('group', { name: 'LarpCity' })).toBeInTheDocument()
  })

  it('stops where the user cancels', async () => {
    const { order, runtime } = await mount({ update: available(), catalog: [larp(), penguin], mods: [mod('storm', 'Storm Season')] })
    let stop = (_: string) => undefined as void
    runtime.mockImplementationOnce(() => new Promise((_, reject) => { stop = reject }))
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: 'larpcity', phase: 'Downloading', received: 1, total: 2 })
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockImplementation(async () => { stop('The install was cancelled.') })
    await press('Update all')
    expect(screen.getByRole('heading', { name: 'Updating LarpCity' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Check for updates/ })).toBeDisabled()
    await press('Cancel')
    await screen.findByText('Problem: The install was cancelled.')
    expect(cancel).toHaveBeenCalledOnce()
    expect(order).toEqual([])
  })

  it('leaves out what needs an answer and leads to it', async () => {
    const moved = larp({ movedFrom: 'https://github.com/example/larp' })
    const needing = larp({ id: 'pengvin', name: 'PengVIn', missing: { downloads: [], packages: ['zstd'], command: 'pkexec pacman -S zstd', help: null, optional: false } })
    const openMod = vi.fn()
    const { order, runtime } = await mount({ update: installedBy({ kind: 'other' }), catalog: [moved, needing], mods: [mod('storm', 'Storm Season'), mod('chaos', 'Chaos', false)], openMod })
    expect(item('LarpCity').getByText('Its updates now come from git.larpcity.xyz/larpcity/larp, no longer from github.com/example/larp.')).toBeInTheDocument()
    expect(item('PengVIn').getByText('It needs zstd first.')).toBeInTheDocument()
    expect(item('Chaos').getByText(/now comes from github.com\/new\/chaos/)).toBeInTheDocument()
    await press('Update 1 of 5')
    await waitFor(() => expect(said()).toBe('Updated Storm Season.'))
    expect(order).toEqual(['storm'])

    await userEvent.click(item('Chaos').getByRole('button', { name: 'Look at Chaos' }))
    expect(openMod).toHaveBeenCalledWith('larpcity.1', 'chaos')
    // The question opens here, with the same answers as on the Runtimes page.
    await press('Update LarpCity')
    expect(runtime).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, install' }))
    expect(runtime).toHaveBeenCalledExactlyOnceWith('larpcity', moved.url, true, undefined, 'v1.4.1', false)
  })

  it('offers nothing for a runtime that stays or whose project ended', async () => {
    await mount({ update: makeLauncherUpdate({ status: 'upToDate', lastChecked: 1_800_000_000, othersChecked: 1_800_000_000 }),
      catalog: [larp({ stays: true }), larp({ id: 'vodka', name: 'VODKA', retired: 'It ended.' }), larp({ id: 'gone', name: 'Gone', unavailable: 'Its page is gone.' })] })
    expect(screen.getByText('Everything is up to date')).toBeInTheDocument()
    expect(screen.getByText('LarpCity stays on v1.3, as you chose on the Runtimes page.')).toBeInTheDocument()
    expect(screen.getByText('Count 0')).toBeInTheDocument()
  })

  it('does nothing while the game runs', async () => {
    await mount({ update: available(), catalog: [larp()], playing: true })
    for (const name of ['Update all', 'Update LarpCity', 'Update and restart']) expect(screen.getByRole('button', { name })).toBeDisabled()
    expect(screen.getByText(/You can update when the game has ended/)).toBeInTheDocument()
  })
})

describe('Looking for updates', () => {
  it('checks when asked, reads the lists again and names who did not answer', async () => {
    const { check } = await mount()
    expect(screen.getByText('Not checked yet')).toBeInTheDocument()
    check.mockImplementation(async automatic => {
      expect(automatic).toBe(false)
      world.catalog = [larp()]
      return { launcher: available({ error: 'Cannot reach api.github.com.' }), problems: [{ name: 'PengVIn', reason: 'Its server did not answer in time.' }] }
    })
    await press(/Check for updates/)
    expect(await screen.findByRole('group', { name: 'LarpCity' })).toBeInTheDocument()
    expect(screen.getByRole('alert')).toHaveTextContent(/Pierhead: Cannot reach api\.github\.com\.PengVIn: Its server did not answer in time\.What is shown is from the last check that worked/)
  })

  it('does not call runtimes up to date that nobody asked about', async () => {
    await mount({ update: makeLauncherUpdate({ status: 'upToDate', lastChecked: 1_800_000_000 }) })
    expect(screen.getByText('Pierhead is up to date')).toBeInTheDocument()
    expect(screen.getByText(/Your runtimes and mods were not checked yet/)).toBeInTheDocument()
  })

  it('looks by itself only when the user agreed, and again later', async () => {
    const { check, unmount } = await mount()
    expect(check).not.toHaveBeenCalled()
    unmount()
    vi.useFakeTimers()
    try {
      const { check } = await mount({ update: makeLauncherUpdate({ autoCheck: true }) })
      expect(check).toHaveBeenCalledExactlyOnceWith(true)
      // The back end decides whether a day has passed.
      await act(() => vi.advanceTimersByTimeAsync(3_600_000))
      expect(check).toHaveBeenCalledTimes(2)
    } finally {
      vi.useRealTimers()
    }
  })

  it('sets how often to look and for what', async () => {
    const { check } = await mount()
    const settings = vi.spyOn(api, 'launcherUpdateSettings').mockImplementation(async (autoCheck, everything, autoInstall, channel) => {
      const launcher = makeLauncherUpdate({ autoCheck, everything, autoInstall, channel: channel ?? 'stable' })
      check.mockResolvedValue({ launcher, problems: [] })
      return launcher
    })
    const daily = () => screen.getByLabelText('Look once a day')
    expect(daily()).toHaveTextContent('Never, only when I ask')
    expect(screen.getByRole('checkbox', { name: 'Install new versions of Pierhead' })).toBeDisabled()
    await choose(daily(), /^For everything/)
    expect(settings).toHaveBeenLastCalledWith(true, true, false, 'prerelease')
    await userEvent.click(screen.getByRole('checkbox', { name: 'Install new versions of Pierhead' }))
    expect(settings).toHaveBeenLastCalledWith(true, true, true, 'prerelease')
    await choose(daily(), 'For Pierhead')
    expect(settings).toHaveBeenLastCalledWith(true, false, true, 'prerelease')
    await choose(screen.getByLabelText('Versions of Pierhead'), /^Stable/)
    expect(settings).toHaveBeenLastCalledWith(true, false, true, 'stable')
    await choose(daily(), /^Never/)
    expect(settings).toHaveBeenLastCalledWith(false, false, false, 'stable')
  })

  it('says what it sends and that only signed files are installed', async () => {
    await mount()
    const text = document.body.textContent ?? ''
    expect(text).toContain('api.github.com/repositories/1490209194/releases')
    expect(text).toMatch(/no identifiers, versions, usage data or paths/)
    expect(text).toMatch(/no telemetry/)
    expect(text).toMatch(/only a file with Pierhead's signature is installed/)
  })

  it('is inert in synthetic mode', async () => {
    const { check } = await mount({ mock: true, update: available({ autoCheck: true }) })
    expect(check).not.toHaveBeenCalled()
    expect(api.runtimeCatalog).not.toHaveBeenCalled()
    expect(screen.getByRole('button', { name: /Check for updates/ })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Update and restart' })).toBeDisabled()
    expect(screen.getByLabelText('Look once a day')).toBeDisabled()
    expect(screen.getByText(/disabled in synthetic mode/)).toBeInTheDocument()
  })

  it('leads back to Settings', async () => {
    const back = vi.fn()
    await mount({ back })
    await press('Back to Settings')
    expect(back).toHaveBeenCalledOnce()
  })
})

describe('A new version of Pierhead', () => {
  it('is installed and started with one click', async () => {
    const { own, order } = await mount({ update: available() })
    await press('Update and restart')
    expect(own).toHaveBeenCalledExactlyOnceWith(false)
    expect(order).toEqual(['pierhead', 'restart'])
  })

  it('shows the progress and can be cancelled', async () => {
    const { own } = await mount({ update: available() })
    own.mockReturnValue(new Promise(() => undefined))
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: 'Pierhead', phase: 'Downloading', received: 1048576, total: 2097152 })
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockResolvedValue(undefined)
    await press('Update and restart')
    expect(await screen.findByText(/1.0 MiB of 2.0 MiB/)).toBeInTheDocument()
    await press('Cancel the install')
    expect(cancel).toHaveBeenCalledOnce()
  })

  it('says why it failed and leaves the command for a terminal', async () => {
    const { own, restart } = await mount({ update: installedBy({ kind: 'package' }) })
    own.mockRejectedValue('The release is not signed. Nothing was changed.')
    const writeText = vi.fn().mockResolvedValue(undefined)
    expect(screen.getByText(/asks for your password/)).toBeInTheDocument()
    await press('Update and restart')
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was changed.')
    expect(restart).not.toHaveBeenCalled()
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await pick('More about Pierhead 0.6.0-beta.1', /Copy the terminal command/)
    expect(writeText).toHaveBeenCalledWith(makeLauncherUpdate().install.command)
  })

  it('needs only the restart once it is in place', async () => {
    const { restart } = await mount({ update: installedBy({ ready: newerRelease.version, previous: '/data/previous.AppImage' }) })
    expect(screen.queryByRole('button', { name: 'Update and restart' })).toBeNull()
    expect(screen.getByText('/data/previous.AppImage')).toBeInTheDocument()
    await press('Restart now')
    expect(restart).toHaveBeenCalledOnce()
  })

  it('is a command for a copy that did not come from a release', async () => {
    await mount({ update: installedBy({ kind: 'other' }) })
    expect(screen.queryByRole('button', { name: 'Update and restart' })).toBeNull()
    expect(screen.getByText(makeLauncherUpdate().install.command)).toBeVisible()
    expect(screen.queryByRole('checkbox', { name: 'Install new versions of Pierhead' })).toBeNull()
    expect(await optionsOf(screen.getByLabelText('Versions of Pierhead'))).toHaveLength(2)
  })

  it('opens only the link the back end supplied, through the back end', async () => {
    const open = vi.spyOn(api, 'openReleaseLink').mockResolvedValue(undefined)
    await mount({ update: available() })
    await pick('More about Pierhead 0.6.0-beta.1', 'View release')
    expect(open).toHaveBeenCalledWith(newerRelease.pageUrl)
    expect(document.querySelector('a[href]')).toBeNull()
  })

  it('can be dismissed or announced later, and stays on the page', async () => {
    const dismiss = vi.spyOn(api, 'dismissLauncherUpdate').mockImplementation(async (_, later) => available({ hidden: later ? 'snoozed' : 'dismissed' }))
    const { unmount } = await mount({ update: available() })
    expect(screen.getByText('Count 1')).toBeInTheDocument()
    await pick('More about Pierhead 0.6.0-beta.1', /Remind me in 3 days/)
    expect(dismiss).toHaveBeenLastCalledWith('0.6.0-beta.1', true)
    expect(await screen.findByText('Count 0')).toBeInTheDocument()
    expect(screen.getByText(/A reminder is set/)).toBeInTheDocument()
    expect(await actionsOf('More about Pierhead 0.6.0-beta.1')).not.toContain('Dismiss this version')
    unmount()
    await mount({ update: available() })
    await pick('More about Pierhead 0.6.0-beta.1', /Dismiss this version/)
    expect(dismiss).toHaveBeenLastCalledWith('0.6.0-beta.1', false)
    expect(await screen.findByText(/You dismissed this version/)).toBeInTheDocument()
  })

  it('shows its notes as text, never as markup', async () => {
    await mount({ update: available({ available: { ...newerRelease, notes: '<img src=x onerror=alert(1)><script>boom()</script>' } }) })
    expect(document.querySelector('.prose img, .prose script')).toBeNull()
    expect(document.querySelector('.prose')).toHaveTextContent('boom()')
  })
})
