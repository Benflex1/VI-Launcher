// Mods page: the mods Play loads, and the browser for more (mod-browser.tsx).
// Install → enable → Play: an installed mod is enabled in the
// installation's active profile (Default) and prepared automatically before a
// Play with mods. Profiles have their own panel; the library and the load order
// are under Advanced. Sharing the mods and taking them to another runtime is in
// mod-sets.tsx.
// The backend enforces every rule shown here. See docs/MOD-MANAGEMENT-DESIGN.md.
import { ArrowRightLeft, FileArchive, FolderOpen, ListPlus, Plus, RefreshCw, Share2, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react'
import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { Button } from './ui/button'
import { Menu, Select } from './ui/menu'
import { Browse, installingText, ModDetails, ModPicture, SearchField, UpdateNotes, useModList, useModUpdates, type ModInstalls, type Place } from './mod-browser'
import { AddSet, ShareSet } from './mod-sets'
import { InstallState } from './needs'
import { Empty, formatBytes, formatDate, More, Notice, Page, Row, Section, State, Toggle, withVersion, type Run } from './shared'
import { pickPath } from '@/lib/picker'
import {
  isNative,
  declarationLabel, issueText, leftOver, listing, modsApi, newAbout, powers, presence, problemText, type Availability, type CatalogueCard, type ConsentRequest, type ConsentState, type Edit, type Filter, type Installed,
  type InstallationView, type IntegrityProblem, type LibraryModView, type ModsView, type PreviewView, type ProfileModView, type ProfileView, type SourceKind, type Update, type VersionView,
} from '@/lib/mods'

const consentLabel: Record<ConsentState, string> = {
  notRequired: 'No native code',
  granted: 'Code allowed',
  required: 'Review code',
  changedSinceConsent: 'Changed, review again',
}

const unavailableTitle = (availability: Availability) => {
  switch (availability.state) {
    case 'loaderDisabled': return 'Mods are switched off for this runtime'
    case 'noLoader': return 'This runtime cannot load mods'
    case 'unknown': return 'Mod support for this runtime is unknown'
    case 'unavailable': return 'Mod loading for this runtime is not verified'
    case 'available': return 'Mods are supported'
  }
}

const validId = (value: string) => /^[A-Za-z0-9_-]{1,100}$/.test(value)
const slug = (name: string) => name.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64)
const short = (digest: string) => digest.slice(0, 12)

type Confirm = { title: string; body: ReactNode; label: string; danger?: boolean; action: () => Promise<void>; done?: string }

/** Of some thousand files, nobody reads all. Those with code are named above. */
const SHOWN = 500

/** Import preview: nothing is copied until the user confirms. Native code is
 * allowed only by ticking the box for exactly this content. */
export function ImportPreviewPanel({ preview, target, powers, disabled, onInstall, onCancel }: {
  preview: PreviewView
  /** Where the mod is enabled, or null to only import it into the library. */
  target: string | null
  /** What its code may do there. */
  powers: string
  disabled: boolean
  onInstall: (id: string | null, allowCode: boolean) => void
  onCancel: () => void
}) {
  const [id, setId] = useState(preview.proposedId ?? '')
  const [allowCode, setAllowCode] = useState(false)
  const code = preview.files.filter(file => file.class === 'nativePlugin' || file.class === 'nestedLibrary')
  const blocked = preview.problems.length > 0
  const importable = !blocked && validId(id)
  const panel = useRef<HTMLElement>(null)
  useEffect(() => { panel.current?.scrollIntoView?.({ block: 'start', behavior: 'smooth' }) }, [])
  const needsConsent = Boolean(target) && code.length > 0 && !blocked
  const title = `${preview.manifest?.name ?? preview.source.name}${preview.manifest?.version ? ` ${preview.manifest.version}` : ''}`
  return <section ref={panel} className="section question" aria-label="Import preview">
    <div className="section-title"><h2>{title}</h2>
      {(blocked || preview.existing) && <State tone={blocked ? 'bad' : 'good'}>{blocked ? 'Cannot install' : 'Already in library'}</State>}
    </div>
    <p>{preview.files.length} file{preview.files.length === 1 ? '' : 's'}, {formatBytes(preview.totalBytes)}{preview.manifest?.authors.length ? `, by ${preview.manifest.authors.join(', ')}` : ''}</p>
    {preview.otherVersions.length > 0 && <Notice>This replaces the version of {id} your mods use.</Notice>}
    {blocked && <ul className="files" aria-label="Import problems">
      {preview.problems.map((problem, index) => <li key={index}>{problemText(problem)}</li>)}
    </ul>}
    {needsConsent && <label className="check">
      <input type="checkbox" checked={allowCode} disabled={disabled} onChange={event => setAllowCode(event.target.checked)} />
      <span><strong>Let this mod run code in the game</strong>
        <small>{code.map(file => file.path).join(', ')} {code.length === 1 ? 'is a program' : 'are programs'}. On this runtime a mod {powers}. Pierhead does not check what mods do.</small></span>
    </label>}
    <More open={!blocked && !validId(id)} summary="Details">
      <div className="rows">
        <Row title={preview.source.kind === 'archive' ? 'Archive' : 'Folder'} description={`${preview.source.name}${preview.packageRoot ? `, uses the folder ${preview.packageRoot}` : ''}`}>
          <span className="mono" title={preview.digest}>{short(preview.digest)}</span>
        </Row>
        {preview.idEditable && <Row title="Mod id" description="The name the mod is stored under.">
          <input className="text-input" aria-label="Mod id" value={id} onChange={event => setId(event.target.value)} />
        </Row>}
        {preview.manifest?.description && <Row title="Description" description={`${preview.manifest.description} (declared by the mod)`} />}
      </div>
      {!blocked && !validId(id) && <Notice error>A mod id may only contain letters, digits, - and _.</Notice>}
      <ul className="files" aria-label="Files">
        {preview.files.slice(0, SHOWN).map(file => <li key={file.path}><span className="mono">{file.path}</span><span>{fileClass(file.class)}, {formatBytes(file.size)}</span></li>)}
        {preview.files.length > SHOWN && <li>And {(preview.files.length - SHOWN).toLocaleString()} more</li>}
      </ul>
    </More>
    <div className="actions">
      <Button disabled={!importable || disabled || (needsConsent && !allowCode)} onClick={() => onInstall(preview.idEditable ? id : null, allowCode)}>{target ? 'Install' : 'Import to library'}</Button>
      <Button variant="quiet" onClick={onCancel}>Cancel</Button>
    </div>
  </section>
}

