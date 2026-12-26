import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api, type LauncherUpdate } from '@/lib/api'
import { UpdatesPage, useLauncherInstaller } from './launcher-updates'
import { makeLauncherUpdate, newerRelease } from '@/test/fixtures'
import { choose, optionsOf } from '@/test/menus'

const run = async (action: () => Promise<void>) => { await action() }
const available = (overrides: Partial<LauncherUpdate> = {}) =>
  makeLauncherUpdate({ status: 'available', available: newerRelease, lastChecked: 1_800_000_000, ...overrides })

function Shell({ update, onUpdate = vi.fn(), mock = false, back = vi.fn() }: {
  update: LauncherUpdate | null; onUpdate?: (update: LauncherUpdate) => void; mock?: boolean; back?: () => void
}) {
  return <UpdatesPage update={update} onUpdate={onUpdate} installer={useLauncherInstaller(onUpdate)} run={run} pending={false} mock={mock} back={back} />
}

function mount(update: LauncherUpdate | null, onUpdate = vi.fn(), mock = false) {
  render(<Shell update={update} onUpdate={onUpdate} mock={mock} />)
  return onUpdate
}

const installedBy = (install: Partial<LauncherUpdate['install']>) =>
  available({ install: { ...makeLauncherUpdate().install, ...install } })

