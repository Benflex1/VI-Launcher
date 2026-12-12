// Mods page (v0.8, M06). Organizing the mod library is always possible;
// activating mods (modded sessions, deployment) needs a reviewed and verified
// runtime contract, which no current runtime has. The backend enforces every
// rule shown here; the page only explains it. See docs/MOD-MANAGEMENT-DESIGN.md.
import { Archive, Check, FolderOpen, History, Layers, ListOrdered, Package, Plus, RefreshCw, RotateCcw, ShieldAlert, ShieldCheck, ShieldOff, Trash2, Unlink } from 'lucide-react'
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { Button } from './ui/button'
import { Empty, formatBytes, formatDate, Header, Notice, PathField, Row, Select, type Run } from './shared'
import {
  modsApi, type Availability, type ConsentRequest, type ConsentState, type Declaration, type Edit, type InstallationView,
  type IntegrityProblem, type IssueView, type ModsView, type PackageProblem, type PreviewView, type ProfileView, type SourceKind,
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
    case 'available': return availability.verification === 'candidate' ? 'Mod acceptance candidate' : 'Mods are supported'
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
    case 'hiddenExecutable': return `${problem.path} starts like a Windows program but has a data file name. It would not be listed as code when you allow the mod to run, so the package is refused.`
    case 'nestedPlugin': return `${problem.path} is below the top folder, where the runtime does not load plugins.`
    case 'caseCollision': return `${problem.paths.join(' and ')} differ only in letter case.`
    case 'invalidManifest': return `vi-mod.json: ${problem.problems.join('; ')}`
    case 'noPlugins': return 'The package contains no .dll or .asi plugin.'
  }
}

const validId = (value: string) => /^[A-Za-z0-9_-]{1,100}$/.test(value)
const slug = (name: string) => name.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 64)
const short = (digest: string) => digest.slice(0, 12)

type Confirm = { title: string; body: ReactNode; label: string; danger?: boolean; action: () => Promise<void>; done?: string }

/** Import preview: nothing is copied until the user confirms. */
export function ImportPreviewPanel({ preview, disabled, onImport, onCancel }: {
  preview: PreviewView
  disabled: boolean
  onImport: (id: string | null) => void
  onCancel: () => void
}) {
  const [id, setId] = useState(preview.proposedId ?? '')
  const blocked = preview.problems.length > 0
  const importable = !blocked && validId(id)
  const panel = useRef<HTMLElement>(null)
  // The preview usually starts from the library at the bottom of the page.
  useEffect(() => { panel.current?.scrollIntoView?.({ block: 'start', behavior: 'smooth' }) }, [])
  return <section ref={panel} className="panel padded mods-preview" aria-label="Import preview">
    <div className="section-title"><h2><FolderOpen size={18} /> Import preview</h2>
      <span className={blocked ? 'attention' : 'good'}>{blocked ? 'Cannot import' : preview.existing ? 'Already in library' : 'Ready to import'}</span>
    </div>
    <div className="setting-list">
      <Row title={preview.source.kind === 'archive' ? 'Archive' : 'Folder'} description={`${preview.source.name}${preview.packageRoot ? ` · uses the folder ${preview.packageRoot}` : ''} · ${preview.files.length} file${preview.files.length === 1 ? '' : 's'}, ${formatBytes(preview.totalBytes)}`}>
        <span className="row-value mono" title={preview.digest}>{short(preview.digest)}</span>
      </Row>
      <Row title="Mod id" description={preview.idEditable ? 'No vi-mod.json was found. Choose the id this mod is stored under.' : 'Declared by the mod in vi-mod.json.'}>
        <input className="text-input" aria-label="Mod id" value={id} readOnly={!preview.idEditable} onChange={event => setId(event.target.value)} />
      </Row>
      {preview.manifest && <Row title={`${preview.manifest.name}${preview.manifest.version ? ` ${preview.manifest.version}` : ''}`}
        description={`Declared by the mod, not verified${preview.manifest.authors.length ? ` · by ${preview.manifest.authors.join(', ')}` : ''}${preview.manifest.description ? ` · ${preview.manifest.description}` : ''}`}>
        <span className="row-value">vi-mod.json</span>
      </Row>}
    </div>
    {preview.existing && <Notice>This exact content is already in the library as {preview.existing}. Importing again changes nothing.</Notice>}
    {preview.otherVersions.length > 0 && <Notice>This adds a new version of {id}. Profiles keep their current version until you update them, and code consent is asked again.</Notice>}
    {!blocked && !validId(id) && <Notice error>A mod id may only contain letters, digits, - and _.</Notice>}
    {blocked && <ul className="setting-list mods-problems" aria-label="Import problems">
      {preview.problems.map((problem, index) => <li key={index} className="flat-row compact"><ShieldAlert size={15} /> <span>{problemText(problem)}</span></li>)}
    </ul>}
    <ul className="setting-list mod-files" aria-label="Files">
      {preview.files.map(file => <li key={file.path} className="flat-row compact"><span className="mono">{file.path}</span><span>{fileClass(file.class)} · {formatBytes(file.size)}</span></li>)}
    </ul>
    <p className="panel-note">The files are copied into the launcher's library. Nothing is run, and the original {preview.source.kind} is not changed.</p>
    <div className="actions">
      <Button variant="outline" onClick={onCancel}>Cancel</Button>
      <Button disabled={!importable || disabled} onClick={() => onImport(preview.idEditable ? id : null)}>Import to library</Button>
    </div>
  </section>
}

