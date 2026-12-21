// Mods page. Install → enable → Play: an installed mod is enabled in the
// installation's active profile (Default) and prepared automatically before a
// Play with mods. Profiles have their own panel; the library, the load order
// and transferring a profile to another runtime are under Advanced.
// The backend enforces every rule shown here. See docs/MOD-MANAGEMENT-DESIGN.md.
import { Archive, ArrowRightLeft, ChevronDown, FileArchive, FolderOpen, Layers, ListOrdered, Package, Plus, RefreshCw, ShieldAlert, ShieldCheck, Trash2, Unlink } from 'lucide-react'
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { Button } from './ui/button'
import { Empty, formatBytes, formatDate, Header, Notice, Row, Select, type Run } from './shared'
import { pickPath } from '@/lib/picker'
import {
  modsApi, type Availability, type ConsentRequest, type ConsentState, type Declaration, type Edit, type Installed, type InstallationView,
  type IntegrityProblem, type IssueView, type LibraryModView, type ModsView, type PackageProblem, type PreviewView, type ProfileModView,
  type ProfileView, type SourceKind, type VersionView,
} from '@/lib/mods'

const declarationLabel: Record<Declaration, string> = {
  thisRelease: 'Declared for this release',
  otherReleases: 'Declared for other releases',
  otherRuntimes: 'Declared for other runtimes',
  silent: 'No compatibility declared',
}

const consentLabel: Record<ConsentState, string> = {
  notRequired: 'No native code',
  granted: 'Code allowed',
  required: 'Review code',
  changedSinceConsent: 'Changed · review again',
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

export function issueText(issue: IssueView, name: (id: string) => string): string {
  switch (issue.kind) {
    case 'capabilityUnavailable': return 'This installation cannot load mods, so the profile cannot be deployed.'
    case 'fileCollision': return issue.winner
      ? `${issue.path} is supplied by ${issue.mods.map(name).join(' and ')}; ${name(issue.winner)} is used.`
      : `${issue.path} is supplied by ${issue.mods.map(name).join(' and ')}. Only one can be used; choose which.`
    case 'fileFolderClash': return `${issue.path} is a file in one mod and a folder in another (${issue.mods.map(name).join(', ')}).`
    case 'missingDependency': return issue.installedButDisabled
      ? `${name(issue.id)} requires ${name(issue.requires)}, which is in this profile but disabled.`
      : `${name(issue.id)} requires ${issue.requires}, which is not in this profile.`
    case 'declaredIncompatibility': return `${name(issue.id)} and ${name(issue.with)} declare that they are incompatible.`
    case 'structural': return `${name(issue.id)}: ${issue.path} — ${issue.detail}`
    case 'unknownCompatibility': return `${name(issue.id)}: compatibility with this release is unknown (${declarationLabel[issue.declaration].toLowerCase()}).`
    case 'consentRequired': return `${name(issue.id)} contains native code you have not allowed to run.`
    case 'staleResolution': return `A saved choice for ${issue.path} no longer applies.`
    case 'folderCaseMismatch': return `${issue.mods.map(name).join(' and ')} use the folders ${issue.spellings.join(' and ')}, which differ only in letter case. The runtime treats them as one folder.`
    case 'duplicateMod': return `${name(issue.id)} is enabled more than once.`
    case 'missingFromLibrary': return `${name(issue.id)} (${issue.digest.slice(0, 12)}) is no longer in the library. Import it again or remove it from this profile.`
  }
}

export function problemText(problem: PackageProblem): string {
  switch (problem.kind) {
    case 'rejectedFile': return ({
      installer: `${problem.path} is an installer or script. VI Launcher never runs it.`,
      protectedName: `${problem.path} would replace a module the runtime depends on.`,
      shaderReplacement: `${problem.path} would replace reviewed shaders.`,
      gameArchive: `${problem.path} is a game archive and cannot be loaded as a mod.`,
    } as Record<string, string>)[problem.class] ?? `${problem.path} cannot be imported.`
    case 'notX64Plugin': return `${problem.path}: ${problem.detail}.`
    case 'hiddenExecutable': return `${problem.path} starts like a Windows or Linux program but has a data file name. It would not be listed as code when you allow the mod to run, so the package is refused.`
    case 'nestedPlugin': return `${problem.path} is below the top folder, where the runtime does not load plugins.`
    case 'caseCollision': return `${problem.paths.join(' and ')} differ only in letter case.`
    case 'invalidManifest': return `vi-mod.json: ${problem.problems.join('; ')}`
    case 'noPlugins': return 'The package contains no .dll, .asi or .so plugin.'
  }
}

const validId = (value: string) => /^[A-Za-z0-9_-]{1,100}$/.test(value)
const slug = (name: string) => name.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64)
const short = (digest: string) => digest.slice(0, 12)

