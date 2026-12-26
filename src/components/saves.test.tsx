import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { SavesPage } from './saves'
import { makeBackup, makeProfile, makeSetup, runtime } from '@/test/fixtures'
import { pickPath } from '@/lib/picker'
import { choose, optionsOf, pick } from '@/test/menus'

vi.mock('@/lib/picker', () => ({ pickPath: vi.fn(async () => null) }))

const run = async (action: () => Promise<void>) => { await action() }
/** Opens an entry of the list. */
const show = async (name: string) => userEvent.click(await within(screen.getByRole('group', { name: 'All saves' })).findByRole('button', { name: new RegExp(`^${name}`) }))

describe('Destructive save confirmations', () => {
  function savesPage() {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], [makeBackup()]])
    return <SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />
  }

  it('requires confirmation before deleting a backup', async () => {
    const remove = vi.spyOn(api, 'deleteBackup').mockResolvedValue(makeBackup())
    render(savesPage())
    await screen.findByRole('button', { name: /^Restore the backup of/ })
    await pick(/^More about the backup of/, 'Delete')
    expect(await screen.findByText('Delete this backup?')).toBeInTheDocument()
    expect(remove).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Delete backup' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('100-fixture'))
  })

  it('requires confirmation before restoring a backup', async () => {
    const restore = vi.spyOn(api, 'restore').mockResolvedValue(makeBackup())
    render(savesPage())
    await userEvent.click(await screen.findByRole('button', { name: /^Restore the backup of/ }))
    expect(await screen.findByText(`Restore ${runtime.name}?`)).toBeInTheDocument()
    expect(restore).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Restore these saves' }))
    await waitFor(() => expect(restore).toHaveBeenCalledWith('cnf', '100-fixture'))
  })
})

describe('Backups with a name', () => {
  it('names a new backup, and one that is there', async () => {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], [makeBackup(), makeBackup({ id: '90-named', created: 90, name: 'Before the last mission' })]])
    const create = vi.spyOn(api, 'backup').mockResolvedValue(makeBackup())
    const name = vi.spyOn(api, 'nameBackup').mockResolvedValue(makeBackup())
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    expect(await screen.findByText('Before the last mission')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Restore “Before the last mission”' })).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Create backup' }))
    expect(create).not.toHaveBeenCalled()
    await userEvent.type(screen.getByRole('textbox', { name: 'Name of the backup' }), ' New game {Enter}')
    await waitFor(() => expect(create).toHaveBeenCalledWith('cnf', 'New game'))

    await pick(/^More about the backup of/, 'Give it a name')
    await userEvent.type(screen.getByRole('textbox', { name: 'Name of the backup' }), 'Chapter 2{Enter}')
    await waitFor(() => expect(name).toHaveBeenCalledWith('100-fixture', 'Chapter 2'))

    await pick('More about “Before the last mission”', 'Rename')
    const field = screen.getByRole('textbox', { name: 'Name of the backup' })
    expect(field).toHaveValue('Before the last mission')
    await userEvent.clear(field)
    await userEvent.click(screen.getByRole('button', { name: 'Save name' }))
    await waitFor(() => expect(name).toHaveBeenLastCalledWith('90-named', ''))
  })

  it('makes a backup without a name', async () => {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], []])
    const create = vi.spyOn(api, 'backup').mockResolvedValue(makeBackup())
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await userEvent.click(await screen.findByRole('button', { name: 'Create backup' }))
    await userEvent.keyboard('{Enter}')
    await waitFor(() => expect(create).toHaveBeenCalledWith('cnf', ''))
  })
})

describe('Backups after a session', () => {
  it('are off until they are chosen, and show up when the session is over', async () => {
    const saves = vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], []])
    const choose = vi.spyOn(api, 'setBackupAfter').mockResolvedValue()
    const page = (running: boolean) => <SavesPage setup={makeSetup()} pending={false} running={running} run={run} onSetup={vi.fn()} />
    const { rerender } = render(page(true))
    const after = await screen.findByRole('checkbox', { name: 'Back up after each session too' })
    expect(after).not.toBeChecked()
    await userEvent.click(after)
    expect(choose).toHaveBeenCalledWith(true)
    saves.mockResolvedValue([[makeProfile()], [makeBackup({ reason: 'After session' })]])
    rerender(page(false))
    expect(await screen.findByText(/After session/)).toBeInTheDocument()
  })
})