const fileClass = (value: string) => ({
  nativePlugin: 'Plugin (runs code)', nestedLibrary: 'Library (runs code)', data: 'Data', manifest: 'Manifest',
  installer: 'Installer (rejected)', protectedName: 'Protected name (rejected)', shaderReplacement: 'Shader (rejected)', gameArchive: 'Game archive (rejected)',
} as Record<string, string>)[value] ?? value

function AvailabilityPanel({ installation }: { installation: InstallationView }) {
  const { availability } = installation
  if (availability.state === 'available' && availability.verification === 'candidate') {
    return <section className="panel padded mods-availability" aria-label="Mod support">
      <div className="section-title"><h2><ShieldOff size={18} /> {unavailableTitle(availability)}</h2><span className="attention">Not verified</span></div>
      <p className="panel-note flow">This development build enables an unverified mod contract for internal acceptance testing only. It has not passed real-runtime acceptance and is not known to be compatible or safe. Use disposable saves.</p>
      <p className="panel-note">Mods are staged outside the runtime and game folders and mounted read-only. Native code runs only after you allow each exact version.</p>
    </section>
  }
  if (availability.state === 'available') {
    return <section className="panel padded mods-availability" aria-label="Mod support">
      <div className="section-title"><h2><ShieldCheck size={18} /> {unavailableTitle(availability)}</h2><span className="good">Reviewed contract</span></div>
      <p className="panel-note">Mods are staged outside the runtime and game folders and mounted read-only. Native code runs only after you allow each exact version.</p>
    </section>
  }
  return <section className="panel padded mods-availability" aria-label="Mod support">
    <div className="section-title"><h2><ShieldOff size={18} /> {unavailableTitle(availability)}</h2><span className="attention">Organize only</span></div>
    <p className="panel-note flow">{availability.reason}</p>
    <ul className="mods-can" aria-label="What you can do">
      <li><Check size={14} /> Import mods, check them for problems and keep several versions</li>
      <li><Check size={14} /> Prepare profiles, resolve conflicts and review the load order</li>
      <li><ShieldOff size={14} /> Mods are never deployed or loaded for this installation</li>
      <li><ShieldCheck size={14} /> Vanilla play is unaffected</li>
    </ul>
  </section>
}

