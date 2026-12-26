import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { open } from '@tauri-apps/plugin-dialog'
import { App } from './app'
import { api } from './lib/api'
import { modsApi } from './lib/mods'
import { sceneOf } from './lib/scenes'
import { alternateRuntime, makeLatestSaves, makeLauncherUpdate, makePreflight, makeProfile, makeSession, makeSetup, makeStatus, newerRelease, runtime } from './test/fixtures'
import { choose } from '@/test/menus'

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))

function prepare() {
  vi.spyOn(api, 'findGame').mockResolvedValue([])
  vi.spyOn(api, 'status').mockResolvedValue(makeStatus())
  vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
  vi.spyOn(api, 'window').mockResolvedValue(undefined)
}

describe('Application shell', () => {
  it('shows migration recovery guidance when setup fails', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockRejectedValue('Launcher data could not be migrated.\nBackups: /tmp/vi-launcher/migrations')
    render(<App />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Launcher data could not be migrated.')
    expect(alert).toHaveTextContent('/tmp/vi-launcher/migrations')
  })

  it('fills the screen without the buttons that would put the window aside', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ fullScreen: true }))
    render(<App />)
    await screen.findByText('Ready to play')
    expect(screen.getByRole('button', { name: 'Close window' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Minimize window' })).toBeNull()
  })

  it('says what the buttons of a controller do while one is used', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    let take: Parameters<typeof api.onController>[0] = () => {}
    vi.spyOn(api, 'onController').mockImplementation(tell => { take = tell; return () => undefined })
    render(<App />)
    await screen.findByText('Ready to play')
    const buttons = () => screen.queryByRole('list', { name: 'Controller buttons' })
    expect(buttons()).toBeNull()
    act(() => take({ press: 'accept', held: false, pad: 'playstation' }))
    expect(buttons()).toHaveTextContent('L1R1Pages')
    await userEvent.keyboard('{Tab}')
    expect(buttons()).toBeNull()
  })

  it('shows the place of the runtime, on every page', async () => {
    prepare()
    let selected = 'larpcity'
    const known = [{ ...runtime, id: 'larpcity', name: 'LarpCity' }, alternateRuntime]
    vi.spyOn(api, 'setup').mockImplementation(async () => makeSetup({ runtimes: known, prefs: { selected, settings: { [selected]: makeSetup().prefs.settings[runtime.id] } } }))
    vi.spyOn(api, 'select').mockImplementation(async id => { selected = id })
    render(<App />)
    await screen.findByText('Ready to play')
    const place = () => document.querySelector('[data-place]')?.getAttribute('data-place')
    expect(place()).toBe('avenue')
    await userEvent.click(screen.getByRole('button', { name: 'Settings' }))
    expect(place()).toBe('avenue')
    await userEvent.click(screen.getByRole('button', { name: 'Play' }))
    await choose(await screen.findByRole('combobox', { name: 'Runtime' }), RegExp(`^${alternateRuntime.name}`))
    await waitFor(() => expect(place()).toBe(sceneOf(alternateRuntime.id)))
  })

  it('chooses the runtime of a shortcut and presses Play for it', async () => {
    prepare()
    let selected = runtime.id
    vi.spyOn(api, 'askedRuntime').mockResolvedValueOnce(alternateRuntime.id).mockResolvedValue(null)
    vi.spyOn(api, 'setup').mockImplementation(async () => makeSetup({ runtimes: [runtime, alternateRuntime], prefs: { selected, settings: { [selected]: makeSetup().prefs.settings[runtime.id] } } }))
    const select = vi.spyOn(api, 'select').mockImplementation(async id => { selected = id })
    const launch = vi.spyOn(api, 'launch').mockResolvedValue()
    render(<App />)
    await waitFor(() => expect(launch).toHaveBeenCalledExactlyOnceWith('Play'))
    expect(select).toHaveBeenCalledExactlyOnceWith(alternateRuntime.id)
    expect(select.mock.invocationCallOrder[0]).toBeLessThan(launch.mock.invocationCallOrder[0])
  })

  it('plays for a shortcut that is used while another page is open, and only when Play could', async () => {
    prepare()
    let look = () => {}
    vi.spyOn(api, 'onAsked').mockImplementation(tell => { look = tell; return () => undefined })
    const asked = vi.spyOn(api, 'askedRuntime').mockResolvedValue(null)
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    const status = vi.spyOn(api, 'status').mockResolvedValue(makeStatus({ play: { state: 'blocked', reason: 'The game files are missing.', fix: 'gameFolder' } }))
    const launch = vi.spyOn(api, 'launch').mockResolvedValue()
    render(<App />)
    await userEvent.click(await screen.findByRole('button', { name: 'Settings' }))
    asked.mockResolvedValueOnce(runtime.id)
    look()
    expect(await screen.findByText('The game files are missing.')).toBeInTheDocument()
    expect(launch).not.toHaveBeenCalled()

    asked.mockResolvedValueOnce('gone')
    look()
    expect(await screen.findByText(/The runtime of this shortcut is no longer here/)).toBeInTheDocument()

    const session = makeSession({ outcome: 'Running' })
    status.mockResolvedValue(makeStatus({ active: session, play: { state: 'running' } }))
    await userEvent.click(screen.getByRole('button', { name: 'Settings' }))
    await screen.findByRole('button', { name: /^Session active/ }, { timeout: 4000 })
    asked.mockResolvedValueOnce('another')
    look()
    expect(await screen.findByText(/is still running. Stop it first./)).toBeInTheDocument()
    expect(launch).not.toHaveBeenCalled()
  })

  it('renders first-time onboarding and allows it to be completed', async () => {
    prepare()
    const complete = vi.spyOn(api, 'completeSetup').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ needsSetup: true }))
    render(<App />)

    expect(await screen.findByText('Welcome to Pierhead')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Skip setup' }))
    expect(complete).toHaveBeenCalledOnce()
  })

  it('finds the game when it is missing, and asks only when there is not one copy', async () => {
    prepare()
    vi.mocked(api.status).mockResolvedValue(makeStatus({ play: { state: 'blocked', reason: 'The game folder has no game.', fix: 'gameFolder' } }))
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    const find = vi.spyOn(api, 'findGame').mockResolvedValue(['/srv/VI'])
    const found = { gameDirectory: '/srv/VI', gameFilesFound: true, runtime: runtime.id, imported: false }
    const use = vi.spyOn(api, 'firstRun').mockResolvedValue(found)
    render(<App />)

    await userEvent.click(await screen.findByRole('button', { name: 'Find the game' }))
    expect(await screen.findByText('The game is in /srv/VI.')).toBeInTheDocument()
    expect(open).not.toHaveBeenCalled()

    find.mockResolvedValue([])
    vi.mocked(open).mockResolvedValueOnce('/srv/Empty')
    use.mockResolvedValue({ ...found, gameDirectory: '/srv/Empty', gameFilesFound: false })
    await userEvent.click(screen.getByRole('button', { name: 'Find the game' }))
    expect(await screen.findByText(/not found in \/srv\/Empty/)).toBeInTheDocument()
    expect(use).toHaveBeenLastCalledWith('/srv/Empty')

    // Closing the dialog changes nothing; without one, the path can be typed.
    vi.mocked(open).mockResolvedValueOnce(null)
    await userEvent.click(screen.getByRole('button', { name: 'Find the game' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Find the game' })).toBeEnabled())
    vi.mocked(open).mockRejectedValueOnce(new Error('no portal'))
    await userEvent.click(screen.getByRole('button', { name: 'Find the game' }))
    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()
    expect(use).toHaveBeenCalledTimes(2)
  })

  it('imports and selects a runtime from the Runtimes tab, then shows it on Play', async () => {
    prepare()
    const setup = makeSetup({
      runtimes: [runtime, alternateRuntime],
      prefs: { selected: runtime.id, settings: {} },
    })
    const importRuntime = vi.spyOn(api, 'importRuntime').mockResolvedValue(runtime.id)
    const select = vi.spyOn(api, 'select').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    const nav = within(screen.getByRole('navigation', { name: 'Launcher pages' }))
    expect(nav.getAllByRole('button').map(button => button.textContent)).toEqual(['Play', 'Graphics', 'Runtimes', 'Mods', 'Saves', 'Diagnostics', 'Settings'])
    await userEvent.click(nav.getByRole('button', { name: 'Runtimes' }))
    expect(nav.getByRole('button', { name: 'Runtimes' })).toHaveAttribute('aria-current', 'page')
    await userEvent.click(screen.getByRole('button', { name: 'Use one from a folder' }))
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/srv/New Runtime')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(importRuntime).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, import' }))
    await waitFor(() => expect(importRuntime).toHaveBeenCalledWith('/srv/New Runtime', undefined, true))
    await waitFor(() => expect(select).toHaveBeenCalledWith(runtime.id))

    await userEvent.click(within(screen.getByRole('group', { name: 'All runtimes' })).getByRole('button', { name: /^VIctory test/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Use this runtime' }))
    expect(select).toHaveBeenCalledWith(alternateRuntime.id)
    await waitFor(() => expect(nav.getByRole('button', { name: 'Play' })).toHaveAttribute('aria-current', 'page'))
  })

  it('opens the report of the last session from Play, and Diagnostics as usual after that', async () => {
    prepare()
    vi.mocked(api.status).mockResolvedValue(makeStatus({ history: [
      makeSession({ outcome: 'Completed', hasTrace: true }), makeSession({ id: 'earlier', outcome: 'Completed', hasTrace: true }),
    ] }))
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    const trace = vi.spyOn(api, 'trace').mockResolvedValue({ samples: [], hitches: [] })
    render(<App />)

    await userEvent.click(await screen.findByRole('button', { name: 'Full report' }))
    expect(screen.getByRole('button', { name: 'Sessions' })).toHaveAttribute('aria-pressed', 'true')
    await waitFor(() => expect(screen.getAllByRole('button', { name: 'Timeline' }).map(button => button.ariaExpanded)).toEqual(['true', 'false']))
    expect(trace.mock.calls).toEqual([['fixture-session']])
    await userEvent.click(screen.getByRole('button', { name: 'Diagnostics' }))
    expect(screen.getByRole('button', { name: 'Live' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('opens the Mods page from navigation without affecting play', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    const state = vi.spyOn(modsApi, 'state').mockResolvedValue({
      problem: null, installations: [], detached: [], installation: null, library: [], profiles: null,
    })
    render(<App />)

    await screen.findByText('Ready to play')
    expect(state).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Mods' }))
    expect(await screen.findByRole('heading', { name: 'Mods' })).toBeInTheDocument()
    expect(state).toHaveBeenCalled()
  })

  it('saves a graphics change right away', async () => {
    prepare()
    const setup = makeSetup()
    const save = vi.spyOn(api, 'settings').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Graphics' }))
    await choose(screen.getByLabelText('Display mode'), 'Windowed')
    await waitFor(() => expect(save).toHaveBeenCalledWith(runtime.id, {
      preset: 'Custom',
      mode: '1440p',
      options: { display: 'windowed' },
    }))
  })

  it('takes graphics changes back one at a time, on Play as on Graphics', async () => {
    prepare()
    let saved = makeSetup()
    vi.spyOn(api, 'setup').mockImplementation(async () => saved)
    const save = vi.spyOn(api, 'settings').mockImplementation(async (id, settings) => {
      saved = { ...saved, prefs: { ...saved.prefs, settings: { ...saved.prefs.settings, [id]: settings } } }
    })
    render(<App />)

    await screen.findByText('Ready to play')
    expect(screen.queryByRole('button', { name: 'Undo' })).not.toBeInTheDocument()
    await choose(screen.getByLabelText('Graphics preset'), 'Performance')
    await userEvent.click(screen.getByRole('button', { name: 'Graphics' }))
    await choose(screen.getByLabelText('Display mode'), 'Windowed')
    expect(screen.getByRole('button', { name: /Reset to/ })).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
    expect(screen.getByRole('button', { name: 'Performance' })).toHaveAttribute('aria-pressed', 'true')
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }))
    expect(screen.getByRole('button', { name: 'Recommended' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.queryByRole('button', { name: 'Undo' })).not.toBeInTheDocument()
    await waitFor(() => expect(save).toHaveBeenCalledTimes(4))
    expect(save).toHaveBeenLastCalledWith(runtime.id, expect.objectContaining({ preset: 'Recommended' }))
  })

  it('starts the game with the change just made, and not at all if it was refused', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockImplementation(async () => makeSetup())
    let answer = { yes: () => {}, no: (_: string) => {} }
    vi.spyOn(api, 'settings').mockImplementation(() => new Promise((yes, no) => { answer = { yes: () => yes(undefined), no } }))
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    render(<App />)

    await screen.findByText('Ready to play')
    const main = within(screen.getByRole('main'))
    await choose(main.getByLabelText('Graphics preset'), 'Performance')
    await userEvent.click(main.getByRole('button', { name: 'Play' }))
    expect(launch).not.toHaveBeenCalled()
    answer.no('Preferences are read-only')
    expect(await screen.findByText('Preferences are read-only')).toBeInTheDocument()
    await waitFor(() => expect(main.getByLabelText('Graphics preset')).toHaveTextContent('Recommended'))
    expect(launch).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: 'Undo' })).not.toBeInTheDocument()

    await choose(main.getByLabelText('Graphics preset'), 'Performance')
    await userEvent.click(await main.findByRole('button', { name: 'Play' }))
    expect(launch).not.toHaveBeenCalled()
    answer.yes()
    await waitFor(() => expect(launch).toHaveBeenCalledWith('Play'))
  })

  it('launches and stops a supervised session', async () => {
    prepare()
    const setup = makeSetup()
    const status = vi.spyOn(api, 'status')
    const launch = vi.spyOn(api, 'launch').mockImplementation(async () => {
      status.mockResolvedValue(makeStatus({ active: makeSession({ outcome: 'Running' }), gamePid: 4321 }))
    })
    const stop = vi.spyOn(api, 'stop').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Play' }))
    expect(launch).toHaveBeenCalledWith('Play')
    await screen.findByRole('button', { name: 'Stop' })
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Stop' }))
    expect(stop).toHaveBeenCalledOnce()
  })

  it('shows the end of a session soon after Stop, also when the launcher is busy for a moment', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    let ended = false
    let busy = 0
    vi.spyOn(api, 'status').mockImplementation(async () => {
      // The back end refuses while it writes the record of the session.
      if (ended && busy++ < 2) throw 'Launcher work in progress'
      return ended ? makeStatus() : makeStatus({ active: makeSession(), play: { state: 'running' } })
    })
    vi.spyOn(api, 'stop').mockImplementation(async () => { ended = true })
    render(<App />)
    await userEvent.click(await screen.findByRole('button', { name: 'Stop' }))
    expect(await screen.findByText('Ready to play', undefined, { timeout: 1900 })).toBeInTheDocument()
    expect(busy).toBeGreaterThan(2)
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(screen.queryByText(/work in progress/)).not.toBeInTheDocument()
  })

  it('never shows a stale state between the click and the session, and Cancel works in between', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    let started = () => {}
    const launch = vi.spyOn(api, 'launch').mockReturnValue(new Promise(resolve => { started = () => resolve() }))
    const stop = vi.spyOn(api, 'stop').mockResolvedValue(undefined)
    render(<App />)

    await screen.findByText('Ready to play')
    const main = within(screen.getByRole('main'))
    // The back end has not noticed the click yet: it still says "ready".
    await userEvent.click(main.getByRole('button', { name: 'Play' }))
    expect(main.getByRole('heading', { name: 'Starting' })).toBeInTheDocument()
    expect(main.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument()
    vi.mocked(api.status).mockResolvedValue({ play: { state: 'preparing', task: 'start', phase: 'Backing up your saves', received: 0, total: 0 } })
    expect(await main.findByText(/Backing up your saves/)).toBeInTheDocument()

    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 600)
    await userEvent.click(main.getByRole('button', { name: 'Cancel' }))
    expect(stop).toHaveBeenCalledOnce()
    vi.mocked(api.status).mockResolvedValue(makeStatus())
    started()
    expect(await main.findByText('Ready to play')).toBeInTheDocument()
    expect(launch).toHaveBeenCalledOnce()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('keeps showing a set-up after another page was open', async () => {
    prepare()
    const missing = { downloads: [{ name: 'GE-Proton', size: 599_002_993 }], packages: [], command: null, help: null, optional: false }
    vi.spyOn(api, 'status').mockResolvedValue(makeStatus({ play: { state: 'setupMissing', missing } }))
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    let failed = (_: string) => {}
    const setUp = vi.spyOn(api, 'setUpRuntime').mockReturnValue(new Promise((_, reject) => { failed = reject }))
    render(<App />)

    const main = within(screen.getByRole('main'))
    await userEvent.click(await main.findByRole('button', { name: 'Set up' }))
    expect(setUp).toHaveBeenCalledWith(runtime.id, null)
    expect(main.getByRole('heading', { name: 'Setting up' })).toBeInTheDocument()
    const nav = within(screen.getByRole('navigation', { name: 'Launcher pages' }))
    await userEvent.click(nav.getByRole('button', { name: 'Graphics' }))
    await userEvent.click(nav.getByRole('button', { name: 'Play' }))
    expect(main.getByRole('heading', { name: 'Setting up' })).toBeInTheDocument()
    failed('The download stopped.')
    expect(await screen.findByRole('alert')).toHaveTextContent('The download stopped.')
    expect(main.getByRole('button', { name: 'Set up' })).toBeEnabled()
  })

  it('trusts a changed runtime\'s executable and wrapper with Accept & Play, then plays', async () => {
    prepare()
    vi.spyOn(api, 'status').mockResolvedValue(makeStatus({ play: { state: 'blocked', reason: 'It changed.', fix: 'accept' } }))
    const changed = { ...runtime, trust: 'user' as const, hash: 'f'.repeat(64), hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'The executable hash differs from the reviewed build.' }
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ runtimes: [changed] }))
    const accept = vi.spyOn(api, 'accept').mockResolvedValue(undefined)
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    render(<App />)

    await userEvent.click(await screen.findByRole('button', { name: 'Accept & Play' }))
    await waitFor(() => expect(launch).toHaveBeenCalledWith('Play'))
    expect(accept).toHaveBeenCalledWith(runtime.id, 'f'.repeat(64), true)
  })

  it('says once why a launch failed and opens the page that fixes it', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    const reason = 'No mods are enabled. Enable one on the Mods page, or switch mods off on Play.'
    vi.spyOn(api, 'launch').mockImplementation(async () => {
      vi.mocked(api.status).mockResolvedValue(makeStatus({ play: { state: 'failed', reason, session: null, mods: null } }))
      throw reason
    })
    vi.spyOn(modsApi, 'state').mockResolvedValue({
      problem: null, installations: [], detached: [], installation: null, library: [], profiles: null,
    })
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Play' }))
    expect(await screen.findByRole('button', { name: 'Retry' })).toBeEnabled()
    expect(screen.getAllByText(/No mods are enabled/)).toHaveLength(1)
    await userEvent.click(screen.getByRole('button', { name: 'Open Mods' }))
    expect(await screen.findByRole('heading', { name: 'Mods' })).toBeInTheDocument()
    expect(screen.queryByText(/No mods are enabled/)).not.toBeInTheDocument()
  })

  it('says why another action failed in a message that opens the page that fixes it', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    vi.spyOn(api, 'launch').mockRejectedValue('Another folder is needed. Choose it in Settings.')
    render(<App />)
    await screen.findByText('Ready to play')
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Play' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Open Settings' }))
    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()
  })

  describe('saves of another runtime', () => {
    /** Two runtimes; the first one holds the latest saves until they are added to the other. */
    function twoRuntimes() {
      prepare()
      let selected = runtime.id
      const latest = makeLatestSaves({ target: alternateRuntime.profile, source: runtime.profile, name: runtime.name, held: null })
      let offered: typeof latest | null = latest
      vi.spyOn(api, 'setup').mockImplementation(async () => makeSetup({ runtimes: [runtime, alternateRuntime], prefs: { selected, settings: { [selected]: makeSetup().prefs.settings[runtime.id] } } }))
      vi.spyOn(api, 'select').mockImplementation(async id => { selected = id })
      vi.spyOn(api, 'latestSaves').mockImplementation(async () => selected === alternateRuntime.id ? offered : null)
      return { latest, settle: () => { offered = null }, review: () => { offered = { ...latest, review: true, held: 1 } } }
    }
    const chooseOther = async () => {
      render(<App />)
      await screen.findByText('Ready to play')
      expect(screen.queryByRole('region', { name: 'Your latest saves' })).toBeNull()
      await choose(screen.getByRole('combobox', { name: 'Runtime' }), RegExp(`^${alternateRuntime.name}`))
      return within(await screen.findByRole('region', { name: 'Your latest saves' }))
    }

    it('continues with them after choosing another runtime, in one click', async () => {
      const { settle } = twoRuntimes()
      const migrate = vi.spyOn(api, 'migrateSaves').mockImplementation(async () => { settle(); return { plan: { items: [], additions: 2, overridable: 0 }, backup: null, copied: 2 } })
      const offer = await chooseOther()
      await userEvent.click(offer.getByRole('button', { name: 'Continue with your latest saves' }))
      expect(migrate).toHaveBeenCalledExactlyOnceWith(runtime.profile, alternateRuntime.profile)
      expect(await screen.findByText(`Saves from ${runtime.name} added. ${alternateRuntime.name} was backed up first.`)).toBeInTheDocument()
      await waitFor(() => expect(screen.queryByRole('region', { name: 'Your latest saves' })).toBeNull())
    })

    it('says why they could not be added and keeps the offer', async () => {
      twoRuntimes()
      vi.spyOn(api, 'migrateSaves').mockRejectedValue('Another session is running')
      const offer = await chooseOther()
      await userEvent.click(offer.getByRole('button', { name: 'Continue with your latest saves' }))
      expect(await screen.findByText('Another session is running')).toBeInTheDocument()
      expect(await screen.findByRole('region', { name: 'Your latest saves' })).toBeInTheDocument()
    })

    it('remembers Not now for these saves', async () => {
      const { latest, settle } = twoRuntimes()
      const decline = vi.spyOn(api, 'declineLatestSaves').mockImplementation(async () => { settle() })
      const offer = await chooseOther()
      await userEvent.click(offer.getByRole('button', { name: 'Not now' }))
      expect(decline).toHaveBeenCalledExactlyOnceWith(alternateRuntime.profile, latest.saved)
      await waitFor(() => expect(screen.queryByRole('region', { name: 'Your latest saves' })).toBeNull())
    })

    it('opens the comparison when the runtime has progress of its own', async () => {
      const { review } = twoRuntimes()
      review()
      vi.spyOn(api, 'saves').mockResolvedValue([[
        makeProfile({ id: runtime.profile, runtime: [runtime.name] }),
        makeProfile({ id: 'other', runtime: ['Newer, but not offered'], newestSave: 1_900_000_000 }),
        makeProfile({ id: alternateRuntime.profile, runtime: [alternateRuntime.name], acceptsSaves: true }),
      ], []])
      const plan = vi.spyOn(api, 'planMigration').mockResolvedValue({ items: [], additions: 0, overridable: 1 })
      const offer = await chooseOther()
      await userEvent.click(offer.getByRole('button', { name: 'Compare saves' }))
      expect(await screen.findByText(`Add latest saves to ${alternateRuntime.name}`)).toBeInTheDocument()
      await waitFor(() => expect(plan).toHaveBeenCalledWith(runtime.profile, alternateRuntime.profile, false))
      expect(await screen.findByRole('checkbox', { name: 'Use these saves anyway' })).toBeInTheDocument()
    })
  })

  it('plays with enabled mods and sends exactly { kind } once they are switched off', async () => {
    prepare()
    const installationId = 'cnf-v117-amd.0123456789abcdef'
    const supported = { ...runtime, contract: { ...runtime.contract, capabilities: { ...runtime.contract.capabilities, mods: { state: 'available' as const, contract: {} } } } }
    let playWithMods = true
    vi.spyOn(api, 'setup').mockImplementation(async () => ({
      ...makeSetup(), runtimes: [supported], playWithMods,
      installations: [{ installationId, runtimeId: runtime.id, version: '1.1.7', root: '/srv/Games', source: 'reviewed', active: true }],
    }))
    const toggle = vi.spyOn(api, 'setPlayWithMods').mockImplementation(async enabled => { playWithMods = enabled })
    vi.spyOn(modsApi, 'state').mockResolvedValue({
      problem: null, installations: [], detached: [], installation: installationId, library: [],
      profiles: { installationId, supported: true, selected: 'night', profiles: [{
        id: 'night', name: 'Night', created: 1, updated: 1, deploymentProblem: null, deployment: null,
        mods: [{ id: 'overlay', digest: 'a'.repeat(64), enabled: true, name: 'Overlay', version: null, consent: 'granted', declaration: 'silent', plugins: ['overlay.asi'], missing: false, newer: null, settings: [], previous: null, locked: false }],
        plan: { issues: [], loadOrder: [], staged: 1, deployable: true },
      }] },
    })
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    render(<App />)

    await screen.findByText('Ready to play')
    const main = within(screen.getByRole('main'))
    await waitFor(() => expect(main.getByRole('combobox', { name: 'Mods' })).toHaveTextContent('On, 1 mod'))
    await userEvent.click(main.getByRole('button', { name: 'Play' }))
    expect(launch).toHaveBeenLastCalledWith('Play', 'modded')
    await choose(main.getByRole('combobox', { name: 'Mods' }), 'Off')
    expect(toggle).toHaveBeenCalledWith(false)
    await waitFor(() => expect(main.getByRole('combobox', { name: 'Mods' })).toHaveTextContent('Off'))
    await userEvent.click(main.getByRole('button', { name: 'Play' }))
    expect(launch).toHaveBeenLastCalledWith('Play')
  })

  describe('launcher update notifications', () => {
    const availableUpdate = (overrides = {}) =>
      makeLauncherUpdate({ status: 'available', available: newerRelease, ...overrides })

    it('makes no update request when automatic checks are off', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockResolvedValue(makeLauncherUpdate())
      const check = vi.spyOn(api, 'checkUpdates')
      render(<App />)
      await screen.findByText('Ready to play')
      await waitFor(() => expect(api.launcherUpdate).toHaveBeenCalled())
      expect(check).not.toHaveBeenCalled()
      expect(screen.queryByRole('button', { name: /update/ })).not.toBeInTheDocument()
    })

    it('checks once at startup, and only when the user opted in', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockResolvedValue(makeLauncherUpdate({ autoCheck: true }))
      const check = vi.spyOn(api, 'checkUpdates').mockResolvedValue({ launcher: availableUpdate({ autoCheck: true }), problems: [] })
      render(<App />)
      await screen.findByText('Ready to play')
      const chip = await screen.findByRole('button', { name: '1 update' })
      expect(check).toHaveBeenCalledTimes(1)
      expect(check).toHaveBeenCalledWith(true)
      await userEvent.click(chip)
      expect(await screen.findByRole('group', { name: 'Pierhead' })).toBeInTheDocument()
    })

    it('installs a new version by itself only where the user chose that', async () => {
      for (const [autoInstall, times] of [[false, 0], [true, 1]] as const) {
        prepare()
        vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
        vi.spyOn(api, 'launcherUpdate').mockResolvedValue(makeLauncherUpdate({ autoCheck: true, autoInstall }))
        const checked = availableUpdate({ autoCheck: true, autoInstall })
        vi.spyOn(api, 'checkUpdates').mockResolvedValue({ launcher: checked, problems: [] })
        const install = vi.spyOn(api, 'installLauncherUpdate')
          .mockResolvedValue({ ...checked, install: { ...checked.install, ready: '0.6.0-beta.1' } })
        const restart = vi.spyOn(api, 'restartLauncher')
        const { unmount } = render(<App />)
        await screen.findByRole('button', { name: autoInstall ? 'Restart to update' : '1 update' })
        expect(install).toHaveBeenCalledTimes(times)
        // The running launcher is never closed without a click.
        expect(restart).not.toHaveBeenCalled()
        unmount()
        vi.restoreAllMocks()
      }
    })

    it('stays quiet in the header for a dismissed version', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockResolvedValue(availableUpdate({ hidden: 'dismissed' }))
      render(<App />)
      await screen.findByText('Ready to play')
      await waitFor(() => expect(api.launcherUpdate).toHaveBeenCalled())
      expect(screen.queryByRole('button', { name: /update/ })).not.toBeInTheDocument()
    })

    it('keeps working when the update service fails', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockRejectedValue('backend unavailable')
      render(<App />)
      expect(await screen.findByText('Ready to play')).toBeInTheDocument()
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })
  })
})
