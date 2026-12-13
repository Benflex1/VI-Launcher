import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { modsApi, type ModsView, type ProfileView } from '@/lib/mods'
import { MODDED_UNAVAILABLE, PlayPage } from './play'
import { makePreflight, makeSession, makeSettings, makeSetup, makeStatus, runtime } from '@/test/fixtures'

function playPage(overrides: {
  setup?: ReturnType<typeof makeSetup>
  runtime?: typeof runtime
  status?: ReturnType<typeof makeStatus>
  onPlay?: (session: 'vanilla' | 'modded') => void
  onAcceptAndPlay?: (session: 'vanilla' | 'modded') => void
  onDiagnosticPlay?: (session: 'vanilla' | 'modded') => void
  onStop?: () => void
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

  it('does not confirm a changed wrapper from Play', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    render(playPage({
      runtime: { ...runtime, trust: 'user', hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'The executable hash differs from the reviewed build.' },
    }))

    expect(screen.queryByRole('button', { name: 'Accept & Play' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Play' })).toBeDisabled()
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
  const view = (selected: string | null): ModsView => ({
    problem: null, installations: [], detached: [], installation: installationId, library: [],
    profiles: {
      installationId, supported: false, selected,
      profiles: [{ id: 'night', name: 'Night', mods: [], deployment: null } as unknown as ProfileView],
    },
  })

  it('offers only vanilla and names the selected mod profile without loading it', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    const state = vi.spyOn(modsApi, 'state').mockResolvedValue(view('night'))
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), onPlay }))

    const session = screen.getByRole('combobox', { name: 'Session' })
    expect(session).toHaveValue('vanilla')
    const modded = await screen.findByRole('option', { name: 'Modded · Night' })
    expect(modded).toBeDisabled()
    expect(screen.getByText('Modded needs a reviewed runtime')).toHaveAttribute('title', MODDED_UNAVAILABLE)
    expect(state).toHaveBeenCalledWith(installationId)

    await userEvent.click(await screen.findByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenCalledOnce()
    expect(session).toHaveValue('vanilla')
  })

  it('says no mods are loaded without a selected profile or when mods cannot be read', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(null))
    const { unmount } = render(playPage({ setup: setup() }))
    await waitFor(() => expect(modsApi.state).toHaveBeenCalled())
    expect(screen.getByText('No mods are loaded')).toBeInTheDocument()
    expect(screen.getByRole('option', { name: 'Modded' })).toBeDisabled()
    unmount()

    vi.spyOn(modsApi, 'state').mockRejectedValue('The mod profiles file is newer than this launcher.')
    render(playPage({ setup: setup() }))
    await waitFor(() => expect(modsApi.state).toHaveBeenCalled())
    expect(screen.getByText('No mods are loaded')).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'Session' })).toHaveValue('vanilla')
  })

  const available = { ...runtime, contract: { ...runtime.contract, capabilities: { ...runtime.contract.capabilities, mods: { state: 'available' as const, contract: {} } } } }
  const profile = (deployed: boolean, deployable = true) => ({
    ...view('night'),
    profiles: {
      installationId, supported: true, selected: 'night',
      profiles: [{
        id: 'night', name: 'Night', mods: [], deploymentProblem: null,
        plan: { issues: [], loadOrder: [], staged: 1, deployable },
        deployment: deployed ? { version: 1, installation: installationId, profile: 'night', current: { name: 'g000001', digest: 'a'.repeat(64), mods: [], files: 1, created: 1 }, previous: null } : null,
      } as unknown as ProfileView],
    },
  })

  it('starts a modded session only when the runtime supports mods and the selected profile is deployed', async () => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(profile(true))
    const onPlay = vi.fn()
    const onDiagnosticPlay = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay, onDiagnosticPlay }))

    const modded = await screen.findByRole('option', { name: 'Modded · Night' })
    await waitFor(() => expect(modded).toBeEnabled())
    const session = screen.getByRole('combobox', { name: 'Session' })
    expect(session).toHaveValue('vanilla')
    await userEvent.click(await screen.findByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')

    await userEvent.selectOptions(session, 'modded')
    expect(screen.getByText('Night uses its own saves')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('modded')
    await userEvent.click(screen.getByRole('button', { name: /Diagnostic Play/ }))
    expect(onDiagnosticPlay).toHaveBeenLastCalledWith('modded')
  })

  it.each([
    ['an undeployed profile', profile(false), 'Deploy Night on the Mods page'],
    ['a profile with blocking issues', profile(true, false), 'Deploy Night on the Mods page'],
    ['no selected profile', view(null), 'Choose a mod profile on the Mods page'],
  ])('keeps Modded disabled for %s', async (_, state, hint) => {
    vi.spyOn(api, 'preflight').mockResolvedValue(makePreflight())
    vi.spyOn(modsApi, 'state').mockResolvedValue(state)
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay }))
    expect(await screen.findByText(hint)).toBeInTheDocument()
    expect(screen.getByRole('option', { name: /^Modded/ })).toBeDisabled()
    await userEvent.click(await screen.findByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
  })
})
