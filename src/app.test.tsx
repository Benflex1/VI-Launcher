import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { App } from './app'
import { api } from './lib/api'
import { alternateRuntime, makePreflight, makeSession, makeSetup, makeStatus, runtime } from './test/fixtures'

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

  it('imports and selects a runtime from the Runtimes page', async () => {
    prepare()
    const setup = makeSetup({
      runtimes: [runtime, alternateRuntime],
      prefs: { selected: runtime.id, previous: null, settings: {} },
    })
    const importRuntime = vi.spyOn(api, 'importRuntime').mockResolvedValue(runtime.id)
    const select = vi.spyOn(api, 'select').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Runtimes' }))
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/srv/New Runtime')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(importRuntime).toHaveBeenCalledWith('/srv/New Runtime', undefined)

    await userEvent.click(screen.getByRole('button', { name: 'Select build' }))
    expect(select).toHaveBeenCalledWith(alternateRuntime.id)
  })

  it('saves changed graphics settings', async () => {
    prepare()
    const setup = makeSetup()
    const save = vi.spyOn(api, 'settings').mockResolvedValue(undefined)
    vi.spyOn(api, 'setup').mockResolvedValue(setup)
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Graphics' }))
    await userEvent.selectOptions(screen.getByLabelText('Display mode'), 'windowed')
    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }))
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

  it('keeps development-only update controls out of release mode', async () => {
    prepare()
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    const staged = vi.spyOn(api, 'staged').mockResolvedValue([])
    vi.spyOn(api, 'setup').mockResolvedValue(makeSetup({ devTools: false }))
    render(<App />)

    await screen.findByText('Ready to play')
    await userEvent.click(screen.getByRole('button', { name: 'Updates' }))
    expect(await screen.findByText('Upstream commits')).toBeInTheDocument()
    expect(screen.queryByText('Runtime update')).not.toBeInTheDocument()
    expect(staged).not.toHaveBeenCalled()
  })
})
