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
import { listing, locale, plural, rich, said, t } from '@/lib/language'
import {
  isNative,
  declarationLabel, issueText, leftOver, modsApi, newAbout, powers, presence, problemText, type Availability, type CatalogueCard, type ConsentRequest, type ConsentState, type Edit, type Filter, type Installed,
  type InstallationView, type IntegrityProblem, type LibraryModView, type ModsView, type PreviewView, type ProfileModView, type ProfileView, type SourceKind, type Update, type VersionView,
} from '@/lib/mods'

const consentLabel: Record<ConsentState, string> = {
  notRequired: t('No native code'),
  granted: t('Code allowed'),
  required: t('Review code'),
  changedSinceConsent: t('Changed, review again'),
}

const unavailableTitle = (availability: Availability) => {
  switch (availability.state) {
    case 'loaderDisabled': return t('Mods are switched off for this runtime')
    case 'noLoader': return t('This runtime cannot load mods')
    case 'unknown': return t('Mod support for this runtime is unknown')
    case 'unavailable': return t('Mod loading for this runtime is not verified')
    case 'available': return t('Mods are supported')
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
  return <section ref={panel} className="section question" aria-label={t('Import preview')}>
    <div className="section-title"><h2>{title}</h2>
      {(blocked || preview.existing) && <State tone={blocked ? 'bad' : 'good'}>{blocked ? t('Cannot install') : t('Already in library')}</State>}
    </div>
    <p>{[plural(preview.files.length, '{count} file', '{count} files'), formatBytes(preview.totalBytes), Boolean(preview.manifest?.authors.length) && t('by {author}', { author: preview.manifest?.authors.join(', ') })].filter(Boolean).join(', ')}</p>
    {preview.otherVersions.length > 0 && <Notice>{t('This replaces the version of {mod} your mods use.', { mod: id })}</Notice>}
    {blocked && <ul className="files" aria-label={t('Import problems')}>
      {preview.problems.map((problem, index) => <li key={index}>{problemText(problem)}</li>)}
    </ul>}
    {needsConsent && <label className="check">
      <input type="checkbox" checked={allowCode} disabled={disabled} onChange={event => setAllowCode(event.target.checked)} />
      <span><strong>{t('Let this mod run code in the game')}</strong>
        <small>{plural(code.length, '{files} is a program.', '{files} are programs.', { files: code.map(file => file.path).join(', ') })} {powers} {t('Pierhead does not check what mods do.')}</small></span>
    </label>}
    <More open={!blocked && !validId(id)} summary={t('Details')}>
      <div className="rows">
        <Row title={preview.source.kind === 'archive' ? t('Archive') : t('Folder')} description={preview.packageRoot ? t('{name}, uses the folder {folder}', { name: preview.source.name, folder: preview.packageRoot }) : preview.source.name}>
          <span className="mono" title={preview.digest}>{short(preview.digest)}</span>
        </Row>
        {preview.idEditable && <Row title={t('Mod id')} description={t('The name the mod is stored under.')}>
          <input className="text-input" aria-label={t('Mod id')} value={id} onChange={event => setId(event.target.value)} />
        </Row>}
        {preview.manifest?.description && <Row title={t('Description')} description={t('{description} (declared by the mod)', { description: preview.manifest.description })} />}
      </div>
      {!blocked && !validId(id) && <Notice error>{t('A mod id may only contain letters, digits, - and _.')}</Notice>}
      <ul className="files" aria-label={t('Files')}>
        {preview.files.slice(0, SHOWN).map(file => <li key={file.path}><span className="mono">{file.path}</span><span>{fileClass(file.class)}, {formatBytes(file.size)}</span></li>)}
        {preview.files.length > SHOWN && <li>{t('And {number} more', { number: (preview.files.length - SHOWN).toLocaleString(locale()) })}</li>}
      </ul>
    </More>
    <div className="actions">
      <Button disabled={!importable || disabled || (needsConsent && !allowCode)} onClick={() => onInstall(preview.idEditable ? id : null, allowCode)}>{target ? t('Install') : t('Import to library')}</Button>
      <Button variant="quiet" onClick={onCancel}>{t('Cancel')}</Button>
    </div>
  </section>
}

const fileClass = (value: string) => ({
  nativePlugin: t('Plugin (runs code)'), nestedLibrary: t('Library (runs code)'), data: t('Data'), manifest: t('Manifest'),
  installer: t('Installer (rejected)'), protectedName: t('Protected name (rejected)'), shaderReplacement: t('Shader (rejected)'), gameArchive: t('Game archive (rejected)'),
} as Record<string, string>)[value] ?? value

/** What a mod says about itself. */
const declaredText = ({ name, version, authors, homepage }: { name: string; version?: string | null; authors: string[]; homepage?: string | null }) => [
  authors.length ? t('{mod} by {author}', { mod: withVersion(name, version), author: authors.join(', ') }) : withVersion(name, version), homepage,
].filter(Boolean).join(', ')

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
    void edit({ action: 'removeMod', profile: profile.id, modId: mod.id }, t('Removed')).then(() => setLeft(others.length ? { name: mod.name, mods: others } : null))
  }
  const ask = (next: Confirm) => setConfirm(next)
  const closeConfirm = () => { confirmDialog.current?.close(); setConfirm(null) }
  const scripts = consent?.request.subject.codeFiles.some(file => file.path.endsWith('.luau'))
  const closeConsent = () => { consentDialog.current?.close(); setConsent(null) }

  const startPreview = (kind: SourceKind, path: string) => run(async () => {
    if (!path.startsWith('/')) throw new Error(t('Choose a folder or archive with an absolute path.'))
    setInstalled(null)
    setPreview({ path, data: await modsApi.preview(path, kind) })
  })
  const choose = async (kind: SourceKind) => {
    const path = await pickPath({ kind: kind === 'folder' ? 'directory' : 'archive', title: kind === 'folder' ? t('Choose a mod folder') : t('Choose a mod archive') })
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
        {native ? t('its own folder') : path.replace(/\/$/, '').split('/').pop()}</button></span>)
    : null

  const tab = chosen ?? (!view || !supported || profile?.mods.length ? 'Installed' : 'Browse')
  /** Whether there can be updates: Play has mods from the list. */
  const follows = Boolean(profile?.mods.some(mod => library.some(({ versions }) => versions.some(version => version.digest === mod.digest && version.source.asset))))
  const listed = useModList(view ? installationId : undefined, Boolean(view) && (tab === 'Browse' || follows))
  const updates = useModUpdates(follows ? installationId : null, view, listed.list)
  const cards = new Map(listed.list?.mods.map(card => [card.id, card]) ?? [])
  const has = (card: Pick<CatalogueCard, 'id' | 'version'>) =>
    updates.some(update => update.offer.id === card.id) ? 'older' : presence({ profile, library }, card)

  if (!view) return <Page title={t('Mods')}>
    {loadError ? <Notice error>{loadError}</Notice> : <Empty title={t('Reading the mod library…')} />}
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
  const state = !supported ? <p>{t('Organize only')}</p> : !enabled ? <p>{t('No mods enabled')}</p>
    : profile?.plan.deployable ? <State tone="good">{t('Ready for Play')}</State> : <State tone="warn">{t('Needs attention')}</State>

  if (details) {
    const card = cards.get(details.id)
    return <ModDetails key={details.id} id={details.id} card={card} installation={installationId} powers={powers(installation?.availability)} installs={installs} say={say}
      presence={card ? has(card) : 'none'} installed={inProfile.get(details.id)}
      goBack={() => { if (profile) void edit({ action: 'goBack', profile: profile.id, modId: details.id }, t('Went back. It stays on that version until you update it.')) }}
      hold={locked => { if (profile) void edit({ action: 'setLocked', profile: profile.id, modId: details.id, locked }, locked ? t('It stays on this version') : t('Updates are offered again')) }}
      settings={settingsOf(inProfile.get(details.id))}
      locked={running ? t('Mods cannot change while the game runs.') : view.problem ? t('Mod profiles cannot be read, so nothing can be installed.') : !installationId ? t('Set up a runtime first.') : false}
      back={{ label: details.from === 'Browse' ? t('Back to all mods') : t('Back to your mods'), open: () => setDetails(null) }}
      manage={() => { setChosen('Installed'); setDetails(null) }} />
  }
  const tabs = <div className="tabs" role="group" aria-label={t('Mods')}>
    {(['Installed', 'Browse'] as const).map(name => <button key={name} type="button" aria-pressed={tab === name}
      onClick={() => { place.current = null; setChosen(name) }}>{name === 'Installed' ? t('Installed') : t('Browse')}{name === 'Installed' && profile?.mods.length ? `, ${profile.mods.length}` : ''}</button>)}
  </div>
  if (tab === 'Browse') return <Page key="browse" title={t('Mods')} tabs={tabs} layout="wide" actions={listed.list?.mods.length ? <SearchField filter={filter} change={setFilter} /> : undefined}>
    <Browse mods={listed} filter={filter} change={setFilter} presence={has} installing={installs.installing?.id ?? null} place={place}
      open={id => setDetails({ id, from: 'Browse' })} />
  </Page>

  return <Page key="installed" title={t('Mods')} tabs={tabs} actions={<>
    <Menu label={t('Add a mod')} variant="secondary" disabled={locked} actions={[
      { label: t('From an archive…'), icon: <FileArchive />, note: t('A .zip, .tar.gz or .tgz you downloaded.'), onSelect: () => void choose('archive') },
      { label: t('From a folder…'), icon: <FolderOpen />, note: t('A mod that is unpacked already.'), onSelect: () => void choose('folder') },
      supported && { label: t('From a shared list…'), icon: <ListPlus />, note: t('A line of text that somebody sent you.'), onSelect: () => { setShared(null); setAdding({ given: null }) } },
    ]}><Plus /> {t('Add a mod')}</Menu>
  </>}>
    {running && <Notice>{t('A session is running. Mod changes wait until it ends; the running session is not affected.')}</Notice>}
    {view.problem && <Notice error>{`${t('Mod profiles cannot be read: {problem}', { problem: said(view.problem) })} ${t('Profiles cannot be changed until the file is repaired or restored from a migration backup. The library and vanilla play are unaffected.')}`}</Notice>}
    {installation && !installation.supported && installation.availability.state !== 'available' &&
      <Notice>{`${unavailableTitle(installation.availability)}. ${said(installation.availability.reason)} ${t('You can still install and organize mods; Play starts without them.')}`}</Notice>}
    {!view.installations.length && <Notice>{t('No runtime installation was found. Mods you import stay in the library until a runtime is set up.')}</Notice>}
    {installed && (installed.enabled
      ? <Notice>{installed.profile && installed.profile !== 'Default' ? t('{mod} is installed and enabled in {profile}. Play loads it next time.', { mod: installed.name, profile: installed.profile })
        : t('{mod} is installed and enabled. Play loads it next time.', { mod: installed.name })}</Notice>
      : installed.profile
        ? <Notice error>{t('{mod} is installed but stays disabled: {issues}', { mod: installed.name, issues: installed.issues.map(issue => issueText(issue, nameOf)).join(' ') })}</Notice>
        : <Notice>{t('{mod} was added to the library.', { mod: installed.name })}</Notice>)}

    {installs.installing ? <div className="question" role="group" aria-label={installingText(installs.installing)}>
      <strong>{installingText(installs.installing)}</strong>
      <InstallState progress={installs.progress} onCancel={installs.cancel} />
    </div> : updates.length > 0 && <Updates updates={updates} profile={profile} locked={locked} update={installs.updateAll} look={id => setDetails({ id, from: 'Installed' })} />}
    {left && <div className="question" role="group" aria-label={t('Not needed any more')}>
      <strong>{t('Nothing else needs {names}', { names: listing(left.mods.map(mod => mod.name)) })}</strong>
      <p>{plural(left.mods.length, 'It was only there for {mod}.', 'They were only there for {mod}.', { mod: left.name })}</p>
      <div className="actions">
        <Button variant="secondary" disabled={locked} onClick={() => {
          const { mods } = left
          setLeft(null)
          void act(async () => { for (const mod of mods) await modsApi.edit(installationId!, { action: 'removeMod', profile: profile!.id, modId: mod.id }) }, t('Removed'))
        }}>{plural(left.mods.length, 'Remove it too', 'Remove them too')}</Button>
        <Button variant="quiet" onClick={() => setLeft(null)}>{t('Keep')}</Button>
      </div>
    </div>}

    {shared && <ShareSet key={shared} line={shared} own={ownMods.map(mod => mod.name)} close={() => setShared(null)} />}
    {adding && installation && <AddSet key={adding.given ?? ''} given={adding.given} targets={adding.given ? others : [installation]} disabled={locked || Boolean(view.problem)}
      installs={installs} close={() => setAdding(null)} />}
    {preview && <ImportPreviewPanel key={preview.data.digest} preview={preview.data} disabled={locked || Boolean(view.problem)}
      target={installation ? `${installation.name}` : null} powers={powers(installation?.availability)} onCancel={() => setPreview(null)}
      onInstall={(id, allowCode) => void install(id, allowCode)} />}

    {installation && profiles && <Section title={t('Your mods')}
      aside={state}>
      <p className="text">{profiles.profiles.length > 1 && profile ? t('Profile {profile}, for {runtime}.', { profile: profile.name, runtime: withVersion(installation.name, installation.version) }) : t('For {runtime}.', { runtime: withVersion(installation.name, installation.version) })} {supported && (declared ? t('Play loads the ones that are on, with their own saves and settings.') : t('Play loads the ones that are on, with their own saves.'))}</p>
      <div className="rows">
        {profile?.mods.map(mod => <ModLine key={mod.id} mod={mod} card={cards.get(mod.id)} settings={settingsOf(mod)} native={native}
          open={cards.has(mod.id) && has(cards.get(mod.id)!) !== 'own' ? () => setDetails({ id: mod.id, from: 'Installed' }) : undefined}>
          <span className="actions">
            {updates.filter(update => update.offer.id === mod.id).map(update => <Button key={mod.id} size="sm" variant="secondary" disabled={locked || installs.installing !== null}
              aria-label={update.plain ? t('Update {name}', { name: mod.name }) : t('Look at the update of {name}', { name: mod.name })} title={t('To {version}', { version: update.offer.steps.at(-1)?.version })}
              onClick={() => { if (update.plain) void installs.install(update.offer); else setDetails({ id: mod.id, from: 'Installed' }) }}>{update.plain ? t('Update') : t('Update…')}</Button>)}
            {mod.newer && <Button size="sm" variant="secondary" disabled={locked} aria-label={t('Update {name}', { name: mod.name })}
              onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: mod.newer! }, t('Updated; allow its code again'))}>{t('Update')}</Button>}
            {mod.consent && mod.consent !== 'notRequired' && <Button size="sm" variant={mod.consent === 'granted' ? 'quiet' : 'secondary'} disabled={locked}
              aria-label={`${consentLabel[mod.consent]}: ${mod.name}`} title={mod.consent === 'granted' ? t('It may run its code. Look at it or withdraw that.') : undefined} onClick={() => void openConsent(mod.digest, mod.name)}>
              {mod.consent === 'granted' ? <ShieldCheck /> : <><ShieldAlert /> {consentLabel[mod.consent]}</>}
            </Button>}
            <Toggle checked={mod.enabled} disabled={locked} aria-label={t('Enable {name}', { name: mod.name })}
              onChange={event => void edit({ action: 'setEnabled', profile: profile.id, modId: mod.id, enabled: event.target.checked })} />
            <Button size="sm" variant="quiet" disabled={locked} aria-label={t('Remove {name}', { name: mod.name })}
              onClick={() => remove(mod)}><Trash2 /></Button>
          </span>
        </ModLine>)}
      </div>
      {!profile?.mods.length && <div className="empty"><strong>{t('No mods installed')}</strong>
        <p>{t('Find some under Browse, or add one you have as an archive or a folder. You see what it contains before anything is copied.')}</p>
        <Button variant="secondary" onClick={() => setChosen('Browse')}>{t('Browse mods')}</Button>
      </div>}
      {enabled > 0 && <div className="actions">
        <Button size="sm" variant="quiet" onClick={() => withLine(line => { setAdding(null); setShared(line) })}><Share2 /> {t('Share these mods')}</Button>
        {others.length > 0 && <Button size="sm" variant="quiet" disabled={locked} onClick={() => withLine(given => { setShared(null); setAdding({ given }) })}>
          <ArrowRightLeft /> {t('Use them on another runtime')}</Button>}
      </div>}
    </Section>}

    {profile && attention.length > 0 && <Section title={t('Needs attention')} aside={<State tone={profile.plan.deployable ? 'good' : 'warn'}>{profile.plan.deployable ? t('Nothing blocks Play') : t('Blocks modded Play')}</State>}>
      <div className="rows">
        {attention.map((issue, index) => <Row key={`${issue.kind}-${index}`} title={issue.blocking ? t('Must be fixed') : issue.kind === 'fileCollision' ? t('Resolved') : t('Note')} description={issueText(issue, nameOf)}>
          {issue.kind === 'fileCollision'
            ? <Select label={t('Winner for {file}', { file: issue.path })} value={issue.winner ?? ''} placeholder={t('Choose a mod')} disabled={locked}
                onChange={winner => void edit({ action: 'resolve', profile: profile.id, path: issue.path, winner })}
                options={issue.mods.map(id => ({ value: id, label: nameOf(id) }))} />
            : issue.kind === 'consentRequired' &&
              <Button size="sm" variant="secondary" disabled={locked} onClick={() => void openConsent(issue.digest, nameOf(issue.id))}>{t('Review code')}</Button>}
        </Row>)}
      </div>
    </Section>}

    {installation && profiles && <Section label={t('Mod profiles')}><More open={profiles.profiles.length > 1} summary={<>{t('Mod profiles')} <span>{profile?.name}</span></>}>
      <p className="text">{t('Each profile is its own set of mods with its own saves. Play with mods uses the profile chosen here; the saves you play without mods are never touched.')}</p>
      <div className="rows">
        {profiles.profiles.length > 0 && profile && <>
          <Row title={t('Play uses')} description={supported ? t('The profile Play loads when mods are on.') : t('This runtime cannot load mods; profiles only organize them.')}>
            <Select label={t('Mod profile')} value={profile.id} disabled={locked || !supported}
              onChange={profile => void edit({ action: 'select', profile }, t('Play uses this profile'))}
              options={profiles.profiles.map(item => ({ value: item.id, label: item.name }))} />
          </Row>
          <Row title={t('Rename or delete {profile}', { profile: profile.name })} description={t('Created {date}, {some} of {total} enabled', { date: formatDate(profile.created), some: enabled, total: profile.mods.length })}>
            <span className="actions">
              <input className="text-input" aria-label={t('Profile name')} placeholder={profile.name} value={rename} onChange={event => setRename(event.target.value)} />
              <Button size="sm" variant="secondary" disabled={locked || !rename.trim()} onClick={() => void edit({ action: 'renameProfile', profile: profile.id, name: rename.trim() }, t('Profile renamed')).then(() => setRename(''))}>{t('Rename')}</Button>
              <Button size="sm" variant="secondary" disabled={locked} aria-label={t('Delete profile {profile}', { profile: profile.name })} onClick={() => ask({
                title: t('Delete {profile}?', { profile: profile.name }),
                body: t('The profile and its prepared copy are deleted. Library mods, code consent and saves stay.'),
                label: t('Delete profile'), danger: true, action: () => modsApi.edit(installation.installationId, { action: 'deleteProfile', profile: profile.id }), done: t('Profile deleted'),
              })}><Trash2 /></Button>
            </span>
          </Row>
        </>}
        <Row title={t('New profile')} description={t('Starts empty. Choose it above to play with it.')}>
          <span className="actions">
            <input className="text-input" aria-label={t('New profile name')} placeholder={t('Profile name')} value={newProfile} onChange={event => setNewProfile(event.target.value)} />
            <Button size="sm" variant="secondary" disabled={locked || !slug(newProfile) || slug(newProfile) === 'vanilla'} onClick={() => void edit(
              { action: 'createProfile', profile: slug(newProfile), name: newProfile.trim() }, t('Profile created'),
            ).then(() => setNewProfile(''))}><Plus /> {t('Create')}</Button>
          </span>
        </Row>
      </div>
    </More></Section>}

    <Section label={t('Advanced')}><More summary={t('Advanced')}>
      {integrity && (integrity.length
        ? <Notice error>{plural(integrity.length, '{count} library version was modified on disk: {names}. They cannot be allowed to run or loaded. Remove them and install them again.', '{count} library versions were modified on disk: {names}. They cannot be allowed to run or loaded. Remove them and install them again.', { names: integrity.map(item => `${nameOf(item.id)} (${short(item.digest)})`).join(', ') })}</Notice>
        : <Notice>{t('Every library version matches what was imported.')}</Notice>)}
      <div className="rows">
        {view.installations.length > 1 && <Row title={t('Installation')} description={t('Profiles and code consent belong to one installation. Nothing is shared or copied between installations.')}>
          <Select label={t('Installation')} value={installationId ?? ''} onChange={id => void load(id).catch(error => setLoadError(String(error)))}
            options={view.installations.map(item => ({ value: item.installationId, label: withVersion(item.name, item.version),
              note: [item.active && t('In use'), !item.supported && t('Cannot load mods')].filter(Boolean).join(', ') }))} />
        </Row>}
        {profile && addable.length > 0 && <Row title={t('Add from the library')} description={t('Mods already in the library, added disabled.')}>
          <AddFromLibrary addable={addable} disabled={locked} onAdd={digest => void edit({ action: 'addMod', profile: profile.id, digest }, t('Added'))} />
        </Row>}
        {profile && <Row title={t('Load order')} description={profile.plan.loadOrder.length
          ? profile.plan.loadOrder.map((entry, index) => `${index + 1}. ${entry.loadedBy ? t('{file} (loaded by {other})', { file: entry.file, other: entry.loadedBy }) : entry.file}`).join(', ')
          : t('No plugins are enabled.')}>
          <div className="value">{t('By file name')}</div>
        </Row>}
        {profile && <Row title={t('Prepared copy')} description={profile.deploymentProblem ?? (profile.deployment
          ? plural(profile.deployment.current.files, '{count} file, {date}. Rebuilt automatically when the enabled mods change.', '{count} files, {date}. Rebuilt automatically when the enabled mods change.', { date: formatDate(profile.deployment.current.created) })
          : t('Built automatically before the first Play with mods.'))}>
          <div className="value">{profile.deploymentProblem ? t('Rebuilt on next Play') : profile.deployment ? t('Ready') : t('Not yet')}</div>
        </Row>}
        <Row title={t('Verify library')} description={t('Re-reads every mod in the library and reports changed files.')}>
          <Button size="sm" variant="secondary" disabled={locked || !library.length} onClick={() => void run(async () => { setIntegrity(await modsApi.verifyLibrary()) })}><RefreshCw /> {t('Verify')}</Button>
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
          <Button variant="quiet" onClick={closeConfirm} autoFocus>{t('Cancel')}</Button>
          <Button variant={confirm.danger ? 'danger' : 'primary'} disabled={locked} onClick={() => {
            const chosen = confirm
            closeConfirm()
            void act(chosen.action, chosen.done)
          }}>{confirm.label}</Button>
        </div>
      </>}
    </dialog>

    <dialog ref={consentDialog} className="dialog" onClose={() => setConsent(null)} aria-label={scripts ? t('Allow VISE scripts') : t('Allow native code')}>
      {consent && installation && <>
        <h2>{t('Allow {mod} to run?', { mod: consent.name })}</h2>
        <p>{scripts ? `${t('VISE runs these Luau scripts in the game.')} ${powers(installation.availability)}`
          : supported ? `${t('This version contains native code that the runtime loads into the game.')} ${powers(installation.availability)}`
          : t('This version contains native code that a runtime would load into the game process. This installation cannot load mods, so nothing runs now; your choice is kept for this exact version.')} {t('Pierhead does not review mods.')}</p>
        <ul className="files" aria-label={t('Code files')}>
          {consent.request.subject.codeFiles.map(file => <li key={file.path}>
            <span className="mono">{file.path}</span>
            <span className="mono">{scripts ? 'Luau' : file.machine === 0x8664 ? 'x64' : t('unknown machine')}, {file.sha256.slice(0, 16)}</span>
          </li>)}
        </ul>
        {consent.request.subject.declared
          ? <p>{t('Declared by the mod, not verified: {what}.', { what: declaredText(consent.request.subject.declared) })}</p>
          : <p>{t('This mod has no vi-mod.json, so its author and version are unknown.')}</p>}
        {consent.request.state === 'changedSinceConsent' && <Notice>{t('You allowed a different version or different details of this mod before. That choice does not carry over.')}</Notice>}
        <p className="mono" title={consent.request.identity}>{t('Version {version}', { version: consent.request.subject.digest })}</p>
        <p>{t('Your choice applies to this exact version and this installation only. Any change to its files or declared details asks again.')}</p>
        <div className="actions">
          {consent.request.state === 'granted' && <Button variant="danger" disabled={locked} onClick={() => {
            const chosen = consent
            closeConsent()
            void act(() => modsApi.revokeConsent(installation.installationId, chosen.request.subject.modId), t('Consent withdrawn'))
          }}>{t('Withdraw consent')}</Button>}
          <Button variant="quiet" onClick={closeConsent} autoFocus>{t('Cancel')}</Button>
          {consent.request.state !== 'granted' && <Button disabled={locked} onClick={() => {
            const chosen = consent
            closeConsent()
            void act(() => modsApi.grantConsent(installation.installationId, chosen.digest, chosen.request.identity), t('Allowed for this version'))
          }}>{t('Allow this version')}</Button>}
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
    mod.locked && t('Stays on this version'),
    settings && (native ? rich('Files in {folder}', { folder: settings }) : rich('Settings in {folder}', { folder: settings })),
  ].filter(Boolean)
  return <div className="row mod-line">
    <ModPicture mod={open && card ? card : { id: mod.id, list: native ? 'native' : 'windows', pictures: 0, icon: null, categories: [] }} />
    <div>{open ? <button type="button" className="mod-name" title={mod.plugins.join(', ')} onClick={open}>{name}</button> : <strong>{name}</strong>}
      <p>{mod.missing ? t('Missing from the library ({digest})', { digest: short(mod.digest) }) : open && card ? card.summary : mod.plugins.join(', ') || t('No plugins')}</p>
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
  return <section className="section question" aria-label={t('Updates')}>
    <div className="section-title"><h2>{plural(updates.length, '{count} update', '{count} updates')}</h2>
      {plain.length > 0 && <Button disabled={locked} onClick={() => void update(plain)}>{updates.length === 1 ? t('Update') : plain.length === updates.length ? t('Update all') : plural(plain.length, 'Update {count} mod', 'Update {count} mods')}</Button>}
    </div>
    {plain.length > 0 && <p>{listing(plain.map(versioned))}. {t('Settings and saves stay, and each mod can go back to the version before.')}</p>}
    {updates.filter(update => !update.plain).map(update => <p key={update.offer.id}>{t('{name} needs a look first.', { name: versioned(update) })} {newAbout(update, profile).join(' ')} <button type="button" className="link" onClick={() => look(update.offer.id)}>{t('Look at {name}', { name: update.offer.name })}</button></p>)}
    <UpdateNotes updates={updates} />
  </section>
}

