import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api, type Missing } from '@/lib/api'
import { modsApi, type ModsView, type ProfileView } from '@/lib/mods'
import { MODDED_UNAVAILABLE, PlayPage, RECOVERED } from './play'
import { makePreflight, makeSession, makeSettings, makeSetup, makeStatus, runtime } from '@/test/fixtures'

function playPage(overrides: {
  setup?: ReturnType<typeof makeSetup>
  runtime?: typeof runtime
  status?: ReturnType<typeof makeStatus>
  onPlay?: (session: 'vanilla' | 'modded') => void
  onAcceptAndPlay?: (session: 'vanilla' | 'modded') => void
  onDiagnosticPlay?: (session: 'vanilla' | 'modded') => void
  onStop?: () => void
  onPlayWithMods?: (enabled: boolean) => void
  refresh?: () => Promise<void>
} = {}) {
  const setup = overrides.setup ?? makeSetup()
  const selected = overrides.runtime ?? runtime
  const settings = makeSettings()
  const status = overrides.status ?? makeStatus()
  return <PlayPage
    setup={setup}
    runtime={selected}
    settings={settings}
    status={status}
    pending={false}
    onRuntime={vi.fn()}
    onPreset={vi.fn()}
    onPlay={overrides.onPlay ?? vi.fn()}
    onAcceptAndPlay={overrides.onAcceptAndPlay ?? vi.fn()}
    onDiagnosticPlay={overrides.onDiagnosticPlay ?? vi.fn()}
    onStop={overrides.onStop ?? vi.fn()}
    onPrepare={vi.fn()}
    onDiagnostics={vi.fn()}
    onSessionOptions={vi.fn()}
    onPlayWithMods={overrides.onPlayWithMods ?? vi.fn()}
    refresh={overrides.refresh ?? vi.fn().mockResolvedValue(undefined)}
  />
}

describe('Play page session states', () => {
  it('starts Play and Diagnostic Play from an idle state', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const onPlay = vi.fn()
    const onDiagnosticPlay = vi.fn()
    render(playPage({ onPlay, onDiagnosticPlay }))

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Play' }))
    await userEvent.click(screen.getByRole('button', { name: 'Diagnostic Play' }))
    expect(onPlay).toHaveBeenCalledOnce()
    expect(onDiagnosticPlay).toHaveBeenCalledOnce()
  })

  it('shows Stop and live controls during a session', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const onStop = vi.fn()
    render(playPage({
      status: makeStatus({ active: makeSession({ outcome: 'Running' }), gamePid: 4321 }),
      onStop,
    }))

    expect(screen.getByRole('button', { name: 'Stop' })).toBeEnabled()
    await userEvent.click(screen.getByRole('button', { name: 'Stop' }))
    expect(onStop).toHaveBeenCalledOnce()
    expect(screen.getByRole('button', { name: 'Live diagnostics' })).toBeInTheDocument()
  })

  it('disables Play for an unsupported runtime and explains the issue', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    render(playPage({
      runtime: { ...runtime, launchIssue: 'Runtime executable hash differs from the reviewed build.' },
    }))

    expect(screen.getByText(/hash differs from the reviewed build/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Play' })).toBeDisabled()
  })

  it('confirms a changed executable once with Accept & Play', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const onAcceptAndPlay = vi.fn()
    render(playPage({
      runtime: { ...runtime, hashMismatch: true, needsAcceptance: true, launchIssue: 'The executable hash differs from the reviewed build.' },
      onAcceptAndPlay,
    }))

    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull()
    expect(screen.getByText(/trusts this exact file/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Accept & Play' }))
    expect(onAcceptAndPlay).toHaveBeenCalledWith('vanilla')
  })

  it('asks again on Play when a trusted runtime\'s files changed', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const onAcceptAndPlay = vi.fn()
    render(playPage({
      runtime: { ...runtime, trust: 'user', hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'The executable hash differs from the reviewed build.' },
      onAcceptAndPlay,
    }))

    expect(screen.getByText(/changed since you trusted it/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Accept & Play' }))
    expect(onAcceptAndPlay).toHaveBeenCalledWith('vanilla')
  })

  it('disables Play when a required capability is missing', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    render(playPage({
      setup: makeSetup({
        health: [{ id: 'wayland', label: 'Wayland', available: false, detail: 'Wayland socket unavailable', hint: 'Log in to a Wayland session, or choose a runtime that also works on X11.' }],
      }),
      runtime: { ...runtime, requires: ['wayland'] },
    }))

    expect(screen.getByText(/This runtime requires Wayland/i)).toBeInTheDocument()
    expect(screen.getByText(/Log in to a Wayland session/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Play' })).toBeDisabled()
  })

  it('keeps Play available when optional host metrics are missing', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight({
      checks: [
        { id: 'game', label: 'Game files', state: 'Ok', detail: 'Required game files are in place' },
        { id: 'vram', label: 'GPU memory', state: 'Warn', detail: 'GPU memory counters are unavailable for this device. Play is not blocked.' },
      ],
    }))
    render(playPage())

    await waitFor(() => expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled())
    // Only the check that needs attention is listed.
    const checks = screen.getByRole('region', { name: 'Before you play' })
    expect(checks).toHaveTextContent('GPU memory')
    expect(checks).not.toHaveTextContent('Game files')
  })

  it('shows a session found after a launcher restart as running, with Stop', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const onStop = vi.fn()
    render(playPage({ onStop, status: makeStatus({ active: makeSession({ outcome: 'Running', recovered: true }) }) }))
    expect(await screen.findByText(RECOVERED)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Stop' }))
    expect(onStop).toHaveBeenCalledOnce()
  })

  it('says when the game keeps network access that should be blocked', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const { rerender } = render(playPage({
      status: makeStatus({ active: makeSession({ outcome: 'Running', network: { state: 'open', reason: 'no-bubblewrap' } }), gamePid: 4321 }),
    }))
    expect(await screen.findByText(/The game has network access, because bubblewrap is not installed/)).toBeInTheDocument()

    rerender(playPage({
      status: makeStatus({ history: [makeSession({ outcome: 'Completed', network: { state: 'open', reason: 'setup' } })] }),
    }))
    expect(await screen.findByText(/The last session had network access, because umu-launcher/)).toBeInTheDocument()

    for (const network of [{ state: 'blocked' as const }, { state: 'allowed' as const }, null]) {
      rerender(playPage({ status: makeStatus({ history: [makeSession({ outcome: 'Completed', network })] }) }))
      await screen.findByText('Ready to play')
      expect(screen.queryByText(/network access, because/)).not.toBeInTheDocument()
    }
  })

  it('shows no pre-launch checks while everything is in order', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    render(playPage())
    await waitFor(() => expect(api.preflight).toHaveBeenCalled())
    expect(screen.queryByRole('region', { name: 'Before you play' })).not.toBeInTheDocument()
    expect(screen.queryByText(/memory cap/)).not.toBeInTheDocument()
  })
})

