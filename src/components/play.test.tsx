import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api, type LatestSaves, type Missing, type ModSuspects, type PlayState, type Preflight, type Settings, type Status } from '@/lib/api'
import { modsApi, type ModsView, type ProfileView } from '@/lib/mods'
import { MODDED_UNAVAILABLE, PlayPage, RECOVERED } from './play'
import { makeLatestSaves, makePreflight, makeSession, makeSettings, makeSetup, makeStatus, runtime } from '@/test/fixtures'
import { choose, pick } from '@/test/menus'

function playPage(overrides: {
  setup?: ReturnType<typeof makeSetup>
  runtime?: typeof runtime
  status?: Partial<Status>
  onPlay?: (session: 'vanilla' | 'modded') => void
  onAcceptAndPlay?: (session: 'vanilla' | 'modded') => void
  onDiagnosticPlay?: (session: 'vanilla' | 'modded') => void
  onTakeModsBack?: () => void
  onGoBack?: () => void
  onDiagnostics?: (session?: string) => void
  onStop?: () => void
  onPlayWithMods?: (enabled: boolean) => void
  settings?: Settings
  onSettings?: (settings: Settings) => void
  onUndo?: () => void
  preflight?: Preflight
  saves?: LatestSaves
  onContinue?: (saves: LatestSaves) => void
  onCompareSaves?: (saves: LatestSaves) => void
  onSetUp?: (command: string | null) => void
  open?: (page: string) => void
} = {}) {
  const setup = overrides.setup ?? makeSetup()
  const selected = overrides.runtime ?? runtime
  const settings = overrides.settings ?? makeSettings()
  const status = makeStatus(overrides.status)
  return <PlayPage
    setup={setup}
    runtime={selected}
    settings={settings}
    status={status}
    play={status.play ?? { state: 'ready' }}
    preflight={overrides.preflight ?? makePreflight()}
    saves={overrides.saves ?? null}
    onContinue={overrides.onContinue ?? vi.fn()}
    onCompareSaves={overrides.onCompareSaves ?? vi.fn()}
    onDeclineSaves={vi.fn()}
    pending={false}
    ending={false}
    onRuntime={vi.fn()}
    onSettings={overrides.onSettings ?? vi.fn()}
    onUndo={overrides.onUndo}
    onPlay={overrides.onPlay ?? vi.fn()}
    onAcceptAndPlay={overrides.onAcceptAndPlay ?? vi.fn()}
    onDiagnosticPlay={overrides.onDiagnosticPlay ?? vi.fn()}
    onTakeModsBack={overrides.onTakeModsBack ?? vi.fn()}
    onGoBack={overrides.onGoBack ?? vi.fn()}
    onStop={overrides.onStop ?? vi.fn()}
    onPrepare={vi.fn()}
    onDiagnostics={overrides.onDiagnostics ?? vi.fn()}
    onPlayWithMods={overrides.onPlayWithMods ?? vi.fn()}
    onSetUp={overrides.onSetUp ?? vi.fn()}
    onCheckAgain={vi.fn()}
    onFindGame={vi.fn()} wanted={false} onWanted={vi.fn()}
    open={overrides.open ?? vi.fn()}
  />
}

describe('Saves of another runtime', () => {
  it('offers to continue with them in one click, beside Play', async () => {
    const onContinue = vi.fn()
    const saves = makeLatestSaves({ held: null })
    render(playPage({ saves, onContinue }))
    const offer = await screen.findByRole('region', { name: 'Your latest saves' })
    expect(offer).toHaveTextContent('Your latest saves are in PengVIn')
    expect(offer).toHaveTextContent(`${runtime.name} has no progress yet`)
    await userEvent.click(within(offer).getByRole('button', { name: 'Continue with your latest saves' }))
    expect(onContinue).toHaveBeenCalledWith(saves)
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled()
  })

  it('looks first when the runtime has progress of its own', async () => {
    const onCompareSaves = vi.fn()
    const saves = makeLatestSaves({ review: true })
    render(playPage({ saves, onCompareSaves }))
    expect(screen.queryByRole('button', { name: /Continue with/ })).toBeNull()
    await userEvent.click(await screen.findByRole('button', { name: 'Compare saves' }))
    expect(onCompareSaves).toHaveBeenCalledWith(saves)
  })

  it('waits while a session runs', () => {
    render(playPage({ saves: makeLatestSaves(), status: { active: makeSession() } }))
    expect(screen.queryByRole('region', { name: 'Your latest saves' })).toBeNull()
  })
})