type Confirm = { title: string; body: ReactNode; label: string; danger?: boolean; action: () => Promise<void>; done?: string }

/** Import preview: nothing is copied until the user confirms. Native code is
 * allowed only by ticking the box for exactly this content. */
export function ImportPreviewPanel({ preview, target, disabled, onInstall, onCancel }: {
  preview: PreviewView
  /** Where the mod is enabled, or null to only import it into the library. */
  target: string | null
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
  return <section ref={panel} className="panel padded mods-preview" aria-label="Import preview">
    <div className="section-title"><h2><FolderOpen size={18} /> {title}</h2>
      {(blocked || preview.existing) && <span className={blocked ? 'attention' : 'good'}>{blocked ? 'Cannot install' : 'Already in library'}</span>}
    </div>
    <p className="panel-note">{preview.files.length} file{preview.files.length === 1 ? '' : 's'} · {formatBytes(preview.totalBytes)}{preview.manifest?.authors.length ? ` · by ${preview.manifest.authors.join(', ')}` : ''}</p>
    {preview.otherVersions.length > 0 && <Notice>This replaces the version of {id} your mods use.</Notice>}
    {blocked && <ul className="setting-list mods-problems" aria-label="Import problems">
      {preview.problems.map((problem, index) => <li key={index} className="flat-row compact"><ShieldAlert size={15} /> <span>{problemText(problem)}</span></li>)}
    </ul>}
    {needsConsent && <label className="check mods-allow">
      <input type="checkbox" checked={allowCode} disabled={disabled} onChange={event => setAllowCode(event.target.checked)} />
      <span><strong>Let this mod run code in the game</strong>
        <small>{code.map(file => file.path).join(', ')} runs inside the game's sandbox. VI Launcher does not check what mods do.</small></span>
    </label>}
    <details className="mods-files" open={!blocked && !validId(id)}>
      <summary>Details</summary>
      <div className="setting-list">
        <Row title={preview.source.kind === 'archive' ? 'Archive' : 'Folder'} description={`${preview.source.name}${preview.packageRoot ? ` · uses the folder ${preview.packageRoot}` : ''}`}>
          <span className="row-value mono" title={preview.digest}>{short(preview.digest)}</span>
        </Row>
        {preview.idEditable && <Row title="Mod id" description="The name the mod is stored under.">
          <input className="text-input" aria-label="Mod id" value={id} onChange={event => setId(event.target.value)} />
        </Row>}
        {preview.manifest?.description && <Row title="Description" description={`${preview.manifest.description} (declared by the mod)`} />}
      </div>
      {!blocked && !validId(id) && <Notice error>A mod id may only contain letters, digits, - and _.</Notice>}
      <ul className="setting-list mod-files" aria-label="Files">
        {preview.files.map(file => <li key={file.path} className="flat-row compact"><span className="mono">{file.path}</span><span>{fileClass(file.class)} · {formatBytes(file.size)}</span></li>)}
      </ul>
    </details>
    <div className="actions">
      <Button variant="outline" onClick={onCancel}>Cancel</Button>
      <Button disabled={!importable || disabled || (needsConsent && !allowCode)} onClick={() => onInstall(preview.idEditable ? id : null, allowCode)}>{target ? 'Install' : 'Import to library'}</Button>
    </div>
  </section>
}

const fileClass = (value: string) => ({
  nativePlugin: 'Plugin (runs code)', nestedLibrary: 'Library (runs code)', data: 'Data', manifest: 'Manifest',
  installer: 'Installer (rejected)', protectedName: 'Protected name (rejected)', shaderReplacement: 'Shader (rejected)', gameArchive: 'Game archive (rejected)',
} as Record<string, string>)[value] ?? value

export function ModsPage({ pending, running, run }: { pending: boolean; running: boolean; run: Run }) {
  const [view, setView] = useState<ModsView | null>(null)
  const [loadError, setLoadError] = useState('')
  const [preview, setPreview] = useState<{ path: string; data: PreviewView } | null>(null)
  const [installed, setInstalled] = useState<Installed | null>(null)
  const [consent, setConsent] = useState<{ digest: string; name: string; request: ConsentRequest } | null>(null)
  const [confirm, setConfirm] = useState<Confirm | null>(null)
  const [integrity, setIntegrity] = useState<IntegrityProblem[] | null>(null)
  const [newProfile, setNewProfile] = useState('')
  const [rename, setRename] = useState('')
  const [transferTo, setTransferTo] = useState('')
  const consentDialog = useRef<HTMLDialogElement>(null)
  const confirmDialog = useRef<HTMLDialogElement>(null)

  const load = useCallback(async (installation?: string | null) => {
    const next = await modsApi.state(installation)
    setView(next)
    setLoadError('')
    return next
  }, [])
  useEffect(() => { void load().catch(error => setLoadError(String(error))) }, [load])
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

  if (!view) return <>
    <Header title="Mods" description="Install mods and choose which ones Play loads." />
    {loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading the mod library…" />}
  </>

  const inProfile = new Map(profile?.mods.map(mod => [mod.id, mod]) ?? [])
  const addable = library.flatMap(mod => mod.versions.map(version => ({ mod, version })))
    .filter(({ mod }) => !inProfile.has(mod.id))
  const attention = profile?.plan.issues.filter(issue => issue.kind !== 'capabilityUnavailable') ?? []
  const enabled = profile?.mods.filter(mod => mod.enabled).length ?? 0
  const contract = installation?.availability.state === 'available' ? installation.availability.contract : null
  const declared = contract?.mechanism === 'runtime-declared'
  const ownPrefix = contract?.modded?.state.winePrefix !== 'not-used'
  const others = view.installations.filter(item => item.installationId !== installationId)
  const transferTarget = others.find(item => item.installationId === transferTo) ?? others[0]
  const state = !supported ? 'Organize only' : !enabled ? 'No mods enabled' : profile?.plan.deployable ? 'Ready for Play' : 'Needs attention'

  return <>
    <Header title="Mods" description={installation ? `${installation.name} ${installation.version}` : 'Install mods and choose which ones Play loads.'} />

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

    <section className="panel mods-install" aria-label="Install a mod">
      <Package size={22} aria-hidden />
      <div>
        <strong>Install a mod</strong>
        <p>Choose a .zip, .tar.gz or .tgz archive, or a mod folder. You see what it contains before anything is copied.</p>
      </div>
      <span className="actions">
        <Button size="sm" disabled={locked} onClick={() => void choose('archive')}><FileArchive /> Choose archive…</Button>
        <Button size="sm" variant="outline" disabled={locked} onClick={() => void choose('folder')}><FolderOpen /> Choose folder…</Button>
      </span>
    </section>

    {preview && <ImportPreviewPanel key={preview.data.digest} preview={preview.data} disabled={locked || Boolean(view.problem)}
      target={installation ? `${installation.name}` : null} onCancel={() => setPreview(null)}
      onInstall={(id, allowCode) => void install(id, allowCode)} />}

    {installation && profiles && <section className="panel padded" aria-label="Mod profiles">
      <div className="section-title"><h2><Layers size={18} /> Mod profiles</h2>
        <span>{profiles.profiles.length} profile{profiles.profiles.length === 1 ? '' : 's'}</span>
      </div>
      <p className="panel-note">Each profile is its own set of mods with its own saves. Play with mods uses the profile chosen here; vanilla saves are never touched.</p>
      <div className="setting-list">
        {installation && profiles && profiles.profiles.length > 0 && profile && <>
          <Row title="Play uses" description={supported ? 'The profile Play loads when mods are on.' : 'This runtime cannot load mods; profiles only organize them.'}>
            <Select aria-label="Mod profile" value={profile.id} disabled={locked || !supported}
              onChange={event => void edit({ action: 'select', profile: event.target.value }, 'Play uses this profile')}>
              {profiles.profiles.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
            </Select>
          </Row>
          <Row title={`Rename or delete ${profile.name}`} description={`Created ${formatDate(profile.created)} · ${enabled} of ${profile.mods.length} enabled`}>
            <span className="actions">
              <input className="text-input" aria-label="Profile name" placeholder={profile.name} value={rename} onChange={event => setRename(event.target.value)} />
              <Button size="sm" variant="outline" disabled={locked || !rename.trim()} onClick={() => void edit({ action: 'renameProfile', profile: profile.id, name: rename.trim() }, 'Profile renamed').then(() => setRename(''))}>Rename</Button>
              <Button size="sm" variant="outline" disabled={locked} aria-label={`Delete profile ${profile.name}`} onClick={() => ask({
                title: `Delete ${profile.name}?`,
                body: <>The profile and its prepared copy are deleted. Library mods, code consent and saves stay.</>,
                label: 'Delete profile', danger: true, action: () => modsApi.edit(installation.installationId, { action: 'deleteProfile', profile: profile.id }), done: 'Profile deleted',
              })}><Trash2 /></Button>
            </span>
          </Row>
        </>}
        {installation && profiles && <Row title="New profile" description="Starts empty. Choose it above to play with it.">
          <span className="actions">
            <input className="text-input" aria-label="New profile name" placeholder="Profile name" value={newProfile} onChange={event => setNewProfile(event.target.value)} />
            <Button size="sm" disabled={locked || !slug(newProfile) || slug(newProfile) === 'vanilla'} onClick={() => void edit(
              { action: 'createProfile', profile: slug(newProfile), name: newProfile.trim() }, 'Profile created',
            ).then(() => setNewProfile(''))}><Plus /> Create</Button>
          </span>
        </Row>}
      </div>
    </section>}

    {installation && profiles && <section className="panel padded" aria-label="Your mods">
      <div className="section-title"><h2><Package size={18} /> {profiles.profiles.length > 1 && profile ? profile.name : 'Your mods'}</h2>
        <span className={state === 'Ready for Play' ? 'good' : state === 'Needs attention' ? 'attention' : ''}>{state}</span>
      </div>
      {supported && <p className="panel-note">Enabled mods load when Play is set to use mods. They are prepared automatically and keep their own saves.{declared
        ? ` ${installation.name} loads them itself, as its descriptor says; modded Play gives it its own saves${ownPrefix ? ', Wine prefix' : ''} and settings.`
        : ''}</p>}
      <div className="setting-list mods-profile">
        {profile?.mods.map(mod => <Row key={mod.id} title={`${mod.name}${mod.version ? ` ${mod.version}` : ''}`}
          description={mod.missing ? `Missing from the library (${short(mod.digest)})` : `${mod.plugins.join(', ') || 'no plugins'}${mod.declaration && mod.declaration !== 'thisRelease' ? ` · ${declarationLabel[mod.declaration]}` : ''}`}>
          <span className="actions">
            {mod.newer && <Button size="sm" variant="outline" disabled={locked} aria-label={`Update ${mod.name}`}
              onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: mod.newer! }, 'Updated; allow its code again')}>Update</Button>}
            {mod.consent && mod.consent !== 'notRequired' && <Button size="sm" variant={mod.consent === 'granted' ? 'ghost' : 'outline'} disabled={locked}
              aria-label={`${consentLabel[mod.consent]}: ${mod.name}`} onClick={() => void openConsent(mod.digest, mod.name)}>
              {mod.consent === 'granted' ? <ShieldCheck /> : <ShieldAlert />} {consentLabel[mod.consent]}
            </Button>}
            <label className="check">
              <input type="checkbox" checked={mod.enabled} disabled={locked} aria-label={`Enable ${mod.name}`}
                onChange={event => void edit({ action: 'setEnabled', profile: profile.id, modId: mod.id, enabled: event.target.checked })} /> Enabled
            </label>
            <Button size="sm" variant="ghost" disabled={locked} aria-label={`Remove ${mod.name}`}
              onClick={() => void edit({ action: 'removeMod', profile: profile.id, modId: mod.id }, 'Removed')}><Trash2 /></Button>
          </span>
        </Row>)}
      </div>
      {!profile?.mods.length && <Empty title="No mods installed">Install a mod above. It is enabled for Play right away.</Empty>}
    </section>}

    {profile && attention.length > 0 && <section className="panel padded" aria-label="Needs attention">
      <div className="section-title"><h2><ShieldAlert size={18} /> Needs attention</h2>
        <span className={profile.plan.deployable ? 'good' : 'attention'}>{profile.plan.deployable ? 'Nothing blocks Play' : 'Blocks modded Play'}</span>
      </div>
      <div className="setting-list">
        {attention.map((issue, index) => <Row key={`${issue.kind}-${index}`} title={issue.blocking ? 'Must be fixed' : issue.kind === 'fileCollision' ? 'Resolved' : 'Note'} description={issueText(issue, nameOf)}>
          {issue.kind === 'fileCollision'
            ? <Select aria-label={`Winner for ${issue.path}`} value={issue.winner ?? ''} disabled={locked}
                onChange={event => void edit({ action: 'resolve', profile: profile.id, path: issue.path, winner: event.target.value || null })}>
                <option value="">Choose a mod</option>
                {issue.mods.map(id => <option key={id} value={id}>{nameOf(id)}</option>)}
              </Select>
            : issue.kind === 'consentRequired'
              ? <Button size="sm" variant="outline" disabled={locked} onClick={() => void openConsent(issue.digest, nameOf(issue.id))}>Review code</Button>
              : <span className="row-value">{issue.kind === 'unknownCompatibility' ? 'Unknown' : ''}</span>}
        </Row>)}
      </div>
    </section>}

    <details className="panel advanced" aria-label="Advanced">
      <summary>Advanced <ChevronDown size={16} /></summary>
      {integrity && (integrity.length
        ? <Notice error>{integrity.length} library version{integrity.length === 1 ? ' was' : 's were'} modified on disk: {integrity.map(item => `${nameOf(item.id)} (${short(item.digest)})`).join(', ')}. They cannot be allowed to run or loaded. Remove them and install them again.</Notice>
        : <Notice>Every library version matches what was imported.</Notice>)}
      <div className="setting-list">
        {view.installations.length > 1 && <Row title="Installation" description="Profiles and code consent belong to one installation. Nothing is shared or copied between installations.">
          <Select aria-label="Installation" value={installationId ?? ''} onChange={event => void load(event.target.value).catch(error => setLoadError(String(error)))}>
            {view.installations.map(item => <option key={item.installationId} value={item.installationId}>
              {item.name} {item.version}{item.active ? ' · active' : ''}{item.supported ? '' : ' · organize only'}
            </option>)}
          </Select>
        </Row>}
        {installation && profile && others.length > 0 && <Row title={`Transfer ${profile.name} to another runtime`}
          description="Copies only its mods, with their enabled state, into a new profile there. Saves, code consent and the prepared copy stay here: code mods ask again before they load there.">
          <span className="actions">
            <Select aria-label="Transfer to" value={transferTarget?.installationId ?? ''} disabled={locked} onChange={event => setTransferTo(event.target.value)}>
              {others.map(item => <option key={item.installationId} value={item.installationId}>
                {item.name} {item.version}{item.supported ? '' : ' · organize only'}
              </option>)}
            </Select>
            <Button size="sm" variant="outline" disabled={locked || !transferTarget} onClick={() => transferTarget && void edit(
              { action: 'transferProfile', profile: profile.id, to: transferTarget.installationId },
              `${profile.name} copied to ${transferTarget.name}. Choose that runtime to use it; code mods ask again there.`,
            )}><ArrowRightLeft /> Transfer</Button>
          </span>
        </Row>}
        {profile && addable.length > 0 && <Row title="Add from the library" description="Mods already in the library, added disabled.">
          <AddFromLibrary addable={addable} disabled={locked} onAdd={digest => void edit({ action: 'addMod', profile: profile.id, digest }, 'Added')} />
        </Row>}
        {profile && <Row title="Load order" description={profile.plan.loadOrder.length
          ? profile.plan.loadOrder.map((entry, index) => `${index + 1}. ${entry.file}${entry.loadedBy ? ` (loaded by ${entry.loadedBy})` : ''}`).join(' · ')
          : 'No plugins are enabled.'}>
          <span className="row-value"><ListOrdered size={15} aria-hidden /> By file name</span>
        </Row>}
        {profile && <Row title="Prepared copy" description={profile.deploymentProblem ?? (profile.deployment
          ? `${profile.deployment.current.files} files · ${formatDate(profile.deployment.current.created)}. Rebuilt automatically when the enabled mods change.`
          : 'Built automatically before the first Play with mods.')}>
          <span className="row-value">{profile.deploymentProblem ? 'Rebuilt on next Play' : profile.deployment ? 'Ready' : 'Not yet'}</span>
        </Row>}
        <Row title="Verify library" description="Re-reads every mod in the library and reports changed files.">
          <Button size="sm" variant="outline" disabled={locked || !library.length} onClick={() => void run(async () => { setIntegrity(await modsApi.verifyLibrary()) })}><RefreshCw /> Verify</Button>
        </Row>
      </div>
      <Library library={library} profile={profile} inProfile={inProfile} locked={locked} edit={edit} ask={ask} />
      {view.detached.length > 0 && <Detached view={view} installation={installation} installationId={installationId} locked={locked} ask={ask} />}
    </details>

    <dialog ref={confirmDialog} className="confirm-dialog" onClose={() => setConfirm(null)}>
      {confirm && <>
        <h2>{confirm.title}</h2>
        <p>{confirm.body}</p>
        <div className="actions">
          <Button variant="outline" onClick={closeConfirm} autoFocus>Cancel</Button>
          <Button variant={confirm.danger ? 'danger' : 'default'} disabled={locked} onClick={() => {
            const chosen = confirm
            closeConfirm()
            void act(chosen.action, chosen.done)
          }}>{confirm.label}</Button>
        </div>
      </>}
    </dialog>

    <dialog ref={consentDialog} className="confirm-dialog" onClose={() => setConsent(null)} aria-label="Allow native code">
      {consent && installation && <>
        <h2>Allow {consent.name} to run?</h2>
        <p>This version contains native code that {supported ? 'the runtime loads into the game process. It runs inside the runtime sandbox with access to the modded saves and caches.' : 'a runtime would load into the game process. This installation cannot load mods, so nothing runs now; your choice is kept for this exact version.'} VI Launcher does not review mods.</p>
        <ul className="setting-list" aria-label="Code files">
          {consent.request.subject.codeFiles.map(file => <li key={file.path} className="flat-row compact">
            <span className="mono">{file.path}</span>
            <span className="mono">{file.machine === 0x8664 ? 'x64' : 'unknown machine'} · {file.sha256.slice(0, 16)}</span>
          </li>)}
        </ul>
        {consent.request.subject.declared
          ? <p>Declared by the mod, not verified: {consent.request.subject.declared.name}{consent.request.subject.declared.version ? ` ${consent.request.subject.declared.version}` : ''}{consent.request.subject.declared.authors.length ? ` by ${consent.request.subject.declared.authors.join(', ')}` : ''}{consent.request.subject.declared.homepage ? ` · ${consent.request.subject.declared.homepage}` : ''}.</p>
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
          <Button variant="outline" onClick={closeConsent} autoFocus>Cancel</Button>
          {consent.request.state !== 'granted' && <Button disabled={locked} onClick={() => {
            const chosen = consent
            closeConsent()
            void act(() => modsApi.grantConsent(installation.installationId, chosen.digest, chosen.request.identity), 'Allowed for this version')
          }}>Allow this version</Button>}
        </div>
      </>}
    </dialog>
  </>
}

type Addable = { mod: LibraryModView; version: VersionView }

function AddFromLibrary({ addable, disabled, onAdd }: { addable: Addable[]; disabled: boolean; onAdd: (digest: string) => void }) {
  const [digest, setDigest] = useState('')
  return <span className="actions">
    <Select aria-label="Mod to add" value={digest} onChange={event => setDigest(event.target.value)}>
      <option value="">Choose a library mod</option>
      {addable.map(({ mod, version }) => <option key={version.digest} value={version.digest}>{mod.name}{version.version ? ` ${version.version}` : ''} · {short(version.digest)}</option>)}
    </Select>
    <Button size="sm" disabled={disabled || !digest} onClick={() => { onAdd(digest); setDigest('') }}><Plus /> Add</Button>
  </span>
}

function Library({ library, profile, inProfile, locked, edit, ask }: {
  library: LibraryModView[]; profile: ProfileView | undefined; inProfile: Map<string, ProfileModView>; locked: boolean
  edit: (change: Edit, label?: string) => Promise<void>; ask: (confirm: Confirm) => void
}) {
  return <section aria-label="Library">
    <div className="section-title advanced-title"><h2><Archive size={18} /> Library</h2><span>{library.length} mod{library.length === 1 ? '' : 's'}</span></div>
    {!library.length && <Empty title="No mods imported">Installed mods stay in the launcher's library until you remove them.</Empty>}
    {library.map(mod => <details key={mod.id} className="mods-library-item">
      <summary><strong>{mod.name}</strong><span>{mod.versions.length} version{mod.versions.length === 1 ? '' : 's'} · {mod.id}</span></summary>
      <div className="setting-list">
        {mod.versions.map((version, index) => {
          const used = version.usedBy.length > 0 || version.deployed
          const current = inProfile.get(mod.id)
          return <Row key={version.digest} title={`${version.version ?? 'No version label'}${index === 0 ? ' · newest' : ''}`}
            description={`${formatBytes(version.totalBytes)} · ${version.plugins.length} plugin${version.plugins.length === 1 ? '' : 's'}, ${version.dataFiles} data file${version.dataFiles === 1 ? '' : 's'} · from ${version.source.kind} ${version.source.name} · ${formatDate(version.importedAt)} · ${short(version.digest)}${version.usedBy.length ? ` · used by ${version.usedBy.map(use => `${use.profile}${use.detached ? ' (missing installation)' : ''}`).join(', ')}` : ''}`}>
            <span className="actions">
              {profile && current && current.digest !== version.digest && <Button size="sm" variant="outline" disabled={locked}
                onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: version.digest }, 'Version changed; allow its code again')}>Use this version</Button>}
              <Button size="sm" variant="ghost" disabled={locked || used} aria-label={`Uninstall ${mod.name} ${version.version ?? short(version.digest)}`}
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
    </details>)}
  </section>
}

function Detached({ view, installation, installationId, locked, ask }: {
  view: ModsView; installation: InstallationView | undefined; installationId: string | null; locked: boolean; ask: (confirm: Confirm) => void
}) {
  return <section aria-label="Detached profiles">
    <div className="section-title advanced-title"><h2><Unlink size={18} /> Profiles of missing installations</h2><span>{view.detached.length}</span></div>
    <p className="panel-note">These installations are no longer found. Their profiles are kept unchanged and never deleted automatically. If the runtime only moved, relocate it under Settings → Runtimes and its profiles return. To forget an installation there, delete its profiles here first.</p>
    <div className="setting-list">
      {view.detached.map(item => <Row key={item.installationId} title={`${item.runtimeId} · ${item.profiles.join(', ')}`}
        description={`${item.root ? `${item.root} · ` : ''}${item.profiles.length} profile${item.profiles.length === 1 ? '' : 's'} · ${item.enabledMods} enabled mod${item.enabledMods === 1 ? '' : 's'} · ${item.consents} code consent${item.consents === 1 ? '' : 's'} · ${item.installationId}`}>
        <span className="actions">
          {installationId && <Button size="sm" variant="outline" disabled={locked || (installation?.profiles ?? 0) > 0}
            title={(installation?.profiles ?? 0) > 0 ? 'The selected installation already has profiles; nothing is merged.' : undefined}
            onClick={() => ask({
              title: `Move these profiles to ${installation?.name ?? 'this installation'}?`,
              body: <>Every mod in them is disabled and all code consent is cleared, because this is a different installation. Review and enable the mods again afterwards.</>,
              label: 'Move profiles', action: () => modsApi.adopt(item.installationId, installationId).then(() => undefined), done: 'Profiles moved; mods are disabled',
            })}>Move here</Button>}
          <Button size="sm" variant="outline" disabled={locked} aria-label={`Delete profiles of ${item.installationId}`} onClick={() => ask({
            title: 'Delete these profiles?',
            body: <>The profiles and code consent kept for {item.installationId} are deleted. Library mods stay.</>,
            label: 'Delete profiles', danger: true, action: () => modsApi.forgetDetached(item.installationId), done: 'Profiles deleted',
          })}><Trash2 /></Button>
        </span>
      </Row>)}
    </div>
  </section>
}