describe('Graphics summary', () => {
  it('names the place once when the runtime has its own settings', () => {
    const there = 'Set in PengVIn'
    const own = { ...runtime, modes: runtime.modes.map(mode => ({ ...mode, output: there, internal: 'Set by PengVIn', upscaler: there, quality: there, frameGeneration: there })) }
    render(playPage({ runtime: own }))
    const summary = screen.getByLabelText('Current graphics mode')
    expect(within(summary).getAllByText(/PengVIn/)).toHaveLength(1)
    expect(screen.getByText('Set by PengVIn')).toBeInTheDocument()
  })
})

describe('Missing selected installation', () => {
  it('says which installation Play uses when the selected one is missing', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const setup = makeSetup({ missingActive: [{ runtimeId: runtime.id, root: '/srv/games/b', using: '/srv/Games' }] })
    render(playPage({ setup }))
    expect(await screen.findByText(/The selected installation at \/srv\/games\/b was not found\. Play uses \/srv\/Games instead\./)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled()
  })
})

describe('Play page session type', () => {
  const installationId = 'cnf-v117-amd.0123456789abcdef'
  const setup = () => ({
    ...makeSetup(),
    installations: [{ installationId, runtimeId: runtime.id, version: '1.1.7', root: '/srv/Games', source: 'reviewed' as const, active: true }],
  })
  const available = { ...runtime, contract: { ...runtime.contract, capabilities: { ...runtime.contract.capabilities, mods: { state: 'available' as const, contract: {} } } } }
  const view = (enabled: number, deployable = true, supported = true): ModsView => ({
    problem: null, installations: [], detached: [], installation: installationId, library: [],
    profiles: {
      installationId, supported, selected: supported ? 'night' : null,
      profiles: [{
        id: 'night', name: 'Night', deploymentProblem: null, deployment: null,
        mods: Array.from({ length: 3 }, (_, index) => ({ id: `mod-${index}`, enabled: index < enabled })),
        plan: { issues: [], loadOrder: [], staged: 1, deployable },
      } as unknown as ProfileView],
    },
  })
  const mods = () => screen.getByRole('combobox', { name: 'Mods' })

  it('keeps mods off with the reason on a runtime that cannot load them', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const state = vi.spyOn(modsApi, 'state').mockResolvedValue(view(2, false, false))
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), onPlay }))
    expect(await screen.findByText(MODDED_UNAVAILABLE)).toBeInTheDocument()
    expect(state).toHaveBeenCalledWith(installationId)
    expect(mods()).toBeDisabled()
    expect(mods()).toHaveValue('off')
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
  })

  it('says when no mods are enabled or the mods cannot be read', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(0))
    const onPlay = vi.fn()
    const { unmount } = render(playPage({ setup: setup(), runtime: available, onPlay }))
    await waitFor(() => expect(modsApi.state).toHaveBeenCalled())
    expect(screen.getByText('No mods enabled')).toBeInTheDocument()
    expect(mods()).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
    unmount()

    vi.spyOn(modsApi, 'state').mockRejectedValue('The mod profiles file is newer than this launcher.')
    render(playPage({ setup: setup(), runtime: available }))
    await waitFor(() => expect(modsApi.state).toHaveBeenCalled())
    expect(screen.getByText('No mods enabled')).toBeInTheDocument()
    expect(mods()).toHaveValue('off')
  })

  it('plays with the enabled mods by default and switches them off on request', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(2))
    const onPlay = vi.fn()
    const onDiagnosticPlay = vi.fn()
    const onPlayWithMods = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay, onDiagnosticPlay, onPlayWithMods }))
    expect(await screen.findByText('Night · its own saves')).toBeInTheDocument()
    expect(mods()).toHaveValue('on')
    expect(screen.getByRole('option', { name: 'On · 2 mods' })).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('modded')
    await userEvent.click(screen.getByRole('button', { name: /Diagnostic Play/ }))
    expect(onDiagnosticPlay).toHaveBeenLastCalledWith('modded')
    await userEvent.selectOptions(mods(), 'off')
    expect(onPlayWithMods).toHaveBeenCalledWith(false)
  })

  it('never turns a Play with mods that need attention into a vanilla one', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(1, false))
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay }))
    expect(await screen.findByText('Mods need attention on the Mods page')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('modded')
  })

  it('plays without mods while they are switched off', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(2))
    const onPlay = vi.fn()
    const onPlayWithMods = vi.fn()
    render(playPage({ setup: { ...setup(), playWithMods: false }, runtime: available, onPlay, onPlayWithMods }))
    expect(await screen.findByText('Play starts without mods')).toBeInTheDocument()
    expect(mods()).toHaveValue('off')
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
    await userEvent.selectOptions(mods(), 'on')
    expect(onPlayWithMods).toHaveBeenCalledWith(true)
  })
})