describe('Play page session states', () => {
  it('starts Play and Diagnostic Play from an idle state', async () => {
    const onPlay = vi.fn()
    const onDiagnosticPlay = vi.fn()
    render(playPage({ onPlay, onDiagnosticPlay }))

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Play' }))
    await pick('More ways to start', 'Diagnostic Play')
    expect(onPlay).toHaveBeenCalledOnce()
    expect(onDiagnosticPlay).toHaveBeenCalledOnce()
  })

  it('shows Stop and live controls during a session', async () => {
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

  it('confirms a changed executable once with Accept & Play', async () => {
    const onAcceptAndPlay = vi.fn()
    render(playPage({
      status: { play: { state: 'blocked', reason: 'It changed.', fix: 'accept' } },
      runtime: { ...runtime, hashMismatch: true, needsAcceptance: true, launchIssue: 'The executable hash differs from the reviewed build.' },
      onAcceptAndPlay,
    }))

    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull()
    expect(screen.getByText(/trusts this exact file/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Accept & Play' }))
    expect(onAcceptAndPlay).toHaveBeenCalledWith('vanilla')
  })

  it('asks again on Play when a trusted runtime\'s files changed', async () => {
    const onAcceptAndPlay = vi.fn()
    render(playPage({
      status: { play: { state: 'blocked', reason: 'It changed.', fix: 'accept' } },
      runtime: { ...runtime, trust: 'user', hashMismatch: true, needsAcceptance: true, wrapperChanged: true, launchIssue: 'The executable hash differs from the reviewed build.' },
      onAcceptAndPlay,
    }))

    expect(screen.getByText(/changed since you trusted it/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Accept & Play' }))
    expect(onAcceptAndPlay).toHaveBeenCalledWith('vanilla')
  })

  it('keeps Play available when optional host metrics are missing', async () => {
    const preflight = makePreflight({
      checks: [
        { id: 'controller', label: 'Controller', state: 'Ok', detail: 'Fixture controller' },
        { id: 'vram', label: 'GPU memory', state: 'Warn', detail: 'GPU memory counters are unavailable for this device. Play is not blocked.' },
      ],
    })
    render(playPage({ preflight }))

    await waitFor(() => expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled())
    // Only the check that needs attention is listed.
    const checks = screen.getByRole('region', { name: 'Before you play' })
    expect(checks).toHaveTextContent('GPU memory')
    expect(checks).not.toHaveTextContent('Controller')
  })

  it('shows a session found after a launcher restart as running, with Stop', async () => {
    const onStop = vi.fn()
    render(playPage({ onStop, status: makeStatus({ active: makeSession({ outcome: 'Running', recovered: true }) }) }))
    expect(await screen.findByText(RECOVERED)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Stop' }))
    expect(onStop).toHaveBeenCalledOnce()
  })

  it('says when the game keeps network access that should be blocked', async () => {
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
    render(playPage())
    expect(screen.queryByRole('region', { name: 'Before you play' })).not.toBeInTheDocument()
    expect(screen.queryByText(/memory cap/)).not.toBeInTheDocument()
  })
})

describe('Quick settings', () => {
  const network = { id: 'network', label: 'Network access', description: 'Whether the game has network.', default: 'blocked', values: { allowed: 'Allowed', blocked: 'Blocked' }, advanced: false, requiresFrameGeneration: false }
  const connected = { ...runtime, options: [...runtime.options, network] }
  const quick = () => within(screen.getByRole('region', { name: 'Quick settings' }))

  it('change the settings of the Graphics page without leaving Play', async () => {
    const onSettings = vi.fn()
    const open = vi.fn()
    render(playPage({ runtime: connected, onSettings, open }))
    await screen.findByText('Ready to play')
    expect(quick().getByRole('combobox', { name: 'Runtime' })).toHaveTextContent(runtime.name)
    await choose(quick().getByLabelText('Network access'), 'Allowed')
    expect(onSettings).toHaveBeenLastCalledWith({ preset: 'Custom', mode: '1440p', options: { display: 'borderless', network: 'allowed' } })
    await userEvent.click(quick().getByLabelText('Graphics preset'))
    expect(screen.getByRole('option', { name: 'Recommended' })).toHaveAccessibleDescription(/^For most graphics cards/)
    await userEvent.click(screen.getByRole('option', { name: 'Performance' }))
    expect(onSettings).toHaveBeenLastCalledWith({ preset: 'Performance', mode: '1080p', options: { display: 'borderless', network: 'blocked' } })
    await userEvent.click(quick().getByRole('button', { name: 'All graphics settings' }))
    expect(open).toHaveBeenCalledWith('Graphics')
  })

  it('mark a change and lead back', async () => {
    const onSettings = vi.fn()
    const onUndo = vi.fn()
    const settings = { preset: 'Custom' as const, mode: '1440p', options: { display: 'borderless', network: 'allowed' } }
    render(playPage({ runtime: connected, settings, onSettings, onUndo }))
    await screen.findByText('Ready to play')
    expect(quick().getByRole('status')).toHaveTextContent('Changed from Recommended Network access')
    await userEvent.click(quick().getByRole('button', { name: 'Undo' }))
    expect(onUndo).toHaveBeenCalledOnce()
    await userEvent.click(quick().getByRole('button', { name: 'Reset to Recommended' }))
    expect(onSettings).toHaveBeenCalledWith(expect.objectContaining({ preset: 'Recommended', options: { display: 'borderless', network: 'blocked' } }))
  })

  it('wait while a session runs', () => {
    render(playPage({ runtime: connected, status: { active: makeSession({ outcome: 'Running' }) } }))
    expect(quick().getByLabelText('Graphics preset')).toBeDisabled()
    expect(quick().getByLabelText('Network access')).toBeDisabled()
  })
})

describe('What Play starts', () => {
  it('is named under the headline, without places where a runtime keeps a setting', () => {
    const own = { ...runtime, modes: runtime.modes.map(mode => ({ ...mode, output: 'Set in PengVIn' })) }
    const { rerender } = render(playPage())
    const hero = () => screen.getByRole('region', { name: 'Session controls' })
    expect(hero()).toHaveTextContent(`${runtime.name} ${runtime.version}, 2560 × 1440`)
    rerender(playPage({ runtime: own }))
    expect(hero()).toHaveTextContent(`${runtime.name} ${runtime.version}`)
    expect(hero()).not.toHaveTextContent('Set in PengVIn')
  })
})

describe('Missing selected installation', () => {
  it('says which installation Play uses when the selected one is missing', async () => {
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
    const state = vi.spyOn(modsApi, 'state').mockResolvedValue(view(2, false, false))
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), onPlay }))
    const tile = screen.getByRole('button', { name: 'Mods: not with this one' })
    expect(tile).toBeDisabled()
    expect(tile).toHaveAccessibleDescription(MODDED_UNAVAILABLE)
    await waitFor(() => expect(state).toHaveBeenCalledWith(installationId))
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
  })

  it('says when no mods are enabled or the mods cannot be read', async () => {
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(0))
    const onPlay = vi.fn()
    const open = vi.fn()
    const { unmount } = render(playPage({ setup: setup(), runtime: available, onPlay, open }))
    await userEvent.click(await screen.findByRole('button', { name: 'Mods: none yet' }))
    expect(open).toHaveBeenCalledWith('Mods')
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
    unmount()

    vi.spyOn(modsApi, 'state').mockRejectedValue('The mod profiles file is newer than this launcher.')
    render(playPage({ setup: setup(), runtime: available }))
    expect(await screen.findByRole('button', { name: 'Mods: none yet' })).toBeEnabled()
  })

  it('plays with the enabled mods by default and switches them off on request', async () => {
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(2))
    const onPlay = vi.fn()
    const onDiagnosticPlay = vi.fn()
    const onPlayWithMods = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay, onDiagnosticPlay, onPlayWithMods }))
    await waitFor(() => expect(mods()).toHaveTextContent('On, 2 mods'))
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('modded')
    await pick('More ways to start', 'Diagnostic Play')
    expect(onDiagnosticPlay).toHaveBeenLastCalledWith('modded')
    await userEvent.click(mods())
    expect(screen.getByRole('option', { name: 'On, 2 mods' })).toHaveAccessibleDescription('Night, with its own saves')
    await userEvent.click(screen.getByRole('option', { name: 'Off' }))
    expect(onPlayWithMods).toHaveBeenCalledWith(false)
  })

  it('offers no saves of another runtime to a modded Play, which has its own', async () => {
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(2))
    const saves = makeLatestSaves()
    const page = render(playPage({ setup: setup(), runtime: available, saves }))
    await waitFor(() => expect(mods()).toHaveTextContent('On, 2 mods'))
    expect(screen.queryByRole('region', { name: 'Your latest saves' })).toBeNull()
    page.rerender(playPage({ setup: { ...setup(), playWithMods: false }, runtime: available, saves }))
    expect(screen.getByRole('region', { name: 'Your latest saves' })).toBeInTheDocument()
  })

  it('waits for the mods before it offers Play, so none start without them', async () => {
    let answer = (_: ModsView) => {}
    vi.spyOn(modsApi, 'state').mockReturnValue(new Promise(resolve => { answer = resolve }))
    render(playPage({ setup: setup(), runtime: available }))
    expect(screen.getByRole('button', { name: /^Play$/ })).toBeDisabled()
    answer(view(2))
    await waitFor(() => expect(screen.getByRole('button', { name: /^Play$/ })).toBeEnabled())
  })

  it('never turns a Play with mods that need attention into a vanilla one', async () => {
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(1, false))
    const onPlay = vi.fn()
    render(playPage({ setup: setup(), runtime: available, onPlay }))
    expect(await screen.findByText(/Your mods need a look/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('modded')
  })

  it('plays without mods while they are switched off', async () => {
    vi.spyOn(modsApi, 'state').mockResolvedValue(view(2))
    const onPlay = vi.fn()
    const onPlayWithMods = vi.fn()
    render(playPage({ setup: { ...setup(), playWithMods: false }, runtime: available, onPlay, onPlayWithMods }))
    await waitFor(() => expect(mods()).toHaveTextContent('Off'))
    await userEvent.click(screen.getByRole('button', { name: /^Play$/ }))
    expect(onPlay).toHaveBeenLastCalledWith('vanilla')
    await choose(mods(), 'On, 2 mods')
    expect(onPlayWithMods).toHaveBeenCalledWith(true)
  })
})

