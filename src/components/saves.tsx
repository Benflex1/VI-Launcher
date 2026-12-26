import { Archive, FileInput, Files, FolderOpen, GitMerge, Pencil, RefreshCw, RotateCcw, Trash2 } from 'lucide-react'
import { Fragment, useEffect, useRef, useState } from 'react'
import { api, type Backup, type BackupFile, type DiskUsage, type LatestSaves, type MigrationItem, type MigrationPlan, type Profile, type Setup } from '@/lib/api'
import { pickPath } from '@/lib/picker'
import { Button } from './ui/button'
import { Menu, Select } from './ui/menu'
import { ListDetail } from './list-detail'
import { Banner, BusyButton, Cover, Empty, formatBytes, formatDate, Notice, Page, Row, Section, Toggle, type Run } from './shared'

type SaveAction =
  | { kind: 'restore' | 'delete' | 'name'; backup: Backup }
  | { kind: 'create'; profile: string }
  | { kind: 'migrate' | 'import'; target: string }

const count = (number: number, one: string, more = `${one}s`) => `${number} ${number === 1 ? one : more}`
/** The entry of the list that is no save profile. */
const DISK = '+disk'

/** A backup in the middle of a sentence. */
const called = (backup: Backup) => backup.name ? `“${backup.name}”` : `the backup of ${formatDate(backup.created)}`

/** What happens to one save, in the words of the plan's list. */
function outcome({ action, fromVersion, writeVersion }: MigrationItem) {
  if (action === 'Identical') return 'already present'
  if (action !== 'Add') return 'kept'
  if (fromVersion === 0) return `add as v${writeVersion}`
  return `add v${fromVersion}${writeVersion !== null && writeVersion !== fromVersion ? ` as v${writeVersion}` : ''}`
}

