import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { api, type CatalogRuntime, type FirstRun, type Setup } from '@/lib/api'
import { pickPath } from '@/lib/picker'
import { OnboardingView } from './onboarding'
import { useRuntimeInstalls } from './runtime-install'
import { makeLauncherUpdate, makeSetup, runtime } from '@/test/fixtures'

vi.mock('@/lib/picker', () => ({ pickPath: vi.fn() }))

const empty = () => makeSetup({ needsSetup: true, runtimes: [], prefs: { selected: '', settings: {} } })
const native: CatalogRuntime = {
  id: 'pengvin', name: 'PengVIn', url: 'https://radicle.example/pengvin', summary: 'A native Linux runtime.', note: null, installed: null,
  cost: 'Building takes about 5 minutes.', recommended: 'It runs without Proton on this graphics card.',
}
const other: CatalogRuntime = { id: 'larpcity', name: 'LarpCity', url: 'https://git.example/larpcity', summary: 'A Proton runtime.', note: null, installed: null }
const result = (overrides: Partial<FirstRun> = {}): FirstRun =>
  ({ gameDirectory: '/srv/Games', gameFilesFound: true, runtime: null, imported: false, ...overrides })

type Props = Omit<Parameters<typeof OnboardingView>[0], 'installs'>
/** The app holds the installs and tells how they ended. */
function Screen(props: Props) {
  const [said, setSaid] = useState('')
  const installs = useRuntimeInstalls({
    say: setSaid, onDeleted: props.refresh,
    onInstalled: async ({ id }, fresh) => { if (fresh) await api.select(id); await props.refresh() },
  })
  return <><OnboardingView {...props} installs={installs} /><p>{said}</p></>
}

/** The screen with a back end whose answers change what is set up. */
function mount(start: Setup, props: Partial<Props> = {}) {
  const onClose = vi.fn()
  const state = { setup: start }
  const page = () => <Screen setup={state.setup} refresh={refresh} update={null} onUpdate={vi.fn()} onClose={onClose} {...props} />
  const refresh = async () => { view.rerender(page()) }
  const view = render(page())
  return { onClose, now: (setup: Setup) => { state.setup = setup } }
}

