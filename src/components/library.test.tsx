import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { RuntimesPage, SavesPage, UpdatesPage } from './library'
import { alternateRuntime, makeBackup, makeProfile, makeSetup, runtime } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }

function runtimesPage(overrides: {
  setup?: ReturnType<typeof makeSetup>
  select?: (id: string) => void
  importRuntime?: (folder: string, descriptor?: string) => void
  accept?: (id: string) => void
} = {}) {
  return <RuntimesPage
    setup={overrides.setup ?? makeSetup()}
    pending={false}
    active={false}
    select={overrides.select ?? vi.fn()}
    rollback={vi.fn()}
    refresh={vi.fn()}
    accept={overrides.accept ?? vi.fn()}
    installation={vi.fn()}
    importRuntime={overrides.importRuntime ?? vi.fn()}
  />
}

describe('Runtime import and selection', () => {
  it('passes the selected folder and optional descriptor to the backend', async () => {
    const importRuntime = vi.fn()
    render(runtimesPage({ importRuntime }))
    await userEvent.type(screen.getByLabelText('Runtime folder'), '/srv/New Runtime')
    await userEvent.click(screen.getByRole('button', { name: 'Import runtime' }))
    expect(importRuntime).toHaveBeenCalledWith('/srv/New Runtime', undefined)
  })

  it('selects a runtime installation', async () => {
    const select = vi.fn()
    render(runtimesPage({
      setup: makeSetup({ runtimes: [runtime, alternateRuntime], prefs: { selected: runtime.id, previous: null, settings: {} } }),
      select,
    }))
    await userEvent.click(screen.getByRole('button', { name: 'Select build' }))
    expect(select).toHaveBeenCalledWith(alternateRuntime.id)
  })

  it('hides discovered developer forks unless development tools are enabled', () => {
    const discovered = [{ name: 'larp-amd', kind: 'Source checkout', path: 'cnf-eval/src/larp-amd' }]
    const { rerender } = render(runtimesPage({ setup: makeSetup({ discovered }) }))
    expect(screen.queryByText('Discovered forks')).not.toBeInTheDocument()

    rerender(runtimesPage({ setup: makeSetup({ discovered, devTools: true }) }))
    expect(screen.getByText('Discovered forks')).toBeInTheDocument()
    expect(screen.getByText('larp-amd')).toBeInTheDocument()
  })
})

describe('Updates developer-only visibility', () => {
  it('hides the internal runtime update workflow in release mode', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    const staged = vi.spyOn(api, 'staged').mockResolvedValue([])
    render(<UpdatesPage runtime={runtime} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()} />)

    // Wait for a positive observable so the effects have settled, then assert
    // that the developer-only pipeline was never touched.
    expect(await screen.findByText('Upstream commits')).toBeInTheDocument()
    expect(screen.queryByText('Runtime update')).not.toBeInTheDocument()
    expect(staged).not.toHaveBeenCalled()
  })

  it('keeps upstream browsing reachable without development tools', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'staged').mockResolvedValue([])
    const check = vi.spyOn(api, 'check').mockResolvedValue({
      repo: 'upstream/project',
      changes: [{ sha: 'abc1234567890', date: '2026-12-01T00:00:00Z', message: 'Fix a thing' }],
      releases: [],
      releaseError: '',
      changeError: null,
    })
    render(<UpdatesPage runtime={runtime} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()} />)

    await userEvent.click(await screen.findByRole('button', { name: 'Check upstream' }))
    expect(check).toHaveBeenCalledWith(runtime.id)
    expect(await screen.findByText(/Fix a thing/)).toBeInTheDocument()
  })

  it('shows an unavailable upstream project as one readable message', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'staged').mockResolvedValue([])
    vi.spyOn(api, 'check').mockResolvedValue({
      repo: 'upstream/project',
      changes: [],
      releases: [],
      releaseError: null,
      changeError: 'api.github.com reports that this repository or release no longer exists or is private (HTTP 404).',
    })
    render(<UpdatesPage runtime={runtime} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()} />)

    await userEvent.click(await screen.findByRole('button', { name: 'Check upstream' }))
    expect(await screen.findByText(/no longer exists or is private/)).toBeInTheDocument()
    expect(screen.queryByText('No upstream commits returned')).not.toBeInTheDocument()
  })

  it('shows the developer workflow when development tools are enabled', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'staged').mockResolvedValue([])
    render(<UpdatesPage runtime={runtime} mock={false} devTools pending={false} run={run} onActivate={vi.fn()} />)

    expect(await screen.findByText('Runtime update')).toBeInTheDocument()
  })
})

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

describe('Integrity acceptance', () => {
  it('offers acceptance for a changed wrapper under an accepted executable', async () => {
    const accept = vi.fn()
    const changed = {
      ...runtime, trust: 'user' as const, hashMismatch: true, accepted: true, wrapperChanged: true,
      launchIssue: 'The launch wrapper changed since it was reviewed.',
    }
    render(runtimesPage({ setup: makeSetup({ runtimes: [changed] }), accept }))
    await userEvent.click(screen.getByRole('button', { name: 'Accept this build' }))
    expect(accept).toHaveBeenCalledWith(runtime.id)
  })

  it('offers no acceptance when the accepted build is unchanged', () => {
    render(runtimesPage({ setup: makeSetup({ runtimes: [{ ...runtime, trust: 'user', hashMismatch: true, accepted: true }] }) }))
    expect(screen.queryByRole('button', { name: 'Accept this build' })).toBeNull()
  })
})
