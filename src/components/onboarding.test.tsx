import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { OnboardingView } from './onboarding'
import { makeSetup, runtime } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }

describe('First-time setup', () => {
  beforeEach(() => {
    vi.spyOn(api, 'runtimeCatalog').mockResolvedValue([])
    vi.spyOn(api, 'foundRuntimes').mockResolvedValue([])
    vi.spyOn(api, 'refreshRuntimeCatalog').mockResolvedValue(false)
  })

  it('finds the game and its runtime from one folder and continues to Play', async () => {
    let setup = makeSetup({ needsSetup: true, runtimes: [], prefs: { selected: '', settings: {} } })
    const firstRun = vi.spyOn(api, 'firstRun').mockResolvedValue({
      gameDirectory: '/srv/Game Files', gameFilesFound: true, runtime: runtime.id, imported: true,
    })
    const complete = vi.spyOn(api, 'completeSetup').mockResolvedValue(undefined)
    const onClose = vi.fn()
    const view = render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={onClose} />)
    expect(screen.getByRole('button', { name: /Continue/ })).toBeDisabled()

    await userEvent.type(screen.getByLabelText('Game folder'), '/srv/Game Files/Build')
    await userEvent.click(screen.getByRole('button', { name: /Find/ }))
    await waitFor(() => expect(firstRun).toHaveBeenCalledWith('/srv/Game Files/Build'))
    // The refreshed setup now has the imported runtime selected.
    setup = makeSetup({ needsSetup: true })
    view.rerender(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={onClose} />)
    expect(await screen.findByText('/srv/Game Files')).toBeInTheDocument()
    expect(screen.getByText(new RegExp(runtime.name))).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: /Continue to Play/ }))
    await waitFor(() => expect(complete).toHaveBeenCalled())
    expect(onClose).toHaveBeenCalled()
  })

  it('offers to choose the runtime folder when none was found', async () => {
    const setup = makeSetup({ needsSetup: true, runtimes: [], prefs: { selected: '', settings: {} } })
    vi.spyOn(api, 'firstRun').mockResolvedValue({ gameDirectory: '/srv/Game', gameFilesFound: false, runtime: null, imported: false })
    const importRuntime = vi.spyOn(api, 'importRuntime').mockResolvedValue('cnf-v117-amd')
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.type(screen.getByLabelText('Game folder'), '/srv/Game')
    await userEvent.click(screen.getByRole('button', { name: /Find/ }))
    expect(await screen.findByText(/game files a runtime expects were not found/)).toBeInTheDocument()
    expect(screen.getByText('Not found')).toBeInTheDocument()
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/opt/runtimes/cnf')
    await userEvent.click(screen.getByRole('button', { name: 'Add runtime' }))
    await waitFor(() => expect(importRuntime).toHaveBeenCalledWith('/opt/runtimes/cnf'))
  })

  it('shows a refusal as an error and stays usable', async () => {
    const setup = makeSetup({ needsSetup: true, runtimes: [], prefs: { selected: '', settings: {} } })
    vi.spyOn(api, 'importRuntime').mockRejectedValue('No supported runtime layout was found. Nothing was changed.')
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)

    await userEvent.type(screen.getByLabelText('Runtime folder'), '/tmp/unknown')
    await userEvent.click(screen.getByRole('button', { name: 'Add runtime' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was changed')
    expect(screen.getByRole('button', { name: 'Add runtime' })).toBeEnabled()
  })

  it('lets a user with runtimes already found continue right away', () => {
    render(<OnboardingView setup={makeSetup({ needsSetup: true })} run={run} refresh={vi.fn()} onClose={vi.fn()} />)
    expect(screen.getByRole('button', { name: /Continue to Play/ })).toBeEnabled()
    expect(screen.queryByLabelText('Runtime folder')).toBeNull()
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

  it('tells the user when the computer is outside the supported configuration', () => {
    const setup = makeSetup({ needsSetup: true, unsupportedHost: 'VI Launcher supports 64-bit Intel/AMD (x86_64) Linux only; this computer is aarch64.' })
    render(<OnboardingView setup={setup} run={run} refresh={vi.fn()} onClose={vi.fn()} />)
    expect(screen.getByRole('alert')).toHaveTextContent('aarch64')
  })
})
