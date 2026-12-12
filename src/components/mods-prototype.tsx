// Mods page prototype (v0.8, M06). Mocked data only: it is not part of the
// navigation and calls no IPC. Interactions change local state so the layout,
// wording and consent flow can be reviewed before the shared runtime
// contracts exist. See docs/MOD-MANAGEMENT-DESIGN.md.
import { Archive, Check, FolderOpen, Layers, ListOrdered, Package, RotateCcw, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button } from './ui/button'
import { Empty, formatBytes, formatDate, Header, Notice, Row, Select } from './shared'
import type { ConsentState, ConsentSubject, Declaration, ImportPreview, Issue, LibraryMod, ModsState, PackageProblem } from './mods-prototype-data'

const declarationLabel: Record<Declaration, string> = {
  thisRelease: 'Declared for this release',
  otherReleases: 'Unknown · declared for other releases',
  otherRuntimes: 'Unknown · declared for other runtimes',
  silent: 'Unknown · no declaration',
}

const blocking = (issue: Issue) => !(
  issue.kind === 'unknownCompatibility'
  || issue.kind === 'staleResolution'
  || (issue.kind === 'fileCollision' && issue.winner !== null)
)

function issueText(issue: Issue, name: (id: string) => string): string {
  switch (issue.kind) {
    case 'capabilityUnavailable': return 'Mods cannot be enabled for this installation.'
    case 'fileCollision': return issue.winner
      ? `${issue.path} is supplied by ${issue.mods.map(name).join(' and ')}; ${name(issue.winner)} is used.`
      : `${issue.path} is supplied by ${issue.mods.map(name).join(' and ')}. The runtime would load only one; choose which.`
    case 'fileFolderClash': return `${issue.path} is a file in one mod and a folder in another (${issue.mods.map(name).join(', ')}).`
    case 'missingDependency': return issue.installedButDisabled
      ? `${name(issue.id)} requires ${name(issue.requires)}, which is installed but disabled.`
      : `${name(issue.id)} requires ${issue.requires}, which is not in the library.`
    case 'declaredIncompatibility': return `${name(issue.id)} and ${name(issue.with)} declare that they are incompatible.`
    case 'structural': return `${name(issue.id)}: ${issue.path} — ${issue.detail}`
    case 'unknownCompatibility': return `${name(issue.id)}: compatibility with this release is unknown.`
    case 'consentRequired': return `${name(issue.id)} contains native code you have not allowed to run.`
    case 'staleResolution': return `A saved choice for ${issue.path} no longer applies.`
    case 'folderCaseMismatch': return `${issue.mods.map(name).join(' and ')} use the folders ${issue.spellings.join(' and ')}, which differ only in letter case. The runtime treats them as one folder.`
    case 'duplicateMod': return `${name(issue.id)} is enabled more than once.`
    case 'missingFromLibrary': return `${name(issue.id)} (${issue.digest.slice(0, 12)}) is no longer in the library. Import it again or remove it from this profile.`
  }
}

const problemText = (problem: PackageProblem): string => {
  switch (problem.kind) {
    case 'rejectedFile': return {
      installer: `${problem.path} is an installer or script. VI Launcher never runs it.`,
      protectedName: `${problem.path} would replace a module the runtime depends on.`,
      shaderReplacement: `${problem.path} would replace reviewed shaders.`,
      gameArchive: `${problem.path} is a game archive and cannot be loaded as a mod.`,
    }[problem.class]
    case 'notX64Plugin': return `${problem.path}: ${problem.detail}.`
    case 'nestedPlugin': return `${problem.path} is below the top folder, where the runtime does not load plugins.`
    case 'caseCollision': return `${problem.paths.join(' and ')} differ only in letter case.`
    case 'invalidManifest': return `vi-mod.json: ${problem.problems.join('; ')}`
    case 'noPlugins': return 'The folder contains no .dll or .asi plugin.'
  }
}

const consentLabel: Record<ConsentState, string> = {
  notRequired: 'No native code',
  granted: 'Allowed',
  required: 'Review code',
  changedSinceConsent: 'Changed · review again',
}

const validId = (value: string) => /^[A-Za-z0-9_-]{1,100}$/.test(value)