const fileClass = (value: string) => ({
  nativePlugin: 'Plugin (runs code)', nestedLibrary: 'Library (runs code)', data: 'Data', manifest: 'Manifest',
  installer: 'Installer (rejected)', protectedName: 'Protected name (rejected)', shaderReplacement: 'Shader (rejected)', gameArchive: 'Game archive (rejected)',
} as Record<string, string>)[value] ?? value

export function ModsPage({ pending, running, installs, run, say, at }: {
  pending: boolean; running: boolean; installs: ModInstalls; run: Run; say: (text: string) => void
  /** The mod to show first, and the runtime it is for. */
  at?: { installation: string; id: string } | null
}) {
  /** Without a choice: the installed mods if there are any, otherwise the browser. */
  const [chosen, setChosen] = useState<'Installed' | 'Browse' | null>(null)
  /** The mod whose page is open, and where it was opened. */
  const [details, setDetails] = useState<{ id: string; from: 'Installed' | 'Browse' } | null>(at ? { id: at.id, from: 'Installed' } : null)
  const [filter, setFilter] = useState<Filter>({ text: '', kind: '', sort: 'popular' })
  const place = useRef<Place | null>(null)
  /** What a removed mod had brought along. */
  const [left, setLeft] = useState<{ name: string; mods: ProfileModView[] } | null>(null)
  const [view, setView] = useState<ModsView | null>(null)
  const [loadError, setLoadError] = useState('')
  const [preview, setPreview] = useState<{ path: string; data: PreviewView } | null>(null)
  const [installed, setInstalled] = useState<Installed | null>(null)
  const [consent, setConsent] = useState<{ digest: string; name: string; request: ConsentRequest } | null>(null)
  const [confirm, setConfirm] = useState<Confirm | null>(null)
  const [integrity, setIntegrity] = useState<IntegrityProblem[] | null>(null)
  const [newProfile, setNewProfile] = useState('')
  const [rename, setRename] = useState('')
  /** The line with the mods that are on, open to be shared. */
  const [shared, setShared] = useState<string | null>(null)
  /** Adding a list: somebody else's, or the user's own on another runtime. */
  const [adding, setAdding] = useState<{ given: string | null } | null>(null)
  const consentDialog = useRef<HTMLDialogElement>(null)
  const confirmDialog = useRef<HTMLDialogElement>(null)

  const load = useCallback(async (installation?: string | null) => {
    const next = await modsApi.state(installation)
    setView(next)
    setLoadError('')
    return next
  }, [])
  // An install from the list ended, maybe one that began on this page earlier.
  const known = useRef<string | null>(null)
  known.current = view?.installation ?? at?.installation ?? null
  useEffect(() => { void load(known.current).catch(error => setLoadError(String(error))) }, [load, installs.ended])
  useEffect(() => { if (consent && !consentDialog.current?.open) consentDialog.current?.showModal() }, [consent])
  useEffect(() => { if (confirm && !confirmDialog.current?.open) confirmDialog.current?.showModal() }, [confirm])

  const installationId = view?.installation ?? null
  const installation = view?.installations.find(item => item.installationId === installationId)
  const profiles = view?.profiles
  const supported = Boolean(profiles?.supported)
  // The profile Play uses: the selection on supported installations, else Default.
  const profile: ProfileView | undefined = profiles?.profiles.find(item => item.id === profiles.selected)
    ?? profiles?.profiles.find(item => item.id === 'default') ?? profiles?.profiles[0]
  const locked = pending || running
  const library = view?.library ?? []
  const nameOf = (id: string) => library.find(mod => mod.id === id)?.name ?? profile?.mods.find(mod => mod.id === id)?.name ?? id

  const act = (action: () => Promise<unknown>, label?: string) => run(async () => {
    await action()
    await load(installationId)
  }, label)
  const edit = (change: Edit, label?: string) => {
    if (!installationId) return Promise.resolve()
    return act(() => modsApi.edit(installationId, change), label)
  }
  const remove = (mod: ProfileModView) => {
    if (!profile) return
    const others = leftOver({ profile, library }, mod.id)
    void edit({ action: 'removeMod', profile: profile.id, modId: mod.id }, 'Removed').then(() => setLeft(others.length ? { name: mod.name, mods: others } : null))
  }
  const ask = (next: Confirm) => setConfirm(next)
  const closeConfirm = () => { confirmDialog.current?.close(); setConfirm(null) }
  const closeConsent = () => { consentDialog.current?.close(); setConsent(null) }

  const startPreview = (kind: SourceKind, path: string) => run(async () => {
    if (!path.startsWith('/')) throw new Error('Choose a folder or archive with an absolute path.')
    setInstalled(null)
    setPreview({ path, data: await modsApi.preview(path, kind) })
  })
  const choose = async (kind: SourceKind) => {
    const path = await pickPath({ kind: kind === 'folder' ? 'directory' : 'archive', title: kind === 'folder' ? 'Choose a mod folder' : 'Choose a mod archive' })
    if (path) await startPreview(kind, path)
  }
  const install = (id: string | null, allowCode: boolean) => preview && act(async () => {
    const result = await modsApi.install({
      path: preview.path, kind: preview.data.source.kind, digest: preview.data.digest, id, installation: installationId, allowCode,
    })
    setPreview(null)
    setInstalled(result)
  })
  const openConsent = (digest: string, name: string) => installationId && run(async () => {
    setConsent({ digest, name, request: await modsApi.consentRequest(installationId, digest) })
  })

  const native = isNative(installation?.availability)
  const settingsOf = (mod: ProfileModView | undefined): ReactNode => installationId && profile && mod?.settings.length
    ? mod.settings.map((path, index) => <span key={path}>{index > 0 && ', '}<button type="button" className="link" title={path}
        onClick={() => void modsApi.openSettings(installationId, profile.id, mod.id, path).catch(error => say(String(error)))}>
        {native ? 'its own folder' : path.replace(/\/$/, '').split('/').pop()}</button></span>)
    : null

  const tab = chosen ?? (!view || !supported || profile?.mods.length ? 'Installed' : 'Browse')
  /** Whether there can be updates: Play has mods from the list. */
  const follows = Boolean(profile?.mods.some(mod => library.some(({ versions }) => versions.some(version => version.digest === mod.digest && version.source.asset))))
  const listed = useModList(view ? installationId : undefined, Boolean(view) && (tab === 'Browse' || follows))
  const updates = useModUpdates(follows ? installationId : null, view, listed.list)
  const cards = new Map(listed.list?.mods.map(card => [card.id, card]) ?? [])
  const has = (card: Pick<CatalogueCard, 'id' | 'version'>) =>
    updates.some(update => update.offer.id === card.id) ? 'older' : presence({ profile, library }, card)

  if (!view) return <Page title="Mods">
    {loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading the mod library…" />}
  </Page>

  const inProfile = new Map(profile?.mods.map(mod => [mod.id, mod]) ?? [])
  const addable = library.flatMap(mod => mod.versions.map(version => ({ mod, version })))
    .filter(({ mod }) => !inProfile.has(mod.id))
  // That a mod says nothing about this runtime stands under its name.
  const attention = profile?.plan.issues.filter(issue => issue.kind !== 'capabilityUnavailable' && issue.kind !== 'unknownCompatibility') ?? []
  const enabled = profile?.mods.filter(mod => mod.enabled).length ?? 0
  const withLine = (then: (line: string) => void) => {
    if (installationId) void run(async () => then(await modsApi.share(installationId)))
  }
  /** On, and not from the list. */
  const ownMods = profile?.mods.filter(mod => mod.enabled && !library.some(({ versions }) => versions.some(version => version.digest === mod.digest && version.source.asset))) ?? []
  const contract = installation?.availability.state === 'available' ? installation.availability.contract : null
  const declared = contract?.mechanism === 'runtime-declared'
  const others = view.installations.filter(item => item.installationId !== installationId && item.supported)
  const state = !supported ? 'Organize only' : !enabled ? 'No mods enabled' : profile?.plan.deployable ? 'Ready for Play' : 'Needs attention'

  if (details) {
    const card = cards.get(details.id)
    return <ModDetails key={details.id} id={details.id} card={card} installation={installationId} powers={powers(installation?.availability)} installs={installs} say={say}
      presence={card ? has(card) : 'none'} installed={inProfile.get(details.id)}
      goBack={() => { if (profile) void edit({ action: 'goBack', profile: profile.id, modId: details.id }, 'Went back. It stays on that version until you update it.') }}
      hold={locked => { if (profile) void edit({ action: 'setLocked', profile: profile.id, modId: details.id, locked }, locked ? 'It stays on this version' : 'Updates are offered again') }}
      settings={settingsOf(inProfile.get(details.id))}
      locked={running ? 'Mods cannot change while the game runs.' : view.problem ? 'Mod profiles cannot be read, so nothing can be installed.' : !installationId ? 'Set up a runtime first.' : false}
      back={{ label: details.from === 'Browse' ? 'Back to all mods' : 'Back to your mods', open: () => setDetails(null) }}
      manage={() => { setChosen('Installed'); setDetails(null) }} />
  }
  const tabs = <div className="tabs" role="group" aria-label="Mods">
    {(['Installed', 'Browse'] as const).map(name => <button key={name} type="button" aria-pressed={tab === name}
      onClick={() => { place.current = null; setChosen(name) }}>{name}{name === 'Installed' && profile?.mods.length ? `, ${profile.mods.length}` : ''}</button>)}
  </div>
  if (tab === 'Browse') return <Page key="browse" title="Mods" tabs={tabs} layout="wide" actions={listed.list?.mods.length ? <SearchField filter={filter} change={setFilter} /> : undefined}>
    <Browse mods={listed} filter={filter} change={setFilter} presence={has} installing={installs.installing?.id ?? null} place={place}
      open={id => setDetails({ id, from: 'Browse' })} />
  </Page>

  return <Page key="installed" title="Mods" tabs={tabs} actions={<>
    <Menu label="Add a mod" variant="secondary" disabled={locked} actions={[
      { label: 'From an archive…', icon: <FileArchive />, note: 'A .zip, .tar.gz or .tgz you downloaded.', onSelect: () => void choose('archive') },
      { label: 'From a folder…', icon: <FolderOpen />, note: 'A mod that is unpacked already.', onSelect: () => void choose('folder') },
      supported && { label: 'From a shared list…', icon: <ListPlus />, note: 'A line of text that somebody sent you.', onSelect: () => { setShared(null); setAdding({ given: null }) } },
    ]}><Plus /> Add a mod</Menu>
  </>}>
    {running && <Notice>A session is running. Mod changes wait until it ends; the running session is not affected.</Notice>}
    {view.problem && <Notice error>Mod profiles cannot be read: {view.problem} Profiles cannot be changed until the file is repaired or restored from a migration backup. The library and vanilla play are unaffected.</Notice>}
    {installation && !installation.supported && installation.availability.state !== 'available' &&
      <Notice>{unavailableTitle(installation.availability)}. {installation.availability.reason} You can still install and organize mods; Play starts without them.</Notice>}
    {!view.installations.length && <Notice>No runtime installation was found. Mods you import stay in the library until a runtime is set up.</Notice>}
    {installed && (installed.enabled
      ? <Notice>{installed.name} is installed and enabled{installed.profile && installed.profile !== 'Default' ? ` in ${installed.profile}` : ''}. Play loads it next time.</Notice>
      : installed.profile
        ? <Notice error>{installed.name} is installed but stays disabled: {installed.issues.map(issue => issueText(issue, nameOf)).join(' ')}</Notice>
        : <Notice>{installed.name} was added to the library.</Notice>)}

    {installs.installing ? <div className="question" role="group" aria-label={installingText(installs.installing)}>
      <strong>{installingText(installs.installing)}</strong>
      <InstallState progress={installs.progress} onCancel={installs.cancel} />
    </div> : updates.length > 0 && <Updates updates={updates} profile={profile} locked={locked} update={installs.updateAll} look={id => setDetails({ id, from: 'Installed' })} />}
    {left && <div className="question" role="group" aria-label="Not needed any more">
      <strong>Nothing else needs {left.mods.map(mod => mod.name).join(' and ')}</strong>
      <p>{left.mods.length === 1 ? 'It was' : 'They were'} only there for {left.name}.</p>
      <div className="actions">
        <Button variant="secondary" disabled={locked} onClick={() => {
          const { mods } = left
          setLeft(null)
          void act(async () => { for (const mod of mods) await modsApi.edit(installationId!, { action: 'removeMod', profile: profile!.id, modId: mod.id }) }, 'Removed')
        }}>Remove {left.mods.length === 1 ? 'it' : 'them'} too</Button>
        <Button variant="quiet" onClick={() => setLeft(null)}>Keep</Button>
      </div>
    </div>}

    {shared && <ShareSet key={shared} line={shared} own={ownMods.map(mod => mod.name)} close={() => setShared(null)} />}
    {adding && installation && <AddSet key={adding.given ?? ''} given={adding.given} targets={adding.given ? others : [installation]} disabled={locked || Boolean(view.problem)}
      installs={installs} close={() => setAdding(null)} />}
    {preview && <ImportPreviewPanel key={preview.data.digest} preview={preview.data} disabled={locked || Boolean(view.problem)}
      target={installation ? `${installation.name}` : null} powers={powers(installation?.availability)} onCancel={() => setPreview(null)}
      onInstall={(id, allowCode) => void install(id, allowCode)} />}

    {installation && profiles && <Section title="Your mods"
      aside={state === 'Ready for Play' ? <State tone="good">{state}</State> : state === 'Needs attention' ? <State tone="warn">{state}</State> : <p>{state}</p>}>
      <p className="text">{profiles.profiles.length > 1 && profile ? `Profile ${profile.name}, for` : 'For'} {withVersion(installation.name, installation.version)}.{supported && ` Play loads the ones that are on, with their own saves${declared ? ' and settings' : ''}.`}</p>
      <div className="rows">
        {profile?.mods.map(mod => <ModLine key={mod.id} mod={mod} card={cards.get(mod.id)} settings={settingsOf(mod)} native={native}
          open={cards.has(mod.id) && has(cards.get(mod.id)!) !== 'own' ? () => setDetails({ id: mod.id, from: 'Installed' }) : undefined}>
          <span className="actions">
            {updates.filter(update => update.offer.id === mod.id).map(update => <Button key={mod.id} size="sm" variant="secondary" disabled={locked || installs.installing !== null}
              aria-label={`${update.plain ? 'Update' : 'Look at the update of'} ${mod.name}`} title={`To ${update.offer.steps.at(-1)?.version}`}
              onClick={() => { if (update.plain) void installs.install(update.offer); else setDetails({ id: mod.id, from: 'Installed' }) }}>Update{!update.plain && '…'}</Button>)}
            {mod.newer && <Button size="sm" variant="secondary" disabled={locked} aria-label={`Update ${mod.name}`}
              onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: mod.newer! }, 'Updated; allow its code again')}>Update</Button>}
            {mod.consent && mod.consent !== 'notRequired' && <Button size="sm" variant={mod.consent === 'granted' ? 'quiet' : 'secondary'} disabled={locked}
              aria-label={`${consentLabel[mod.consent]}: ${mod.name}`} title={mod.consent === 'granted' ? 'It may run its code. Look at it or withdraw that.' : undefined} onClick={() => void openConsent(mod.digest, mod.name)}>
              {mod.consent === 'granted' ? <ShieldCheck /> : <><ShieldAlert /> {consentLabel[mod.consent]}</>}
            </Button>}
            <Toggle checked={mod.enabled} disabled={locked} aria-label={`Enable ${mod.name}`}
              onChange={event => void edit({ action: 'setEnabled', profile: profile.id, modId: mod.id, enabled: event.target.checked })} />
            <Button size="sm" variant="quiet" disabled={locked} aria-label={`Remove ${mod.name}`}
              onClick={() => remove(mod)}><Trash2 /></Button>
          </span>
        </ModLine>)}
      </div>
      {!profile?.mods.length && <div className="empty"><strong>No mods installed</strong>
        <p>Find some under Browse, or add one you have as an archive or a folder. You see what it contains before anything is copied.</p>
        <Button variant="secondary" onClick={() => setChosen('Browse')}>Browse mods</Button>
      </div>}
      {enabled > 0 && <div className="actions">
        <Button size="sm" variant="quiet" onClick={() => withLine(line => { setAdding(null); setShared(line) })}><Share2 /> Share these mods</Button>
        {others.length > 0 && <Button size="sm" variant="quiet" disabled={locked} onClick={() => withLine(given => { setShared(null); setAdding({ given }) })}>
          <ArrowRightLeft /> Use them on another runtime</Button>}
      </div>}
    </Section>}

    {profile && attention.length > 0 && <Section title="Needs attention" aside={
      <State tone={profile.plan.deployable ? 'good' : 'warn'}>{profile.plan.deployable ? 'Nothing blocks Play' : 'Blocks modded Play'}</State>}>
      <div className="rows">
        {attention.map((issue, index) => <Row key={`${issue.kind}-${index}`} title={issue.blocking ? 'Must be fixed' : issue.kind === 'fileCollision' ? 'Resolved' : 'Note'} description={issueText(issue, nameOf)}>
          {issue.kind === 'fileCollision'
            ? <Select label={`Winner for ${issue.path}`} value={issue.winner ?? ''} placeholder="Choose a mod" disabled={locked}
                onChange={winner => void edit({ action: 'resolve', profile: profile.id, path: issue.path, winner })}
                options={issue.mods.map(id => ({ value: id, label: nameOf(id) }))} />
            : issue.kind === 'consentRequired' &&
              <Button size="sm" variant="secondary" disabled={locked} onClick={() => void openConsent(issue.digest, nameOf(issue.id))}>Review code</Button>}
        </Row>)}
      </div>
    </Section>}

    {installation && profiles && <Section label="Mod profiles"><More open={profiles.profiles.length > 1} summary={<>Mod profiles <span>{profile?.name}</span></>}>
      <p className="text">Each profile is its own set of mods with its own saves. Play with mods uses the profile chosen here; the saves you play without mods are never touched.</p>
      <div className="rows">
        {profiles.profiles.length > 0 && profile && <>
          <Row title="Play uses" description={supported ? 'The profile Play loads when mods are on.' : 'This runtime cannot load mods; profiles only organize them.'}>
            <Select label="Mod profile" value={profile.id} disabled={locked || !supported}
              onChange={profile => void edit({ action: 'select', profile }, 'Play uses this profile')}
              options={profiles.profiles.map(item => ({ value: item.id, label: item.name }))} />
          </Row>
          <Row title={`Rename or delete ${profile.name}`} description={`Created ${formatDate(profile.created)}, ${enabled} of ${profile.mods.length} enabled`}>
            <span className="actions">
              <input className="text-input" aria-label="Profile name" placeholder={profile.name} value={rename} onChange={event => setRename(event.target.value)} />
              <Button size="sm" variant="secondary" disabled={locked || !rename.trim()} onClick={() => void edit({ action: 'renameProfile', profile: profile.id, name: rename.trim() }, 'Profile renamed').then(() => setRename(''))}>Rename</Button>
              <Button size="sm" variant="secondary" disabled={locked} aria-label={`Delete profile ${profile.name}`} onClick={() => ask({
                title: `Delete ${profile.name}?`,
                body: <>The profile and its prepared copy are deleted. Library mods, code consent and saves stay.</>,
                label: 'Delete profile', danger: true, action: () => modsApi.edit(installation.installationId, { action: 'deleteProfile', profile: profile.id }), done: 'Profile deleted',
              })}><Trash2 /></Button>
            </span>
          </Row>
        </>}
        <Row title="New profile" description="Starts empty. Choose it above to play with it.">
          <span className="actions">
            <input className="text-input" aria-label="New profile name" placeholder="Profile name" value={newProfile} onChange={event => setNewProfile(event.target.value)} />
            <Button size="sm" variant="secondary" disabled={locked || !slug(newProfile) || slug(newProfile) === 'vanilla'} onClick={() => void edit(
              { action: 'createProfile', profile: slug(newProfile), name: newProfile.trim() }, 'Profile created',
            ).then(() => setNewProfile(''))}><Plus /> Create</Button>
          </span>
        </Row>
      </div>
    </More></Section>}

    <Section label="Advanced"><More summary="Advanced">
      {integrity && (integrity.length
        ? <Notice error>{integrity.length} library version{integrity.length === 1 ? ' was' : 's were'} modified on disk: {integrity.map(item => `${nameOf(item.id)} (${short(item.digest)})`).join(', ')}. They cannot be allowed to run or loaded. Remove them and install them again.</Notice>
        : <Notice>Every library version matches what was imported.</Notice>)}
      <div className="rows">
        {view.installations.length > 1 && <Row title="Installation" description="Profiles and code consent belong to one installation. Nothing is shared or copied between installations.">
          <Select label="Installation" value={installationId ?? ''} onChange={id => void load(id).catch(error => setLoadError(String(error)))}
            options={view.installations.map(item => ({ value: item.installationId, label: withVersion(item.name, item.version),
              note: [item.active && 'In use', !item.supported && 'Cannot load mods'].filter(Boolean).join(', ') }))} />
        </Row>}
        {profile && addable.length > 0 && <Row title="Add from the library" description="Mods already in the library, added disabled.">
          <AddFromLibrary addable={addable} disabled={locked} onAdd={digest => void edit({ action: 'addMod', profile: profile.id, digest }, 'Added')} />
        </Row>}
        {profile && <Row title="Load order" description={profile.plan.loadOrder.length
          ? profile.plan.loadOrder.map((entry, index) => `${index + 1}. ${entry.file}${entry.loadedBy ? ` (loaded by ${entry.loadedBy})` : ''}`).join(', ')
          : 'No plugins are enabled.'}>
          <div className="value">By file name</div>
        </Row>}
        {profile && <Row title="Prepared copy" description={profile.deploymentProblem ?? (profile.deployment
          ? `${profile.deployment.current.files} files, ${formatDate(profile.deployment.current.created)}. Rebuilt automatically when the enabled mods change.`
          : 'Built automatically before the first Play with mods.')}>
          <div className="value">{profile.deploymentProblem ? 'Rebuilt on next Play' : profile.deployment ? 'Ready' : 'Not yet'}</div>
        </Row>}
        <Row title="Verify library" description="Re-reads every mod in the library and reports changed files.">
          <Button size="sm" variant="secondary" disabled={locked || !library.length} onClick={() => void run(async () => { setIntegrity(await modsApi.verifyLibrary()) })}><RefreshCw /> Verify</Button>
        </Row>
      </div>
      <Library library={library} profile={profile} inProfile={inProfile} locked={locked} edit={edit} ask={ask} />
      {view.detached.length > 0 && <Detached view={view} installation={installation} installationId={installationId} locked={locked} ask={ask} />}
    </More></Section>

    <dialog ref={confirmDialog} className="dialog" onClose={() => setConfirm(null)}>
      {confirm && <>
        <h2>{confirm.title}</h2>
        <p>{confirm.body}</p>
        <div className="actions">
          <Button variant="quiet" onClick={closeConfirm} autoFocus>Cancel</Button>
          <Button variant={confirm.danger ? 'danger' : 'primary'} disabled={locked} onClick={() => {
            const chosen = confirm
            closeConfirm()
            void act(chosen.action, chosen.done)
          }}>{confirm.label}</Button>
        </div>
      </>}
    </dialog>

    <dialog ref={consentDialog} className="dialog" onClose={() => setConsent(null)} aria-label="Allow native code">
      {consent && installation && <>
        <h2>Allow {consent.name} to run?</h2>
        <p>This version contains native code that {supported ? `the runtime loads into the game. It ${powers(installation.availability)}.` : 'a runtime would load into the game process. This installation cannot load mods, so nothing runs now; your choice is kept for this exact version.'} Pierhead does not review mods.</p>
        <ul className="files" aria-label="Code files">
          {consent.request.subject.codeFiles.map(file => <li key={file.path}>
            <span className="mono">{file.path}</span>
            <span className="mono">{file.machine === 0x8664 ? 'x64' : 'unknown machine'}, {file.sha256.slice(0, 16)}</span>
          </li>)}
        </ul>
        {consent.request.subject.declared
          ? <p>Declared by the mod, not verified: {consent.request.subject.declared.name}{consent.request.subject.declared.version ? ` ${consent.request.subject.declared.version}` : ''}{consent.request.subject.declared.authors.length ? ` by ${consent.request.subject.declared.authors.join(', ')}` : ''}{consent.request.subject.declared.homepage ? `, ${consent.request.subject.declared.homepage}` : ''}.</p>
          : <p>This mod has no vi-mod.json, so its author and version are unknown.</p>}
        {consent.request.state === 'changedSinceConsent' && <Notice>You allowed a different version or different details of this mod before. That choice does not carry over.</Notice>}
        <p className="mono" title={consent.request.identity}>Version {consent.request.subject.digest}</p>
        <p>Your choice applies to this exact version and this installation only. Any change to its files or declared details asks again.</p>
        <div className="actions">
          {consent.request.state === 'granted' && <Button variant="danger" disabled={locked} onClick={() => {
            const chosen = consent
            closeConsent()
            void act(() => modsApi.revokeConsent(installation.installationId, chosen.request.subject.modId), 'Consent withdrawn')
          }}>Withdraw consent</Button>}
          <Button variant="quiet" onClick={closeConsent} autoFocus>Cancel</Button>
          {consent.request.state !== 'granted' && <Button disabled={locked} onClick={() => {
            const chosen = consent
            closeConsent()
            void act(() => modsApi.grantConsent(installation.installationId, chosen.digest, chosen.request.identity), 'Allowed for this version')
          }}>Allow this version</Button>}
        </div>
      </>}
    </dialog>
  </Page>
}

