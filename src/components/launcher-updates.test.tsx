import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api, type LauncherUpdate } from '@/lib/api'
import { LauncherUpdates } from './launcher-updates'
import { UpdatesPage } from './library'
import { makeLauncherUpdate, newerRelease, runtime } from '@/test/fixtures'

const run = async (action: () => Promise<void>) => { await action() }
const available = (overrides: Partial<LauncherUpdate> = {}) =>
  makeLauncherUpdate({ status: 'available', available: newerRelease, lastChecked: 1_800_000_000, ...overrides })

function mount(update: LauncherUpdate | null, onUpdate = vi.fn(), mock = false) {
  render(<LauncherUpdates update={update} onUpdate={onUpdate} run={run} pending={false} mock={mock} />)
  return onUpdate
}

describe('Launcher update notifications', () => {
  it('shows installed and available versions with notes and official links', async () => {
    mount(available())
    expect(screen.getByText('0.5.0-alpha.2 · pre-release')).toBeInTheDocument()
    expect(screen.getByText('0.6.0-beta.1 · pre-release')).toBeInTheDocument()
    expect(screen.getByText(/First public beta/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /View release/ })).toBeInTheDocument()
    expect(screen.getByText('VI-Launcher-x86_64.AppImage')).toBeInTheDocument()
    expect(screen.getByText('50.0 MiB')).toBeInTheDocument()
  })

  it('opens only the link the backend supplied, through the backend', async () => {
    const open = vi.spyOn(api, 'openReleaseLink').mockResolvedValue(undefined)
    mount(available())
    await userEvent.click(screen.getByRole('button', { name: /View release/ }))
    expect(open).toHaveBeenCalledWith(newerRelease.pageUrl)
    await userEvent.click(screen.getByRole('button', { name: 'Open in browser' }))
    expect(open).toHaveBeenLastCalledWith(newerRelease.assets[0].url)
    // Nothing is fetched or installed by the UI.
    expect(document.querySelector('a[href]')).toBeNull()
  })

  it('copies a link when no browser opener exists', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    mount(available())
    await userEvent.click(screen.getAllByRole('button', { name: /Copy link/ })[0])
    expect(writeText).toHaveBeenCalledWith(newerRelease.pageUrl)
    expect((await screen.findAllByText('Link copied.')).length).toBeGreaterThan(0)
  })

  it('checks manually and shows the result', async () => {
    const onUpdate = vi.fn()
    const check = vi.spyOn(api, 'checkLauncherUpdate').mockResolvedValue(available())
    mount(makeLauncherUpdate(), onUpdate)
    expect(screen.getByText('Not checked yet')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /Check for updates/ }))
    expect(check).toHaveBeenCalledWith(false)
    await waitFor(() => expect(onUpdate).toHaveBeenCalledWith(available()))
  })

  it('reports an up-to-date launcher', () => {
    mount(makeLauncherUpdate({ status: 'upToDate', lastChecked: 1_800_000_000, channel: 'stable', installed: '0.6.0', installedPrerelease: false }))
    expect(screen.getByText('None — you are up to date')).toBeInTheDocument()
    expect(screen.getByText(/newest stable release/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /View release/ })).not.toBeInTheDocument()
  })

  it('shows offline, rate-limit and API failures without hiding the last good result', () => {
    for (const error of [
      'Cannot reach api.github.com. Check your internet connection, VPN or proxy and try again.',
      'api.github.com is limiting requests from this connection (HTTP 403). Wait up to an hour and try again.',
      'GitHub returned an unexpected answer. Try again later.',
    ]) {
      const { unmount } = render(<LauncherUpdates update={available({ error })} onUpdate={vi.fn()} run={run} pending={false} mock={false} />)
      expect(screen.getByRole('alert')).toHaveTextContent(error)
      expect(screen.getByRole('alert')).toHaveTextContent('last successful check')
      expect(screen.getByText('0.6.0-beta.1 · pre-release')).toBeInTheDocument()
      unmount()
    }
  })

  it('dismisses one version or sets a reminder', async () => {
    const dismiss = vi.spyOn(api, 'dismissLauncherUpdate').mockResolvedValue(available({ hidden: 'dismissed' }))
    mount(available())
    await userEvent.click(screen.getByRole('button', { name: /Remind me in 3 days/ }))
    expect(dismiss).toHaveBeenLastCalledWith('0.6.0-beta.1', true)
    await userEvent.click(screen.getByRole('button', { name: 'Dismiss this version' }))
    expect(dismiss).toHaveBeenLastCalledWith('0.6.0-beta.1', false)
  })

  it('keeps a dismissed release visible on the page but explains the header is quiet', () => {
    mount(available({ hidden: 'dismissed' }))
    expect(screen.getByText(/You dismissed this version/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Dismiss this version' })).not.toBeInTheDocument()
  })

  it('discloses network behaviour and never claims telemetry or automatic installation', () => {
    mount(makeLauncherUpdate())
    const text = document.body.textContent ?? ''
    expect(text).toContain('api.github.com/repos/Benflex1/VI-Launcher/releases')
    expect(text).toMatch(/no identifiers, versions, usage data or paths/)
    expect(text).toMatch(/no telemetry/)
    expect(text).toMatch(/Nothing is downloaded or run/)
    expect(screen.getByText('Network use.').closest('p')).toHaveClass('flow')
    expect(screen.getByRole('checkbox')).not.toBeChecked()
  })

  it('opts in to automatic checks and switches channel through the backend', async () => {
    const settings = vi.spyOn(api, 'launcherUpdateSettings').mockResolvedValue(makeLauncherUpdate({ autoCheck: true }))
    mount(makeLauncherUpdate())
    await userEvent.click(screen.getByRole('checkbox'))
    expect(settings).toHaveBeenLastCalledWith(true, 'prerelease')
    await userEvent.selectOptions(screen.getByLabelText('Update channel'), 'stable')
    expect(settings).toHaveBeenLastCalledWith(false, 'stable')
  })

  it('is inert in synthetic mode', () => {
    mount(makeLauncherUpdate(), vi.fn(), true)
    expect(screen.getByRole('button', { name: /Check for updates/ })).toBeDisabled()
    expect(screen.getByRole('checkbox')).toBeDisabled()
    expect(screen.getByText(/disabled in synthetic mode/)).toBeInTheDocument()
  })

  it('renders release notes as text, never as markup', () => {
    const hostile = { ...newerRelease, notes: '<img src=x onerror=alert(1)><script>boom()</script>' }
    mount(available({ available: hostile }))
    expect(document.querySelector('.release-notes img, .release-notes script')).toBeNull()
    expect(screen.getByText(/<img src=x/)).toBeInTheDocument()
  })

  it('is part of the Updates page', async () => {
    vi.spyOn(api, 'managedVersions').mockResolvedValue([])
    vi.spyOn(api, 'staged').mockResolvedValue([])
    render(<UpdatesPage runtime={runtime} mock={false} devTools={false} pending={false} run={run} onActivate={vi.fn()}
      launcherUpdate={available()} onLauncherUpdate={vi.fn()} />)
    const panel = await screen.findByRole('region', { name: /VI Launcher/ })
    expect(within(panel).getByText('0.6.0-beta.1 · pre-release')).toBeInTheDocument()
    expect(screen.getByText('Upstream commits')).toBeInTheDocument()
  })
})
