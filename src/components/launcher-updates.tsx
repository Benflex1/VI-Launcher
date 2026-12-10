import { useState } from 'react'
import { ArrowUpRight, Copy, RefreshCw, Rocket } from 'lucide-react'
import { api, type LauncherRelease, type LauncherUpdate, type UpdateChannel } from '@/lib/api'
import { Button } from './ui/button'
import { BusyButton, formatBytes, formatDate, Notice, Row, Select, type Run } from './shared'

interface Props {
  update: LauncherUpdate | null
  onUpdate: (update: LauncherUpdate) => void
  run: Run
  pending: boolean
  /** Synthetic mode never contacts the network. */
  mock: boolean
}

const REMIND_DAYS = 3

/** Update notifications for VI Launcher itself. Informational only: it reads
 * public release metadata and links to the official release page. Nothing is
 * downloaded, installed or run by the launcher. */
export function LauncherUpdates({ update, onUpdate, run, pending, mock }: Props) {
  const [copied, setCopied] = useState('')
  if (!update) return <section className="panel padded">
    <div className="section-title"><h2><Rocket size={18} /> VI Launcher</h2></div>
    <p className="panel-note">Reading update settings…</p>
  </section>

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
          <Button size="sm" onClick={() => open(release.pageUrl)}><ArrowUpRight /> View release</Button>
          <Button size="sm" variant="outline" onClick={() => void copy(release.pageUrl)}><Copy /> Copy link</Button>
        </div>
      </div>
      {copied === release.pageUrl && <p className="panel-note" role="status">Link copied.</p>}
      {update.hidden && <Notice>{update.hidden === 'dismissed' ? 'You dismissed this version, so the header will not announce it.' : 'A reminder is set, so the header is quiet for now.'} A newer release is announced again.</Notice>}
      <details>
        <summary>Release notes</summary>
        <p className="release-notes">{release.notes || 'No release notes supplied.'}</p>
      </details>
      {release.assets.length > 0 && <details>
        <summary>Official downloads <span>{release.assets.length}</span></summary>
        <div className="setting-list">
          {release.assets.map(asset => <Row key={asset.url} title={asset.name} description={asset.size ? formatBytes(asset.size) : undefined}>
            <div className="actions">
              <Button size="sm" variant="outline" onClick={() => open(asset.url)}>Open in browser</Button>
              <Button size="sm" variant="ghost" onClick={() => void copy(asset.url)}><Copy /> Copy link</Button>
            </div>
            {copied === asset.url && <span role="status">Link copied.</span>}
          </Row>)}
        </div>
      </details>}
      <p className="panel-note">VI Launcher never downloads or installs updates itself. Download from the release page, then check the file against <code>SHA256SUMS</code> as described in the project's security notes. If you installed from a package manager, update through it instead.</p>
      {!update.hidden && <div className="actions">
        <Button size="sm" variant="outline" disabled={pending} onClick={() => dismiss(release, true)}>Remind me in {REMIND_DAYS} days</Button>
        <Button size="sm" variant="ghost" disabled={pending} onClick={() => dismiss(release, false)}>Dismiss this version</Button>
      </div>}
    </div>}
    {!release && update.status === 'upToDate' && !update.error && <p className="panel-note">You have the newest {update.channel === 'stable' ? 'stable release' : 'release or pre-release'}.</p>}

    <div className="setting-list">
      <Row title="Update channel" description="Stable offers final releases only. Pre-releases also offers alpha, beta and release-candidate builds.">
        <Select aria-label="Update channel" value={update.channel} disabled={pending || mock}
          onChange={event => setChannel(event.target.value as UpdateChannel)}>
          <option value="stable">Stable releases</option>
          <option value="prerelease">Pre-releases</option>
        </Select>
      </Row>
      <Row title="Check automatically" description="Off by default. When on, VI Launcher checks once a day while it is open, never during a session.">
        <label className="check">
          <input type="checkbox" checked={update.autoCheck} disabled={pending || mock}
            onChange={event => setAuto(event.target.checked)} />
          {update.autoCheck ? 'On' : 'Off'}
        </label>
      </Row>
    </div>
    <p className="panel-note">
      <strong>Network use.</strong> A check sends one HTTPS request to <code>{update.endpoint.replace('https://', '').split('?')[0]}</code>,
      the public release list of the official VI Launcher repository. GitHub receives your IP address and a generic client name;
      VI Launcher sends no identifiers, installed versions, usage data or file paths and has no telemetry. Nothing is downloaded or run.
    </p>
  </section>
}
