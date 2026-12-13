import { Archive, Box, Check, ChevronDown, CircleAlert, Download, GitCommitHorizontal, GitMerge, FolderOpen, HardDrive, RefreshCw, RotateCcw, ShieldCheck, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, type LauncherUpdate, type Backup, type BackupFile, type DiskUsage, type InstallOutcome, type MigrationPlan, type Profile, type Runtime, type Setup } from '@/lib/api'
import { Button } from './ui/button'
import { catalogue, fallbackNotice } from '@/lib/catalogue'
import { LauncherUpdates } from './launcher-updates'
import { InstallRuntimes } from './runtime-install'
import { pickPath } from '@/lib/picker'
import { BusyButton, Empty, formatBytes, formatDate, Header, Notice, PathField, Row, Select, type Run } from './shared'

export function RuntimesPage({ setup, pending, active, select, refresh, accept, revoke, installation, importRuntime, onInstalled }: {
  setup: Setup; pending: boolean; active: boolean
  select: (id: string) => void; refresh: () => void
  accept: (runtime: Runtime) => void; revoke: (id: string) => void; installation: (id: string, root: string) => void
  importRuntime: (folder: string, descriptor?: string) => void
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
}) {
  const [folder, setFolder] = useState('')
  const [descriptor, setDescriptor] = useState('')
  // Kept here, not in the panel: a successful relocation usually resolves the
  // last missing installation, which unmounts the panel on refresh.
  const [relocation, setRelocation] = useState<{ text: string; error: boolean } | null>(null)
  const chooseFolder = async () => {
    const chosen = await pickPath({ kind: 'directory', title: 'Choose a runtime folder' })
    if (chosen) importRuntime(chosen)
  }
  return <>
    <Header title="Runtimes" description={`Adapter interface v${setup.version}`} actions={<>
      <BusyButton variant="outline" busy={pending} onClick={refresh}><RefreshCw /> Rescan</BusyButton>
    </>} />
    {!setup.mock && <InstallRuntimes disabled={pending || active} onInstalled={onInstalled} />}
    <section className="panel padded" aria-label="Use a runtime you already have">
      <div className="setting-list">
        <Row title="Use a runtime you already have" description="Choose its folder. A folder with a vi-runtime.json descriptor or a supported layout is used in place; nothing in it runs until you press Play.">
          <Button size="sm" variant="outline" disabled={pending || active} onClick={() => void chooseFolder()}><FolderOpen size={14} /> Choose folder…</Button>
        </Row>
      </div>
      <details className="advanced import-advanced">
        <summary>Type a path or use a descriptor from another place <ChevronDown size={16} /></summary>
        <div className="setting-list">
          <Row title="Runtime folder">
            <PathField ariaLabel="Runtime folder" placeholder="/path/to/runtime" value={folder} onChange={setFolder}
              disabled={pending} title="Select runtime folder" />
          </Row>
          <Row title="Descriptor (optional)" description="Defaults to vi-runtime.json inside the folder.">
            <PathField ariaLabel="Descriptor path" kind="manifest" placeholder="vi-runtime.json" value={descriptor} onChange={setDescriptor}
              disabled={pending} title="Select runtime descriptor" />
          </Row>
          <div className="actions">
            <Button size="sm" variant="outline" disabled={pending || !folder.trim()}
              onClick={() => importRuntime(folder.trim(), descriptor.trim() || undefined)}>Import runtime</Button>
          </div>
        </div>
      </details>
    </section>
    {!setup.runtimes.length && <Empty title="No installed builds" />}
    <div className="runtime-list">
      {setup.runtimes.map(runtime => {
        const selected = setup.prefs.selected === runtime.id
        return <article className={`panel runtime-card ${selected ? 'selected' : ''}`} key={runtime.id}>
          <div className="section-title"><h2><Box size={18} /> {runtime.name}</h2>
            <Button size="sm" variant={selected ? 'ghost' : 'outline'} disabled={pending || active || selected}
              onClick={() => select(runtime.id)}>{selected ? <><Check /> Selected</> : 'Select build'}</Button>
          </div>
          <p>{runtime.provenance}</p>
          <ul className="catalogue" aria-label={`${runtime.name} compatibility`}>
            {catalogue(runtime).map(tag => <li key={tag.id} className={tag.tone} title={tag.detail}>{tag.label}</li>)}
          </ul>
          <dl className="facts">
            <div><dt>Version</dt><dd>{runtime.version}</dd></div>
            <div><dt>Source</dt><dd>{runtime.trust}</dd></div>
            <div><dt>Revision</dt><dd>{runtime.revision}</dd></div>
            <div><dt>Cache compatibility</dt><dd>{runtime.cacheCompatibility} · {runtime.cache}</dd></div>
            <div><dt>Save profile</dt><dd>{runtime.profile}{runtime.experimental ? ' · Experimental build' : runtime.family === 'Cnf' ? ' · Stable fallback' : ''}</dd></div>
            {runtime.hash && <div className="fact-full"><dt>Executable SHA-256</dt><dd className="mono">{runtime.hash}</dd></div>}
            {runtime.expectedHash && runtime.expectedHash !== runtime.hash && <div className="fact-full"><dt>Expected SHA-256</dt><dd className="mono">{runtime.expectedHash}</dd></div>}
          </dl>
          {runtime.launchIssue && <Notice error>{runtime.launchIssue}</Notice>}
          {fallbackNotice(setup, runtime.id) && <Notice>{fallbackNotice(setup, runtime.id)}</Notice>}
          {runtime.launchIssue && runtime.upstream && <p className="panel-note flow">
            Get or verify this runtime from its upstream project:{' '}
            <a href={runtime.upstream} target="_blank" rel="noreferrer">{runtime.upstream}</a>.
          </p>}
          {((runtime.hashMismatch && !runtime.accepted) || runtime.wrapperChanged) && <div className="actions">
            <Button size="sm" variant="outline" disabled={pending || active || !runtime.hash} onClick={() => accept(runtime)}>Accept this build</Button>
          </div>}
          {runtime.accepted && <div className="actions">
            <p className="panel-note"><ShieldCheck size={15} /> You accepted this executable digest for this installation.</p>
            <Button size="sm" variant="ghost" disabled={pending || active} onClick={() => revoke(runtime.id)}>Withdraw acceptance</Button>
          </div>}
          {!runtime.launchIssue && runtime.family !== 'Mock' && <p className="panel-note"><ShieldCheck size={15} /> Wrapper and executable match reviewed hashes</p>}
          {setup.installations.filter(item => item.runtimeId === runtime.id).length > 1 &&
            <Row title="Installation" description="Several installations of this runtime were found. The active one is used for launching.">
              <Select aria-label="Runtime installation" value={setup.installations.find(item => item.runtimeId === runtime.id && item.active)?.root} disabled={pending || active}
                onChange={event => installation(runtime.id, event.target.value)}>
                {setup.installations.filter(item => item.runtimeId === runtime.id).map(item =>
                  <option key={item.root} value={item.root}>{item.version} · {item.root}</option>)}
              </Select>
            </Row>}
        </article>
      })}
    </div>
    {relocation && setup.detached.length === 0 && <Notice error={relocation.error}>{relocation.text}</Notice>}
    {setup.detached.length > 0 && <DetachedPanel setup={setup} pending={pending || active} refresh={refresh}
      message={relocation} setMessage={setRelocation} />}
  </>
}