type Addable = { mod: LibraryModView; version: VersionView }

function AddFromLibrary({ addable, disabled, onAdd }: { addable: Addable[]; disabled: boolean; onAdd: (digest: string) => void }) {
  const [digest, setDigest] = useState('')
  return <span className="actions">
    <Select label={t('Mod to add')} value={digest} placeholder={t('Choose a mod')} onChange={setDigest}
      options={addable.map(({ mod, version }) => ({ value: version.digest, label: withVersion(mod.name, version.version), note: <span className="mono">{short(version.digest)}</span> }))} />
    <Button size="sm" variant="secondary" disabled={disabled || !digest} onClick={() => { onAdd(digest); setDigest('') }}><Plus /> {t('Add')}</Button>
  </span>
}

function Library({ library, profile, inProfile, locked, edit, ask }: {
  library: LibraryModView[]; profile: ProfileView | undefined; inProfile: Map<string, ProfileModView>; locked: boolean
  edit: (change: Edit, label?: string) => Promise<void>; ask: (confirm: Confirm) => void
}) {
  return <Section title={t('Library')} aside={<p>{plural(library.length, '{count} mod', '{count} mods')}</p>}>
    {!library.length && <Empty title={t('No mods imported')}>{t("Installed mods stay in the launcher's library until you remove them.")}</Empty>}
    {library.map(mod => <More key={mod.id} summary={<><strong>{mod.name}</strong> <span>{plural(mod.versions.length, '{count} version', '{count} versions')}, {mod.id}</span></>}>
      <div className="rows">
        {mod.versions.map((version, index) => {
          const used = version.usedBy.length > 0
          const current = inProfile.get(mod.id)
          return <Row key={version.digest} title={[version.version ?? t('No version label'), index === 0 && t('newest')].filter(Boolean).join(', ')}
            description={[
              formatBytes(version.totalBytes), plural(version.plugins.length, '{count} plugin', '{count} plugins'), plural(version.dataFiles, '{count} data file', '{count} data files'),
              version.source.kind === 'archive' ? t('from archive {name}', { name: version.source.name }) : t('from folder {name}', { name: version.source.name }), formatDate(version.importedAt), short(version.digest),
              used && t('used by {names}', { names: version.usedBy.map(use => use.detached ? t('{profile} (missing installation)', { profile: use.profile }) : use.profile).join(', ') }),
            ].filter(Boolean).join(', ')}>
            <span className="actions">
              {profile && current && current.digest !== version.digest && <Button size="sm" variant="secondary" disabled={locked}
                onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: version.digest }, t('Version changed; allow its code again'))}>{t('Use this version')}</Button>}
              <Button size="sm" variant="quiet" disabled={locked || used} aria-label={t('Uninstall {name}', { name: `${mod.name} ${version.version ?? short(version.digest)}` })}
                title={used ? t('Remove it from every profile first.') : t('Remove this version from the library')}
                onClick={() => ask({
                  title: t('Uninstall {name}?', { name: version.version ? `${mod.name} ${version.version}` : mod.name }),
                  body: t("This version's files are deleted from the launcher's library. The original folder or archive is not touched."),
                  label: t('Uninstall'), danger: true, action: () => modsApi.removeVersion(version.digest), done: t('Removed from the library'),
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
  return <Section title={t('Profiles of missing installations')} label={t('Detached profiles')} aside={<p>{view.detached.length}</p>}>
    <p className="text">{t('These installations are no longer found. Their profiles are kept unchanged and never deleted automatically. If the runtime only moved, choose where it is now on the Runtimes page and its profiles return. To forget an installation there, delete its profiles here first.')}</p>
    <div className="rows">
      {view.detached.map(item => <Row key={item.installationId} title={`${item.runtimeId}, ${item.profiles.join(', ')}`}
        description={[item.root, plural(item.profiles.length, '{count} profile', '{count} profiles'), plural(item.enabledMods, '{count} enabled mod', '{count} enabled mods'),
          plural(item.consents, '{count} code consent', '{count} code consents'), item.installationId].filter(Boolean).join(', ')}>
        <span className="actions">
          {installationId && <Button size="sm" variant="secondary" disabled={locked || (installation?.profiles ?? 0) > 0}
            title={(installation?.profiles ?? 0) > 0 ? t('The selected installation already has profiles; nothing is merged.') : undefined}
            onClick={() => ask({
              title: installation ? t('Move these profiles to {runtime}?', { runtime: installation.name }) : t('Move these profiles to this installation?'),
              body: t('Every mod in them is disabled and all code consent is cleared, because this is a different installation. Review and enable the mods again afterwards.'),
              label: t('Move profiles'), action: () => modsApi.adopt(item.installationId, installationId).then(() => undefined), done: t('Profiles moved; mods are disabled'),
            })}>{t('Move here')}</Button>}
          <Button size="sm" variant="secondary" disabled={locked} aria-label={t('Delete profiles of {name}', { name: item.installationId })} onClick={() => ask({
            title: t('Delete these profiles?'),
            body: t('The profiles and code consent kept for {name} are deleted. Library mods stay.', { name: item.installationId }),
            label: t('Delete profiles'), danger: true, action: () => modsApi.forgetDetached(item.installationId), done: t('Profiles deleted'),
          })}><Trash2 /></Button>
        </span>
      </Row>)}
    </div>
  </Section>
}
