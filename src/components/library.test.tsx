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

describe('Missing selected installation on the runtime card', () => {
  it('explains the fallback on the card', () => {
    render(runtimesPage({ setup: makeSetup({ missingActive: [{ runtimeId: runtime.id, root: '/srv/games/b', using: '/srv/Games' }] }) }))
    expect(screen.getByText(/The selected installation at \/srv\/games\/b was not found/)).toBeInTheDocument()
  })
})

describe('Compatibility catalogue and missing installations', () => {
  it('labels each runtime from its backend contract', () => {
    const imported = { ...alternateRuntime, launchIssue: 'Executable changed', contract: { ...alternateRuntime.contract, source: 'imported' as const } }
    render(runtimesPage({ setup: makeSetup({ runtimes: [runtime, imported] }) }))
    const first = screen.getByRole('list', { name: `${runtime.name} compatibility` })
    expect(first).toHaveTextContent(/Supported/)
    const second = screen.getByRole('list', { name: `${imported.name} compatibility` })
    expect(second).toHaveTextContent(/Unsupported here/)
    expect(second).toHaveTextContent(/Imported/)
    expect(second).not.toHaveTextContent(/Reviewed/)
  })

  it('forgets a missing installation only after confirmation', async () => {
    const forget = vi.spyOn(api, 'forgetMissingInstallation').mockResolvedValue(undefined)
    const refresh = vi.fn()
    const setup = makeSetup({
      detached: [{ installationId: 'cnf-v130-import.00000000000000dd', runtimeId: 'cnf-v130-import', root: '/srv/games/alt', origin: 'external', backups: 0, accepted: false }],
    })
    render(<RuntimesPage setup={setup} pending={false} active={false} select={vi.fn()} rollback={vi.fn()}
      refresh={refresh} accept={vi.fn()} installation={vi.fn()} importRuntime={vi.fn()} />)

    await userEvent.click(screen.getByRole('button', { name: 'Forget' }))
    expect(screen.getByText(/Backups and files are kept/)).toBeInTheDocument()
    expect(forget).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Confirm forget' }))
    expect(forget).toHaveBeenCalledWith('cnf-v130-import.00000000000000dd')
    expect(await screen.findByText(/Installation forgotten/)).toBeInTheDocument()
    expect(refresh).toHaveBeenCalled()
  })

  it('relocates a missing installation only to one of the same runtime', async () => {
    const relocate = vi.spyOn(api, 'relocateInstallation').mockResolvedValue(false)
    const refresh = vi.fn()
    const setup = makeSetup({
      installations: [
        { installationId: `${runtime.id}.00000000000000aa`, runtimeId: runtime.id, version: '1', root: '/srv/games/moved', origin: 'external', source: 'reviewed', active: true },
        { installationId: 'other.00000000000000bb', runtimeId: 'other', version: '1', root: '/srv/games/other', origin: 'external', source: 'reviewed', active: true },
      ],
      detached: [{ installationId: `${runtime.id}.00000000000000cc`, runtimeId: runtime.id, root: '/srv/games/old', origin: 'external', backups: 2, accepted: true }],
    })
    render(<RuntimesPage setup={setup} pending={false} active={false} select={vi.fn()} rollback={vi.fn()}
      refresh={refresh} accept={vi.fn()} installation={vi.fn()} importRuntime={vi.fn()} />)

    expect(screen.getByText('Missing installations')).toBeInTheDocument()
    expect(screen.getByText(/2 backups · executable accepted/)).toBeInTheDocument()
    const target = screen.getByLabelText('New location of /srv/games/old')
    expect(screen.queryByRole('option', { name: '/srv/games/other' })).not.toBeInTheDocument()
    await userEvent.selectOptions(target, '/srv/games/moved')
    await userEvent.click(screen.getByRole('button', { name: 'Relocate' }))
    expect(relocate).toHaveBeenCalledWith(`${runtime.id}.00000000000000cc`, `${runtime.id}.00000000000000aa`)
    expect(await screen.findByText(/accept it again before launching/)).toBeInTheDocument()
    expect(refresh).toHaveBeenCalled()
  })

  it('keeps the relocation result once the last missing installation is resolved', async () => {
    vi.spyOn(api, 'relocateInstallation').mockResolvedValue(true)
    const installations = [
      { installationId: `${runtime.id}.00000000000000aa`, runtimeId: runtime.id, version: '1', root: '/srv/games/moved', origin: 'external' as const, source: 'reviewed' as const, active: true },
    ]
    const before = makeSetup({
      installations,
      detached: [{ installationId: `${runtime.id}.00000000000000cc`, runtimeId: runtime.id, root: '/srv/games/old', origin: 'external', backups: 0, accepted: true }],
    })
    const after = makeSetup({ installations, detached: [] })
    const page = (setup: typeof before, refresh: () => void) => <RuntimesPage setup={setup} pending={false} active={false}
      select={vi.fn()} rollback={vi.fn()} refresh={refresh} accept={vi.fn()} installation={vi.fn()} importRuntime={vi.fn()} />
    const view = render(page(before, () => view.rerender(page(after, vi.fn()))))

    await userEvent.selectOptions(screen.getByLabelText('New location of /srv/games/old'), '/srv/games/moved')
    await userEvent.click(screen.getByRole('button', { name: 'Relocate' }))

    await waitFor(() => expect(screen.queryByText('Missing installations')).not.toBeInTheDocument())
    expect(screen.getByText(/executable acceptance were kept/)).toBeInTheDocument()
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

  it('keeps managed installation disabled when the backend contract is not eligible', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'lifecycleReleases').mockResolvedValue([{
      tag: 'v1.3.0', name: 'Runtime 1.3.0', prerelease: false, publishedAt: '2026-12-01T00:00:00Z', notes: '',
      assets: [{ name: 'runtime-linux-FULL.zip', url: 'https://github.com/upstream/project/releases/download/v1.3.0/runtime-linux-FULL.zip', size: 1048576, digestUrl: null }],
    }])
    const download = vi.spyOn(api, 'lifecycleDownload')
    render(<UpdatesPage runtime={runtime} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()} />)

    await userEvent.click(await screen.findByRole('button', { name: 'Check releases' }))
    await userEvent.click(await screen.findByText('Runtime 1.3.0'))
    expect(screen.getByRole('button', { name: 'Import-only' })).toBeDisabled()
    expect(screen.queryByRole('button', { name: 'Download & install' })).not.toBeInTheDocument()
    expect(screen.getByText(/Managed installation is not available yet/)).toBeInTheDocument()
    expect(download).not.toHaveBeenCalled()
  })

  it('offers managed installation only for an eligible contract', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'lifecycleReleases').mockResolvedValue([{
      tag: 'v1.3.0', name: 'Runtime 1.3.0', prerelease: false, publishedAt: '2026-12-01T00:00:00Z', notes: '',
      assets: [{ name: 'runtime-linux-FULL.zip', url: 'https://github.com/upstream/project/releases/download/v1.3.0/runtime-linux-FULL.zip', size: 1048576, digestUrl: null }],
    }])
    const eligible = { ...runtime, contract: { ...runtime.contract, managedInstall: { eligible: true, reason: null } } }
    render(<UpdatesPage runtime={eligible} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()} />)

    await userEvent.click(await screen.findByRole('button', { name: 'Check releases' }))
    await userEvent.click(await screen.findByText('Runtime 1.3.0'))
    expect(screen.getByRole('button', { name: 'Download & install' })).toBeEnabled()
    expect(screen.queryByText(/shown for reference/)).not.toBeInTheDocument()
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

describe('Backup ownership', () => {
  it('names the installation each backup belongs to', async () => {
    const installation = (id: string, root: string, active: boolean) => ({
      installationId: id, runtimeId: runtime.id, version: 'fixture-1', root, origin: 'external' as const,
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
      detached: [{ installationId: 'cnf.cccccccccccccccc', runtimeId: runtime.id, root: '/srv/games/old', origin: 'external', backups: 1, accepted: false }],
    })
    render(<SavesPage setup={setup} pending={false} running={false} run={run} onSetup={vi.fn()} />)

    expect(await screen.findByText(/\/srv\/games\/a · active/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/b$/)).toBeInTheDocument()
    expect(screen.getByText(/\/srv\/games\/old · missing/)).toBeInTheDocument()
    expect(screen.getAllByText(/Installation:/)).toHaveLength(3)
  })
})