/** A mod in the profile. One from the list leads to its page. */
function ModLine({ mod, card, settings, native, open, children }: { mod: ProfileModView; card?: CatalogueCard; settings: ReactNode; native: boolean; open?: () => void; children: ReactNode }) {
  const name = withVersion(mod.name, mod.version)
  const notes = [
    !mod.missing && mod.declaration && mod.declaration !== 'thisRelease' && declarationLabel[mod.declaration],
    mod.locked && 'Stays on this version',
    settings && <>{native ? 'Files' : 'Settings'} in {settings}</>,
  ].filter(Boolean)
  return <div className="row mod-line">
    <ModPicture mod={open && card ? card : { id: mod.id, list: native ? 'native' : 'windows', pictures: 0, icon: null, categories: [] }} />
    <div>{open ? <button type="button" className="mod-name" title={mod.plugins.join(', ')} onClick={open}>{name}</button> : <strong>{name}</strong>}
      <p>{mod.missing ? `Missing from the library (${short(mod.digest)})` : open && card ? card.summary : mod.plugins.join(', ') || 'No plugins'}</p>
      {notes.length > 0 && <p>{notes.map((note, index) => <Fragment key={index}>{index > 0 && ', '}{note}</Fragment>)}</p>}</div>
    {children}
  </div>
}