/**
 * Installation records whose folder was not found. Their settings, backups
 * and acceptance are kept. If the folder was moved, the user can attach the
 * record to the installation now found elsewhere; the launcher verifies it.
 */
function DetachedPanel({ setup, pending, refresh, message, setMessage }: {
  setup: Setup; pending: boolean; refresh: () => void
  message: { text: string; error: boolean } | null
  setMessage: (message: { text: string; error: boolean } | null) => void
}) {
  const [targets, setTargets] = useState<Record<string, string>>({})
  const [forgetting, setForgetting] = useState<string | null>(null)
  const forget = async (id: string) => {
    setForgetting(null)
    try {
      await api.forgetMissingInstallation(id)
      setMessage({ error: false, text: 'Installation forgotten. Its backups were kept; no files were changed.' })
      refresh()
    } catch (error) {
      setMessage({ error: true, text: String(error) })
    }
  }
  const relocate = async (detached: string) => {
    const current = targets[detached]
    if (!current) return
    try {
      const kept = await api.relocateInstallation(detached, current)
      setMessage({ error: false, text: kept
        ? 'Installation moved. Its settings, backups and executable acceptance were kept.'
        : 'Installation moved. Its settings and backups were kept; the executable differs, so accept it again before launching.' })
      refresh()
    } catch (error) {
      setMessage({ error: true, text: String(error) })
    }
  }
  return <details className="panel advanced" open>
    <summary>Missing installations <span>{setup.detached.length}</span></summary>
    <p className="panel-note flow">These installations were not found in their folders. Their settings and backups are kept. If you moved one, choose where it is now. Forget removes only the launcher's record of an installation you no longer use.</p>
    {message && <Notice error={message.error}>{message.text}</Notice>}
    <div className="setting-list">
      {setup.detached.map(item => {
        const candidates = setup.installations.filter(installation =>
          installation.runtimeId === item.runtimeId)
        return <Row key={item.installationId} title={item.runtimeId}
          description={`${item.root}${item.backups ? ` · ${item.backups} backup${item.backups === 1 ? '' : 's'}` : ''}${item.accepted ? ' · executable accepted' : ''}`}>
          {forgetting === item.installationId
            ? <div className="actions">
              <span className="row-value">Its settings and executable acceptance are removed. Backups and files are kept.</span>
              <Button size="sm" variant="outline" disabled={pending} onClick={() => void forget(item.installationId)}>Confirm forget</Button>
              <Button size="sm" variant="ghost" disabled={pending} onClick={() => setForgetting(null)}>Cancel</Button>
            </div>
            : <div className="actions">
              {candidates.length > 0
                ? <>
                  <Select aria-label={`New location of ${item.root}`} value={targets[item.installationId] ?? ''} disabled={pending}
                    onChange={event => setTargets({ ...targets, [item.installationId]: event.target.value })}>
                    <option value="">Moved to…</option>
                    {candidates.map(candidate => <option key={candidate.installationId} value={candidate.installationId}>{candidate.root}</option>)}
                  </Select>
                  <Button size="sm" variant="outline" disabled={pending || !targets[item.installationId]}
                    onClick={() => void relocate(item.installationId)}>Relocate</Button>
                </>
                : <span className="row-value">Not found</span>}
              <Button size="sm" variant="ghost" disabled={pending} onClick={() => setForgetting(item.installationId)}>Forget</Button>
            </div>}
        </Row>
      })}
    </div>
  </details>
}

