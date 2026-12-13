import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { App } from './app'
import { api } from './lib/api'
import { modsApi } from './lib/mods'
import { alternateRuntime, makeLauncherUpdate, makePreflight, makeSession, makeSetup, makeStatus, newerRelease, runtime } from './test/fixtures'

function prepare() {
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

  it('renders first-time onboarding and allows it to be completed', async () => {
    prepare()
    const complete = vi.spyOn(api, 'completeSetup').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ needsSetup: true }))
    render(<App />)

    expect(await screen.findByText('Welcome to VI Launcher')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Skip setup' }))
    expect(complete).toHaveBeenCalledOnce()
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
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/srv/New Runtime')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(importRuntime).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, import' }))
    await waitFor(() => expect(importRuntime).toHaveBeenCalledWith('/srv/New Runtime', undefined, true))
    await waitFor(() => expect(select).toHaveBeenCalledWith(runtime.id))

    await userEvent.click(screen.getByRole('button', { name: 'Use this runtime' }))
    expect(select).toHaveBeenCalledWith(alternateRuntime.id)
    await waitFor(() => expect(nav.getByRole('button', { name: 'Play' })).toHaveAttribute('aria-current', 'page'))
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
    await userEvent.selectOptions(screen.getByLabelText('Display mode'), 'windowed')
    await waitFor(() => expect(save).toHaveBeenCalledWith(runtime.id, {
      preset: 'Custom',
      mode: '1440p',
      options: { display: 'windowed' },
    }))
  })

  it('launches and stops a supervised session', async () => {
    prepare()
    const setup = makeSetup()
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    const stop = vi.spyOn(api, 'stop').mockResolvedValue(undefined)
    const active = makeSession({ outcome: 'Running' })
    vi.spyOn(api, 'status')
      .mockResolvedValueOnce(makeStatus())
      .mockResolvedValue(makeStatus({ active, gamePid: 4321 }))
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Play' }))
    expect(launch).toHaveBeenCalledWith('Play')
    await screen.findByRole('button', { name: 'Stop' })
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Stop' }))
    expect(stop).toHaveBeenCalledOnce()
  })

  it('trusts a changed runtime\'s executable and wrapper with Accept & Play, then plays', async () => {
    prepare()
    const changed = { ...runtime, trust: 'user' as const, hash: 'f'.repeat(64), hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'The executable hash differs from the reviewed build.' }
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ runtimes: [changed] }))
    const accept = vi.spyOn(api, 'accept').mockResolvedValue(undefined)
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    render(<App />)

    await userEvent.click(await screen.findByRole('button', { name: 'Accept & Play' }))
    await waitFor(() => expect(launch).toHaveBeenCalledWith('Play'))
    expect(accept).toHaveBeenCalledWith(runtime.id, 'f'.repeat(64), true)
  })

  it('offers to open the page that fixes a failed launch', async () => {
    prepare()
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
    vi.spyOn(api, 'launch').mockRejectedValue('No mods are enabled. Enable one on the Mods page, or switch mods off on Play.')
    vi.spyOn(modsApi, 'state').mockResolvedValue({
      problem: null, installations: [], detached: [], installation: null, library: [], profiles: null,
    })
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(within(screen.getByRole('main')).getByRole('button', { name: 'Play' }))
    await userEvent.click(await screen.findByRole('button', { name: 'Open Mods' }))
    expect(await screen.findByRole('heading', { name: 'Mods' })).toBeInTheDocument()
    expect(screen.queryByText(/No mods are enabled/)).not.toBeInTheDocument()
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
        mods: [{ id: 'overlay', digest: 'a'.repeat(64), enabled: true, name: 'Overlay', version: null, consent: 'granted', declaration: 'silent', plugins: ['overlay.asi'], missing: false, newer: null }],
        plan: { issues: [], loadOrder: [], staged: 1, deployable: true },
      }] },
    })
    const launch = vi.spyOn(api, 'launch').mockResolvedValue(undefined)
    render(<App />)

    await screen.findByText('Ready to play')
    const main = within(screen.getByRole('main'))
    await waitFor(() => expect(main.getByRole('combobox', { name: 'Mods' })).toHaveValue('on'))
    await userEvent.click(main.getByRole('button', { name: 'Play' }))
    expect(launch).toHaveBeenLastCalledWith('Play', 'modded')
    await userEvent.selectOptions(main.getByRole('combobox', { name: 'Mods' }), 'off')
    expect(toggle).toHaveBeenCalledWith(false)
    await waitFor(() => expect(main.getByRole('combobox', { name: 'Mods' })).toHaveValue('off'))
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
      const check = vi.spyOn(api, 'checkLauncherUpdate')
      render(<App />)
      await screen.findByText('Ready to play')
      await waitFor(() => expect(api.launcherUpdate).toHaveBeenCalled())
      expect(check).not.toHaveBeenCalled()
      expect(screen.queryByRole('button', { name: /is available/ })).not.toBeInTheDocument()
    })

    it('checks once at startup, and only when the user opted in', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockResolvedValue(makeLauncherUpdate({ autoCheck: true }))
      const check = vi.spyOn(api, 'checkLauncherUpdate').mockResolvedValue(availableUpdate({ autoCheck: true }))
      render(<App />)
      await screen.findByText('Ready to play')
      const chip = await screen.findByRole('button', { name: /0.6.0-beta.1 is available/ })
      expect(check).toHaveBeenCalledTimes(1)
      expect(check).toHaveBeenCalledWith(true)
      await userEvent.click(chip)
      expect(await screen.findByLabelText('Available launcher update')).toBeInTheDocument()
    })

    it('stays quiet in the header for a dismissed version', async () => {
      prepare()
      vi.spyOn(api, 'setup').mockResolvedValue(makeSetup())
      vi.spyOn(api, 'launcherUpdate').mockResolvedValue(availableUpdate({ hidden: 'dismissed' }))
      render(<App />)
      await screen.findByText('Ready to play')
      await waitFor(() => expect(api.launcherUpdate).toHaveBeenCalled())
      expect(screen.queryByRole('button', { name: /is available/ })).not.toBeInTheDocument()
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