export function ModsPage({ pending, running, run }: { pending: boolean; running: boolean; run: Run }) {
  const [view, setView] = useState<ModsView | null>(null)
  const [loadError, setLoadError] = useState('')
  const [profileId, setProfileId] = useState('')
  const [source, setSource] = useState<{ kind: SourceKind; path: string }>({ kind: 'folder', path: '' })
  const [preview, setPreview] = useState<{ path: string; data: PreviewView } | null>(null)
  const [consent, setConsent] = useState<{ digest: string; name: string; request: ConsentRequest } | null>(null)
  const [confirm, setConfirm] = useState<Confirm | null>(null)
  const [integrity, setIntegrity] = useState<IntegrityProblem[] | null>(null)
  const [newProfile, setNewProfile] = useState('')
  const [rename, setRename] = useState('')
  const [addDigest, setAddDigest] = useState('')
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
  const profile: ProfileView | undefined = profiles?.profiles.find(item => item.id === profileId) ?? profiles?.profiles[0]
  useEffect(() => { if (profile && profile.id !== profileId) setProfileId(profile.id) }, [profile, profileId])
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
    setPreview({ path, data: await modsApi.preview(path, kind) })
  })
  const openConsent = (digest: string, name: string) => installationId && run(async () => {
    setConsent({ digest, name, request: await modsApi.consentRequest(installationId, digest) })
  })

  if (!view) return <>
    <Header title="Mods" description="Organize mod packages for each runtime installation." />
    {loadError ? <Notice error>{loadError}</Notice> : <Empty title="Reading the mod library…" />}
  </>

  const inProfile = new Map(profile?.mods.map(mod => [mod.id, mod]) ?? [])
  const addable = library.flatMap(mod => mod.versions.map(version => ({ mod, version })))
    .filter(({ mod }) => !inProfile.has(mod.id))

  return <>
    <Header title="Mods" description={installation ? `${installation.name} ${installation.version}` : 'Organize mod packages for each runtime installation.'} actions={<>
      <Button variant="outline" disabled={locked || !library.length} onClick={() => void run(async () => { setIntegrity(await modsApi.verifyLibrary()) })}><RefreshCw /> Verify library</Button>
    </>} />

    {running && <Notice>A session is running. Mod changes wait until it ends; the running session is not affected.</Notice>}
    {view.problem && <Notice error>Mod profiles cannot be read: {view.problem} Profiles cannot be changed until the file is repaired or restored from a migration backup. The library and vanilla play are unaffected.</Notice>}
    {integrity && (integrity.length
      ? <Notice error>{integrity.length} library version{integrity.length === 1 ? ' was' : 's were'} modified on disk: {integrity.map(item => `${nameOf(item.id)} (${short(item.digest)})`).join(', ')}. They cannot be allowed to run or deployed. Remove them and import them again.</Notice>
      : <Notice>Every library version matches what was imported.</Notice>)}

    {view.installations.length > 1 && <section className="panel padded" aria-label="Installation">
      <Row title="Installation" description="Profiles, consent and deployments belong to one installation. Nothing is shared or copied between installations.">
        <Select aria-label="Installation" value={installationId ?? ''} onChange={event => void load(event.target.value).catch(error => setLoadError(String(error)))}>
          {view.installations.map(item => <option key={item.installationId} value={item.installationId}>
            {item.name} {item.version}{item.active ? ' · active' : ''}{item.supported ? '' : ' · organize only'}
          </option>)}
        </Select>
      </Row>
    </section>}
    {!view.installations.length && <Notice>No runtime installation was found. You can still import mods into the library; profiles need an installation.</Notice>}
    {installation && <AvailabilityPanel installation={installation} />}

    {view.detached.length > 0 && <section className="panel padded" aria-label="Detached profiles">
      <div className="section-title"><h2><Unlink size={18} /> Profiles of missing installations</h2><span>{view.detached.length}</span></div>
      <p className="panel-note">These installations are no longer found. Their profiles are kept unchanged and never deleted automatically. If the runtime only moved, relocate it on the Runtimes page and its profiles return. To forget an installation there, delete its profiles here first.</p>
      <div className="setting-list">
        {view.detached.map(item => <Row key={item.installationId} title={`${item.runtimeId} · ${item.profiles.join(', ')}`}
          description={`${item.root ? `${item.root} · ` : ''}${item.profiles.length} profile${item.profiles.length === 1 ? '' : 's'} · ${item.enabledMods} enabled mod${item.enabledMods === 1 ? '' : 's'} · ${item.consents} code consent${item.consents === 1 ? '' : 's'} · ${item.installationId}`}>
          <span className="actions">
            {installationId && <Button size="sm" variant="outline" disabled={locked || (installation?.profiles ?? 0) > 0}
              title={(installation?.profiles ?? 0) > 0 ? 'The selected installation already has profiles; nothing is merged.' : undefined}
              onClick={() => ask({
                title: `Move these profiles to ${installation?.name ?? 'this installation'}?`,
                body: <>Every mod in them is disabled and all code consent is cleared, because this is a different installation. Review and enable the mods again afterwards. Their old deployments are removed.</>,
                label: 'Move profiles', action: () => modsApi.adopt(item.installationId, installationId).then(() => undefined), done: 'Profiles moved; mods are disabled',
              })}>Move here</Button>}
            <Button size="sm" variant="outline" disabled={locked} aria-label={`Delete profiles of ${item.installationId}`} onClick={() => ask({
              title: 'Delete these profiles?',
              body: <>The profiles, code consent and deployments kept for {item.installationId} are deleted. Library mods stay.</>,
              label: 'Delete profiles', danger: true, action: () => modsApi.forgetDetached(item.installationId), done: 'Profiles deleted',
            })}><Trash2 /></Button>
          </span>
        </Row>)}
      </div>
    </section>}

    {preview && <ImportPreviewPanel key={preview.data.digest} preview={preview.data} disabled={locked} onCancel={() => setPreview(null)}
      onImport={id => void act(async () => {
        await modsApi.import(preview.path, preview.data.source.kind, preview.data.digest, id)
        setPreview(null)
        setSource(current => ({ ...current, path: '' }))
      }, preview.data.existing ? 'Already in the library' : 'Added to the library')} />}

    {installation && profiles && <section className="panel padded" aria-label="Profiles">
      <div className="section-title"><h2><Package size={18} /> Profiles</h2>
        {profiles.profiles.length > 0 && <Select aria-label="Mod profile" value={profile?.id ?? ''} onChange={event => setProfileId(event.target.value)}>
          {profiles.profiles.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
        </Select>}
      </div>
      <div className="setting-list">
        {(supported || profiles.selected) && <Row title="Session type" description={supported
          ? 'Choose what Play starts for this installation. Modded sessions use their own saves.'
          : 'Vanilla only: this installation cannot load mods.'}>
          <div className="segmented" role="group" aria-label="Session type">
            <button type="button" aria-pressed={!profiles.selected} disabled={locked} onClick={() => void edit({ action: 'select', profile: null })}>Vanilla</button>
            {supported && profiles.profiles.map(item => <button type="button" key={item.id} aria-pressed={profiles.selected === item.id}
              disabled={locked || !item.plan.deployable} onClick={() => void edit({ action: 'select', profile: item.id })}>{item.name}</button>)}
          </div>
        </Row>}
        <Row title="New profile" description="A named set of mods for this installation.">
          <span className="actions">
            <input className="text-input" aria-label="New profile name" placeholder="Profile name" value={newProfile} onChange={event => setNewProfile(event.target.value)} />
            <Button size="sm" disabled={locked || !slug(newProfile) || slug(newProfile) === 'vanilla'} onClick={() => void edit(
              { action: 'createProfile', profile: slug(newProfile), name: newProfile.trim() }, 'Profile created',
            ).then(() => { setProfileId(slug(newProfile)); setNewProfile('') })}><Plus /> Create</Button>
          </span>
        </Row>
      </div>
      {!profiles.profiles.length && <Empty title="No profiles yet">Create a profile, then add mods from the library.</Empty>}
      {profile && <>
        <div className="setting-list mods-profile">
          {profile.mods.map(mod => <Row key={mod.id} title={`${mod.name}${mod.version ? ` ${mod.version}` : ''}`}
            description={mod.missing ? `Missing from the library (${short(mod.digest)})` : `${mod.declaration ? declarationLabel[mod.declaration] : ''} · ${mod.plugins.join(', ') || 'no plugins'} · ${short(mod.digest)}`}>
            <span className="actions">
              {mod.newer && <Button size="sm" variant="outline" disabled={locked} aria-label={`Update ${mod.name}`}
                onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: mod.newer! }, 'Updated; review its code again')}>Update</Button>}
              {mod.consent && (mod.consent === 'notRequired'
                ? <span className="subtag" title="This version contains no native code"><Check size={12} /> {consentLabel[mod.consent]}</span>
                : <Button size="sm" variant={mod.consent === 'granted' ? 'ghost' : 'outline'} disabled={locked} aria-label={`${consentLabel[mod.consent]}: ${mod.name}`}
                  onClick={() => void openConsent(mod.digest, mod.name)}>
                  {mod.consent === 'granted' ? <ShieldCheck /> : <ShieldAlert />} {consentLabel[mod.consent]}
                </Button>)}
              <label className="check">
                <input type="checkbox" checked={mod.enabled} disabled={locked} aria-label={`Enable ${mod.name}`}
                  onChange={event => void edit({ action: 'setEnabled', profile: profile.id, modId: mod.id, enabled: event.target.checked })} /> Enabled
              </label>
              <Button size="sm" variant="ghost" disabled={locked} aria-label={`Remove ${mod.name} from profile`}
                onClick={() => void edit({ action: 'removeMod', profile: profile.id, modId: mod.id }, 'Removed from the profile')}><Trash2 /></Button>
            </span>
          </Row>)}
          {!profile.mods.length && <Empty title="No mods in this profile" />}
          <Row title="Add a mod" description="Mods are added disabled.">
            <span className="actions">
              <Select aria-label="Mod to add" value={addDigest} onChange={event => setAddDigest(event.target.value)}>
                <option value="">{addable.length ? 'Choose a library mod' : 'No other library mods'}</option>
                {addable.map(({ mod, version }) => <option key={version.digest} value={version.digest}>{mod.name}{version.version ? ` ${version.version}` : ''} · {short(version.digest)}</option>)}
              </Select>
              <Button size="sm" disabled={locked || !addDigest} onClick={() => void edit({ action: 'addMod', profile: profile.id, digest: addDigest }, 'Added to the profile').then(() => setAddDigest(''))}><Plus /> Add</Button>
            </span>
          </Row>
          <Row title="Profile" description={`Created ${formatDate(profile.created)} · ${profile.mods.filter(mod => mod.enabled).length} of ${profile.mods.length} enabled`}>
            <span className="actions">
              <input className="text-input" aria-label="Profile name" placeholder={profile.name} value={rename} onChange={event => setRename(event.target.value)} />
              <Button size="sm" variant="outline" disabled={locked || !rename.trim()} onClick={() => void edit({ action: 'renameProfile', profile: profile.id, name: rename.trim() }, 'Profile renamed').then(() => setRename(''))}>Rename</Button>
              <Button size="sm" variant="outline" disabled={locked} aria-label={`Delete profile ${profile.name}`} onClick={() => ask({
                title: `Delete ${profile.name}?`,
                body: <>The profile and its deployments are deleted. Library mods and code consent stay.</>,
                label: 'Delete profile', danger: true, action: () => modsApi.edit(installation.installationId, { action: 'deleteProfile', profile: profile.id }), done: 'Profile deleted',
              })}><Trash2 /></Button>
            </span>
          </Row>
        </div>
      </>}
    </section>}

    {profile && <section className="panel padded" aria-label="Conflicts and compatibility">
      <div className="section-title"><h2><ShieldAlert size={18} /> Conflicts and compatibility</h2>
        <span className={supported && profile.plan.deployable ? 'good' : 'attention'}>{!supported ? 'Organize only' : profile.plan.deployable ? 'Ready' : 'Action required'}</span>
      </div>
      {!profile.plan.issues.length && <Empty title="No issues found" />}
      <div className="setting-list">
        {profile.plan.issues.map((issue, index) => <Row key={`${issue.kind}-${index}`} title={issue.kind === 'capabilityUnavailable' ? 'Not available here' : issue.blocking ? (supported ? 'Blocks deployment' : 'Would block deployment') : issue.kind === 'fileCollision' ? 'Resolved' : 'Warning'} description={issueText(issue, nameOf)}>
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

    {profile && <section className="panel padded" aria-label="Load order">
      <div className="section-title"><h2><ListOrdered size={18} /> Effective load order</h2><span>{profile.plan.staged} file{profile.plan.staged === 1 ? '' : 's'} staged</span></div>
      <p className="panel-note">{supported
        ? 'The runtime loads plugins by file name and cannot be reordered. Shown for reference.'
        : 'This runtime does not load these mods. The order shown is by file name, for reference.'}</p>
      {!profile.plan.loadOrder.length && <Empty title="No plugins are enabled" />}
      <ol className="setting-list">
        {profile.plan.loadOrder.map((entry, index) => <li key={entry.file} className="flat-row compact">
          <span className="mono">{index + 1}. {entry.file}</span>
          <span>{nameOf(entry.modId)}{entry.loadedBy ? ` · loaded by ${entry.loadedBy}` : ''}</span>
        </li>)}
      </ol>
    </section>}

    {profile && installation && <section className="panel padded" aria-label="Deployment and recovery">
      <div className="section-title"><h2><Layers size={18} /> Deployment and recovery</h2>
        <span className={profile.deployment ? 'good' : ''}>{profile.deployment ? `Live: ${profile.deployment.current.name}` : 'Not deployed'}</span>
      </div>
      <p className="panel-note">Mods are copied into the launcher's own folder, never into the runtime or game. Rolling back switches to the previous copy; nothing is restored over your installation.</p>
      {profile.deploymentProblem && <Notice error>{profile.deploymentProblem}</Notice>}
      <div className="setting-list">
        {profile.deployment && <>
          <Row title="Current deployment" description={`${profile.deployment.current.name} · ${formatDate(profile.deployment.current.created)} · ${profile.deployment.current.files} files · ${short(profile.deployment.current.digest)}`}>
            <span className="actions">
              <Button size="sm" variant="outline" disabled={locked} onClick={() => void act(() => modsApi.verifyDeployment(installation.installationId, profile.id), 'Deployment verified')}><RefreshCw /> Verify</Button>
              <Button size="sm" variant="outline" disabled={locked} onClick={() => ask({
                title: 'Remove this deployment?', body: <>Every deployed copy of {profile.name} is removed. The profile and library stay.</>,
                label: 'Remove deployment', danger: true, action: () => modsApi.undeploy(installation.installationId, profile.id), done: 'Deployment removed',
              })}><Trash2 /> Remove</Button>
            </span>
          </Row>
          {profile.deployment.previous && <Row title="Previous deployment" description={`${profile.deployment.previous.name} · ${formatDate(profile.deployment.previous.created)} · ${profile.deployment.previous.files} files`}>
            <Button size="sm" variant="outline" disabled={locked} onClick={() => void act(() => modsApi.rollback(installation.installationId, profile.id), 'Rolled back')}><RotateCcw /> Roll back</Button>
          </Row>}
        </>}
        <Row title="Deploy profile" description={!supported ? 'Needs a reviewed and verified mod contract for this runtime.' : profile.plan.deployable ? 'Builds a new verified copy; the current one is kept for rollback.' : 'Resolve the issues above first.'}>
          <Button disabled={locked || !supported || !profile.plan.deployable} onClick={() => void act(() => modsApi.deploy(installation.installationId, profile.id), 'Profile deployed')}><History /> Deploy</Button>
        </Row>
      </div>
    </section>}

    <section className="panel padded" aria-label="Library">
      <div className="section-title"><h2><Archive size={18} /> Library</h2><span>{library.length} mod{library.length === 1 ? '' : 's'}</span></div>
      <div className="setting-list">
        <Row title="Import" description="Choose a mod folder or a .zip, .tar.gz or .tgz archive. You see what it contains before anything is copied.">
          <span className="actions mods-import">
            <div className="segmented" aria-label="Import source">
              <button type="button" aria-pressed={source.kind === 'folder'} onClick={() => setSource({ kind: 'folder', path: '' })}>Folder</button>
              <button type="button" aria-pressed={source.kind === 'archive'} onClick={() => setSource({ kind: 'archive', path: '' })}>Archive</button>
            </div>
            <PathField ariaLabel={source.kind === 'folder' ? 'Mod folder' : 'Mod archive'} kind={source.kind === 'folder' ? 'directory' : 'archive'}
              value={source.path} onChange={path => setSource(current => ({ ...current, path }))} disabled={locked} placeholder="/path/to/mod" />
            <Button size="sm" disabled={locked || !source.path} onClick={() => void startPreview(source.kind, source.path)}>Preview</Button>
          </span>
        </Row>
      </div>
      {!library.length && <Empty title="No mods imported">Imported mods stay in the launcher's library until you remove them.</Empty>}
      {library.map(mod => <details key={mod.id} className="mods-library-item" open={library.length <= 3}>
        <summary><strong>{mod.name}</strong><span>{mod.versions.length} version{mod.versions.length === 1 ? '' : 's'} · {mod.id}</span></summary>
        <div className="setting-list">
          {mod.versions.map((version, index) => {
            const used = version.usedBy.length > 0 || version.deployed
            const current = inProfile.get(mod.id)
            return <Row key={version.digest} title={`${version.version ?? 'No version label'}${index === 0 ? ' · newest' : ''}`}
              description={`${formatBytes(version.totalBytes)} · ${version.plugins.length} plugin${version.plugins.length === 1 ? '' : 's'}, ${version.dataFiles} data file${version.dataFiles === 1 ? '' : 's'} · from ${version.source.kind} ${version.source.name} · ${formatDate(version.importedAt)} · ${short(version.digest)}${version.usedBy.length ? ` · used by ${version.usedBy.map(use => `${use.profile}${use.detached ? ' (missing installation)' : ''}`).join(', ')}` : ''}${version.deployed ? ' · deployed' : ''}`}>
              <span className="actions">
                {profile && !current && <Button size="sm" variant="outline" disabled={locked} onClick={() => void edit({ action: 'addMod', profile: profile.id, digest: version.digest }, 'Added to the profile')}><Plus /> Add to {profile.name}</Button>}
                {profile && current && current.digest !== version.digest && <Button size="sm" variant="outline" disabled={locked}
                  onClick={() => void edit({ action: 'updateMod', profile: profile.id, digest: version.digest }, 'Version changed; review its code again')}>Use this version</Button>}
                <Button size="sm" variant="ghost" disabled={locked || used} aria-label={`Uninstall ${mod.name} ${version.version ?? short(version.digest)}`}
                  title={used ? 'Remove it from every profile and deployment first.' : 'Remove this version from the library'}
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
