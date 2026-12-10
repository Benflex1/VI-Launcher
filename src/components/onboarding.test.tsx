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
})
