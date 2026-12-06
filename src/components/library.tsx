import { Archive, Box, Check, CircleAlert, Download, GitCommitHorizontal, RefreshCw, RotateCcw, ShieldCheck } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, type Backup, type BackupFile, type Candidate, type Profile, type Setup, type Runtime, type Staged, type Upstream } from '@/lib/api'
import { Button } from './ui/button'
import { BusyButton, Empty, formatBytes, formatDate, Header, Notice, type Run } from './shared'

export function RuntimesPage({ setup, pending, active, select, rollback, refresh }: {
  setup: Setup; pending: boolean; active: boolean
  select: (id: string) => void; rollback: () => void; refresh: () => void
}) {
  return <>
    <Header title="Runtimes" description={`Adapter interface v${setup.version}`} actions={<>
      <Button variant="outline" disabled={pending || active || !setup.prefs.previous} onClick={rollback}><RotateCcw /> Roll back selection</Button>
      <BusyButton variant="outline" busy={pending} onClick={refresh}><RefreshCw /> Rescan</BusyButton>
    </>} />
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
          <dl className="facts">
            <div><dt>Revision</dt><dd>{runtime.revision}</dd></div>
            <div><dt>Cache compatibility</dt><dd>{runtime.cacheCompatibility} · {runtime.cache}</dd></div>
            <div><dt>Save profile</dt><dd>{runtime.profile}{runtime.experimental && ' · Experimental build'}</dd></div>
            {runtime.hash && <div className="fact-full"><dt>Executable SHA-256</dt><dd className="mono">{runtime.hash}</dd></div>}
            {runtime.expectedHash && runtime.expectedHash !== runtime.hash && <div className="fact-full"><dt>Expected SHA-256</dt><dd className="mono">{runtime.expectedHash}</dd></div>}
          </dl>
          {runtime.launchIssue && <Notice error>{runtime.launchIssue}</Notice>}
          {!runtime.launchIssue && runtime.family !== 'Mock' && <p className="panel-note"><ShieldCheck size={15} /> Wrapper and executable match reviewed hashes</p>}
        </article>
      })}
    </div>
  </>
}

