import { useCallback, useState } from 'react'
import { ArrowUpRight, Copy, Download, RefreshCw, RotateCw, Rocket } from 'lucide-react'
import { api, type LauncherRelease, type LauncherUpdate, type UpdateChannel } from '@/lib/api'
import { Button } from './ui/button'
import { InstallState, useInstallProgress } from './needs'
import { BusyButton, formatDate, Notice, Row, Select, type Run } from './shared'

/** Installs the newer launcher. It lives in the application shell, so that an
 * update goes on while another page is open. */
export function useLauncherInstaller(onUpdate: (update: LauncherUpdate) => void) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const attempt = useCallback(async (action: () => Promise<void>) => {
    setBusy(true)
    setError('')
    try {
      await action()
    } catch (reason) {
      setError(String(reason))
    } finally {
      setBusy(false)
    }
  }, [])
  /** One click: download, check, put in place, restart. */
  const install = useCallback(() => attempt(async () => {
    const view = await api.installLauncherUpdate(false)
    onUpdate(view)
    if (view.install.ready) await api.restartLauncher()
  }), [attempt, onUpdate])
  /** The user's setting: the new version is used from the next start. */
  const installQuietly = useCallback(() => attempt(async () => onUpdate(await api.installLauncherUpdate(true))), [attempt, onUpdate])
  const restart = useCallback(() => attempt(api.restartLauncher), [attempt])
  return { busy, error, install, installQuietly, restart }
}

type Automatic = 'off' | 'check' | 'install'

interface Props {
  update: LauncherUpdate | null
  onUpdate: (update: LauncherUpdate) => void
  installer: ReturnType<typeof useLauncherInstaller>
  run: Run
  pending: boolean
  /** Synthetic mode never contacts the network. */
  mock: boolean
}

const REMIND_DAYS = 3

/** The newer version of VI Launcher itself, and what the launcher does about
 * new versions. */
