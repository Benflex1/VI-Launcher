import { useState } from 'react'
import { ArrowUpRight, Copy, RefreshCw } from 'lucide-react'
import { api, type LauncherRelease, type LauncherUpdate, type UpdateChannel } from '@/lib/api'
import { Button } from './ui/button'
import { BusyButton, formatBytes, formatDate, Notice, Page, Row, Section, Select, Toggle, type Run } from './shared'

const REMIND_DAYS = 3

/** Update notifications for VI Launcher itself. Informational only: it reads
 * public release metadata and links to the official release page. Nothing is
 * downloaded, installed or run by the launcher. */
export function UpdatesPage({ update, onUpdate, run, pending, mock, back }: {
  update: LauncherUpdate | null
  onUpdate: (update: LauncherUpdate) => void
  run: Run
  pending: boolean
  /** Synthetic mode never contacts the network. */
  mock: boolean
  back: () => void
}) {
  const [copied, setCopied] = useState('')
  const toSettings = { label: 'Back to Settings', open: back }
  if (!update) return <Page title="Updates" back={toSettings}><p className="text">Reading update settings…</p></Page>

  const release = update.available
  const check = () => void run(async () => { onUpdate(await api.checkLauncherUpdate(false)) })
  const setAuto = (autoCheck: boolean) => void run(async () => {
    onUpdate(await api.launcherUpdateSettings(autoCheck, update.channel))
  }, autoCheck ? 'Automatic update checks enabled' : 'Automatic update checks disabled')
  const setChannel = (channel: UpdateChannel) => void run(async () => {
    onUpdate(await api.launcherUpdateSettings(update.autoCheck, channel))
  })
  const dismiss = (item: LauncherRelease, remindLater: boolean) => void run(async () => {
    onUpdate(await api.dismissLauncherUpdate(item.version, remindLater))
  }, remindLater ? `Reminder set for ${REMIND_DAYS} days` : `Version ${item.version} dismissed`)
  const open = (url: string) => void run(async () => { await api.openReleaseLink(url) })
  const copy = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url)
      setCopied(url)
    } catch {
      setCopied('')
    }
  }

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

    {release && <Section title={release.name || `VI Launcher ${release.version}`} label="Available launcher update"
      aside={release.publishedAt && <span>Published {release.publishedAt.slice(0, 10)}</span>}>
      {update.hidden && <p className="text">{update.hidden === 'dismissed' ? 'You dismissed this version, so it is not announced.' : 'A reminder is set, so it is not announced for now.'} A newer release is announced again.</p>}
      <div className="actions">
        <Button onClick={() => open(release.pageUrl)}><ArrowUpRight /> View release</Button>
        <Button variant="secondary" onClick={() => void copy(release.pageUrl)}><Copy /> Copy link</Button>
        {!update.hidden && <>
          <Button variant="quiet" disabled={pending} onClick={() => dismiss(release, true)}>Remind me in {REMIND_DAYS} days</Button>
          <Button variant="quiet" disabled={pending} onClick={() => dismiss(release, false)}>Dismiss this version</Button>
        </>}
        {copied === release.pageUrl && <span role="status">Link copied.</span>}
      </div>
      <details className="more">
        <summary>Release notes</summary>
        <p className="release-notes">{release.notes || 'No release notes supplied.'}</p>
      </details>
      {release.assets.length > 0 && <details className="more">
        <summary>Official downloads <span>{release.assets.length}</span></summary>
        <div className="rows">
          {release.assets.map(asset => <Row key={asset.url} title={asset.name} description={asset.size ? formatBytes(asset.size) : undefined}>
            <div className="actions">
              <Button size="sm" variant="secondary" onClick={() => open(asset.url)}>Open in browser</Button>
              <Button size="sm" variant="quiet" onClick={() => void copy(asset.url)}><Copy /> Copy link</Button>
              {copied === asset.url && <span role="status">Link copied.</span>}
            </div>
          </Row>)}
        </div>
      </details>}
      <p className="text">VI Launcher never downloads or installs updates itself. Download from the release page, then check the file against <code>SHA256SUMS</code> as described in the project's security notes. If you installed from a package manager, update through it instead.</p>
    </Section>}

    <Section title="How it checks">
      <div className="rows">
        <Row title="Update channel" description="Stable offers final releases only. Pre-releases also offers alpha, beta and release-candidate builds.">
          <Select aria-label="Update channel" value={update.channel} disabled={pending || mock}
            onChange={event => setChannel(event.target.value as UpdateChannel)}>
            <option value="stable">Stable releases</option>
            <option value="prerelease">Pre-releases</option>
          </Select>
        </Row>
        <Row title="Check automatically" description="Off by default. When on, VI Launcher checks once a day while it is open, never during a session.">
          <Toggle checked={update.autoCheck} disabled={pending || mock} onChange={event => setAuto(event.target.checked)}>{update.autoCheck ? 'On' : 'Off'}</Toggle>
        </Row>
      </div>
      <p className="text">
        <strong>Network use.</strong> A check sends one HTTPS request to <code>{update.endpoint.replace('https://', '').split('?')[0]}</code> for
        the official release list. GitHub sees your IP address and a generic client name; VI Launcher sends no identifiers,
        versions, usage data or paths. Nothing is downloaded or run, and there is no telemetry.
      </p>
    </Section>
  </Page>
}
