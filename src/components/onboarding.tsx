import { useState } from 'react'
import { ArrowRight, Check, FolderOpen, FolderPlus, HardDrive, Import, RefreshCw, ShieldCheck } from 'lucide-react'
import { api, type LegacyReport, type Setup } from '@/lib/api'
import { describeFolder, missingFolders, type FolderNote } from '@/lib/folders'
import { Button } from './ui/button'
import { Empty, Header, Notice, PathField, Row, type Run } from './shared'

type Step = 'welcome' | 'folders' | 'runtimes' | 'ready'

interface Props {
  setup: Setup
  run: Run
  refresh: () => Promise<void>
  onClose: () => void
}

const STEPS: { id: Step; title: string }[] = [
  { id: 'welcome', title: 'Welcome' },
  { id: 'folders', title: 'Game directory' },
  { id: 'runtimes', title: 'Runtime' },
  { id: 'ready', title: 'Ready' },
]

/** Integrated first-run view rendered inside the application shell. It is not
 * a modal: it replaces the page area until setup is finished or skipped. */
export function OnboardingView({ setup, run, refresh, onClose }: Props) {
  const [step, setStep] = useState<Step>('welcome')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [report, setReport] = useState<LegacyReport | null>(null)
  const [roots, setRoots] = useState<string[]>(
    setup.runtimeRoots.length ? setup.runtimeRoots : [setup.runtimeRoot],
  )
  const [gameDir, setGameDir] = useState(setup.gameDirectory)
  const [newRoot, setNewRoot] = useState('')
  const [rootCheck, setRootCheck] = useState<Record<string, FolderNote>>({})
  const [gameCheck, setGameCheck] = useState<FolderNote | null>(null)
  const [missing, setMissing] = useState<string[]>([])
  const [importFolder, setImportFolder] = useState('')
  const [imported, setImported] = useState('')

  const index = STEPS.findIndex(item => item.id === step)
  const next = () => setStep(STEPS[Math.min(index + 1, STEPS.length - 1)].id)
  const back = () => setStep(STEPS[Math.max(index - 1, 0)].id)

  const guard = async (work: () => Promise<void>) => {
    setBusy(true)
    setError('')
    try {
      await work()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }

  const importLegacy = () => guard(async () => {
    if (!setup.legacyData) return
    const result = await api.importLegacy(setup.legacyData)
    setReport(result)
    await refresh()
  })

  const validateRoot = async (path: string) => {
    if (!path.trim()) return
    const result = await api.validateDirectory(path.trim(), 'runtime')
    setRootCheck(current => ({ ...current, [path]: describeFolder(result, 'Ready') }))
  }

  const validateGame = async () => {
    if (!gameDir.trim()) return
    setGameCheck(describeFolder(await api.validateDirectory(gameDir.trim(), 'game'), 'Game directory looks valid.'))
  }

  const createFolder = (path: string, after: () => Promise<void>) => guard(async () => {
    await api.createDirectory(path)
    await after()
  })

  /** Checks every folder before saving so a missing one becomes a one-click
   * "Create folder" instead of a raw failure. */
  const saveFolders = (createMissing = false) => guard(async () => {
    const cleanRoots = roots.map(r => r.trim()).filter(Boolean)
    const game = gameDir.trim()
    const absent = await missingFolders([
      ...cleanRoots.map(path => ({ path, kind: 'runtime' as const })),
      ...(game ? [{ path: game, kind: 'game' as const }] : []),
    ])
    if (absent.length && !createMissing) {
      setMissing(absent)
      return
    }
    for (const path of absent) await api.createDirectory(path)
    setMissing([])
    await api.saveHostSettings(cleanRoots, game || null, setup.execution)
    await refresh()
    next()
  })

  const importRuntime = () => guard(async () => {
    const folder = importFolder.trim()
    if (!folder) return
    await api.importRuntime(folder)
    setImported(folder)
    setImportFolder('')
    await refresh()
  })

  const rescan = () => guard(async () => {
    await api.rescan()
    await refresh()
  })

  const finish = () => guard(async () => {
    await api.completeSetup()
    await refresh()
    onClose()
  })

  const selected = setup.runtimes.find(runtime => runtime.id === setup.prefs.selected)
  const gpu = setup.gpuName ?? 'Unknown GPU'
  const availableCaps = setup.health.filter(cap => cap.available).length
  const missingRequired = setup.health.filter(
    cap => !cap.available && selected?.requires.includes(cap.id),
  )

  return (
    <div className="content onboarding-content" key="onboarding">
      <Header title="Welcome to VI Launcher" description="A short one-time setup. You can skip it and change everything later in Settings."
        actions={<Button variant="ghost" size="sm" disabled={busy} onClick={finish}>Skip setup</Button>} />

      <ol className="wizard-steps" aria-label="Setup progress">
        {STEPS.map((item, i) => (
          <li key={item.id} aria-current={i === index ? 'step' : undefined}
            className={i < index ? 'done' : i === index ? 'current' : ''}>
            {i < index ? <Check size={13} /> : i + 1} {item.title}
          </li>
        ))}
      </ol>

      {error && <Notice error>{error}</Notice>}

      {step === 'welcome' && <section className="panel padded wizard-body">
        <p>VI Launcher manages game-compatibility runtimes. It does not install or redistribute the games themselves.</p>
        {setup.unsupportedHost && <Notice error>{setup.unsupportedHost}</Notice>}
        {setup.legacyData && !report && <div className="panel padded">
          <div className="section-title"><h3><Import size={16} /> Existing setup found</h3></div>
          <p className="panel-note flow">Data from a previous installation was found at <code>{setup.legacyData}</code>. Import settings, saves, backups and history without changing the original.</p>
          <div className="actions">
            <Button disabled={busy} onClick={importLegacy}><Import /> Import existing setup</Button>
            <Button variant="outline" disabled={busy} onClick={next}>Start fresh</Button>
          </div>
        </div>}
        {report && <Notice>Imported {report.backups} backups, {report.traces} session traces and {report.logs} logs. The original folder was not modified.</Notice>}
        {!setup.legacyData && setup.runtimes.length > 0 && <Notice>Your current runtimes, settings and saves were detected. You can review folders or continue to Play.</Notice>}
        <div className="actions wizard-footer">
          <Button variant="ghost" disabled={busy} onClick={finish}>Skip for now</Button>
          <Button disabled={busy} onClick={next}>Continue <ArrowRight size={15} /></Button>
        </div>
      </section>}

      {step === 'folders' && <section className="panel padded wizard-body">
        <Row title="Game directory" description="Where the game build lives. The runtime's own instructions describe the folder layout it expects; it can be separate from the runtime installation.">
          <div className="wizard-paths">
            <div className="wizard-path-row">
              <PathField ariaLabel="Game directory" value={gameDir} onChange={setGameDir}
                disabled={busy} title="Select game directory" />
              <Button size="sm" variant="outline" disabled={busy} onClick={validateGame}><HardDrive size={14} /> Validate</Button>
            </div>
            {gameCheck && <p className="panel-note">{gameCheck.message}
              {gameCheck.canCreate && <> <Button size="sm" variant="outline" disabled={busy}
                onClick={() => createFolder(gameDir.trim(), validateGame)}><FolderPlus size={14} /> Create folder</Button></>}</p>}
          </div>
        </Row>
        <Row title="Runtime folders" description="Folders that contain runtime installations. Add more than one if builds live in different places.">
          <div className="wizard-paths">
            {roots.map((root, i) => <div key={i} className="wizard-path-row">
              <PathField ariaLabel={`Runtime folder ${i + 1}`} value={root}
                onChange={value => setRoots(current => current.map((old, j) => j === i ? value : old))}
                disabled={busy} title="Select runtime folder" />
              <Button size="sm" variant="outline" disabled={busy} onClick={() => validateRoot(root)}><FolderOpen size={14} /> Check</Button>
              {roots.length > 1 && <Button size="sm" variant="ghost" aria-label="Remove folder"
                onClick={() => setRoots(current => current.filter((_, j) => j !== i))}>×</Button>}
            </div>)}
            <div className="wizard-path-row">
              <PathField ariaLabel="Add another runtime folder" placeholder="/path/to/runtimes" value={newRoot}
                onChange={setNewRoot} disabled={busy} title="Select runtime folder" />
              <Button size="sm" variant="outline" disabled={busy || !newRoot.trim()}
                onClick={() => { if (newRoot.trim()) { setRoots(current => [...current, newRoot.trim()]); setNewRoot('') } }}>Add</Button>
            </div>
            {Object.entries(rootCheck).map(([path, check]) => <p key={path} className="panel-note" title={path}>{check.message}
              {check.canCreate && <> <Button size="sm" variant="outline" disabled={busy}
                onClick={() => createFolder(path.trim(), () => validateRoot(path))}><FolderPlus size={14} /> Create folder</Button></>}</p>)}
          </div>
        </Row>
        {missing.length > 0 && <Notice>
          {missing.length === 1 ? 'This folder does not exist yet' : 'These folders do not exist yet'}: {missing.join(', ')}.
          VI Launcher can create {missing.length === 1 ? 'it' : 'them'} for you; nothing else is changed.
        </Notice>}
        <div className="actions wizard-footer">
          <Button variant="outline" disabled={busy} onClick={back}>Back</Button>
          {missing.length > 0
            ? <Button disabled={busy} onClick={() => saveFolders(true)}><FolderPlus /> Create folders and save</Button>
            : <Button disabled={busy} onClick={() => saveFolders()}>Save folders <ArrowRight size={15} /></Button>}
        </div>
      </section>}

      {step === 'runtimes' && <section className="panel padded wizard-body">
        <div className="section-title"><h3>Detected hardware and runtimes</h3></div>
        <p className="panel-note">{gpu} · {availableCaps} host capabilities available. Missing optional features never block Standard play.</p>
        {setup.runtimes.length === 0
          ? <Empty title="No runtimes detected">Choose the folder of a runtime you already installed below, or rescan the folders you saved. VI Launcher does not download or bundle runtimes; get one from its own upstream project first.</Empty>
          : <ul className="wizard-list">
              {setup.runtimes.map(runtime => <li key={runtime.id}>
                <strong>{runtime.name}</strong>
                <span>{runtime.version} · {runtime.origin} · {runtime.trust}{runtime.launchIssue ? ' · needs attention' : ' · ready'}</span>
              </li>)}
            </ul>}
        <Row title="Add an installed runtime" description="Select the folder of a runtime you already have. It is used in place and nothing in it is executed. Supported layouts are recognised automatically.">
          <div className="wizard-paths">
            <div className="wizard-path-row">
              <PathField ariaLabel="Runtime to import" placeholder="/path/to/runtime" value={importFolder}
                onChange={setImportFolder} disabled={busy} title="Select runtime folder" />
              <Button size="sm" variant="outline" disabled={busy || !importFolder.trim()} onClick={importRuntime}>Import runtime</Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={rescan}><RefreshCw size={14} /> Rescan</Button>
            </div>
            {imported && <p className="panel-note"><Check size={13} /> Imported {imported}.</p>}
          </div>
        </Row>
        {missingRequired.length > 0 && <Notice error>Missing for the selected runtime: {missingRequired.map(cap => `${cap.label} (${cap.detail}${cap.hint ? `. ${cap.hint}` : ''})`).join('; ')}. You can continue; Play will explain what to install.</Notice>}
        <div className="actions wizard-footer">
          <Button variant="outline" disabled={busy} onClick={back}>Back</Button>
          <Button disabled={busy} onClick={next}>Continue <ArrowRight size={15} /></Button>
        </div>
      </section>}

      {step === 'ready' && <section className="panel padded wizard-body">
        <Empty title="You're ready">
          {selected ? <>Press <strong>Play</strong> on the Play page. Settings and saves are kept; folders and execution options can change later in Settings.</>
            : <>Add a runtime from the Runtimes page when you have one installed. Everything else is ready.</>}
        </Empty>
        <p className="panel-note"><ShieldCheck size={14} /> Sandboxing stays optional and is off unless you enable it. Memory watchdogs run for runtimes that define them and can be turned off in Settings; diagnostics only run when you request them.</p>
        <div className="actions wizard-footer">
          <Button variant="outline" disabled={busy} onClick={back}>Back</Button>
          <Button disabled={busy} onClick={finish}><Check /> Finish</Button>
        </div>
      </section>}
    </div>
  )
}
