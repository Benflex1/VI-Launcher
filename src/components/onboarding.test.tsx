import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { OnboardingView } from './onboarding'
import { makeSetup } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }

describe('First-time setup', () => {
  it('saves folders and reaches the runtime review step', async () => {
    const setup = makeSetup({ needsSetup: true, gameDirectory: '/srv/Games', runtimeRoots: ['/srv/Games'] })
    const refresh = vi.fn().mockResolvedValue(undefined)
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true })
    vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/srv/Games'], gameDirectory: '/srv/Game Files', execution: 'standard' })
    render(<OnboardingView setup={setup} run={run} refresh={refresh} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    const game = screen.getByLabelText('Game directory')
    await userEvent.clear(game)
    await userEvent.type(game, '/srv/Game Files')
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))

    await waitFor(() => expect(api.saveHostSettings).toHaveBeenCalledWith(['/srv/Games'], '/srv/Game Files', 'standard'))
    expect(refresh).toHaveBeenCalled()
    expect(screen.getByText('Detected hardware and runtimes')).toBeInTheDocument()
  })

  it('validates the game directory and shows the backend note', async () => {
    const setup = makeSetup({ needsSetup: true })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true, detail: { hasExpectedLayout: false, note: 'Choose the folder that contains the game build.' } })
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Validate' }))
    expect(await screen.findByText('Choose the folder that contains the game build.')).toBeInTheDocument()
    expect(api.validateDirectory).toHaveBeenCalledWith('/srv/Games', 'game')
  })

  it('surfaces folder-save failures without advancing', async () => {
    const setup = makeSetup({ needsSetup: true })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true })
    vi.spyOn(api, 'saveHostSettings').mockRejectedValue('The folder is not writable.')
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('The folder is not writable.')
    expect(screen.getByText('Game directory')).toBeInTheDocument()
  })

  it('imports a detected legacy setup and reports the result', async () => {
    const setup = makeSetup({ needsSetup: true, legacyData: '/old/vi-launcher' })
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
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Import existing setup/ }))
    expect(api.importLegacy).toHaveBeenCalledWith('/old/vi-launcher')
    expect(await screen.findByText(/Imported 2 backups, 1 session traces and 1 logs/)).toBeInTheDocument()
  })

  it('offers to create a missing default folder instead of failing on a fresh account', async () => {
    const setup = makeSetup({ needsSetup: true, gameDirectory: '/home/p/Games', runtimeRoots: ['/home/p/Games'] })
    const missing = { valid: false, canCreate: true, reason: 'That folder does not exist yet. Use Create folder, or choose an existing folder.' }
    let created = false
    vi.spyOn(api, 'validateDirectory').mockImplementation(async () => created ? { valid: true, writable: true } : missing)
    const create = vi.spyOn(api, 'createDirectory').mockImplementation(async path => { created = true; return path })
    const save = vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/home/p/Games'], gameDirectory: '/home/p/Games', execution: 'standard' })
    const refresh = vi.fn().mockResolvedValue(undefined)
    render(<OnboardingView setup={setup} run={run} refresh={refresh} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))
    // Nothing is created or saved until the user agrees.
    expect(await screen.findByText(/does not exist yet: \/home\/p\/Games/)).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()

    await userEvent.click(screen.getByRole('button', { name: /Create folders and save/ }))
    await waitFor(() => expect(save).toHaveBeenCalledWith(['/home/p/Games'], '/home/p/Games', 'standard'))
    expect(create).toHaveBeenCalledTimes(1)
    expect(create).toHaveBeenCalledWith('/home/p/Games')
    expect(await screen.findByText('Detected hardware and runtimes')).toBeInTheDocument()
  })

  it('explains an unusable folder and does not offer to create it', async () => {
    const setup = makeSetup({ needsSetup: true })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: false, canCreate: false, reason: 'VI Launcher is not allowed to read that folder. Choose a folder you own.' })
    const create = vi.spyOn(api, 'createDirectory')
    const save = vi.spyOn(api, 'saveHostSettings')
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))
    expect(await screen.findByRole('alert')).toHaveTextContent('not allowed to read that folder')
    expect(create).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()
  })

  it('reports a read-only folder as a check result', async () => {
    const setup = makeSetup({ needsSetup: true })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: false })
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getAllByRole('button', { name: /Check/ })[0])
    expect(await screen.findByText(/read-only for your user/)).toBeInTheDocument()
  })

  it('lets a first-time user import an installed runtime without leaving setup', async () => {
    const setup = makeSetup({ needsSetup: true, runtimes: [] })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true })
    vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/srv/Games'], gameDirectory: '/srv/Games', execution: 'standard' })
    const importRuntime = vi.spyOn(api, 'importRuntime').mockResolvedValue('cnf-v117-amd')
    const refresh = vi.fn().mockResolvedValue(undefined)
    render(<OnboardingView setup={setup} run={run} refresh={refresh} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))
    expect(await screen.findByText('No runtimes detected')).toBeInTheDocument()
    await userEvent.type(screen.getByLabelText('Runtime to import'), '/opt/runtimes/cnf')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    await waitFor(() => expect(importRuntime).toHaveBeenCalledWith('/opt/runtimes/cnf'))
    expect(await screen.findByText(/Imported \/opt\/runtimes\/cnf/)).toBeInTheDocument()
  })

  it('shows an import refusal as an actionable error and keeps the wizard usable', async () => {
    const setup = makeSetup({ needsSetup: true, runtimes: [] })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true })
    vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: [], gameDirectory: '', execution: 'standard' })
    vi.spyOn(api, 'importRuntime').mockRejectedValue('No supported runtime layout was found. Nothing was changed.')
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Continue/ }))
    await userEvent.click(screen.getByRole('button', { name: /Save folders/ }))
    await userEvent.type(await screen.findByLabelText('Runtime to import'), '/tmp/unknown')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was changed')
    expect(screen.getByRole('button', { name: /Continue/ })).toBeEnabled()
  })

  it('tells the user when the computer is outside the supported configuration', () => {
    const setup = makeSetup({ needsSetup: true, unsupportedHost: 'VI Launcher supports 64-bit Intel/AMD (x86_64) Linux only; this computer is aarch64.' })
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)
    expect(screen.getByRole('alert')).toHaveTextContent('aarch64')
  })
})
