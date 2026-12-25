import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { pickPath } from '@/lib/picker'
import { SettingsPage } from './settings'
import { makeSetup } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }

vi.mock('@/lib/picker', () => ({ pickPath: vi.fn() }))

describe('Settings folders', () => {
  it('saves a chosen game folder at once', async () => {
    vi.mocked(pickPath).mockResolvedValue('/home/p/Games/Build')
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: true, writable: true })
    const save = vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/home/p/Games'], gameDirectory: '/home/p/Games/Build', execution: 'standard' })
    const refresh = vi.fn().mockResolvedValue(undefined)
    render(<SettingsPage setup={makeSetup({ runtimeRoots: ['/home/p/Games'], gameDirectory: '/home/p/Games' })} pending={false} run={run} refresh={refresh} open={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Change/ }))
    await waitFor(() => expect(save).toHaveBeenCalledWith(['/home/p/Games'], '/home/p/Games/Build'))
    expect(refresh).toHaveBeenCalled()
  })

  it('explains an unusable folder and saves nothing', async () => {
    vi.mocked(pickPath).mockResolvedValue('/root/private')
    vi.spyOn(api, 'validateDirectory').mockResolvedValue({ valid: false, canCreate: false, reason: 'VI Launcher is not allowed to read that folder.' })
    const save = vi.spyOn(api, 'saveHostSettings')
    render(<SettingsPage setup={makeSetup()} pending={false} run={run} refresh={vi.fn()} open={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: /Add runtime folder/ }))
    expect(await screen.findByText('VI Launcher is not allowed to read that folder.')).toBeInTheDocument()
    expect(save).not.toHaveBeenCalled()
  })

  it('removes a runtime folder without touching the game folder', async () => {
    const save = vi.spyOn(api, 'saveHostSettings').mockResolvedValue({ runtimeRoots: ['/a'], gameDirectory: '/g', execution: 'standard' })
    render(<SettingsPage setup={makeSetup({ runtimeRoots: ['/a', '/b'], gameDirectory: '/g' })} pending={false} run={run} refresh={vi.fn()} open={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: 'Remove /b' }))
    await waitFor(() => expect(save).toHaveBeenCalledWith(['/a'], '/g'))
  })
})

describe('Runtime folders', () => {
  it('says when there are none instead of bringing back a default', () => {
    render(<SettingsPage setup={makeSetup({ runtimeRoots: [], gameDirectory: '/g' })} pending={false} run={run} refresh={vi.fn()} open={vi.fn()} />)
    expect(screen.getByText(/No extra runtime folders\./)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Remove/ })).not.toBeInTheDocument()
  })
})

describe('Settings as the place for updates', () => {
  it('opens Updates and leaves the execution mode to host.json', async () => {
    const open = vi.fn()
    render(<SettingsPage setup={makeSetup()} pending={false} run={run} refresh={vi.fn()} open={open} />)
    expect(screen.queryByRole('button', { name: /Manage runtimes/ })).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /Updates/ }))
    expect(open.mock.calls).toEqual([['Updates']])
    expect(screen.queryByLabelText('Execution mode')).not.toBeInTheDocument()
    expect(screen.getByText(/set "execution" in host.json/)).toBeInTheDocument()
  })
})

describe('While you play', () => {
  const page = (setup = {}, playing = false, done = run) =>
    <SettingsPage setup={makeSetup({ mock: false, keepAwake: true, keepAwakeAvailable: true, performanceProfile: false, performanceAvailable: true, ...setup })} playing={playing} pending={false} run={done} refresh={vi.fn()} open={vi.fn()} />

  it('changes one option and keeps the other', async () => {
    vi.spyOn(api, 'protons').mockResolvedValue({ chosen: null, found: [] })
    const save = vi.spyOn(api, 'sessionOptions').mockResolvedValue(undefined)
    render(page())
    await userEvent.click(screen.getByRole('checkbox', { name: 'Keep the screen awake' }))
    expect(save).toHaveBeenLastCalledWith(false, false)
    await userEvent.click(screen.getByRole('checkbox', { name: 'Use the performance power profile' }))
    expect(save).toHaveBeenLastCalledWith(true, true)
  })

  it('says what an option needs, and that a running session goes on as it is', async () => {
    vi.spyOn(api, 'protons').mockResolvedValue({ chosen: null, found: [] })
    vi.spyOn(api, 'sessionOptions').mockResolvedValue(undefined)
    const done = vi.fn(run)
    render(page({ performanceAvailable: false }, true, done))
    expect(screen.getByRole('checkbox', { name: 'Use the performance power profile' })).toBeDisabled()
    expect(screen.getByText(/needs power-profiles-daemon/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('checkbox', { name: 'Keep the screen awake' }))
    expect(done).toHaveBeenCalledWith(expect.any(Function), 'Saved. Applies from the next session.')
  })
})

describe('Proton', () => {
  const found = [{ name: 'GE-Proton11-16', path: '/s/GE-Proton11-16' }, { name: 'Proton - Experimental', path: '/s/Proton - Experimental' }]
  const page = () => <SettingsPage setup={makeSetup({ mock: false })} pending={false} run={run} refresh={vi.fn()} open={vi.fn()} />

  it('is chosen among the ones on this computer, or automatically', async () => {
    vi.spyOn(api, 'protons').mockResolvedValue({ chosen: null, found })
    const choose = vi.spyOn(api, 'setProton').mockResolvedValue(undefined)
    render(page())
    const select = await screen.findByLabelText('Proton')
    expect(select).toHaveValue('')
    await userEvent.selectOptions(select, 'GE-Proton11-16')
    expect(choose).toHaveBeenLastCalledWith('/s/GE-Proton11-16')
  })

  it('says when the chosen one is gone', async () => {
    vi.spyOn(api, 'protons').mockResolvedValue({ chosen: '/s/GE-Proton12-1', found })
    const choose = vi.spyOn(api, 'setProton').mockResolvedValue(undefined)
    render(page())
    const select = await screen.findByLabelText('Proton')
    expect(select).toHaveDisplayValue('/s/GE-Proton12-1 (missing, Automatic is used)')
    await userEvent.selectOptions(select, 'Automatic')
    expect(choose).toHaveBeenLastCalledWith(null)
  })
})