describe('Modded saves', () => {
  it('restores a modded backup into its mod profile and offers modded saves with a warning', async () => {
    const modded = makeProfile({ id: 'cnf-v124-modded-default', runtime: ['CNF with mods, Default'], modded: true })
    const candidate = makeProfile({ id: 'cnf-candidate', runtime: ['Candidate'], isolated: true, acceptsSaves: true })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile(), candidate, modded], [
      makeBackup({ id: '7-modded', profile: 'cnf-v124-modded-default' }),
    ]])
    const restore = vi.spyOn(api, 'restore').mockResolvedValue(makeBackup())
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await show('CNF with mods, Default')
    expect(screen.getByText(/^Saves made with mods\./)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /^Restore the backup of/ }))
    await userEvent.click(screen.getByRole('button', { name: 'Restore these saves' }))
    await waitFor(() => expect(restore).toHaveBeenCalledWith('cnf-v124-modded-default', '7-modded'))

    // Adding the latest saves suggests vanilla saves; modded ones can be chosen.
    expect(screen.queryByRole('button', { name: /Add latest saves/ })).toBeNull()
    await show('Candidate')
    const plan = vi.spyOn(api, 'planMigration').mockResolvedValue({ items: [], additions: 0, overridable: 0 })
    await userEvent.click(screen.getByRole('button', { name: /Add latest saves/ }))
    const source = await screen.findByRole('combobox', { name: 'Source profile', hidden: true })
    expect(source).toHaveTextContent(runtime.name)
    expect(await optionsOf(source)).toEqual([runtime.name, 'CNF with mods, Default'])
    expect(screen.queryByText(/were made with mods/)).toBeNull()
    await choose(source, 'CNF with mods, Default')
    await waitFor(() => expect(plan).toHaveBeenCalledWith('cnf-v124-modded-default', 'cnf-candidate', false))
    expect(screen.getByText(/were made with mods/)).toBeInTheDocument()
  })
})

describe('Adding saves', () => {
  it('offers to add saves only to a profile that receives them', async () => {
    const installed = makeProfile({ id: 'vodka', runtime: ['VODKA'], isolated: true, acceptsSaves: true, newestSave: 1 })
    const plainIsolated = makeProfile({ id: 'victory-hwrt', runtime: ['Victory HWRT'], isolated: true })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile(), installed, plainIsolated], []])
    const plan = vi.spyOn(api, 'planMigration').mockResolvedValue({
      items: [{ container: '0009/user/Player~1', action: 'Add', fromVersion: 4, toVersion: null, writeVersion: 4, overridable: false, bytes: 10, reason: 'The target has no save in this container' }],
      additions: 1, overridable: 0,
    })
    const migrate = vi.spyOn(api, 'migrateSaves').mockResolvedValue({ plan: { items: [], additions: 1, overridable: 0 }, backup: null, copied: 1 })
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    for (const name of [runtime.name, 'Victory HWRT']) {
      await show(name)
      expect(screen.queryByRole('button', { name: /Add latest saves/ })).toBeNull()
    }
    await show('VODKA')
    await userEvent.click(screen.getByRole('button', { name: /Add latest saves/ }))
    await waitFor(() => expect(plan).toHaveBeenCalledWith('cnf', 'vodka', false))
    await userEvent.click(await screen.findByRole('button', { name: 'Add 1 save', hidden: true }))
    await waitFor(() => expect(migrate).toHaveBeenCalledWith('cnf', 'vodka', false))
  })

  it('adds saves to a runtime that was never started', async () => {
    const fresh = makeProfile({ id: 'pengvin', runtime: ['PengVIn'], acceptsSaves: true, available: false, inventory: null, newestSave: null })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile(), fresh], []])
    const plan = vi.spyOn(api, 'planMigration').mockResolvedValue({ items: [], additions: 3, overridable: 0 })
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await show('PengVIn')
    await userEvent.click(await screen.findByRole('button', { name: /Add latest saves/ }))
    await waitFor(() => expect(plan).toHaveBeenCalledWith('cnf', 'pengvin', false))
    expect(screen.getByRole('button', { name: /Import saves/, hidden: true })).toBeEnabled()
  })

  it('adds saves the target holds in a newer state only when asked, with a warning', async () => {
    const installed = makeProfile({ id: 'bogdy', runtime: ['VIctory Bogdy'], isolated: true, acceptsSaves: true, newestSave: 1 })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile(), installed], []])
    const kept = { container: '0009/user/Player~1', action: 'Skip' as const, fromVersion: 10, toVersion: 15, writeVersion: null, overridable: true, bytes: 10, reason: 'The target has a higher version (v15)' }
    const plan = vi.spyOn(api, 'planMigration').mockImplementation(async (_source, _target, anyway) => anyway
      ? { items: [{ ...kept, action: 'Add', writeVersion: 16, reason: 'Added as v16' }], additions: 1, overridable: 1 }
      : { items: [kept], additions: 0, overridable: 1 })
    const migrate = vi.spyOn(api, 'migrateSaves').mockResolvedValue({ plan: { items: [], additions: 1, overridable: 1 }, backup: null, copied: 1 })
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await show('VIctory Bogdy')
    await userEvent.click(await screen.findByRole('button', { name: /Add latest saves/ }))
    expect(await screen.findByRole('button', { name: 'Nothing to add', hidden: true })).toBeDisabled()
    expect(screen.queryByRole('alert', { hidden: true })).toBeNull()
    await userEvent.click(screen.getByRole('checkbox', { name: 'Use these saves anyway', hidden: true }))
    await waitFor(() => expect(plan).toHaveBeenCalledWith('cnf', 'bogdy', true))
    expect(await screen.findByText(/add v10 as v16/)).toBeInTheDocument()
    expect(screen.getByRole('alert', { hidden: true })).toHaveTextContent(/restore that backup/)
    await userEvent.click(screen.getByRole('button', { name: 'Add 1 save', hidden: true }))
    await waitFor(() => expect(migrate).toHaveBeenCalledWith('cnf', 'bogdy', true))
  })
})