/** Import preview: nothing is copied until the user confirms. */
export function ImportPreviewPanel({ preview, onImport, onCancel }: {
  preview: ImportPreview
  onImport: (id: string) => void
  onCancel: () => void
}) {
  const [id, setId] = useState(preview.proposedId ?? '')
  const importable = preview.problems.length === 0 && validId(id) && !preview.existing
  return <section className="panel padded" aria-label="Import preview">
    <div className="section-title"><h2><FolderOpen size={18} /> Import preview</h2>
      <span className={preview.problems.length ? 'attention' : 'good'}>{preview.problems.length ? 'Cannot import' : 'Ready to import'}</span>
    </div>
    <div className="setting-list">
      <Row title="Source" description={`${preview.source.name}${preview.packageRoot ? ` · uses the folder ${preview.packageRoot}` : ''}`}>
        <span className="row-value mono">{preview.digest.slice(0, 12)}</span>
      </Row>
      <Row title="Mod id" description={preview.idEditable ? 'No vi-mod.json was found. Choose the id this mod is stored under.' : 'Declared by the mod in vi-mod.json.'}>
        <input aria-label="Mod id" value={id} readOnly={!preview.idEditable} onChange={event => setId(event.target.value)} />
      </Row>
    </div>
    {preview.existing && <Notice>This exact content is already in the library as {preview.existing}.</Notice>}
    {preview.otherVersions.length > 0 && <Notice>This adds a new version of {id}. Profiles keep using their current version until you update them, and code consent is asked again.</Notice>}
    {!validId(id) && <Notice error>A mod id may only contain letters, digits, - and _.</Notice>}
    {preview.problems.length > 0 && <ul className="setting-list" aria-label="Import problems">
      {preview.problems.map((problem, index) => <li key={index} className="flat-row compact">{problemText(problem)}</li>)}
    </ul>}
    <ul className="setting-list" aria-label="Files">
      {preview.files.map(file => <li key={file.path} className="flat-row compact"><span className="mono">{file.path}</span><span>{file.class} · {formatBytes(file.size)}</span></li>)}
    </ul>
    <p className="panel-note">The files are copied into the launcher's library. Nothing is run, and the original folder is not changed.</p>
    <div className="actions">
      <Button variant="outline" onClick={onCancel}>Cancel</Button>
      <Button disabled={!importable} onClick={() => onImport(id)}>Import to library</Button>
    </div>
  </section>
}