export function SavesPage({ setup, pending, running, run, onSetup, compare = null, onCompared }: {
  setup: Setup; pending: boolean; running: boolean; run: Run; onSetup: () => Promise<void>
  /** Opens *Add latest saves* with these two profiles, once. */
  compare?: LatestSaves | null
  onCompared?: () => void
}) {
  const [profiles, setProfiles] = useState<Profile[]>([])
  const [backups, setBackups] = useState<Backup[]>([])
  const [ready, setReady] = useState(false)
  const [problem, setProblem] = useState('')
  const [chosen, setChosen] = useState<string | null>(null)
  const [action, setAction] = useState<SaveAction | null>(null)
  const [files, setFiles] = useState<Record<string, BackupFile[]>>({})
  const [source, setSource] = useState('')
  // The folder or save file an import reads from.
  const [picked, setPicked] = useState('')
  // What the backup that is being made or renamed is called.
  const [name, setName] = useState('')
  const [plan, setPlan] = useState<MigrationPlan | null>(null)
  // "Use these saves anyway": also add saves the target holds in a newer state.
  const [anyway, setAnyway] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const refresh = async () => {
    const [profiles, backups] = await api.saves()
    setProfiles(profiles)
    setBackups(backups)
    setReady(true)
  }
  // A session changes the saves and may leave a backup.
  useEffect(() => { void refresh().catch(error => setProblem(String(error))) }, [running])
  useEffect(() => {
    if (action && !dialog.current?.open) dialog.current?.showModal()
  }, [action])
  const close = () => { dialog.current?.close(); setAction(null); setPlan(null); setAnyway(false); setPicked('') }
  const naming = action?.kind === 'create' || action?.kind === 'name' ? action : null
  const adding = action?.kind === 'migrate' || action?.kind === 'import' ? action : null
  // Any profile can be the source, modded saves included.
  const sources = profiles.filter(profile => profile.available && profile.id !== adding?.target)
  const moddedSource = adding?.kind === 'migrate' && profiles.some(profile => profile.id === source && profile.modded)
  // Plans are read-only previews, so a changed source simply recomputes them.
  useEffect(() => {
    setPlan(null)
    if (!adding) return
    setProblem('')
    const from = adding.kind === 'import' ? picked : source
    if (!from) return
    let canceled = false
    const preview = adding.kind === 'import' ? api.planImport(from, adding.target, anyway) : api.planMigration(from, adding.target, anyway)
    preview.then(next => { if (!canceled) setPlan(next) }, error => { if (!canceled) setProblem(String(error)) })
    return () => { canceled = true }
  }, [adding?.kind, adding?.target, source, picked, anyway])
  useEffect(() => {
    if (!compare || !ready) return
    setSource(compare.source)
    setProblem('')
    setChosen(compare.target)
    setAction({ kind: 'migrate', target: compare.target })
    onCompared?.()
  }, [compare, ready, onCompared])
  const startMigration = (target: string) => {
    // Suggest the newest saves made without mods; modded profiles can be chosen.
    const latest = profiles.filter(profile => profile.available && !profile.modded && profile.id !== target)
      .sort((a, b) => (b.newestSave ?? 0) - (a.newestSave ?? 0))[0]
    setSource(latest?.id ?? '')
    setProblem('')
    setAction({ kind: 'migrate', target })
  }
  const startImport = (target: string) => {
    setPicked('')
    setProblem('')
    setAction({ kind: 'import', target })
  }
  const choose = async (kind: 'directory' | 'file') => {
    const path = await pickPath({ kind, current: picked || undefined, title: kind === 'directory' ? 'Choose a saves folder' : 'Choose a save file' })
    if (path) { setAnyway(false); setPicked(path) }
  }
  // Installations of one runtime share a save profile name; the folder tells
  // their backups apart.
  const owner = (backup: Backup) => {
    const present = setup.installations.find(item => item.installationId === backup.installationId)
    if (present) return present.active ? `${present.root}, active` : present.root
    const missing = setup.detached.find(item => item.installationId === backup.installationId)
    return missing ? `${missing.root}, missing` : null
  }

  // Backups outlive their profile, so one that is gone keeps its entry.
  const gone = [...new Set(backups.map(backup => backup.profile))].filter(id => !profiles.some(profile => profile.id === id))
  const entries = [...profiles.map(({ id }) => id), ...gone, DISK]
  const own = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)?.profile
  const valid = chosen !== null && entries.includes(chosen)
  const shown = valid ? chosen : own && entries.includes(own) ? own : entries[0]
  const profileOf = (id: string) => profiles.find(profile => profile.id === id)
  const nameOf = (id: string) => profileOf(id)?.runtime.join(', ') || id
  /** Saves show the picture of the runtime they belong to. */
  const runtimeOf = (id: string) => setup.runtimes.find(runtime => runtime.profile === id || profileOf(id)?.runtime.some(name => `${name} `.startsWith(`${runtime.name} `)))?.id ?? id
  const profile = profileOf(shown)
  const kept = backups.filter(backup => backup.profile === shown)
  /** Only then does it say something from which folder a backup is. */
  const several = new Set(kept.map(backup => backup.installationId)).size > 1
  const locked = pending || running

  return <Page title="Saves" layout="fixed" actions={
    <BusyButton variant="quiet" busy={pending} onClick={() => void run(refresh)}><RefreshCw /> Refresh</BusyButton>
  }>
    <ListDetail label="All saves" shown={shown} chosen={valid} open={setChosen} detail={shown === DISK ? 'Disk usage' : nameOf(shown)}
      items={entries.map(id => ({ id, content: id === DISK ? <><strong>Disk usage</strong><small>What the launcher and your games take up</small></> : <>
        <Cover runtime={runtimeOf(id)} />
        <strong>{nameOf(id)}</strong>
        <small>{!profileOf(id) ? 'Only backups are left'
          : profileOf(id)?.newestSave ? `Last saved ${formatDate(profileOf(id)?.newestSave ?? 0)}`
            : profileOf(id)?.available ? 'No saves yet' : 'Not started yet'}</small>
      </> }))}>
      {!action && problem && <Notice error>{problem}</Notice>}
      {shown === DISK ? <>
        {!ready && !problem && <p className="text">Reading your saves…</p>}
        <DiskUsagePanel />
      </> : <>
        <Banner low runtime={runtimeOf(shown)}><h2>{nameOf(shown)}</h2></Banner>
        {profile?.modded && <p className="text">Saves made with mods. They are kept apart from the others and may not load without the same mods.</p>}
        {profile && <div className="actions">
          {profile.acceptsSaves && profiles.length > 1 && <Button disabled={locked} onClick={() => startMigration(profile.id)}><GitMerge /> Add latest saves</Button>}
          {profile.acceptsSaves && <Button variant="secondary" disabled={locked} onClick={() => startImport(profile.id)}><FileInput /> Import saves</Button>}
          <Button variant="secondary" disabled={locked || !profile.available} onClick={() => { setName(''); setAction({ kind: 'create', profile: profile.id }) }}><Archive /> Create backup</Button>
        </div>}
        {profile && <dl className="facts">
          <dt>Last saved</dt><dd>{profile.newestSave ? formatDate(profile.newestSave) : 'Never'}</dd>
          <dt>Size</dt><dd>{profile.inventory ? `${formatBytes(profile.inventory.bytes)} in ${count(profile.inventory.files, 'file')}` : profile.available ? 'Could not be read' : 'Nothing yet'}</dd>
          <dt>Profile</dt><dd>{profile.id}{profile.isolated && ', only for this runtime'}</dd>
        </dl>}
        <Section title="Backups">
          {kept.length > 0 && <div className="rows">{kept.map(backup => {
            const when = formatDate(backup.created)
            const open = files[backup.id]
            return <Fragment key={backup.id}>
              <Row title={backup.name ?? when} description={[backup.name && when, backup.reason, `${formatBytes(backup.inventory.bytes)} in ${count(backup.inventory.files, 'file')}`, several && owner(backup)].filter(Boolean).join(', ')}>
                <div className="actions">
                  <Button size="sm" variant="secondary" aria-label={`Restore ${called(backup)}`} disabled={locked || !profile?.available} onClick={() => setAction({ kind: 'restore', backup })}><RotateCcw /> Restore</Button>
                  <Menu label={`More about ${called(backup)}`} size="sm" actions={[
                    { label: open ? 'Hide its files' : 'Show its files', icon: <Files />, disabled: pending, onSelect: () => {
                      if (open) setFiles(({ [backup.id]: _, ...others }) => others)
                      else void run(async () => {
                        const contents = await api.inspect(backup.id)
                        setFiles(current => ({ ...current, [backup.id]: contents }))
                      })
                    } },
                    { label: backup.name ? 'Rename' : 'Give it a name', icon: <Pencil />, disabled: locked, onSelect: () => { setName(backup.name ?? ''); setAction({ kind: 'name', backup }) } },
                    { label: 'Delete', icon: <Trash2 />, danger: true, disabled: locked, onSelect: () => setAction({ kind: 'delete', backup }) },
                  ]} />
                </div>
              </Row>
              {open && <FileList files={open} total={backup.inventory.files} />}
            </Fragment>
          })}</div>}
          {!kept.length && <p className="text">No backups yet. Pierhead makes one before each session.</p>}
          <div className="rows"><Row title="Back up after each session too" description="Pierhead always makes a backup before a session. This one keeps what you just played, even if something changes the saves before you play again.">
            <Toggle aria-label="Back up after each session too" checked={setup.backupAfter} disabled={pending} onChange={event => {
              const enabled = event.target.checked
              void run(async () => {
                await api.setBackupAfter(enabled)
                await onSetup()
              }, enabled ? 'Your saves are backed up after each session' : 'Your saves are backed up only before each session')
            }}>{setup.backupAfter ? 'On' : 'Off'}</Toggle>
          </Row>
          <Row title="Automatic backups" description="How many are kept for each profile. Backups that have a name, that you made yourself or that were made before a restore are never removed for you.">
            <Select label="Automatic backups to keep" value={setup.snapshotLimit} disabled={pending}
              onChange={limit => void run(async () => {
                await api.snapshotLimit(limit)
                await onSetup()
                await refresh()
              }, running
                ? `Keeping the last ${limit}. Older ones are removed when the next session starts.`
                : `Keeping the last ${limit} automatic backups`)}
              options={setup.snapshotLimits.map(limit => ({ value: limit, label: `Keep last ${limit}` }))} />
          </Row></div>
        </Section>
      </>}
    </ListDetail>
    <dialog ref={dialog} onClose={() => setAction(null)} className="dialog" aria-label="Change saves">
      {naming && <>
        <h2>{naming.kind === 'create' ? `Back up ${nameOf(naming.profile)}` : naming.backup.name ? 'Rename this backup' : 'Name this backup'}</h2>
        <p>{naming.kind === 'create' ? 'A name helps you find it again. You can leave it empty.' : 'A backup with a name is never removed for you. Leave it empty to take the name away.'}</p>
        <form onSubmit={event => {
          event.preventDefault()
          void run(async () => {
            if (naming.kind === 'create') await api.backup(naming.profile, name.trim())
            else await api.nameBackup(naming.backup.id, name.trim())
            close()
            await refresh()
          }, naming.kind === 'create' ? 'Backup created' : name.trim() ? 'Backup named' : 'Name removed')
        }}>
          <input className="text-input" aria-label="Name of the backup" placeholder="Before the last mission" maxLength={80} autoFocus value={name} onChange={event => setName(event.target.value)} />
          <div className="actions">
            <Button type="button" variant="quiet" onClick={close}>Cancel</Button>
            <Button type="submit" disabled={locked}>{naming.kind === 'create' ? 'Create backup' : 'Save name'}</Button>
          </div>
        </form>
      </>}
      {action?.kind === 'restore' && <>
        <h2>Restore {nameOf(action.backup.profile)}?</h2>
        <p>This brings back {action.backup.name && `${called(action.backup)}, `}the saves from {formatDate(action.backup.created)}. Pierhead backs up the current ones before it replaces them.</p>
        <div className="actions">
          <Button variant="quiet" onClick={close} autoFocus>Cancel</Button>
          <Button disabled={locked} onClick={() => void run(async () => {
            await api.restore(action.backup.profile, action.backup.id)
            close()
            await refresh()
          }, 'Saves restored')}>Restore these saves</Button>
        </div>
      </>}
      {adding && <>
        <h2>{adding.kind === 'import' ? `Import saves into ${nameOf(adding.target)}` : `Add latest saves to ${nameOf(adding.target)}`}</h2>
        <p>Copies newer saves. Saves, settings and caches that are there already are never replaced or deleted, and Pierhead makes a backup first.</p>
        {adding.kind === 'migrate'
          ? <Row title="Copy from">
            <Select label="Source profile" value={source} onChange={source => { setAnyway(false); setSource(source) }}
              options={sources.map(profile => ({ value: profile.id, label: nameOf(profile.id), picture: <Cover runtime={runtimeOf(profile.id)} />,
                note: [profile.newestSave ? `Last saved ${formatDate(profile.newestSave)}` : 'No saves yet', profile.modded && 'with mods'].filter(Boolean).join(', ') }))} />
          </Row>
          : <Row title="Import from" description={picked || 'A saves or profile folder, one save folder, or a file inside one.'}>
            <div className="actions">
              <Button size="sm" variant="secondary" disabled={pending} onClick={() => void choose('directory')}><FolderOpen /> Choose folder…</Button>
              <Button size="sm" variant="secondary" disabled={pending} onClick={() => void choose('file')}><FileInput /> Choose save file…</Button>
            </div>
          </Row>}
        {problem && <Notice error>{problem}</Notice>}
        {moddedSource && <Notice>These saves were made with mods. Without the same mods they may not load, or the game may behave differently.</Notice>}
        {!plan && !problem && (adding.kind === 'import' ? picked : source) && <Empty title="Comparing saves…" />}
        {plan && <ul className="files" aria-label="Planned changes">
          {plan.items.map(item => <li key={item.container}>
            <span>{item.container.split('/').pop()}, {outcome(item)}</span><span>{item.reason}</span>
          </li>)}
          {!plan.items.length && <li>No saves found there</li>}
        </ul>}
        {plan && (plan.overridable > 0 || anyway) && <>
          <label className="check"><input type="checkbox" checked={anyway} disabled={locked} onChange={event => setAnyway(event.target.checked)} /> Use these saves anyway</label>
          {anyway
            ? <Notice error>The game will load the copied saves instead of the ones that are there, so that progress stops loading and the game may delete it later. Pierhead makes a backup first: restore that backup on this page to get it back.</Notice>
            : <Notice>{nameOf(adding.target)} went on from another point, or a new game was started there. Its own saves are kept unless you choose otherwise.</Notice>}
        </>}
        <div className="actions">
          <Button variant="quiet" onClick={close} autoFocus>Cancel</Button>
          <Button disabled={locked || !plan?.additions} onClick={() => void run(async () => {
            const outcome = adding.kind === 'import'
              ? await api.importSaves(picked, adding.target, anyway)
              : await api.migrateSaves(source, adding.target, anyway)
            close()
            await refresh()
            setProblem('')
            if (!outcome.copied) setProblem('Nothing needed to be added.')
          }, adding.kind === 'import' ? 'Saves imported' : 'Saves added')}>{plan?.additions ? `Add ${count(plan.additions, 'save')}` : 'Nothing to add'}</Button>
        </div>
      </>}
      {action?.kind === 'delete' && <>
        <h2>{action.backup.name ? `Delete ${called(action.backup)}?` : 'Delete this backup?'}</h2>
        <p>{nameOf(action.backup.profile)}, {action.backup.reason}, {formatDate(action.backup.created)}, {formatBytes(action.backup.inventory.bytes)}. It cannot be brought back. The saves you play with are not changed.</p>
        <div className="actions">
          <Button variant="quiet" onClick={close} autoFocus>Cancel</Button>
          <Button variant="danger" disabled={locked} onClick={() => void run(async () => {
            await api.deleteBackup(action.backup.id)
            close()
            await refresh()
          }, 'Backup deleted')}>Delete backup</Button>
        </div>
      </>}
    </dialog>
  </Page>
}