export function LauncherUpdates({ update, onUpdate, installer, run, pending, mock }: Props) {
  const [copied, setCopied] = useState('')
  const progress = useInstallProgress(installer.busy)
  if (!update) return <section className="panel padded">
    <div className="section-title"><h2><Rocket size={18} /> VI Launcher</h2></div>
    <p className="panel-note">Reading update settings…</p>
  </section>

  const release = update.available
  const { kind, command, ready, previous } = update.install
  const automatic: Automatic = !update.autoCheck ? 'off' : update.autoInstall ? 'install' : 'check'
  const check = () => void run(async () => { onUpdate(await api.checkLauncherUpdate(false)) })
  const setAutomatic = (choice: Automatic) => void run(async () => {
    onUpdate(await api.launcherUpdateSettings(choice !== 'off', choice === 'install', update.channel))
  }, 'Saved')
  const setChannel = (channel: UpdateChannel) => void run(async () => {
    onUpdate(await api.launcherUpdateSettings(update.autoCheck, update.autoInstall, channel))
  })
  const dismiss = (item: LauncherRelease, remindLater: boolean) => void run(async () => {
    onUpdate(await api.dismissLauncherUpdate(item.version, remindLater))
  }, remindLater ? `Reminder set for ${REMIND_DAYS} days` : `Version ${item.version} dismissed`)
  const open = (url: string) => void run(async () => { await api.openReleaseLink(url) })
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(text)
    } catch {
      setCopied('')
    }
  }
  const terminal = <div className="update-command">
    <code>{command}</code>
    <Button size="sm" variant="outline" onClick={() => void copy(command)}><Copy /> Copy command</Button>
    {copied === command && <span role="status">Copied.</span>}
  </div>

  return <section className="panel padded" aria-labelledby="launcher-update-title">
    <div className="section-title">
      <h2 id="launcher-update-title"><Rocket size={18} /> VI Launcher</h2>
      <div className="actions">
        <BusyButton size="sm" variant="outline" busy={pending} disabled={mock} onClick={check}><RefreshCw /> Check for updates</BusyButton>
      </div>
    </div>
    <dl className="facts">
      <div><dt>Installed</dt><dd>{update.installed}{update.installedPrerelease ? ' · pre-release' : ''}</dd></div>
      <div><dt>Available</dt><dd>{release ? `${release.version}${release.prerelease ? ' · pre-release' : ''}` : update.status === 'never' ? 'Not checked yet' : 'None — you are up to date'}</dd></div>
      <div><dt>Last checked</dt><dd>{update.lastChecked ? formatDate(update.lastChecked) : 'Never'}</dd></div>
    </dl>

    {update.error && <Notice error>{update.error}{update.status === 'available' ? ' The result below is from the last successful check.' : ''}</Notice>}
    {mock && <Notice>Update checks are disabled in synthetic mode.</Notice>}

    {release && <div className="update-release" aria-label="Available launcher update">
      <div className="flat-row">
        <div>
          <strong>{release.name || `VI Launcher ${release.version}`}</strong>
          <p>{release.tag}{release.publishedAt ? ` · ${release.publishedAt.slice(0, 10)}` : ''}{release.prerelease ? ' · pre-release' : ''}</p>
        </div>
        <div className="actions">
          {ready === release.version
            ? <BusyButton busy={installer.busy} onClick={() => void installer.restart()}><RotateCw /> Restart now</BusyButton>
            : kind !== 'other' && <BusyButton busy={installer.busy} disabled={mock} onClick={() => void installer.install()}><Download /> Update and restart</BusyButton>}
          <Button variant="outline" onClick={() => open(release.pageUrl)}><ArrowUpRight /> View release</Button>
        </div>
      </div>
      {installer.busy && ready !== release.version && <InstallState progress={progress} onCancel={() => void api.cancelRuntimeInstall()} />}
      {installer.error && <Notice error>{installer.error}</Notice>}
      {ready === release.version ? <p className="panel-note">It is installed and starts the next time you open VI Launcher.</p>
        : kind === 'pacman' ? <p className="panel-note">Your system asks for your password to install the package.</p>
          : kind === 'other' && <>
            <p className="panel-note">This copy did not come from a release, so it cannot update itself. This command installs the newest release:</p>
            {terminal}
          </>}
      {update.hidden && <Notice>{update.hidden === 'dismissed' ? 'You dismissed this version, so the header will not announce it.' : 'A reminder is set, so the header is quiet for now.'} A newer release is announced again.</Notice>}
      <details>
        <summary>Release notes</summary>
        <p className="release-notes">{release.notes || 'No release notes supplied.'}</p>
      </details>
      {kind !== 'other' && <details>
        <summary>Update from a terminal instead</summary>
        {terminal}
      </details>}
      {!update.hidden && ready !== release.version && <div className="actions">
        <Button size="sm" variant="outline" disabled={pending} onClick={() => dismiss(release, true)}>Remind me in {REMIND_DAYS} days</Button>
        <Button size="sm" variant="ghost" disabled={pending} onClick={() => dismiss(release, false)}>Dismiss this version</Button>
      </div>}
    </div>}
    {!release && update.status === 'upToDate' && !update.error && <p className="panel-note">You have the newest {update.channel === 'stable' ? 'stable release' : 'release or pre-release'}.</p>}
    {previous && <p className="panel-note flow">The version before the last update is kept at <code>{previous}</code>.</p>}

    <div className="setting-list">
      <Row title="Update channel" description="Stable offers final releases only. Pre-releases also offers alpha, beta and release-candidate builds.">
        <Select aria-label="Update channel" value={update.channel} disabled={pending || mock}
          onChange={event => setChannel(event.target.value as UpdateChannel)}>
          <option value="stable">Stable releases</option>
          <option value="prerelease">Pre-releases</option>
        </Select>
      </Row>
      <Row title="New versions" description="VI Launcher looks once a day while it is open, never during a session.">
        <Select aria-label="New versions" value={automatic} disabled={pending || mock}
          onChange={event => setAutomatic(event.target.value as Automatic)}>
          <option value="off">Only look when I ask</option>
          <option value="check">Tell me about them</option>
          {kind === 'appImage' && <option value="install">Install them</option>}
        </Select>
      </Row>
    </div>
    <p className="panel-note flow">
      <strong>Network use.</strong> Checks send one HTTPS request to <code>{update.endpoint.replace('https://', '').split('?')[0]}</code> for
      the official release list. GitHub sees your IP address and a generic client name; VI Launcher sends no identifiers,
      versions, usage data or paths, and there is no telemetry. An update is downloaded from GitHub when you ask for it or
      have it installed automatically, and only a file with VI Launcher's signature is installed.
    </p>
  </section>
}
