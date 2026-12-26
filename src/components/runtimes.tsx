import { AppWindow, CircleMinus, Download, Eraser, FolderOpen, Hammer, Library, RefreshCw, Trash2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { api, type CatalogRuntime, type FoundRuntime, type RemovedRuntime, type Runtime, type Setup, type Shortcuts } from '@/lib/api'
import { catalogue, fallbackNotice } from '@/lib/catalogue'
import { pickPath } from '@/lib/picker'
import { steamArt } from '@/lib/steam-art'
import { Button } from './ui/button'
import { Menu, Select } from './ui/menu'
import { ListDetail } from './list-detail'
import { InstallState } from './needs'
import { RuntimeVersions } from './runtime-versions'
import { foundNote, InstallQuestion, toInstall, toUpdate, TrustWarning, type RuntimeInstalls } from './runtime-install'
import { Banner, BusyButton, Cover, Empty, More, Notice, Page, PathField, Row, Section, State, WebLink, withVersion, type Run } from './shared'
import { listing, plural, rich, said, t } from '@/lib/language'

/** The prefix of every descriptor a one-click install wrote. */
const INSTALLED = 'Installed by VI Launcher from '
/** The prefix of every descriptor a build from source wrote. */
const BUILT = 'Built by VI Launcher from '

/** One runtime with everything that is known about it: it is set up, it is on
 * the list, or another installer put it on this computer. */
type Entry = { id: string; name: string; runtime?: Runtime; listed?: CatalogRuntime; found?: FoundRuntime }

function entriesOf(setup: Setup, { catalog, found }: RuntimeInstalls): Entry[] {
  const entries = new Map<string, Entry>()
  const add = (part: Partial<Entry> & { id: string; name: string }) => entries.set(part.id, { ...part, ...entries.get(part.id), ...part })
  setup.runtimes.forEach(runtime => add({ id: runtime.id, name: runtime.name, runtime }))
  found?.forEach(found => add({ id: found.id, name: found.name, found }))
  catalog?.forEach(listed => add({ id: listed.id, name: listed.name, listed }))
  return [...entries.values()]
}

const changed = (runtime?: Runtime) => Boolean(runtime?.needsAcceptance || runtime?.wrapperChanged)
const ended = ({ listed }: Entry) => listed?.retired ?? listed?.unavailable
/** The version an update brings, if the last check found one. */
const newerOf = ({ listed }: Entry) => listed?.installed && !listed.stays && !listed.retired && !listed.unavailable ? listed.newer?.[0]?.version : undefined
const versionOf = ({ runtime, listed }: Entry) => runtime?.version || listed?.installed?.tag

/** Entries of the list that are no runtime. */
const FOLDER = '+folder'
const MISSING = '+missing'

export function RuntimesPage({ setup, installs, pending, active, run, select, refresh, installation, importRuntime, restore, open }: {
  setup: Setup; installs: RuntimeInstalls; pending: boolean; active: boolean; run: Run
  select: (id: string) => void; refresh: () => void
  installation: (id: string, root: string) => void
  importRuntime: (folder: string, descriptor?: string, trusted?: boolean) => void
  restore: (runtime: RemovedRuntime) => void
  open: (page: 'Graphics' | 'Saves') => void
}) {
  const [chosen, setChosen] = useState<string | null>(null)
  // Kept here, not in the panel: a successful relocation usually resolves the
  // last missing installation, which takes the panel away.
  const [relocation, setRelocation] = useState<{ text: string; error: boolean } | null>(null)
  useEffect(() => { if (!setup.mock) installs.open() }, [])
  const locked = pending || active
  const entries = entriesOf(setup, installs)
  const missing = setup.detached.length > 0 || relocation !== null
  const valid = chosen === FOLDER || (chosen === MISSING ? missing : entries.some(entry => entry.id === chosen))
  const shown = valid ? chosen : (entries.find(entry => entry.id === setup.prefs.selected) ?? entries[0])?.id ?? FOLDER
  const entry = entries.find(entry => entry.id === shown)

  return <Page title={t('Runtimes')} layout="fixed" actions={<>
    <BusyButton variant="quiet" busy={pending} onClick={refresh} title={t('Look for runtimes again')}><RefreshCw /> {t('Rescan')}</BusyButton>
    <Button variant="secondary" onClick={() => setChosen(FOLDER)}><FolderOpen /> {t('Use one from a folder')}</Button>
  </>}>
    <ListDetail label={t('All runtimes')} shown={shown} chosen={valid} open={id => { installs.dismiss(); setChosen(id) }}
      detail={entry?.name ?? (shown === MISSING ? t('Missing installations') : t('Use one from a folder'))}
      items={[
        ...entries.map(entry => ({ id: entry.id, content: <Line entry={entry} selected={setup.prefs.selected === entry.id} installs={installs} /> })),
        ...missing ? [{ id: MISSING, content: <><strong>{t('Missing installations')}</strong>
          {setup.detached.length > 0 && <State tone="warn">{setup.detached.length}</State>}<small>{t('Their folders were not found')}</small></> }] : [],
      ]}>
      {entry ? <Details key={entry.id} entry={entry} setup={setup} installs={installs} locked={locked} run={run} select={select} installation={installation} open={open} />
        : shown === MISSING ? <MissingInstallations setup={setup} pending={locked} refresh={refresh} message={relocation} setMessage={setRelocation} />
          : <FromFolder locked={locked} pending={pending} importRuntime={(...choice) => { importRuntime(...choice); setChosen(null) }}
            removed={setup.removed ?? []} restore={restore} />}
    </ListDetail>
  </Page>
}

function Line({ entry, selected, installs }: { entry: Entry; selected: boolean; installs: RuntimeInstalls }) {
  const { runtime, listed, found } = entry
  const { progress } = installs
  const working = installs.installing === entry.id
  const version = versionOf(entry)
  const over = ended(entry)
  const under = working ? said(progress?.phase ?? '') || t('Working') : [
    version ? withVersion(entry.name, version) === entry.name ? t('Installed') : version : t('Not installed'),
    version && listed?.installed?.built && t('built here'),
    version && over && t('no longer available'),
    newerOf(entry) && t('{version} available', { version: newerOf(entry) }),
    selected && (changed(runtime) || runtime?.launchIssue) && t('in use'),
  ].filter(Boolean).join(', ')
  return <>
    <Cover runtime={entry.id} />
    <strong>{entry.name}</strong>
    {working ? null
      : changed(runtime) ? <State tone="warn">{t('Changed')}</State>
        : runtime?.launchIssue ? <State tone="bad">{t('Not ready')}</State>
          : selected ? <State tone="good">{t('In use')}</State>
            : version ? null
              : over ? <State tone="ended">{t('No longer available')}</State>
                : found && !found.problem ? <State tone="good">{t('Found here')}</State>
                  : listed?.recommended && <State tone="good">{t('Recommended')}</State>}
    <small>{under}</small>
    {working && <progress aria-hidden max={progress?.total || undefined} value={progress?.total ? progress.received : undefined} />}
  </>
}

/** Where a runtime came from, for one that is not on the list. */
function origin(runtime: Runtime) {
  if (runtime.trust === 'official') return t('Reviewed build bundled with Pierhead')
  if (runtime.trust === 'legacy') return t('Carried over from an earlier setup of this launcher')
  return t('Imported from your folder')
}

/** One line that says whether Play can start the runtime. */
function readiness(runtime: Runtime, selected: boolean): { tone: 'good' | 'warn'; text: string } | null {
  if (changed(runtime)) return { tone: 'warn', text: runtime.trust === 'official'
    ? t('Its executable is not the reviewed build. Play asks once before it runs.')
    : t('Its files changed since you trusted it. Play asks once before it runs.') }
  if (runtime.launchIssue) return null
  const why = runtime.trust === 'official' ? t('It matches the reviewed build.') : runtime.family === 'Mock' ? t('It is a synthetic runtime.') : t('You trusted this build.')
  return { tone: 'good', text: `${selected ? t('In use and ready.') : t('Ready.')} ${why}` }
}

function Details({ entry, setup, installs, locked, run, select, installation, open }: {
  entry: Entry; setup: Setup; installs: RuntimeInstalls; locked: boolean; run: Run
  select: (id: string) => void; installation: (id: string, root: string) => void
  open: (page: 'Graphics' | 'Saves') => void
}) {
  const [problem, setProblem] = useState('')
  const { runtime, listed, found, name } = entry
  const selected = setup.prefs.selected === entry.id
  const version = versionOf(entry)
  const over = ended(entry)
  const newer = newerOf(entry)
  const ready = runtime && readiness(runtime, selected)
  const mods = runtime && catalogue(runtime).find(tag => tag.id.startsWith('mods') || tag.id === 'no-mods')
  const fallback = fallbackNotice(setup, runtime?.id)
  const copies = setup.installations.filter(item => item.runtimeId === runtime?.id)
  const working = installs.installing === entry.id
  const question = installs.question?.runtime.id === entry.id ? installs.question : null
  const busy = locked || installs.installing !== null
  const own = runtime && (runtime.provenance.startsWith(INSTALLED) || runtime.provenance.startsWith(BUILT))
  /** Pierhead put it here, so deleting it is deleting all of it. */
  const ours = Boolean(listed?.installed || listed?.present)
  const built = Boolean(listed?.installed?.built ?? runtime?.provenance.startsWith(BUILT))
  const project = over ? null : listed?.url ?? runtime?.upstream
  const [shortcuts, setShortcuts] = useState<Shortcuts | null>(null)
  const real = runtime && runtime.family !== 'Mock' ? runtime.id : null
  const readShortcuts = async () => { if (real) setShortcuts(await api.shortcuts(real)) }
  useEffect(() => { void readShortcuts().catch(() => undefined) }, [real])
  const change = (action: () => Promise<void>, label: string) => void run(async () => { await action(); await readShortcuts() }, label)
  const fact = (label: string, value: ReactNode) => value && <><dt>{label}</dt><dd>{value}</dd></>

  return <article aria-label={name}>
    <Banner runtime={entry.id}><h2>{name}{version && withVersion(name, version) !== name && <> <small>{version}</small></>}</h2></Banner>
    <p className="text">{said(listed?.summary ?? '') || (runtime ? `${origin(runtime)}.` : found && !found.problem ? foundNote(found) : '')} {!over && said(listed?.note ?? '')}</p>
    {ready && <State tone={ready.tone}>{ready.text} {mods && (mods.id === 'mods' ? t('Mods work with it.') : t('It does not load mods.'))}</State>}
    {runtime?.launchIssue && !changed(runtime) && <Notice error>{runtime.launchIssue}</Notice>}
    {fallback && <Notice>{fallback}</Notice>}
    {over && <State tone="ended">{said(over)}</State>}
    {!runtime && listed?.recommended && <State tone="good">{t('Recommended for this computer.')} {said(listed.recommended)}</State>}
    {found?.problem && <State tone="warn">{said(found.problem)}</State>}
    {!runtime && found && !found.problem && listed && <State tone="good">{t('Found on this computer, in {folder}.', { folder: found.root })}</State>}
    {listed?.installed?.sourceWarning && <div role="note" aria-label={t('Source of {name}', { name })}><State tone="warn">{said(listed.installed.sourceWarning)}</State></div>}
    {!over && listed?.installed?.extrasWarning && <div role="note" aria-label={t('Missing files of {name}', { name })}><State tone="warn">{said(listed.installed.extrasWarning)}</State></div>}
    {!over && Boolean(listed?.unmet?.length) && <div role="note" aria-label={t('Requirements of {name}', { name })}>
      <State tone="warn">{t('It needs {what}, which this computer does not have.', { what: listing(listed?.unmet?.map(said) ?? []) })}</State></div>}
    {problem && <Notice error>{problem}</Notice>}

    {question ? <InstallQuestion question={question} installs={installs} onCancel={installs.dismiss} />
      : working ? <InstallState progress={installs.progress} onCancel={installs.cancel} />
        : <div className="actions">
          {runtime && !selected && <Button disabled={locked} onClick={() => select(runtime.id)}>{t('Use this runtime')}</Button>}
          {!runtime && found && !found.problem && <Button disabled={busy} onClick={() => installs.ask({ kind: 'use', runtime: found })}>{t('Use {name}', { name })}</Button>}
          {listed && !listed.retired && <Button variant={runtime || version || over || found?.problem === null ? 'secondary' : 'primary'} disabled={busy}
            aria-label={over ? t('Try {name} again', { name }) : version ? t('Update {name}', { name }) : t('Install {name}', { name })} onClick={() => installs.ask(newer ? toUpdate(listed) : toInstall(listed))}>
            {over ? <><RefreshCw /> {t('Try again')}</> : newer ? <><Download /> {t('Update to {version}', { version: newer })}</> : version ? <><RefreshCw /> {t('Update')}</> : <><Download /> {t('Install')}</>}</Button>}
          {selected && <Button variant="secondary" onClick={() => open('Graphics')}>{t('Graphics')}</Button>}
          {selected && <Button variant="secondary" onClick={() => open('Saves')}>{t('Saves')}</Button>}
          <Menu label={t('More about {name}', { name })} actions={[
            runtime && runtime.family !== 'Mock' && { label: t('Open folder'), icon: <FolderOpen />, onSelect: () => void api.openRuntimeFolder(runtime.id).catch(error => setProblem(String(error))) },
            runtime && shortcuts && (shortcuts.menu
              ? { label: t('Remove from the desktop menu'), name: t('Remove {name} from the desktop menu', { name }), icon: <AppWindow />, disabled: locked, onSelect: () => change(() => api.setMenuEntry(runtime.id, false), t('{name} is no longer in your desktop menu', { name })) }
              : { label: t('Add to the desktop menu'), name: t('Add {name} to the desktop menu', { name }), icon: <AppWindow />, note: t('Plays it with one click.'), disabled: locked, onSelect: () => change(() => api.setMenuEntry(runtime.id, true), t('{name} is in your desktop menu', { name })) }),
            runtime && shortcuts?.steam === true && { label: t('Remove from Steam'), name: t('Remove {name} from Steam', { name }), icon: <Library />, note: t('Steam has to be closed.'), disabled: locked, onSelect: () => change(() => api.removeFromSteam(runtime.id), t('{name} is no longer in your Steam library', { name })) },
            runtime && shortcuts?.steam === false && { label: t('Add to Steam'), name: t('Add {name} to Steam', { name }), icon: <Library />, note: t('Steam has to be closed.'), disabled: locked,
              onSelect: () => change(async () => api.addToSteam(runtime.id, await steamArt(runtime.id, runtime.name)), t('{name} is in your Steam library', { name })) },
            shortcuts?.steamNote != null && { label: t('Add to Steam'), icon: <Library />, note: said(shortcuts.steamNote), disabled: true, onSelect: () => undefined },
            listed?.buildCost != null && !over && !listed.installed?.built && { label: t('Build from source'), name: t('Build {name} from source', { name }), icon: <Hammer />, note: t('On this computer, instead of the ready-made files.'), disabled: busy,
              onSelect: () => installs.ask({ kind: 'install', runtime: listed, build: true, source: true }) },
            listed?.buildFiles && { label: t('Remove build files'), name: t('Remove build files of {name}', { name }), icon: <Eraser />, note: t('Frees disk space. The runtime stays.'), disabled: busy, onSelect: () => void installs.removeBuildFiles(listed) },
            listed?.previous != null && { label: t('Delete the version before'), name: t('Delete {name} {version}', { name, version: listed.previous }), icon: <Eraser />, note: t('Frees the disk space of {version}.', { version: listed.previous }), disabled: busy, onSelect: () => void installs.removePrevious(listed) },
            runtime?.removal && { label: t('Remove from Pierhead'), name: t('Remove {name} from Pierhead', { name }), icon: <CircleMinus />, note: t('Its folder stays.'), disabled: busy,
              onSelect: () => installs.ask({ kind: 'remove', runtime, trash: false }) },
            runtime?.removal && !ours && { label: t('Delete'), name: t('Delete {name}', { name }), icon: <Trash2 />, danger: true, note: said(runtime.removal.folderStays ?? '') || t('Moves its folder to the trash.'),
              disabled: busy || runtime.removal.folderStays !== null, onSelect: () => installs.ask({ kind: 'remove', runtime, trash: true }) },
            ours && { label: t('Delete'), name: t('Delete {name}', { name }), icon: <Trash2 />, danger: true, disabled: busy, onSelect: () => installs.ask({ kind: 'delete', runtime: listed! }) },
          ]} />
        </div>}

    {listed && <RuntimeVersions runtime={listed} installs={installs} busy={busy} />}
    <dl className="facts">
      {fact(t('From'), project ? <><WebLink href={project} onError={setProblem}>{project.replace('https://', '')}</WebLink>{built && `, ${t('built from source here')}`}</> : runtime && listed && origin(runtime))}
      {fact(t('Release notes'), project && own && runtime && <WebLink href={`${project}/releases/tag/${runtime.version}`} onError={setProblem}>{t('What is new in {version}', { version: runtime.version })}</WebLink>)}
      {copies.length > 1 && <><dt>{t('Installation')}</dt><dd><Select label={t('Runtime installation')} value={copies.find(item => item.active)?.root ?? ''} disabled={locked}
        onChange={root => installation(entry.id, root)} options={copies.map(item => ({ value: item.root, label: item.version, note: item.root }))} /></dd></>}
      {fact(t('Folder'), runtime && <span className="mono">{runtime.root}</span>)}
    </dl>
    {runtime && <More summary={t('Technical details')}>
      <dl className="facts">
        {fact(t('Save profile'), runtime.profile)}
        {fact(t('Shader cache'), `${runtime.cache}, ${runtime.cacheCompatibility}`)}
        {fact(t('Mods'), said(mods?.detail ?? ''))}
        {fact(t('Revision'), runtime.revision)}
        {fact(t('Executable SHA-256'), runtime.hash && <span className="mono">{runtime.hash}</span>)}
        {fact(t('Reviewed SHA-256'), runtime.trust === 'official' && runtime.expectedHash && runtime.expectedHash !== runtime.hash && <span className="mono">{runtime.expectedHash}</span>)}
      </dl>
    </More>}
    {!runtime && listed && !over && <p className="text">{listed.cost ? t('The newest release is downloaded from the project and checked against the SHA-256 it publishes; this one is built on this computer from signed source.')
      : t('The newest release is downloaded from the project and checked against the SHA-256 it publishes.')} {t('Pierhead does not review these projects.')}</p>}
  </article>
}

/** A runtime the user has, which stays where it is. */
function FromFolder({ locked, pending, removed, restore, importRuntime }: {
  locked: boolean; pending: boolean
  removed: RemovedRuntime[]; restore: (runtime: RemovedRuntime) => void
  importRuntime: (folder: string, descriptor?: string, trusted?: boolean) => void
}) {
  const [folder, setFolder] = useState('')
  const [descriptor, setDescriptor] = useState('')
  const [importing, setImporting] = useState<{ folder: string; descriptor?: string } | null>(null)
  const choose = async () => {
    const chosen = await pickPath({ kind: 'directory', title: t('Choose a runtime folder') })
    if (chosen) setImporting({ folder: chosen })
  }
  return <>
    <h2>{t('Use one from a folder')}</h2>
    <p className="text">{rich('Choose the folder of a runtime you already have. It is used where it is. Pierhead knows the usual layouts; any other needs a {file} that describes it.', { file: <code>vi-runtime.json</code> })}</p>
    {importing ? <TrustWarning name={t('the runtime in {folder}', { folder: importing.folder })}><div className="actions">
      <Button onClick={() => importRuntime(importing.folder, importing.descriptor, true)}>{t('I trust it, import')}</Button>
      <Button variant="quiet" onClick={() => setImporting(null)}>{t('Cancel')}</Button>
    </div></TrustWarning>
      : <Button disabled={locked} onClick={() => void choose()}><FolderOpen /> {t('Choose folder…')}</Button>}
    <More summary={t('Type the path, or use a descriptor from another place')}>
      <div className="rows">
        <Row title={t('Runtime folder')}>
          <PathField ariaLabel={t('Runtime folder')} placeholder="/path/to/runtime" value={folder} onChange={setFolder} disabled={pending} title={t('Select runtime folder')} />
        </Row>
        <Row title={t('Descriptor')} description={t('Without one, vi-runtime.json in the folder is used.')}>
          <PathField ariaLabel={t('Descriptor path')} kind="manifest" placeholder="vi-runtime.json" value={descriptor} onChange={setDescriptor}
            disabled={pending} title={t('Select runtime descriptor')} />
        </Row>
      </div>
      <p><Button variant="secondary" disabled={locked || !folder.trim()}
        onClick={() => setImporting({ folder: folder.trim(), descriptor: descriptor.trim() || undefined })}>{t('Import runtime')}</Button></p>
    </More>
    {removed.length > 0 && <Section title={t('Removed from Pierhead')}>
      <p className="text">{t('These are still in their folders.')}</p>
      <div className="rows">
        {removed.map(runtime => <Row key={`${runtime.runtimeId} ${runtime.root}`} title={runtime.name} description={runtime.root}>
          <Button size="sm" variant="secondary" disabled={locked} aria-label={t('Add {name} again', { name: runtime.name })} onClick={() => restore(runtime)}>{t('Add again')}</Button>
        </Row>)}
      </div>
    </Section>}
  </>
}

/**
 * Installation records whose folder was not found. Their settings, backups
 * and acceptance are kept. If the folder was moved, the user can attach the
 * record to the installation now found elsewhere; the launcher verifies it.
 */
function MissingInstallations({ setup, pending, refresh, message, setMessage }: {
  setup: Setup; pending: boolean; refresh: () => void
  message: { text: string; error: boolean } | null
  setMessage: (message: { text: string; error: boolean } | null) => void
}) {
  const [targets, setTargets] = useState<Record<string, string>>({})
  const [forgetting, setForgetting] = useState<string | null>(null)
  const finish = async (action: () => Promise<string>) => {
    try {
      setMessage({ error: false, text: await action() })
      refresh()
    } catch (error) {
      setMessage({ error: true, text: String(error) })
    }
  }
  const forget = (id: string) => {
    setForgetting(null)
    void finish(async () => {
      await api.forgetMissingInstallation(id)
      return t('Installation forgotten. Its backups were kept; no files were changed.')
    })
  }
  const relocate = (id: string, to: string) => void finish(async () => await api.relocateInstallation(id, to)
    ? t('Installation moved. Its settings, backups and trust were kept.')
    : t('Installation moved. Its settings and backups were kept; the executable differs, so Play asks before it runs it.'))
  return <>
    <h2>{t('Missing installations')}</h2>
    <p className="text">{t("These installations were not found in their folders. Their settings and backups are kept. If you moved one, choose where it is now. Forget removes only the launcher's record of an installation you no longer use.")}</p>
    {message && <Notice error={message.error}>{message.text}</Notice>}
    {!setup.detached.length && <Empty title={t('Nothing is missing now')} />}
    <div className="rows">
      {setup.detached.map(({ installationId: id, runtimeId, root, backups, accepted }) => {
        const candidates = setup.installations.filter(installation => installation.runtimeId === runtimeId)
        return <Row key={id} title={setup.runtimes.find(runtime => runtime.id === runtimeId)?.name ?? runtimeId} description={[root, backups > 0 && plural(backups, '{count} backup', '{count} backups'), accepted && t('trusted')].filter(Boolean).join(', ')}>
          {forgetting === id
            ? <div className="actions">
              <p>{t('Its settings and its trust are removed. Backups and files are kept.')}</p>
              <Button size="sm" variant="secondary" disabled={pending} onClick={() => forget(id)}>{t('Confirm forget')}</Button>
              <Button size="sm" variant="quiet" disabled={pending} onClick={() => setForgetting(null)}>{t('Cancel')}</Button>
            </div>
            : <div className="actions">
              {candidates.length > 0
                ? <>
                  <Select label={t('New location of {folder}', { folder: root })} value={targets[id] ?? ''} placeholder={t('Moved to…')} disabled={pending}
                    onChange={target => setTargets({ ...targets, [id]: target })}
                    options={candidates.map(candidate => ({ value: candidate.installationId, label: candidate.root }))} />
                  <Button size="sm" variant="secondary" disabled={pending || !targets[id]} onClick={() => relocate(id, targets[id])}>{t('Relocate')}</Button>
                </>
                : <p>{t('Not found')}</p>}
              <Button size="sm" variant="quiet" disabled={pending} onClick={() => setForgetting(id)}>{t('Forget')}</Button>
            </div>}
        </Row>
      })}
    </div>
  </>
}