function FileList({ files, total }: { files: BackupFile[]; total: number }) {
  return <ul className="files" aria-label="Backup contents">
    {files.map(file => <li key={file.name}><span>{file.name}</span><span>{formatBytes(file.bytes)}</span></li>)}
    {!files.length && <li>This backup has no files</li>}
    {total > files.length && <li>These are the first {files.length} of {total}</li>}
  </ul>
}

function DiskUsagePanel() {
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
  const sum = (items: { bytes: number }[]) => formatBytes(items.reduce((sum, item) => sum + item.bytes, 0))

  return <>
    <h2>Disk usage</h2>
    <p className="text">Measures the launcher's data and every folder next to your game. Nothing is changed.{usage && ` Scanned ${formatDate(usage.scanned)}.`}</p>
    {problem && <Notice error>{problem}</Notice>}
    <BusyButton variant={usage ? 'secondary' : 'primary'} busy={scanning} onClick={() => void scan()}>{scanning ? 'Scanning…' : usage ? <><RefreshCw /> Scan again</> : 'Scan disk usage'}</BusyButton>
    {usage && <>
      <Section title="Launcher data" aside={<p>{sum(usage.launcher)}</p>}>
        <p className="text mono">{usage.dataPath}</p>
        <div className="rows">{usage.launcher.map(item => <Row key={item.id} title={item.label}><div className="value">{formatBytes(item.bytes)}</div></Row>)}</div>
      </Section>
      <Section title="Games folder" aside={<p>{sum(usage.games)}</p>}>
        <p className="text">A folder nothing uses may still hold your own files. Look into it before you delete it yourself.</p>
        <div className="rows">{usage.games.map(folder => <Row key={folder.name} title={folder.name} description={<>
          {folder.uses.length ? `Used by ${folder.uses.join(', ')}` : 'Nothing in the launcher uses it'}<br />
          <span className="mono">{folder.path}</span>
          <span className="usage" aria-hidden><span style={{ width: `${Math.max(0.5, folder.bytes / largest * 100)}%` }} /></span>
        </>}><div className="value">{!folder.complete && 'More than '}{formatBytes(folder.bytes)}</div></Row>)}</div>
        {!usage.games.length && <Empty title="No folders found" />}
      </Section>
    </>}
  </>
}
