import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { SavesPage, UpdatesPage } from './library'
import { alternateRuntime, makeBackup, makeProfile, makeSetup, runtime } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }


describe('Destructive save confirmations', () => {
  function savesPage() {
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile()], [makeBackup()]])
    return <SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />
  }

  it('requires confirmation before deleting a backup', async () => {
    const remove = vi.spyOn(api, 'deleteBackup').mockResolvedValue(makeBackup())
    render(savesPage())
    await userEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    expect(await screen.findByText('Delete this backup?')).toBeInTheDocument()
    expect(remove).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Delete backup' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('100-fixture'))
  })

  it('requires confirmation before restoring a backup', async () => {
    const restore = vi.spyOn(api, 'restore').mockResolvedValue(makeBackup())
    render(savesPage())
    await userEvent.click(await screen.findByRole('button', { name: 'Restore' }))
    expect(await screen.findByText('Restore cnf?')).toBeInTheDocument()
    expect(restore).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Confirm restore' }))
    await waitFor(() => expect(restore).toHaveBeenCalledWith('cnf', '100-fixture'))
  })
})

describe('Modded saves', () => {
  it('restores a modded backup into its mod profile and never copies modded saves', async () => {
    const modded = makeProfile({ id: 'cnf-v124-modded-default', runtime: ['CNF with mods · Default'], modded: true })
    const candidate = makeProfile({ id: 'cnf-candidate', isolated: true })
    vi.spyOn(api, 'saves').mockResolvedValue([[makeProfile(), candidate, modded], [
      makeBackup({ id: '7-modded', profile: 'cnf-v124-modded-default' }),
    ]])
    const restore = vi.spyOn(api, 'restore').mockResolvedValue(makeBackup())
    render(<SavesPage setup={makeSetup()} pending={false} running={false} run={run} onSetup={vi.fn()} />)
    expect(await screen.findByText('Mods')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Restore' }))
    await userEvent.click(screen.getByRole('button', { name: 'Confirm restore' }))
    await waitFor(() => expect(restore).toHaveBeenCalledWith('cnf-v124-modded-default', '7-modded'))

    // Adding the latest saves to a candidate offers vanilla profiles only.
    vi.spyOn(api, 'planMigration').mockResolvedValue({ items: [], additions: 0 })
    await userEvent.click(screen.getByRole('button', { name: /Add latest saves/ }))
    const source = await screen.findByRole('combobox', { name: 'Source profile', hidden: true })
    expect(within(source).getAllByRole('option', { hidden: true }).map(option => option.getAttribute('value'))).toEqual(['cnf'])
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

    expect(await screen.findByText(/\/srv\/games\/a · active/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/b$/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/old · missing/)).toBeInTheDocument()
    expect(screen.getAllByText(/Installation:/)).toHaveLength(3)
  })
})
