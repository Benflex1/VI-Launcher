import { useCallback, useState } from 'react'
import { ArrowUpRight, Copy, Download, RefreshCw, RotateCw } from 'lucide-react'
import { api, type LauncherRelease, type LauncherUpdate, type UpdateChannel } from '@/lib/api'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { InstallState, useInstallProgress } from './needs'
import { Notes } from './mod-browser'
import { BusyButton, formatDate, More, Notice, Page, Row, Section, type Run } from './shared'

const REMIND_DAYS = 3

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

/** The newer version of Pierhead itself, and what the launcher does about
 * new versions. */
export function UpdatesPage({ update, onUpdate, installer, run, pending, mock, back }: {
  update: LauncherUpdate | null
  onUpdate: (update: LauncherUpdate) => void
  installer: ReturnType<typeof useLauncherInstaller>
  run: Run
  pending: boolean
  /** Synthetic mode never contacts the network. */
  mock: boolean
  back: () => void
}) {
  const [copied, setCopied] = useState('')
  const progress = useInstallProgress(installer.busy)
  const toSettings = { label: 'Back to Settings', open: back }
  if (!update) return <Page title="Updates" back={toSettings}><p className="text">Reading update settings…</p></Page>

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
  /** The new version is in place and starts next time. */
  const waiting = ready !== null && ready === release?.version
  const terminal = <div className="terminal">
    <code>{command}</code>
    <Button size="sm" variant="secondary" onClick={() => void copy(command)}><Copy /> Copy command</Button>
    {copied === command && <span role="status">Copied.</span>}
  </div>

  return <Page title="Updates" back={toSettings} actions={
    <BusyButton variant="secondary" busy={pending} disabled={mock} onClick={check}><RefreshCw /> Check for updates</BusyButton>
  }>
    <dl className="facts">
      <dt>Installed</dt><dd>{update.installed}{update.installedPrerelease && ', pre-release'}</dd>
      <dt>Available</dt><dd>{release ? `${release.version}${release.prerelease ? ', pre-release' : ''}` : update.status === 'never' ? 'Not checked yet' : 'None, you are up to date'}</dd>
      <dt>Last checked</dt><dd>{update.lastChecked ? formatDate(update.lastChecked) : 'Never'}</dd>
    </dl>
    {update.error && <Notice error>{update.error}{update.status === 'available' ? ' The result below is from the last successful check.' : ''}</Notice>}
    {mock && <Notice>Update checks are disabled in synthetic mode.</Notice>}

    {release && <Section title={release.name || `Pierhead ${release.version}`} label="Available launcher update"
      aside={release.publishedAt && <p>Published {release.publishedAt.slice(0, 10)}</p>}>
      {update.hidden && <p className="text">{update.hidden === 'dismissed' ? 'You dismissed this version, so it is not announced.' : 'A reminder is set, so it is not announced for now.'} A newer release is announced again.</p>}
      {waiting ? <p className="text">It is installed and starts the next time you open Pierhead.</p>
        : kind === 'pacman' ? <p className="text">Your system asks for your password to install the package.</p>
          : kind === 'other' && <p className="text">This copy did not come from a release, so it cannot update itself. This command installs the newest release:</p>}
      {kind === 'other' && !waiting && terminal}
      <div className="actions">
        {waiting ? <BusyButton busy={installer.busy} onClick={() => void installer.restart()}><RotateCw /> Restart now</BusyButton>
          : kind !== 'other' && <BusyButton busy={installer.busy} disabled={mock} onClick={() => void installer.install()}><Download /> Update and restart</BusyButton>}
        <Button variant="secondary" onClick={() => open(release.pageUrl)}><ArrowUpRight /> View release</Button>
        {!update.hidden && !waiting && !installer.busy && <>
          <Button variant="quiet" disabled={pending} onClick={() => dismiss(release, true)}>Remind me in {REMIND_DAYS} days</Button>
          <Button variant="quiet" disabled={pending} onClick={() => dismiss(release, false)}>Dismiss this version</Button>
        </>}
      </div>
      {installer.busy && !waiting && <InstallState progress={progress} onCancel={() => void api.cancelRuntimeInstall()} />}
      {installer.error && <Notice error>{installer.error}</Notice>}
      <More summary="Release notes">
        {release.notes ? <Notes text={release.notes} /> : <p className="text">This release has no notes.</p>}
      </More>
      {kind !== 'other' && <More summary="Update from a terminal instead">
        {terminal}
      </More>}
    </Section>}

    <Section title="New versions">
      <div className="rows">
        <Row title="When there is a new version" description="Pierhead looks once a day while it is open, never during a session.">
          <Select<Automatic> label="When there is a new version" value={automatic} disabled={pending || mock} onChange={setAutomatic} options={[
            { value: 'off', label: 'Only look when I ask' },
            { value: 'check', label: 'Tell me about it' },
            ...kind === 'appImage' ? [{ value: 'install' as const, label: 'Install it', note: 'The next start has it.' }] : [],
          ]} />
        </Row>
        <Row title="Update channel" description="Stable offers final releases only. Pre-releases also offers alpha, beta and release-candidate builds.">
          <Select<UpdateChannel> label="Update channel" value={update.channel} disabled={pending || mock} onChange={setChannel} options={[
            { value: 'stable', label: 'Stable releases' },
            { value: 'prerelease', label: 'Pre-releases', note: 'Newer, and less tried.' },
          ]} />
        </Row>
      </div>
      {previous && <p className="text">The version before the last update is kept at <code>{previous}</code>.</p>}
      <p className="text">
        <strong>Network use.</strong> A check sends one HTTPS request to <code>{update.endpoint.replace('https://', '').split('?')[0]}</code> for
        the official release list. GitHub sees your IP address and a generic client name; Pierhead sends no identifiers,
        versions, usage data or paths, and there is no telemetry. An update is downloaded from GitHub when you ask for it or
        have it installed automatically, and only a file with Pierhead's signature is installed.
      </p>
    </Section>
  </Page>
}