export function SavesPage({ pending, running, run }: {
  pending: boolean; running: boolean; run: Run
}) {
  const [profiles, setProfiles] = useState<Profile[]>([])
  const [backups, setBackups] = useState<Backup[]>([])
  const [ready, setReady] = useState(false)
  const [problem, setProblem] = useState('')
  const [item, setItem] = useState<Backup | null>(null)
  const [files, setFiles] = useState<Record<string, BackupFile[]>>({})
  const dialog = useRef<HTMLDialogElement>(null)
  const refresh = async () => {
    const [profiles, backups] = await api.saves()
    setProfiles(profiles)
    setBackups(backups)
    setReady(true)
  }
  useEffect(() => { void refresh().catch(error => setProblem(String(error))) }, [])
  useEffect(() => {
    if (item && !dialog.current?.open) dialog.current?.showModal()
  }, [item])
  const close = () => { dialog.current?.close(); setItem(null) }

  return <>
    <Header title="Saves" description="Profile snapshots and recovery" actions={
      <Button variant="outline" onClick={() => void run(refresh)} disabled={pending}><RefreshCw /> Refresh</Button>
    } />
    {problem && <Notice error>{problem}</Notice>}
    <section className="panel padded">
      <div className="section-title"><h2>Save profiles</h2></div>
      {profiles.map(profile => <div className="flat-row" key={profile.id}>
        <div><strong>{profile.id}{profile.isolated && <span className="subtag">Isolated</span>}</strong>
          <p>{profile.runtime.join(' · ')}</p>
          <p>{profile.inventory ? `${profile.inventory.files} ${profile.inventory.files === 1 ? 'file' : 'files'} · ${formatBytes(profile.inventory.bytes)}` : profile.available ? 'Inventory unavailable' : 'Profile has not been initialized'}</p>
        </div>
        <Button size="sm" variant="outline" disabled={pending || running || !profile.available} onClick={() => void run(async () => {
          await api.backup(profile.id)
          await refresh()
        }, 'Backup created')}><Archive /> Create backup</Button>
      </div>)}
      {!profiles.length && <Empty title={ready ? 'No save profiles found' : 'Reading save profiles…'} />}
    </section>
    <section className="panel padded">
      <div className="section-title"><h2>Backups</h2></div>
      {backups.map(backup => <details className="backup" key={backup.id}>
        <summary><span><strong>{backup.profile}</strong><small>{backup.reason} · {formatDate(backup.created)}</small></span><span>{formatBytes(backup.inventory.bytes)}</span></summary>
        <div className="flat-row">
          <div><p>{backup.inventory.files} {backup.inventory.files === 1 ? 'file' : 'files'} · {backup.id}</p></div>
          <div className="actions">
            <Button size="sm" variant="ghost" disabled={pending} onClick={() => void run(async () => {
              const contents = await api.inspect(backup.id)
              setFiles(current => ({ ...current, [backup.id]: contents }))
            })}>Inspect files</Button>
            <Button size="sm" variant="outline" disabled={pending || running || !profiles.some(profile => profile.id === backup.profile && profile.available)} onClick={() => setItem(backup)}><RotateCcw /> Restore</Button>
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
    <dialog ref={dialog} onClose={() => setItem(null)} className="confirm-dialog">
      {item && <>
        <h2>Restore {item.profile}?</h2>
        <p>Restore the snapshot from {formatDate(item.created)}. VI Launcher will back up the current profile before replacing its contents.</p>
        <div className="actions">
          <Button variant="outline" onClick={close} autoFocus>Cancel</Button>
          <Button variant="danger" disabled={pending || running} onClick={() => void run(async () => {
            await api.restore(item.profile, item.id)
            close()
            await refresh()
          }, 'Profile restored')}>Confirm restore</Button>
        </div>
      </>}
    </dialog>
  </>
}

export function UpdatesPage({ runtime, mock, pending, run }: {
  runtime?: Runtime; mock: boolean; pending: boolean; run: Run
}) {
  const [upstream, setUpstream] = useState<Upstream | null>(null)
  const [staged, setStaged] = useState<Staged[]>([])
  const [candidates, setCandidates] = useState<Record<string, Candidate>>({})
  const [problem, setProblem] = useState('')
  const id = runtime?.id
  useEffect(() => {
    if (!id || mock) return
    let current = true
    void api.staged(id).then(items => { if (current) setStaged(items) })
      .catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [id, mock])

  return <>
    <Header title="Updates" description={runtime?.name} actions={<BusyButton busy={pending} disabled={!runtime || mock} onClick={() => void run(async () => {
      if (runtime) setUpstream(await api.check(runtime.id))
    })}><RefreshCw /> Check upstream</BusyButton>} />
    {mock && <Notice>Upstream checks are disabled in synthetic mode.</Notice>}
    {problem && <Notice error>{problem}</Notice>}
    <section className="panel padded">
      <div className="section-title"><h2>Update workflow</h2></div>
      <div className="update-workflow">
        <div><strong>Download</strong><span>Stage an upstream source archive and record its SHA-256.</span></div>
        <div><strong>Build</strong><span>Prepare a private workspace for a manually reviewed build recipe.</span></div>
        <div><strong>Validate</strong><span>Inspect the candidate format and hash. Runtime and cache approval remain manual.</span></div>
        <div><strong>Activate</strong><span>Select a reviewed installed adapter in Runtimes. Rollback restores the previous selection.</span></div>
      </div>
    </section>
    {staged.length > 0 && <section className="panel padded">
      <div className="section-title"><h2>Staged source</h2></div>
      {staged.map(item => <article key={item.revision} className="staged">
        <div className="flat-row">
          <div><strong>{item.revision.slice(0, 12)}</strong><p className="mono">{item.location}</p>
            <p className="mono">Archive SHA-256 {item.sha256}</p>
          </div>
          {item.workspace ? <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => {
            if (!id) return
            const candidate = await api.candidate(id, item.revision)
            setCandidates(items => ({ ...items, [item.revision]: candidate }))
          })}>Inspect build output</Button> : <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => {
            if (!id) return
            const prepared = await api.prepare(id, item.revision)
            setStaged(items => items.map(old => old.revision === item.revision ? prepared : old))
          })}>Prepare workspace</Button>}
        </div>
        {item.workspace && <p>Workspace <span className="mono">{item.workspace}</span>. See BUILD.txt for the manual build and output path.</p>}
        {candidates[item.revision] && <Notice>
          x64 PE32+ executable · {formatBytes(candidates[item.revision].bytes)} · SHA-256 <span className="mono">{candidates[item.revision].sha256}</span>. Runtime approval is pending.
        </Notice>}
      </article>)}
    </section>}
    <section className="panel padded">
      <div className="section-title"><h2>Upstream commits</h2>{upstream && <span>{upstream.repo}</span>}</div>
      {!upstream && <Empty title="No upstream check yet" />}
      {upstream?.changes.map(change => {
        const [title, ...body] = change.message.split('\n')
        return <div key={change.sha} className="flat-row">
          <div><strong><GitCommitHorizontal size={15} /> {title}</strong>
            <p>{change.sha.slice(0, 9)} · {change.date.slice(0, 10)}</p>
            {body.join('\n').trim() && <details><summary>Commit notes</summary><p className="release-notes">{body.join('\n').trim()}</p></details>}
          </div>
          <Button size="sm" variant="outline" disabled={pending} onClick={() => void run(async () => {
            if (!id) return
            const downloaded = await api.download(id, change.sha)
            setStaged(items => [downloaded, ...items.filter(item => item.revision !== downloaded.revision)])
          })}><Download /> Download source</Button>
        </div>
      })}
      {upstream && !upstream.changes.length && <Empty title="No upstream commits returned" />}
    </section>
    {upstream && <section className="panel padded">
      <div className="section-title"><h2>Releases</h2></div>
      {upstream.releaseError && <Notice error>{upstream.releaseError}</Notice>}
      {upstream.releases.map(release => <details className="backup" key={release.tag}>
        <summary><strong>{release.title || release.tag}</strong><span>{release.tag} · {release.date.slice(0, 10)}</span></summary>
        <p className="release-notes">{release.notes || 'No release notes supplied.'}</p>
      </details>)}
      {!upstream.releases.length && !upstream.releaseError && <Empty title="No releases published" />}
    </section>}
    {!mock && <p className="panel-note"><CircleAlert size={15} /> The game sandbox remains offline during launcher update checks.</p>}
  </>
}