describe('What Play offers', () => {
  const missing: Missing = {
    downloads: [{ name: 'umu-launcher', size: 430_080 }, { name: 'GE-Proton', size: 599_002_993 }],
    packages: ['python'], command: 'pacman -S --needed --noconfirm python', help: 'Run this in a terminal: sudo pacman …', optional: false,
    why: 'Ubuntu lets the container start only with this profile.',
  }
  const hero = () => within(screen.getByRole('region', { name: 'Session controls' }))
  const show = (play: PlayState, overrides: Parameters<typeof playPage>[0] = {}) => {
    return render(playPage({ ...overrides, status: makeStatus({ play, ...overrides.status }) }))
  }

  it('has one main action for every state', () => {
    const blocked = (fix: 'accept' | 'gameFolder' | 'runtimes' | 'checkAgain' | null): PlayState => ({ state: 'blocked', reason: 'Because.', fix })
    const preparing = (task: 'start' | 'setUp' | 'shaders'): PlayState => ({ state: 'preparing', task, phase: 'Working', received: 0, total: 0 })
    const states: [PlayState, string, string, boolean][] = [
      [{ state: 'ready' }, 'Ready to play', 'Play', true],
      [{ state: 'running' }, 'Session active', 'Stop', true],
      [{ state: 'stopping' }, 'Stopping', 'Stopping', false],
      [preparing('start'), 'Starting', 'Cancel', true],
      [preparing('setUp'), 'Setting up', 'Cancel', true],
      [preparing('shaders'), 'Preparing shaders', 'Cancel', true],
      [{ state: 'setupMissing', missing }, 'Not set up yet', 'Set up', true],
      [{ state: 'failed', reason: 'Because.', session: 'fixture-session', mods: null }, 'Ended with an error', 'Retry', true],
      [{ state: 'failed', reason: 'Because.', session: null, mods: null }, 'Could not start', 'Retry', true],
      [blocked('accept'), 'Runtime changed', 'Accept & Play', true],
      [blocked('gameFolder'), 'Game files missing', 'Find the game', true],
      [blocked('runtimes'), 'Runtime unavailable', 'Choose a runtime', true],
      [blocked('checkAgain'), 'Not ready yet', 'Check again', true],
      [blocked(null), 'Runtime busy', 'Play', false],
    ]
    for (const [play, title, action, enabled] of states) {
      const page = show(play)
      expect(hero().getByRole('heading', { name: title })).toBeInTheDocument()
      const buttons = hero().getAllByRole('button').filter(button => !button.hasAttribute('aria-haspopup'))
      expect(buttons.map(button => button.textContent?.trim())).toEqual([action])
      if (enabled) expect(buttons[0]).toBeEnabled()
      else expect(buttons[0]).toBeDisabled()
      page.unmount()
    }
  })

  it('offers Set up with what it gets', async () => {
    const onSetUp = vi.fn()
    show({ state: 'setupMissing', missing }, { onSetUp })
    const note = screen.getByRole('note', { name: `What ${runtime.name} needs` })
    expect(note).toHaveTextContent(/downloads umu-launcher and GE-Proton \(/)
    expect(note).toHaveTextContent('asks for your password and runs: pacman -S --needed --noconfirm python')
    expect(note).toHaveTextContent('only with this profile')
    await userEvent.click(screen.getByRole('button', { name: 'Set up' }))
    expect(onSetUp).toHaveBeenCalledWith(missing.command)
  })

  it('shows how far it is, and another runtime can be chosen during a set-up only', async () => {
    const onStop = vi.fn()
    const downloading = { state: 'preparing', phase: 'Downloading GE-Proton', received: 299_501_496, total: 599_002_993 } as const
    const page = show({ ...downloading, task: 'setUp' }, { onStop })
    expect(screen.getByText(/Downloading GE-Proton, .* of /)).toBeInTheDocument()
    expect(screen.getByRole('progressbar')).toHaveValue(downloading.received)
    expect(screen.getByRole('combobox', { name: 'Runtime' })).toBeEnabled()
    // Not by the second half of a double click on Play.
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onStop).not.toHaveBeenCalled()
    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 600)
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(onStop).toHaveBeenCalledOnce()
    page.unmount()
    show({ ...downloading, task: 'start' })
    expect(screen.getByRole('combobox', { name: 'Runtime' })).toBeDisabled()
  })

  it('says why the shaders take a while', () => {
    const shaders = { state: 'preparing', task: 'start', received: 6400, total: 25985 } as const
    const page = show({ ...shaders, phase: 'Preparing shaders' })
    expect(screen.getByText('Preparing shaders, 24%')).toBeInTheDocument()
    expect(screen.getByText(/Only the first time .* Cancel keeps what is done/)).toBeInTheDocument()
    page.unmount()
    show({ ...shaders, phase: 'Starting the game', received: 0, total: 0 })
    expect(screen.queryByText(/Only the first time/)).not.toBeInTheDocument()
  })

  it('leads from a failure to its log and to the page that fixes it', async () => {
    vi.spyOn(api, 'sessionLog').mockResolvedValue(['last words'])
    const open = vi.fn()
    show({ state: 'failed', reason: 'Choose the game folder in Settings.', session: 'fixture-session', mods: null }, {
      open, status: { history: [makeSession({ outcome: 'Failed', explanation: 'Choose the game folder in Settings.', hasLog: true })] },
    })
    // Once, not also as the last session's explanation.
    expect(screen.getByText(/Choose the game folder in Settings/)).toBeInTheDocument()
    const alert = within(screen.getByRole('alert'))
    await userEvent.click(alert.getByRole('button', { name: 'Open Settings' }))
    expect(open).toHaveBeenCalledWith('Settings')
    await userEvent.click(alert.getByRole('button', { name: 'View log' }))
    expect(await screen.findByText('last words')).toBeInTheDocument()
  })

  it('sums the last session up and leads to its report', async () => {
    const onDiagnostics = vi.fn()
    const after = (session: Parameters<typeof makeSession>[0]) => show({ state: 'ready' }, { onDiagnostics, status: { history: [makeSession(session)] } })
    const { metrics } = makeSession()
    const page = after({ seconds: 4320, outcome: 'Completed', metrics: { ...metrics, realFps: 71, frameStats: { ...metrics.frameStats, lowOne: 54.2 } } })
    const summary = within(screen.getByRole('region', { name: 'Last session' }))
    expect(summary.getByText('You played for 1 h 12 min')).toBeInTheDocument()
    expect(summary.getByText(/^Ended normally, /)).toBeInTheDocument()
    expect(summary.getByText('Average').nextSibling).toHaveTextContent('71.0 FPS')
    expect(summary.getByText('1% low').nextSibling).toHaveTextContent('54.2 FPS')
    expect(summary.getByText('Measured from the time of every picture.')).toBeInTheDocument()
    await userEvent.click(summary.getByRole('button', { name: 'Full report' }))
    expect(onDiagnostics).toHaveBeenCalledWith('fixture-session')
    page.unmount()

    // A number that the runtime made is not called measured.
    const reported = after({ outcome: 'Stopped', metrics: { ...metrics, periodicFps: true, frameStats: { ...metrics.frameStats, lowOne: null } } })
    expect(screen.getByText(/^Stopped from the launcher, /)).toBeInTheDocument()
    expect(screen.getByText('As the runtime reports it.')).toBeInTheDocument()
    reported.unmount()

    // Without one there is no row of dashes.
    after({ outcome: 'Ended', metrics: { ...metrics, realFps: null } })
    expect(screen.getByText(/^How it ended is not known, /)).toBeInTheDocument()
    expect(screen.queryByText('Average')).toBeNull()
    expect(screen.getByText(/^The runtime reported no frame rate\./)).toBeInTheDocument()
  })

  it('offers the version before when the present one has not gone well yet', async () => {
    const onGoBack = vi.fn()
    const failed = (previous: string | null) => show({ state: 'failed', reason: 'The game crashed.', session: null, mods: null, previous }, { onGoBack })
    const page = failed('v1.3.0')
    const way = within(screen.getByRole('region', { name: /has not gone well yet$/ }))
    expect(way.getByText(/Saves and settings stay/)).toHaveTextContent(/^v1\.3\.0, the version before, is still on this computer/)
    await userEvent.click(way.getByRole('button', { name: 'Go back to v1.3.0 and retry' }))
    expect(onGoBack).toHaveBeenCalledWith('vanilla')
    page.unmount()
    failed(null)
    expect(screen.queryByRole('region', { name: /has not gone well yet$/ })).toBeNull()
  })

  it('names the mods that changed since a session that went well, and takes them back', async () => {
    const [onTakeModsBack, onPlay] = [vi.fn(), vi.fn()]
    const failed = (mods: ModSuspects) => show({ state: 'failed', reason: 'The game crashed.', session: 'fixture-session', mods }, { onTakeModsBack, onPlay })
    const page = failed({ compared: true, undo: 'both', changed: [
      { name: 'Storm Season', version: '1.6', updated: true, versionBefore: '1.5' },
      { name: 'Neon Nights', version: null, updated: false, versionBefore: null },
    ] })
    const mods = within(screen.getByRole('region', { name: 'Mods changed since the last session that went well' }))
    expect(mods.getByText(/^Storm Season \(1\.5 to 1\.6\), Neon Nights \(new\)\./)).toBeInTheDocument()
    await userEvent.click(mods.getByRole('button', { name: 'Undo and retry' }))
    expect(onTakeModsBack).toHaveBeenCalledOnce()
    await userEvent.click(mods.getByRole('button', { name: 'Play without mods' }))
    expect(onPlay).toHaveBeenCalledWith('vanilla')
    page.unmount()

    const many = failed({ compared: true, undo: 'turnOff', changed: Array.from({ length: 9 }, (_, at) => (
      { name: `Mod ${at}`, version: '1', updated: false, versionBefore: null })) })
    expect(screen.getByText(/Mod 5 \(new\) and 3 more\./)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Turn off and retry' })).toBeInTheDocument()
    many.unmount()

    // Nothing to compare with, or nothing changed: only vanilla is left to try.
    for (const [compared, title] of [[false, 'This session had mods on'], [true, 'Your mods did not change']] as const) {
      const page = failed({ compared, changed: [], undo: null })
      const mods = within(screen.getByRole('region', { name: title }))
      expect(mods.getAllByRole('button').map(button => button.textContent)).toEqual(['Play without mods'])
      page.unmount()
    }
  })

  it('takes a failure from an earlier day for history', () => {
    show({ state: 'ready' }, { status: { history: [makeSession({ outcome: 'Failed', explanation: 'The game ran out of memory.' })] } })
    expect(screen.getByText('Ready to play')).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(screen.getByText('The game ran out of memory.')).toBeInTheDocument()
  })
})