describe('Setting up a runtime', () => {
  const missing: Missing = {
    downloads: [{ name: 'umu-launcher', size: 430_080 }, { name: 'GE-Proton', size: 599_002_993 }],
    packages: ['python'], command: 'pacman -S --needed --noconfirm python', help: 'Run this in a terminal: sudo pacman …', optional: false,
    why: 'Ubuntu lets the container start only with this profile.',
  }

  it('offers Set up instead of Play, says what it gets, and then offers Play', async () => {
    const preflight = vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight({ missing }))
    let finish = () => {}
    const setUp = vi.spyOn(api, 'setUpRuntime').mockReturnValue(new Promise(resolve => { finish = () => resolve() }))
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: runtime.id, phase: 'Downloading GE-Proton', received: 299_501_496, total: 599_002_993 })
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockResolvedValue(undefined)
    const refresh = vi.fn().mockResolvedValue(undefined)
    render(playPage({ refresh }))

    await screen.findByText('Not set up yet')
    expect(screen.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Diagnostic Play' })).toBeDisabled()
    const note = screen.getByRole('note', { name: `What ${runtime.name} needs` })
    expect(note).toHaveTextContent(/downloads umu-launcher and GE-Proton \(/)
    expect(note).toHaveTextContent('asks for your password and runs: pacman -S --needed --noconfirm python')
    expect(note).toHaveTextContent('only with this profile')

    await userEvent.click(screen.getByRole('button', { name: 'Set up' }))
    expect(setUp).toHaveBeenCalledWith(runtime.id, missing.command)
    expect(await screen.findByText(/Downloading GE-Proton · .* of /)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel the install' }))
    expect(cancel).toHaveBeenCalled()

    preflight.mockResolvedValue(makePreflight())
    finish()
    expect(await screen.findByRole('button', { name: 'Play' })).toBeEnabled()
    expect(refresh).toHaveBeenCalled()
  })

  it('says why a set up failed and offers it again', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight({ missing }))
    vi.spyOn(api, 'setUpRuntime').mockRejectedValue('Nothing was installed, because the password prompt was closed.')
    render(playPage())
    await userEvent.click(await screen.findByRole('button', { name: 'Set up' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('the password prompt was closed')
    expect(screen.getByRole('button', { name: 'Set up' })).toBeEnabled()
  })

  it('offers no button that cannot work', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight({
      missing: { ...missing, command: null, help: 'This system does not take additional packages.' },
    }))
    render(playPage())
    expect(await screen.findByRole('button', { name: 'Set up' })).toBeDisabled()
    expect(screen.getByRole('note', { name: `What ${runtime.name} needs` }))
      .toHaveTextContent('It needs python. This system does not take additional packages.')
  })
})