type SaveAction =
  | { kind: 'restore' | 'delete'; backup: Backup }
  | { kind: 'migrate'; target: string }

export function SavesPage({ setup, pending, running, run, onSetup }: {
  setup: Setup; pending: boolean; running: boolean; run: Run; onSetup: () => Promise<void>
}) {
  const [profiles, setProfiles] = useState<Profile[]>([])
  const [backups, setBackups] = useState<Backup[]>([])
  const [ready, setReady] = useState(false)
  const [problem, setProblem] = useState('')
  const [action, setAction] = useState<SaveAction | null>(null)
  const [files, setFiles] = useState<Record<string, BackupFile[]>>({})
  const [source, setSource] = useState('')
  const [plan, setPlan] = useState<MigrationPlan | null>(null)
  const dialog = useRef<HTMLDialogElement>(null)
  const refresh = async () => {
    const [profiles, backups] = await api.saves()
    setProfiles(profiles)
    setBackups(backups)
    setReady(true)
  }
  useEffect(() => { void refresh().catch(error => setProblem(String(error))) }, [])
  useEffect(() => {
    if (action && !dialog.current?.open) dialog.current?.showModal()
  }, [action])
  const close = () => { dialog.current?.close(); setAction(null); setPlan(null) }
  const migrationTarget = action?.kind === 'migrate' ? action.target : null
  // Saves are only copied between vanilla profiles; modded saves stay apart.
  const sources = profiles.filter(profile => profile.available && !profile.modded && profile.id !== migrationTarget)
  // Plans are read-only previews, so a changed source simply recomputes them.
  useEffect(() => {
    setPlan(null)
    if (!migrationTarget || !source) return
    let canceled = false
    api.planMigration(source, migrationTarget).then(next => { if (!canceled) setPlan(next) }, error => { if (!canceled) setProblem(String(error)) })
    return () => { canceled = true }
  }, [migrationTarget, source])
  const startMigration = (target: string) => {
    const latest = profiles.filter(profile => profile.available && !profile.modded && profile.id !== target)
      .sort((a, b) => (b.newestSave ?? 0) - (a.newestSave ?? 0))[0]
    setSource(latest?.id ?? '')
    setAction({ kind: 'migrate', target })
  }
  const automatic = backups.filter(backup => backup.reason === 'Before session').length
  // Installations of one runtime share a save profile name; the folder tells
  // their backups apart.
  const owner = (backup: Backup) => {
    const present = setup.installations.find(item => item.installationId === backup.installationId)
    if (present) return present.active ? `${present.root} · active` : present.root
    const missing = setup.detached.find(item => item.installationId === backup.installationId)
    return missing ? `${missing.root} · missing` : null
  }

  return <>
    <Header title="Saves" description="Profile snapshots, recovery and disk usage" actions={
      <Button variant="outline" onClick={() => void run(refresh)} disabled={pending}><RefreshCw /> Refresh</Button>
    } />
    {problem && <Notice error>{problem}</Notice>}
    <section className="panel padded">
      <div className="section-title"><h2>Save profiles</h2></div>
      {profiles.map(profile => <div className="flat-row" key={profile.id}>
        <div><strong>{profile.id}{profile.isolated && <span className="subtag">Isolated</span>}{profile.modded && <span className="subtag">Mods</span>}</strong>
          <p>{profile.runtime.join(' · ')}</p>
          <p>{profile.inventory ? `${profile.inventory.files} ${profile.inventory.files === 1 ? 'file' : 'files'} · ${formatBytes(profile.inventory.bytes)}` : profile.available ? 'Inventory unavailable' : 'Profile has not been initialized'}</p>
        </div>
        <div className="actions">
          {profile.isolated && profile.available && profiles.length > 1 && <Button size="sm" variant="outline" disabled={pending || running} onClick={() => startMigration(profile.id)}><GitMerge /> Add latest saves</Button>}
          <Button size="sm" variant="outline" disabled={pending || running || !profile.available} onClick={() => void run(async () => {
            await api.backup(profile.id)
            await refresh()
          }, 'Backup created')}><Archive /> Create backup</Button>
        </div>
      </div>)}
      {!profiles.length && <Empty title={ready ? 'No save profiles found' : 'Reading save profiles…'} />}
    </section>
    <section className="panel padded">
      <div className="section-title"><h2>Backups</h2></div>
      <Row title="Automatic snapshots" description={`Kept per save profile before each session. Manual backups and pre-restore copies are never removed automatically. ${automatic} automatic ${automatic === 1 ? 'snapshot' : 'snapshots'} stored.`}>
        <Select aria-label="Automatic snapshots to keep" value={setup.snapshotLimit} disabled={pending}
          onChange={event => {
            const limit = Number(event.target.value)
            void run(async () => {
              await api.snapshotLimit(limit)
              await onSetup()
              await refresh()
            }, running
              ? `Keeping the last ${limit}. Older snapshots are removed when the next session starts.`
              : `Keeping the last ${limit} automatic snapshots`)
          }}>
          {setup.snapshotLimits.map(limit => <option key={limit} value={limit}>Keep last {limit}</option>)}
        </Select>
      </Row>
      {backups.map(backup => <details className="backup" key={backup.id}>
        <summary><span><strong>{backup.profile}</strong><small>{backup.reason} · {formatDate(backup.created)}</small>
          {owner(backup) && <small>Installation: {owner(backup)}</small>}</span><span>{formatBytes(backup.inventory.bytes)}</span></summary>
        <div className="flat-row">
          <div><p>{backup.inventory.files} {backup.inventory.files === 1 ? 'file' : 'files'} · {backup.id}</p></div>
          <div className="actions">
            <Button size="sm" variant="ghost" disabled={pending} onClick={() => void run(async () => {
              const contents = await api.inspect(backup.id)
              setFiles(current => ({ ...current, [backup.id]: contents }))
            })}>Inspect files</Button>
            <Button size="sm" variant="ghost" disabled={pending || running} onClick={() => setAction({ kind: 'delete', backup })}><Trash2 /> Delete</Button>
            <Button size="sm" variant="outline" disabled={pending || running || !profiles.some(profile => profile.id === backup.profile && profile.available)} onClick={() => setAction({ kind: 'restore', backup })}><RotateCcw /> Restore</Button>
          </div>
        </div>
        {files[backup.id] && <ul className="backup-files" aria-label="Backup contents">
          {files[backup.id].map(file => <li key={file.name}><span>{file.name}</span><span>{formatBytes(file.bytes)}</span></li>)}
          {!files[backup.id].length && <li>No files in snapshot</li>}
          {backup.inventory.files > files[backup.id].length && <li>Showing the first {files[backup.id].length} available files</li>}
        </ul>}
      </details>)}
      {!backups.length && <Empty title={ready ? 'No backups yet' : 'Reading backups…'} />}
    </section>
    <DiskUsagePanel pending={pending} running={running} run={run} />
    <dialog ref={dialog} onClose={() => setAction(null)} className="confirm-dialog">
      {action?.kind === 'restore' && <>
        <h2>Restore {action.backup.profile}?</h2>
        <p>Restore the snapshot from {formatDate(action.backup.created)}. VI Launcher will back up the current profile before replacing its contents.</p>
        <div className="actions">
          <Button variant="outline" onClick={close} autoFocus>Cancel</Button>
          <Button variant="danger" disabled={pending || running} onClick={() => void run(async () => {
            await api.restore(action.backup.profile, action.backup.id)
            close()
            await refresh()
          }, 'Profile restored')}>Confirm restore</Button>
        </div>
      </>}
      {action?.kind === 'migrate' && <>
        <h2>Add latest saves to {action.target}?</h2>
        <p>Copies newer saves into this isolated profile. Existing saves, settings and caches are never replaced or deleted, and VI Launcher backs up {action.target} first.</p>
        <Row title="Copy from" description="Defaults to the profile with the most recent save.">
          <Select aria-label="Source profile" value={source} onChange={event => setSource(event.target.value)}>
            {sources.map(profile => <option key={profile.id} value={profile.id}>{profile.id}{profile.newestSave ? ` · saved ${formatDate(profile.newestSave)}` : ''}</option>)}
          </Select>
        </Row>
        {!plan && source && <Empty title="Comparing saves…" />}
        {plan && <ul className="backup-files" aria-label="Planned changes">
          {plan.items.map(item => <li key={item.container}>
            <span>{item.container.split('/').pop()} · {item.action === 'Add' ? `add v${item.fromVersion}` : item.action === 'Identical' ? 'already present' : 'kept'}</span>
            <span title={item.reason}>{item.reason}</span>
          </li>)}
          {!plan.items.length && <li>No save containers found in the source</li>}
        </ul>}
        <div className="actions">
          <Button variant="outline" onClick={close} autoFocus>Cancel</Button>
          <Button disabled={pending || running || !plan?.additions} onClick={() => void run(async () => {
            const outcome = await api.migrateSaves(source, action.target)
            close()
            await refresh()
            setProblem('')
            if (!outcome.copied) setProblem('Nothing needed to be added.')
          }, 'Saves added')}>{plan?.additions ? `Add ${plan.additions} ${plan.additions === 1 ? 'save' : 'saves'}` : 'Nothing to add'}</Button>
        </div>
      </>}
      {action?.kind === 'delete' && <>
        <h2>Delete this backup?</h2>
        <p>{action.backup.profile} · {action.backup.reason} · {formatDate(action.backup.created)} · {formatBytes(action.backup.inventory.bytes)}. The snapshot is removed permanently. Your live saves are not changed.</p>
        <div className="actions">
          <Button variant="outline" onClick={close} autoFocus>Cancel</Button>
          <Button variant="danger" disabled={pending || running} onClick={() => void run(async () => {
            await api.deleteBackup(action.backup.id)
            close()
            await refresh()
          }, 'Backup deleted')}>Delete backup</Button>
        </div>
      </>}
    </dialog>
  </>
}

