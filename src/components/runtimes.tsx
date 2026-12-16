import { Box, Check, ChevronDown, ExternalLink, FolderOpen, HardDrive, RefreshCw, ShieldCheck, SlidersHorizontal, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { api, type InstallOutcome, type Runtime, type Setup } from '@/lib/api'
import { catalogue, fallbackNotice } from '@/lib/catalogue'
import { pickPath } from '@/lib/picker'
import { Button } from './ui/button'
import { DetachedPanel } from './library'
import { InstallRuntimes, TrustWarning } from './runtime-install'
import { BusyButton, Header, Notice, PathField, Row, Select, WebLink } from './shared'

/** The prefix of every descriptor a one-click install wrote. */
const INSTALLED = 'Installed by VI Launcher from '
/** The prefix of every descriptor a build from source wrote. */
const BUILT = 'Built by VI Launcher from '

export function RuntimesPage({ setup, pending, active, select, refresh, installation, importRuntime, onInstalled, open }: {
  setup: Setup; pending: boolean; active: boolean
  select: (id: string) => void; refresh: () => void
  installation: (id: string, root: string) => void
  importRuntime: (folder: string, descriptor?: string, trusted?: boolean) => void
  onInstalled: (outcome: InstallOutcome, fresh: boolean) => Promise<void>
  open: (page: 'Graphics' | 'Saves') => void
}) {
  const [folder, setFolder] = useState('')
  const [descriptor, setDescriptor] = useState('')
  const [importing, setImporting] = useState<{ folder: string; descriptor?: string } | null>(null)
  // Kept here, not in the panel: a successful relocation usually resolves the
  // last missing installation, which unmounts the panel on refresh.
  const [relocation, setRelocation] = useState<{ text: string; error: boolean } | null>(null)
  const chooseFolder = async () => {
    const chosen = await pickPath({ kind: 'directory', title: 'Choose a runtime folder' })
    if (chosen) setImporting({ folder: chosen })
  }
  const locked = pending || active

  return <>
    <Header title="Runtimes" description="The programs that run the game. Install one in a click or use one you already have."
      actions={<BusyButton variant="outline" busy={pending} onClick={refresh}><RefreshCw /> Rescan</BusyButton>} />

    {setup.runtimes.length > 0 && <div className="runtime-list">
      {setup.runtimes.map(runtime => <RuntimeCard key={`${runtime.id}:${runtime.root}`} runtime={runtime} setup={setup}
        selected={setup.prefs.selected === runtime.id} locked={locked}
        select={select} installation={installation} open={open} />)}
    </div>}

    {!setup.mock && <InstallRuntimes disabled={locked} onInstalled={onInstalled} onDeleted={refresh} />}

    <section className="panel padded" aria-label="Use a runtime you already have">
      <div className="setting-list">
        <Row title="Use a runtime you already have" description="Choose its folder. A folder with a vi-runtime.json descriptor or a supported layout is used in place.">
          <Button size="sm" variant="outline" disabled={locked || importing !== null} onClick={() => void chooseFolder()}><FolderOpen size={14} /> Choose folder…</Button>
        </Row>
      </div>
      {importing && <TrustWarning name={`the runtime in ${importing.folder}`} confirm="I trust it, import"
        onConfirm={() => { importRuntime(importing.folder, importing.descriptor, true); setImporting(null) }}
        onCancel={() => setImporting(null)} />}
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
            <Button size="sm" variant="outline" disabled={locked || !folder.trim()}
              onClick={() => setImporting({ folder: folder.trim(), descriptor: descriptor.trim() || undefined })}>Import runtime</Button>
          </div>
        </div>
      </details>
    </section>

    {relocation && setup.detached.length === 0 && <Notice error={relocation.error}>{relocation.text}</Notice>}
    {setup.detached.length > 0 && <DetachedPanel setup={setup} pending={locked} refresh={refresh}
      message={relocation} setMessage={setRelocation} />}
  </>
}

/** Where a runtime came from, in a few words, and the page that says more. */
function source(runtime: Runtime): { text: string; link?: { href: string; label: string } } {
  const repo = runtime.upstream?.replace('https://', '')
  if ((runtime.provenance.startsWith(INSTALLED) || runtime.provenance.startsWith(BUILT)) && runtime.upstream) {
    const text = runtime.provenance.startsWith(BUILT) ? `Built from source of ${repo}` : `Installed from ${repo}`
    return { text, link: { href: `${runtime.upstream}/releases/tag/${runtime.version}`, label: 'Release notes' } }
  }
  if (runtime.trust === 'official') return { text: 'Reviewed build bundled with VI Launcher' }
  if (runtime.trust === 'legacy') return { text: 'Carried over from an earlier VI Launcher setup' }
  return { text: 'Imported from your folder' }
}

/** One line that says whether Play can start the runtime. */
function readiness(runtime: Runtime): { tone: 'good' | 'warn'; text: string } | null {
  if (runtime.needsAcceptance || runtime.wrapperChanged) return { tone: 'warn', text: runtime.trust === 'official'
    ? 'Its executable is not the reviewed build. Play asks once before it runs.'
    : 'Its files changed since you trusted it. Play asks once before it runs.' }
  if (runtime.launchIssue) return null
  if (runtime.trust === 'official') return { tone: 'good', text: 'Ready · matches the reviewed build' }
  if (runtime.family === 'Mock') return { tone: 'good', text: 'Ready · synthetic runtime' }
  return { tone: 'good', text: 'Ready · you trusted this build' }
}

function RuntimeCard({ runtime, setup, selected, locked, select, installation, open }: {
  runtime: Runtime; setup: Setup; selected: boolean; locked: boolean
  select: (id: string) => void; installation: (id: string, root: string) => void
  open: (page: 'Graphics' | 'Saves') => void
}) {
  const [problem, setProblem] = useState('')
  const origin = source(runtime)
  const ready = readiness(runtime)
  const mods = catalogue(runtime).find(tag => tag.id.startsWith('mods') || tag.id === 'no-mods')
  const fallback = fallbackNotice(setup, runtime.id)
  const installations = setup.installations.filter(item => item.runtimeId === runtime.id)
  const openFolder = () => api.openRuntimeFolder(runtime.id).catch(error => setProblem(String(error)))

  return <article className={`panel runtime-card ${selected ? 'selected' : ''}`} aria-label={runtime.name}>
    <header className="runtime-head">
      <Box size={20} aria-hidden />
      <div>
        <h2>{runtime.name}{runtime.version && <span className="runtime-version">{runtime.version}</span>}</h2>
        <p>{origin.text}</p>
      </div>
      {selected
        ? <span className="status-chip good"><Check size={12} /> In use</span>
        : <Button size="sm" variant="outline" disabled={locked} onClick={() => select(runtime.id)}>Use this runtime</Button>}
    </header>

    {runtime.launchIssue && !runtime.needsAcceptance && !runtime.wrapperChanged && <Notice error>{runtime.launchIssue}</Notice>}
    {ready && <p className={`runtime-ready ${ready.tone}`}>
      {ready.tone === 'good' ? <ShieldCheck size={15} /> : <TriangleAlert size={15} />} {ready.text}
      {mods && <span className={`runtime-mods ${mods.tone}`} title={mods.detail}>{mods.id === 'mods' ? 'Mods supported' : 'No mods'}</span>}
    </p>}
    {fallback && <Notice>{fallback}</Notice>}
    {problem && <Notice error>{problem}</Notice>}

    <nav className="runtime-links" aria-label={`${runtime.name} links`}>
      {selected && <button type="button" onClick={() => open('Graphics')}><SlidersHorizontal size={14} /> Graphics</button>}
      {selected && <button type="button" onClick={() => open('Saves')}><HardDrive size={14} /> Saves</button>}
      {runtime.family !== 'Mock' && <button type="button" onClick={() => void openFolder()}><FolderOpen size={14} /> Open folder</button>}
      {runtime.upstream && <WebLink href={runtime.upstream} onError={setProblem}><ExternalLink size={14} /> Project page</WebLink>}
      {origin.link && <WebLink href={origin.link.href} onError={setProblem}><ExternalLink size={14} /> {origin.link.label}</WebLink>}
    </nav>

    {installations.length > 1 && <Row title="Installation" description="Several copies of this runtime were found. Play uses the one chosen here.">
      <Select aria-label="Runtime installation" value={installations.find(item => item.active)?.root} disabled={locked}
        onChange={event => installation(runtime.id, event.target.value)}>
        {installations.map(item => <option key={item.root} value={item.root}>{item.version} · {item.root}</option>)}
      </Select>
    </Row>}

    <details className="runtime-details">
      <summary>Details <ChevronDown size={14} /></summary>
      <dl className="facts">
        <div className="fact-full"><dt>Folder</dt><dd className="mono">{runtime.root}</dd></div>
        <div><dt>Revision</dt><dd>{runtime.revision}</dd></div>
        <div><dt>Save profile</dt><dd>{runtime.profile}</dd></div>
        <div><dt>Shader cache</dt><dd>{runtime.cacheCompatibility} · {runtime.cache}</dd></div>
        {mods && <div><dt>Mods</dt><dd>{mods.detail}</dd></div>}
        {runtime.hash && <div className="fact-full"><dt>Executable SHA-256</dt><dd className="mono">{runtime.hash}</dd></div>}
        {runtime.trust === 'official' && runtime.expectedHash && runtime.expectedHash !== runtime.hash &&
          <div className="fact-full"><dt>Reviewed SHA-256</dt><dd className="mono">{runtime.expectedHash}</dd></div>}
      </dl>
    </details>
  </article>
}