/** What is newer than what Play loads, and everything to do about it. */
function Updates({ updates, profile, locked, update, look }: {
  updates: Update[]; profile: ProfileView | undefined; locked: boolean; update: (updates: Update[]) => Promise<void>; look: (id: string) => void
}) {
  const plain = updates.filter(update => update.plain)
  const versioned = ({ offer }: Update) => `${offer.name} ${offer.steps.at(-1)?.version ?? ''}`
  return <section className="section question" aria-label="Updates">
    <div className="section-title"><h2>{updates.length} update{updates.length === 1 ? '' : 's'}</h2>
      {plain.length > 0 && <Button disabled={locked} onClick={() => void update(plain)}>{updates.length === 1 ? 'Update' : plain.length === updates.length ? 'Update all' : `Update ${plain.length} mod${plain.length === 1 ? '' : 's'}`}</Button>}
    </div>
    {plain.length > 0 && <p>{listing(plain.map(versioned))}. Settings and saves stay, and each mod can go back to the version before.</p>}
    {updates.filter(update => !update.plain).map(update => <p key={update.offer.id}>{versioned(update)} needs a look first. {newAbout(update, profile).join(' ')} <button type="button" className="link" onClick={() => look(update.offer.id)}>Look at {update.offer.name}</button></p>)}
    <UpdateNotes updates={updates} />
  </section>
}