describe('Importing saves', () => {
  it('imports a picked folder into a profile after a preview', async () => {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile({ acceptsSaves: true })], []])
    const plan = vi.spyOn(api, 'planImport').mockResolvedValue({
      items: [{ container: '0009/user/SARC0015~f3ad35e1a05a7da0', action: 'Add', fromVersion: 0, toVersion: 3, writeVersion: 4, overridable: false, bytes: 10, reason: 'Newer than the target\'s v3' }],
      additions: 1, overridable: 0,
    })
    const save = vi.spyOn(api, 'importSaves').mockResolvedValue({ plan: { items: [], additions: 1, overridable: 0 }, backup: null, copied: 1 })
    vi.mocked(pickPath).mockResolvedValueOnce('/home/user/Downloads/saves')
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    // A single profile has nothing to copy from, but it can import.
    expect(screen.queryByRole('button', { name: /Add latest saves/ })).toBeNull()
    await userEvent.click(await screen.findByRole('button', { name: /Import saves/ }))
    expect(plan).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: /Choose folder/, hidden: true }))
    await waitFor(() => expect(plan).toHaveBeenCalledWith('/home/user/Downloads/saves', 'cnf', false))
    expect(await screen.findByText(/SARC0015~f3ad35e1a05a7da0, add as v4/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Add 1 save', hidden: true }))
    await waitFor(() => expect(save).toHaveBeenCalledWith('/home/user/Downloads/saves', 'cnf', false))
  })

  it('shows why a picked save cannot be imported', async () => {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile({ acceptsSaves: true })], []])
    vi.spyOn(api, 'planImport').mockRejectedValue('This profile has no save folder yet. Play this runtime once, then import again.')
    vi.mocked(pickPath).mockResolvedValueOnce('/home/user/Downloads/v3/manifest')
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await userEvent.click(await screen.findByRole('button', { name: /Import saves/ }))
    await userEvent.click(screen.getByRole('button', { name: /Choose save file/, hidden: true }))
    expect(await within(screen.getByRole('dialog', { hidden: true })).findByText(/Play this runtime once/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Nothing to add', hidden: true })).toBeDisabled()
  })
})

describe('Backup ownership', () => {
  it('names the installation each backup belongs to', async () => {
    const installation = (id: string, root: string, active: boolean) => ({
      installationId: id, runtimeId: runtime.id, version: 'fixture-1', root,
      source: 'reviewed' as const, active,
    })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], [
      makeBackup({ id: '1-a', installationId: 'cnf.aaaaaaaaaaaaaaaa' }),
      makeBackup({ id: '2-b', installationId: 'cnf.bbbbbbbbbbbbbbbb' }),
      makeBackup({ id: '3-moved', installationId: 'cnf.cccccccccccccccc' }),
      makeBackup({ id: '4-shared', installationId: null }),
    ]])
    const setup = makeSetup({
      installations: [installation('cnf.aaaaaaaaaaaaaaaa', '/srv/games/a', true), installation('cnf.bbbbbbbbbbbbbbbb', '/srv/games/b', false)],
      detached: [{ installationId: 'cnf.cccccccccccccccc', runtimeId: runtime.id, root: '/srv/games/old', backups: 1, accepted: false }],
    })
    render(<SavesPage setup={setup} pending={false} running={false} run={run} onSetup={vi.fn()} />)

    expect(await screen.findByText(/\/srv\/games\/a, active/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/b$/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/old, missing/)).toBeInTheDocument()
  })
})

describe('Saves without a profile', () => {
  it('keeps the backups of a runtime that is gone', async () => {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], [makeBackup({ id: '9-gone', profile: 'vodka' })]])
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    await show('vodka')
    expect(screen.getByText('Only backups are left')).toBeInTheDocument()
    // There is nothing to restore into, but nothing is lost either.
    expect(screen.getByRole('button', { name: /^Restore the backup of/ })).toBeDisabled()
    await pick(/^More about the backup of/, 'Delete')
    expect(await screen.findByText('Delete this backup?')).toBeInTheDocument()
  })
})