function DiskUsagePanel({ pending, running, run }: { pending: boolean; running: boolean; run: Run }) {
  const [usage, setUsage] = useState<DiskUsage | null>(null)
  const [scanning, setScanning] = useState(false)
  const [problem, setProblem] = useState('')
  // Scanning reads hundreds of thousands of entries, so it runs outside the shared busy state.
  const scan = async () => {
    setScanning(true)
    setProblem('')
    try { setUsage(await api.diskUsage()) } catch (error) { setProblem(String(error)) } finally { setScanning(false) }
  }
  const largest = Math.max(1, ...(usage?.games.map(folder => folder.bytes) ?? []))
  const launcherTotal = usage?.launcher.reduce((sum, item) => sum + item.bytes, 0) ?? 0
  const gamesTotal = usage?.games.reduce((sum, item) => sum + item.bytes, 0) ?? 0

  return <section className="panel padded disk-usage">
    <div className="section-title"><h2><HardDrive size={18} /> Disk usage</h2>
      <BusyButton size="sm" variant="outline" busy={scanning} onClick={() => void scan()}>{scanning ? 'Scanning…' : usage ? <><RefreshCw /> Scan again</> : 'Scan disk usage'}</BusyButton>
    </div>
    {problem && <Notice error>{problem}</Notice>}
    {!usage && !scanning && <Empty title="Not scanned yet">Measures launcher data and every folder in your games directory. Nothing is changed.</Empty>}
    {!usage && scanning && <Empty title="Measuring folders…">Large runtime folders can take a few seconds.</Empty>}
    {usage && <>
      <p className="panel-note">Scanned {formatDate(usage.scanned)}</p>
      <h3 className="usage-heading">Launcher data <span>{formatBytes(launcherTotal)}</span></h3>
      <p className="usage-path mono">{usage.dataPath}</p>
      {usage.launcher.map(item => <div className="flat-row compact" key={item.id}>
        <div><strong>{item.label}</strong></div><span className="row-value">{formatBytes(item.bytes)}</span>
      </div>)}
      <h3 className="usage-heading">Games directory <span>{formatBytes(gamesTotal)}</span></h3>
      <p className="usage-path">View only. Folders without a reference may still hold your own notes or investigation data. Review them before deleting anything yourself.</p>
      {usage.games.map(folder => <div className="flat-row compact usage-folder" key={folder.name}>
        <div>
          <strong>{folder.name}</strong>
          <p className="usage-tags">{folder.uses.length
            ? folder.uses.map(use => <span key={use} className="subtag">{use}</span>)
            : <span className="usage-unused">No launcher or wrapper reference</span>}</p>
          <p className="mono">{folder.path}</p>
          <span className="usage-bar" aria-hidden><span style={{ width: `${Math.max(0.5, folder.bytes / largest * 100)}%` }} /></span>
        </div>
        <span className="row-value">{formatBytes(folder.bytes)}{!folder.complete && <small title="Some entries could not be read">+</small>}</span>
      </div>)}
      {!usage.games.length && <Empty title="No folders found" />}
    </>}
  </section>
}

export function UpdatesPage({ mock, pending, run, launcherUpdate, onLauncherUpdate }: {
  mock: boolean; pending: boolean; run: Run
  /** Launcher self-update notification state, owned by the application shell. */
  launcherUpdate?: LauncherUpdate | null; onLauncherUpdate: (update: LauncherUpdate) => void
}) {
  return <>
    <Header title="Updates" />
    <LauncherUpdates update={launcherUpdate ?? null} onUpdate={onLauncherUpdate} run={run} pending={pending} mock={mock} />
  </>
}