describe('First-time setup', () => {
  beforeEach(() => {
    vi.mocked(pickPath).mockReset().mockResolvedValue(null)
    vi.spyOn(api, 'runtimeCatalog').mockResolvedValue([other, native])
    vi.spyOn(api, 'foundRuntimes').mockResolvedValue([])
    vi.spyOn(api, 'refreshRuntimeCatalog').mockResolvedValue(false)
    vi.spyOn(api, 'findGame').mockResolvedValue([])
    vi.spyOn(api, 'installProgress').mockResolvedValue(null)
    vi.spyOn(api, 'completeSetup').mockResolvedValue(undefined)
    vi.spyOn(api, 'select').mockResolvedValue(undefined)
    vi.spyOn(api, 'firstRun').mockResolvedValue(result())
  })

  it('takes one decision when the game is found: whether to trust the runtime for this computer', async () => {
    vi.mocked(api.findGame).mockResolvedValue(['/srv/Games/GTA6-Build'])
    const { onClose, now } = mount(empty())
    const build = vi.spyOn(api, 'buildRuntime').mockImplementation(async () => {
      now(makeSetup({ needsSetup: true }))
      return { id: 'pengvin', tag: '0.3.2', unchanged: false }
    })
    expect(screen.getByRole('status')).toHaveTextContent('Looking for your game')

    const question = await screen.findByRole('alertdialog', { name: 'Trust PengVIn?' })
    expect(api.firstRun).toHaveBeenCalledWith('/srv/Games/GTA6-Build')
    expect(screen.getByLabelText('Setup result')).toHaveTextContent('/srv/Games')
    expect(screen.getByRole('region', { name: 'Install a runtime' })).toHaveTextContent('Recommended for this computer')
    expect(screen.getByText(/runs without Proton on this graphics card/)).toBeInTheDocument()
    expect(question).toHaveTextContent('Nobody reviewed this runtime')
    expect(question).toHaveTextContent('about 5 minutes')
    // Nothing else is asked, and nothing happened without an answer.
    expect(screen.queryByLabelText('Game folder')).toBeNull()
    expect(screen.queryByText('LarpCity')).toBeNull()
    expect(build).not.toHaveBeenCalled()

    await userEvent.click(within(question).getByRole('button', { name: 'I trust it, install' }))
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
    expect(build).toHaveBeenCalledWith('pengvin', native.url, true, undefined)
    expect(api.select).toHaveBeenCalledWith('pengvin')
    expect(api.completeSetup).toHaveBeenCalledOnce()
  })

  it('uses a runtime that is on this computer before it offers a download', async () => {
    vi.mocked(api.findGame).mockResolvedValue(['/srv/Games'])
    vi.mocked(api.foundRuntimes).mockResolvedValue([{ id: 'pengvin', name: 'PengVIn', root: '/home/p/.local/share/PengVIn', problem: null }])
    const { onClose, now } = mount(empty())
    const use = vi.spyOn(api, 'useFoundRuntime').mockImplementation(async () => {
      now(makeSetup({ needsSetup: true }))
      return 'pengvin'
    })
    await userEvent.click(await screen.findByRole('button', { name: 'I trust it, use it' }))
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
    expect(use).toHaveBeenCalledWith('pengvin')
  })

  it('shows the other runtimes when the user wants another one, and stays while one is installed', async () => {
    vi.mocked(api.findGame).mockResolvedValue(['/srv/Games'])
    const { onClose, now } = mount(empty())
    let done = () => {}
    vi.spyOn(api, 'installRuntime').mockImplementation(async () => {
      await new Promise<void>(resolve => { done = resolve })
      now(makeSetup({ needsSetup: true }))
      return { id: 'larpcity', tag: 'v1.3.1', unchanged: false }
    })
    await userEvent.click(await screen.findByRole('button', { name: 'Choose another' }))
    expect(screen.queryByRole('alertdialog')).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Install LarpCity' }))
    await userEvent.click(screen.getByRole('button', { name: 'I trust it, install' }))
    expect(await screen.findByLabelText('Install progress')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Skip setup' })).toBeDisabled()
    expect(onClose).not.toHaveBeenCalled()
    done()
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
  })

  it('lets the user pick one of several copies of the game', async () => {
    vi.mocked(api.findGame).mockResolvedValue(['/home/p/Games/VI', '/mnt/disk/VI'])
    const { onClose, now } = mount(empty())
    const copies = await screen.findByRole('list', { name: 'Copies of the game' })
    expect(within(copies).getAllByRole('listitem')).toHaveLength(2)
    expect(api.firstRun).not.toHaveBeenCalled()
    now(makeSetup({ needsSetup: true }))
    await userEvent.click(within(copies).getByRole('button', { name: 'Use /mnt/disk/VI' }))
    // The runtime beside it was found with it, so nothing is left to decide.
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
    expect(api.firstRun).toHaveBeenCalledWith('/mnt/disk/VI')
  })

  it('asks for the folder when the game is not found, and says when it is the wrong one', async () => {
    vi.mocked(pickPath).mockResolvedValue('/srv/Wrong')
    vi.mocked(api.firstRun).mockResolvedValueOnce(result({ gameDirectory: '/srv/Wrong', gameFilesFound: false }))
    const { onClose, now } = mount(empty())
    expect(await screen.findByText(/^Your game was not found on this computer/)).toBeInTheDocument()
    // Choosing it in the dialog is enough.
    await userEvent.click(screen.getByTitle('Browse for Game folder'))
    expect(await screen.findByText(/not found in \/srv\/Wrong/)).toBeInTheDocument()

    now(makeSetup({ needsSetup: true }))
    const field = screen.getByLabelText('Game folder')
    await userEvent.clear(field)
    await userEvent.type(field, '/srv/Games/VI{Enter}')
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
    expect(api.firstRun).toHaveBeenLastCalledWith('/srv/Games/VI')
  })

  it('keeps what the user chose while the search still ran', async () => {
    let answer = (_: string[]) => {}
    vi.mocked(api.findGame).mockReturnValue(new Promise(resolve => { answer = resolve }))
    mount(empty())
    await userEvent.type(screen.getByLabelText('Game folder'), '/srv/Mine{Enter}')
    await waitFor(() => expect(api.firstRun).toHaveBeenCalledWith('/srv/Mine'))
    answer(['/srv/Other'])
    await screen.findByRole('alertdialog')
    expect(api.firstRun).toHaveBeenCalledOnce()
  })

  it('waits for the user when everything was there from the start', async () => {
    vi.mocked(api.findGame).mockResolvedValue(['/srv/Games'])
    const settings = vi.spyOn(api, 'launcherUpdateSettings').mockResolvedValue(makeLauncherUpdate({ autoCheck: true }))
    const onUpdate = vi.fn()
    const { onClose } = mount(makeSetup({ needsSetup: true }), { update: makeLauncherUpdate({ autoCheck: false }), onUpdate })
    expect(await screen.findByLabelText('Setup result')).toHaveTextContent(runtime.name)
    expect(screen.queryByRole('region', { name: 'Install a runtime' })).toBeNull()
    expect(onClose).not.toHaveBeenCalled()

    // Asked once, off until ticked.
    const updates = screen.getByRole('checkbox', { name: /Tell me about new versions/ })
    expect(updates).not.toBeChecked()
    await userEvent.click(updates)
    await waitFor(() => expect(onUpdate).toHaveBeenCalled())
    expect(settings).toHaveBeenCalledWith(true, true, false, 'prerelease')

    await userEvent.click(screen.getByRole('button', { name: /Continue to Play/ }))
    await waitFor(() => expect(onClose).toHaveBeenCalledOnce())
  })

  it('adds a runtime the user has, and shows a refusal without losing the page', async () => {
    vi.mocked(api.runtimeCatalog).mockResolvedValue([other])
    const importRuntime = vi.spyOn(api, 'importRuntime').mockRejectedValue('No supported runtime layout was found. Nothing was changed.')
    mount(empty())
    // Nothing is recommended here, so the list is there at once.
    expect(await screen.findByRole('button', { name: 'Install LarpCity' })).toBeInTheDocument()
    await userEvent.click(screen.getByText('I already have a runtime'))
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/tmp/unknown')
    await userEvent.click(screen.getByRole('button', { name: 'Add runtime' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was changed')
    expect(importRuntime).toHaveBeenCalledWith('/tmp/unknown')
    expect(screen.getByRole('button', { name: 'Add runtime' })).toBeEnabled()
  })

  it('imports a detected legacy setup and reports the result', async () => {
    vi.spyOn(api, 'importLegacy').mockResolvedValue({
      source: '/old/vi-launcher',
      target: '/srv/data',
      alreadyImported: false,
      preferences: true,
      sessions: true,
      registry: true,
      hostConfig: true,
      backups: 2,
      traces: 1,
      logs: 1,
      reports: 0,
      skippedExisting: [],
      runtimeRoots: ['/srv/Games'],
    })
    mount(makeSetup({ needsSetup: true, legacyData: '/old/vi-launcher' }))

    await userEvent.click(screen.getByRole('button', { name: /Import existing setup/ }))
    expect(api.importLegacy).toHaveBeenCalledWith('/old/vi-launcher')
    expect(await screen.findByText(/Imported 2 backups, 1 session traces and 1 logs/)).toBeInTheDocument()
  })

  it('tells the user when the computer is outside the supported configuration', () => {
    mount(makeSetup({ needsSetup: true, unsupportedHost: 'Pierhead supports 64-bit Intel/AMD (x86_64) Linux only; this computer is aarch64.' }))
    expect(screen.getByRole('alert')).toHaveTextContent('aarch64')
  })
})
