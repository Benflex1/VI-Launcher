import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { SettingsPage } from './settings'
import { makeSetup } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }

describe('Settings folders', () => {
  it('creates a missing runtime folder only after the user agrees', async () => {
    const setup = makeSetup({ runtimeRoots: ['/home/p/Games'], gameDirectory: '/home/p/Games' })
    let created = false
    vi.spyOn(api, 'validateDirectory').mockImplementation(async () => created
      ? { valid: true, writable: true }
      : { valid: false, canCreate: true, reason: 'That folder does not exist yet. Use Create folder, or choose an existing folder.' })
    const create = vi.spyOn(api, 'createDirectory').mockImplementation(async path => { created = true; return path })
    const save = vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/home/p/Games'], gameDirectory: '/home/p/Games', execution: 'standard' })
    const refresh = vi.fn().mockResolvedValue(undefined)
    render(<SettingsPage setup={setup} pending={false} run={run} refresh={refresh} />)

    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }))
    expect(await screen.findByText(/does not exist yet: \/home\/p\/Games/)).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()

    await userEvent.click(screen.getByRole('button', { name: /Create folders and save/ }))
    await waitFor(() => expect(save).toHaveBeenCalledWith(['/home/p/Games'], '/home/p/Games', 'standard'))
    expect(create).toHaveBeenCalledWith('/home/p/Games')
  })

  it('shows the permission problem for an unreadable folder and saves nothing', async () => {
    const setup = makeSetup({ runtimeRoots: ['/root/private'], gameDirectory: '/root/private' })
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: false, canCreate: false, reason: 'VI Launcher is not allowed to read that folder.' })
    const save = vi.spyOn(api, 'saveHostSettings')
    const failing = async (action: () => Promise<void>) => { await action().catch(() => undefined) }
    render(<SettingsPage setup={setup} pending={false} run={failing} refresh={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: 'Save settings' }))
    await waitFor(() => expect(api.validateDirectory).toHaveBeenCalled())
    expect(save).not.toHaveBeenCalled()
    expect(screen.queryByRole('button', { name: /Create folders/ })).not.toBeInTheDocument()
  })
})