export function ModsPrototypePage({ initial, preview, subjects = {} }: {
  initial: ModsState
  preview?: ImportPreview
  subjects?: Record<string, ConsentSubject>
}) {
  const [state, setState] = useState(initial)
  const [profileId, setProfileId] = useState(initial.profiles[0]?.id ?? '')
  const [consentFor, setConsentFor] = useState<LibraryMod | null>(null)
  const [previewing, setPreviewing] = useState(false)
  const [imported, setImported] = useState('')
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => { if (consentFor && !dialog.current?.open) dialog.current?.showModal() }, [consentFor])

  const available = state.availability.state === 'available'
  const profile = state.profiles.find(item => item.id === profileId)
  const byId = (id: string) => state.library.find(mod => mod.id === id)
  const name = (id: string) => byId(id)?.name ?? id
  const issues = available ? state.issues : []
  const deployable = available && issues.every(issue => !blocking(issue))

  const updateProfileMod = (id: string, change: { enabled?: boolean; consent?: ConsentState }) => setState(current => ({
    ...current,
    profiles: current.profiles.map(item => item.id !== profileId ? item : {
      ...item, mods: item.mods.map(mod => mod.id === id ? { ...mod, ...change } : mod),
    }),
    issues: change.consent === 'granted' ? current.issues.filter(issue => !(issue.kind === 'consentRequired' && issue.id === id)) : current.issues,
  }))
  const subject = consentFor ? subjects[consentFor.id] : undefined
  const chooseWinner = (path: string, winner: string) => setState(current => ({
    ...current,
    issues: current.issues.map(issue => issue.kind === 'fileCollision' && issue.path === path ? { ...issue, winner } : issue),
  }))
  const closeConsent = () => { dialog.current?.close(); setConsentFor(null) }

  return <>
    <Header title="Mods" description={`${state.installation.runtimeName} · ${state.installation.root}`} actions={<>
      <Button variant="outline" disabled={!available || !preview} onClick={() => { setImported(''); setPreviewing(true) }}><FolderOpen /> Import folder</Button>
      <Button variant="outline" disabled={!available}><Archive /> Import archive</Button>
    </>} />

    {state.availability.state !== 'available' && <Notice>{state.availability.reason} Vanilla play is unaffected.</Notice>}
    {state.detached.length > 0 && <Notice>Mod profiles for {state.detached.length === 1 ? 'an installation that is' : `${state.detached.length} installations that are`} no longer found are kept unchanged ({state.detached.map(item => `${item.profiles} profile${item.profiles === 1 ? '' : 's'}`).join(', ')}). Relocate the installation to use them again; they are never deleted automatically.</Notice>}
    {imported && <Notice>{imported} was added to the library.</Notice>}
    {previewing && preview && <ImportPreviewPanel preview={preview} onCancel={() => setPreviewing(false)}
      onImport={id => { setPreviewing(false); setImported(id) }} />}

    <section className="panel padded" aria-label="Session type">
      <div className="section-title"><h2><Layers size={18} /> Session</h2>
        <span className={state.session ? 'attention' : 'good'}>{state.session ? 'Modded' : 'Vanilla'}</span>
      </div>
      <div className="segmented" aria-label="Session type">
        <button type="button" aria-pressed={state.session === null} onClick={() => setState(current => ({ ...current, session: null }))}>Vanilla</button>
        {state.profiles.map(item => <button type="button" key={item.id} aria-pressed={state.session === item.id}
          disabled={!available || !deployable}
          onClick={() => setState(current => ({ ...current, session: item.id }))}>{item.name}</button>)}
      </div>
      <p className="panel-note">{state.session
        ? <><ShieldAlert size={15} /> Modded sessions run user-supplied native code inside the runtime sandbox. A save snapshot is taken first.</>
        : <><ShieldCheck size={15} /> Vanilla uses the reviewed launch wrapper with mods disabled.</>}</p>
    </section>

    {available && <section className="panel padded" aria-label="Profile">
      <div className="section-title"><h2><Package size={18} /> Profile</h2>
        <Select aria-label="Mod profile" value={profileId} onChange={event => setProfileId(event.target.value)}>
          {state.profiles.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
        </Select>
      </div>
      {!profile?.mods.length && <Empty title="No mods in this profile" />}
      <div className="setting-list">
        {profile?.mods.map(entry => {
          const mod = byId(entry.id)
          if (!mod) return null
          return <Row key={mod.id} title={`${mod.name}${mod.version ? ` ${mod.version}` : ''}`}
            description={`${declarationLabel[mod.declaration]} · ${mod.plugins.join(', ')} · ${mod.digest.slice(0, 12)}`}>
            <span className="actions">
              {entry.consent === 'granted' || entry.consent === 'notRequired'
                ? <span className="subtag" title={entry.consent === 'granted' ? 'You allowed this exact version to run' : 'This version contains no native code'}><Check size={12} /> {consentLabel[entry.consent]}</span>
                : <Button size="sm" variant="outline" aria-label={`${consentLabel[entry.consent]}: ${mod.name}`} onClick={() => setConsentFor(mod)}>{consentLabel[entry.consent]}</Button>}
              <label className="check">
                <input type="checkbox" checked={entry.enabled} aria-label={`Enable ${mod.name}`}
                  onChange={event => updateProfileMod(mod.id, { enabled: event.target.checked })} /> Enabled
              </label>
            </span>
          </Row>
        })}
      </div>
    </section>}

    {available && <section className="panel padded" aria-label="Issues">
      <div className="section-title"><h2><ShieldAlert size={18} /> Conflicts and compatibility</h2>
        <span className={deployable ? 'good' : 'attention'}>{deployable ? 'Ready' : 'Action required'}</span>
      </div>
      {!issues.length && <Empty title="No issues found" />}
      <div className="setting-list">
        {issues.map((issue, index) => <Row key={`${issue.kind}-${index}`} title={blocking(issue) ? 'Blocks modded play' : 'Warning'} description={issueText(issue, name)}>
          {issue.kind === 'fileCollision'
            ? <Select aria-label={`Winner for ${issue.path}`} value={issue.winner ?? ''} onChange={event => chooseWinner(issue.path, event.target.value)}>
                <option value="" disabled>Choose a mod</option>
                {issue.mods.map(id => <option key={id} value={id}>{name(id)}</option>)}
              </Select>
            : <span className="row-value">{issue.kind === 'unknownCompatibility' ? 'Unknown' : ''}</span>}
        </Row>)}
      </div>
    </section>}

    {available && <section className="panel padded" aria-label="Load order">
      <div className="section-title"><h2><ListOrdered size={18} /> Load order</h2></div>
      <p className="panel-note">The runtime loads plugins in file-name order and cannot be reordered. Shown for reference.</p>
      <ol className="setting-list">
        {state.loadOrder.map(entry => <li key={entry.file} className="flat-row compact">
          <span className="mono">{entry.file}</span>
          <span>{name(entry.modId)}{entry.loadedBy ? ` · loaded by ${entry.loadedBy}` : ''}</span>
        </li>)}
      </ol>
    </section>}

    <section className="panel padded" aria-label="Library">
      <div className="section-title"><h2><Archive size={18} /> Library</h2><span>{state.library.length}</span></div>
      {!state.library.length && <Empty title="No mods imported" />}
      <div className="setting-list">
        {state.library.map(mod => <Row key={mod.id} title={mod.name}
          description={`${mod.version ?? 'No version'} · ${formatBytes(mod.bytes)} · ${mod.plugins.length} plugin${mod.plugins.length === 1 ? '' : 's'}, ${mod.dataFiles} data file${mod.dataFiles === 1 ? '' : 's'} · from ${mod.source} · ${formatDate(mod.imported)}`}>
          <Button size="sm" variant="outline" disabled={!available} aria-label={`Uninstall ${mod.name}`}><Trash2 /> Uninstall</Button>
        </Row>)}
      </div>
    </section>

    {available && <section className="panel padded" aria-label="Recovery">
      <div className="section-title"><h2><RotateCcw size={18} /> Recovery</h2></div>
      <p className="panel-note">Mods are staged outside the runtime and game folders. Rolling back switches to an earlier staged set; nothing is restored over your installation.</p>
      <div className="setting-list">
        {state.generations.map(generation => <Row key={generation.id} title={generation.current ? 'Current deployment' : 'Previous deployment'}
          description={`${formatDate(generation.created)} · ${generation.digest}`}>
          {generation.current
            ? <span className="row-value">In use</span>
            : <Button size="sm" variant="outline">Roll back</Button>}
        </Row>)}
      </div>
    </section>}

    <dialog ref={dialog} className="confirm-dialog" onClose={() => setConsentFor(null)} aria-label="Allow native code">
      {consentFor && <>
        <h2>Allow {consentFor.name} to run?</h2>
        <p>This mod contains native code ({consentFor.plugins.join(', ')}) that the runtime loads into the game process. It runs inside the runtime sandbox with access to this installation's saves and caches. VI Launcher does not review mods.</p>
        <p className="mono">Version {consentFor.digest}</p>
        {subject && <ul className="setting-list" aria-label="Code files">
          {subject.codeFiles.map(file => <li key={file.path} className="flat-row compact">
            <span className="mono">{file.path}</span>
            <span className="mono">{file.machine === 0x8664 ? 'x64' : 'unknown machine'} · {file.sha256.slice(0, 16)}</span>
          </li>)}
        </ul>}
        {subject?.declared
          ? <p>Declared by the mod, not verified: {subject.declared.name}{subject.declared.version ? ` ${subject.declared.version}` : ''}{subject.declared.authors.length ? ` by ${subject.declared.authors.join(', ')}` : ''}{subject.declared.homepage ? ` · ${subject.declared.homepage}` : ''}.</p>
          : <p>This mod has no vi-mod.json, so its author and version are unknown.</p>}
        <p>Your choice applies to this exact version and this installation only. Any change to its files or its declared details asks again.</p>
        <div className="actions">
          <Button variant="outline" onClick={closeConsent} autoFocus>Cancel</Button>
          <Button onClick={() => { updateProfileMod(consentFor.id, { consent: 'granted' }); closeConsent() }}>Allow this version</Button>
        </div>
      </>}
    </dialog>
  </>
}