type Addable = { mod: LibraryModView; version: VersionView }

function AddFromLibrary({ addable, disabled, onAdd }: { addable: Addable[]; disabled: boolean; onAdd: (digest: string) => void }) {
  const [digest, setDigest] = useState('')
  return <span className="actions">
    <Select label="Mod to add" value={digest} placeholder="Choose a mod" onChange={setDigest}
      options={addable.map(({ mod, version }) => ({ value: version.digest, label: withVersion(mod.name, version.version), note: <span className="mono">{short(version.digest)}</span> }))} />
    <Button size="sm" variant="secondary" disabled={disabled || !digest} onClick={() => { onAdd(digest); setDigest('') }}><Plus /> Add</Button>
  </span>
}

function Library({ library, profile, inProfile, locked, edit, ask }: {
  library: LibraryModView[]; profile: ProfileView | undefined; inProfile: Map<string, ProfileModView>; locked: boolean
  edit: (change: Edit, label?: string) => Promise<void>; ask: (confirm: Confirm) => void
}) {
  return <Section title="Library" aside={<p>{library.length} mod{library.length === 1 ? '' : 's'}</p>}>
    {!library.length && <Empty title="No mods imported">Installed mods stay in the launcher's library until you remove them.</Empty>}
    {library.map(mod => <More key={mod.id} summary={<><strong>{mod.name}</strong> <span>{mod.versions.length} version{mod.versions.length === 1 ? '' : 's'}, {mod.id}</span></>}>
      <div className="rows">
        {mod.versions.map((version, index) => {
          const used = version.usedBy.length > 0 || version.deployed
          const current = inProfile.get(mod.id)
          return <Row key={version.digest} title={`${version.version ?? 'No version label'}${index === 0 ? ', newest' : ''}`}
            description={`${formatBytes(version.totalBytes)}, ${version.plugins.length} plugin${version.plugins.length === 1 ? '' : 's'}, ${version.dataFiles} data file${version.dataFiles === 1 ? '' : 's'}, from ${version.source.kind} ${version.source.name}, ${formatDate(version.importedAt)}, ${short(version.digest)}${version.usedBy.length ? `, used by ${version.usedBy.map(use => `${use.profile}${use.detached ? ' (missing installation)' : ''}`).join(', ')}` : ''}`}>
            <span className="actions">
              {profile && current && current.digest !== version.digest && <Button size="sm" variant="secondary" disabled={locked}
                onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: version.digest }, 'Version changed; allow its code again')}>Use this version</Button>}
              <Button size="sm" variant="quiet" disabled={locked || used} aria-label={`Uninstall ${mod.name} ${version.version ?? short(version.digest)}`}
                title={used ? 'Remove it from every profile first.' : 'Remove this version from the library'}
                onClick={() => ask({
                  title: `Uninstall ${mod.name}${version.version ? ` ${version.version}` : ''}?`,
                  body: <>This version's files are deleted from the launcher's library. The original folder or archive is not touched.</>,
                  label: 'Uninstall', danger: true, action: () => modsApi.removeVersion(version.digest), done: 'Removed from the library',
                })}><Trash2 /></Button>
            </span>
          </Row>
        })}
      </div>
    </More>)}
  </Section>
}