describe('Launcher updates', () => {
  it('installs the new version and restarts with one click', async () => {
    const ready = installedBy({ ready: newerRelease.version })
    const install = vi.spyOn(api, 'installLauncherUpdate').mockResolvedValue(ready)
    const restart = vi.spyOn(api, 'restartLauncher').mockResolvedValue(undefined)
    const onUpdate = mount(available())
    await userEvent.click(screen.getByRole('button', { name: 'Update and restart' }))
    expect(install).toHaveBeenCalledExactlyOnceWith(false)
    expect(onUpdate).toHaveBeenCalledWith(ready)
    expect(restart).toHaveBeenCalledOnce()
  })

  it('shows the progress and can cancel', async () => {
    vi.spyOn(api, 'installLauncherUpdate').mockReturnValue(new Promise(() => undefined))
    vi.spyOn(api, 'installProgress').mockResolvedValue({ id: 'Pierhead', phase: 'Downloading', received: 1048576, total: 2097152 })
    const cancel = vi.spyOn(api, 'cancelRuntimeInstall').mockResolvedValue(undefined)
    mount(available())
    await userEvent.click(screen.getByRole('button', { name: 'Update and restart' }))
    expect(await screen.findByText(/1.0 MiB of 2.0 MiB/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Cancel the install' }))
    expect(cancel).toHaveBeenCalledOnce()
  })

  it('says why an update failed and leaves the command for a terminal', async () => {
    vi.spyOn(api, 'installLauncherUpdate').mockRejectedValue('The release is not signed. Nothing was changed.')
    const restart = vi.spyOn(api, 'restartLauncher').mockResolvedValue(undefined)
    const writeText = vi.fn().mockResolvedValue(undefined)
    mount(installedBy({ kind: 'pacman' }))
    expect(screen.getByText(/asks for your password/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Update and restart' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was changed.')
    expect(restart).not.toHaveBeenCalled()
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await userEvent.click(screen.getByText('Update from a terminal instead'))
    await userEvent.click(screen.getByRole('button', { name: 'Copy command' }))
    expect(writeText).toHaveBeenCalledWith(makeLauncherUpdate().install.command)
  })

  it('offers only the restart once the new version is in place', async () => {
    const restart = vi.spyOn(api, 'restartLauncher').mockResolvedValue(undefined)
    mount(installedBy({ ready: newerRelease.version, previous: '/data/previous.AppImage' }))
    expect(screen.queryByRole('button', { name: 'Update and restart' })).not.toBeInTheDocument()
    expect(screen.getByText('/data/previous.AppImage')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Restart now' }))
    expect(restart).toHaveBeenCalledOnce()
  })

  it('gives a copy that did not come from a release the command at once', async () => {
    mount(installedBy({ kind: 'other' }))
    expect(screen.queryByRole('button', { name: 'Update and restart' })).not.toBeInTheDocument()
    expect(screen.getByText(makeLauncherUpdate().install.command)).toBeVisible()
    expect(await optionsOf(screen.getByLabelText('When there is a new version'))).not.toContain('Install it')
  })

  it('shows installed and available versions with notes and a link to the release', async () => {
    mount(available())
    expect(screen.getByText('0.5.0-alpha.2, pre-release')).toBeInTheDocument()
    expect(screen.getByText('0.6.0-beta.1, pre-release')).toBeInTheDocument()
    expect(screen.getByText(/First public beta/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /View release/ })).toBeInTheDocument()
  })

  it('opens only the link the backend supplied, through the backend', async () => {
    const open = vi.spyOn(api, 'openReleaseLink').mockResolvedValue(undefined)
    mount(available())
    await userEvent.click(screen.getByRole('button', { name: /View release/ }))
    expect(open).toHaveBeenCalledWith(newerRelease.pageUrl)
    expect(document.querySelector('a[href]')).toBeNull()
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
    expect(screen.getByText('None, you are up to date')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /View release/ })).not.toBeInTheDocument()
  })

  it('shows offline, rate-limit and API failures without hiding the last good result', () => {
    for (const error of [
      'Cannot reach api.github.com. Check your internet connection, VPN or proxy and try again.',
      'api.github.com is limiting requests from this connection (HTTP 403). Wait up to an hour and try again.',
      'GitHub returned an unexpected answer. Try again later.',
    ]) {
      const { unmount } = render(<Shell update={available({ error })} />)
      expect(screen.getByRole('alert')).toHaveTextContent(error)
      expect(screen.getByRole('alert')).toHaveTextContent('last successful check')
      expect(screen.getByText('0.6.0-beta.1, pre-release')).toBeInTheDocument()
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

  it('says what it sends and that only signed files are installed', () => {
    mount(makeLauncherUpdate())
    const text = document.body.textContent ?? ''
    expect(text).toContain('api.github.com/repositories/1490209194/releases')
    expect(text).toMatch(/no identifiers, versions, usage data or paths/)
    expect(text).toMatch(/no telemetry/)
    expect(text).toMatch(/only a file with Pierhead's signature is installed/)
    expect(screen.getByText('Network use.').closest('p')).toHaveClass('text')
    expect(screen.getByLabelText('When there is a new version')).toHaveTextContent('Only look when I ask')
  })

  it('sets what happens with new versions and switches the channel through the backend', async () => {
    const settings = vi.spyOn(api, 'launcherUpdateSettings').mockResolvedValue(makeLauncherUpdate({ autoCheck: true }))
    mount(makeLauncherUpdate())
    await choose(screen.getByLabelText('When there is a new version'), 'Tell me about it')
    expect(settings).toHaveBeenLastCalledWith(true, false, 'prerelease')
    await choose(screen.getByLabelText('When there is a new version'), 'Install it')
    expect(settings).toHaveBeenLastCalledWith(true, true, 'prerelease')
    await choose(screen.getByLabelText('Update channel'), /^Stable/)
    expect(settings).toHaveBeenLastCalledWith(false, false, 'stable')
  })

  it('is inert in synthetic mode', () => {
    mount(makeLauncherUpdate(), vi.fn(), true)
    expect(screen.getByRole('button', { name: /Check for updates/ })).toBeDisabled()
    expect(screen.getByLabelText('When there is a new version')).toBeDisabled()
    expect(screen.getByText(/disabled in synthetic mode/)).toBeInTheDocument()
  })

  it('renders release notes as text, never as markup', () => {
    const hostile = { ...newerRelease, notes: '<img src=x onerror=alert(1)><script>boom()</script>' }
    mount(available({ available: hostile }))
    expect(document.querySelector('.prose img, .prose script')).toBeNull()
    expect(document.querySelector('.prose')).toHaveTextContent('boom()')
  })

  it('leads back to Settings', async () => {
    const back = vi.fn()
    render(<Shell update={available()} back={back} />)
    await userEvent.click(screen.getByRole('button', { name: 'Back to Settings' }))
    expect(back).toHaveBeenCalledOnce()
  })
})