function Detached({ view, installation, installationId, locked, ask }: {
  view: ModsView; installation: InstallationView | undefined; installationId: string | null; locked: boolean; ask: (confirm: Confirm) => void
}) {
  return <Section title="Profiles of missing installations" label="Detached profiles" aside={<p>{view.detached.length}</p>}>
    <p className="text">These installations are no longer found. Their profiles are kept unchanged and never deleted automatically. If the runtime only moved, choose where it is now on the Runtimes page and its profiles return. To forget an installation there, delete its profiles here first.</p>
    <div className="rows">
      {view.detached.map(item => <Row key={item.installationId} title={`${item.runtimeId}, ${item.profiles.join(', ')}`}
        description={`${item.root ? `${item.root}, ` : ''}${item.profiles.length} profile${item.profiles.length === 1 ? '' : 's'}, ${item.enabledMods} enabled mod${item.enabledMods === 1 ? '' : 's'}, ${item.consents} code consent${item.consents === 1 ? '' : 's'}, ${item.installationId}`}>
        <span className="actions">
          {installationId && <Button size="sm" variant="secondary" disabled={locked || (installation?.profiles ?? 0) > 0}
            title={(installation?.profiles ?? 0) > 0 ? 'The selected installation already has profiles; nothing is merged.' : undefined}
            onClick={() => ask({
              title: `Move these profiles to ${installation?.name ?? 'this installation'}?`,
              body: <>Every mod in them is disabled and all code consent is cleared, because this is a different installation. Review and enable the mods again afterwards.</>,
              label: 'Move profiles', action: () => modsApi.adopt(item.installationId, installationId).then(() => undefined), done: 'Profiles moved; mods are disabled',
            })}>Move here</Button>}
          <Button size="sm" variant="secondary" disabled={locked} aria-label={`Delete profiles of ${item.installationId}`} onClick={() => ask({
            title: 'Delete these profiles?',
            body: <>The profiles and code consent kept for {item.installationId} are deleted. Library mods stay.</>,
            label: 'Delete profiles', danger: true, action: () => modsApi.forgetDetached(item.installationId), done: 'Profiles deleted',
          })}><Trash2 /></Button>
        </span>
      </Row>)}
    </div>
  </Section>
}
